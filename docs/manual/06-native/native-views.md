# Native Views and Hosts

Start with the view you need and who creates it.

1. **Your app supplies a control.** Use the backend’s `native_view` factory to mount it inside a Kale UI `Flex` or `Stack`. For example, your app can supply an `MKMapView` ([#166](https://github.com/cloudwalkerlabs/kale/issues/166)).
2. **Kale creates the control.** Use the widget's typed bindings where available. On AppKit, `Button::bind` accepts a `Prop` targeting the button's `Retained<NSButton>`. You can bind an additional property while keeping the button's title, action, and layout modifier ([#170](https://github.com/cloudwalkerlabs/kale/issues/170)).
3. **Your app already has a native host.** Use [`mount_view`](#embedding-kale-ui-inside-an-existing-native-app-mount_view) to add a Kale UI subtree to an existing AppKit, UIKit, or Android view hierarchy.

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

## Embedding a Native View Inside Kale UI

On macOS, run the [AppKit example](../../../kale/examples/native_view/appkit.rs) from the repository root.

```sh
cargo run -p kale --example native_view
```

Click the native button to change its title and width. Hide it, then show it again. The new button picks up the current count because the signal lives outside `Show`. Each click increments it once.

The factory creates the `NSButton` on the main thread. The button's target calls back into Rust, and `button::on_action` keeps that target alive until the component's cleanup removes it. The title binding runs after registration and invalidates the enclosing layout when the text changes.

```rust
use kale::platform::appkit::{button, native_view};
use kale::prelude::*;
use objc2_app_kit::NSButton;
use objc2_foundation::MainThreadMarker;

fn counter(clicks: StoredSignal<u32>) -> impl Component {
    let title = clicks.clone().map_value(|n| format!("Clicks: {n}"));
    native_view(move |ctx| {
        let button = NSButton::new(MainThreadMarker::new().unwrap());
        button::on_action(ctx, &button, move || clicks.update(clicks.read() + 1));
        button
    })
    .bind(button::PROP_TITLE, title)
    .modifier(Modifier::new().height(32usize))
}
```

Add the native SDK bindings to your app's target-specific dependencies. The [example manifest](../../../kale/Cargo.toml) lists the AppKit dependencies under macOS dev-dependencies. For a shared app, gate this module with `#[cfg(all(target_os = "macos", not(feature = "gtk")))]` if your app forwards the `gtk` feature to Kale.

To check the example without opening a window, run `cargo run -p kale --example native_view -- --check`. It measures the button in both Flex and Stack, clicks it, unmounts it through `Show`, and checks the old target and the new button after remounting.

### Using the factory on each backend

Use `kale::platform::<backend>::native_view(|ctx| ...)` with the backend for your target. The [facade callers](../../../kale/tests/native_view.rs) show a button on each platform.

| Backend | Factory return value | Registry view |
|---|---|---|
| `appkit` | `Retained<NSView>` or a retained subclass such as `Retained<NSButton>` | `Retained<NSView>` |
| `uikit` | `Retained<UIView>` or a retained subclass such as `Retained<UIButton>` | `Retained<UIView>` |
| `android` | A `JavaObject` holding a global reference to an Android view, or a typed wrapper convertible to `JavaObject` | `JavaObject` |
| `gtk` | A `gtk4::Widget` or a widget subclass | `gtk4::Widget` |
| `winui` | A XAML `UIElement` or a control such as `Button` | `UIElement` |

On Android, read `ctx.use_context(&android::ACTIVITY)` inside the factory to get the current host. Create a new view for that activity on each mount. See [Android integration](../../android.md) for JNI details.

The factory runs once per mount. Kale registers the view with the nearest container, applies the default modifier unless you supply one, and removes the view when the component is disposed. Use `ctx.on_cleanup` to disconnect any native listeners you install, including when another object retains the view.

The resulting `NativeView` keeps your concrete handle for `.bind(prop, signal)`. Define a `kale::Prop<(), Handle, Value>` with `Prop::new` for a custom setter. On AppKit and UIKit, call the backend's `invalidate_layout(view)` after changing a property's natural size so Flex and Stack measure it again.

For custom integrations, `NativeView::from_parts` still accepts a base-view conversion, an update hook, a modifier, and a registry key.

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
