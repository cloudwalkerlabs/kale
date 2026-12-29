#!/usr/bin/env python3
"""Verify `declare_java_access!` bindings in ui-core/src/android/bindings.rs
against compiled Java class files in Android SDK JARs and AARs."""

import argparse
from io import BytesIO
import os
from pathlib import Path
import re
import subprocess
import sys
from tempfile import TemporaryDirectory
from zipfile import ZipFile


BINDINGS = Path(__file__).resolve().parents[1] / "src/android/bindings.rs"

PRIMITIVES = {
    "void": "V",
    "boolean": "Z",
    "byte": "B",
    "char": "C",
    "short": "S",
    "int": "I",
    "long": "J",
    "float": "F",
    "double": "D",
}


def type_descriptor(java_type: str) -> str:
    dims = 0
    ty = java_type.strip()
    while ty.endswith("[]"):
        dims += 1
        ty = ty[:-2].strip()
    if ty in PRIMITIVES:
        base = PRIMITIVES[ty]
    elif ty in ("String", "java.lang.String"):
        base = "Ljava/lang/String;"
    else:
        base = f"L{ty.replace('.', '/')};"
    return "[" * dims + base


def parse_bindings(source: str):
    """Return list of (java_class, [(kind, name, descriptor, is_static, is_final)])."""
    # Strip line comments.
    cleaned = re.sub(r"//.*", "", source)
    classes = []
    block_re = re.compile(
        r"declare_java_access!\s*\{\s*class\s+([A-Za-z0-9_.$]+)(?:\s+as\s+[A-Za-z0-9_]+)?\s*\{([^}]*)\}\s*\}",
        re.S,
    )
    for match in block_re.finditer(cleaned):
        class_name = match.group(1)
        body = match.group(2)
        members = []
        for raw_stmt in body.split(";"):
            stmt = " ".join(raw_stmt.split())
            if not stmt:
                continue
            if not stmt.startswith("public "):
                raise ValueError(f"{class_name}: expected `public`: {stmt}")
            rest = stmt[len("public "):]
            # Constructor: `new(...)` [as alias]
            ctor_match = re.fullmatch(
                r"new\s*\(([^)]*)\)(?:\s+as\s+[A-Za-z0-9_#]+)?", rest
            )
            if ctor_match:
                params = parse_params(ctor_match.group(1))
                desc = f"({''.join(params)})V"
                members.append(("constructor", "<init>", desc, False, False))
                continue

            is_static = False
            is_final = False
            while True:
                if rest.startswith("static "):
                    is_static = True
                    rest = rest[len("static "):]
                elif rest.startswith("final "):
                    is_final = True
                    rest = rest[len("final "):]
                else:
                    break

            method_match = re.fullmatch(
                r"([A-Za-z0-9_.$]+(?:\[\])*)\s+([A-Za-z0-9_#]+)\s*\(([^)]*)\)(?:\s+as\s+[A-Za-z0-9_#]+)?",
                rest,
            )
            if method_match:
                ret_ty, name, raw_params = method_match.groups()
                name = name.removeprefix("r#")
                params = parse_params(raw_params)
                desc = f"({''.join(params)}){type_descriptor(ret_ty)}"
                members.append(("method", name, desc, is_static, is_final))
                continue

            field_match = re.fullmatch(
                r"([A-Za-z0-9_.$]+(?:\[\])*)\s+([A-Za-z0-9_#]+)(?:\s+as\s+[A-Za-z0-9_#]+)?",
                rest,
            )
            if field_match:
                field_ty, name = field_match.groups()
                name = name.removeprefix("r#")
                desc = type_descriptor(field_ty)
                members.append(("field", name, desc, is_static, is_final))
                continue

            raise ValueError(f"{class_name}: could not parse member: {stmt}")
        classes.append((class_name, members))
    return classes


def parse_params(raw_params: str):
    raw_params = raw_params.strip()
    if not raw_params:
        return []
    descriptors = []
    for param in raw_params.split(","):
        parts = param.strip().split()
        if len(parts) != 2:
            raise ValueError(f"Expected `<type> <name>`, got: {param!r}")
        descriptors.append(type_descriptor(parts[0]))
    return descriptors


def load_class_bytes(archives, java_class: str):
    entry = java_class.replace(".", "/") + ".class"
    for archive in archives:
        if archive.suffix == ".aar":
            with ZipFile(archive) as aar:
                if "classes.jar" not in aar.namelist():
                    continue
                with ZipFile(BytesIO(aar.read("classes.jar"))) as jar:
                    if entry in jar.namelist():
                        return jar.read(entry)
        else:
            with ZipFile(archive) as jar:
                if entry in jar.namelist():
                    return jar.read(entry)
    return None


def inspect_class(directory: Path, class_bytes: bytes, java_class: str):
    """Return set of (kind, name, descriptor, is_static, is_final)."""
    class_file = directory / (java_class.replace(".", "_") + ".class")
    class_file.write_bytes(class_bytes)
    javap = (
        str(Path(os.environ["JAVA_HOME"]) / "bin/javap")
        if "JAVA_HOME" in os.environ
        else "javap"
    )
    listing = subprocess.check_output([javap, "-p", "-s", str(class_file)], text=True)
    found = set()
    lines = listing.splitlines()
    for declaration, descriptor in zip(lines, lines[1:]):
        descriptor = descriptor.strip()
        if not descriptor.startswith("descriptor: "):
            continue
        sig = descriptor.removeprefix("descriptor: ")
        decl = declaration.strip()
        if decl == "static {};":
            continue
        tokens = decl.split("(")[0].split()
        modifiers = set(tokens[:-1])
        is_static = "static" in modifiers
        is_final = "final" in modifiers
        if "(" in decl:
            name = decl.split("(", 1)[0].split()[-1]
            # javap prints nested class constructors with dots or `$` depending on JDK.
            simple = java_class.replace("$", ".")
            if name in (java_class, simple, java_class.rsplit(".", 1)[-1]):
                found.add(("constructor", "<init>", sig, False, False))
            else:
                found.add(("method", name, sig, is_static, is_final))
        else:
            name = decl.rstrip(";").split()[-1]
            found.add(("field", name, sig, is_static, is_final))
    return found


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--bindings",
        type=Path,
        default=BINDINGS,
        help="Path to bindings.rs containing declare_java_access! blocks",
    )
    parser.add_argument(
        "archives",
        nargs="+",
        type=Path,
        help="Paths to android.jar, android-lib-release.aar, recyclerview-*.aar, etc.",
    )
    args = parser.parse_args()

    declared = parse_bindings(args.bindings.read_text())
    if not declared:
        print(f"No declare_java_access! blocks found in {args.bindings}", file=sys.stderr)
        return 1

    errors = []
    verified_members = 0
    with TemporaryDirectory() as temp:
        directory = Path(temp)
        for java_class, members in declared:
            raw = load_class_bytes(args.archives, java_class)
            if raw is None:
                errors.append(f"Class not found in provided archives: {java_class}")
                continue
            actual = inspect_class(directory, raw, java_class)
            # Match by (kind, name, descriptor, is_static); if declared final, require final.
            actual_by_sig = {
                (kind, name, desc, is_static): is_final
                for (kind, name, desc, is_static, is_final) in actual
            }
            for kind, name, desc, is_static, is_final in members:
                key = (kind, name, desc, is_static)
                if key not in actual_by_sig:
                    static_str = "static " if is_static else ""
                    errors.append(
                        f"{java_class}: missing {static_str}{kind} {name} {desc}"
                    )
                elif is_final and not actual_by_sig[key]:
                    errors.append(
                        f"{java_class}: {kind} {name} {desc} is declared final but is not final in bytecode"
                    )
                else:
                    verified_members += 1

    if errors:
        for err in errors:
            print(f"ERROR: {err}", file=sys.stderr)
        return 1

    print(
        f"Verified {len(declared)} Java classes and {verified_members} members in {args.bindings.name}."
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
