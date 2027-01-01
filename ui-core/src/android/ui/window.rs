use super::{ContentFrame, VIEW_REGISTRY_KEY};
use crate::android::JavaObject;
use crate::android::bindings::{KaleDialogs, KaleWindowLayout, View, ViewGroup};
use crate::android::java::{self, checked, with_env_checked};
use crate::widgets::{
    COLOR_SCHEME, CONTENT_BOUNDS, CONTENT_INSETS, ColorScheme, CommonWindow, ContentBounds,
    EdgeInsets, InputEvent, InputHandler, Key, KeyModifiers, Modifier, NativeView,
    NativeViewRegistry, Point, PointerButton, PointerPhase, SHORTCUT_REGISTRY, ShortcutRegistry,
    WINDOW_INSETS, WindowInsets,
};
use jni::objects::{JClass, JValue};
use jni::refs::IntoAuto;
use jni::sys::{jboolean, jfloat, jint, jlong};
use jni::{Env, EnvUnowned};
use kale_core::{
    BoxedComponent, Component, ComponentId, ContextKey, SetupContext, Signal, StoredSignal,
};
use std::ffi::c_void;
use std::rc::Rc;
use std::sync::Arc;

/// On Android the window is the hosting activity: its content view and title.
/// The initial size is ignored.
pub type Window = CommonWindow<JavaObject>;

impl crate::widgets::HostedWindow for Window {}

const NATIVES: &[(&str, &str, *mut c_void)] = &[
    ("nativeInsets", "(JIIIIIIII)V", native_insets as *mut c_void),
    ("nativeKey", "(JIIZZZZ)V", native_key as *mut c_void),
    ("nativePointer", "(JIIFFI)V", native_pointer as *mut c_void),
    ("nativeScroll", "(JFF)V", native_scroll as *mut c_void),
    ("nativeBounds", "(JII)V", native_bounds as *mut c_void),
];

pub(super) fn window_layout_binding(env: &mut Env) -> jni::errors::Result<Arc<KaleWindowLayout>> {
    java::app_binding_with_natives::<KaleWindowLayout>(env, NATIVES)
}

pub(super) fn new_window_layout(ctx: &SetupContext) -> JavaObject {
    let activity = super::activity(ctx);
    with_env_checked("KaleWindowLayout.<init>", |env| {
        let binding = window_layout_binding(env)?;
        let obj = binding.new(env, activity.as_obj())?.auto();
        Ok(JavaObject::new(env, &obj))
    })
}

pub(super) static COLOR_SCHEME_OVERRIDE: ContextKey<Option<ColorScheme>> = ContextKey::new();

pub(super) fn override_mode_int(scheme: Option<ColorScheme>) -> i32 {
    match scheme {
        None => -1,
        Some(ColorScheme::Light) => 0,
        Some(ColorScheme::Dark) => 1,
    }
}

struct WindowBinding {
    on_input: Option<InputHandler>,
    window_insets: Option<StoredSignal<WindowInsets>>,
    content_insets: StoredSignal<WindowInsets>,
    content_bounds: StoredSignal<ContentBounds>,
    edge_to_edge: bool,
    pixels_per_dp: f32,
}

extern "system" fn native_insets(
    _env: EnvUnowned,
    _class: JClass,
    handle: jlong,
    safe_left: jint,
    safe_top: jint,
    safe_right: jint,
    safe_bottom: jint,
    ime_left: jint,
    ime_top: jint,
    ime_right: jint,
    ime_bottom: jint,
) {
    // The view calls this on the UI thread while its binding is connected.
    let binding = unsafe { &*(handle as *const WindowBinding) };
    let dp = |pixels| (pixels as f32 / binding.pixels_per_dp).round() as usize;
    let edges = |left, top, right, bottom| EdgeInsets {
        left: dp(left),
        top: dp(top),
        right: dp(right),
        bottom: dp(bottom),
    };
    let insets = WindowInsets {
        safe_area: edges(safe_left, safe_top, safe_right, safe_bottom),
        ime: edges(ime_left, ime_top, ime_right, ime_bottom),
    };
    if let Some(signal) = &binding.window_insets {
        signal.update_if_changes(insets);
    }
    let padding = if binding.edge_to_edge {
        EdgeInsets::default()
    } else {
        insets.safe_area
    };
    binding
        .content_insets
        .update_if_changes(insets.after_padding(padding));
}

extern "system" fn native_bounds(
    _env: EnvUnowned,
    _class: JClass,
    handle: jlong,
    content_width: jint,
    content_height: jint,
) {
    // Posted to the main looper after layout completes while the binding is connected.
    let binding = unsafe { &*(handle as *const WindowBinding) };
    let bounds = ContentBounds::sanitized(
        content_width as f32 / binding.pixels_per_dp,
        content_height as f32 / binding.pixels_per_dp,
    );
    binding.content_bounds.update_if_changes(bounds);
}

// The Java host only calls these methods on the UI thread between
// observeInput and disconnect. Clone before calling into app code, which
// can dispose the window and release its binding.
extern "system" fn native_key(
    _env: EnvUnowned,
    class: JClass,
    handle: jlong,
    code: jint,
    character: jint,
    primary: jboolean,
    shift: jboolean,
    alt: jboolean,
    pressed: jboolean,
) {
    let _guard = java::callback_loader(&class);
    let Some(handler) = (unsafe { &*(handle as *const WindowBinding) })
        .on_input
        .clone()
    else {
        return;
    };
    // Android KeyEvent KEYCODE_ESCAPE, ENTER/NUMPAD_ENTER, DEL and TAB.
    let key = match code {
        111 => Some(Key::Escape),
        66 | 160 => Some(Key::Enter),
        67 => Some(Key::Backspace),
        61 => Some(Key::Tab),
        _ => char::from_u32(character as u32)
            .filter(|ch| ch.is_ascii() && !ch.is_ascii_control())
            .map(Key::char),
    };
    handler(InputEvent::Key {
        key,
        code: code as u32,
        modifiers: KeyModifiers {
            primary,
            shift,
            alt,
        },
        pressed,
    });
}

fn pointer_button(buttons: jint) -> Option<PointerButton> {
    if buttons == 0 {
        None
    } else if (buttons & 1) != 0 {
        Some(PointerButton::Primary)
    } else if (buttons & 2) != 0 {
        Some(PointerButton::Secondary)
    } else if (buttons & 4) != 0 {
        Some(PointerButton::Middle)
    } else {
        Some(PointerButton::Other)
    }
}

extern "system" fn native_pointer(
    _env: EnvUnowned,
    class: JClass,
    handle: jlong,
    action: jint,
    id: jint,
    x: jfloat,
    y: jfloat,
    buttons: jint,
) {
    let _guard = java::callback_loader(&class);
    let (handler, pixels_per_dp) = {
        let binding = unsafe { &*(handle as *const WindowBinding) };
        let Some(handler) = binding.on_input.clone() else {
            return;
        };
        (handler, binding.pixels_per_dp)
    };
    // MotionEvent ACTION_DOWN/POINTER_DOWN, UP/POINTER_UP, MOVE/HOVER_MOVE, CANCEL.
    let phase = match action {
        0 | 5 => PointerPhase::Down,
        1 | 6 => PointerPhase::Up,
        2 | 7 => PointerPhase::Move,
        3 => PointerPhase::Cancel,
        _ => return,
    };
    handler(InputEvent::Pointer {
        phase,
        position: Point::new(x / pixels_per_dp, y / pixels_per_dp),
        id: id as usize,
        button: pointer_button(buttons),
    });
}

extern "system" fn native_scroll(
    _env: EnvUnowned,
    class: JClass,
    handle: jlong,
    x: jfloat,
    y: jfloat,
) {
    let _guard = java::callback_loader(&class);
    let handler = (unsafe { &*(handle as *const WindowBinding) })
        .on_input
        .clone();
    if let Some(handler) = handler {
        handler(InputEvent::Scroll {
            delta: Point::new(x, y),
        });
    }
}

pub(crate) fn register_natives(env: &mut Env) {
    let _ = checked(env, "KaleWindowLayout", window_layout_binding);
}

struct ContentRegistry(ContentFrame);

pub(crate) fn install_registry(ctx: &SetupContext, frame: ContentFrame) {
    ctx.set_static_context(
        &VIEW_REGISTRY_KEY,
        Rc::new(ContentRegistry(frame)) as Rc<dyn NativeViewRegistry<_>>,
    );
}

impl NativeViewRegistry<JavaObject> for ContentRegistry {
    fn update_view(&self, _component_id: ComponentId, view: JavaObject, _modifier: Modifier) {
        with_env_checked("ContentRegistry.update_view", |env| {
            let view_b = java::system_binding::<View>(env)?;
            let parent = view_b
                .bind(env, view.as_obj())?
                .getParent(env)?
                .map(IntoAuto::auto);
            let same_parent = match parent.as_deref() {
                Some(parent) => env.is_same_object(self.0.as_obj(), parent)?,
                None => false,
            };
            if !same_parent {
                let group_b = java::system_binding::<ViewGroup>(env)?;
                group_b
                    .bind(env, self.0.as_obj())?
                    .addView(env, view.as_obj())?;
            }
            Ok(())
        });
    }

    fn clear_view(&self, _component_id: ComponentId, view: JavaObject) {
        with_env_checked("ContentRegistry.clear_view", |env| {
            let group_b = java::system_binding::<ViewGroup>(env)?;
            group_b
                .bind(env, self.0.as_obj())?
                .removeView(env, view.as_obj())
        });
    }
}

impl Component for Window {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        let Self {
            title,
            child,
            edge_to_edge,
            on_input,
            color_scheme_override,
            ..
        } = *self;
        let activity = super::activity(ctx);

        if let Some(scheme_override) = color_scheme_override {
            let scheme_override: Rc<dyn Signal<Value = Option<ColorScheme>>> =
                Rc::from(scheme_override);
            let host_scheme = ctx.use_context(&COLOR_SCHEME);
            let override_for_ctx = scheme_override.clone();
            ctx.set_context(&COLOR_SCHEME_OVERRIDE, move || override_for_ctx.read());
            let override_for_scheme = scheme_override.clone();
            let host_for_scheme = host_scheme.clone();
            ctx.set_context(&COLOR_SCHEME, move || {
                override_for_scheme.read().unwrap_or_else(|| {
                    host_for_scheme
                        .as_ref()
                        .map(Signal::read)
                        .unwrap_or(ColorScheme::Light)
                })
            });
            let activity_for_effect = activity.clone();
            ctx.create_effect(move |_, _| {
                let overridden = scheme_override.read();
                let _ = host_scheme.as_ref().map(Signal::read);
                with_env_checked("KaleDialogs.setWindowColorSchemeOverride", |env| {
                    let dialogs = java::app_binding::<KaleDialogs>(env)?;
                    dialogs.setWindowColorSchemeOverride(
                        env,
                        activity_for_effect.as_obj(),
                        override_mode_int(overridden),
                    )
                });
            });
            let activity_for_cleanup = activity.clone();
            ctx.on_cleanup(move || {
                with_env_checked("KaleDialogs.setWindowColorSchemeOverride", |env| {
                    let dialogs = java::app_binding::<KaleDialogs>(env)?;
                    dialogs.setWindowColorSchemeOverride(env, activity_for_cleanup.as_obj(), -1)
                });
            });
        }

        let frame = ContentFrame(new_window_layout(ctx));
        connect_window(
            ctx,
            &frame,
            edge_to_edge,
            true,
            on_input,
            ContentBounds::ZERO,
        );
        activity.call_void(
            "setContentView",
            "(Landroid/view/View;)V",
            &[JValue::Object(frame.as_obj())],
        );

        ctx.create_effect(move |_, _| activity.set_text("setTitle", &title.read()));

        install_registry(ctx, frame);
        ctx.set_static_context(&SHORTCUT_REGISTRY, Rc::new(ShortcutRegistry::new()));
        let toast = crate::widgets::provide_toast(ctx);
        ctx.child(crate::widgets::ToastHost::<super::platform::Android>::new(
            toast,
        ));
        ctx.boxed_child(child);
    }
}

/// Sets up a child in the parent's reactive scope on the UI thread.
/// The child inherits the parent's contexts and must register one stable
/// native root. Wrap changing or multiple roots in a container such as a Flex.
///
/// Attach and size the root returned by [`crate::widgets::HostedView::view`]
/// yourself. Keep the handle and the attached view until removal. Detach the
/// view before dropping the handle to dispose the subtree. Parent disposal
/// clears the registered root before the parent's cleanup runs.
///
/// Use [`pane`] for a separate viewport or [`mount_view`](super::super::mount_view)
/// when embedding Kale in an external host without a parent component.
pub fn host_child(
    ctx: &SetupContext,
    component: impl Component + 'static,
) -> crate::widgets::HostedView<JavaObject> {
    crate::widgets::HostedView::new(
        &ctx.scope(),
        ctx.component_id(),
        &super::VIEW_REGISTRY_KEY,
        |child| {
            Box::new(component).setup(child);
        },
    )
}

/// Wraps content in a stable native root with its own viewport.
/// The child's [`CONTENT_BOUNDS`] starts at zero and follows the pane's
/// nonempty viewport after layout.
/// Window insets remain inherited.
/// The host reserves system bars and cutouts unless `edge_to_edge` is true.
/// Remaining insets are relative to the pane, including any keyboard overlap.
pub fn pane(
    edge_to_edge: bool,
    content: impl Component + 'static,
) -> impl FnOnce(&mut SetupContext) {
    move |ctx| mount_viewport(ctx, ContentBounds::ZERO, edge_to_edge, Box::new(content))
}

/// Mounts a [`pane`] given a scope and parent ID. With a setup context,
/// use [`host_child`] with [`pane`]. Attach and size the view on the UI
/// thread and retain the handle until removal.
pub fn mount_pane(
    scope: &kale_core::ReactiveScope,
    parent: ComponentId,
    edge_to_edge: bool,
    content: impl Component + 'static,
) -> crate::widgets::HostedView<JavaObject> {
    crate::widgets::HostedView::new(
        scope,
        parent,
        &super::VIEW_REGISTRY_KEY,
        pane(edge_to_edge, content),
    )
}

pub(super) fn mount_page(ctx: &mut SetupContext, edge_to_edge: bool, content: BoxedComponent) {
    let initial = ctx
        .use_context(&CONTENT_BOUNDS)
        .map(|signal| signal.read())
        .unwrap_or_default();
    mount_viewport(ctx, initial, edge_to_edge, content);
}

fn mount_viewport(
    ctx: &mut SetupContext,
    initial: ContentBounds,
    edge_to_edge: bool,
    content: BoxedComponent,
) {
    NativeView::from_parts(
        |ctx| ContentFrame(new_window_layout(ctx)),
        |frame| frame.0,
        |_, _| {},
        Modifier::default(),
        &VIEW_REGISTRY_KEY,
    )
    .bind_setup(move |frame, ctx| {
        connect_window(ctx, &frame, edge_to_edge, false, None, initial);
        install_registry(ctx, frame);
        ctx.boxed_child(content);
    })
    .setup_in_component(ctx);
}

fn connect_window(
    ctx: &SetupContext,
    frame: &ContentFrame,
    edge_to_edge: bool,
    window: bool,
    on_input: Option<InputHandler>,
    initial_bounds: ContentBounds,
) {
    let binding = Box::new(WindowBinding {
        on_input,
        window_insets: window.then(|| ctx.provide_context(&WINDOW_INSETS, WindowInsets::default())),
        content_insets: ctx.provide_context(&CONTENT_INSETS, WindowInsets::default()),
        content_bounds: ctx.provide_context(&CONTENT_BOUNDS, initial_bounds),
        edge_to_edge,
        pixels_per_dp: super::flex::display_density(ctx),
    });
    let handle = &*binding as *const WindowBinding as jlong;
    with_env_checked("KaleWindowLayout.connect", |env| {
        let layout_b = window_layout_binding(env)?;
        let receiver = layout_b.bind(env, frame.as_obj())?;
        if window {
            receiver.connect(env, handle, edge_to_edge)?;
        } else {
            receiver.connectPage(env, handle, edge_to_edge)?;
        }
        if binding.on_input.is_some() {
            receiver.observeInput(env)?;
        }
        Ok(())
    });
    let frame = frame.clone();
    ctx.on_cleanup(move || {
        with_env_checked("KaleWindowLayout.disconnect", |env| {
            let layout_b = window_layout_binding(env)?;
            layout_b.bind(env, frame.as_obj())?.disconnect(env)
        });
        drop(binding);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pointer_button_decodes_android_button_bitmask() {
        assert_eq!(pointer_button(0), None);
        assert_eq!(pointer_button(1), Some(PointerButton::Primary));
        assert_eq!(pointer_button(2), Some(PointerButton::Secondary));
        assert_eq!(pointer_button(4), Some(PointerButton::Middle));
        assert_eq!(pointer_button(1 | 2), Some(PointerButton::Primary));
        assert_eq!(pointer_button(8), Some(PointerButton::Other));
    }
}
