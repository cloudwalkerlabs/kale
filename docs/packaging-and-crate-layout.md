# Packaging and Crate Layout Decision

This document records the architecture decision from [#86](https://github.com/cloudwalkerlabs/kale/issues/86) regarding how Kale packages native-backed components and whether to split the core framework into smaller per-widget crates.

## Context

Issue #86 explored two related questions:

1. **Component packaging:** How a third-party or official Rust crate can wrap a platform-native SDK (for example, an Android map view or an iOS Swift package) while remaining a single Cargo dependency for app authors.
2. **Framework crate splitting:** Whether to split `kale-ui-core` into first-tier crates (`kale-platform-core`, `kale-widgets-core`, per-widget crates like `kale-widget-label`) and second-tier crates (`kale-widget-lazy-list`, `kale-widget-flex`).

## Decision

### 1. Rust crate as the component entry point

A Rust crate is the public entry point for both pure-Rust and native-backed components:

- Native-backed components declare companion artifacts under `[package.metadata.kale.component]` (`schema = 1`):
  - **Android:** `android-maven` (fixed Maven coordinates resolved by `kale-gradle-plugin` before dependency resolution).
  - **iOS:** `ios-swift-packages` (crate-relative `path` or `url` + exact `version`, wired into generated XcodeGen `project.yml` specs by `cargo kale`).
- Discovery (`cargo kale native-dependencies`) uses `cargo tree --edges normal,no-proc-macro` for the selected app, target, and feature flags to avoid workspace feature leakage, and reports conflicting or ambiguous declarations with their originating Cargo package IDs.
- Host projects retain control over repositories, permissions, entitlements, and signing.

### 2. Keep the current framework crate layout for now

We will **not** split `kale-ui-core` into per-widget or per-platform crates right now. Keep the current boundaries:

- `kale-core` — fine-grained reactive runtime and control-flow components
- `kale-ui-core` — shared widget traits, `Platform` trait, `NativeView`, layout bridge, and target-selected platform backends
- `kale` — app-facing facade, `DefaultPlatform`, prelude, and `app!`
- `kale-resources` / `kale-resources-build` — runtime and build-time resource support

**Why:**

- A widget-per-crate split cuts directly across `Platform`'s associated types and shared backend dependencies.
- Built-in widgets already share internal backend machinery (for example, native `List` rows depend on `Flex`).
- Target-gated backends already keep apps from compiling unused platforms without adding crate coordination overhead.

### 3. Revisit extraction starting with `LazyList`

If independent versioning or smaller dependency footprints become useful later, extract **`LazyList`** first (`kale-widget-lazy-list`). Unlike native widgets, `LazyList` is implemented purely on top of the shared `List` trait with no backend code, making it a clean seam that does not require splitting `Platform`.

## Related Work

- [#110](https://github.com/cloudwalkerlabs/kale/pull/110) — Cargo native component discovery (`cargo kale native-dependencies`)
- [#112](https://github.com/cloudwalkerlabs/kale/pull/112) — Android Gradle plugin integration
- [#113](https://github.com/cloudwalkerlabs/kale/pull/113) — End-to-end Android packaging fixture
- [#111](https://github.com/cloudwalkerlabs/kale/pull/111) — iOS Swift package packaging probe
- [#129](https://github.com/cloudwalkerlabs/kale/pull/129) — iOS Swift package discovery and XcodeGen wiring
