use crate::widgets::{
    COLOR_SCHEME, ColorScheme, Key, KeyModifiers, KeyShortcut, Menu, MenuEntry, StandardMenuItem,
    SystemTray, SystemTrayPlatform, TrayEvent, TrayEventHandlers, TrayIcon, combined_enabled,
    normalize_tray_entries, tint_svg_xml,
};
use kale_core::{ComponentId, SetupContext, Signal};
use naui_winui3::Microsoft::UI::Xaml::{Application, Window as XamlWindow};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::c_void;
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_SIZE_F, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_RENDER_TARGET_USAGE_NONE, D2D1CreateFactory,
    ID2D1DeviceContext5, ID2D1Factory,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS,
    DeleteObject, HBITMAP,
};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
    WICBitmapCacheOnLoad, WICBitmapLockRead, WICRect,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::UI::HiDpi::{GetDpiForSystem, GetSystemMetricsForDpi};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_STATE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NIM_SETVERSION, NIN_SELECT, NIS_HIDDEN, NOTIFYICON_VERSION_4, NOTIFYICONDATAW,
    SHCreateMemStream, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyMenu,
    DestroyWindow, GetCursorPos, HICON, HMENU, ICONINFO, IDI_APPLICATION, InsertMenuItemW,
    LoadIconW, MENUITEMINFOW, MFS_CHECKED, MFS_DISABLED, MFS_ENABLED, MFT_RADIOCHECK,
    MFT_SEPARATOR, MFT_STRING, MIIM_FTYPE, MIIM_ID, MIIM_STATE, MIIM_STRING, MIIM_SUBMENU,
    PostMessageW, RegisterClassW, RegisterWindowMessageW, SM_CXSMICON, SetForegroundWindow,
    TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenuEx, WINDOW_EX_STYLE, WINDOW_STYLE,
    WM_APP, WM_CONTEXTMENU, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_MBUTTONUP, WM_NULL, WM_RBUTTONUP,
    WM_SETTINGCHANGE, WNDCLASSW,
};
use windows_core::{Interface, PCSTR, PCWSTR};
use windows_numerics::Matrix3x2;

const WM_TRAY_CALLBACK: u32 = WM_APP + 0x54;
const NIN_KEYSELECT: u32 = NIN_SELECT + 1;
const TRAY_WINDOW_CLASS: &str = "KaleSystemTrayWindowClass";

static NEXT_TRAY_UID: AtomicU32 = AtomicU32::new(1);

thread_local! {
    static CLASS_REGISTERED: Cell<bool> = const { Cell::new(false) };
    static TASKBAR_CREATED_MSG: Cell<u32> = const { Cell::new(0) };
    static KEEP_ALIVE_COUNT: Cell<usize> = const { Cell::new(0) };
    static KEEP_ALIVE_ANCHOR: RefCell<Option<XamlWindow>> = const { RefCell::new(None) };
    static ACTIVE_TRAYS: RefCell<HashMap<isize, Rc<WinTrayInstance>>> = RefCell::new(HashMap::new());
}

fn tray_uid(id: Option<&str>) -> u32 {
    let Some(id) = id else {
        return NEXT_TRAY_UID.fetch_add(1, Ordering::Relaxed) & 0xffff;
    };
    // Use a fixed FNV-1a hash across launches. Version 4 callbacks carry
    // only 16 bits of the ID, and each tray has its own HWND.
    let hash = id.bytes().fold(0x811c9dc5u32, |hash, byte| {
        (hash ^ u32::from(byte)).wrapping_mul(0x01000193)
    });
    (hash ^ (hash >> 16)) & 0xffff
}

fn wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Enables automatic Windows 10/11 dark-mode theming for native Win32 popup
/// menus (`TrackPopupMenuEx`) when available in `uxtheme.dll`.
fn enable_win32_dark_menus() {
    type SetPreferredAppModeFn = unsafe extern "system" fn(i32) -> i32;
    type FlushMenuThemesFn = unsafe extern "system" fn();

    unsafe {
        let name = wide_null("uxtheme.dll");
        let Ok(module) = GetModuleHandleW(PCWSTR(name.as_ptr())) else {
            return;
        };
        if let Some(proc) = GetProcAddress(module, PCSTR(135usize as *const u8)) {
            let set_mode: SetPreferredAppModeFn = std::mem::transmute(proc);
            // 1 = AllowDark (follow system light/dark mode)
            let _ = set_mode(1);
        }
        if let Some(proc) = GetProcAddress(module, PCSTR(136usize as *const u8)) {
            let flush: FlushMenuThemesFn = std::mem::transmute(proc);
            flush();
        }
    }
}

/// Reads Windows' taskbar theme (`SystemUsesLightTheme`) so monochrome template
/// icons adapt cleanly even when the taskbar theme differs from the app theme.
fn taskbar_uses_light_theme(fallback: ColorScheme) -> bool {
    let subkey = wide_null("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    let value = wide_null("SystemUsesLightTheme");
    let mut data: u32 = 0;
    let mut size: u32 = std::mem::size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            PCWSTR(value.as_ptr()),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut data as *mut u32 as *mut c_void),
            Some(&mut size),
        )
    };
    if status.is_ok() {
        data != 0
    } else {
        fallback == ColorScheme::Light
    }
}

fn tray_icon_pixel_size() -> i32 {
    let dpi = unsafe { GetDpiForSystem() };
    let size = unsafe { GetSystemMetricsForDpi(SM_CXSMICON, dpi) };
    if size > 0 { size } else { 32 }
}

/// Creates a Win32 `HICON` from top-down 32bpp BGRA pixel data.
fn hicon_from_bgra(width: i32, height: i32, bgra: &[u8]) -> Option<HICON> {
    if width <= 0 || height <= 0 || !crate::widgets::valid_rgba(width as u32, height as u32, bgra) {
        return None;
    }
    unsafe {
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height, // top-down DIB
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        let color_bmp: HBITMAP =
            CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        if bits.is_null() {
            let _ = DeleteObject(color_bmp.into());
            return None;
        }
        std::ptr::copy_nonoverlapping(bgra.as_ptr(), bits as *mut u8, bgra.len());

        let mask_bmp = CreateBitmap(width, height, 1, 1, None);
        if mask_bmp.is_invalid() {
            let _ = DeleteObject(color_bmp.into());
            return None;
        }
        let icon_info = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask_bmp,
            hbmColor: color_bmp,
        };
        let hicon = CreateIconIndirect(&icon_info).ok();
        let _ = DeleteObject(color_bmp.into());
        let _ = DeleteObject(mask_bmp.into());
        hicon
    }
}

fn render_svg_to_hicon(
    svg_bytes: &[u8],
    intrinsic_w: f32,
    intrinsic_h: f32,
    target_px: i32,
) -> Option<HICON> {
    let px = target_px.max(16) as u32;
    unsafe {
        let wic_factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let wic_bitmap = wic_factory
            .CreateBitmap(px, px, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad)
            .ok()?;

        let d2d_factory: ID2D1Factory =
            D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).ok()?;
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            usage: D2D1_RENDER_TARGET_USAGE_NONE,
            ..Default::default()
        };
        let rt = d2d_factory
            .CreateWicBitmapRenderTarget(&wic_bitmap, &props)
            .ok()?;
        let dc5: ID2D1DeviceContext5 = rt.cast().ok()?;

        let stream = SHCreateMemStream(Some(svg_bytes))?;
        let (vw, vh) = if intrinsic_w > 0.0 && intrinsic_h > 0.0 {
            (intrinsic_w, intrinsic_h)
        } else {
            (px as f32, px as f32)
        };
        let svg_doc = dc5
            .CreateSvgDocument(
                Some(&stream),
                D2D_SIZE_F {
                    width: vw,
                    height: vh,
                },
            )
            .ok()?;

        let scale = (px as f32) / vw.max(vh);
        let dx = ((px as f32) - vw * scale) * 0.5;
        let dy = ((px as f32) - vh * scale) * 0.5;
        let transform = Matrix3x2 {
            M11: scale,
            M12: 0.0,
            M21: 0.0,
            M22: scale,
            M31: dx,
            M32: dy,
        };

        dc5.BeginDraw();
        dc5.Clear(Some(&D2D1_COLOR_F {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.0,
        }));
        dc5.SetTransform(&transform);
        dc5.DrawSvgDocument(&svg_doc);
        dc5.EndDraw(None, None).ok()?;

        let lock_rect = WICRect {
            X: 0,
            Y: 0,
            Width: px as i32,
            Height: px as i32,
        };
        let lock = wic_bitmap
            .Lock(&lock_rect, WICBitmapLockRead.0 as u32)
            .ok()?;
        let stride = lock.GetStride().ok()? as usize;
        let mut buf_len = 0u32;
        let mut buf_ptr: *mut u8 = std::ptr::null_mut();
        lock.GetDataPointer(&mut buf_len, &mut buf_ptr).ok()?;
        if buf_ptr.is_null() {
            return None;
        }
        let src = std::slice::from_raw_parts(buf_ptr, buf_len as usize);
        let mut bgra = Vec::with_capacity((px as usize) * (px as usize) * 4);
        for y in 0..(px as usize) {
            let row_start = y * stride;
            let row_end = row_start + (px as usize) * 4;
            if row_end <= src.len() {
                bgra.extend_from_slice(&src[row_start..row_end]);
            }
        }
        hicon_from_bgra(px as i32, px as i32, &bgra)
    }
}

pub(super) fn hicon_from_rgba(width: u32, height: u32, pixels: &[u8]) -> Option<HICON> {
    if !crate::widgets::valid_rgba(width, height, pixels) {
        return None;
    }
    let mut bgra = Vec::with_capacity(pixels.len());
    for px in pixels.chunks_exact(4) {
        let a = u16::from(px[3]);
        let pr = ((u16::from(px[0]) * a + 127) / 255) as u8;
        let pg = ((u16::from(px[1]) * a + 127) / 255) as u8;
        let pb = ((u16::from(px[2]) * a + 127) / 255) as u8;
        bgra.push(pb);
        bgra.push(pg);
        bgra.push(pr);
        bgra.push(px[3]);
    }
    hicon_from_bgra(width as i32, height as i32, &bgra)
}

fn hicon_for_tray_icon(icon: &TrayIcon, scheme: ColorScheme) -> Option<(HICON, bool)> {
    let target_px = tray_icon_pixel_size();
    match icon {
        TrayIcon::Template(asset) => {
            let raw = match scheme {
                ColorScheme::Dark => asset.dark_bytes.or(asset.light_bytes),
                ColorScheme::Light => asset.light_bytes,
            }?;
            let hex = if taskbar_uses_light_theme(scheme) {
                "#181a1f"
            } else {
                "#f5f7fa"
            };
            let tinted = tint_svg_xml(raw, hex);
            render_svg_to_hicon(&tinted, asset.width, asset.height, target_px)
                .map(|icon| (icon, true))
        }
        TrayIcon::Vector(asset) => {
            let raw = match scheme {
                ColorScheme::Dark => asset.dark_bytes.or(asset.light_bytes),
                ColorScheme::Light => asset.light_bytes,
            }?;
            render_svg_to_hicon(raw, asset.width, asset.height, target_px).map(|icon| (icon, true))
        }
        TrayIcon::Rgba {
            width,
            height,
            pixels,
        } => hicon_from_rgba(*width, *height, pixels).map(|icon| (icon, true)),
        TrayIcon::None => None,
    }
}

fn default_app_hicon() -> Option<(HICON, bool)> {
    unsafe { LoadIconW(None, IDI_APPLICATION).ok().map(|h| (h, false)) }
}

fn format_shortcut_hint(shortcut: KeyShortcut) -> String {
    let mut parts: Vec<String> = Vec::new();
    let KeyModifiers {
        primary,
        shift,
        alt,
    } = shortcut.modifiers;
    if primary {
        parts.push("Ctrl".into());
    }
    if alt {
        parts.push("Alt".into());
    }
    if shift {
        parts.push("Shift".into());
    }
    let key = match shortcut.key {
        Key::Char(c) => c.to_ascii_uppercase().to_string(),
        Key::Escape => "Esc".into(),
        Key::Enter => "Enter".into(),
        Key::Backspace => "Backspace".into(),
        Key::Delete => "Del".into(),
        Key::Tab => "Tab".into(),
        Key::Up => "Up".into(),
        Key::Down => "Down".into(),
        Key::Left => "Left".into(),
        Key::Right => "Right".into(),
        Key::Home => "Home".into(),
        Key::End => "End".into(),
        Key::PageUp => "PgUp".into(),
        Key::PageDown => "PgDn".into(),
        Key::F(n) => format!("F{n}"),
    };
    parts.push(key);
    parts.join("+")
}

#[derive(Clone)]
enum WinMenuNode {
    Action {
        title: Rc<RefCell<String>>,
        enabled: Rc<RefCell<bool>>,
        shortcut: Option<KeyShortcut>,
        on_invoke: Rc<dyn Fn()>,
    },
    Toggle {
        title: Rc<RefCell<String>>,
        checked: Rc<Cell<bool>>,
        enabled: Rc<RefCell<bool>>,
        shortcut: Option<KeyShortcut>,
        is_radio: bool,
        on_invoke: Rc<dyn Fn()>,
    },
    Submenu {
        title: Rc<RefCell<String>>,
        enabled: Rc<RefCell<bool>>,
        children: Rc<RefCell<Vec<WinMenuNode>>>,
    },
    Separator,
    Dynamic(Rc<RefCell<Vec<WinMenuNode>>>),
}

fn mount_win_menu_entries(
    ctx: &SetupContext,
    parent_enabled: &Rc<dyn Signal<Value = bool>>,
    entries: Vec<MenuEntry>,
) -> Vec<WinMenuNode> {
    let mut out = Vec::new();
    for entry in entries {
        match entry {
            MenuEntry::Action(action) => {
                let title = Rc::new(RefCell::new(String::new()));
                let enabled = Rc::new(RefCell::new(true));
                {
                    let slot = title.clone();
                    let sig = action.title.clone();
                    ctx.create_effect(move |_, _| *slot.borrow_mut() = sig.read());
                }
                {
                    let slot = enabled.clone();
                    let sig = combined_enabled(parent_enabled, action.enabled.clone());
                    ctx.create_effect(move |_, _| *slot.borrow_mut() = sig.read());
                }
                let shortcut = action.shortcut;
                let on_invoke: Rc<dyn Fn()> = Rc::new(move || action.invoke());
                out.push(WinMenuNode::Action {
                    title,
                    enabled,
                    shortcut,
                    on_invoke,
                });
            }
            MenuEntry::Toggle(toggle) => {
                let title = Rc::new(RefCell::new(String::new()));
                let checked = Rc::new(Cell::new(false));
                let enabled = Rc::new(RefCell::new(true));
                {
                    let slot = title.clone();
                    let sig = toggle.title.clone();
                    ctx.create_effect(move |_, _| *slot.borrow_mut() = sig.read());
                }
                {
                    let slot = checked.clone();
                    let sig = toggle.checked.clone();
                    ctx.create_effect(move |_, _| slot.set(sig.read()));
                }
                {
                    let slot = enabled.clone();
                    let sig = combined_enabled(parent_enabled, toggle.enabled.clone());
                    ctx.create_effect(move |_, _| *slot.borrow_mut() = sig.read());
                }
                let shortcut = toggle.shortcut;
                let on_invoke: Rc<dyn Fn()> = Rc::new(move || toggle.toggle());
                out.push(WinMenuNode::Toggle {
                    title,
                    checked,
                    enabled,
                    shortcut,
                    is_radio: false,
                    on_invoke,
                });
            }
            MenuEntry::RadioGroup(group) => {
                let group = Rc::new(group);
                for (index, option) in group.options.iter().enumerate() {
                    let title = Rc::new(RefCell::new(String::new()));
                    let checked = Rc::new(Cell::new(false));
                    let enabled = Rc::new(RefCell::new(true));
                    {
                        let slot = title.clone();
                        let sig = option.title.clone();
                        ctx.create_effect(move |_, _| *slot.borrow_mut() = sig.read());
                    }
                    {
                        let slot = checked.clone();
                        let sig = group.selected.clone();
                        ctx.create_effect(move |_, _| slot.set(sig.read() == Some(index)));
                    }
                    {
                        let slot = enabled.clone();
                        let sig = combined_enabled(parent_enabled, group.enabled.clone());
                        ctx.create_effect(move |_, _| *slot.borrow_mut() = sig.read());
                    }
                    let g = group.clone();
                    let on_invoke: Rc<dyn Fn()> = Rc::new(move || g.select(index));
                    out.push(WinMenuNode::Toggle {
                        title,
                        checked,
                        enabled,
                        shortcut: None,
                        is_radio: true,
                        on_invoke,
                    });
                }
            }
            MenuEntry::Submenu(Menu {
                title,
                enabled: sub_enabled,
                entries: sub_entries,
                ..
            }) => {
                let title_slot = Rc::new(RefCell::new(String::new()));
                let enabled_slot = Rc::new(RefCell::new(true));
                let combined = combined_enabled(parent_enabled, sub_enabled);
                {
                    let slot = title_slot.clone();
                    ctx.create_effect(move |_, _| *slot.borrow_mut() = title.read());
                }
                {
                    let slot = enabled_slot.clone();
                    let sig = combined.clone();
                    ctx.create_effect(move |_, _| *slot.borrow_mut() = sig.read());
                }
                let normalized = normalize_tray_entries(sub_entries, false);
                let children = Rc::new(RefCell::new(mount_win_menu_entries(
                    ctx, &combined, normalized,
                )));
                out.push(WinMenuNode::Submenu {
                    title: title_slot,
                    enabled: enabled_slot,
                    children,
                });
            }
            MenuEntry::Separator => out.push(WinMenuNode::Separator),
            MenuEntry::Standard(std_item) => {
                if std_item.kind != StandardMenuItem::Quit {
                    continue;
                }
                let title = Rc::new(RefCell::new(std_item.kind.default_title(None)));
                if let Some(title_sig) = std_item.title {
                    let slot = title.clone();
                    ctx.create_effect(move |_, _| *slot.borrow_mut() = title_sig.read());
                }
                let enabled = Rc::new(RefCell::new(true));
                let slot = enabled.clone();
                let parent = parent_enabled.clone();
                ctx.create_effect(move |_, _| *slot.borrow_mut() = parent.read());
                out.push(WinMenuNode::Action {
                    title,
                    enabled,
                    shortcut: std_item.kind.default_shortcut(),
                    on_invoke: Rc::new(quit_winui_app),
                });
            }
            MenuEntry::Dynamic(section) => {
                let slot: Rc<RefCell<Vec<WinMenuNode>>> = Rc::new(RefCell::new(Vec::new()));
                let parent_comp = ctx.component_id();
                let child_scope: Rc<RefCell<Option<ComponentId>>> = Rc::new(RefCell::new(None));
                let slot_for_effect = slot.clone();
                let child_for_effect = child_scope.clone();
                let parent_en = parent_enabled.clone();
                ctx.create_effect(move |scope, _| {
                    let next_entries = section.build_flat_tray(false);
                    if let Some(prev) = child_for_effect.borrow_mut().take() {
                        scope.dispose_component(prev);
                    }
                    let (comp_id, mounted) = scope.setup_child(parent_comp, |child_ctx| {
                        mount_win_menu_entries(child_ctx, &parent_en, next_entries)
                    });
                    *child_for_effect.borrow_mut() = Some(comp_id);
                    *slot_for_effect.borrow_mut() = mounted;
                });
                let scope_for_cleanup = ctx.scope();
                ctx.on_cleanup(move || {
                    if let Some(prev) = child_scope.borrow_mut().take() {
                        scope_for_cleanup.dispose_component(prev);
                    }
                });
                out.push(WinMenuNode::Dynamic(slot));
            }
        }
    }
    out
}

fn flatten_win_menu(nodes: &[WinMenuNode]) -> Vec<WinMenuNode> {
    let mut flat = Vec::new();
    for node in nodes {
        match node {
            WinMenuNode::Dynamic(slot) => {
                for child in flatten_win_menu(&slot.borrow()) {
                    if matches!(child, WinMenuNode::Separator)
                        && (flat.is_empty() || matches!(flat.last(), Some(WinMenuNode::Separator)))
                    {
                        continue;
                    }
                    flat.push(child);
                }
            }
            WinMenuNode::Separator => {
                if !flat.is_empty() && !matches!(flat.last(), Some(WinMenuNode::Separator)) {
                    flat.push(WinMenuNode::Separator);
                }
            }
            other => flat.push(other.clone()),
        }
    }
    while matches!(flat.last(), Some(WinMenuNode::Separator)) {
        flat.pop();
    }
    flat
}

fn populate_hmenu(
    hmenu: HMENU,
    nodes: &[WinMenuNode],
    next_id: &mut u32,
    actions: &mut HashMap<u32, Rc<dyn Fn()>>,
) {
    let flat = flatten_win_menu(nodes);
    let mut pos = 0u32;
    for node in flat {
        match node {
            WinMenuNode::Separator => {
                let mii = MENUITEMINFOW {
                    cbSize: std::mem::size_of::<MENUITEMINFOW>() as u32,
                    fMask: MIIM_FTYPE,
                    fType: MFT_SEPARATOR,
                    ..Default::default()
                };
                let _ = unsafe { InsertMenuItemW(hmenu, pos, true, &mii) };
                pos += 1;
            }
            WinMenuNode::Action {
                title,
                enabled,
                shortcut,
                on_invoke,
            } => {
                let id = *next_id;
                *next_id += 1;
                actions.insert(id, on_invoke);
                let mut text = title.borrow().replace('&', "&&");
                if let Some(sc) = shortcut {
                    text.push('\t');
                    text.push_str(&format_shortcut_hint(sc));
                }
                let mut wide = wide_null(&text);
                let mii = MENUITEMINFOW {
                    cbSize: std::mem::size_of::<MENUITEMINFOW>() as u32,
                    fMask: MIIM_FTYPE | MIIM_ID | MIIM_STATE | MIIM_STRING,
                    fType: MFT_STRING,
                    fState: if *enabled.borrow() {
                        MFS_ENABLED
                    } else {
                        MFS_DISABLED
                    },
                    wID: id,
                    dwTypeData: windows_core::PWSTR(wide.as_mut_ptr()),
                    ..Default::default()
                };
                let _ = unsafe { InsertMenuItemW(hmenu, pos, true, &mii) };
                pos += 1;
            }
            WinMenuNode::Toggle {
                title,
                checked,
                enabled,
                shortcut,
                is_radio,
                on_invoke,
            } => {
                let id = *next_id;
                *next_id += 1;
                actions.insert(id, on_invoke);
                let mut text = title.borrow().replace('&', "&&");
                if let Some(sc) = shortcut {
                    text.push('\t');
                    text.push_str(&format_shortcut_hint(sc));
                }
                let mut wide = wide_null(&text);
                let mut f_type = MFT_STRING;
                if is_radio {
                    f_type |= MFT_RADIOCHECK;
                }
                let mut f_state = if *enabled.borrow() {
                    MFS_ENABLED
                } else {
                    MFS_DISABLED
                };
                if checked.get() {
                    f_state |= MFS_CHECKED;
                }
                let mii = MENUITEMINFOW {
                    cbSize: std::mem::size_of::<MENUITEMINFOW>() as u32,
                    fMask: MIIM_FTYPE | MIIM_ID | MIIM_STATE | MIIM_STRING,
                    fType: f_type,
                    fState: f_state,
                    wID: id,
                    dwTypeData: windows_core::PWSTR(wide.as_mut_ptr()),
                    ..Default::default()
                };
                let _ = unsafe { InsertMenuItemW(hmenu, pos, true, &mii) };
                pos += 1;
            }
            WinMenuNode::Submenu {
                title,
                enabled,
                children,
            } => {
                let Ok(sub_hmenu) = (unsafe { CreatePopupMenu() }) else {
                    continue;
                };
                populate_hmenu(sub_hmenu, &children.borrow(), next_id, actions);
                let text = title.borrow().replace('&', "&&");
                let mut wide = wide_null(&text);
                let mii = MENUITEMINFOW {
                    cbSize: std::mem::size_of::<MENUITEMINFOW>() as u32,
                    fMask: MIIM_FTYPE | MIIM_STATE | MIIM_STRING | MIIM_SUBMENU,
                    fType: MFT_STRING,
                    fState: if *enabled.borrow() {
                        MFS_ENABLED
                    } else {
                        MFS_DISABLED
                    },
                    hSubMenu: sub_hmenu,
                    dwTypeData: windows_core::PWSTR(wide.as_mut_ptr()),
                    ..Default::default()
                };
                let _ = unsafe { InsertMenuItemW(hmenu, pos, true, &mii) };
                pos += 1;
            }
            WinMenuNode::Dynamic(_) => unreachable!(),
        }
    }
}

struct WinTrayInstance {
    hwnd: HWND,
    uid: u32,
    opens_menu_on_left_click: bool,
    handlers: TrayEventHandlers,
    menu_nodes: Option<Rc<RefCell<Vec<WinMenuNode>>>>,
    icon_state: RefCell<(TrayIcon, ColorScheme)>,
    owned_hicon: Cell<Option<HICON>>,
    current_hicon: Cell<Option<HICON>>,
    tooltip: RefCell<String>,
    visible: Cell<bool>,
    added: Cell<bool>,
}

impl WinTrayInstance {
    fn build_nid(
        &self,
        flags: windows::Win32::UI::Shell::NOTIFY_ICON_DATA_FLAGS,
    ) -> NOTIFYICONDATAW {
        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: self.uid,
            uFlags: flags,
            uCallbackMessage: WM_TRAY_CALLBACK,
            ..Default::default()
        };
        if let Some(hicon) = self.current_hicon.get() {
            nid.hIcon = hicon;
        }
        let tip = self.tooltip.borrow();
        let wide: Vec<u16> = tip.encode_utf16().take(127).collect();
        for (i, ch) in wide.into_iter().enumerate() {
            nid.szTip[i] = ch;
        }
        nid.dwStateMask = NIS_HIDDEN;
        nid.dwState = if self.visible.get() {
            Default::default()
        } else {
            NIS_HIDDEN
        };
        nid.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        nid
    }

    fn add_to_shell(&self) {
        let flags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_STATE | NIF_SHOWTIP;
        let nid = self.build_nid(flags);
        let ok = unsafe { Shell_NotifyIconW(NIM_ADD, &nid) }.as_bool();
        if ok {
            self.added.set(true);
            let mut ver_nid = self.build_nid(Default::default());
            ver_nid.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            let _ = unsafe { Shell_NotifyIconW(NIM_SETVERSION, &ver_nid) };
        }
    }

    fn modify_shell(&self, flags: windows::Win32::UI::Shell::NOTIFY_ICON_DATA_FLAGS) {
        if !self.added.get() {
            self.add_to_shell();
            return;
        }
        let nid = self.build_nid(flags);
        let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &nid) };
    }

    fn apply_icon(&self, icon: TrayIcon, scheme: ColorScheme) {
        *self.icon_state.borrow_mut() = (icon.clone(), scheme);
        let next = hicon_for_tray_icon(&icon, scheme).or_else(default_app_hicon);
        let prev_owned = self.owned_hicon.take();
        if let Some((hicon, owned)) = next {
            self.current_hicon.set(Some(hicon));
            if owned {
                self.owned_hicon.set(Some(hicon));
            }
        } else {
            self.current_hicon.set(None);
        }
        self.modify_shell(NIF_ICON);
        if let Some(old) = prev_owned {
            let _ = unsafe { DestroyIcon(old) };
        }
    }

    fn refresh_theme_icon(&self) {
        let (icon, scheme) = self.icon_state.borrow().clone();
        if matches!(icon, TrayIcon::Template(_)) {
            self.apply_icon(icon, scheme);
        }
    }

    fn show_popup_menu(&self) {
        let Some(nodes) = &self.menu_nodes else {
            return;
        };
        self.handlers.dispatch(TrayEvent::MenuOpening);
        let Ok(hmenu) = (unsafe { CreatePopupMenu() }) else {
            self.handlers.dispatch(TrayEvent::MenuClosed);
            return;
        };
        let mut next_id = 1000u32;
        let mut actions: HashMap<u32, Rc<dyn Fn()>> = HashMap::new();
        populate_hmenu(hmenu, &nodes.borrow(), &mut next_id, &mut actions);

        let mut pt = POINT::default();
        let _ = unsafe { GetCursorPos(&mut pt) };
        let _ = unsafe { SetForegroundWindow(self.hwnd) };
        let selected = unsafe {
            TrackPopupMenuEx(
                hmenu,
                (TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON).0,
                pt.x,
                pt.y,
                self.hwnd,
                None,
            )
        };
        let _ = unsafe { PostMessageW(Some(self.hwnd), WM_NULL, WPARAM(0), LPARAM(0)) };
        let _ = unsafe { DestroyMenu(hmenu) };
        self.handlers.dispatch(TrayEvent::MenuClosed);

        if selected.0 > 0
            && let Some(action) = actions.get(&(selected.0 as u32))
        {
            action();
        }
    }

    fn remove_and_destroy(&self) {
        if self.added.replace(false) {
            let nid = self.build_nid(Default::default());
            let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &nid) };
        }
        if let Some(old) = self.owned_hicon.take() {
            let _ = unsafe { DestroyIcon(old) };
        }
        self.current_hicon.set(None);
        if !self.hwnd.0.is_null() {
            let _ = unsafe { DestroyWindow(self.hwnd) };
        }
    }
}

unsafe extern "system" fn tray_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let taskbar_created = TASKBAR_CREATED_MSG.with(|m| m.get());
    if taskbar_created != 0 && msg == taskbar_created {
        let tray = ACTIVE_TRAYS.with(|map| map.borrow().get(&(hwnd.0 as isize)).cloned());
        if let Some(tray) = tray {
            tray.added.set(false);
            tray.add_to_shell();
        }
        return LRESULT(0);
    }

    if msg == WM_SETTINGCHANGE {
        let tray = ACTIVE_TRAYS.with(|map| map.borrow().get(&(hwnd.0 as isize)).cloned());
        if let Some(tray) = tray {
            tray.refresh_theme_icon();
        }
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }

    if msg == WM_TRAY_CALLBACK {
        let tray = ACTIVE_TRAYS.with(|map| map.borrow().get(&(hwnd.0 as isize)).cloned());
        if let Some(tray) = tray {
            let event_code = (lparam.0 & 0xffff) as u32;
            match event_code {
                NIN_SELECT | NIN_KEYSELECT | WM_LBUTTONUP => {
                    tray.handlers.dispatch(TrayEvent::Click);
                    if tray.opens_menu_on_left_click {
                        tray.show_popup_menu();
                    }
                }
                WM_LBUTTONDBLCLK => {
                    tray.handlers.dispatch(TrayEvent::DoubleClick);
                }
                WM_CONTEXTMENU | WM_RBUTTONUP => {
                    tray.handlers.dispatch(TrayEvent::SecondaryClick);
                    tray.show_popup_menu();
                }
                WM_MBUTTONUP => {
                    tray.handlers.dispatch(TrayEvent::MiddleClick);
                }
                _ => {}
            }
        }
        return LRESULT(0);
    }

    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn ensure_tray_window_class() {
    CLASS_REGISTERED.with(|reg| {
        if reg.get() {
            return;
        }
        enable_win32_dark_menus();
        let taskbar_msg_name = wide_null("TaskbarCreated");
        let taskbar_msg = unsafe { RegisterWindowMessageW(PCWSTR(taskbar_msg_name.as_ptr())) };
        TASKBAR_CREATED_MSG.with(|m| m.set(taskbar_msg));

        let class_name = wide_null(TRAY_WINDOW_CLASS);
        let hinstance = unsafe { GetModuleHandleW(None) }.unwrap_or_default();
        let wc = WNDCLASSW {
            lpfnWndProc: Some(tray_wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: PCWSTR(class_name.as_ptr()),
            ..Default::default()
        };
        unsafe { RegisterClassW(&wc) };
        reg.set(true);
    });
}

fn create_hidden_tray_window() -> Option<HWND> {
    ensure_tray_window_class();
    let class_name = wide_null(TRAY_WINDOW_CLASS);
    let title = wide_null("KaleSystemTray");
    let hinstance = unsafe { GetModuleHandleW(None) }.unwrap_or_default();
    // Create a hidden top-level window (NOT HWND_MESSAGE) so it receives the
    // broadcast TaskbarCreated message if explorer.exe restarts.
    unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            PCWSTR(class_name.as_ptr()),
            PCWSTR(title.as_ptr()),
            WINDOW_STYLE::default(),
            0,
            0,
            0,
            0,
            None,
            None,
            Some(hinstance.into()),
            None,
        )
        .ok()
    }
}

fn acquire_keep_alive() {
    let prev = KEEP_ALIVE_COUNT.with(|c| {
        let p = c.get();
        c.set(p + 1);
        p
    });
    if prev == 0 {
        KEEP_ALIVE_ANCHOR.with(|slot| {
            if slot.borrow().is_none()
                && let Ok(anchor) = XamlWindow::new()
            {
                if let Ok(app_window) = anchor.AppWindow() {
                    super::ignore_error(app_window.SetIsShownInSwitchers(false));
                    super::ignore_error(app_window.Hide());
                }
                *slot.borrow_mut() = Some(anchor);
            }
        });
    }
}

fn release_keep_alive() {
    let remaining = KEEP_ALIVE_COUNT.with(|c| {
        let next = c.get().saturating_sub(1);
        c.set(next);
        next
    });
    if remaining == 0 {
        KEEP_ALIVE_ANCHOR.with(|slot| {
            if let Some(anchor) = slot.borrow_mut().take() {
                super::ignore_error(anchor.Close());
            }
        });
    }
}

pub(super) fn cleanup_all() {
    let trays: Vec<Rc<WinTrayInstance>> =
        ACTIVE_TRAYS.with(|map| map.borrow_mut().drain().map(|(_, v)| v).collect());
    for tray in trays {
        tray.remove_and_destroy();
    }
    KEEP_ALIVE_COUNT.with(|c| c.set(0));
    KEEP_ALIVE_ANCHOR.with(|slot| {
        if let Some(anchor) = slot.borrow_mut().take() {
            super::ignore_error(anchor.Close());
        }
    });
}

fn quit_winui_app() {
    cleanup_all();
    if let Ok(app) = Application::Current() {
        super::ignore_error(app.Exit());
    }
}

impl SystemTrayPlatform for super::platform::WinUI {
    fn mount_system_tray(ctx: &mut SetupContext, tray: SystemTray<Self>) {
        let spec = tray.into_spec();
        let opens_menu_on_left_click = spec.opens_menu_on_left_click();
        let keep_alive = spec.keep_alive;
        if keep_alive {
            acquire_keep_alive();
        }

        let Some(hwnd) = create_hidden_tray_window() else {
            tracing::warn!("SystemTray: failed to create Win32 tray host window");
            ctx.on_cleanup(move || {
                if keep_alive {
                    release_keep_alive();
                }
            });
            return;
        };

        let menu_nodes = spec.menu_entries.map(|entries| {
            let root_enabled: Rc<dyn Signal<Value = bool>> = Rc::new(true);
            let normalized = normalize_tray_entries(entries, false);
            Rc::new(RefCell::new(mount_win_menu_entries(
                ctx,
                &root_enabled,
                normalized,
            )))
        });

        let uid = tray_uid(spec.id.as_deref());
        let instance = Rc::new(WinTrayInstance {
            hwnd,
            uid,
            opens_menu_on_left_click,
            handlers: spec.handlers,
            menu_nodes,
            icon_state: RefCell::new((TrayIcon::None, ColorScheme::Light)),
            owned_hicon: Cell::new(None),
            current_hicon: Cell::new(None),
            tooltip: RefCell::new(String::new()),
            visible: Cell::new(true),
            added: Cell::new(false),
        });

        ACTIVE_TRAYS.with(|map| {
            map.borrow_mut().insert(hwnd.0 as isize, instance.clone());
        });

        // Reactive icon.
        {
            let inst = instance.clone();
            let icon_sig = spec.icon.clone();
            let color_scheme = ctx.use_context(&COLOR_SCHEME);
            ctx.create_effect(move |_, _| {
                let icon = icon_sig.read();
                let scheme = color_scheme
                    .as_ref()
                    .map(Signal::read)
                    .unwrap_or(ColorScheme::Light);
                inst.apply_icon(icon, scheme);
            });
        }

        // Reactive tooltip.
        if let Some(tooltip_sig) = spec.tooltip.clone() {
            let inst = instance.clone();
            ctx.create_effect(move |_, _| {
                *inst.tooltip.borrow_mut() = tooltip_sig.read();
                inst.modify_shell(NIF_TIP | NIF_SHOWTIP);
            });
        }

        // Reactive visibility.
        {
            let inst = instance.clone();
            let vis_sig = spec.visible.clone();
            ctx.create_effect(move |_, _| {
                inst.visible.set(vis_sig.read());
                inst.modify_shell(NIF_STATE);
            });
        }

        // Ensure added even if icon was None.
        if !instance.added.get() {
            instance.add_to_shell();
        }

        let hwnd_key = hwnd.0 as isize;
        ctx.on_cleanup(move || {
            let removed = ACTIVE_TRAYS.with(|map| map.borrow_mut().remove(&hwnd_key));
            if let Some(inst) = removed {
                inst.remove_and_destroy();
            }
            if keep_alive {
                release_keep_alive();
            }
        });
    }

    fn quit_app() {
        quit_winui_app();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_tray_ids_are_stable_across_mounts() {
        let first = tray_uid(Some("sync"));
        assert_ne!(first, tray_uid(Some("status")));
        assert!(first <= u16::MAX as u32);
        assert_eq!(first, tray_uid(Some("sync")));
    }
}
