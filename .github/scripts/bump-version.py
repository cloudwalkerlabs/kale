"""Update the release version in the root Cargo manifest."""

import re
import sys
import tomllib
from pathlib import Path


def version_parts(version):
    if not re.fullmatch(r"(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)", version):
        sys.exit("Use a release version of the form X.Y.Z, without a v prefix.")
    return tuple(map(int, version.split(".")))


version = sys.argv[1]
manifest = Path("Cargo.toml")
source = manifest.read_text()
workspace = tomllib.loads(source)["workspace"]
current = workspace["package"]["version"]
if version_parts(version) <= version_parts(current):
    sys.exit(f"The release version must be greater than {current}.")

sections = re.split(r"(?m)(?=^\[)", source)
for index, section in enumerate(sections):
    if section.startswith("[workspace.package]\n"):
        section = re.sub(r'(?m)^version = "[^"]+"', f'version = "{version}"', section)
    elif section.startswith("[workspace.dependencies]\n"):
        for name, dependency in workspace["dependencies"].items():
            if isinstance(dependency, dict) and "path" in dependency and "version" in dependency:
                section = re.sub(
                    rf'(?m)^({re.escape(name)}\s*=\s*\{{[^\n]*?\bversion\s*=\s*)"[^"]+"',
                    rf'\g<1>"{version}"',
                    section,
                )
    sections[index] = section

manifest.write_text("".join(sections))
