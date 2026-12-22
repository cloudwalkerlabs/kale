---
name: kale-ui
description: Build, modify, and debug cross-platform native Rust applications with the Kale UI framework (macOS AppKit, iOS UIKit, Android View system, Linux GTK 4, Windows WinUI 3). Use when working with `kale`, `kale::prelude::*`, `SetupContext`, `StoredSignal`, `ReadStoredSignal`, `Show`/`Switch`/`Match`, `Flex`, `Stack`, `LazyList`, `TextEditor`, `NavigationStack`, `TabView`, `NavigationDrawer`, `ThemeProvider`, `kale::app!`, `kale-resources`, or `cargo kale`. Do not use for other Rust GUI frameworks (iced, egui, Dioxus, Slint, Leptos, Tauri) or non-Kale projects.
license: MIT
metadata:
  author: Cloudwalker Labs
  version: "0.7.0"
---

# Kale UI

Kale UI is a Rust framework for building native apps on macOS (AppKit), iOS (UIKit), Android (View system), Linux (GTK 4), and Windows (WinUI 3). It pairs **SolidJS-style fine-grained reactivity** with **direct native views** — there is no Virtual DOM, no shadow layout tree, and no custom pixel renderer.

## Mental Model & Non-Negotiable Rules

> **Components run once to build a reactive graph. Signals — not components — re-run when state changes.**

Follow these six rules to avoid the most common bugs:

1. **Keep `.read()` inside reactive closures, never bare in setup.**
   - Wrong: `let t = format!("Count: {}", count.read()); Label::new(t)` (frozen forever).
   - Right: `Label::new(move || format!("Count: {}", count.read()))`.
2. **Use `Show`, `Switch`, or `Match` — never plain `if`/`match` — for dynamic UI branches.**
   - Plain `if` runs once at setup time. Use `Match` + `kale::core::extract!` for enums with payloads so payload updates do not rebuild native views.
3. **Clone signal handles freely.**
   - `StoredSignal<T>` and `ReadStoredSignal<T>` are cheap `Rc`-backed handles. Cloning before moving into closures is idiomatic.
4. **In `List` / `LazyList`: store `Rc<[T]>` (not `Vec<T>`), read `item.read()` reactively, and keep item state out of row-local signals.**
   - Native lists recycle rows by updating the row's `ReadStoredSignal<I>`. Eager `.read()` freezes the first item; row-local signals leak across recycled items.
5. **Never read or update a signal inside its own `.update_with(|v| ...)` closure.**
   - `StoredSignal` uses `RefCell<T>` internally; overlapping borrows panic. Mutate `v` directly and return `true` if subscribers should be notified.
6. **Split `state` and `view` for mobile apps.**
   - Use `kale::app!(state = setup_state, view = setup_view)` so long-lived signals and contexts survive Android `Activity` recreation and iOS scene reconnection. Never create native views inside `setup_state`.

## Minimal App Skeleton

Every Kale UI app is a library crate (`crate-type = ["rlib", "cdylib", "staticlib"]`) with a tiny `src/main.rs` desktop entry point (`fn main() { my_app::run(); }`).

```toml
# Cargo.toml
[lib]
crate-type = ["rlib", "cdylib", "staticlib"]

[dependencies]
kale = { version = "0.7", features = ["tokio"] } # omit `tokio` if unused

[dev-dependencies]
kale = { version = "0.7", features = ["test-utils"] }
```

```rust
// src/lib.rs
use kale::prelude::*;

kale::app!(app);

fn app(ctx: &mut SetupContext) {
    let count = ctx.create_signal(0_i32);

    ctx.child(Window::new(
        "Counter",
        move |ctx: &mut SetupContext| {
            let label_count = count.clone();
            let btn_count = count.clone();

            ctx.child(
                Flex::new(
                    FlexProps {
                        direction: FlexDirection::Column,
                        gap: FlexUnit::Absolute(12),
                        align_items: AlignItems::Center,
                        ..Default::default()
                    }
                    .into_signal(),
                )
                .modifier(Modifier::new().paddings(EdgeInsets::all(24)))
                .with_child(move |_| {
                    Label::new(move || format!("Count: {}", label_count.read()))
                        .font_size(24.0)
                        .font_weight(FontWeight::Bold.into_signal())
                })
                .with_child(move |_| {
                    Button::new("+1", move || btn_count.update(btn_count.read() + 1))
                        .role(ButtonRole::Primary)
                }),
            );
        },
        360.0,
        220.0,
    ));
}
```

### Everyday CLI Workflow

```bash
cargo kale doctor                   # check Rust targets, Android SDK/NDK, xcodegen, GTK 4
cargo kale new my-app               # scaffold Cargo.toml, src/lib.rs, src/main.rs
cargo kale run                      # run on current desktop (AppKit / GTK / WinUI)
cargo kale run --target android     # build & run on Android device/emulator
cargo kale run --target ios         # build & run on iOS Simulator (macOS)
cargo kale build --target android --release
```

## Quick API Orientation

- **Single import for app code:** `use kale::prelude::*;` brings in the reactive runtime, `DefaultPlatform` concrete widgets, layout/modifier types, context keys, and anonymous widget traits.
- **Signals vs. `.into_signal()`:** Primitives (`i32`, `f64`, `usize`, `bool`, …), `String`, `&'static str`, `EdgeInsets`, `Alignment`, `Accessibility`, and `VectorAsset` implement `Signal` directly. Structs/enums like `FlexProps`, `Color`, `FontWeight`, `TextAlignment`, `SurfaceStyle`, `ContentFit`, and `Range<usize>` wrap via `.into_signal()`.
- **Containers:** `Window`, `Flex` (Taffy Flexbox, `.with_child(|scope| ...)`), `Stack` (layered overlay, `.child(...)`), `BoxWithBounds` (container-width breakpoints), `ScrollView` (small/medium content; use `LazyList` for >30 items).
- **Controls:** `Label` (and `Label::rich`), `Button`, `Pressable`, `Image` (`ImageCodec`, `Image::vector`), `Toggle`, `Slider`, `Picker`, `ProgressIndicator`, `Divider`, `Canvas`, `TextInput`, `SecureInput`.
- **Navigation & Overlays:** `NavigationStack` + `NavStack<R>`, `TabView`, `NavigationDrawer`, `Sheet`, `Alert`, `ContextMenu`, `ToastHost` + `provide_toast` / `use_toast`.
- **Styling & Theming:** `Modifier` + `CommonModifiers` for layout/accessibility; `.surface_style(...)` on `Flex`/`Stack` for backgrounds, corner radius, borders, opacity; semantic `Color` variants (`Color::Label`, `Color::Background`, `Color::SecondaryBackground`, `Color::Accent`, `Color::Separator`, …) + `ThemeProvider` / `use_theme(ctx)`.
- **Component Signatures:**
  - Pure UI builder: `fn badge(text: impl Signal<Value = String> + 'static) -> impl Component`
  - Stateful component: `fn panel(ctx: &mut SetupContext)` or return `move |ctx: &mut SetupContext| { ... }`
  - Platform-generic (for libraries & headless testing): `fn screen<P: Platform>(ctx: &mut SetupContext)` using `P::Flex`, `P::Label`, etc. (see the `kale-testing` skill if installed).

## Reference Routing

Read the specific reference file below only when your task needs its details:

| Topic | Read |
|---|---|
| Signals, memos, effects, cleanup, tick batching, `Show`/`Switch`/`Match`+`extract!`, `ContextKey` & built-in contexts, `create_resource` / `create_stream` / Tokio | [references/reactivity.md](./references/reactivity.md) |
| Widgets, `RichText`, `Canvas`, `Flex`/`Stack`/`BoxWithBounds`/`ScrollView`, `Modifier`, `SurfaceStyle`, `Color`, `ThemeProvider`, `CONTENT_INSETS`, `Accessibility`, RTL, keyboard shortcuts | [references/widgets-and-layout.md](./references/widgets-and-layout.md) |
| `List`, `ListComparator`, `LazyList`, `ListState`, `TextEditor` (filtering, selection, IME), `TextInput`, `SecureInput`, `FocusHandle` | [references/lists-and-forms.md](./references/lists-and-forms.md) |
| `NavigationStack`/`NavStack`/`NavRouteOptions`, `TabView`, `NavigationDrawer`, adaptive shells (`CONTENT_BOUNDS`), `Sheet`, `Alert`, `ContextMenu`, `ToastHost` | [references/navigation-and-overlays.md](./references/navigation-and-overlays.md) |
| `app!(state = ..., view = ...)`, `APP_LIFECYCLE`, `cargo kale` commands, `[package.metadata.kale]`, `kale-resources` (binary assets, `.ftl` translations, `.svg` `VectorAsset`s) | [references/app-lifecycle-and-resources.md](./references/app-lifecycle-and-resources.md) |
| Diagnosing bugs (non-updating UI, list recycling glitches, `RefCell` borrow panics, tick timing, Android rotation state loss, Tokio reactor errors) | [references/pitfalls.md](./references/pitfalls.md) |

## Companion Skills

- For headless unit testing with `MockPlatform`, `TestHarness`, and writing `<P: Platform>` components, use the **`kale-testing`** skill.
- For wrapping custom native views (`NativeView`, `Prop`), embedding Kale UI in native apps (`mount_view`), native component crates (`[package.metadata.kale.component]`), or ejecting Android/iOS projects, use the **`kale-native-interop`** skill.
