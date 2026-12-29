# Native Views and Hosts

Start with the view you need and who creates it.

1. **Your app supplies a control.** Use `NativeView` to mount it inside a Kale UI `Flex` or `Stack`. For example, your app can supply an `MKMapView` ([#166](https://github.com/cloudwalkerlabs/kale/issues/166)).
2. **Kale creates the control.** Use the widget's typed bindings where available. On AppKit, `Button::bind` accepts a `Prop` targeting the button's `Retained<NSButton>`. You can bind an additional property while keeping the button's title, action, and layout modifier ([#170](https://github.com/cloudwalkerlabs/kale/issues/170)).
3. **Your app already has a native host.** Use `mount_view` to add a Kale UI subtree to an existing AppKit, UIKit, or Android view hierarchy.

---

## Where the Views Live

```mermaid
flowchart LR
    subgraph InReactive["Native inside Kale UI"]
        RFlex["Kale UI Flex"] --> NView["NativeView<Base, MyNativeView>\nregisters with NativeViewRegistry"]
        NView --> Sig["Kale UI Props bound via Prop::bind"]
    end

    subgraph InNative["Kale UI inside Native"]
        Host["Existing AppKit / UIKit / Android View"] --> MV["mount_view(parent, setup)\n→ MountedView (disposes on Drop)"]
        MV --> RTree["Kale UI Component Subtree"]
    end
```

Kale UI views participate in the same native hierarchy and layout pass as the surrounding controls. If you share the screen across platforms, keep the target and feature gates in a small Rust module and pass it the screen's signals and callbacks. See [Choosing an API](../../architecture-principles.md#choosing-an-api) for an example.

---

## Embedding a Native View Inside Kale UI (`NativeView`)

Every Kale UI container (`Flex`, `Stack`, `Window`) provides a `NativeViewRegistry<BaseView>` in context under `DefaultPlatform::native_view_registry_key()`.

Use `NativeView::from_parts(...)` to wrap any native view so it:
1. Creates the native view during `setup`.
2. Registers itself (with its `Modifier`) into the nearest parent `NativeViewRegistry`.
3. Binds reactive signals directly to native setters via `.bind(prop, signal)`.
4. Automatically removes itself from the parent view on component disposal.

This AppKit sketch assumes your app defines `create_my_custom_nsview` and a typed `TOOLTIP` property. The `gtk` feature gate assumes your app forwards that feature to Kale.

```rust
use kale::prelude::{Component, Signal, WithModifier};

#[cfg(all(target_os = "macos", not(feature = "gtk")))]
pub fn custom_nsview(
    tooltip: impl Signal<Value = String> + 'static,
) -> impl Component + WithModifier {
    use kale::platform::appkit::platform::AppKit;
    use kale::widgets::{Modifier, NativeView, Platform};

    // Define a native view component using AppKit's registry key
    NativeView::from_parts(
        |_ctx| create_my_custom_nsview(),        // creates N (Retained<MyNSView>)
        |v| v.into_super(),                      // converts N -> Retained<NSView>
        |_view, _scope| {},                      // optional post-update hook
        Modifier::new(),
        AppKit::native_view_registry_key(),
    )
    .bind(TOOLTIP, tooltip)
}
```

Because `NativeView` implements `WithModifier` and `Component`, you can drop `custom_nsview(...)` straight into any `Flex::with_child(...)` or `Stack::child(...)`, apply `.modifier(Modifier::new().sized(300, 200))`, and toggle it with `Show` — just like a built-in widget.

### Accessing Platform Backends
`kale::platform` exposes the active backend module based on your compile target:
- `kale::platform::appkit` (macOS, default)
- `kale::platform::uikit` (iOS)
- `kale::platform::android` (Android)
- `kale::platform::gtk` (Linux, or macOS with `gtk` feature)
- `kale::platform::winui` (Windows)

---

## Embedding Kale UI Inside an Existing Native App (`mount_view`)

If you already have a native macOS, iOS, or Android app and want to host a Kale UI subtree inside one of your existing views, call `mount_view` on the native main thread:

| Platform | Function | Parent argument |
|---|---|---|
| **macOS (AppKit)** | `kale::platform::appkit::mount_view(parent, setup)` | `&NSView` |
| **iOS (UIKit)** | `kale::platform::uikit::mount_view(parent, setup)` | `&UIView` (e.g., a `UIViewController`'s `.view`) |
| **Android** | `kale::platform::android::mount_view(activity, parent, setup)` | `JavaObject` (`Activity`) + `ContentFrame` (around a `FrameLayout`) |

`mount_view` returns a **`MountedView`** handle:
- **Keep `MountedView` alive** for as long as the hosted UI should remain on screen. Dropping it disposes the reactive scope and removes the mounted views from the parent cleanly.
- **Forward lifecycle events** from your native host using `mounted.set_lifecycle(AppLifecycle::Active | Inactive | Background)` (and `mounted.set_color_scheme(...)` on Android).

---

**Next:** [Building, Ejecting & Platform Setup →](./ejecting-and-packaging.md)
