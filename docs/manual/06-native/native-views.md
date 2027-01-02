# Native Views and Hosts

Start with the view you need and who creates it.

1. **Your app supplies a control.** Use the backend’s `native_view` factory to mount it inside a Kale UI `Flex` or `Stack`. For example, your app can supply an `MKMapView` ([#166](https://github.com/cloudwalkerlabs/kale/issues/166)).
2. **Kale creates the control.** Customize a built-in [button](#customizing-a-built-in-button) or [AppKit `TextInput`](#customizing-a-built-in-textinput-appkit) with a typed property or a component-scoped observer.
3. **Your app already has a native host.** Use [`mount_view`](#embedding-kale-ui-inside-an-existing-native-app-mount_view) to add a Kale UI subtree to an existing AppKit, UIKit, Android, GTK 4, or WinUI 3 view hierarchy.

---

## Where the Views Live

```mermaid
flowchart LR
    subgraph InReactive["Native inside Kale UI"]
        RFlex["Kale UI Flex"] --> NView["NativeView<Base, MyNativeView>\nregisters with NativeViewRegistry"]
        NView --> Sig["Kale UI Props bound via Prop::bind"]
    end

    subgraph InNative["Kale UI inside Native"]
        Host["Existing AppKit / UIKit / Android / GTK 4 / WinUI 3 View"] --> MV["mount_view(parent, setup)\n→ MountedView (disposes on Drop)"]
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

### Android toolbar clicks

Set the navigation icon and its accessible description on the native toolbar. Register the click with the component that owns the reader so closing the reader releases its callback.

```rust
use kale::platform::android::{JavaObject, register_scoped_click_listener};
use kale::prelude::SetupContext;

fn bind_back(ctx: &SetupContext, toolbar: &JavaObject, close: impl Fn() + 'static) {
    toolbar.set_text("setNavigationContentDescription", "Back to message list");
    register_scoped_click_listener(ctx, toolbar, "setNavigationOnClickListener", close);
}
```

Call this on the Android UI thread. The setter must take one `View.OnClickListener` and return void. Use `setOnClickListener` for a regular view. A missing or incompatible setter causes a panic.

Each registration replaces the listener in that slot. The component owns its Rust closure until cleanup, even if a later registration replaces it. Cleanup releases only that closure. A toolbar retained by the host can still hold the Java listener, which ignores clicks after release. Disposing an earlier component leaves the newer listener active. Register again on remount.

The [Android mail host](../../../examples/mail-demo/src/host/android.rs) reads the theme's `homeAsUpIndicator` and calls the same close command from the toolbar and the separate system Back handler.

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

## Customizing a Built-in TextInput (AppKit)

Keep [`TextEditor`](../03-ui/text-input.md), shared editing commands, and accessory views in the portable screen. Pass the `TextInput` to a target-gated module before mounting it, as the [JMAP composer](../../../demos/jmap-client/src/compose.rs) does with its [AppKit geometry observer](../../../demos/jmap-client/src/compose/appkit.rs).

```rust
use block2::RcBlock;
use kale::prelude::*;
use objc2::rc::Retained;
use objc2_app_kit::{NSTextView, NSViewFrameDidChangeNotification};
use objc2_foundation::{NSNotification, NSNotificationCenter};
use std::ptr::NonNull;

fn observe_editor_size(input: TextInput, size: StoredSignal<Option<(u32, u32)>>) -> TextInput {
    input.on_setup(move |ctx, text_view: &Retained<NSTextView>| {
        let publish = move |view: &NSTextView| {
            let frame = view.frame().size;
            if frame.width > 0.0 || frame.height > 0.0 {
                size.update_if_changes(Some((
                    frame.width.round().max(0.0) as u32,
                    frame.height.round().max(0.0) as u32,
                )));
            }
        };
        publish(text_view);
        text_view.setPostsFrameChangedNotifications(true);
        let center = NSNotificationCenter::defaultCenter();
        let callback = RcBlock::new(move |notification: NonNull<NSNotification>| {
            // SAFETY: AppKit posts frame notifications on the main thread.
            let notification = unsafe { notification.as_ref() };
            if let Some(obj) = notification.object()
                && let Ok(view) = obj.downcast::<NSTextView>()
            {
                publish(&view);
            }
        });
        let observer = unsafe {
            center.addObserverForName_object_queue_usingBlock(
                Some(NSViewFrameDidChangeNotification),
                Some(text_view.as_ref()),
                None,
                &callback,
            )
        };
        ctx.on_cleanup(move || unsafe { center.removeObserver(observer.as_ref()) });
    })
}
```

On macOS, run `cargo test -p kale-ui-core --features appkit --test text_input_appkit` and `cargo run --manifest-path demos/Cargo.toml -p jmap-client -- --check` to verify `on_setup` ordering, live geometry observation across signal updates, typing, selection, app-driven edits, edit filters, IME composition, and unmount/remount with a retained old view.

### Setup timing, handle, and cleanup

- **Handle:** `text_input.on_setup(|ctx, text_view| ...)` receives `&Retained<NSTextView>` — the live `NSTextView` backing `TextInput`. Reactive signal updates (font, color, placeholder, enabled/read-only, editor sync, formatting) target that same view without recreating it.
- **Timing:** Callbacks run once per mount on the UI thread, in registration order, after Kale creates the view, installs its delegate, binds properties, and syncs the initial `TextEditor` state. Layout may still be pending, so the view's frame can still be zero until the first layout pass. Kale invalidates layout after setup callbacks finish.
- **Property bindings:** `TextInput` intentionally exposes only `on_setup` rather than a separate `bind` builder; pass `Prop::bind(ctx, text_view.clone(), signal)` inside `on_setup` when a reactive native property is needed.
- **Teardown and remount:** Register observer removal in `ctx.on_cleanup`. Read the view from `notification.object()` or a weak reference to avoid retaining it in the observer block. Kale clears the delegate and sends any still-marked edit through the editor's composition filter before detaching the view and running your cleanup callbacks. A retained old view can no longer edit the shared `TextEditor`. Remounting creates a fresh `NSTextView` and runs `on_setup` again.

### Remaining limits

- **Keep Kale's delegate intact:** AppKit `TextInput` uses its internal `NSTextView` subclass as its own delegate to enforce `TextEditor`'s edit filter, selection filter, and IME composition lifecycle. Replacing `setDelegate` breaks editing and bypasses filters; observe notifications via `NSNotificationCenter` instead.
- **Route text changes through `TextEditor`:** Mutating `NSTextView`'s string or text storage directly bypasses `TextEditor` revisions and edit filters. Use `TextEditor::edit` and `TextEditor::set_selection` for app-driven changes.
- **Avoid Kale-managed properties:** Reactive effects manage font, text and insertion-point colors, editable/selectable flags, `drawsBackground`, `allowsUndo`, and rich `typingAttributes`, and can overwrite native changes to those properties.
- **Avoid layout feedback loops:** `NSViewFrameDidChangeNotification` fires synchronously inside `setFrame:`. Publish rounded geometry through `StoredSignal::update_if_changes` so reactive updates run on the next tick, and ensure the updated accessory does not alter the editor's own frame on every pass.
- **Backend scope:** Only AppKit `TextInput` exposes `on_setup` today. Add the same minimal hook to other backends or widgets only when a concrete native interaction requires it.

---

## Hosting a pane inside a Kale app

Inside a Kale component, use `kale::platform::appkit::host_child` or `kale::platform::android::host_child` on the UI thread. The child shares the parent's reactive scope and inherits its contexts, including bounds and insets. For a native app that needs its own Kale scope and lifecycle, use [`mount_view`](#embedding-kale-ui-inside-an-existing-native-app-mount_view).

The component must register one stable native root. Wrap multiple views or a changing root in a Flex. The returned `HostedView` exposes the root through `view()`. Your container owns attachment, sizing and removal.

```rust
// Inside an AppKit native_view factory with an NSSplitView.
let child = kale::platform::appkit::host_child(ctx, reader);
let view = child.view().expect("reader must register one root");
split.addArrangedSubview(&view);
ctx.on_cleanup(move || {
    split.removeArrangedSubview(&view);
    view.removeFromSuperview();
    drop(child);
});
```

Retain both the handle and the attached view while the child is mounted. Parent disposal clears the child's registry before the parent's cleanup runs. On Android, call `removeView` on the container with the attached view. When replacing a child, detach its view, drop the handle to dispose its effects and listeners, then call `host_child` again.

For a child that needs its own viewport, pass `pane(reader)` on AppKit or `pane(false, reader)` on Android to `host_child`. If you have a scope and parent ID, `mount_pane` provides the same viewport. Give the pane the full content rectangle. In a vertical Android `LinearLayout` with a toolbar, use match-parent width, zero height and weight 1 so the reader starts below the toolbar.

- `CONTENT_BOUNDS` starts at zero until the first nonempty layout. It reports the latest content size in points on AppKit and dp on Android. The host coalesces updates after layout. AppKit waits for the default run-loop mode so a breakpoint can safely change the view hierarchy after divider tracking.
- `CONTENT_INSETS` is zero on AppKit. Android clips system insets to the pane's position in the window. With `false`, the host reserves the remaining system bars and cutout and reports any remaining keyboard overlap. With `true`, the pane extends to its assigned edges and reports the remaining system UI overlap for the app to handle.
- `WINDOW_INSETS` stays inherited from the window. A plain `host_child` inherits all three contexts, including their absence when the parent supplies none.

The [mail demo](../../../examples/mail-demo/README.md) keeps selection and list state above the panes so the sidebar and reader can adapt independently.

---

## Embedding Kale UI Inside an Existing Native App (`mount_view`)

If you already have a native macOS, iOS, Android, GTK 4, or WinUI 3 app and want to host a Kale UI subtree inside one of your existing views, call `mount_view` on the native main thread:

| Platform | Function | Parent argument |
|---|---|---|
| **macOS (AppKit)** | `kale::platform::appkit::mount_view(parent, setup)` | `&NSView` |
| **iOS (UIKit)** | `kale::platform::uikit::mount_view(parent, setup)` | `&UIView` (e.g., a `UIViewController`'s `.view`) |
| **Android** | `kale::platform::android::mount_view(activity, parent, setup)` | `JavaObject` (`Activity`) + `ContentFrame` (around a `FrameLayout`) |
| **Windows (WinUI 3)** | `kale::platform::winui::mount_view(parent, setup)` | `&impl MountContainer` (e.g., `Panel`, `Grid`, `StackPanel`, `Border`, `ContentControl`) |
| **Linux / macOS (GTK 4)** | `kale::platform::gtk::mount_view(parent, setup)` | `&impl MountContainer` (e.g., `gtk4::Box`, `gtk4::Stack`, `gtk4::Frame`, `gtk4::ScrolledWindow`) |

`mount_view` returns a **`MountedView`** handle:
- **Keep `MountedView` alive** for as long as the hosted UI should remain on screen. Dropping it disposes the reactive scope and removes the mounted views from the parent cleanly.
- **Forward lifecycle events** from your native host using `mounted.set_lifecycle(AppLifecycle::Active | Inactive | Background)`. On Android, forward configuration changes with `set_color_scheme`, `set_locale`, and `set_layout_direction`.

### Embedding in an existing Android Activity or Fragment

Apply `io.cloudwalkerlabs.kale.android` in Gradle and initialize Kale from your library's `JNI_OnLoad` with `kale::platform::android::on_load_with_state`. This example uses `jni` 0.22.4 and a `ComponentActivity` named `com.example.HostActivity`. Load the library with `System.loadLibrary` before calling `nativeMount` on the UI thread. For a Fragment, pass the enclosing activity and the Fragment's `FrameLayout`. See [#140](https://github.com/cloudwalkerlabs/kale/issues/140) for subclassing and JNI coexistence.

```rust
use jni::EnvUnowned;
use jni::objects::JObject;
use jni::sys::{JavaVM, jboolean, jint, jlong};
use kale::platform::android::{
    ContentFrame, JavaObject, MountedView, mount_view, on_load_with_state,
    register_scoped_back_handler,
};
use kale::prelude::*;
use std::ffi::c_void;

#[unsafe(no_mangle)]
pub unsafe extern "system" fn JNI_OnLoad(vm: *mut JavaVM, _reserved: *mut c_void) -> jint {
    unsafe { on_load_with_state(vm, |_| {}, |_| {}) }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_example_HostActivity_nativeMount(
    mut env: EnvUnowned,
    activity: JObject,
    container: JObject,
) -> jlong {
    let Some((activity_obj, frame_obj)) = env
        .with_env(|env| -> jni::errors::Result<_> {
            Ok(Some((
                JavaObject::new(env, &activity),
                JavaObject::new(env, &container),
            )))
        })
        .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
    else {
        return 0;
    };
    let mounted = mount_view(activity_obj, ContentFrame(frame_obj), |ctx| {
        register_scoped_back_handler(ctx, || {
            // Return true to consume Back, or false to let the host continue.
            false
        });
        ctx.child(Label::new("Embedded Kale screen"));
    });
    Box::into_raw(Box::new(mounted)) as jlong
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_example_HostActivity_nativeDispatchBack(
    _env: EnvUnowned,
    _activity: JObject,
    handle: jlong,
) -> jboolean {
    if handle == 0 {
        return false;
    }
    unsafe { &*(handle as *const MountedView) }.dispatch_back()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_example_HostActivity_nativeUnmount(
    _env: EnvUnowned,
    _activity: JObject,
    handle: jlong,
) {
    if handle != 0 {
        unsafe { drop(Box::from_raw(handle as *mut MountedView)) };
    }
}
```

#### Forwarding `OnBackPressedDispatcher` without recursive dispatch

`mount_view` never registers its own `OnBackPressedCallback` on your activity. The embedding host stays in charge of dispatcher registration, lifecycle, and deciding which mounted screen receives Back.

In `onCreate`, register the callback with `getOnBackPressedDispatcher().addCallback(this, kaleBackCallback)` and call `mountScreen(container)`. Call `unmountScreen()` in `onDestroy`. On an unhandled press, disable the callback while the dispatcher offers Back to the next callback or finishes the activity. Check the current handle afterward because fallback can remove or replace the screen.

```java
private long mountedHandle;

private native long nativeMount(FrameLayout container);
private native boolean nativeDispatchBack(long handle);
private native void nativeUnmount(long handle);

private final OnBackPressedCallback kaleBackCallback = new OnBackPressedCallback(false) {
    @Override
    public void handleOnBackPressed() {
        long handle = mountedHandle;
        if (handle != 0 && nativeDispatchBack(handle)) {
            return;
        }
        // Disable before delegating so the dispatcher does not re-enter this callback.
        setEnabled(false);
        try {
            getOnBackPressedDispatcher().onBackPressed();
        } finally {
            setEnabled(mountedHandle != 0);
        }
    }
};

private void mountScreen(FrameLayout container) {
    unmountScreen();
    mountedHandle = nativeMount(container);
    kaleBackCallback.setEnabled(mountedHandle != 0);
}

private void unmountScreen() {
    kaleBackCallback.setEnabled(false);
    long handle = mountedHandle;
    mountedHandle = 0;
    nativeUnmount(handle);
}
```

In a `Fragment`, use the activity's dispatcher for both registration and fallback. Register with `requireActivity().getOnBackPressedDispatcher().addCallback(getViewLifecycleOwner(), kaleBackCallback)` in `onViewCreated` and call `unmountScreen()` in `onDestroyView()`.

#### Back dispatch rules and guarantees

- `MountedView::dispatch_back()` uses the same scoped priority as `KaleActivity`. Modal handlers such as `NavigationDrawer` run first, followed by scoped handlers such as `NavigationStack`. Within each group, the most recently registered handler runs first.
- When a handler consumes Back, `dispatch_back()` runs a reactive tick unless one is already underway and returns `true`. If every handler declines or the mount has no handlers, it returns `false`.
- Use `register_scoped_back_handler` inside `mount_view`. The activity-level `register_back_handler` targets the current `KaleActivity` and has no effect when there is no active `KaleActivity`.
- If the host never forwards Back, scoped handlers stay dormant until the owning component or mount is disposed.
- Each mount has its own handlers. Dropping `MountedView` disposes its component tree, removes its views, and releases its handlers. A new mount in the same container starts with a fresh set of handlers.

Run the existing-host fixture build check (and optional device test) from the repository root:

```sh
python3 tests/android-mount-back/check.py
python3 tests/android-mount-back/check.py --serial <adb-serial>
```

### Embedding in an existing GTK 4 application

Run the [GTK host demo](../../../examples/gtk-host-demo/README.md), where an existing `gtk4::Application` owns its `gtk4::ApplicationWindow`, `gtk4::HeaderBar`, `gtk4::Stack` navigation, native sibling widgets, and GLib main loop:

```sh
# Linux
cargo run -p gtk-host-demo
cargo run -p gtk-host-demo -- --check

# macOS (with GTK 4 installed)
cargo run -p gtk-host-demo --features gtk
cargo run -p gtk-host-demo --features gtk -- --check
```

You can also run the backend integration test directly:

```sh
cargo test -p kale-ui-core --features gtk --test gtk_mount_view
```

```rust
use gtk4::prelude::*;
use kale::platform::gtk::mount_view;
use kale::prelude::*;

// Inside an existing gtk4::Application's activate handler or UI callback:
let mounted = mount_view(&pane_box, |ctx| {
    ctx.child(Label::new("Embedded Kale pane"));
});
// Reference the mounted root widget if needed (e.g. for gtk4::Stack):
let _widget: &gtk4::Widget = mounted.widget();
```

#### Containers (`MountContainer`)

GTK 4 has no single universal `add_child` method across containers. `kale::platform::gtk::MountContainer` bridges standard containers without retaining a strong reference to the parent:

- Implemented out of the box for `gtk4::Box`, `gtk4::Stack`, `gtk4::ScrolledWindow` (including its implicit internal `gtk4::Viewport`), `gtk4::Frame`, `gtk4::Window`, `gtk4::ApplicationWindow`, `gtk4::Overlay`, `gtk4::Viewport`, `gtk4::AspectFrame`, `gtk4::Revealer`, `gtk4::Expander`, and `gtk4::Popover`.
- For multi-slot containers (`gtk4::Paned`, `gtk4::Grid`, `gtk4::Notebook`) or third-party containers (such as `libadwaita`), either wrap the slot in a `gtk4::Box` or implement `MountContainer` on a thin wrapper struct whose returned detach closure holds only `WeakRef`s.

#### Ownership, UI-thread rules, lifecycle, and teardown

- **UI thread:** `mount_view` must be called on the GTK main thread after GTK is initialized (`gtk4::is_initialized_main_thread()`), and panics otherwise. `MountedView` is `!Send` and `!Sync`, so it is owned and dropped on the GTK main thread. Background worker threads (such as async resources or Tokio tasks) may still wake the scope's `Waker`; wakes post `glib::idle_add_once` onto the host's default GLib `MainContext` and become no-ops after disposal.
- **Host application reuse:** `mount_view` never creates a `gtk4::Application`, never initializes GTK, and never calls `app.quit()` or `stop_app()`. Dropping `MountedView` removes only Kale's host widget (`KaleViewportHost`), leaving sibling native widgets and the host application running.
- **Lifecycle forwarding:** `APP_LIFECYCLE` starts at `AppLifecycle::Inactive`. Forward host window state with `mounted.set_lifecycle(...)` (for example from `is-active` and `visible` notifications on your `gtk4::ApplicationWindow`). Moving to `AppLifecycle::Background` flushes reactive effects synchronously before returning.
- **Visibility vs. unmounting:** Hiding the pane or switching away in a `gtk4::Stack` keeps the widget parented and the reactive tree alive. Dropping `MountedView` disposes the reactive scope immediately, disconnects native widget signal handlers and key controllers, removes display CSS providers, and detaches Kale's widget from the parent.
- **When the parent disappears first:** `MountedView` holds no strong reference to the parent container or enclosing `gtk4::Window`. Kale observes `notify::parent` for detachment and GTK's toplevel window list for destruction. Calling `window.destroy()` disposes the pane even if the host retains the window. Dropping the parent or replacing Kale's widget also disposes the reactive scope immediately. `mounted.is_mounted()` then returns `false`, and subsequent lifecycle updates and handle drops have no effect. To move a pane, drop it and mount a new one in the destination container.

#### App services available to an embedded GTK screen

| Capability | Status in `gtk::mount_view` | Notes |
|---|---|---|
| Portable widgets, layouts (`Flex`, `Stack`, `List`, `LazyList`, `NavigationStack`, `TabView`, `NavigationDrawer`, `ContextMenu`, `native_view`) | Available | Participates natively in GTK's `measure` / `size_allocate` pass. |
| `CONTENT_BOUNDS` | Available | Coalesced via `glib::idle_add_local_once` after `size_allocate`, never published mid-layout. |
| `CONTENT_INSETS`, `WINDOW_INSETS` | Available (zero) | Desktop pane has zero system-bar overlap. |
| `COLOR_SCHEME` | Available | Tracks `gtk4::Settings::default()` reactively and disconnects handlers on cleanup. |
| `LOCALE`, `LAYOUT_DIRECTION` | Available | Tracks `direction-changed` on the mounted host widget and disconnects on cleanup. |
| `APP_LIFECYCLE` | Available | Host-forwarded via `MountedView::set_lifecycle`. |
| `SHORTCUT_REGISTRY` (`register_shortcut`) | Available (pane-scoped) | Capture-phase `EventControllerKey` on Kale's host widget; active only while focus is inside the pane and removed on cleanup. |
| `Alert`, `Sheet` | Available | Uses `gio::Application::default()`'s active window as `transient_for` when present. |
| Async resources (`create_resource`, `create_stream`) | Available | Wakes schedule `glib::idle_add_once` on the host's default GLib `MainContext`. |
| `TOAST` (`use_toast`) | Not auto-installed | GTK `ToastHost` wraps the top-level `gtk4::Window` root child in a `gtk4::Overlay`, which would mutate host-owned window hierarchy. Mount an in-pane toast host or bridge to the host's overlay if needed. |
| `use_notifications`, `use_external_apps` | `None` (host-owned) | Require process-level `gio::Application` startup/open signal hooks owned by the host application. |
| `use_permission` | `PermissionStatus::Unsupported` | Same as standalone GTK apps. |
| `Window`, `MenuBar`, `SystemTray` | Host-owned | Window and application chrome belong to the host `gtk4::Application`. |

### WinUI 3

The [WinUI host demo](../../../examples/winui-host-demo/) runs two Kale panes alongside native WinUI buttons. The native host starts the application and owns the window. Each pane uses the current UI thread's `DispatcherQueue` and has its own reactive scope.

Run the demo on an interactive Windows desktop with the Windows App Runtime (1.6, 1.7 or 1.8) installed.

```powershell
cargo run -p winui-host-demo
cargo run -p winui-host-demo -- --check
```

Use **Resize tasks** to change the first pane's width. **Remove tasks** drops its handle. **Restore tasks** creates a fresh pane while Notes keeps its count. Each pane responds to Ctrl+I when a control inside it has focus. The check exercises independent updates, resize, theme and direction changes, lifecycle forwarding, temporary removal from the visual tree, cleanup and remounting.

For an existing Rust `naui-winui3` application, initialize the STA, attach the Windows App SDK, start `Application`, and provide `IXamlMetadataProvider` and `XamlControlsResources` before mounting. Call `mount_view` on the UI thread with a current dispatcher. The API uses the Rust WinUI projection directly. C#, C++/WinRT and `DesktopWindowXamlSource` hosts need a separate bridge.

```rust
use kale::platform::winui::mount_view;
use kale::prelude::*;
use naui_winui3::Microsoft::UI::Xaml::Controls::Border;

fn mount_counter(slot: &Border) -> kale::platform::winui::MountedView {
    let pane = mount_view(slot, |ctx| {
        let count = ctx.create_signal(0u32);
        ctx.child(Button::new(
            count.clone().map(|n| format!("Count {n}")),
            move || count.update(count.read() + 1),
        ));
    });
    pane.set_lifecycle(AppLifecycle::Active);
    pane
}
```

Keep the handle in the host's page or tab state. Use `element()` for native layout, such as setting a Grid row. Panels append a child. A `Border` or `ContentControl` must be empty. To support a custom container, implement `MountContainer` and return a detach callback that checks child identity before removing it.

- `is_mounted()` reports whether the scope is live. A temporary `Unloaded` during navigation or re-templating leaves it live. Call `unmount()` or drop the handle on the UI thread for permanent removal. Both dispose the subtree and detach only the original pane, preserving native siblings and replacement content.
- Forward `APP_LIFECYCLE` with `set_lifecycle()`. It starts at `Inactive`. A transition to `Background` flushes pending effects synchronously unless a tick is already running. The host owns window activation and suspension.
- `CONTENT_BOUNDS` starts at the measured size, usually zero before layout. Positive `SizeChanged` measurements in logical pixels are coalesced on the dispatcher after layout. `WINDOW_INSETS` and `CONTENT_INSETS` are zero. The host reserves space for its own chrome.
- `COLOR_SCHEME` tracks the pane's effective XAML theme. `LAYOUT_DIRECTION` follows inherited `FlowDirection` after layout. `LOCALE` starts with the Windows user locale at mount. The pane uses XAML events without subclassing the host HWND.
- `SHORTCUT_REGISTRY` handles key events routed through the pane. The host owns application-wide shortcuts, windows, menus, tray, notifications, external app integration and the window toast overlay. Mounting installs only pane services.

---

**Next:** [Building, Ejecting & Platform Setup →](./ejecting-and-packaging.md)
