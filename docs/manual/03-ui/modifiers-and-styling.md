# Modifiers, Styling & Theming

Kale UI separates **layout metadata** (`Modifier`), **container surface chrome** (`SurfaceStyle`), and **semantic theming** (`Color`, `COLOR_SCHEME`, `CONTENT_INSETS`).

---

## Modifiers (`Modifier` & `CommonModifiers`)

A `Modifier` is a lightweight map of typed keys to reactive signals attached to a widget via `.modifier(...)`.

### Common Modifiers

Imported automatically via `kale::prelude::*` (`CommonModifiers`):

```rust
Modifier::new()
    .paddings(EdgeInsets::all(16))                    // or EdgeInsets::symmetric(vertical, horizontal)
    .width(200)                                       // fixed width
    .height(44)                                       // fixed height
    .sized(200, 44)                                   // fixed width and height
    .accessibility(Accessibility::new().label("Save")) // see Accessibility guide
```

Because every modifier method takes a `Signal`, padding and size can react to state or system insets without rebuilding the widget:

```rust
let compact = ctx.create_signal(false);

Modifier::new().paddings(move || {
    if compact.read() {
        EdgeInsets::all(8)
    } else {
        EdgeInsets::all(20)
    }
})
```

### Combining Modifiers
Use `.then(other)` to merge two modifiers:

```rust
let base = Modifier::new().paddings(EdgeInsets::all(12));
let stretched = base.then(Modifier::new().with(scope.flex_grow(), 1.0));
```

### Scope of Modifiers
Modifiers in Kale UI carry layout metadata and native view properties (padding, size, flex item props, accessibility). Visual backgrounds, borders, and rounded corners live on container surfaces (`SurfaceStyle`) so widgets remain thin wrappers around real native views.

---

## Surface Styling (`SurfaceStyle`)

Both `Flex` and `Stack` accept `.surface_style(impl Signal<Value = SurfaceStyle>)` to style cards, badges, banners, and panels:

```rust
Flex::new(
    FlexProps {
        direction: FlexDirection::Column,
        gap: FlexUnit::Absolute(8),
        ..Default::default()
    }
    .into_signal(),
)
.modifier(Modifier::new().paddings(EdgeInsets::all(16)))
.surface_style(
    SurfaceStyle {
        background: Some(Color::SecondaryBackground),
        corner_radius: 12.0,
        border: Some((1.0, Color::Separator)),
        opacity: 1.0,
    }
    .into_signal(),
)
.with_child(|_| Label::new("Card Title").font_weight(FontWeight::Bold.into_signal()))
.with_child(|_| Label::new("Adapts automatically to light and dark mode.").color(Color::SecondaryLabel.into_signal()))
```

`SurfaceStyle` fields:
- `background: Option<Color>` (default `None`)
- `corner_radius: f32` (default `0.0`)
- `border: Option<(f32, Color)>` — `(width, color)` (default `None`)
- `opacity: f32` (default `1.0`)

---

## Semantic Colors & Dark Mode (`Color` & `COLOR_SCHEME`)

### Prefer Semantic `Color` Variants

`Color` provides platform-native semantic tokens alongside explicit RGBA:

| Variant | Meaning |
|---|---|
| `Color::Label` | Primary foreground text |
| `Color::SecondaryLabel` | Muted/secondary text |
| `Color::Background` | Primary window/page background |
| `Color::SecondaryBackground` | Grouped card/surface background |
| `Color::Accent` | System accent / tint color |
| `Color::OnAccent` | Foreground on the system accent fill |
| `Color::Selection` | System selection fill for rows and navigation entries |
| `Color::OnSelection` | Foreground on the system selection fill |
| `Color::InverseSurface` | Opaque contrasting fill for a banner, snackbar, or sidebar |
| `Color::Destructive` | Error / destructive action color |
| `Color::Separator` | Hairline borders and dividers |
| `Color::rgba(r, g, b, a)` | Explicit linear/sRGB `0.0..=1.0` color |

**Why semantic colors?** On every OS (macOS, iOS, Android, GTK, WinUI), semantic `Color` variants automatically resolve to the platform's real light/dark palette and adapt immediately when the user toggles system dark mode — no manual theme switching required.

### Reacting to `COLOR_SCHEME`

When you *do* need custom logic based on light vs. dark mode (such as choosing a custom `Color::rgba` or switching an illustration), read the built-in `COLOR_SCHEME` context:

```rust
let scheme = ctx.use_context(&COLOR_SCHEME);

let badge_color = move || match scheme.as_ref().map(|s| s.read()) {
    Some(ColorScheme::Dark) => Color::rgba(0.25, 0.45, 0.95, 1.0),
    _ => Color::rgba(0.10, 0.30, 0.80, 1.0),
};
```

---

## Kale UI Theme Provider (`Theme` & `ThemeProvider`)

To share a brand palette, typography scale, spacing scale, and card radius across screens, wrap window content in [`ThemeProvider`](../../../ui-core/src/widgets/theme.rs). `ThemeProvider` is a logical component (it adds no native view) that installs a reactive `Signal<Value = Theme>` into context so descendants can read it via `use_theme(ctx)` (or `ctx.use_context(&THEME)`).

### 1. Theme Tokens (`Theme`)

`Theme` bundles four token groups, all exported from `kale::prelude::*`:

| Type | Field | Type & Default | Role |
| --- | --- | --- | --- |
| `ThemeColors` | `background` | `Color` (`Color::Background`) | Primary screen or page background |
| `ThemeColors` | `surface` | `Color` (`Color::SecondaryBackground`) | Card, panel, or elevated surface |
| `ThemeColors` | `text_primary` | `Color` (`Color::Label`) | Primary foreground text |
| `ThemeColors` | `text_secondary` | `Color` (`Color::SecondaryLabel`) | Muted/secondary text & input placeholder |
| `ThemeColors` | `accent` | `Color` (`Color::Accent`) | Brand or primary-action accent color |
| `ThemeColors` | `on_accent` | `Color` (`Color::OnAccent`) | Foreground on custom accent-filled surfaces |
| `ThemeColors` | `selection` | `Color` (`Color::Selection`) | Selected row or active navigation background |
| `ThemeColors` | `on_selection` | `Color` (`Color::OnSelection`) | Foreground on a selected surface |
| `ThemeColors` | `inverse_surface` | `Color` (`Color::InverseSurface`) | Contrasting surface for a banner, snackbar, or sidebar |
| `ThemeColors` | `on_inverse_surface` | `Color` (`Color::Background`) | Foreground on an inverse surface |
| `ThemeColors` | `outline` | `Color` (`Color::Separator`) | Border, divider, or card outline |
| `ThemeTypography` | `body` | `TextStyle` (`14.0`, `FontWeight::Regular`) | Default body copy style |
| `ThemeTypography` | `heading` | `TextStyle` (`20.0`, `FontWeight::Bold`) | Screen / section heading style |
| `ThemeSpacing` | `xs` / `sm` / `md` / `lg` | `usize` (`4` / `8` / `16` / `24`) | Logical-pixel spacing scale (`EdgeInsets`, `FlexUnit::Absolute`) |
| `Theme` | `corner_radius` | `f32` (`12.0`) | Card / panel corner radius |

`Theme::default()` uses platform semantic `Color` variants so an uncustomized theme adapts automatically to the host's light and dark appearance. `theme.surface_style()` builds a ready-to-use `SurfaceStyle` from `colors.surface`, `corner_radius`, and a 1px `colors.outline` border.

### 2. Window-Content Provider

Mount `ThemeProvider` inside each window's content so it can read that window's `COLOR_SCHEME` while keeping the user's palette preference (`System`, `Light`, `Dark`) in app state:

```rust
#[derive(Clone, Copy, PartialEq, Eq)]
enum ThemePreference { System, Light, Dark }

fn settings_window(ctx: &mut SetupContext, pref: StoredSignal<ThemePreference>) {
    let scheme = ctx.use_context(&COLOR_SCHEME);
    let theme = move || {
        let dark = match pref.read() {
            ThemePreference::Light => false,
            ThemePreference::Dark => true,
            ThemePreference::System => matches!(scheme.as_ref().map(Signal::read), Some(ColorScheme::Dark)),
        };
        if dark { brand_dark_theme() } else { brand_light_theme() }
    };

    ctx.child(ThemeProvider::new(theme, |_| settings_screen));
}
```

### 3. Stock Control Theme Defaults & Precedence

Inside a `ThemeProvider`, participating stock controls automatically inherit theme tokens for any property not explicitly set on the widget. Resolution order is always **explicit widget prop → nearest `ThemeProvider` role → native platform default**. Outside a `ThemeProvider`, unset props retain their existing native defaults.

| Widget | Property | Theme Role | Without `ThemeProvider` | Update Path |
| --- | --- | --- | --- | --- |
| `Label` | `color` | `theme.colors.text_primary` | Native label color | Paint-only |
| `Label` | `font_size` | `theme.typography.body.font_size` | Native label size | Layout-invalidating |
| `Label` | `font_weight` | `theme.typography.body.font_weight` | Native label weight | Layout-invalidating |
| `Button` (`ButtonRole::Primary`) | `accent` | `theme.colors.accent` | Native primary accent | Paint-only |
| `Toggle` | `accent` | `theme.colors.accent` | Native switch accent | Paint-only |
| `Slider` | `accent` | `theme.colors.accent` | Native slider accent | Paint-only |
| `TextInput` | `color` | `theme.colors.text_primary` | Native text color | Paint-only |
| `TextInput` | `placeholder_color` | `theme.colors.text_secondary` | Native placeholder color | Paint-only |
| `ProgressIndicator` | `color` | *(explicit only)* | Native bar/spinner color | Paint-only |

Key rules:
- **Per-property precedence**: Setting one property (for example `.color(...)` on a `Label`) overrides only that property; the remaining unset properties continue to inherit from the nearest `ThemeProvider`.
- **Button roles**: Only `ButtonRole::Primary` inherits `theme.colors.accent` (or an explicit `.accent(...)`). `ButtonRole::Default`, `ButtonRole::Destructive`, and `ButtonRole::Plain` preserve their native platform treatments.
- **TextInput surface contrast & editing state**: When themed, `TextInput` uses a transparent native background so it blends cleanly into a styled card even when an app Dark palette runs on a Light OS host (or vice versa). Theme updates are paint-only and preserve keyboard focus, selection, and active IME composition.

Opt into the heading style or override a single property without repeating the inherited roles:

```rust
// Inherits body font_size, body font_weight, and colors.text_primary:
Label::new("Body copy")

// Opts into heading typography; still inherits colors.text_primary:
Label::new("Settings")
    .font_size(move || theme.read().typography.heading.font_size)
    .font_weight(move || theme.read().typography.heading.font_weight)

// Overrides only color; still inherits body typography:
Label::new("Muted caption")
    .color(move || theme.read().colors.text_secondary)

// Primary button, Toggle, and Slider inherit theme.colors.accent; explicit .accent(...) wins:
Button::new("Save", on_save).role(ButtonRole::Primary)
Toggle::new(auto_lock, on_toggle)
Slider::new(length, (8..64).into_signal(), on_slide)

// ProgressIndicator tints bars and spinners with an explicit semantic or sRGB color:
ProgressIndicator::new_bar(strength).color(move || strength_color(strength.read()))
ProgressIndicator::new_spinner().color(move || theme.read().colors.accent)

// TextInput inherits colors.text_primary and colors.text_secondary:
TextInput::new(editor).placeholder("Enter display name")
```

### 3a. Per-Window Color-Scheme Override

When an app offers an explicit **System / Light / Dark** preference, attach `.color_scheme_override(...)` to `Window` so native title bars, navigation/tab chrome, alerts, and sheets switch live alongside your `ThemeProvider`:

```rust
Window::new("Vault", app_content, 900.0, 640.0)
    .color_scheme_override(move || match pref.read() {
        ThemePreference::System => None,
        ThemePreference::Light => Some(ColorScheme::Light),
        ThemePreference::Dark => Some(ColorScheme::Dark),
    })
```

Passing `Some(ColorScheme::Light)` or `Some(ColorScheme::Dark)` updates the native window appearance without restarting the app. Passing `None` restores the system preference.

GTK shares native appearance across the display. The most recent active override controls native styling for all windows. Returning to System or closing that window restores the previous active override, or the system preference if none remain. GTK 4.20 and later use `gtk-interface-color-scheme`. Earlier versions use `gtk-application-prefer-dark-theme`.

Android updates system bars, the window background, tabs, and dialogs. An open alert is recreated with the new native theme while its open signal stays true.

#### Per-Backend Native Behavior

All five backends apply theme properties directly to the underlying native view while keeping native interaction states visible:

| Backend | `Label` | `ButtonRole::Primary` | `Toggle` / `Slider` | `ProgressIndicator` | `TextInput` | Preserved Native States |
| --- | --- | --- | --- | --- | --- | --- |
| **AppKit (macOS)** | `NSTextField` color & font | `NSButton::setBezelColor` | `NSSwitch` themed track/knob layers; `NSSlider::setTrackFillColor` | Core Graphics tinted bar / spinner | `NSTextView` text, caret & placeholder colors (transparent background) | Hover/pressed/disabled/focus; first responder, selection & IME |
| **UIKit (iOS)** | `UILabel` color & font | `UIButton` tint background & contrasting title colors | `UISwitch::setOnTintColor`; `UISlider::setMinimumTrackTintColor` | `UIProgressView::setProgressTintColor`; `UIActivityIndicatorView::setColor` | `UITextView` text & placeholder colors (clear background) | Highlighted/disabled states; first responder, selection & marked text |
| **Android (View)** | `TextView` color, size & typeface | `Button` 2-state `ColorStateList` background tint & contrasting text | `Switch` 4-state thumb/track tint; `SeekBar` 2-state progress/thumb tint | `ProgressBar` progress/indeterminate `ColorStateList` tint | `KaleEditText` 2-state `ColorStateList` text & hint | Ripple on press/focus, dimmed disabled state, selection & `SPAN_COMPOSING` |
| **GTK 4** | `gtk4::Label` CSS & Pango attributes | `button.suggested-action` scoped CSS | Display-scoped CSS on `switch:checked` and `scale > trough > highlight` | Display-scoped CSS on `progressbar > trough > progress` and `spinner` | `gtk4::TextView` & placeholder CSS (transparent background) | `:focus-visible` outline, hover/active/disabled states, buffer & IME preedit |
| **WinUI 3 (Windows)** | `TextBlock` foreground, size & weight | `AccentButtonStyle` + per-control brush resources | Per-control `ToggleSwitchFillOn*`/`KnobFillOn*` and `SliderTrackValueFill*`/`ThumbBackground*` resources | `Control::SetForeground` on `ProgressBar` / `ProgressRing` | `TextBox` foreground, placeholder & transparent background resources | Fluent focus visual, hover/pressed/disabled states, focus, selection & IME |

#### What Stays Explicit

- **Spacing and container surfaces**: `Flex` and `Stack` do not apply `theme.spacing` or `theme.surface_style()` automatically because their meaning depends on layout. Project them explicitly in reusable components (shown below).
- **Custom font-family registration**: Portable bundled font files remain deferred; `FontFamily` currently provides `System` and `Monospace`.

### 4. Reusable Components Projecting Theme Tokens

Reusable components read `use_theme(ctx)` once during setup and project tokens into existing widget props so palette changes update live views in place without rebuilding the component tree:

```rust
fn themed_card<C: Component + 'static>(
    content: impl FnOnce(&mut SetupContext) -> C + 'static,
) -> impl Component + 'static {
    move |ctx: &mut SetupContext| {
        let theme = use_theme(ctx).expect("themed_card requires ThemeProvider");
        let pad = theme.clone();
        ctx.child(
            Flex::new(FlexProps { direction: FlexDirection::Column, ..Default::default() }.into_signal())
                .modifier(Modifier::new().paddings(move || EdgeInsets::all(pad.read().spacing.md)))
                .surface_style(move || theme.read().surface_style())
                .with_child(move |_| move |ctx: &mut SetupContext| {
                    let child = content(ctx);
                    ctx.child(child);
                }),
        );
    }
}
```

For a custom row, bind `selection` to the surface and `on_selection` to the text and icon tint when the row is active. Bind the same signal to `Pressable::selected` and include a checkmark or another visible indicator for users who distinguish selection by shape. The default inverse surface uses an opaque fill based on the primary text color and uses the platform background color for text. Accent-filled custom content uses `accent` and `on_accent`. If you override `accent`, set `on_accent` for the same palette. `Color::OnAccent` is paired with the system accent.

```rust
let theme = use_theme(ctx).expect("banner theme");
let surface = theme.clone();
let banner = Flex::new(FlexProps::default().into_signal())
    .modifier(Modifier::new().paddings(EdgeInsets::all(12)))
    .surface_style(move || SurfaceStyle {
        background: Some(surface.read().colors.inverse_surface),
        ..Default::default()
    })
    .with_child(move |_| {
        Label::new("Changes saved").color(move || theme.read().colors.on_inverse_surface)
    });
```

When upgrading a full `ThemeColors` struct literal, provide the new roles or use `..ThemeColors::default()` for uncustomized fields.

### 5. Nested Overrides

Each `ThemeProvider` supplies a complete `Theme`, and the closest provider wins. To override specific roles while staying reactive to outer theme changes, derive a signal from `use_theme(ctx)`:

```rust
fn promo_section(ctx: &mut SetupContext) {
    let outer = use_theme(ctx).expect("outer ThemeProvider");
    ctx.child(ThemeProvider::new(
        move || {
            let mut t = outer.read();
            t.colors.accent = Color::rgba(0.85, 0.36, 0.18, 1.0);
            t.colors.on_accent = Color::rgba(0.0, 0.0, 0.0, 1.0);
            t
        },
        |_| promo_card,
    ));
}
```

### 6. App-Specific Roles via Your Own Context

Keep `Theme` focused on shared cross-platform tokens. For domain-specific roles (such as a status badge color or chart palette), define your own `ContextKey<T>` and install it alongside `ThemeProvider`:

```rust
use kale::core::ContextKey;

#[derive(Clone, Copy)]
struct StatusColors {
    success: Color,
    warning: Color,
}

static STATUS_COLORS: ContextKey<StatusColors> = ContextKey::new();
```

Install a reactive `Signal<Value = StatusColors>` with `ctx.set_context(&STATUS_COLORS, ...)` in the same scope as `ThemeProvider`, and read it with `ctx.use_context(&STATUS_COLORS)`. See [`examples/widgets-demo`](../../../examples/widgets-demo/src/lib.rs) for a complete runnable Settings screen with palette switching and nested overrides.

---

## Safe Areas & Keyboard Insets

Windows, navigation screens, and tab pages fit their content inside the safe area by default. Give a screen its usual spacing, such as 16 points of padding, and the native host accounts for system bars and cutouts.

Use `.edge_to_edge(true)` on [`Window`](./widgets-overview.md#window), `NavigationStack`, or `TabView` to let that host's content extend under system bars where its parent offers that space. Read `CONTENT_INSETS` to keep particular controls clear of the remaining overlap:

```rust
fn root_view(ctx: &mut SetupContext) {
    let insets = ctx.use_context(&CONTENT_INSETS);

    ctx.child(
        Flex::new(
            FlexProps {
                direction: FlexDirection::Column,
                gap: FlexUnit::Absolute(12),
                ..Default::default()
            }
            .into_signal(),
        )
        .modifier(Modifier::new().paddings(move || {
            let base = EdgeInsets::all(16);
            match insets.as_ref().map(|s| s.read()) {
                Some(insets) => base.plus(&EdgeInsets {
                    top: insets.safe_area.top.max(insets.ime.top),
                    right: insets.safe_area.right.max(insets.ime.right),
                    bottom: insets.safe_area.bottom.max(insets.ime.bottom),
                    left: insets.safe_area.left.max(insets.ime.left),
                }),
                None => base,
            }
        }))
        .with_child(|_| Label::new("Always clear of notches and the keyboard!")),
    );
}
```

`CONTENT_INSETS` is relative to the nearest host's content viewport in logical pixels. Edges already handled by the native hosts are zero. The `safe_area` field reports overlap from system bars, cutouts, or native navigation chrome. The `ime` field reports keyboard overlap, which can change independently. `WINDOW_INSETS` still reports the window-relative values.

---

**Next:** [Text Editing & Forms →](./text-input.md)
