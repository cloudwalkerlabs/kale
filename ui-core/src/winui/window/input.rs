use super::{IWindowNative, InputHandler, Interface, SetupContext, VirtualKey, XamlWindow};
use crate::widgets::{InputEvent, Point, PointerButton, PointerPhase};
use std::cell::RefCell;
use std::collections::HashMap;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Default)]
struct Observers {
    hook: Option<HHOOK>,
    windows: HashMap<usize, InputHandler>,
}

thread_local! {
    static OBSERVERS: RefCell<Observers> = RefCell::new(Observers::default());
}

// XAML controls can handle pointer events before they bubble to the root.
// Observe each dequeued message once on this UI thread, restricted to the
// registered windows and their child HWNDs. Leave the message untouched.
pub(super) fn observe(ctx: &SetupContext, window: &XamlWindow, handler: InputHandler) {
    let Ok(hwnd) = window
        .cast::<IWindowNative>()
        .and_then(|native| unsafe { native.WindowHandle() })
    else {
        return;
    };
    let id = hwnd.0 as usize;
    OBSERVERS.with(|observers| {
        let mut observers = observers.borrow_mut();
        if observers.hook.is_none() {
            let hook = unsafe {
                SetWindowsHookExW(
                    WH_GETMESSAGE,
                    Some(observe_message),
                    None,
                    GetCurrentThreadId(),
                )
            };
            let Ok(hook) = hook else {
                tracing::warn!("could not observe WinUI window input");
                return;
            };
            observers.hook = Some(hook);
        }
        observers.windows.insert(id, handler);
        ctx.on_cleanup(move || remove(hwnd));
    });
}

pub(super) fn remove(hwnd: HWND) {
    OBSERVERS.with(|observers| {
        let mut observers = observers.borrow_mut();
        observers.windows.remove(&(hwnd.0 as usize));
        if observers.windows.is_empty()
            && let Some(hook) = observers.hook.take()
        {
            super::super::ignore_error(unsafe { UnhookWindowsHookEx(hook) });
        }
    });
}

unsafe extern "system" fn observe_message(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && wparam.0 == PM_REMOVE.0 as usize {
        // WH_GETMESSAGE supplies a valid MSG for the duration of the hook.
        let message = unsafe { &*(lparam.0 as *const MSG) };
        let root = unsafe { GetAncestor(message.hwnd, GA_ROOT) };
        let handler =
            OBSERVERS.with(|observers| observers.borrow().windows.get(&(root.0 as usize)).cloned());
        if let Some(handler) = handler
            && let Some(event) = input_event(root, message)
        {
            handler(event);
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

fn input_event(root: HWND, message: &MSG) -> Option<InputEvent> {
    let kind = message.message;
    let code = message.wParam.0 as u32;
    let (phase, button) = match kind {
        WM_KEYDOWN | WM_KEYUP | WM_SYSKEYDOWN | WM_SYSKEYUP => {
            return Some(InputEvent::Key {
                key: super::shortcut_from_virtual_key(VirtualKey(code as i32)).map(|s| s.key),
                code,
                modifiers: super::key_modifiers(),
                pressed: matches!(kind, WM_KEYDOWN | WM_SYSKEYDOWN),
            });
        }
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL | WM_POINTERWHEEL | WM_POINTERHWHEEL => {
            let amount = (code >> 16) as i16 as f32 / 120.0;
            let delta = if matches!(kind, WM_MOUSEHWHEEL | WM_POINTERHWHEEL) {
                Point::new(amount, 0.0)
            } else {
                Point::new(0.0, -amount)
            };
            return Some(InputEvent::Scroll { delta });
        }
        WM_MOUSEMOVE | WM_POINTERUPDATE => (PointerPhase::Move, None),
        WM_POINTERDOWN => (PointerPhase::Down, None),
        WM_POINTERUP => (PointerPhase::Up, None),
        WM_POINTERCAPTURECHANGED => (PointerPhase::Cancel, None),
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => (PointerPhase::Down, Some(PointerButton::Primary)),
        WM_RBUTTONDOWN | WM_RBUTTONDBLCLK => (PointerPhase::Down, Some(PointerButton::Secondary)),
        WM_MBUTTONDOWN | WM_MBUTTONDBLCLK => (PointerPhase::Down, Some(PointerButton::Middle)),
        WM_XBUTTONDOWN | WM_XBUTTONDBLCLK => (PointerPhase::Down, Some(PointerButton::Other)),
        WM_LBUTTONUP => (PointerPhase::Up, Some(PointerButton::Primary)),
        WM_RBUTTONUP => (PointerPhase::Up, Some(PointerButton::Secondary)),
        WM_MBUTTONUP => (PointerPhase::Up, Some(PointerButton::Middle)),
        WM_XBUTTONUP => (PointerPhase::Up, Some(PointerButton::Other)),
        _ => return None,
    };
    let id = if matches!(
        kind,
        WM_POINTERDOWN | WM_POINTERUPDATE | WM_POINTERUP | WM_POINTERCAPTURECHANGED
    ) {
        (code & 0xffff) as usize
    } else {
        0
    };
    let mut point = message.pt;
    if !unsafe { ScreenToClient(root, &mut point) }.as_bool() {
        return None;
    }
    let scale = unsafe { GetDpiForWindow(root) }.max(96) as f32 / 96.0;
    Some(InputEvent::Pointer {
        phase,
        position: Point::new(point.x as f32 / scale, point.y as f32 / scale),
        id,
        button,
    })
}
