#!/usr/bin/env python3
"""Regenerate the checked-in Android bindings with jbindgen 0.2.0."""

import argparse
from io import BytesIO
import os
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
from zipfile import ZipFile


ROOT = "crate::android::bindings"
OUTPUT = Path(__file__).resolve().parents[1] / "src/android/bindings.rs"
VIEW = "android.view.View"
ADAPTER = "androidx.recyclerview.widget.RecyclerView$Adapter"
REACTIVE_ADAPTER = "io.cloudwalkerlabs.reactive.ReactiveListAdapter"


def class_bytes(archive, java_class):
    entry = java_class.replace(".", "/") + ".class"
    if archive.suffix == ".aar":
        with ZipFile(archive) as aar:
            with ZipFile(BytesIO(aar.read("classes.jar"))) as jar:
                return jar.read(entry)
    with ZipFile(archive) as jar:
        return jar.read(entry)


def member_signatures(class_file, java_class):
    javap = Path(os.environ["JAVA_HOME"]) / "bin/javap" if "JAVA_HOME" in os.environ else "javap"
    listing = subprocess.check_output([javap, "-p", "-s", class_file], text=True)
    signatures = set()
    lines = listing.splitlines()
    for declaration, descriptor in zip(lines, lines[1:]):
        descriptor = descriptor.strip()
        if not descriptor.startswith("descriptor: "):
            continue
        signature = descriptor.removeprefix("descriptor: ")
        if declaration.strip() == "static {};":
            continue
        if "(" in declaration:
            name = declaration.split("(", 1)[0].split()[-1]
            if name == java_class:
                name = "<init>"
            signatures.add(name + signature)
        else:
            name = declaration.rstrip(";").split()[-1]
            signatures.add(f"{name}:{signature}")
    return signatures


def generate(directory, archive, java_class, rust_name, members, type_maps=()):
    class_file = directory / (rust_name + ".class")
    class_file.write_bytes(class_bytes(archive, java_class))
    signatures = member_signatures(class_file, java_class)
    missing = members - signatures
    if missing:
        raise ValueError(f"{java_class} is missing {', '.join(sorted(missing))}")

    command = [
        "jbindgen", "classfile", "--root", ROOT, "--rust-name", rust_name,
        "--no-native-interfaces", "--no-jni-init", str(class_file),
    ]
    for signature in sorted(signatures - members):
        command.extend(["--skip", f"L{java_class.replace('.', '/')};->{signature}"])
    for mapping in type_maps:
        command.extend(["--type-map", mapping])
    return subprocess.check_output(command, text=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("android_jar", type=Path)
    parser.add_argument("android_lib_aar", type=Path)
    parser.add_argument("recyclerview_aar", type=Path)
    args = parser.parse_args()

    with TemporaryDirectory() as temp:
        directory = Path(temp)
        bindings = [
            generate(directory, args.android_jar, VIEW, "View", {
                "measure(II)V", "getMeasuredWidth()I", "getMeasuredHeight()I",
                "layout(IIII)V", "forceLayout()V", "requestLayout()V",
            }),
            generate(directory, args.recyclerview_aar, ADAPTER, "RecyclerViewAdapter", {
                "notifyItemRangeRemoved(II)V", "notifyItemRangeInserted(II)V",
                "notifyItemMoved(II)V",
            }),
            generate(directory, args.android_lib_aar, REACTIVE_ADAPTER, "ReactiveListAdapter", {
                "itemCount:I", "notifyContentChanged(II)V",
            }, [f"{ROOT}::androidx::recyclerview::widget::RecyclerViewAdapter=>{ADAPTER}"]),
        ]
        header, *parts = bindings[0].splitlines(keepends=True)
        generated = directory / OUTPUT.name
        generated.write_text(
            header + "// Regenerate with ui-core/tools/generate_android_bindings.py.\n"
            + "".join(parts) + "".join(binding.split("\n", 1)[1] for binding in bindings[1:])
        )
        subprocess.run(["rustfmt", "--edition", "2024", generated], check=True)
        OUTPUT.write_bytes(generated.read_bytes())


if __name__ == "__main__":
    main()
