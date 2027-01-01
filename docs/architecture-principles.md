# Architecture Principles

This document captures the intended architectural direction for the Kale UI framework. It is aimed at contributors and agents making API or runtime decisions.

## Goals

The framework is guided by three primary goals:

1. SolidJS-style execution model
   Reactive updates should flow directly to real UI objects through fine-grained reactivity. The framework should not depend on a virtual DOM or a React Native-style shadow tree diff.
2. Shared behavior
   Share a widget or service when apps on multiple platforms need the same behavior and each backend can honor the same contract.
3. Native integration
   Apps can use a platform's controls, hosts, and services directly from Rust, including when they target only that platform.

## Architectural Invariants

These principles should hold unless there is a deliberate design change:

- Public visual widgets should correspond to real native views or native container views.
- Reactive updates should target native views directly instead of diffing an intermediate UI tree.
- Layout should be derived from parent-child relationships in the real component/native view hierarchy, not from a detached layout tree.
- A shared API should leave room for native customization and platform-specific alternatives.
- Native interop is a first-class capability.

## Choosing an API

Start with the native use case. Identify what the user does, which native object handles it, who owns that object, and when it becomes available. Check how the platform handles input, accessibility, layout, and teardown. Then decide which parts an app can share.

### In an app

An app targeting one platform can use its backend throughout. An app targeting several can start with a portable screen and replace just the part that needs a different native interaction.

For example, a mail screen can keep the selected message, list state, and an `archive(message_id)` command in a parent component. A row swipe action, a toolbar button, and a desktop menu item can all invoke that command. The command owns the archive operation. Each presentation decides how to select the message and when to offer the action.

Keep that choice in a Rust module. For example, the screen can call `archive_action::install(ctx, selection, archive)` on every target. The app can select an Android implementation and use a portable button elsewhere:

```rust
#[cfg(target_os = "android")]
#[path = "archive_action/android.rs"]
mod archive_action;

#[cfg(not(target_os = "android"))]
#[path = "archive_action/button.rs"]
mod archive_action;
```

Both modules accept the same app state and callback. Keep native handles and listener cleanup in the module that owns them. If the platform needs different navigation chrome, move the boundary out to the screen host and pass it the same state and shared content. Keep durable state above that choice so replacing the host preserves selection and scroll position.

The [native view guide](manual/06-native/native-views.md) covers three integration points.

- For an app-supplied control, mount it with the backend’s `native_view` factory inside a Kale container ([#166](https://github.com/cloudwalkerlabs/kale/issues/166)).
- For a control that Kale creates, use its typed bindings where available. For example, AppKit's `Button::bind` applies a property to the same `NSButton` that receives the title and click handler ([#170](https://github.com/cloudwalkerlabs/kale/issues/170)).
- For an existing AppKit, UIKit, Android, or GTK 4 host, call `mount_view` on the main thread. The host owns the parent view, retains the returned handle, and forwards lifecycle changes.

### In the framework

Choose the smallest public surface that supports the use case.

- **Platform API.** Expose native operations through the relevant `kale::platform` module when their inputs, results, or lifecycle depend on that platform. Android's Activity Result API can ship independently. The launcher from `kale::platform::android::use_activity_result` starts an activity with an Android intent, delivers the result to the calling component, and ignores late results after disposal.
- **Internal sharing.** Reuse code privately when backends need the same machinery. For example, AppKit and UIKit share the Apple tick loop while retaining their own application and scene lifecycles. Sharing an implementation alone creates no public contract.
- **Portable API.** Offer a common API when callers need the same observable behavior across supported backends. `Flex` can share a layout contract because each backend can measure native children under constraints and place them according to the same direction, spacing, and alignment rules. Each backend still owns its views and runs layout in its native pass.

Before adding a common API, require all three:

1. A concrete use case on multiple platforms. Show what the caller can do with the same code and identify where native behavior differs.
2. A documented contract covering inputs, observable updates, ownership, cleanup, errors, and the supported targets. Specify which details each backend decides.
3. Tests for every supported backend. Exercise the shared contract and check native behavior at the integration boundary, including updates and disposal where relevant.

For support limited to a set of backends, use a capability trait and gate the facade accordingly. For example, `SystemTrayPlatform` limits tray support to implementing platforms, and `kale::cfg_desktop!` gates desktop call sites. Use target and feature gates for backend-specific code. When availability depends on the running OS, host, or service, check it at runtime and document how callers can respond. For example, `ActivityResultLauncher::start_for_result` returns `io::ErrorKind::Unsupported` when the host lacks the required Android library support.

## Non-Goals

The framework is not trying to become:

- A virtual-DOM renderer.
- A React Native-style system with a separate shadow layout tree.
- A full Compose clone with arbitrary rendering, gesture, and semantics modifiers on every node.
- A framework where every logical concept must be represented as a visible native view.

## What We Borrow From Other Systems

### SolidJS

SolidJS is the primary architectural inspiration:

- fine-grained reactive updates
- explicit dataflow
- direct ownership of live UI objects
- minimal hidden runtime structure

This is the strongest philosophical constraint on the design.

### Flutter

Flutter is a useful reference for parent-driven layout semantics:

- parent offers constraints
- child measures within those constraints
- parent decides final placement

These semantics are compatible with this framework even if the public API does not resemble Flutter's wrapper-heavy widget style.

### Jetpack Compose

Compose is primarily an API ergonomics reference, not a runtime model reference.

Compose-style modifier syntax may be a good fit when it compiles down to plain layout or view metadata on a child. That is especially true for:

- padding
- alignment
- sizing
- flex or weight-style parent data

Compose is a weaker fit when a modifier would require hidden wrapper views, a separate rendering subsystem, or generic gesture/drawing infrastructure on every node.

### React Native

React Native is a useful comparison point, but not the target architecture.

Its shared widget vocabulary is relevant, but its shadow-tree-plus-Yoga layout architecture is not aligned with the goals above. If choosing between direct native view ownership and a detached layout tree, prefer direct native view ownership.

## Implications For Public API Design

### Widget Model

The preferred model is:

- visible widgets map 1:1 to native views or native container views
- layout-only concepts should avoid becoming standalone public widgets when they can be represented as metadata
- logical components remain valid for control flow, composition, and reactive orchestration

Examples of logical components that still make sense:

- `Show`
- `Switch`
- `Match`
- async/resource composition helpers
- list/recycling abstractions

### Layout API

The runtime layout principle does not need to change if the public API changes.

It is acceptable to keep a parent-driven layout model while exposing a more Compose-like surface. For example:

- current wrapper form: `Padding { child: ... }`
- possible future form: `child.modifier(Modifier::new().padding(...))`

These are different API surfaces over the same core idea: child layout metadata consumed by the parent during measurement and placement.

### Viewport Geometry: Safe Areas and Content Bounds

The native hosts for windows, navigation screens, and tab pages own safe-area layout. By default they reserve the system UI that overlaps their viewport and give their content the resulting bounds. Flex and Stack lay out those bounds with the application's usual spacing, so the same screen can move between hosts and platforms.

Edge-to-edge is a host-level opt-in. `CONTENT_INSETS` reports the remaining system UI overlap at the nearest host's content viewport in logical pixels. A host derives it from native geometry after accounting for space already reserved by its ancestors and by its own safe-area layout. This lets nested hosts and native navigation chrome handle each edge once, including when the viewport changes size. `WINDOW_INSETS` remains window-relative for consumers that need the window's geometry.

Keyboard overlap is reported separately so screens can choose how to respond. Where the keyboard covers a system bar on the same edge, use the larger remaining overlap when applying padding for both.

Live viewport bounds (`CONTENT_BOUNDS`) belong to the same host layer rather than to ad-hoc app probes:

- A native host reports its safe-area-adjusted content size in logical pixels so screens can switch between compact and wide layouts across desktop resize, tablet split-screen, and mobile rotation.
- **Never publish layout-derived viewport signals synchronously inside a native layout pass.** Native hosts coalesce geometry changes and publish after native layout completes (and on AppKit, outside active live-resize tracking), preventing structural component switches from tearing down live native collections or scroll hosts mid-layout.
- Keep durable screen state (active folder, selection, loaded data, and `ListState`) above adaptive layout branches so crossing a breakpoint reuses state instead of refetching or resetting user context.

### Modifier Direction

Modifier-style APIs are desirable only when they lower directly into existing metadata or parent-data concepts.

Good candidates:

- padding
- align
- width / height / size
- min / max size constraints (`min_width`, `max_width`, `min_height`, `max_height`)
- flex / weight / expand

High-risk candidates:

- arbitrary background drawing
- generic clickable / gesture modifiers
- clipping, overlays, or visual effects that require additional rendering layers

Those higher-risk APIs should not be adopted casually if they compromise the direct-native-view model.

### Adaptive Navigation and Platform Chrome

When a platform provides a strongly idiomatic structural container—such as an Android leading-edge `DrawerLayout` or Material `BottomSheetDialog`, an Apple sidebar or split view, or a WinUI `NavigationView`—do not approximate it with a lowest-common-denominator `Stack` overlay. Fake overlays routinely break focus containment, background assistive-technology isolation, RTL mirroring, and platform Back/Escape priority.

Instead:

- Standardize shared primitives where cross-platform semantics are uniform (layout constraints, live `CONTENT_BOUNDS`, `Pressable` enabled/selected states, semantic theme roles, selectable read-only text, and screen-level toolbar actions).
- Pair those primitives with native host integrations and documented platform recipes where OS navigation chrome diverges, driven by the same shared reactive app state.

## Preferred Mental Model

The intended mental model is:

- the component tree is real
- visible widgets own real native views
- signals update those views directly
- parents lay out children using explicit reactive metadata
- native interop participates in the same system as built-in widgets

The framework should feel closer to "SolidJS for native views" than to "React Native in Rust".

## Guidance For Future Changes

When evaluating a new abstraction, ask:

1. Does this preserve direct fine-grained updates to real native views?
2. Does this avoid introducing a hidden intermediate tree?
3. Which native use case does this serve, and which backends can meet its contract?
4. Does this abstraction compile down to metadata, or does it secretly require a new runtime subsystem?
5. Does this make native layout participation clearer or more obscure?

If a proposal improves syntax but weakens those properties, it is likely moving away from the framework's intended direction.

## Related Decisions

- [Packaging and Crate Layout Decision](./packaging-and-crate-layout.md) — native companion packaging via Cargo metadata and why Kale keeps its current crate boundaries for now.
