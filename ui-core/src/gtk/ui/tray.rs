use crate::widgets::{
    COLOR_SCHEME, ColorScheme, Key, KeyShortcut, Menu, MenuEntry, StandardMenuItem, SystemTray,
    SystemTrayPlatform, SystemTraySpec, TrayEvent, TrayIcon, TrayScrollOrientation,
    combined_enabled, normalize_tray_entries, tint_svg_xml,
};
use gtk4::cairo;
use gtk4::gio::prelude::*;
use gtk4::glib::variant::ToVariant;
use gtk4::{gio, glib};
use kale_core::{ComponentId, SetupContext, Signal};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicI32, AtomicU64, Ordering};

static NEXT_TRAY_ID: AtomicU64 = AtomicU64::new(1);
static NEXT_MENU_ITEM_ID: AtomicI32 = AtomicI32::new(1);

thread_local! {
    static KEEP_ALIVE_COUNT: Cell<usize> = const { Cell::new(0) };
    static PRIMARY_PATH_IN_USE: Cell<bool> = const { Cell::new(false) };
}

pub(super) fn has_keep_alive() -> bool {
    KEEP_ALIVE_COUNT.with(|c| c.get() > 0)
}

const SNI_INTERFACE: &str = "org.kde.StatusNotifierItem";
const SNI_WATCHER_BUS: &str = "org.kde.StatusNotifierWatcher";
const SNI_WATCHER_PATH: &str = "/StatusNotifierWatcher";
const DBUSMENU_INTERFACE: &str = "com.canonical.dbusmenu";

const SNI_INTROSPECTION_XML: &str = r#"
<node>
  <interface name="org.kde.StatusNotifierItem">
    <property name="Category" type="s" access="read"/>
    <property name="Id" type="s" access="read"/>
    <property name="Title" type="s" access="read"/>
    <property name="Status" type="s" access="read"/>
    <property name="WindowId" type="u" access="read"/>
    <property name="IconName" type="s" access="read"/>
    <property name="IconThemePath" type="s" access="read"/>
    <property name="IconPixmap" type="a(iiay)" access="read"/>
    <property name="OverlayIconName" type="s" access="read"/>
    <property name="OverlayIconPixmap" type="a(iiay)" access="read"/>
    <property name="AttentionIconName" type="s" access="read"/>
    <property name="AttentionIconPixmap" type="a(iiay)" access="read"/>
    <property name="AttentionMovieName" type="s" access="read"/>
    <property name="ToolTip" type="(sa(iiay)ss)" access="read"/>
    <property name="ItemIsMenu" type="b" access="read"/>
    <property name="Menu" type="o" access="read"/>
    <property name="XAyatanaLabel" type="s" access="read"/>
    <property name="XAyatanaLabelGuide" type="s" access="read"/>
    <property name="XAyatanaOrderingIndex" type="u" access="read"/>
    <method name="ContextMenu">
      <arg name="x" type="i" direction="in"/>
      <arg name="y" type="i" direction="in"/>
    </method>
    <method name="Activate">
      <arg name="x" type="i" direction="in"/>
      <arg name="y" type="i" direction="in"/>
    </method>
    <method name="SecondaryActivate">
      <arg name="x" type="i" direction="in"/>
      <arg name="y" type="i" direction="in"/>
    </method>
    <method name="Scroll">
      <arg name="delta" type="i" direction="in"/>
      <arg name="orientation" type="s" direction="in"/>
    </method>
    <signal name="NewTitle"/>
    <signal name="NewIcon"/>
    <signal name="NewAttentionIcon"/>
    <signal name="NewOverlayIcon"/>
    <signal name="NewToolTip"/>
    <signal name="NewStatus">
      <arg name="status" type="s"/>
    </signal>
    <signal name="XAyatanaNewLabel">
      <arg name="label" type="s"/>
      <arg name="guide" type="s"/>
    </signal>
  </interface>
</node>
"#;

const DBUSMENU_INTROSPECTION_XML: &str = r#"
<node>
  <interface name="com.canonical.dbusmenu">
    <property name="Version" type="u" access="read"/>
    <property name="TextDirection" type="s" access="read"/>
    <property name="Status" type="s" access="read"/>
    <property name="IconThemePath" type="as" access="read"/>
    <method name="GetLayout">
      <arg name="parentId" type="i" direction="in"/>
      <arg name="recursionDepth" type="i" direction="in"/>
      <arg name="propertyNames" type="as" direction="in"/>
      <arg name="revision" type="u" direction="out"/>
      <arg name="layout" type="(ia{sv}av)" direction="out"/>
    </method>
    <method name="GetGroupProperties">
      <arg name="ids" type="ai" direction="in"/>
      <arg name="propertyNames" type="as" direction="in"/>
      <arg name="properties" type="a(ia{sv})" direction="out"/>
    </method>
    <method name="GetProperty">
      <arg name="id" type="i" direction="in"/>
      <arg name="name" type="s" direction="in"/>
      <arg name="value" type="v" direction="out"/>
    </method>
    <method name="Event">
      <arg name="id" type="i" direction="in"/>
      <arg name="eventId" type="s" direction="in"/>
      <arg name="data" type="v" direction="in"/>
      <arg name="timestamp" type="u" direction="in"/>
    </method>
    <method name="EventGroup">
      <arg name="events" type="a(isvu)" direction="in"/>
      <arg name="idErrors" type="ai" direction="out"/>
    </method>
    <method name="AboutToShow">
      <arg name="id" type="i" direction="in"/>
      <arg name="needUpdate" type="b" direction="out"/>
    </method>
    <method name="AboutToShowGroup">
      <arg name="ids" type="ai" direction="in"/>
      <arg name="updatesNeeded" type="ai" direction="out"/>
      <arg name="idErrors" type="ai" direction="out"/>
    </method>
    <signal name="ItemsPropertiesUpdated">
      <arg name="updatedProps" type="a(ia{sv})"/>
      <arg name="removedProps" type="a(ias)"/>
    </signal>
    <signal name="LayoutUpdated">
      <arg name="revision" type="u"/>
      <arg name="parent" type="i"/>
    </signal>
    <signal name="ItemActivationRequested">
      <arg name="id" type="i"/>
      <arg name="timestamp" type="u"/>
    </signal>
  </interface>
</node>
"#;

type ArgbPixmap = (i32, i32, Vec<u8>);

fn is_gnome_dark_top_bar() -> bool {
    std::env::var("XDG_CURRENT_DESKTOP")
        .map(|v| v.to_ascii_uppercase().contains("GNOME"))
        .unwrap_or(false)
}

fn render_svg_to_argb_pixmap(svg_bytes: &[u8], size: i32) -> Option<ArgbPixmap> {
    let handle = super::image_view::RsvgHandle::from_bytes(svg_bytes)?;
    let mut surface = cairo::ImageSurface::create(cairo::Format::ARgb32, size, size).ok()?;
    {
        let cr = cairo::Context::new(&surface).ok()?;
        handle.render(&cr, size as f64, size as f64);
    }
    surface.flush();
    let stride = surface.stride() as usize;
    let data = surface.data().ok()?;
    let mut out = Vec::with_capacity((size as usize) * (size as usize) * 4);
    for y in 0..(size as usize) {
        let row = &data[y * stride..y * stride + (size as usize) * 4];
        for px in row.chunks_exact(4) {
            // Cairo Format::ARgb32 stores native-endian premultiplied 0xAARRGGBB.
            let word = u32::from_ne_bytes([px[0], px[1], px[2], px[3]]);
            let a = ((word >> 24) & 0xff) as u8;
            let pr = ((word >> 16) & 0xff) as u32;
            let pg = ((word >> 8) & 0xff) as u32;
            let pb = (word & 0xff) as u32;
            let (r, g, b) = if a == 0 {
                (0u8, 0u8, 0u8)
            } else if a == 255 {
                (pr as u8, pg as u8, pb as u8)
            } else {
                let a32 = u32::from(a);
                (
                    ((pr * 255 + a32 / 2) / a32).min(255) as u8,
                    ((pg * 255 + a32 / 2) / a32).min(255) as u8,
                    ((pb * 255 + a32 / 2) / a32).min(255) as u8,
                )
            };
            // StatusNotifierItem expects network byte order (big-endian) ARGB32.
            out.push(a);
            out.push(r);
            out.push(g);
            out.push(b);
        }
    }
    Some((size, size, out))
}

fn pixmaps_for_tray_icon(icon: &TrayIcon, scheme: ColorScheme) -> Vec<ArgbPixmap> {
    match icon {
        TrayIcon::Template(asset) => {
            let raw = match scheme {
                ColorScheme::Dark => asset.dark_bytes.or(asset.light_bytes),
                ColorScheme::Light => asset.light_bytes,
            };
            let Some(raw) = raw else {
                return Vec::new();
            };
            let hex = if scheme == ColorScheme::Dark || is_gnome_dark_top_bar() {
                "#f2f4f8"
            } else {
                "#1e222a"
            };
            let tinted = tint_svg_xml(raw, hex);
            [24, 48]
                .into_iter()
                .filter_map(|sz| render_svg_to_argb_pixmap(&tinted, sz))
                .collect()
        }
        TrayIcon::Vector(asset) => {
            let raw = match scheme {
                ColorScheme::Dark => asset.dark_bytes.or(asset.light_bytes),
                ColorScheme::Light => asset.light_bytes,
            };
            let Some(raw) = raw else {
                return Vec::new();
            };
            [24, 48]
                .into_iter()
                .filter_map(|sz| render_svg_to_argb_pixmap(raw, sz))
                .collect()
        }
        TrayIcon::Rgba {
            width,
            height,
            pixels,
        } => {
            if !crate::widgets::valid_rgba(*width, *height, pixels) {
                return Vec::new();
            }
            let mut argb = Vec::with_capacity(pixels.len());
            for px in pixels.chunks_exact(4) {
                argb.push(px[3]); // A
                argb.push(px[0]); // R
                argb.push(px[1]); // G
                argb.push(px[2]); // B
            }
            vec![(*width as i32, *height as i32, argb)]
        }
        TrayIcon::None => Vec::new(),
    }
}

fn pixmaps_to_variant(pixmaps: &[ArgbPixmap]) -> glib::Variant {
    let entries: Vec<glib::Variant> = pixmaps
        .iter()
        .map(|(w, h, bytes)| {
            let byte_array = glib::Variant::array_from_fixed_array(bytes);
            glib::Variant::tuple_from_iter([w.to_variant(), h.to_variant(), byte_array])
        })
        .collect();
    let ty = glib::VariantTy::new("(iiay)").expect("valid variant type");
    glib::Variant::array_from_iter_with_type(ty, entries)
}

fn escape_dbusmenu_label(text: &str) -> String {
    text.replace('_', "__")
}

fn dbusmenu_shortcut(shortcut: KeyShortcut) -> Option<Vec<Vec<String>>> {
    let mut chord = Vec::new();
    if shortcut.modifiers.primary {
        chord.push("Control".to_string());
    }
    if shortcut.modifiers.shift {
        chord.push("Shift".to_string());
    }
    if shortcut.modifiers.alt {
        chord.push("Alt".to_string());
    }
    let key = match shortcut.key {
        Key::Char(c) => c.to_ascii_lowercase().to_string(),
        Key::Escape => "Escape".into(),
        Key::Enter => "Return".into(),
        Key::Backspace => "BackSpace".into(),
        Key::Delete => "Delete".into(),
        Key::Tab => "Tab".into(),
        Key::Up => "Up".into(),
        Key::Down => "Down".into(),
        Key::Left => "Left".into(),
        Key::Right => "Right".into(),
        Key::Home => "Home".into(),
        Key::End => "End".into(),
        Key::PageUp => "Page_Up".into(),
        Key::PageDown => "Page_Down".into(),
        Key::F(n) if (1..=12).contains(&n) => format!("F{n}"),
        Key::F(_) => return None,
    };
    chord.push(key);
    Some(vec![chord])
}

#[derive(Clone)]
enum DbusMenuNode {
    Item {
        id: i32,
        label: Rc<RefCell<String>>,
        enabled: Rc<RefCell<bool>>,
        toggle_type: Option<&'static str>,
        toggle_state: Option<Rc<Cell<bool>>>,
        shortcut: Option<Vec<Vec<String>>>,
        on_invoke: Rc<dyn Fn()>,
    },
    Submenu {
        id: i32,
        label: Rc<RefCell<String>>,
        enabled: Rc<RefCell<bool>>,
        children: Rc<RefCell<Vec<DbusMenuNode>>>,
    },
    Separator {
        id: i32,
    },
    Dynamic {
        children: Rc<RefCell<Vec<DbusMenuNode>>>,
    },
}

struct DbusMenuState {
    conn: gio::DBusConnection,
    path: String,
    revision: Cell<u32>,
    root_children: Rc<RefCell<Vec<DbusMenuNode>>>,
}

impl DbusMenuState {
    fn bump_revision(&self) -> u32 {
        let next = self.revision.get().wrapping_add(1).max(1);
        self.revision.set(next);
        next
    }

    fn emit_layout_updated(&self, parent_id: i32) {
        let rev = self.bump_revision();
        let body = (rev, parent_id).to_variant();
        let _ = self.conn.emit_signal(
            None,
            &self.path,
            DBUSMENU_INTERFACE,
            "LayoutUpdated",
            Some(&body),
        );
    }

    fn emit_item_props_updated(&self, id: i32, props: HashMap<String, glib::Variant>) {
        let updated_entry = glib::Variant::tuple_from_iter([id.to_variant(), props.to_variant()]);
        let updated_ty = glib::VariantTy::new("(ia{sv})").expect("valid variant type");
        let updated_arr = glib::Variant::array_from_iter_with_type(updated_ty, [updated_entry]);
        let removed_ty = glib::VariantTy::new("(ias)").expect("valid variant type");
        let removed_arr = glib::Variant::array_from_iter_with_type(
            removed_ty,
            std::iter::empty::<glib::Variant>(),
        );
        let body = glib::Variant::tuple_from_iter([updated_arr, removed_arr]);
        let _ = self.conn.emit_signal(
            None,
            &self.path,
            DBUSMENU_INTERFACE,
            "ItemsPropertiesUpdated",
            Some(&body),
        );
    }

    fn flatten_visible_nodes(nodes: &[DbusMenuNode]) -> Vec<DbusMenuNode> {
        let mut flat = Vec::new();
        for node in nodes {
            match node {
                DbusMenuNode::Dynamic { children } => {
                    for child in Self::flatten_visible_nodes(&children.borrow()) {
                        if matches!(child, DbusMenuNode::Separator { .. })
                            && (flat.is_empty()
                                || matches!(flat.last(), Some(DbusMenuNode::Separator { .. })))
                        {
                            continue;
                        }
                        flat.push(child);
                    }
                }
                DbusMenuNode::Separator { .. } => {
                    if !flat.is_empty()
                        && !matches!(flat.last(), Some(DbusMenuNode::Separator { .. }))
                    {
                        flat.push(node.clone());
                    }
                }
                other => flat.push(other.clone()),
            }
        }
        while matches!(flat.last(), Some(DbusMenuNode::Separator { .. })) {
            flat.pop();
        }
        flat
    }

    fn item_properties(node: &DbusMenuNode, filter: &[String]) -> HashMap<String, glib::Variant> {
        let mut props: HashMap<String, glib::Variant> = HashMap::new();
        let want = |name: &str| filter.is_empty() || filter.iter().any(|f| f == name);
        match node {
            DbusMenuNode::Item {
                label,
                enabled,
                toggle_type,
                toggle_state,
                shortcut,
                ..
            } => {
                if want("type") {
                    props.insert("type".into(), "standard".to_variant());
                }
                if want("label") {
                    props.insert(
                        "label".into(),
                        escape_dbusmenu_label(&label.borrow()).to_variant(),
                    );
                }
                if want("enabled") {
                    props.insert("enabled".into(), (*enabled.borrow()).to_variant());
                }
                if want("visible") {
                    props.insert("visible".into(), true.to_variant());
                }
                if let Some(tt) = toggle_type {
                    if want("toggle-type") {
                        props.insert("toggle-type".into(), (*tt).to_variant());
                    }
                    if want("toggle-state") {
                        let state: i32 = if toggle_state.as_ref().is_some_and(|s| s.get()) {
                            1
                        } else {
                            0
                        };
                        props.insert("toggle-state".into(), state.to_variant());
                    }
                }
                if let Some(sc) = shortcut
                    && want("shortcut")
                {
                    props.insert("shortcut".into(), sc.to_variant());
                }
            }
            DbusMenuNode::Submenu { label, enabled, .. } => {
                if want("type") {
                    props.insert("type".into(), "standard".to_variant());
                }
                if want("label") {
                    props.insert(
                        "label".into(),
                        escape_dbusmenu_label(&label.borrow()).to_variant(),
                    );
                }
                if want("enabled") {
                    props.insert("enabled".into(), (*enabled.borrow()).to_variant());
                }
                if want("visible") {
                    props.insert("visible".into(), true.to_variant());
                }
                if want("children-display") {
                    props.insert("children-display".into(), "submenu".to_variant());
                }
            }
            DbusMenuNode::Separator { .. } => {
                if want("type") {
                    props.insert("type".into(), "separator".to_variant());
                }
                if want("visible") {
                    props.insert("visible".into(), true.to_variant());
                }
            }
            DbusMenuNode::Dynamic { .. } => {}
        }
        props
    }

    fn build_layout_tuple(
        id: i32,
        props: HashMap<String, glib::Variant>,
        children: &[DbusMenuNode],
        depth: i32,
        filter: &[String],
    ) -> glib::Variant {
        let child_variants: Vec<glib::Variant> = if depth == 0 {
            Vec::new()
        } else {
            let next_depth = if depth < 0 { -1 } else { depth - 1 };
            Self::flatten_visible_nodes(children)
                .iter()
                .map(|child| {
                    let (cid, sub_children) = match child {
                        DbusMenuNode::Item { id, .. } | DbusMenuNode::Separator { id } => {
                            (*id, Vec::new())
                        }
                        DbusMenuNode::Submenu { id, children, .. } => {
                            (*id, children.borrow().clone())
                        }
                        DbusMenuNode::Dynamic { .. } => unreachable!(),
                    };
                    let cprops = Self::item_properties(child, filter);
                    let tuple =
                        Self::build_layout_tuple(cid, cprops, &sub_children, next_depth, filter);
                    // Each child in `av` is a boxed variant `v` wrapping `(ia{sv}av)`.
                    glib::Variant::from_variant(&tuple)
                })
                .collect()
        };
        let v_ty = glib::VariantTy::new("v").expect("valid variant type");
        let children_av = glib::Variant::array_from_iter_with_type(v_ty, child_variants);
        glib::Variant::tuple_from_iter([id.to_variant(), props.to_variant(), children_av])
    }

    fn find_node(nodes: &[DbusMenuNode], target_id: i32) -> Option<DbusMenuNode> {
        for node in nodes {
            match node {
                DbusMenuNode::Item { id, .. } | DbusMenuNode::Separator { id }
                    if *id == target_id =>
                {
                    return Some(node.clone());
                }
                DbusMenuNode::Submenu { id, children, .. } => {
                    if *id == target_id {
                        return Some(node.clone());
                    }
                    if let Some(found) = Self::find_node(&children.borrow(), target_id) {
                        return Some(found);
                    }
                }
                DbusMenuNode::Dynamic { children } => {
                    if let Some(found) = Self::find_node(&children.borrow(), target_id) {
                        return Some(found);
                    }
                }
                _ => {}
            }
        }
        None
    }

    fn get_layout(&self, parent_id: i32, depth: i32, filter: &[String]) -> (u32, glib::Variant) {
        let rev = self.revision.get();
        if parent_id == 0 {
            let mut props = HashMap::new();
            props.insert("children-display".into(), "submenu".to_variant());
            let tuple =
                Self::build_layout_tuple(0, props, &self.root_children.borrow(), depth, filter);
            return (rev, tuple);
        }
        if let Some(node) = Self::find_node(&self.root_children.borrow(), parent_id) {
            let props = Self::item_properties(&node, filter);
            let sub = match &node {
                DbusMenuNode::Submenu { children, .. } => children.borrow().clone(),
                _ => Vec::new(),
            };
            let tuple = Self::build_layout_tuple(parent_id, props, &sub, depth, filter);
            (rev, tuple)
        } else {
            let tuple = Self::build_layout_tuple(parent_id, HashMap::new(), &[], 0, filter);
            (rev, tuple)
        }
    }

    fn invoke_item(&self, target_id: i32) {
        let node = Self::find_node(&self.root_children.borrow(), target_id);
        if let Some(DbusMenuNode::Item {
            enabled, on_invoke, ..
        }) = node
            && *enabled.borrow()
        {
            on_invoke();
        }
    }
}

fn mount_dbus_menu_entries(
    ctx: &SetupContext,
    state: &Rc<DbusMenuState>,
    parent_id: i32,
    parent_enabled: &Rc<dyn Signal<Value = bool>>,
    entries: Vec<MenuEntry>,
) -> Vec<DbusMenuNode> {
    let mut out = Vec::new();
    for entry in entries {
        match entry {
            MenuEntry::Action(action) => {
                let id = NEXT_MENU_ITEM_ID.fetch_add(1, Ordering::Relaxed);
                let label = Rc::new(RefCell::new(String::new()));
                let enabled = Rc::new(RefCell::new(true));

                {
                    let label_slot = label.clone();
                    let title_sig = action.title.clone();
                    let st = state.clone();
                    ctx.create_effect(move |_, prev: Option<bool>| {
                        let next = title_sig.read();
                        *label_slot.borrow_mut() = next.clone();
                        if prev.is_some() {
                            let mut props = HashMap::new();
                            props.insert("label".into(), escape_dbusmenu_label(&next).to_variant());
                            st.emit_item_props_updated(id, props);
                        }
                        true
                    });
                }
                {
                    let enabled_slot = enabled.clone();
                    let enabled_sig = combined_enabled(parent_enabled, action.enabled.clone());
                    let st = state.clone();
                    ctx.create_effect(move |_, prev: Option<bool>| {
                        let next = enabled_sig.read();
                        *enabled_slot.borrow_mut() = next;
                        if prev.is_some() {
                            let mut props = HashMap::new();
                            props.insert("enabled".into(), next.to_variant());
                            st.emit_item_props_updated(id, props);
                        }
                        true
                    });
                }

                let shortcut = action.shortcut.and_then(dbusmenu_shortcut);
                let on_invoke: Rc<dyn Fn()> = Rc::new(move || action.invoke());
                out.push(DbusMenuNode::Item {
                    id,
                    label,
                    enabled,
                    toggle_type: None,
                    toggle_state: None,
                    shortcut,
                    on_invoke,
                });
            }
            MenuEntry::Toggle(toggle) => {
                let id = NEXT_MENU_ITEM_ID.fetch_add(1, Ordering::Relaxed);
                let label = Rc::new(RefCell::new(String::new()));
                let enabled = Rc::new(RefCell::new(true));
                let checked = Rc::new(Cell::new(false));

                {
                    let label_slot = label.clone();
                    let title_sig = toggle.title.clone();
                    let st = state.clone();
                    ctx.create_effect(move |_, prev: Option<bool>| {
                        let next = title_sig.read();
                        *label_slot.borrow_mut() = next.clone();
                        if prev.is_some() {
                            let mut props = HashMap::new();
                            props.insert("label".into(), escape_dbusmenu_label(&next).to_variant());
                            st.emit_item_props_updated(id, props);
                        }
                        true
                    });
                }
                {
                    let checked_slot = checked.clone();
                    let checked_sig = toggle.checked.clone();
                    let st = state.clone();
                    ctx.create_effect(move |_, prev: Option<bool>| {
                        let next = checked_sig.read();
                        checked_slot.set(next);
                        if prev.is_some() {
                            let mut props = HashMap::new();
                            props.insert(
                                "toggle-state".into(),
                                (if next { 1i32 } else { 0 }).to_variant(),
                            );
                            st.emit_item_props_updated(id, props);
                        }
                        true
                    });
                }
                {
                    let enabled_slot = enabled.clone();
                    let enabled_sig = combined_enabled(parent_enabled, toggle.enabled.clone());
                    let st = state.clone();
                    ctx.create_effect(move |_, prev: Option<bool>| {
                        let next = enabled_sig.read();
                        *enabled_slot.borrow_mut() = next;
                        if prev.is_some() {
                            let mut props = HashMap::new();
                            props.insert("enabled".into(), next.to_variant());
                            st.emit_item_props_updated(id, props);
                        }
                        true
                    });
                }

                let shortcut = toggle.shortcut.and_then(dbusmenu_shortcut);
                let on_invoke: Rc<dyn Fn()> = Rc::new(move || toggle.toggle());
                out.push(DbusMenuNode::Item {
                    id,
                    label,
                    enabled,
                    toggle_type: Some("checkmark"),
                    toggle_state: Some(checked),
                    shortcut,
                    on_invoke,
                });
            }
            MenuEntry::RadioGroup(group) => {
                let group = Rc::new(group);
                for (index, option) in group.options.iter().enumerate() {
                    let id = NEXT_MENU_ITEM_ID.fetch_add(1, Ordering::Relaxed);
                    let label = Rc::new(RefCell::new(String::new()));
                    let enabled = Rc::new(RefCell::new(true));
                    let checked = Rc::new(Cell::new(false));

                    {
                        let label_slot = label.clone();
                        let title_sig = option.title.clone();
                        let st = state.clone();
                        ctx.create_effect(move |_, prev: Option<bool>| {
                            let next = title_sig.read();
                            *label_slot.borrow_mut() = next.clone();
                            if prev.is_some() {
                                let mut props = HashMap::new();
                                props.insert(
                                    "label".into(),
                                    escape_dbusmenu_label(&next).to_variant(),
                                );
                                st.emit_item_props_updated(id, props);
                            }
                            true
                        });
                    }
                    {
                        let checked_slot = checked.clone();
                        let selected_sig = group.selected.clone();
                        let st = state.clone();
                        ctx.create_effect(move |_, prev: Option<bool>| {
                            let next = selected_sig.read() == Some(index);
                            checked_slot.set(next);
                            if prev.is_some() {
                                let mut props = HashMap::new();
                                props.insert(
                                    "toggle-state".into(),
                                    (if next { 1i32 } else { 0 }).to_variant(),
                                );
                                st.emit_item_props_updated(id, props);
                            }
                            true
                        });
                    }
                    {
                        let enabled_slot = enabled.clone();
                        let enabled_sig = combined_enabled(parent_enabled, group.enabled.clone());
                        let st = state.clone();
                        ctx.create_effect(move |_, prev: Option<bool>| {
                            let next = enabled_sig.read();
                            *enabled_slot.borrow_mut() = next;
                            if prev.is_some() {
                                let mut props = HashMap::new();
                                props.insert("enabled".into(), next.to_variant());
                                st.emit_item_props_updated(id, props);
                            }
                            true
                        });
                    }

                    let group_cb = group.clone();
                    let on_invoke: Rc<dyn Fn()> = Rc::new(move || group_cb.select(index));
                    out.push(DbusMenuNode::Item {
                        id,
                        label,
                        enabled,
                        toggle_type: Some("radio"),
                        toggle_state: Some(checked),
                        shortcut: None,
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
                let id = NEXT_MENU_ITEM_ID.fetch_add(1, Ordering::Relaxed);
                let label = Rc::new(RefCell::new(String::new()));
                let enabled = Rc::new(RefCell::new(true));
                let combined = combined_enabled(parent_enabled, sub_enabled);

                {
                    let label_slot = label.clone();
                    let st = state.clone();
                    ctx.create_effect(move |_, prev: Option<bool>| {
                        let next = title.read();
                        *label_slot.borrow_mut() = next.clone();
                        if prev.is_some() {
                            let mut props = HashMap::new();
                            props.insert("label".into(), escape_dbusmenu_label(&next).to_variant());
                            st.emit_item_props_updated(id, props);
                        }
                        true
                    });
                }
                {
                    let enabled_slot = enabled.clone();
                    let enabled_sig = combined.clone();
                    let st = state.clone();
                    ctx.create_effect(move |_, prev: Option<bool>| {
                        let next = enabled_sig.read();
                        *enabled_slot.borrow_mut() = next;
                        if prev.is_some() {
                            let mut props = HashMap::new();
                            props.insert("enabled".into(), next.to_variant());
                            st.emit_item_props_updated(id, props);
                        }
                        true
                    });
                }

                let normalized = normalize_tray_entries(sub_entries, false);
                let children = Rc::new(RefCell::new(mount_dbus_menu_entries(
                    ctx, state, id, &combined, normalized,
                )));
                out.push(DbusMenuNode::Submenu {
                    id,
                    label,
                    enabled,
                    children,
                });
            }
            MenuEntry::Separator => {
                let id = NEXT_MENU_ITEM_ID.fetch_add(1, Ordering::Relaxed);
                out.push(DbusMenuNode::Separator { id });
            }
            MenuEntry::Standard(std_item) => {
                if std_item.kind != StandardMenuItem::Quit {
                    continue;
                }
                let id = NEXT_MENU_ITEM_ID.fetch_add(1, Ordering::Relaxed);
                let label = Rc::new(RefCell::new(std_item.kind.default_title(None)));
                if let Some(title_sig) = std_item.title {
                    let label_slot = label.clone();
                    let st = state.clone();
                    ctx.create_effect(move |_, prev: Option<bool>| {
                        let next = title_sig.read();
                        *label_slot.borrow_mut() = next.clone();
                        if prev.is_some() {
                            let mut props = HashMap::new();
                            props.insert("label".into(), escape_dbusmenu_label(&next).to_variant());
                            st.emit_item_props_updated(id, props);
                        }
                        true
                    });
                }
                let enabled = Rc::new(RefCell::new(true));
                let enabled_slot = enabled.clone();
                let parent = parent_enabled.clone();
                let st = state.clone();
                ctx.create_effect(move |_, prev: Option<bool>| {
                    let next = parent.read();
                    *enabled_slot.borrow_mut() = next;
                    if prev.is_some() {
                        st.emit_item_props_updated(
                            id,
                            HashMap::from([("enabled".into(), next.to_variant())]),
                        );
                    }
                    true
                });
                let shortcut = std_item.kind.default_shortcut().and_then(dbusmenu_shortcut);
                out.push(DbusMenuNode::Item {
                    id,
                    label,
                    enabled,
                    toggle_type: None,
                    toggle_state: None,
                    shortcut,
                    on_invoke: Rc::new(crate::gtk::stop_app),
                });
            }
            MenuEntry::Dynamic(section) => {
                let slot: Rc<RefCell<Vec<DbusMenuNode>>> = Rc::new(RefCell::new(Vec::new()));
                let parent_comp = ctx.component_id();
                let child_scope: Rc<RefCell<Option<ComponentId>>> = Rc::new(RefCell::new(None));
                let slot_for_effect = slot.clone();
                let child_for_effect = child_scope.clone();
                let st = state.clone();
                let parent_en = parent_enabled.clone();
                ctx.create_effect(move |scope, prev: Option<bool>| {
                    let next_entries = normalize_tray_entries((section.build)(), false);
                    if let Some(prev_scope) = child_for_effect.borrow_mut().take() {
                        scope.dispose_component(prev_scope);
                    }
                    let (comp_id, mounted) = scope.setup_child(parent_comp, |child_ctx| {
                        mount_dbus_menu_entries(child_ctx, &st, parent_id, &parent_en, next_entries)
                    });
                    *child_for_effect.borrow_mut() = Some(comp_id);
                    *slot_for_effect.borrow_mut() = mounted;
                    if prev.is_some() {
                        st.emit_layout_updated(parent_id);
                    }
                    true
                });
                let scope_for_cleanup = ctx.scope();
                ctx.on_cleanup(move || {
                    if let Some(prev_scope) = child_scope.borrow_mut().take() {
                        scope_for_cleanup.dispose_component(prev_scope);
                    }
                });
                out.push(DbusMenuNode::Dynamic { children: slot });
            }
        }
    }
    out
}

struct SniState {
    id: String,
    tooltip: RefCell<String>,
    label: RefCell<String>,
    visible: Cell<bool>,
    item_is_menu: bool,
    menu_path: String,
    icon_theme_dir: Option<std::path::PathBuf>,
    icon_name: RefCell<String>,
    pixmaps: RefCell<Vec<ArgbPixmap>>,
}

impl SniState {
    fn new(
        id: String,
        item_is_menu: bool,
        menu_path: String,
        icon_theme_dir: Option<std::path::PathBuf>,
    ) -> Self {
        Self {
            id,
            tooltip: RefCell::new(String::new()),
            label: RefCell::new(String::new()),
            visible: Cell::new(true),
            item_is_menu,
            menu_path,
            icon_theme_dir,
            icon_name: RefCell::new(String::new()),
            pixmaps: RefCell::new(Vec::new()),
        }
    }

    fn title(&self) -> glib::Variant {
        let tooltip = self.tooltip.borrow();
        if !tooltip.is_empty() {
            return tooltip.to_variant();
        }
        let label = self.label.borrow();
        if !label.is_empty() {
            return label.to_variant();
        }
        self.id.to_variant()
    }

    fn replace_icon_name(&self, name: String) {
        let previous = self.icon_name.replace(name);
        if !previous.is_empty()
            && let Some(dir) = &self.icon_theme_dir
        {
            let _ = std::fs::remove_file(dir.join(format!("{previous}.svg")));
        }
    }
}

/// Writes a freedesktop `-symbolic.svg` file into `dir` so panels like XFCE,
/// GNOME AppIndicator, KDE Plasma, and Waybar can recolor template tray icons
/// to match the exact panel foreground (even on custom dark panels under a
/// light window theme).
fn write_symbolic_svg(dir: &std::path::Path, icon_name: &str, raw_svg: &[u8]) -> Option<String> {
    let symbolic_name = format!("{icon_name}-symbolic");
    let svg = tint_svg_xml(raw_svg, "#bebebe");
    let path = dir.join(format!("{symbolic_name}.svg"));
    if std::fs::write(&path, svg).is_err() {
        let _ = std::fs::remove_file(path);
        return None;
    }
    Some(symbolic_name)
}

fn register_with_watcher(conn: &gio::DBusConnection, service_or_path: &str) {
    conn.call(
        Some(SNI_WATCHER_BUS),
        SNI_WATCHER_PATH,
        SNI_WATCHER_BUS,
        "RegisterStatusNotifierItem",
        Some(&(service_or_path,).to_variant()),
        None,
        gio::DBusCallFlags::NONE,
        -1,
        gio::Cancellable::NONE,
        |res| {
            if let Err(err) = res {
                tracing::debug!("StatusNotifierWatcher registration skipped: {err}");
            }
        },
    );
}

fn mount_system_tray_on_connection(
    ctx: &mut SetupContext,
    spec: SystemTraySpec,
    conn: gio::DBusConnection,
) -> String {
    let tray_id = NEXT_TRAY_ID.fetch_add(1, Ordering::Relaxed);
    let opens_menu_on_left_click = spec.opens_menu_on_left_click_with_double_click(false);

    let use_primary_path = PRIMARY_PATH_IN_USE.with(|used| {
        if !used.get() {
            used.set(true);
            true
        } else {
            false
        }
    });
    let sni_path = if use_primary_path {
        "/StatusNotifierItem".to_string()
    } else {
        format!("/StatusNotifierItem/{tray_id}")
    };
    let menu_path = if spec.menu_entries.is_some() {
        if use_primary_path {
            "/MenuBar".to_string()
        } else {
            format!("/MenuBar/{tray_id}")
        }
    } else {
        "/NO_DBUSMENU".to_string()
    };

    let app_id = gio::Application::default()
        .and_then(|app| app.application_id())
        .map(|id| id.to_string())
        .unwrap_or_else(|| format!("kale-tray-{tray_id}"));
    let item_id = spec.id.clone().unwrap_or_else(|| app_id.clone());

    let icon_theme_dir = glib::mkdtemp(
        std::env::var_os("XDG_RUNTIME_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("kale-tray-XXXXXX"),
    );

    let sni_state = Rc::new(SniState::new(
        item_id,
        opens_menu_on_left_click,
        menu_path.clone(),
        icon_theme_dir,
    ));

    // Register optional com.canonical.dbusmenu object first so it is ready
    // before StatusNotifierWatcher introspects our StatusNotifierItem.
    let mut menu_reg_id = None;
    if let Some(entries) = spec.menu_entries {
        let menu_state = Rc::new(DbusMenuState {
            conn: conn.clone(),
            path: menu_path.clone(),
            revision: Cell::new(1),
            root_children: Rc::new(RefCell::new(Vec::new())),
        });
        let root_enabled: Rc<dyn Signal<Value = bool>> = Rc::new(true);
        let normalized = normalize_tray_entries(entries, false);
        let mounted = mount_dbus_menu_entries(ctx, &menu_state, 0, &root_enabled, normalized);
        *menu_state.root_children.borrow_mut() = mounted;

        let node_info = gio::DBusNodeInfo::for_xml(DBUSMENU_INTROSPECTION_XML)
            .expect("valid dbusmenu introspection XML");
        let iface_info = node_info
            .lookup_interface(DBUSMENU_INTERFACE)
            .expect("dbusmenu interface present");

        let menu_for_calls = menu_state.clone();
        let handlers_for_menu = spec.handlers.clone();
        let reg = conn
            .register_object(&menu_path, &iface_info)
            .method_call(
                move |_conn, _sender, _path, _iface, method, params, inv| match method {
                    "GetLayout" => {
                        let (parent_id, depth, props): (i32, i32, Vec<String>) =
                            params.get().unwrap_or((0, -1, Vec::new()));
                        let (rev, layout) = menu_for_calls.get_layout(parent_id, depth, &props);
                        let reply = glib::Variant::tuple_from_iter([rev.to_variant(), layout]);
                        inv.return_value(Some(&reply));
                    }
                    "GetGroupProperties" => {
                        let (ids, props): (Vec<i32>, Vec<String>) =
                            params.get().unwrap_or((Vec::new(), Vec::new()));
                        let nodes = menu_for_calls.root_children.borrow();
                        let entries: Vec<glib::Variant> = ids
                            .into_iter()
                            .filter_map(|id| {
                                let node = DbusMenuState::find_node(&nodes, id)?;
                                let map = DbusMenuState::item_properties(&node, &props);
                                Some(glib::Variant::tuple_from_iter([
                                    id.to_variant(),
                                    map.to_variant(),
                                ]))
                            })
                            .collect();
                        let ty = glib::VariantTy::new("(ia{sv})").expect("valid variant type");
                        let arr = glib::Variant::array_from_iter_with_type(ty, entries);
                        inv.return_value(Some(&glib::Variant::tuple_from_iter([arr])));
                    }
                    "GetProperty" => {
                        let (id, name): (i32, String) = params.get().unwrap_or((0, String::new()));
                        let nodes = menu_for_calls.root_children.borrow();
                        let val = DbusMenuState::find_node(&nodes, id)
                            .and_then(|node| {
                                DbusMenuState::item_properties(&node, std::slice::from_ref(&name))
                                    .remove(&name)
                            })
                            .unwrap_or_else(|| "".to_variant());
                        let boxed = glib::Variant::from_variant(&val);
                        inv.return_value(Some(&glib::Variant::tuple_from_iter([boxed])));
                    }
                    "Event" => {
                        let (id, event_id, _data, _ts): (i32, String, glib::Variant, u32) = params
                            .get()
                            .unwrap_or((0, String::new(), "".to_variant(), 0));
                        match event_id.as_str() {
                            "clicked" => menu_for_calls.invoke_item(id),
                            "closed" if id == 0 => {
                                handlers_for_menu.dispatch(TrayEvent::MenuClosed);
                            }
                            _ => {}
                        }
                        inv.return_value(None);
                    }
                    "EventGroup" => {
                        if let Some(events) =
                            params
                                .child_value(0)
                                .get::<Vec<(i32, String, glib::Variant, u32)>>()
                        {
                            for (id, event_id, _data, _ts) in events {
                                match event_id.as_str() {
                                    "clicked" => menu_for_calls.invoke_item(id),
                                    "closed" if id == 0 => {
                                        handlers_for_menu.dispatch(TrayEvent::MenuClosed);
                                    }
                                    _ => {}
                                }
                            }
                        }
                        inv.return_value(Some(&(Vec::<i32>::new(),).to_variant()));
                    }
                    "AboutToShow" => {
                        let (id,): (i32,) = params.get().unwrap_or((0,));
                        if id == 0 {
                            handlers_for_menu.dispatch(TrayEvent::MenuOpening);
                        }
                        inv.return_value(Some(&(false,).to_variant()));
                    }
                    "AboutToShowGroup" => {
                        let (ids,): (Vec<i32>,) = params.get().unwrap_or((Vec::new(),));
                        if ids.contains(&0) {
                            handlers_for_menu.dispatch(TrayEvent::MenuOpening);
                        }
                        inv.return_value(Some(
                            &(Vec::<i32>::new(), Vec::<i32>::new()).to_variant(),
                        ));
                    }
                    _ => inv.return_value(None),
                },
            )
            .property(|_conn, _sender, _path, _iface, prop| match prop {
                "Version" => 3u32.to_variant(),
                "TextDirection" => "ltr".to_variant(),
                "Status" => "normal".to_variant(),
                "IconThemePath" => Vec::<String>::new().to_variant(),
                _ => "".to_variant(),
            })
            .build();

        match reg {
            Ok(id) => menu_reg_id = Some(id),
            Err(err) => tracing::warn!("SystemTray: failed to export dbusmenu: {err}"),
        }
    }

    // Reactive icon -> symbolic IconName (for template icons) + IconPixmap + NewIcon signal.
    {
        let st = sni_state.clone();
        let icon_sig = spec.icon.clone();
        let color_scheme = ctx.use_context(&COLOR_SCHEME);
        let conn_sig = conn.clone();
        let path_sig = sni_path.clone();
        let icon_rev = Cell::new(0u64);
        ctx.create_effect(move |_, prev: Option<bool>| {
            let icon = icon_sig.read();
            let scheme = color_scheme
                .as_ref()
                .map(Signal::read)
                .unwrap_or(ColorScheme::Light);
            let sym_name = match &icon {
                TrayIcon::Template(asset) => st.icon_theme_dir.as_deref().and_then(|dir| {
                    let raw = match scheme {
                        ColorScheme::Dark => asset.dark_bytes.or(asset.light_bytes),
                        ColorScheme::Light => asset.light_bytes,
                    }?;
                    let rev = icon_rev.get().wrapping_add(1);
                    icon_rev.set(rev);
                    let base = format!("kale-{}-{rev}", asset.name.replace(['/', '_'], "-"));
                    write_symbolic_svg(dir, &base, raw)
                }),
                _ => None,
            };
            st.replace_icon_name(sym_name.unwrap_or_default());
            *st.pixmaps.borrow_mut() = pixmaps_for_tray_icon(&icon, scheme);
            if prev.is_some() {
                let _ = conn_sig.emit_signal(None, &path_sig, SNI_INTERFACE, "NewIcon", None);
            }
            true
        });
    }

    // Reactive title -> XAyatanaLabel + NewTitle/XAyatanaNewLabel signals.
    if let Some(title_sig) = spec.title.clone() {
        let st = sni_state.clone();
        let conn_sig = conn.clone();
        let path_sig = sni_path.clone();
        ctx.create_effect(move |_, prev: Option<bool>| {
            let text = title_sig.read();
            *st.label.borrow_mut() = text.clone();
            if prev.is_some() {
                let _ = conn_sig.emit_signal(None, &path_sig, SNI_INTERFACE, "NewTitle", None);
                let _ = conn_sig.emit_signal(
                    None,
                    &path_sig,
                    SNI_INTERFACE,
                    "XAyatanaNewLabel",
                    Some(&(text, "").to_variant()),
                );
            }
            true
        });
    }

    // Reactive tooltip -> ToolTip + Title + NewToolTip signal.
    if let Some(tooltip_sig) = spec.tooltip.clone() {
        let st = sni_state.clone();
        let conn_sig = conn.clone();
        let path_sig = sni_path.clone();
        ctx.create_effect(move |_, prev: Option<bool>| {
            *st.tooltip.borrow_mut() = tooltip_sig.read();
            if prev.is_some() {
                let _ = conn_sig.emit_signal(None, &path_sig, SNI_INTERFACE, "NewToolTip", None);
                let _ = conn_sig.emit_signal(None, &path_sig, SNI_INTERFACE, "NewTitle", None);
            }
            true
        });
    }

    // Reactive visibility -> Status ("Active" vs "Passive") + NewStatus signal.
    {
        let st = sni_state.clone();
        let vis_sig = spec.visible.clone();
        let conn_sig = conn.clone();
        let path_sig = sni_path.clone();
        ctx.create_effect(move |_, prev: Option<bool>| {
            let vis = vis_sig.read();
            st.visible.set(vis);
            if prev.is_some() {
                let status = if vis { "Active" } else { "Passive" };
                let _ = conn_sig.emit_signal(
                    None,
                    &path_sig,
                    SNI_INTERFACE,
                    "NewStatus",
                    Some(&(status,).to_variant()),
                );
            }
            true
        });
    }

    // Export org.kde.StatusNotifierItem object.
    let sni_node_info = gio::DBusNodeInfo::for_xml(SNI_INTROSPECTION_XML)
        .expect("valid StatusNotifierItem introspection XML");
    let sni_iface = sni_node_info
        .lookup_interface(SNI_INTERFACE)
        .expect("StatusNotifierItem interface present");

    let handlers_for_sni = spec.handlers.clone();
    let st_for_props = sni_state.clone();
    let sni_reg_id = conn
        .register_object(&sni_path, &sni_iface)
        .method_call(move |_conn, _sender, _path, _iface, method, params, inv| {
            match method {
                "Activate" => handlers_for_sni.dispatch(TrayEvent::Click),
                "SecondaryActivate" => handlers_for_sni.dispatch(TrayEvent::MiddleClick),
                "ContextMenu" => handlers_for_sni.dispatch(TrayEvent::SecondaryClick),
                "Scroll" => {
                    let (delta, orientation_str): (i32, String) =
                        params.get().unwrap_or((0, "vertical".into()));
                    let orientation = if orientation_str.eq_ignore_ascii_case("horizontal") {
                        TrayScrollOrientation::Horizontal
                    } else {
                        TrayScrollOrientation::Vertical
                    };
                    handlers_for_sni.dispatch(TrayEvent::Scroll { delta, orientation });
                }
                _ => {}
            }
            inv.return_value(None);
        })
        .property(move |_conn, _sender, _path, _iface, prop| match prop {
            "Category" => "ApplicationStatus".to_variant(),
            "Id" => st_for_props.id.to_variant(),
            "Title" => st_for_props.title(),
            "Status" => (if st_for_props.visible.get() {
                "Active"
            } else {
                "Passive"
            })
            .to_variant(),
            "WindowId" => 0u32.to_variant(),
            "IconName" => st_for_props.icon_name.borrow().to_variant(),
            "IconThemePath" => st_for_props
                .icon_theme_dir
                .as_deref()
                .and_then(|p| p.to_str())
                .unwrap_or("")
                .to_variant(),
            "IconPixmap" => pixmaps_to_variant(&st_for_props.pixmaps.borrow()),
            "OverlayIconName" | "AttentionIconName" | "AttentionMovieName" => "".to_variant(),
            "OverlayIconPixmap" | "AttentionIconPixmap" => pixmaps_to_variant(&[]),
            "ToolTip" => {
                let tip = st_for_props.tooltip.borrow();
                let empty_pix = pixmaps_to_variant(&[]);
                glib::Variant::tuple_from_iter([
                    "".to_variant(),
                    empty_pix,
                    tip.as_str().to_variant(),
                    "".to_variant(),
                ])
            }
            "ItemIsMenu" => st_for_props.item_is_menu.to_variant(),
            "Menu" => glib::variant::ObjectPath::try_from(st_for_props.menu_path.as_str())
                .map(|p| p.to_variant())
                .unwrap_or_else(|_| {
                    glib::variant::ObjectPath::try_from("/NO_DBUSMENU")
                        .unwrap()
                        .to_variant()
                }),
            "XAyatanaLabel" => st_for_props.label.borrow().to_variant(),
            "XAyatanaLabelGuide" => "".to_variant(),
            "XAyatanaOrderingIndex" => 0u32.to_variant(),
            _ => "".to_variant(),
        })
        .build()
        .ok();

    let keep_alive = spec.keep_alive && sni_reg_id.is_some();
    let hold_guard = if keep_alive {
        KEEP_ALIVE_COUNT.with(|c| c.set(c.get() + 1));
        gio::Application::default().map(|app| app.hold())
    } else {
        None
    };

    // Own well-known SNI bus name (for the primary tray item) and watch
    // StatusNotifierWatcher on message bus connections so we register
    // immediately and re-register if the panel / watcher restarts.
    let (owner_id, watcher_id) = if conn.unique_name().is_some() {
        let pid = std::process::id();
        let bus_name = format!("org.kde.StatusNotifierItem-{pid}-{tray_id}");
        let register_arg = if use_primary_path {
            bus_name.clone()
        } else {
            sni_path.clone()
        };

        let owner_id = if use_primary_path {
            let arg_for_acquired = register_arg.clone();
            Some(gio::bus_own_name_on_connection(
                &conn,
                &bus_name,
                gio::BusNameOwnerFlags::NONE,
                move |conn, _| register_with_watcher(&conn, &arg_for_acquired),
                |_, _| {},
            ))
        } else {
            register_with_watcher(&conn, &register_arg);
            None
        };

        let watcher_id = Some(gio::bus_watch_name_on_connection(
            &conn,
            SNI_WATCHER_BUS,
            gio::BusNameWatcherFlags::NONE,
            move |conn, _, _| register_with_watcher(&conn, &register_arg),
            |_, _| {},
        ));
        (owner_id, watcher_id)
    } else {
        (None, None)
    };

    let icon_dir_for_cleanup = sni_state.icon_theme_dir.clone();
    ctx.on_cleanup(move || {
        if let Some(watcher_id) = watcher_id {
            gio::bus_unwatch_name(watcher_id);
        }
        if let Some(owner) = owner_id {
            gio::bus_unown_name(owner);
        }
        if let Some(reg) = sni_reg_id {
            let _ = conn.unregister_object(reg);
        }
        if let Some(reg) = menu_reg_id {
            let _ = conn.unregister_object(reg);
        }
        if let Some(dir) = icon_dir_for_cleanup {
            let _ = std::fs::remove_dir_all(dir);
        }
        if use_primary_path {
            PRIMARY_PATH_IN_USE.with(|used| used.set(false));
        }
        drop(hold_guard);
        if keep_alive {
            KEEP_ALIVE_COUNT.with(|c| c.set(c.get().saturating_sub(1)));
        }
    });

    sni_path
}

impl SystemTrayPlatform for super::platform::Gtk {
    fn mount_system_tray(ctx: &mut SetupContext, tray: SystemTray<Self>) {
        let conn = match gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) {
            Ok(conn) => conn,
            Err(err) => {
                tracing::warn!("SystemTray: session D-Bus unavailable ({err})");
                return;
            }
        };
        let _ = mount_system_tray_on_connection(ctx, tray.into_spec(), conn);
    }

    fn quit_app() {
        crate::gtk::stop_app();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gtk::platform::Gtk;
    use kale_core::ReactiveScope;
    use std::os::fd::OwnedFd;
    use std::os::unix::net::UnixStream;

    fn peer_dbus_pair() -> (gio::DBusConnection, gio::DBusConnection) {
        let (server_sock, client_sock) = UnixStream::pair().expect("UnixStream::pair");
        let server_fd = OwnedFd::from(server_sock);
        let client_fd = OwnedFd::from(client_sock);
        let guid = gio::dbus_generate_guid();

        let client_thread = std::thread::spawn(move || {
            // SAFETY: `client_fd` is a valid, exclusively owned Unix socket fd
            // whose ownership transfers to `gio::Socket`.
            let socket = unsafe { gio::Socket::from_fd(client_fd) }.expect("client gio::Socket");
            let stream = socket.connection_factory_create_connection();
            gio::DBusConnection::new_sync(
                &stream,
                None,
                gio::DBusConnectionFlags::AUTHENTICATION_CLIENT,
                None,
                gio::Cancellable::NONE,
            )
            .expect("client peer DBusConnection")
        });

        // SAFETY: `server_fd` is a valid, exclusively owned Unix socket fd
        // whose ownership transfers to `gio::Socket`.
        let server_socket = unsafe { gio::Socket::from_fd(server_fd) }.expect("server gio::Socket");
        let server_stream = server_socket.connection_factory_create_connection();
        let server_conn = gio::DBusConnection::new_sync(
            &server_stream,
            Some(&guid),
            gio::DBusConnectionFlags::AUTHENTICATION_SERVER,
            None,
            gio::Cancellable::NONE,
        )
        .expect("server peer DBusConnection");

        let client_conn = client_thread.join().expect("client handshake thread");
        (server_conn, client_conn)
    }

    fn get_sni_property(
        main_ctx: &glib::MainContext,
        client_conn: &gio::DBusConnection,
        sni_path: &str,
        prop: &str,
    ) -> glib::Variant {
        let reply: Rc<RefCell<Option<Result<glib::Variant, glib::Error>>>> =
            Rc::new(RefCell::new(None));
        let reply_slot = reply.clone();
        let reply_ty = glib::VariantTy::new("(v)").expect("valid variant type");
        client_conn.call(
            None,
            sni_path,
            "org.freedesktop.DBus.Properties",
            "Get",
            Some(&(SNI_INTERFACE, prop).to_variant()),
            Some(reply_ty),
            gio::DBusCallFlags::NONE,
            5_000,
            gio::Cancellable::NONE,
            move |res| {
                *reply_slot.borrow_mut() = Some(res);
            },
        );
        while reply.borrow().is_none() {
            main_ctx.iteration(true);
        }
        let tuple = reply
            .borrow_mut()
            .take()
            .unwrap()
            .expect("D-Bus Properties.Get should succeed");
        tuple
            .child_value(0)
            .as_variant()
            .expect("Properties.Get returns boxed variant")
    }

    fn call_sni_activate(
        main_ctx: &glib::MainContext,
        client_conn: &gio::DBusConnection,
        sni_path: &str,
    ) {
        let done: Rc<RefCell<Option<Result<glib::Variant, glib::Error>>>> =
            Rc::new(RefCell::new(None));
        let done_slot = done.clone();
        client_conn.call(
            None,
            sni_path,
            SNI_INTERFACE,
            "Activate",
            Some(&(0i32, 0i32).to_variant()),
            None,
            gio::DBusCallFlags::NONE,
            5_000,
            gio::Cancellable::NONE,
            move |res| {
                *done_slot.borrow_mut() = Some(res);
            },
        );
        while done.borrow().is_none() {
            main_ctx.iteration(true);
        }
        done.borrow_mut()
            .take()
            .unwrap()
            .expect("D-Bus Activate should succeed");
    }

    fn inspect_exported_tray(tray: SystemTray<Gtk>) -> (bool, String) {
        let main_ctx = glib::MainContext::new();
        let _guard = main_ctx.acquire().expect("acquire test MainContext");
        main_ctx
            .with_thread_default(|| {
                let (server_conn, client_conn) = peer_dbus_pair();
                let scope = ReactiveScope::new();
                let mut ctx = SetupContext::new_root(&scope);
                let root = ctx.component_id();
                let sni_path = mount_system_tray_on_connection(
                    &mut ctx,
                    tray.into_spec(),
                    server_conn.clone(),
                );

                let item_is_menu =
                    get_sni_property(&main_ctx, &client_conn, &sni_path, "ItemIsMenu")
                        .get::<bool>()
                        .expect("ItemIsMenu must be a D-Bus boolean");
                let menu_path = get_sni_property(&main_ctx, &client_conn, &sni_path, "Menu")
                    .str()
                    .expect("Menu must be a D-Bus object path")
                    .to_string();

                scope.dispose_component(root);
                let _ = client_conn.close_sync(gio::Cancellable::NONE);
                let _ = server_conn.close_sync(gio::Cancellable::NONE);
                (item_is_menu, menu_path)
            })
            .expect("with_thread_default")
    }

    #[test]
    fn title_tracks_current_tooltip_and_label() {
        let state = SniState::new("app".into(), false, "/NO_DBUSMENU".into(), None);
        state.tooltip.replace("Running".into());
        state.label.replace("Ready".into());
        assert_eq!(state.title().str(), Some("Running"));
        state.tooltip.replace(String::new());
        assert_eq!(state.title().str(), Some("Ready"));
        state.label.replace(String::new());
        assert_eq!(state.title().str(), Some("app"));
    }

    #[test]
    fn replacing_symbolic_icons_removes_stale_files() {
        let dir = glib::mkdtemp(std::env::temp_dir().join("kale-tray-XXXXXX")).unwrap();
        let state = SniState::new(
            "app".into(),
            false,
            "/NO_DBUSMENU".into(),
            Some(dir.clone()),
        );
        for name in ["first", "second"] {
            let icon = write_symbolic_svg(&dir, name, b"<svg/>").unwrap();
            state.replace_icon_name(icon);
            assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        }
        state.replace_icon_name(String::new());
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn exported_item_is_menu_property_matches_gtk_supported_primary_actions() {
        let rgba_icon = || TrayIcon::rgba(1, 1, vec![255u8; 4]);

        // Menu alone -> ItemIsMenu = true.
        let (item_is_menu, menu_path) =
            inspect_exported_tray(SystemTray::<Gtk>::new(rgba_icon()).menu(|items| {
                items.standard(StandardMenuItem::Quit);
            }));
        assert!(item_is_menu);
        assert_eq!(menu_path, "/MenuBar");

        // Menu + double-click alone -> ItemIsMenu = true (GTK never emits double-click).
        let (item_is_menu, menu_path) = inspect_exported_tray(
            SystemTray::<Gtk>::new(rgba_icon())
                .menu(|items| {
                    items.standard(StandardMenuItem::Quit);
                })
                .on_double_click(|| {}),
        );
        assert!(item_is_menu);
        assert_eq!(menu_path, "/MenuBar");

        // Menu + single-click -> ItemIsMenu = false.
        let (item_is_menu, menu_path) = inspect_exported_tray(
            SystemTray::<Gtk>::new(rgba_icon())
                .menu(|items| {
                    items.standard(StandardMenuItem::Quit);
                })
                .on_click(|| {}),
        );
        assert!(!item_is_menu);
        assert_eq!(menu_path, "/MenuBar");

        // Menu + single-click + double-click -> ItemIsMenu = false.
        let (item_is_menu, _) = inspect_exported_tray(
            SystemTray::<Gtk>::new(rgba_icon())
                .menu(|items| {
                    items.standard(StandardMenuItem::Quit);
                })
                .on_click(|| {})
                .on_double_click(|| {}),
        );
        assert!(!item_is_menu);

        // Explicit override menu_on_left_click(true) overrides single-click -> ItemIsMenu = true.
        let (item_is_menu, _) = inspect_exported_tray(
            SystemTray::<Gtk>::new(rgba_icon())
                .menu(|items| {
                    items.standard(StandardMenuItem::Quit);
                })
                .on_click(|| {})
                .menu_on_left_click(true),
        );
        assert!(item_is_menu);

        // Explicit override menu_on_left_click(false) overrides menu-alone -> ItemIsMenu = false.
        let (item_is_menu, _) = inspect_exported_tray(
            SystemTray::<Gtk>::new(rgba_icon())
                .menu(|items| {
                    items.standard(StandardMenuItem::Quit);
                })
                .menu_on_left_click(false),
        );
        assert!(!item_is_menu);

        // Explicit override menu_on_left_click(false) overrides double-click-alone -> ItemIsMenu = false.
        let (item_is_menu, _) = inspect_exported_tray(
            SystemTray::<Gtk>::new(rgba_icon())
                .menu(|items| {
                    items.standard(StandardMenuItem::Quit);
                })
                .on_double_click(|| {})
                .menu_on_left_click(false),
        );
        assert!(!item_is_menu);

        // No menu -> ItemIsMenu = false regardless of handlers or overrides.
        let (item_is_menu, menu_path) = inspect_exported_tray(SystemTray::<Gtk>::new(rgba_icon()));
        assert!(!item_is_menu);
        assert_eq!(menu_path, "/NO_DBUSMENU");

        let (item_is_menu, menu_path) = inspect_exported_tray(
            SystemTray::<Gtk>::new(rgba_icon())
                .on_double_click(|| {})
                .menu_on_left_click(true),
        );
        assert!(!item_is_menu);
        assert_eq!(menu_path, "/NO_DBUSMENU");
    }

    #[test]
    fn exported_sni_activate_dispatches_single_click_and_not_double_click() {
        let main_ctx = glib::MainContext::new();
        let _guard = main_ctx.acquire().expect("acquire test MainContext");
        main_ctx
            .with_thread_default(|| {
                let (server_conn, client_conn) = peer_dbus_pair();
                let clicks = Rc::new(Cell::new(0usize));
                let double_clicks = Rc::new(Cell::new(0usize));
                let clicks_cb = clicks.clone();
                let double_clicks_cb = double_clicks.clone();

                let tray = SystemTray::<Gtk>::new(TrayIcon::rgba(1, 1, vec![255u8; 4]))
                    .menu(|items| {
                        items.standard(StandardMenuItem::Quit);
                    })
                    .on_click(move || clicks_cb.set(clicks_cb.get() + 1))
                    .on_double_click(move || double_clicks_cb.set(double_clicks_cb.get() + 1));

                let scope = ReactiveScope::new();
                let mut ctx = SetupContext::new_root(&scope);
                let root = ctx.component_id();
                let sni_path = mount_system_tray_on_connection(
                    &mut ctx,
                    tray.into_spec(),
                    server_conn.clone(),
                );

                let item_is_menu =
                    get_sni_property(&main_ctx, &client_conn, &sni_path, "ItemIsMenu")
                        .get::<bool>()
                        .expect("ItemIsMenu must be a D-Bus boolean");
                assert!(!item_is_menu);

                call_sni_activate(&main_ctx, &client_conn, &sni_path);
                assert_eq!(clicks.get(), 1);
                assert_eq!(double_clicks.get(), 0);

                scope.dispose_component(root);
                let _ = client_conn.close_sync(gio::Cancellable::NONE);
                let _ = server_conn.close_sync(gio::Cancellable::NONE);
            })
            .expect("with_thread_default");
    }
}
