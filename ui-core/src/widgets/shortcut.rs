use kale_core::{ContextKey, SetupContext};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Logical key for window-scoped keyboard shortcuts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    /// An ASCII character key (stored lowercase for letters).
    Char(char),
    Escape,
    Enter,
    Backspace,
    Delete,
    Tab,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    /// Function key (`1..=12`, e.g. `Key::F(11)` for F11).
    F(u8),
}

impl Key {
    #[cfg(any(feature = "uikit", feature = "appkit"))]
    pub(crate) fn from_characters(text: &str) -> Option<Self> {
        let mut chars = text.chars();
        let ch = chars.next()?;
        (chars.next().is_none() && ch.is_ascii() && !ch.is_ascii_control()).then(|| Self::char(ch))
    }

    /// Creates a character key, normalizing ASCII letters to lowercase.
    pub const fn char(ch: char) -> Self {
        Self::Char(ch.to_ascii_lowercase())
    }
}

/// Modifier keys required for a [`KeyShortcut`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct KeyModifiers {
    /// Platform primary command modifier: Command (`⌘`) on Apple platforms,
    /// Control (`Ctrl`) on Linux, Windows, and Android.
    pub primary: bool,
    pub shift: bool,
    pub alt: bool,
}

impl KeyModifiers {
    pub const NONE: Self = Self {
        primary: false,
        shift: false,
        alt: false,
    };

    pub const PRIMARY: Self = Self {
        primary: true,
        shift: false,
        alt: false,
    };

    pub const PRIMARY_SHIFT: Self = Self {
        primary: true,
        shift: true,
        alt: false,
    };

    pub const SHIFT: Self = Self {
        primary: false,
        shift: true,
        alt: false,
    };

    pub const ALT: Self = Self {
        primary: false,
        shift: false,
        alt: true,
    };

    pub const fn with_primary(mut self) -> Self {
        self.primary = true;
        self
    }

    pub const fn with_shift(mut self) -> Self {
        self.shift = true;
        self
    }

    pub const fn with_alt(mut self) -> Self {
        self.alt = true;
        self
    }
}

/// A window-scoped keyboard shortcut binding.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct KeyShortcut {
    pub key: Key,
    pub modifiers: KeyModifiers,
}

impl KeyShortcut {
    pub const fn new(key: Key, modifiers: KeyModifiers) -> Self {
        let key = match key {
            Key::Char(ch) => Key::Char(ch.to_ascii_lowercase()),
            other => other,
        };
        Self { key, modifiers }
    }

    /// Shortcut using the platform primary modifier (`⌘` on Apple, `Ctrl` elsewhere).
    pub const fn primary(key: Key) -> Self {
        Self::new(key, KeyModifiers::PRIMARY)
    }

    /// Shortcut with no modifier keys (for example `Escape` or `/`).
    pub const fn plain(key: Key) -> Self {
        Self::new(key, KeyModifiers::NONE)
    }

    /// Whether this shortcut may fire while a text input has keyboard focus.
    ///
    /// Modified shortcuts (`primary` or `alt`) and `Escape` remain active in
    /// text inputs; unmodified character or editing keys (such as `/`, `Enter`,
    /// `Backspace`, or `Tab`) yield to the focused text field.
    pub const fn allows_when_text_focused(&self) -> bool {
        matches!(self.key, Key::Escape | Key::F(_)) || self.modifiers.primary || self.modifiers.alt
    }

    /// Returns `true` on backends that wire native key events into
    /// [`SHORTCUT_REGISTRY`] (AppKit, GTK 4, and WinUI 3). Mobile backends
    /// provide the registry context without hardware-keyboard dispatch yet.
    pub const fn has_native_dispatch() -> bool {
        cfg!(any(
            target_os = "macos",
            target_os = "linux",
            target_os = "windows"
        ))
    }

    /// Human-readable label for UI hints using platform conventions
    /// (`⌘K` on Apple targets, `Ctrl+K` on Linux, Windows, and Android).
    pub fn display_label(&self) -> String {
        let apple = cfg!(any(target_os = "macos", target_os = "ios"));
        let mut out = String::new();
        if self.modifiers.primary {
            out.push_str(if apple { "⌘" } else { "Ctrl+" });
        }
        if self.modifiers.alt {
            out.push_str(if apple { "⌥" } else { "Alt+" });
        }
        if self.modifiers.shift {
            out.push_str(if apple { "⇧" } else { "Shift+" });
        }
        match self.key {
            Key::Char(ch) => out.push(ch.to_ascii_uppercase()),
            Key::Escape => out.push_str("Esc"),
            Key::Enter => out.push_str(if apple { "↩" } else { "Enter" }),
            Key::Backspace => out.push_str(if apple { "⌫" } else { "Backspace" }),
            Key::Delete => out.push_str(if apple { "⌦" } else { "Del" }),
            Key::Tab => out.push_str(if apple { "⇥" } else { "Tab" }),
            Key::Up => out.push_str(if apple { "↑" } else { "Up" }),
            Key::Down => out.push_str(if apple { "↓" } else { "Down" }),
            Key::Left => out.push_str(if apple { "←" } else { "Left" }),
            Key::Right => out.push_str(if apple { "→" } else { "Right" }),
            Key::Home => out.push_str(if apple { "↖" } else { "Home" }),
            Key::End => out.push_str(if apple { "↘" } else { "End" }),
            Key::PageUp => out.push_str(if apple { "⇞" } else { "PgUp" }),
            Key::PageDown => out.push_str(if apple { "⇟" } else { "PgDn" }),
            Key::F(n) => {
                use std::fmt::Write;
                let _ = write!(out, "F{n}");
            }
        }
        out
    }
}

struct ShortcutBinding {
    id: u64,
    shortcut: KeyShortcut,
    fallback: bool,
    is_active: Option<Rc<dyn Fn() -> bool>>,
    handler: Rc<dyn Fn() -> bool>,
}

/// Window-scoped registry of active keyboard shortcut bindings.
///
/// Native `Window` hosts provide one via [`SHORTCUT_REGISTRY`]. Bindings are
/// dispatched in LIFO order (most recently mounted scope first) so overlays
/// and pushed screens take precedence over background panes.
pub struct ShortcutRegistry {
    next_id: Cell<u64>,
    bindings: RefCell<Vec<ShortcutBinding>>,
}

impl Default for ShortcutRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl ShortcutRegistry {
    pub fn new() -> Self {
        Self {
            next_id: Cell::new(1),
            bindings: RefCell::new(Vec::new()),
        }
    }

    pub fn register(&self, shortcut: KeyShortcut, handler: Rc<dyn Fn() -> bool>) -> u64 {
        self.register_scoped(shortcut, None, handler)
    }

    /// Registers a lower-priority shortcut (such as a menu bar accelerator)
    /// that only runs if no regular [`register_shortcut`] handler consumes the
    /// key event.
    #[cfg_attr(not(any(test, feature = "winui")), allow(dead_code))]
    pub(crate) fn register_fallback(
        &self,
        shortcut: KeyShortcut,
        handler: Rc<dyn Fn() -> bool>,
    ) -> u64 {
        let id = self.next_id.get();
        self.next_id.set(id + 1);
        self.bindings.borrow_mut().push(ShortcutBinding {
            id,
            shortcut,
            fallback: true,
            is_active: None,
            handler,
        });
        id
    }

    pub(crate) fn register_scoped(
        &self,
        shortcut: KeyShortcut,
        is_active: Option<Rc<dyn Fn() -> bool>>,
        handler: Rc<dyn Fn() -> bool>,
    ) -> u64 {
        let id = self.next_id.get();
        self.next_id.set(id + 1);
        self.bindings.borrow_mut().push(ShortcutBinding {
            id,
            shortcut,
            fallback: false,
            is_active,
            handler,
        });
        id
    }

    pub fn unregister(&self, id: u64) {
        self.bindings
            .borrow_mut()
            .retain(|binding| binding.id != id);
    }

    /// Dispatches `shortcut` to matching active handlers from newest to oldest
    /// (regular bindings before fallback menu accelerators). Returns `true` if
    /// a handler consumed the key event.
    pub fn dispatch(&self, shortcut: KeyShortcut, text_input_focused: bool) -> bool {
        let (primary, fallback): (
            Vec<(Option<Rc<dyn Fn() -> bool>>, Rc<dyn Fn() -> bool>)>,
            Vec<(Option<Rc<dyn Fn() -> bool>>, Rc<dyn Fn() -> bool>)>,
        ) = {
            let bindings = self.bindings.borrow();
            let matching = bindings.iter().rev().filter(|binding| {
                binding.shortcut == shortcut
                    && (!text_input_focused || binding.shortcut.allows_when_text_focused())
            });
            let mut primary = Vec::new();
            let mut fallback = Vec::new();
            for binding in matching {
                let entry = (binding.is_active.clone(), binding.handler.clone());
                if binding.fallback {
                    fallback.push(entry);
                } else {
                    primary.push(entry);
                }
            }
            (primary, fallback)
        };

        for (is_active, handler) in primary.into_iter().chain(fallback) {
            if is_active.as_ref().is_some_and(|active| !active()) {
                continue;
            }
            if handler() {
                return true;
            }
        }
        false
    }
}

/// Context key holding the nearest window's [`ShortcutRegistry`].
pub static SHORTCUT_REGISTRY: ContextKey<Rc<ShortcutRegistry>> = ContextKey::new();

#[cfg_attr(
    not(any(
        test,
        feature = "android",
        feature = "appkit",
        feature = "gtk",
        feature = "uikit",
        feature = "winui",
        feature = "test-utils"
    )),
    allow(dead_code)
)]
pub(crate) static SHORTCUT_ACTIVE: ContextKey<Rc<dyn Fn() -> bool>> = ContextKey::new();

/// Composes an active-visibility predicate onto the current component subtree
/// so shortcuts registered inside inactive tabs or covered navigation routes
/// are skipped during dispatch.
#[cfg_attr(
    not(any(
        test,
        feature = "android",
        feature = "appkit",
        feature = "gtk",
        feature = "uikit",
        feature = "winui",
        feature = "test-utils"
    )),
    allow(dead_code)
)]
pub(crate) fn scope_shortcuts_active(ctx: &SetupContext, is_active: impl Fn() -> bool + 'static) {
    let parent = ctx
        .use_context(&SHORTCUT_ACTIVE)
        .map(|signal| signal.read());
    let combined: Rc<dyn Fn() -> bool> =
        Rc::new(move || parent.as_ref().is_none_or(|parent| parent()) && is_active());
    ctx.set_static_context(&SHORTCUT_ACTIVE, combined);
}

/// Registers a window-scoped keyboard shortcut for the lifetime of the current
/// component.
///
/// The handler returns `true` when it consumes the shortcut, or `false` to let
/// earlier handlers or native key handling run. Bindings are automatically
/// removed when the component is disposed, and bindings inside inactive tabs
/// or covered [`NavigationStack`](super::NavigationStack) routes are skipped
/// while hidden.
pub fn register_shortcut(
    ctx: &SetupContext,
    shortcut: KeyShortcut,
    handler: impl Fn() -> bool + 'static,
) {
    let Some(registry) = ctx
        .use_context(&SHORTCUT_REGISTRY)
        .map(|signal| signal.read())
    else {
        return;
    };
    let is_active = ctx
        .use_context(&SHORTCUT_ACTIVE)
        .map(|signal| signal.read());
    let id = registry.register_scoped(shortcut, is_active, Rc::new(handler));
    ctx.on_cleanup(move || registry.unregister(id));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn normalizes_ascii_characters_and_checks_text_focus_rules() {
        let cmd_k = KeyShortcut::primary(Key::Char('K'));
        assert_eq!(cmd_k, KeyShortcut::primary(Key::char('k')));
        assert!(cmd_k.allows_when_text_focused());

        let slash = KeyShortcut::plain(Key::Char('/'));
        assert!(!slash.allows_when_text_focused());

        let esc = KeyShortcut::plain(Key::Escape);
        assert!(esc.allows_when_text_focused());
    }

    #[test]
    fn dispatches_lifo_and_respects_fallthrough_and_text_focus() {
        let registry = ShortcutRegistry::new();
        let hits = Rc::new(RefCell::new(Vec::new()));

        let h1 = hits.clone();
        let id1 = registry.register(
            KeyShortcut::plain(Key::Escape),
            Rc::new(move || {
                h1.borrow_mut().push("outer");
                true
            }),
        );
        let h2 = hits.clone();
        let consume_inner = Rc::new(Cell::new(false));
        let flag = consume_inner.clone();
        let id2 = registry.register(
            KeyShortcut::plain(Key::Escape),
            Rc::new(move || {
                h2.borrow_mut().push("inner");
                flag.get()
            }),
        );

        assert!(registry.dispatch(KeyShortcut::plain(Key::Escape), false));
        assert_eq!(*hits.borrow(), vec!["inner", "outer"]);

        hits.borrow_mut().clear();
        consume_inner.set(true);
        assert!(registry.dispatch(KeyShortcut::plain(Key::Escape), true));
        assert_eq!(*hits.borrow(), vec!["inner"]);

        let slash_hits = Rc::new(Cell::new(0));
        let sh = slash_hits.clone();
        registry.register(
            KeyShortcut::plain(Key::Char('/')),
            Rc::new(move || {
                sh.set(sh.get() + 1);
                true
            }),
        );
        assert!(!registry.dispatch(KeyShortcut::plain(Key::Char('/')), true));
        assert_eq!(slash_hits.get(), 0);
        assert!(registry.dispatch(KeyShortcut::plain(Key::Char('/')), false));
        assert_eq!(slash_hits.get(), 1);

        registry.unregister(id2);
        registry.unregister(id1);
        assert!(!registry.dispatch(KeyShortcut::plain(Key::Escape), false));
    }

    #[test]
    fn regular_shortcuts_take_precedence_over_fallback_menu_shortcuts() {
        let registry = ShortcutRegistry::new();
        let hits = Rc::new(RefCell::new(Vec::new()));

        let h_fb = hits.clone();
        let fb_id = registry.register_fallback(
            KeyShortcut::primary(Key::char('s')),
            Rc::new(move || {
                h_fb.borrow_mut().push("menu");
                true
            }),
        );
        let h_reg = hits.clone();
        let reg_id = registry.register(
            KeyShortcut::primary(Key::char('s')),
            Rc::new(move || {
                h_reg.borrow_mut().push("modal");
                true
            }),
        );

        assert!(registry.dispatch(KeyShortcut::primary(Key::char('s')), false));
        assert_eq!(*hits.borrow(), vec!["modal"]);

        hits.borrow_mut().clear();
        registry.unregister(reg_id);
        assert!(registry.dispatch(KeyShortcut::primary(Key::char('s')), false));
        assert_eq!(*hits.borrow(), vec!["menu"]);

        registry.unregister(fb_id);
        assert!(!registry.dispatch(KeyShortcut::primary(Key::char('s')), false));
    }
}
