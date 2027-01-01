# Native Views and Hosts

Start with the view you need and who creates it.

1. **Your app supplies a control.** Use the backend’s `native_view` factory to mount it inside a Kale UI `Flex` or `Stack`. For example, your app can supply an `MKMapView` ([#166](https://github.com/cloudwalkerlabs/kale/issues/166)).
2. **Kale creates the control.** [Customize a built-in button](#customizing-a-built-in-button) with a typed property or a component-scoped observer.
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

## Customizing a Built-in Button

Keep the title, action and layout in the shared screen. Pass the finished `Button` to a small platform function before mounting it. The [shared example](../../../kale/examples/button_customization/main.rs) uses `customize(button, shortcut)` on every target. Its fallback returns the button unchanged. The [AppKit module](../../../kale/examples/button_customization/appkit.rs) adds a reactive keyboard shortcut.

```rust
use kale::prelude::*;
use objc2::rc::Retained;
use objc2_app_kit::{NSButton, NSEventModifierFlags};
use objc2_foundation::NSString;

const KEY: kale::Prop<(), Retained<NSButton>, bool> = kale::Prop::new(|button, enabled| {
    button.setKeyEquivalentModifierMask(NSEventModifierFlags::Command);
    button.setKeyEquivalent(&NSString::from_str(if enabled { "a" } else { "" }));
});

fn customize(button: Button, shortcut: StoredSignal<bool>) -> Button {
    button.bind(KEY, shortcut)
}
```

Run `cargo run -p kale --example button_customization` on macOS. Toggle the shortcut and press ⌘A to trigger the same action as clicking Archive. The count updates the title. Use `cargo run -p kale --example button_customization -- --check` to verify the live control, bindings and observer cleanup through a `Show` unmount and remount.

### Property timing and layout

Among built-in widgets, `Button` exposes these methods on the concrete backend type. The portable `Button` trait stays independent of native handles.

| Backend | Target of `Prop` | `on_setup` | After a size change |
|---|---|---|---|
| AppKit | `Retained<NSButton>` | Yes | `appkit::invalidate_layout(button)` |
| UIKit | `Retained<UIButton>` | — | `uikit::invalidate_layout(button)` |
| Android | `android::ButtonView` | Yes | `button.call_void("requestLayout", "()V", &[])` |
| GTK | `gtk4::Button` | — | `button.queue_resize()` |
| WinUI | `Microsoft.UI.Xaml.Controls.Button` | — | `button.InvalidateMeasure()` |

Kale creates the button and installs its click handler on the UI thread. It registers the control with the nearest container and binds accessibility and tooltip modifiers. For a text-only button, the initial title precedes caller bindings. Each `bind` setter receives a shared reference to the typed handle and the current signal value. It runs during setup in binding order and again when its dependencies change.

Button setup then applies role styling, including the primary accent from the explicit color or enclosing theme, and sets up combined title and icon content when present. These steps can overwrite an earlier setter. Later title, icon, theme and enabled updates still run. Choose a property that Kale leaves to the app, such as the key equivalent, and keep the native click target intact. If a setter affects natural size, request layout in that setter so the parent can measure again.

### Observers and cleanup

On AppKit and Android, `button.on_setup(|ctx, view| ...)` runs once per mount on the UI thread after initial content, styling and bindings. Multiple callbacks run in registration order. The handle is borrowed for the callback and points to the same control as the property setters. Layout may still be pending. Because `ctx` is `&mut SetupContext`, you can also bind a `Prop` after initial styling (`prop.bind(ctx, view.clone(), signal)`). Register observer removal with `ctx.on_cleanup` and clone the handle if removal needs it. Cleanup can run after the parent has detached the control. Keep native access on the UI thread.

The AppKit check observes `NSViewFrameDidChangeNotification` for just the mounted button and removes the observer token on disposal. On Android, a `ButtonView` wraps a JNI global reference. Clone it for cleanup and use the same listener object for registration and removal. This [Android caller](../../../kale/tests/native_view.rs) takes a factory for an app-supplied `android.text.TextWatcher`.

```rust
use jni::objects::JValue;
use kale::platform::android::JavaObject;
use kale::prelude::*;

fn watch(button: Button, make_watcher: impl FnOnce() -> JavaObject + 'static) -> Button {
    button.on_setup(move |ctx, view| {
        let watcher = make_watcher();
        let signature = "(Landroid/text/TextWatcher;)V";
        view.call_void("addTextChangedListener", signature, &[JValue::Object(watcher.as_obj())]);
        let view = view.clone();
        ctx.on_cleanup(move || {
            view.call_void("removeTextChangedListener", signature, &[JValue::Object(watcher.as_obj())]);
        });
    })
}
```

---

## Hosting a pane inside a Kale app

Use the platform's `mount_pane` inside a native container when a child needs the space assigned to that pane. It mounts the child in the parent's reactive scope and returns a `HostedView` with a stable native root. On the UI thread, attach `pane.view().unwrap()` to the container and give it the full content rectangle. Keep the handle—and the view reference you attached—while the pane is mounted, because disposing the parent clears child views before running the parent's cleanup. Detach the view and drop the handle on removal to dispose the subtree and cancel pending updates.

```rust
// In an AppKit native_view factory with an NSSplitView.
let pane = kale::platform::appkit::mount_pane(&ctx.scope(), ctx.component_id(), reader);
let view = pane.view().unwrap();
split.addArrangedSubview(&view);
ctx.on_cleanup(move || {
    split.removeArrangedSubview(&view);
    view.removeFromSuperview();
    drop(pane);
});
```

On Android, call `kale::platform::android::mount_pane(&ctx.scope(), ctx.component_id(), false, reader)`. For a vertical `LinearLayout` with a toolbar, give the pane match-parent width, zero height and weight 1. The toolbar is outside the reader's viewport.

- `CONTENT_BOUNDS` starts at zero until the first nonempty layout. It reports the latest content size in points on AppKit and dp on Android. The host coalesces updates after layout. AppKit waits for the default run-loop mode so a breakpoint can safely change the view hierarchy after divider tracking.
- `CONTENT_INSETS` is zero on AppKit. Android clips system insets to the pane's position in the window. With `false`, the host reserves the remaining system bars and cutout and reports any remaining keyboard overlap. With `true`, the pane extends to its assigned edges and reports the remaining system UI overlap for the app to handle.
- `WINDOW_INSETS` stays inherited from the window. A plain `HostedView::new` supplies only a private view registry and inherits all three contexts, including their absence when the parent supplies none.

The [mail demo](../../../examples/mail-demo/README.md) keeps selection and list state above the panes so the sidebar and reader can adapt independently.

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
