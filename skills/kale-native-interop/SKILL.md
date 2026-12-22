---
name: kale-native-interop
description: Integrate platform-native views, host apps, and native SDK dependencies with Kale UI. Use when wrapping a native view (`NSView`, `UIView`, `android.view.View`, `gtk4::Widget`, WinUI `UIElement`) inside Kale UI with `NativeView` and `Prop`, embedding Kale UI inside an existing native app with `mount_view` or `HostedView`, authoring a native-backed component crate using `[package.metadata.kale.component]` (`android-maven`, `ios-swift-packages`, `cargo kale native-dependencies`), or ejecting Android Gradle / iOS XcodeGen projects with `cargo kale eject`. Do not use for standard cross-platform Kale UI widgets or pure-Rust screens.
license: MIT
metadata:
  author: Cloudwalker Labs
  version: "0.7.0"
---

# Kale UI Native Interop & Component Packaging

Because Kale UI owns real platform views directly (no bridge, no shadow tree, no pixel canvas), native interop works in both directions inside the same view hierarchy and layout pass.

## Decision Guide

| Goal | Mechanism | Reference |
|---|---|---|
| Embed a native view (map, WebView, video player, Metal/Vulkan view) inside a Kale `Flex`/`Stack` | `NativeView::from_parts(...)` + `Prop::new(...)` + `P::native_view_registry_key()` | [references/native-escape-hatches.md](./references/native-escape-hatches.md) |
| Embed a Kale UI subtree inside an existing AppKit, UIKit, or Android app | `kale::platform::{appkit,uikit,android}::mount_view(...)` → `MountedView` | [references/native-escape-hatches.md](./references/native-escape-hatches.md) |
| Host a Kale subtree inside a native split view / container (`NSSplitViewController`, `UISplitViewController`, `gtk4::Paned`, WinUI `NavigationView`) | `HostedView` or `mount_view` sharing the same context signals | [references/native-escape-hatches.md](./references/native-escape-hatches.md) |
| Publish or depend on a Rust component crate that needs an Android AAR/Maven artifact or iOS Swift package | `[package.metadata.kale.component]` (`schema = 1`) + `cargo kale native-dependencies` | [references/component-packaging.md](./references/component-packaging.md) |
| Add custom Gradle plugins, signing, Firebase, iOS entitlements, or native host code to an app | `cargo kale eject android` / `cargo kale eject ios` | [references/component-packaging.md](./references/component-packaging.md) |

## Core Patterns at a Glance

### 1. Native View Inside Kale UI (`NativeView` + `Prop`)
1. Gate each platform implementation with `#[cfg(target_os = ...)]` (and `not(feature = "gtk")` on macOS for AppKit).
2. Define typed `Prop<BackendTag, NativeType, ValueType>` constants wrapping setter functions (`Prop::new(|view, val| ...)`).
3. Construct `NativeView::from_parts(create, to_base, on_update, Modifier::new(), Backend::native_view_registry_key())` and chain `.bind(PROP, signal)`.
4. Expose a small platform-agnostic wrapper or trait boundary so surrounding screens can still be unit-tested with `MockPlatform`.

### 2. Kale UI Inside an Existing Native App (`mount_view`)
1. Call `mount_view` on the platform's main thread.
2. Keep the returned `MountedView` alive for as long as the UI should remain visible; dropping it disposes the reactive scope and removes native views cleanly.
3. Forward host lifecycle transitions via `mounted.set_lifecycle(AppLifecycle::...)` (and `mounted.set_color_scheme(...)` on Android).

### 3. Native-Backed Component Crate (`[package.metadata.kale.component]`)
1. Keep the Rust crate as the single Cargo dependency entry point for app authors.
2. Declare `schema = 1`, fixed Maven coordinates under `android-maven`, and local (`path`) or pinned remote (`url` + `version`) Swift packages under `[[package.metadata.kale.component.ios-swift-packages]]`.
3. Verify discovery without compiling Rust via `cargo kale native-dependencies --package <app> --target <triple>`.
4. Leave Maven repositories, Android permissions, iOS entitlements, and signing to the host app.

## References

- [references/native-escape-hatches.md](./references/native-escape-hatches.md) — `NativeView::from_parts`, `Prop`, `kale::platform` modules, `mount_view`, `HostedView`, and native split-host recipes.
- [references/component-packaging.md](./references/component-packaging.md) — `[package.metadata.kale.component]` schema, `cargo kale native-dependencies`, and ejecting/upgrading Android & iOS host projects.
