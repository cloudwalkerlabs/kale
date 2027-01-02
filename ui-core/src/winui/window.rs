use crate::Prop;
use crate::widgets::{
    AppLifecycle, COLOR_SCHEME, CONTENT_BOUNDS, ColorScheme, CommonWindow, ContentBounds,
    InputHandler, Key, KeyModifiers, KeyShortcut, Modifier, NativeView, NativeViewRegistry,
    SHORTCUT_REGISTRY, ShortcutRegistry,
};
use kale_core::{
    BoxedComponent, Component, ComponentId, ContextKey, SetupContext, Signal, StoredSignal,
};
use naui_winui3::IWindowNative;
use naui_winui3::Microsoft::UI::Dispatching::{DispatcherQueue, DispatcherQueueHandler};
use naui_winui3::Microsoft::UI::Windowing::{AppWindow, AppWindowClosingEventArgs};
use naui_winui3::Microsoft::UI::Xaml::Controls::{
    Border, Grid, PasswordBox, RowDefinition, TextBox,
};
use naui_winui3::Microsoft::UI::Xaml::Input::KeyEventHandler;
use naui_winui3::Microsoft::UI::Xaml::Media::{Brush, SolidColorBrush};
use naui_winui3::Microsoft::UI::Xaml::{
    Application, ApplicationTheme, ElementTheme, FrameworkElement, GridLength, GridUnitType,
    HorizontalAlignment, ResourceDictionary, SizeChangedEventHandler, Thickness, UIElement,
    VerticalAlignment, Visibility, Window as XamlWindow,
};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use windows::Foundation::TypedEventHandler;
use windows::Graphics::SizeInt32;
use windows::System::VirtualKey;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, GetKeyboardLayout, GetKeyboardState, HKL, MAPVK_VK_TO_VSC_EX, MapVirtualKeyExW,
    ToUnicodeEx, VK_CONTROL, VK_MENU, VK_SHIFT,
};
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, GetClientRect, GetForegroundWindow, GetWindowRect, HICON, ICON_BIG, ICON_SMALL,
    IsIconic, IsWindowVisible, MINMAXINFO, SIZE_MAXIMIZED, SIZE_MINIMIZED, SIZE_RESTORED,
    SW_RESTORE, SendMessageW, SetForegroundWindow, ShowWindow, WM_ACTIVATE, WM_ACTIVATEAPP,
    WM_GETMINMAXINFO, WM_NCDESTROY, WM_SETICON, WM_SETTINGCHANGE, WM_SHOWWINDOW, WM_SIZE,
};
use windows_core::{BOOL, IInspectable, Interface};

mod input;

pub type Window = CommonWindow<super::NativeViewHandle>;

impl crate::widgets::DesktopWindow for Window {}

impl crate::widgets::WindowIconSupport for Window {
    fn supports_window_icon() -> bool {
        true
    }
}

pub(super) static LIFECYCLE: ContextKey<Rc<Lifecycle>> = ContextKey::new();
pub(super) static ROOT_ELEMENT: ContextKey<FrameworkElement> = ContextKey::new();
pub(super) static TOAST_OVERLAY: ContextKey<Border> = ContextKey::new();
pub(super) static REQUESTED_THEME: ContextKey<ElementTheme> = ContextKey::new();

pub(super) struct Lifecycle {
    signal: StoredSignal<AppLifecycle>,
    visible: RefCell<HashSet<usize>>,
    active: Cell<bool>,
}

impl Lifecycle {
    pub(super) fn new(signal: StoredSignal<AppLifecycle>) -> Rc<Self> {
        Rc::new(Self {
            signal,
            visible: RefCell::new(HashSet::new()),
            active: Cell::new(false),
        })
    }

    fn handle_message(&self, hwnd: HWND, message: u32, wparam: WPARAM) {
        let window = hwnd.0 as usize;
        match message {
            WM_ACTIVATEAPP => self.active.set(wparam.0 != 0),
            WM_SHOWWINDOW if wparam.0 != 0 && !unsafe { IsIconic(hwnd) }.as_bool() => {
                self.visible.borrow_mut().insert(window);
            }
            WM_SHOWWINDOW | WM_NCDESTROY => {
                self.visible.borrow_mut().remove(&window);
            }
            WM_SIZE => match wparam.0 as u32 {
                SIZE_MINIMIZED => {
                    self.visible.borrow_mut().remove(&window);
                }
                SIZE_RESTORED | SIZE_MAXIMIZED if unsafe { IsWindowVisible(hwnd) }.as_bool() => {
                    self.visible.borrow_mut().insert(window);
                }
                _ => {}
            },
            _ => return,
        }
        self.publish();
    }

    fn publish(&self) {
        let value = if self.visible.borrow().is_empty() {
            AppLifecycle::Background
        } else if self.active.get() {
            AppLifecycle::Active
        } else {
            AppLifecycle::Inactive
        };
        self.signal.update_if_changes(value);
    }
}

pub(super) fn user_locale() -> String {
    use windows::Win32::Globalization::GetUserDefaultLocaleName;
    use windows::Win32::System::SystemServices::LOCALE_NAME_MAX_LENGTH;

    let mut buffer = [0u16; LOCALE_NAME_MAX_LENGTH as usize];
    let len = unsafe { GetUserDefaultLocaleName(&mut buffer) };
    if len > 1 {
        String::from_utf16_lossy(&buffer[..len as usize - 1])
    } else {
        "en-US".into()
    }
}

struct WindowState {
    locale: StoredSignal<String>,
    lifecycle: Option<Rc<Lifecycle>>,
    min_size: Cell<ContentBounds>,
    report_focus: RefCell<Option<Rc<dyn Fn(bool)>>>,
    icon: Cell<Option<HICON>>,
    closed: Cell<bool>,
}

impl WindowState {
    fn set_icon(&self, hwnd: HWND, icon: Option<HICON>) {
        if !self.closed.get() {
            // AppWindow::SetIcon in naui takes a file path. Both HWND icon
            // slots accept an in-memory HICON and borrow it until replaced.
            let handle = LPARAM(icon.map_or(0, |icon| icon.0 as isize));
            for slot in [ICON_SMALL, ICON_BIG] {
                unsafe {
                    SendMessageW(hwnd, WM_SETICON, Some(WPARAM(slot as usize)), Some(handle))
                };
            }
        }
        if let Some(previous) = self.icon.replace(icon) {
            super::ignore_error(unsafe { DestroyIcon(previous) });
        }
    }
}

impl Drop for WindowState {
    fn drop(&mut self) {
        if let Some(icon) = self.icon.take() {
            super::ignore_error(unsafe { DestroyIcon(icon) });
        }
    }
}

fn window_scale(hwnd: HWND) -> f32 {
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 }
}

fn constrain_size(hwnd: HWND, min: ContentBounds, info: &mut MINMAXINFO) {
    if unsafe { IsIconic(hwnd) }.as_bool() {
        return;
    }
    let mut frame = RECT::default();
    let mut client = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut frame) }.is_err()
        || unsafe { GetClientRect(hwnd, &mut client) }.is_err()
    {
        return;
    }
    let scale = window_scale(hwnd);
    let width = (min.width * scale).ceil() as i32;
    let height = (min.height * scale).ceil() as i32;
    // Track sizes include the non-client frame. Measure it on each request
    // because the window can move between monitors with different DPI.
    let chrome_width = (frame.right - frame.left - client.right).max(0);
    let chrome_height = (frame.bottom - frame.top - client.bottom).max(0);
    let track = &mut info.ptMinTrackSize;
    if width > 0 {
        track.x = track.x.max(width.saturating_add(chrome_width));
    }
    if height > 0 {
        track.y = track.y.max(height.saturating_add(chrome_height));
    }
}

unsafe extern "system" fn window_message(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    data: usize,
) -> LRESULT {
    // Keep the state alive across DefSubclassProc, which can dispatch
    // nested messages, including destruction of the HWND.
    let state = unsafe {
        let ptr = data as *const WindowState;
        Rc::increment_strong_count(ptr);
        Rc::from_raw(ptr)
    };
    if message == WM_SETTINGCHANGE {
        state.locale.update_if_changes(user_locale());
    }
    if message == WM_GETMINMAXINFO {
        let result = unsafe { DefSubclassProc(hwnd, message, wparam, lparam) };
        let min = state.min_size.get();
        if min != ContentBounds::ZERO && lparam.0 != 0 {
            constrain_size(hwnd, min, unsafe { &mut *(lparam.0 as *mut MINMAXINFO) });
        }
        return result;
    }
    if (message == WM_ACTIVATE || message == WM_NCDESTROY)
        && let Some(report) = state.report_focus.borrow().as_ref()
    {
        report(message == WM_ACTIVATE && wparam.0 & 0xffff != 0);
    }
    if let Some(lifecycle) = &state.lifecycle {
        lifecycle.handle_message(hwnd, message, wparam);
    }
    if message == WM_NCDESTROY && !state.closed.replace(true) {
        state.set_icon(hwnd, None);
        input::remove(hwnd);
        unsafe {
            let _ = RemoveWindowSubclass(hwnd, Some(window_message), id);
            drop(Rc::from_raw(data as *const WindowState));
        }
    }
    unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
}

fn watch_window(
    ctx: &SetupContext,
    window: &XamlWindow,
    desktop: &mut crate::widgets::DesktopWindowProps,
) -> (Rc<WindowState>, Option<HWND>) {
    let state = Rc::new(WindowState {
        locale: ctx.provide_context(&crate::widgets::LOCALE, user_locale()),
        lifecycle: ctx.use_context(&LIFECYCLE).map(|signal| signal.read()),
        min_size: Cell::new(ContentBounds::ZERO),
        report_focus: RefCell::new(None),
        icon: Cell::new(None),
        closed: Cell::new(false),
    });
    let Ok(hwnd) = window
        .cast::<IWindowNative>()
        .and_then(|native| unsafe { native.WindowHandle() })
    else {
        return (state, None);
    };
    let data = Rc::into_raw(state.clone()) as usize;
    if !unsafe { SetWindowSubclass(hwnd, Some(window_message), data, data) }.as_bool() {
        unsafe {
            drop(Rc::from_raw(data as *const WindowState));
        }
        tracing::warn!("could not observe WinUI window lifecycle");
        return (state, None);
    }
    desktop.bind_min_size(ctx, {
        let state = state.clone();
        let window = window.clone();
        move |min| {
            state.min_size.set(min);
            let mut client = RECT::default();
            if state.closed.get()
                || unsafe { IsIconic(hwnd) }.as_bool()
                || unsafe { GetClientRect(hwnd, &mut client) }.is_err()
            {
                return;
            }
            let scale = window_scale(hwnd);
            let width = (min.width * scale).ceil() as i32;
            let height = (min.height * scale).ceil() as i32;
            let needs_width = width > 0 && client.right < width;
            let needs_height = height > 0 && client.bottom < height;
            if (needs_width || needs_height)
                && let Ok(app_window) = window.AppWindow()
            {
                super::ignore_error(app_window.ResizeClient(SizeInt32 {
                    Width: width.max(client.right),
                    Height: height.max(client.bottom),
                }));
            }
        }
    });
    desktop.bind_icon(ctx, {
        let state = state.clone();
        move |icon| {
            if !state.closed.get() {
                let icon = icon.and_then(|icon| {
                    super::tray::hicon_from_rgba(icon.width, icon.height, &icon.pixels)
                });
                state.set_icon(hwnd, icon);
            }
        }
    });
    (state, Some(hwnd))
}

fn bind_window_focus(
    ctx: &SetupContext,
    hwnd: HWND,
    state: &Rc<WindowState>,
    desktop: &mut crate::widgets::DesktopWindowProps,
) {
    let report = desktop.bind_focus(ctx, {
        let state = state.clone();
        move || {
            if !state.closed.get() {
                unsafe {
                    if IsIconic(hwnd).as_bool() {
                        let _ = ShowWindow(hwnd, SW_RESTORE);
                    }
                    let _ = SetForegroundWindow(hwnd);
                }
            }
        }
    });
    if let Some(report) = report {
        report(unsafe { GetForegroundWindow() } == hwnd);
        state.report_focus.replace(Some(report));
    }
}

pub static PROP_TITLE: Prop<Window, XamlWindow, String> = Prop::new(|window, title| {
    super::ignore_error(window.SetTitle(&super::hstring(title)));
});

pub(super) struct WindowViewRegistry(pub(super) Border);

impl NativeViewRegistry<super::NativeViewHandle> for WindowViewRegistry {
    fn update_view(
        &self,
        _component_id: ComponentId,
        view: super::NativeViewHandle,
        _modifier: Modifier,
    ) {
        super::ignore_error(self.0.SetChild(&view));
    }

    fn clear_view(&self, _component_id: ComponentId, _view: super::NativeViewHandle) {
        super::ignore_error(self.0.SetChild(None));
    }
}

fn page_background_brush() -> Option<Brush> {
    let app = Application::Current().ok()?;
    let resources = app.Resources().ok()?;
    let key: IInspectable = windows::Foundation::PropertyValue::CreateString(&super::hstring(
        "ApplicationPageBackgroundThemeBrush",
    ))
    .ok()?;
    let value = resources.Lookup(&key).ok()?;
    value.cast::<Brush>().ok()
}

fn page_background_brush_for_scheme(dark: bool) -> Option<Brush> {
    if let Ok(app) = Application::Current()
        && let Ok(resources) = app.Resources()
        && let Ok(theme_dicts) = resources.ThemeDictionaries()
        && let Ok(theme_key) =
            windows::Foundation::PropertyValue::CreateString(&super::hstring(if dark {
                "Dark"
            } else {
                "Light"
            }))
        && let Ok(dict_obj) = theme_dicts.Lookup(&theme_key)
        && let Ok(dict) = dict_obj.cast::<ResourceDictionary>()
        && let Ok(key) = windows::Foundation::PropertyValue::CreateString(&super::hstring(
            "ApplicationPageBackgroundThemeBrush",
        ))
        && let Ok(value) = dict.Lookup(&key)
        && let Ok(brush) = value.cast::<Brush>()
    {
        return Some(brush);
    }
    let brush = SolidColorBrush::new().ok()?;
    let color = if dark {
        windows::UI::Color {
            A: 255,
            R: 32,
            G: 32,
            B: 32,
        }
    } else {
        windows::UI::Color {
            A: 255,
            R: 243,
            G: 243,
            B: 243,
        }
    };
    brush.SetColor(color).ok()?;
    brush.cast::<Brush>().ok()
}

fn apply_titlebar_dark_mode(window: &XamlWindow, dark: bool) {
    if let Ok(hwnd) = window
        .cast::<IWindowNative>()
        .and_then(|native| unsafe { native.WindowHandle() })
    {
        let value = BOOL::from(dark);
        let _ = unsafe {
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &raw const value as *const core::ffi::c_void,
                core::mem::size_of::<BOOL>() as u32,
            )
        };
    }
}

fn apply_root_background(root: &Border, dark: bool, is_override: bool) {
    let brush = if is_override {
        page_background_brush_for_scheme(dark).or_else(page_background_brush)
    } else {
        page_background_brush()
    };
    if let Some(brush) = brush {
        super::ignore_error(root.SetBackground(&brush));
    }
}

struct BoundsWatch {
    signal: StoredSignal<ContentBounds>,
    pending: Cell<Option<ContentBounds>>,
}

type AppearanceWatch = Rc<dyn Fn()>;

thread_local! {
    static APPEARANCE_WATCHES: RefCell<HashMap<usize, AppearanceWatch>> = RefCell::new(HashMap::new());
    static NEXT_APPEARANCE_WATCH: Cell<usize> = const { Cell::new(0) };
    static SHORTCUT_REGISTRIES: RefCell<HashMap<usize, Rc<ShortcutRegistry>>> = RefCell::new(HashMap::new());
    static NEXT_SHORTCUT_REGISTRY: Cell<usize> = const { Cell::new(0) };
    static BOUNDS_WATCHES: RefCell<HashMap<usize, Rc<BoundsWatch>>> = RefCell::new(HashMap::new());
    static NEXT_BOUNDS_WATCH: Cell<usize> = const { Cell::new(0) };
    static CLOSE_HANDLERS: RefCell<HashMap<usize, Rc<dyn Fn() -> bool>>> = RefCell::new(HashMap::new());
    static NEXT_CLOSE_HANDLER: Cell<usize> = const { Cell::new(0) };
}

pub(super) fn watch_content_bounds(ctx: &SetupContext, view: &Border, initial: ContentBounds) {
    let element = view
        .cast::<FrameworkElement>()
        .expect("border is a framework element");
    let signal = ctx.provide_context(&CONTENT_BOUNDS, initial);
    let id = NEXT_BOUNDS_WATCH.with(|next| next.replace(next.get() + 1));
    BOUNDS_WATCHES.with(|watches| {
        watches.borrow_mut().insert(
            id,
            Rc::new(BoundsWatch {
                signal,
                pending: Cell::new(None),
            }),
        );
    });
    let token = element.SizeChanged(&SizeChangedEventHandler::new(move |_, args| {
        let Some(args) = args.as_ref() else {
            return Ok(());
        };
        let Ok(size) = args.NewSize() else {
            return Ok(());
        };
        let bounds = ContentBounds::sanitized(size.Width, size.Height);
        if bounds.width <= 0.0 || bounds.height <= 0.0 {
            return Ok(());
        }
        let should_schedule = BOUNDS_WATCHES.with(|watches| {
            watches
                .borrow()
                .get(&id)
                .is_some_and(|watch| watch.pending.replace(Some(bounds)).is_none())
        });
        if should_schedule && let Ok(dispatcher) = DispatcherQueue::GetForCurrentThread() {
            let handler = DispatcherQueueHandler::new(move || {
                let pending = BOUNDS_WATCHES.with(|watches| {
                    watches
                        .borrow()
                        .get(&id)
                        .and_then(|watch| watch.pending.take().map(|b| (watch.signal.clone(), b)))
                });
                if let Some((signal, bounds)) = pending {
                    signal.update_if_changes(bounds);
                }
                Ok(())
            });
            if !dispatcher.TryEnqueue(&handler).unwrap_or(false) {
                BOUNDS_WATCHES.with(|watches| {
                    if let Some(watch) = watches.borrow().get(&id) {
                        watch.pending.set(None);
                    }
                });
            }
        }
        Ok(())
    }));
    ctx.on_cleanup(move || {
        if let Ok(token) = token {
            super::ignore_error(element.RemoveSizeChanged(token));
        }
        BOUNDS_WATCHES.with(|watches| watches.borrow_mut().remove(&id));
    });
}

/// Mounts a navigation screen or tab page in its own WinUI `Border` host so
/// [`CONTENT_BOUNDS`] reflects the page's actual size.
pub(super) fn mount_page(ctx: &mut SetupContext, content: BoxedComponent) {
    NativeView::from_parts(
        |_| Border::new().expect("failed to create WinUI page Border"),
        |border: Border| super::to_element(&border),
        |_, _| {},
        Modifier::default(),
        &super::VIEW_REGISTRY_KEY,
    )
    .bind_setup(move |border, ctx| {
        let inherited = ctx
            .use_context(&CONTENT_BOUNDS)
            .map(|signal| signal.read())
            .unwrap_or_default();
        watch_content_bounds(ctx, &border, inherited);
        ctx.set_static_context(
            &super::VIEW_REGISTRY_KEY,
            Rc::new(WindowViewRegistry(border)) as Rc<dyn NativeViewRegistry<_>>,
        );
        ctx.boxed_child(content);
    })
    .setup_in_component(ctx);
}

pub(super) fn color_scheme(view: &FrameworkElement) -> ColorScheme {
    let dark = match view.ActualTheme() {
        Ok(ElementTheme::Dark) => true,
        Ok(ElementTheme::Light) => false,
        _ => Application::Current()
            .and_then(|app| app.RequestedTheme())
            .is_ok_and(|theme| theme == ApplicationTheme::Dark),
    };
    if dark {
        ColorScheme::Dark
    } else {
        ColorScheme::Light
    }
}

fn watch_color_scheme(ctx: &SetupContext, window: &XamlWindow, view: &Border) {
    let element = view
        .cast::<FrameworkElement>()
        .expect("border is a framework element");
    let initial = color_scheme(&element);
    let scheme = ctx.provide_context(&COLOR_SCHEME, initial);
    apply_titlebar_dark_mode(window, initial == ColorScheme::Dark);
    let window = window.clone();
    let root = view.clone();
    watch_appearance(ctx, element, false, move |sender| {
        let next = color_scheme(sender);
        scheme.update_if_changes(next);
        apply_titlebar_dark_mode(&window, next == ColorScheme::Dark);
        let is_override = sender
            .RequestedTheme()
            .is_ok_and(|t| t != ElementTheme::Default);
        apply_root_background(&root, next == ColorScheme::Dark, is_override);
    });
}

pub(super) fn watch_appearance(
    ctx: &SetupContext,
    element: FrameworkElement,
    observe_layout: bool,
    update: impl Fn(&FrameworkElement) + 'static,
) {
    let id = NEXT_APPEARANCE_WATCH.with(|next| next.replace(next.get() + 1));
    APPEARANCE_WATCHES.with(|watches| {
        let element = element.clone();
        watches
            .borrow_mut()
            .insert(id, Rc::new(move || update(&element)));
    });
    let notify = move || {
        let watch = APPEARANCE_WATCHES.with(|watches| watches.borrow().get(&id).cloned());
        if let Some(watch) = watch {
            watch();
        }
        Ok(())
    };
    let token = element.ActualThemeChanged(
        &TypedEventHandler::<FrameworkElement, IInspectable>::new(move |_, _| notify()),
    );
    // naui does not project RegisterPropertyChangedCallback. Check inherited
    // FlowDirection after layout, including when a cached page returns.
    let layout_token = observe_layout.then(|| {
        element.LayoutUpdated(&windows::Foundation::EventHandler::new(move |_, _| {
            notify()
        }))
    });
    ctx.on_cleanup(move || {
        if let Some(Ok(token)) = layout_token {
            super::ignore_error(element.RemoveLayoutUpdated(token));
        }
        if let Ok(token) = token {
            super::ignore_error(element.RemoveActualThemeChanged(token));
        }
        APPEARANCE_WATCHES.with(|watches| watches.borrow_mut().remove(&id));
    });
}

pub(super) fn provide_shortcuts(ctx: &SetupContext, root: &Border) -> Rc<ShortcutRegistry> {
    let shortcuts = Rc::new(ShortcutRegistry::new());
    ctx.set_static_context(&SHORTCUT_REGISTRY, shortcuts.clone());
    let shortcut_id = NEXT_SHORTCUT_REGISTRY.with(|next| next.replace(next.get() + 1));
    SHORTCUT_REGISTRIES.with(|map| map.borrow_mut().insert(shortcut_id, shortcuts.clone()));
    let key_token = root.KeyDown(&KeyEventHandler::new(move |_, args| {
        let Some(args) = args.as_ref() else {
            return Ok(());
        };
        if args.Handled().unwrap_or(false) {
            return Ok(());
        }
        let Ok(vkey) = args.Key() else {
            return Ok(());
        };
        let Some(shortcut) = shortcut_from_virtual_key(vkey) else {
            return Ok(());
        };
        let text_input_focused = args.OriginalSource().ok().is_some_and(|source| {
            source.cast::<TextBox>().is_ok() || source.cast::<PasswordBox>().is_ok()
        });
        let handled = SHORTCUT_REGISTRIES
            .with(|map| map.borrow().get(&shortcut_id).cloned())
            .is_some_and(|registry| registry.dispatch(shortcut, text_input_focused));
        if handled {
            super::ignore_error(args.SetHandled(true));
        }
        Ok(())
    }));
    ctx.on_cleanup({
        let root = root.clone();
        move || {
            if let Ok(token) = key_token {
                super::ignore_error(root.RemoveKeyDown(token));
            }
            SHORTCUT_REGISTRIES.with(|map| map.borrow_mut().remove(&shortcut_id));
        }
    });

    shortcuts
}

fn apply_initial_size(window: &XamlWindow, width: f32, height: f32) {
    let scale = window
        .cast::<IWindowNative>()
        .and_then(|native| unsafe { native.WindowHandle() })
        .map(window_scale)
        .unwrap_or(1.0);

    if let Ok(app_window) = window.AppWindow() {
        let size = SizeInt32 {
            Width: (width * scale).round() as i32,
            Height: (height * scale).round() as i32,
        };
        // Prefer ResizeClient so the content area matches the requested DIPs;
        // fall back to Resize if unavailable on older Windows App SDK builds.
        if app_window.ResizeClient(size).is_err() {
            super::ignore_error(app_window.Resize(size));
        }
    }
}

fn resolve_layout_char(vkey: u32, key_state: &[u8; 256], hkl: HKL) -> Option<char> {
    let scancode = unsafe { MapVirtualKeyExW(vkey, MAPVK_VK_TO_VSC_EX, Some(hkl)) };
    // Clear Ctrl/Alt bits in our copy so ToUnicodeEx translates the logical
    // character under the active keyboard layout (including shifted punctuation
    // such as Shift+7 -> '/' on German/Nordic layouts), while keeping bit 2
    // (0x4) to avoid mutating the OS dead-key state.
    let mut state = *key_state;
    state[VK_CONTROL.0 as usize] = 0;
    state[VK_MENU.0 as usize] = 0;
    state[0xA2] = 0; // VK_LCONTROL
    state[0xA3] = 0; // VK_RCONTROL
    state[0xA4] = 0; // VK_LMENU
    state[0xA5] = 0; // VK_RMENU
    let mut buf = [0u16; 8];
    let len = unsafe { ToUnicodeEx(vkey, scancode, &state, &mut buf, 0x4, Some(hkl)) };
    if len == 1 {
        let ch = char::from_u32(buf[0] as u32)?;
        if ch.is_ascii() && !ch.is_ascii_control() {
            return Some(ch);
        }
    }
    None
}

fn key_modifiers() -> KeyModifiers {
    let pressed = |vk: windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY| unsafe {
        GetKeyState(vk.0 as i32) < 0
    };
    KeyModifiers {
        primary: pressed(VK_CONTROL),
        shift: pressed(VK_SHIFT),
        alt: pressed(VK_MENU),
    }
}

fn shortcut_from_virtual_key(vkey: VirtualKey) -> Option<KeyShortcut> {
    let KeyModifiers {
        primary,
        mut shift,
        alt,
    } = key_modifiers();

    let key = match vkey {
        VirtualKey::Escape => Key::Escape,
        VirtualKey::Enter => Key::Enter,
        VirtualKey::Back => Key::Backspace,
        VirtualKey::Delete => Key::Delete,
        VirtualKey::Tab => Key::Tab,
        VirtualKey::Up => Key::Up,
        VirtualKey::Down => Key::Down,
        VirtualKey::Left => Key::Left,
        VirtualKey::Right => Key::Right,
        VirtualKey::Home => Key::Home,
        VirtualKey::End => Key::End,
        VirtualKey::PageUp => Key::PageUp,
        VirtualKey::PageDown => Key::PageDown,
        other if (VirtualKey::F1.0..=VirtualKey::F12.0).contains(&other.0) => {
            Key::F((other.0 - VirtualKey::F1.0 + 1) as u8)
        }
        VirtualKey::Divide => {
            shift = false;
            Key::Char('/')
        }
        other if (VirtualKey::A.0..=VirtualKey::Z.0).contains(&other.0) && (primary || alt) => {
            let ch = (b'a' + (other.0 - VirtualKey::A.0) as u8) as char;
            Key::Char(ch)
        }
        other
            if (VirtualKey::Number0.0..=VirtualKey::Number9.0).contains(&other.0)
                && (primary || alt) =>
        {
            let ch = (b'0' + (other.0 - VirtualKey::Number0.0) as u8) as char;
            Key::Char(ch)
        }
        other => {
            let mut key_state = [0u8; 256];
            if unsafe { GetKeyboardState(&mut key_state) }.is_err() {
                return None;
            }
            let hkl = unsafe { GetKeyboardLayout(0) };
            let ch = resolve_layout_char(other.0 as u32, &key_state, hkl)?;
            if !ch.is_ascii_alphabetic() && !primary && !alt {
                shift = false;
            }
            Key::char(ch)
        }
    };
    Some(KeyShortcut::new(
        key,
        KeyModifiers {
            primary,
            shift,
            alt,
        },
    ))
}

impl Component for Window {
    fn setup(self: Box<Self>, ctx: &mut SetupContext) {
        ctx.provide_context(&crate::widgets::WINDOW_INSETS, Default::default());
        ctx.set_static_context(&crate::widgets::CONTENT_INSETS, Default::default());
        let Self {
            title,
            child,
            initial_size: (width, height),
            on_close_request,
            mut desktop,
            on_input,
            color_scheme_override,
            ..
        } = *self;

        let window = XamlWindow::new().expect("failed to create WinUI Window");

        if let Some(handler) = on_input {
            input::observe(ctx, &window, handler);
        }
        apply_initial_size(&window, width, height);
        let (state, hwnd) = watch_window(ctx, &window, &mut desktop);

        if let Some(handler) = on_close_request
            && let Ok(app_window) = window.AppWindow()
        {
            let id = NEXT_CLOSE_HANDLER.with(|next| next.replace(next.get() + 1));
            CLOSE_HANDLERS.with(|handlers| handlers.borrow_mut().insert(id, handler));
            let token = app_window.Closing(&TypedEventHandler::<
                AppWindow,
                AppWindowClosingEventArgs,
            >::new(move |_, args| {
                if let Some(args) = args.as_ref()
                    && let Some(handler) =
                        CLOSE_HANDLERS.with(|handlers| handlers.borrow().get(&id).cloned())
                    && !handler()
                {
                    super::ignore_error(args.SetCancel(true));
                }
                Ok(())
            }));
            ctx.on_cleanup(move || {
                if let Ok(token) = token {
                    super::ignore_error(app_window.RemoveClosing(token));
                }
                CLOSE_HANDLERS.with(|handlers| handlers.borrow_mut().remove(&id));
            });
        }

        ctx.on_cleanup({
            let window = window.clone();
            let state = state.clone();
            move || {
                if !state.closed.get() {
                    super::ignore_error(window.Close());
                }
            }
        });

        let root = Border::new().expect("failed to create WinUI root Border");
        let shell = Grid::new().expect("failed to create WinUI shell Grid");
        if let Some(brush) = page_background_brush() {
            super::ignore_error(root.SetBackground(&brush));
            super::ignore_error(shell.SetBackground(&brush));
        }
        if let Ok(rows) = shell.RowDefinitions() {
            if let Ok(menu_row) = RowDefinition::new() {
                super::ignore_error(menu_row.SetHeight(GridLength {
                    Value: 0.0,
                    GridUnitType: GridUnitType::Auto,
                }));
                super::ignore_error(rows.Append(&menu_row));
            }
            if let Ok(content_row) = RowDefinition::new() {
                super::ignore_error(content_row.SetHeight(GridLength {
                    Value: 1.0,
                    GridUnitType: GridUnitType::Star,
                }));
                super::ignore_error(rows.Append(&content_row));
            }
        }
        let menu_slot = Border::new().expect("failed to create menu bar slot");
        super::ignore_error(menu_slot.SetVisibility(Visibility::Collapsed));
        if let Ok(fe) = menu_slot.cast::<FrameworkElement>() {
            super::ignore_error(Grid::SetRow(&fe, 0));
        }
        if let Ok(fe) = root.cast::<FrameworkElement>() {
            super::ignore_error(Grid::SetRow(&fe, 1));
        }
        let toast_overlay = Border::new().expect("failed to create toast overlay");
        super::ignore_error(toast_overlay.SetHorizontalAlignment(HorizontalAlignment::Center));
        super::ignore_error(toast_overlay.SetVerticalAlignment(VerticalAlignment::Bottom));
        super::ignore_error(toast_overlay.SetMargin(Thickness {
            Left: 24.0,
            Top: 24.0,
            Right: 24.0,
            Bottom: 28.0,
        }));
        super::ignore_error(toast_overlay.SetVisibility(Visibility::Collapsed));
        if let Ok(fe) = toast_overlay.cast::<FrameworkElement>() {
            super::ignore_error(Grid::SetRow(&fe, 1));
        }
        if let Ok(children) = shell.Children() {
            if let Ok(el) = menu_slot.cast::<UIElement>() {
                super::ignore_error(children.Append(&el));
            }
            if let Ok(el) = root.cast::<UIElement>() {
                super::ignore_error(children.Append(&el));
            }
            if let Ok(el) = toast_overlay.cast::<UIElement>() {
                super::ignore_error(children.Append(&el));
            }
        }
        super::ignore_error(window.SetContent(&shell));
        ctx.set_static_context(&TOAST_OVERLAY, toast_overlay);
        if let Ok(element) = root.cast::<FrameworkElement>() {
            ctx.set_static_context(&ROOT_ELEMENT, element);
        }
        let locale = state.locale.clone();
        let rtl = root
            .FlowDirection()
            .is_ok_and(|dir| dir == naui_winui3::Microsoft::UI::Xaml::FlowDirection::RightToLeft);
        ctx.set_context(&crate::widgets::LAYOUT_DIRECTION, move || {
            if rtl {
                crate::widgets::LayoutDirection::Rtl
            } else {
                crate::widgets::LayoutDirection::from_locale(&locale.read())
            }
        });
        let requested_theme = ctx.provide_context(&REQUESTED_THEME, ElementTheme::Default);
        if let Some(scheme_override) = color_scheme_override {
            let shell = shell.clone();
            let root = root.clone();
            let window = window.clone();
            ctx.create_effect(move |_, _| {
                let overridden = scheme_override.read();
                let theme = match overridden {
                    None => ElementTheme::Default,
                    Some(ColorScheme::Light) => ElementTheme::Light,
                    Some(ColorScheme::Dark) => ElementTheme::Dark,
                };
                requested_theme.update_if_changes(theme);
                super::ignore_error(shell.SetRequestedTheme(theme));
                let effective_dark = match overridden {
                    Some(ColorScheme::Dark) => true,
                    Some(ColorScheme::Light) => false,
                    None => root
                        .cast::<FrameworkElement>()
                        .map(|fe| color_scheme(&fe) == ColorScheme::Dark)
                        .unwrap_or(false),
                };
                apply_titlebar_dark_mode(&window, effective_dark);
                apply_root_background(&root, effective_dark, overridden.is_some());
                if let Some(brush) = if overridden.is_some() {
                    page_background_brush_for_scheme(effective_dark).or_else(page_background_brush)
                } else {
                    page_background_brush()
                } {
                    super::ignore_error(shell.SetBackground(&brush));
                }
            });
        }
        let toast = crate::widgets::provide_toast(ctx);
        ctx.child(crate::widgets::ToastHost::<super::WinUI>::new(toast));
        watch_color_scheme(ctx, &window, &root);
        watch_content_bounds(ctx, &root, ContentBounds::sanitized(width, height));

        let shortcuts = provide_shortcuts(ctx, &root);
        let menu_host = super::menu_bar::WinUiWindowMenuHost::new(
            ctx,
            window.clone(),
            menu_slot,
            shortcuts.clone(),
        );
        ctx.set_static_context(&super::menu_bar::WINDOW_MENU_HOST, menu_host);

        ctx.create_effect({
            let window = window.clone();
            move |_, _| {
                PROP_TITLE.call(&window, title.read());
            }
        });

        ctx.set_static_context(
            &super::VIEW_REGISTRY_KEY,
            Rc::new(WindowViewRegistry(root.clone())),
        );

        ctx.boxed_child(child);
        super::ignore_error(window.Activate());
        if let Some(hwnd) = hwnd {
            bind_window_focus(ctx, hwnd, &state, &mut desktop);
        }
        #[cfg(debug_assertions)]
        super::screenshot::maybe_schedule(&window, &super::to_element(&shell));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        KLF_NOTELLSHELL, LoadKeyboardLayoutW, UnloadKeyboardLayout,
    };

    #[test]
    fn resolves_slash_on_non_us_layout_and_numpad_divide() {
        // German (DE-DE, 00000407): Shift+7 produces '/', whereas VK_OEM_2 (0xBF) produces '#'.
        let de_layout =
            unsafe { LoadKeyboardLayoutW(windows::core::w!("00000407"), KLF_NOTELLSHELL) };
        if let Ok(hkl) = de_layout {
            let mut shifted = [0u8; 256];
            shifted[VK_SHIFT.0 as usize] = 0x80;
            assert_eq!(
                resolve_layout_char(VirtualKey::Number7.0 as u32, &shifted, hkl),
                Some('/')
            );

            let unshifted = [0u8; 256];
            assert_ne!(resolve_layout_char(0xBF, &unshifted, hkl), Some('/'));
            let _ = unsafe { UnloadKeyboardLayout(hkl) };
        }
    }
}
