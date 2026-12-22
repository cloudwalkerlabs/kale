# Agent Skills for Kale UI

This document summarizes the research and design behind Kale UI's agentic skills ([#133](https://github.com/cloudwalkerlabs/kale/issues/133)), how developers install them across coding agents, and how contributors keep them accurate.

## Installing the Skills

Kale UI follows the open [Agent Skills specification](https://agentskills.io/) so one set of skill files works across Claude Code, Codex, Cursor, Gemini CLI, Antigravity, GitHub Copilot, and Windsurf.

### Universal CLI (`npx skills`)

Install all Kale UI skills into your project or global agent directory:

```bash
npx skills add cloudwalkerlabs/kale
```

Install a single skill (for example, just the core app skill):

```bash
npx skills add cloudwalkerlabs/kale --skill kale-ui
```

### Claude Code Plugin Marketplace

This repository also ships `.claude-plugin/marketplace.json`, so Claude Code users can subscribe natively:

```text
/plugin marketplace add cloudwalkerlabs/kale
/plugin install kale@kale
```

### Manual Copy

Each directory under `skills/` is self-contained and can be copied directly into your agent's skill directory (for example `.agents/skills/`, `.claude/skills/`, or `.cursor/skills/`).

---

## Shipped Skills

| Skill | Directory | When agents load it |
|---|---|---|
| **`kale-ui`** | `skills/kale-ui/` | Building, modifying, or debugging Kale UI apps (`kale::prelude::*`, signals, `Show`/`Switch`/`Match`, widgets, `Flex`/`Stack`/`LazyList`, `TextEditor`, `NavigationStack`, `ThemeProvider`, `kale::app!`, `kale-resources`, `cargo kale`). |
| **`kale-testing`** | `skills/kale-testing/` | Writing or debugging headless component tests with `MockPlatform` and `TestHarness` in `cargo test`, or refactoring concrete screens to `<P: Platform>`. |
| **`kale-native-interop`** | `skills/kale-native-interop/` | Wrapping platform-native views (`NativeView`, `Prop`), embedding Kale UI in native apps (`mount_view`, `HostedView`), authoring native-backed component crates (`[package.metadata.kale.component]`), or ejecting Android/iOS projects (`cargo kale eject`). |

---

## Research & Design Rationale

### Why Three Cohesive Skills (Not One Monolith or Many Micro-Skills)

Coding agents load every installed skill's `name` and `description` at startup (progressive disclosure Level 1) and pull `SKILL.md` only when a prompt matches (Level 2), followed by files in `references/` on demand (Level 3):

- **Many micro-skills** (one per widget or concept) bloat startup prompts and cause agents to miss related rules when building a single screen.
- **One monolithic skill** pushes specialized workflows (headless `MockPlatform` testing, JNI/ObjC native interop, Gradle/XcodeGen ejection) into context during everyday UI edits.
- **Three task-aligned skills** match real developer workflows cleanly while keeping startup metadata small (~3 descriptions total) and every `SKILL.md` well under the 500-line recommendation.

### Self-Contained Progressive Disclosure

When installed via `npx skills add cloudwalkerlabs/kale` into an external app repository, only the skill directory is copied — `docs/manual/` is not present in the user's repo. Because of that:

- Every skill keeps its core mental model, non-negotiable rules, and a concise routing table inside `SKILL.md`.
- Deep API sheets live one level deep in `<skill>/references/*.md`.
- Links inside `skills/` must resolve strictly within the same skill directory (no cross-repo links like `../../docs/...`).

### Leading with the Mental Model & Pitfalls

LLMs default to React/SwiftUI/Flutter habits (reading state eagerly in component bodies, using plain `if`/`match`, putting `Vec<T>` in signals, mutating signals inside `update_with`, or keeping mobile state inside the view setup). `kale-ui/SKILL.md` puts Kale UI's six non-negotiable rules at the very top so agents get fine-grained reactivity right on the first edit.

---

## Validation & Maintenance

Run the repository validator whenever adding or editing skills:

```bash
python3 tests/agent-skills/check.py
```

The validator checks:
- YAML frontmatter compliance with the `agentskills.io` spec (`name` matches directory name, lowercase `[a-z0-9-]`, <= 64 chars, no leading/trailing/consecutive hyphens; non-empty `description` <= 1,024 chars).
- Progressive disclosure budget (`SKILL.md` <= 500 lines) and one-level-deep `references/` layout.
- Self-containment: all relative Markdown links inside a skill resolve to existing files inside that same skill directory.
- `.claude-plugin/marketplace.json` validity and exact alignment with the tracked skills under `skills/`.

When changing public APIs in `kale`, `kale-core`, `kale-ui-core`, `kale-resources`, or `cargo-kale`, update the corresponding `skills/*/references/*.md` file alongside `docs/manual/`.
