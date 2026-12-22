# Native Escape Hatches (`NativeView`, `Prop`, `mount_view`, `HostedView`)

## Accessing Platform Backends

`kale::platform` exposes the active target's backend module:

| Target | Module | Base View Handle (`NativeViewHandle`) |
|---|---|---|
| macOS (default) | `kale::platform::appkit` | `Retained<NSView>` |
| iOS | `kale::platform::uikit` | `Retained<UIView>` |
| Android | `kale::platform::android` | `JavaObject` (`android.view.View`) |
| Linux / macOS (`gtk` feature) | `kale::platform::gtk` | `gtk4::Widget` |
| Windows | `kale::platform::winui` | WinUI `UIElement` |

## 1. Wrapping a Native View Inside Kale UI (`NativeView`)

Every Kale container (`Window`, `Flex`, `Stack`) provides a `NativeViewRegistry<BaseView>` under `<Backend as Platform>::native_view_registry_key()`.

```rust
use kale_ui_core::Prop; // or via kale::widgets / kale_ui_core::Prop
use kale::widgets::{Modifier, NativeView, Platform, WithModifier};
```

### `NativeView::from_parts` & `Prop`
```rust
#[cfg(all(target_os = "macos", not(feature = "gtk")))]
pub fn custom_nsview(
    tooltip: impl Signal<Value = String> + 'static,
) -> impl Component + WithModifier {
    use kale::platform::appkit::platform::AppKit;
    use kale_ui_core::Prop;

    const TOOLTIP_PROP: Prop<AppKit, Retained<MyNSView>, String> =
        Prop::new(|view, text| {
            // apply `text` to `view` on the main thread
            // if this changes natural size, call the backend's layout invalidator
        });

    NativeView::from_parts(
        |_ctx| create_my_nsview(),             // FnOnce(&mut SetupContext) -> N
        |v| v.into_super(),                    // fn(N) -> BN
        |_view, _scope| {},                    // FnMut(&mut N, &ReactiveScope) post-update hook
        Modifier::new(),
        AppKit::native_view_registry_key(),
    )
    .bind(TOOLTIP_PROP, tooltip)
}
```

Key behaviors of `NativeView`:
- Registers the view + `Modifier` in the nearest parent `NativeViewRegistry` during setup.
- Automatically binds any `Accessibility` modifier on the base view.
- Unregisters and removes the view from its parent on `ComponentScope` disposal.
- Implements `WithModifier` and `Component`, so it drops directly into `Flex::with_child(...)`, `Stack::child(...)`, `Show`, `NavigationStack`, or `LazyList`.
- `Prop::bind` runs the setter in an effect on every upstream change; `Prop::bind_if_changed` skips calling the setter when the value compares equal (`Clone + PartialEq`).
- **Layout invalidation:** If a prop changes a view's intrinsic/natural size, invalidate enclosing containers (for example `kale::platform::appkit::ui::flex::invalidate_layout` on AppKit, `requestLayout` on Android, `queue_resize` on GTK, `InvalidateMeasure` on WinUI).

## 2. Embedding Kale UI in an Existing Native App (`mount_view`)

Always call `mount_view` on the platform's UI / main thread.

| Platform | Signature |
|---|---|
| **macOS (AppKit)** | `kale::platform::appkit::mount_view(parent: &NSView, setup: impl FnOnce(&mut SetupContext)) -> MountedView` |
| **iOS (UIKit)** | `kale::platform::uikit::mount_view(parent: &UIView, setup: impl FnOnce(&mut SetupContext)) -> MountedView` |
| **Android** | `kale::platform::android::mount_view(activity: JavaObject, parent: ContentFrame, setup: impl FnOnce(&mut SetupContext)) -> MountedView` |

Lifecycle rules for `MountedView`:
- **Ownership:** Keep `MountedView` stored in your host object/controller/Activity. Dropping `MountedView` disposes the entire reactive subtree and removes the mounted views from `parent`.
- **Host events:** Forward foreground/background transitions with `mounted.set_lifecycle(AppLifecycle::Active | Inactive | Background)` (and `mounted.set_color_scheme(...)` on Android).

## 3. Hosting Subtrees Inside Native Containers (`HostedView` & Split Views)

`kale::widgets::HostedView<V>` mounts a component subtree into a private single-root `NativeViewRegistry<V>` and exposes `.view() -> Option<V>` (disposing the subtree on drop). Wrap dynamic subtrees in a stable container such as `Flex` so the hosted container always sees one root view.

Common native split-host recipes sharing one reactive `App` context:
- **Apple (`UISplitViewController` / `NSSplitViewController`):** Mount each column's Kale subtree via `mount_view` or `HostedView`, sharing the same signals from root context; updating a selection signal in the sidebar updates the detail column in place.
- **GTK 4 (`gtk4::Paned` / `AdwOverlaySplitView`):** Attach Kale sidebar and detail `gtk4::Widget`s to `start_child`/`end_child` (or `sidebar`/`content`).
- **WinUI 3 (`NavigationView`):** Drive `MenuItems` from shared signals and host the Kale content subtree inside `NavigationView::Content`.
- **Android (`DrawerLayout` + tablet pane):** Use built-in `NavigationDrawer` on compact widths and swap to a multi-pane `Flex` above `CONTENT_BOUNDS.width >= 960.0`.
