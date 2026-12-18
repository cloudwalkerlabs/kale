# Native Escape Hatches

Cross-platform abstractions cover the common 80% of an app. For the remaining 20% — a native map (`MKMapView` / Google Maps), a WebView, a video player, a Metal/Vulkan canvas, or adopting Speck UI incrementally inside an existing native app — Speck UI provides **two first-class escape hatches**:

1. **Native inside Speck UI:** Embed any platform-native view inside a Speck UI `Flex` or `Stack` via `NativeView` and `speck_ui::platform::*`.
2. **Speck UI inside Native:** Mount a Speck UI subtree inside an existing AppKit, UIKit, or Android view hierarchy via `mount_view`.

---

## How Both Directions Work

```mermaid
flowchart LR
    subgraph InReactive["1. Native inside Speck UI"]
        RFlex["Speck UI Flex"] --> NView["NativeView<Base, MyNativeView>\nregisters with NativeViewRegistry"]
        NView --> Sig["Speck UI Props bound via Prop::bind"]
    end

    subgraph InNative["2. Speck UI inside Native"]
        Host["Existing AppKit / UIKit / Android View"] --> MV["mount_view(parent, setup)\n→ MountedView (disposes on Drop)"]
        MV --> RTree["Speck UI Component Subtree"]
    end
```

Because Speck UI views are real platform views, native escape hatches live directly in the same view hierarchy and layout pass with no bridge layer. Gate platform-specific code with `#[cfg(target_os = ...)]`, and wrap it behind a small trait or component boundary if you want the surrounding screen to stay unit-testable in `MockPlatform`.

---

## 1. Embedding a Native View Inside Speck UI (`NativeView`)

Every Speck UI container (`Flex`, `Stack`, `Window`) provides a `NativeViewRegistry<BaseView>` in context under `DefaultPlatform::native_view_registry_key()`.

Use `NativeView::from_parts(...)` to wrap any native view so it:
1. Creates the native view during `setup`.
2. Registers itself (with its `Modifier`) into the nearest parent `NativeViewRegistry`.
3. Binds reactive signals directly to native setters via `.bind(prop, signal)`.
4. Automatically removes itself from the parent view on component disposal.

Conceptual sketch (macOS AppKit example):

```rust
#[cfg(all(target_os = "macos", not(feature = "gtk")))]
pub fn custom_nsview(
    tooltip: impl Signal<Value = String> + 'static,
) -> impl Component {
    use speck_ui::platform::appkit::platform::AppKit;
    use speck_ui::widgets::{Modifier, NativeView, Platform};

    // Define a native view component using AppKit's registry key
    NativeView::from_parts(
        |_ctx| create_my_custom_nsview(),        // creates N (Retained<MyNSView>)
        |v| v.into_super(),                      // converts N -> Retained<NSView>
        |_view, _scope| {},                      // optional post-update hook
        Modifier::new(),
        AppKit::native_view_registry_key(),
    )
    // Optionally bind reactive props with `.bind(MY_PROP, tooltip)`
}
```

Because `NativeView` implements `WithModifier` and `Component`, you can drop `custom_nsview(...)` straight into any `Flex::with_child(...)` or `Stack::child(...)`, apply `.modifier(Modifier::new().sized(300, 200))`, and toggle it with `Show` — just like a built-in widget.

### Accessing Platform Backends
`speck_ui::platform` exposes the active backend module based on your compile target:
- `speck_ui::platform::appkit` (macOS, default)
- `speck_ui::platform::uikit` (iOS)
- `speck_ui::platform::android` (Android)
- `speck_ui::platform::gtk` (Linux, or macOS with `gtk` feature)
- `speck_ui::platform::winui` (Windows)

---

## 2. Embedding Speck UI Inside an Existing Native App (`mount_view`)

If you already have a native macOS, iOS, or Android app and want to host a Speck UI subtree inside one of your existing views, call `mount_view` on the native main thread:

| Platform | Function | Parent argument |
|---|---|---|
| **macOS (AppKit)** | `speck_ui::platform::appkit::mount_view(parent, setup)` | `&NSView` |
| **iOS (UIKit)** | `speck_ui::platform::uikit::mount_view(parent, setup)` | `&UIView` (e.g., a `UIViewController`'s `.view`) |
| **Android** | `speck_ui::platform::android::mount_view(activity, parent, setup)` | `JavaObject` (`Activity`) + `ContentFrame` (around a `FrameLayout`) |

`mount_view` returns a **`MountedView`** handle:
- **Keep `MountedView` alive** for as long as the hosted UI should remain on screen. Dropping it disposes the reactive scope and removes the mounted views from the parent cleanly.
- **Forward lifecycle events** from your native host using `mounted.set_lifecycle(AppLifecycle::Active | Inactive | Background)` (and `mounted.set_color_scheme(...)` on Android).

---

**Next:** [Building, Ejecting & Platform Setup →](./ejecting-and-packaging.md)
