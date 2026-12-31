# Everyday Widgets

Kale UI ships a shared vocabulary of native widgets. Each widget maps directly to a real platform control — `NSTextField`/`UILabel`/`TextView`/`gtk::Label`/`TextBlock` for `Label`, `NSButton`/`UIButton`/`android.widget.Button`/`gtk::Button`/`WinUI Button` for `Button`, and so on.

All examples below assume `use kale::prelude::*;`.

---

## `Window`

Mount a window in the view setup function. Its title can be a reactive string. Choose the constructor where the app selects its platform.

```rust
fn app(ctx: &mut SetupContext) {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    let window = Window::hosted("Inbox", inbox);
    kale::cfg_desktop! {
        let window = Window::new("Inbox", inbox, 480.0, 320.0);
    }
    ctx.child(window);
}

fn inbox(ctx: &mut SetupContext) {
    let bounds = ctx.use_context(&CONTENT_BOUNDS).unwrap();
    ctx.child(Label::new(move || {
        if bounds.read().width >= 560.0 { "Wide inbox" } else { "Compact inbox" }.to_owned()
    }));
}
```

On Android the activity supplies the viewport. On iOS the window fills its scene. Read `CONTENT_BOUNDS` inside the child to follow the usable size through rotation, resizing and split-screen. Use `edge_to_edge(true)` with `CONTENT_INSETS` when drawing under system bars.

The native host controls mobile dismissal. For Android Back, use [scoped Back registration](../../android.md) ([#167](https://github.com/cloudwalkerlabs/kale/issues/167)). Attach keyboard focus to a control inside the window.

### Desktop windows

`Window::new` requests the initial content size in logical pixels. Import `kale::desktop::DesktopWindow` for minimum size, activation and close interception. Guard these calls with `kale::cfg_desktop!` in shared apps.

Keep a secondary window's open state in its parent. A user close can update that signal after checking for unsaved changes. An app action such as locking a vault can set it to false directly. In both cases `Show` disposes the window and its children on the next tick.

```rust
use kale::desktop::DesktopWindow;

let open = ctx.create_signal(false);
let settings_focus = FocusHandle::new(ctx);

ctx.child(Show::new(
    {
        let open = open.clone();
        move || open.read()
    },
    {
        let open = open.clone();
        let focus = settings_focus.clone();
        move || {
            let close = open.clone();
            Box::new(
                Window::new("Settings", Label::new("Preferences"), 640.0, 480.0)
                    .with_min_size(480.0, 320.0)
                    .with_focus_handle(focus.clone())
                    .with_close_request(move || {
                        close.update(false);
                        true
                    }),
            )
        }
    },
    || Box::new(()),
));

// In the Open Settings action
open.update(true);
settings_focus.request_focus();

// In the Lock action
open.update(false);
```

Use a separate `FocusHandle` for each window. `request_focus()` asks the OS to present it, including when it's already open. Observe `is_focused()` for actual activation. The OS can decline the request.

A user close callback returns `false` to veto and `true` to allow closing. App-driven disposal bypasses the callback. For a changing layout, pass a `Signal<Value = ContentBounds>` to `with_min_size_signal`. A zero dimension leaves that axis to the native minimum.

### Per-window icons

WinUI and Linux GTK expose `WindowIconSupport`. On Linux, check for an X11 display during setup on the UI thread. On Wayland, match the app ID to the desktop entry with the installed icon. On macOS, set the application icon in the bundle.

```rust
#[cfg(any(target_os = "windows", target_os = "linux"))]
fn apply_icon(window: Window, pixels: Vec<u8>) -> Window {
    use kale::desktop::WindowIconSupport;
    if Window::supports_window_icon() {
        window.with_icon(WindowIcon::rgba(32, 32, pixels))
    } else {
        window
    }
}
```

The icon signal supplies straight-alpha RGBA pixels. Set it to `None` to restore the default.

### Migrating from the shared window controls

Kale 0.7 deprecates `Window::min_size`, `min_size_signal`, `focus_handle`, `on_close_request` and `icon`. They retain their existing behavior until planned removal in 0.8. Use `with_min_size`, `with_min_size_signal`, `with_focus_handle`, `with_close_request` and `with_icon` on the supported backends. The four-argument desktop constructor stays available.

For generic code, use the window capability as a bound. A platform can support desktop windows independently of its menu and tray support.

```rust
use kale::widgets::{DesktopWindow, HostedWindow};

fn inbox<P: Platform>(ctx: &mut SetupContext) {
    let bounds = ctx.use_context(&CONTENT_BOUNDS).unwrap();
    ctx.child(P::Label::new(move || {
        if bounds.read().width >= 560.0 {
            "Wide inbox"
        } else {
            "Compact inbox"
        }
        .to_owned()
    }));
}

fn mobile<P: Platform>(ctx: &mut SetupContext)
where
    P::Window: HostedWindow,
{
    ctx.child(P::Window::hosted("Inbox", inbox::<P>));
}

fn desktop<P: Platform>(ctx: &mut SetupContext, focus: FocusHandle)
where
    P::Window: DesktopWindow,
{
    ctx.child(
        P::Window::new("Inbox", inbox::<P>, 480.0, 320.0)
            .with_min_size(400.0, 280.0)
            .with_focus_handle(focus)
            .with_close_request(|| false),
    );
}
```

The mock implements both capabilities and `WindowIconSupport`. A hosted mock starts with zero bounds until the harness supplies a viewport. A sized mock can seed the initial bounds.

```rust
use kale::testing::{MockPlatform, TestHarness};

let harness = TestHarness::new(mobile::<MockPlatform>);
harness.set_content_bounds(ContentBounds::new(360.0, 640.0));
assert!(harness.has_label("Compact inbox"));
harness.set_content_bounds(ContentBounds::new(640.0, 360.0));
assert!(harness.has_label("Wide inbox"));
```

Run [window-demo](../../../examples/window-demo/src/lib.rs) with `cargo kale run -p window-demo`. On desktop, try closing the window before and after selecting **Allow closing**. Select **Increase minimum** to raise the minimum to 600 × 400. On mobile, rotate the device to see the layout switch at 560 logical pixels.

### Window input

Use `Window::on_input` to observe input across the window, including events handled by child controls. The callback runs on the UI thread. A button press still activates the button and a registered shortcut still runs.

```rust
let last_input = ctx.create_signal(std::time::Instant::now());
// Use the window constructed for this platform above.
ctx.child(window.on_input(move |event| {
    if matches!(event, InputEvent::Key { pressed: true, .. }
        | InputEvent::Pointer { phase: PointerPhase::Down, .. }
        | InputEvent::Scroll { .. })
    {
        last_input.update(std::time::Instant::now());
    }
}));
```

- `InputEvent::Key` carries the native key code, modifiers and a logical `Key` when available. Use `TextEditor` for text from software keyboards and IMEs.
- `InputEvent::Pointer` reports mouse or touch positions in logical pixels from the window's top-left corner. Track simultaneous contacts by their IDs until they end or are cancelled.
- `InputEvent::Scroll` reports device-dependent increments on desktop and Android. Positive values scroll right and down. On iOS, touch scrolling produces pointer events.

For idle tracking, share a timestamp signal across windows. Also observe `editor.user_edit_revision()` for accepted native edits, including IME composition that may arrive without a key event. App edits and selection changes leave this signal alone.

For headless tests, `TestHarness::send_input("Editor", event)` delivers an event to the window observer and ticks the reactive scope. Use `tap_button` or `press_shortcut` to exercise the corresponding widget or shortcut separately.

---

## `Label`

Displays static or reactive text:

```rust
Label::new(move || format!("Hello, {}", name.read()))
    .font_size(18.0)                                // Signal<Value = f64>
    .font_weight(FontWeight::Semibold.into_signal()) // Regular | Medium | Semibold | Bold
    .color(Color::Label.into_signal())              // Semantic or Rgba color
    .alignment(TextAlignment::Leading.into_signal()) // Leading | Center | Trailing
    .max_lines(Some(2).into_signal())               // None = unlimited
    .selectable(true)                               // Signal<Value = bool>, default false
```

Every builder method takes a `Signal`, so font size, color, weight, alignment, line limit, and selection can all react to state or `COLOR_SCHEME`. Inside a [`ThemeProvider`](./modifiers-and-styling.md#kale-ui-theme-provider-theme--themeprovider), unset `color`, `font_size`, and `font_weight` automatically inherit `theme.colors.text_primary`, `theme.typography.body.font_size`, and `theme.typography.body.font_weight`.

`selectable(...)` defaults to `false` to preserve lightweight label behavior (including `UILabel` on iOS). When enabled, each backend exposes native text selection and copy (`NSTextField::setSelectable` on AppKit, a non-editable non-scrolling `UITextView` on UIKit, `TextView::setTextIsSelectable` on Android, `gtk4::Label::set_selectable` on GTK, and `TextBlock::SetIsTextSelectionEnabled` on WinUI). Use `TextInput::read_only(true)` when you want full caret/editor semantics instead of read-only prose selection.

### Inline styles

Use `Label::rich` with a `Signal<Value = RichText>` when parts of one label need different styling. Build the value from plain and styled fragments.

```rust
let mut text = RichText::builder();
text.push("Status: ").push_styled(
    "Ready",
    RichTextStyle {
        weight: Some(FontWeight::Bold),
        color: Some(Color::Accent),
        ..Default::default()
    },
);
Label::rich(text.build().into_signal()).selectable(true)
```

Styled fragments can combine weight, italic, underline, and foreground color. The label's own font and color provide the defaults, and the usual alignment, line limit, and selection builders apply to the whole label.

On WinUI, changing the text or the boundaries of styled ranges can clear the native selection.

---

## `Button` and `Pressable`

### `Button`
A native clickable button with semantic styling roles:

```rust
Button::new("Save Changes", move || save_form())
    .role(ButtonRole::Primary)     // Default | Primary | Destructive | Plain
    .accent(Color::Accent.into_signal()) // Optional Signal<Value = Color> for ButtonRole::Primary
    .enabled(can_save.clone())     // Signal<Value = bool>
```

Note that `role(...)` takes a `ButtonRole` directly (not a signal), while `title`, `accent`, and `enabled` are reactive signals. Inside a [`ThemeProvider`](./modifiers-and-styling.md#kale-ui-theme-provider-theme--themeprovider), `ButtonRole::Primary` inherits `theme.colors.accent` when `.accent(...)` is unset; other roles retain their native platform treatments.

### `Pressable`
When you want an arbitrary layout — such as a rich card or list row with an icon, title, and subtitle — to respond to taps/clicks, wrap it in `Pressable`:

```rust
Pressable::new(
    move |_ctx| {
        Flex::new(
            FlexProps {
                direction: FlexDirection::Row,
                gap: FlexUnit::Absolute(12),
                align_items: AlignItems::Center,
                ..Default::default()
            }
            .into_signal(),
        )
        .modifier(Modifier::new().paddings(EdgeInsets::all(12)))
        .with_child(|_| Label::new("Account Settings"))
        .with_child(|_| Label::new("›"))
    },
    move || open_settings(),
)
```

> **Tip:** Prefer `Button` for standard actions so you get native button styling, keyboard focus, and accessibility roles automatically. Use `Pressable` for custom tappable surfaces, and pair it with [`.accessibility(...)`](../05-app/accessibility-and-i18n.md) when needed.

---

## `Image` and `ImageCodec`

Decode image bytes once using `ImageCodec` into a cheap, cloneable `NativeHandle`, then pass it to `Image::new`:

```rust
static LOGO_BYTES: &[u8] = include_bytes!("../assets/logo.png");

let logo = ImageCodec::decode_static(LOGO_BYTES).expect("valid PNG");
// Or for runtime-loaded bytes: ImageCodec::decode_owned(vec_of_bytes)

Image::new(logo.into_signal(), Some("App logo"))
    .content_fit(ContentFit::Contain.into_signal()) // Contain | Cover | Fill
    .modifier(Modifier::new().sized(120, 120))
```

- The second argument to `Image::new` is an optional accessibility description (`Option<impl Signal<Value = S>>`). Pass `None::<&str>` for decorative images.
- For density-aware and dark-mode image variants, see [Assets & Resources](../05-app/resources-and-assets.md).

---

## `Toggle`, `Slider`, and `Picker`

These three controls follow a **controlled signal** pattern: you pass a reactive signal for the current value and a callback that updates it.

### `Toggle`
```rust
let dark_mode = ctx.create_signal(false);
let dark_for_cb = dark_mode.clone();

Toggle::new(dark_mode, move |checked| {
    dark_for_cb.update_if_changes(checked);
})
.enabled(true)
```

### `Slider`
`Slider` operates on `usize` values within a `Range<usize>`:

```rust
let volume = ctx.create_signal(50_usize);
let vol_for_cb = volume.clone();

Slider::new(volume, (0..101).into_signal(), move |v| {
    vol_for_cb.update_if_changes(v);
})
```

### `Picker`
`Picker` lets the user select one item from a `Vec<String>`:

```rust
let options = vec!["Small".to_string(), "Medium".to_string(), "Large".to_string()];
let selected = ctx.create_signal(Some(1_usize));
let sel_for_cb = selected.clone();

Picker::new(options.into_signal(), selected, move |index| {
    sel_for_cb.update_if_changes(Some(index));
})
```

---

## `ProgressIndicator` and `Divider`

### `ProgressIndicator`
Supports both determinate progress bars (0–100) and indeterminate spinners:

```rust
// Determinate bar driven by a `Signal<Value = usize>`
ProgressIndicator::new_bar(progress.clone())

// Indeterminate activity spinner
ProgressIndicator::new_spinner()
```

### `Divider`
A thin native separator line (defaults to 1-unit thickness on its cross axis):

```rust
Divider::new(DividerOrientation::Horizontal)
// or DividerOrientation::Vertical
```

---

**See Also:** [`examples/widgets-demo`](../../../examples/widgets-demo/src/lib.rs) demonstrates all of these controls together.

**Next:** [Layout: Flex, Stack & ScrollView →](./layout.md)
