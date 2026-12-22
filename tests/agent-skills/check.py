#!/usr/bin/env python3
"""Validate Agent Skills under `skills/` and `.claude-plugin/marketplace.json`.

Checks compliance with the agentskills.io specification:
- YAML frontmatter has valid `name` (matches directory, [a-z0-9-], <= 64 chars)
  and non-empty `description` (<= 1024 chars).
- Progressive disclosure budget: `SKILL.md` <= 500 lines, `references/` is flat,
  and every reference file is linked from `SKILL.md`.
- Self-containment: all relative Markdown links inside a skill resolve within
  that skill directory so `npx skills add` installations have no broken links.
- `.claude-plugin/marketplace.json` matches the skills in `skills/`.
"""

from __future__ import annotations

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SKILLS_DIR = ROOT / "skills"
MARKETPLACE_PATH = ROOT / ".claude-plugin" / "marketplace.json"

NAME_RE = re.compile(r"^[a-z0-9]+(?:-[a-z0-9]+)*$")
LINK_RE = re.compile(r"\[[^\]]*\]\(([^)]+)\)")
FENCE_RE = re.compile(r"^\s*```")
MAX_SKILL_LINES = 500
MAX_NAME_LEN = 64
MAX_DESCRIPTION_LEN = 1024


def parse_frontmatter(path: Path) -> tuple[dict[str, str], str]:
    text = path.read_text(encoding="utf-8")
    lines = text.splitlines()
    if not lines or lines[0].strip() != "---":
        raise ValueError(f"{path}: missing opening YAML frontmatter delimiter '---'")

    end_idx = None
    for idx in range(1, len(lines)):
        if lines[idx].strip() == "---":
            end_idx = idx
            break
    if end_idx is None:
        raise ValueError(f"{path}: missing closing YAML frontmatter delimiter '---'")

    fields: dict[str, str] = {}
    i = 1
    while i < end_idx:
        line = lines[i]
        if not line.strip() or line.lstrip().startswith("#"):
            i += 1
            continue
        if line.startswith(" ") or line.startswith("\t"):
            # Nested mapping (e.g. under `metadata:`)
            i += 1
            continue
        if ":" not in line:
            raise ValueError(f"{path}:{i + 1}: invalid frontmatter line: {line!r}")
        key, raw_val = line.split(":", 1)
        key = key.strip()
        val = raw_val.strip()
        if val in ("|", ">", "|-", ">-"):
            block_lines: list[str] = []
            i += 1
            while i < end_idx and (lines[i].startswith(" ") or lines[i].startswith("\t") or not lines[i].strip()):
                block_lines.append(lines[i].strip())
                i += 1
            fields[key] = " ".join(part for part in block_lines if part)
            continue
        if len(val) >= 2 and val[0] == val[-1] and val[0] in ("'", '"'):
            val = val[1:-1]
        fields[key] = val
        i += 1

    body = "\n".join(lines[end_idx + 1 :])
    return fields, body


def extract_relative_links(md_text: str) -> list[str]:
    links: list[str] = []
    in_fence = False
    for line in md_text.splitlines():
        if FENCE_RE.match(line):
            in_fence = not in_fence
            continue
        if in_fence:
            continue
        for match in LINK_RE.finditer(line):
            target = match.group(1).strip().split()[0]
            if not target or target.startswith(("#", "http://", "https://", "mailto:")):
                continue
            target_no_anchor = target.split("#", 1)[0]
            if target_no_anchor:
                links.append(target_no_anchor)
    return links


def validate_skill(skill_dir: Path, errors: list[str]) -> None:
    skill_md = skill_dir / "SKILL.md"
    if not skill_md.is_file():
        errors.append(f"{skill_dir}: missing SKILL.md")
        return

    try:
        fields, body = parse_frontmatter(skill_md)
    except ValueError as exc:
        errors.append(str(exc))
        return

    name = fields.get("name", "")
    description = fields.get("description", "")

    if not name:
        errors.append(f"{skill_md}: missing required `name` field")
    else:
        if len(name) > MAX_NAME_LEN:
            errors.append(f"{skill_md}: `name` exceeds {MAX_NAME_LEN} chars ({len(name)})")
        if not NAME_RE.match(name):
            errors.append(f"{skill_md}: `name` {name!r} must match {NAME_RE.pattern}")
        if name != skill_dir.name:
            errors.append(
                f"{skill_md}: `name` {name!r} does not match directory name {skill_dir.name!r}"
            )

    if not description:
        errors.append(f"{skill_md}: missing required `description` field")
    elif len(description) > MAX_DESCRIPTION_LEN:
        errors.append(
            f"{skill_md}: `description` exceeds {MAX_DESCRIPTION_LEN} chars ({len(description)})"
        )

    line_count = len(skill_md.read_text(encoding="utf-8").splitlines())
    if line_count > MAX_SKILL_LINES:
        errors.append(
            f"{skill_md}: has {line_count} lines (recommended maximum is {MAX_SKILL_LINES})"
        )

    skill_root = skill_dir.resolve()
    linked_from_skill_md: set[Path] = set()

    for md_file in sorted(skill_dir.rglob("*.md")):
        rel_links = extract_relative_links(md_file.read_text(encoding="utf-8"))
        for target in rel_links:
            resolved = (md_file.parent / target).resolve()
            try:
                resolved.relative_to(skill_root)
            except ValueError:
                errors.append(
                    f"{md_file.relative_to(ROOT)}: link {target!r} escapes skill directory "
                    f"(skills must be self-contained)"
                )
                continue
            if not resolved.exists():
                errors.append(f"{md_file.relative_to(ROOT)}: broken link {target!r}")
                continue
            if md_file == skill_md:
                linked_from_skill_md.add(resolved)

    refs_dir = skill_dir / "references"
    if refs_dir.exists():
        if not refs_dir.is_dir():
            errors.append(f"{refs_dir.relative_to(ROOT)}: expected a directory")
        else:
            for entry in sorted(refs_dir.iterdir()):
                if entry.is_dir():
                    errors.append(
                        f"{entry.relative_to(ROOT)}: references/ should stay flat (one level deep)"
                    )
                elif entry.suffix == ".md":
                    if entry.resolve() not in linked_from_skill_md:
                        errors.append(
                            f"{entry.relative_to(ROOT)}: reference file is not linked from "
                            f"{skill_md.relative_to(ROOT)}"
                        )


def validate_marketplace(errors: list[str]) -> set[Path]:
    if not MARKETPLACE_PATH.is_file():
        errors.append(f"Missing {MARKETPLACE_PATH.relative_to(ROOT)}")
        return set()

    try:
        data = json.loads(MARKETPLACE_PATH.read_text(encoding="utf-8"))
    except json.JSONDecodeError as exc:
        errors.append(f"{MARKETPLACE_PATH.relative_to(ROOT)}: invalid JSON: {exc}")
        return set()

    for key in ("name", "owner", "plugins"):
        if key not in data:
            errors.append(f"{MARKETPLACE_PATH.relative_to(ROOT)}: missing required field {key!r}")

    owner = data.get("owner")
    if not isinstance(owner, dict) or not owner.get("name"):
        errors.append(f"{MARKETPLACE_PATH.relative_to(ROOT)}: `owner.name` is required")

    listed: set[Path] = set()
    plugins = data.get("plugins")
    if not isinstance(plugins, list) or not plugins:
        errors.append(f"{MARKETPLACE_PATH.relative_to(ROOT)}: `plugins` must be a non-empty list")
        return listed

    for plugin in plugins:
        if not isinstance(plugin, dict):
            errors.append(f"{MARKETPLACE_PATH.relative_to(ROOT)}: plugin entry must be an object")
            continue
        source = plugin.get("source", "./")
        if not isinstance(source, str):
            errors.append(
                f"{MARKETPLACE_PATH.relative_to(ROOT)}: plugin {plugin.get('name')!r} "
                f"expected relative string `source`"
            )
            continue
        base = (ROOT / source).resolve()
        for rel_skill in plugin.get("skills", []):
            skill_path = (base / rel_skill).resolve()
            if not (skill_path / "SKILL.md").is_file():
                errors.append(
                    f"{MARKETPLACE_PATH.relative_to(ROOT)}: skill path {rel_skill!r} "
                    f"does not contain SKILL.md"
                )
            else:
                listed.add(skill_path)

    return listed


def main() -> int:
    errors: list[str] = []

    if not SKILLS_DIR.is_dir():
        print(f"ERROR: missing {SKILLS_DIR}", file=sys.stderr)
        return 1

    discovered = sorted(
        entry.resolve()
        for entry in SKILLS_DIR.iterdir()
        if entry.is_dir() and (entry / "SKILL.md").is_file()
    )
    if not discovered:
        errors.append("No top-level skills (`skills/<name>/SKILL.md`) found.")

    listed = validate_marketplace(errors)

    for skill_dir in discovered:
        validate_skill(skill_dir, errors)
        if skill_dir not in listed:
            errors.append(
                f"{skill_dir.relative_to(ROOT)}: skill is not registered in "
                f"{MARKETPLACE_PATH.relative_to(ROOT)}"
            )

    if errors:
        print("Agent skill validation failed:", file=sys.stderr)
        for err in errors:
            print(f"  - {err}", file=sys.stderr)
        return 1

    names = ", ".join(p.name for p in discovered)
    print(f"Validated {len(discovered)} agent skills: {names}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
