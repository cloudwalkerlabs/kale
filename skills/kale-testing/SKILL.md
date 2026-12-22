---
name: kale-testing
description: Write and debug headless unit and integration tests for Kale UI components using MockPlatform and TestHarness in standard `cargo test` without a display server, simulator, or emulator. Use when testing Kale UI screens, refactoring concrete `kale::prelude` components to be generic over `P: Platform`, enabling `kale`'s `test-utils` feature, or asserting on ticks, interactions, accessibility, canvas commands, and OS context changes. Do not use for non-Kale Rust tests or platform emulator/UI-automation tests.
license: MIT
metadata:
  author: Cloudwalker Labs
  version: "0.7.0"
---

# Testing Kale UI Components Headlessly

Kale UI ships `MockPlatform` and `TestHarness` behind the `test-utils` feature so you can exercise real reactive graphs — signals, memos, effects, `Show`/`Switch`/`Match`, `TextEditor` filters, `NavStack`, `TabView`, `NavigationDrawer`, `Sheet`, `Alert`, `ContextMenu`, `ToastHost`, `Canvas`, `BoxWithBounds`, `Accessibility`, and keyboard shortcuts — directly in `cargo test`.

## 1. Enable `test-utils`

```toml
# Cargo.toml
[dev-dependencies]
kale = { version = "0.7", features = ["test-utils"] }
```

This unlocks `kale::testing::{MockKind, MockNode, MockPlatform, MockView, TestHarness}`.

## 2. Make Components Generic over `P: Platform`

Concrete `kale::prelude::*` widget types (`Label`, `Button`, `Flex`, …) alias `DefaultPlatform`. To mount a component on both `DefaultPlatform` (in production) and `MockPlatform` (in tests), write the screen generically over `P: Platform` (and add composite platform trait bounds only for overlays/navigation you use):

| Concrete (`kale::prelude`) | Generic (`P: Platform`) | Extra bound on `P` (from `kale::widgets`) |
|---|---|---|
| `Label`, `Button`, `Flex`, `Stack`, `TextInput`, `List`, … | `P::Label`, `P::Button`, `P::Flex`, `P::Stack`, `P::TextInput`, `P::List`, … | `P: Platform` |
| `LazyList` | `LazyList<P::List>` | `P: Platform` |
| `BoxWithBounds` | `BoxWithBounds<P::Stack>` | `P: Platform` |
| `NavigationStack<R>` | `NavigationStack<P, R>` | `P: NavigationPlatform` |
| `TabView` | `TabView<P>` | `P: TabPlatform` |
| `NavigationDrawer` | `NavigationDrawer<P>` | `P: DrawerPlatform` |
| `Sheet` | `Sheet<P>` | `P: SheetPlatform` |
| `Alert` | `Alert<P>` | `P: AlertPlatform` |
| `ContextMenu` | `ContextMenu<P>` | `P: ContextMenuPlatform` |
| `ToastHost` | `ToastHost<P>` | `P: ToastPlatform` |

Keep `app!` thin so it delegates to `my_screen::<DefaultPlatform>`, while tests call `my_screen::<MockPlatform>`.

## 3. Standard Test Pattern

```rust
use kale::core::{Component, IntoSignal, SetupContext, Signal};
use kale::widgets::{Button, Flex, FlexDirection, FlexProps, FlexUnit, Label, Platform};

pub fn counter_screen<P: Platform>(ctx: &mut SetupContext) {
    let count = ctx.create_signal(0_i32);
    let label_count = count.clone();

    ctx.child(
        P::Flex::new(
            FlexProps {
                direction: FlexDirection::Column,
                gap: FlexUnit::Absolute(8),
                ..Default::default()
            }
            .into_signal(),
        )
        .with_child(move |_| P::Label::new(move || format!("Count: {}", label_count.read())))
        .with_child(move |_| P::Button::new("Increment", move || count.update(count.read() + 1))),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use kale::testing::{MockPlatform, TestHarness};

    #[test]
    fn increment_updates_label() {
        let harness = TestHarness::new(counter_screen::<MockPlatform>);
        assert!(harness.has_label("Count: 0"));

        assert!(harness.tap_button("Increment"));
        assert!(harness.has_label("Count: 1"));

        harness.dispose();
    }
}
```

## Key Testing Rules

1. **Interactions and OS context setters tick automatically.** After mutating a `StoredSignal` directly from test code (outside a `TestHarness` helper), call `harness.tick()` before asserting.
2. **Always test cleanup with `harness.dispose()`.** Disposal runs `on_cleanup` hooks and drops effects/futures, catching leaked handles or teardown panics.
3. **Avoid importing `kale::prelude::*` in generic modules.** Import reactive types from `kale::core::*` and widget traits/types from `kale::widgets::*` so `P::Label::new(...)` resolves cleanly without colliding with concrete `DefaultPlatform` type aliases.
4. **Testing `Canvas` and `BoxWithBounds`:** Walk `harness.root()` to find the `MockKind::Canvas` or `MockKind::Stack` node, then call `view.draw_canvas(CanvasSize { width, height })` (returns `Vec<DrawCommand>`) or `view.allocate_box(ContentBounds { width, height })` followed by `harness.tick()`.

## Full API Reference

Read [references/test-harness-api.md](./references/test-harness-api.md) for the complete list of `TestHarness` methods, default system contexts, `MockKind` variants, and `MockNode` fields.
