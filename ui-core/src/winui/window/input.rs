use super::{IWindowNative, InputHandler, Interface, SetupContext, VirtualKey, XamlWindow};
use crate::widgets::{InputEvent, Point, PointerButton, PointerPhase};
use std::cell::RefCell;
use std::collections::HashMap;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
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
    if code == HC_ACTION as i32 && (wparam.0 & PM_REMOVE.0 as usize) != 0 {
        // WH_GETMESSAGE supplies a valid MSG for the duration of the hook.
        let message = unsafe { &*(lparam.0 as *const MSG) };
        if !message.hwnd.0.is_null() {
            let root = unsafe { GetAncestor(message.hwnd, GA_ROOT) };
            let handler = OBSERVERS
                .with(|observers| observers.borrow().windows.get(&(root.0 as usize)).cloned());
            if let Some(handler) = handler
                && let Some(event) = input_event(root, message)
            {
                handler(event);
            }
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
            if amount == 0.0 {
                return None;
            }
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
    // WM_POINTERDOWN/UPDATE/UP pack the contact's screen coordinates in lParam;
    // MSG.pt tracks the cursor rather than individual touch contacts.
    let mut point = pointer_screen_point(kind, message.lParam, message.pt);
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

fn pointer_screen_point(kind: u32, lparam: LPARAM, msg_pt: POINT) -> POINT {
    if matches!(kind, WM_POINTERDOWN | WM_POINTERUPDATE | WM_POINTERUP) {
        POINT {
            x: (lparam.0 as i16) as i32,
            y: ((lparam.0 >> 16) as i16) as i32,
        }
    } else {
        msg_pt
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pointer_screen_point_uses_lparam_for_pointer_contacts_and_handles_negative_coords() {
        let fallback = POINT { x: 10, y: 20 };
        let x: i16 = -120;
        let y: i16 = 340;
        let packed = LPARAM(((y as u16 as isize) << 16) | (x as u16 as isize));

        let contact = pointer_screen_point(WM_POINTERDOWN, packed, fallback);
        assert_eq!((contact.x, contact.y), (-120, 340));

        let mouse = pointer_screen_point(WM_MOUSEMOVE, packed, fallback);
        assert_eq!((mouse.x, mouse.y), (10, 20));

        let cancel = pointer_screen_point(WM_POINTERCAPTURECHANGED, packed, fallback);
        assert_eq!((cancel.x, cancel.y), (10, 20));
    }
}
