# Testing Components

You don't need an iOS Simulator, Android Emulator, or display server to test your Kale UI components. Kale UI includes a headless **`MockPlatform`** and **`TestHarness`** that run your real reactive graph, effects, navigation, modals, and layout metadata in-memory inside standard `cargo test`.

---

## How Headless Testing Works

```mermaid
flowchart LR
    Comp["Your Component<P: Platform>"] -->|"Production"| Native["AppKit / UIKit / Android / GTK / WinUI"]
    Comp -->|"cargo test"| Mock["MockPlatform + TestHarness\n(in-memory MockView tree)"]
```

Because `MockPlatform` implements `Platform` and all navigation/overlay traits, your real reactive graph — signals, memos, effects, `Show`/`Match`, `TextEditor` filters, `NavStack`, `TabView`, `Sheet`, `Alert`, `ContextMenu`, and `Accessibility` — executes in-memory inside standard `cargo test` with no GUI dependencies.

To mount a component on `MockPlatform`, write it generically over `P: Platform` (see [Components & Composition](../02-reactivity/components-and-composition.md#concrete-vs-platform-generic-components)).

---

## 1. Enable `test-utils`

In your crate's `Cargo.toml`, enable `test-utils` under `[dev-dependencies]`:

```toml
[dev-dependencies]
kale = { version = "...", features = ["test-utils"] }
```

This unlocks `kale::testing::{MockPlatform, TestHarness, ...}`.

---

## 2. Writing a Component Test

```rust
use kale::core::{Component, IntoSignal, SetupContext, Signal};
use kale::widgets::{Button, Flex, FlexProps, Label, Platform};

pub fn counter_view<P: Platform>(ctx: &mut SetupContext) {
    let count = ctx.create_signal(0_i32);
    let label_count = count.clone();

    ctx.child(
        P::Flex::new(FlexProps::default().into_signal())
            .with_child(move |_| {
                P::Label::new(move || format!("Count: {}", label_count.read()))
            })
            .with_child(move |_| {
                P::Button::new("Increment", move || count.update(count.read() + 1))
            }),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use kale::testing::{MockPlatform, TestHarness};

    #[test]
    fn clicking_increment_updates_label() {
        let harness = TestHarness::new(counter_view::<MockPlatform>);

        assert!(harness.has_label("Count: 0"));

        assert!(harness.tap_button("Increment"));
        assert!(harness.has_label("Count: 1"));

        assert!(harness.tap_button("Increment"));
        assert!(harness.has_label("Count: 2"));

        harness.dispose();
    }
}
```

---

## `TestHarness` Capabilities

`TestHarness::new(setup)` sets up a root `ReactiveScope` with default system contexts (`ColorScheme::Light`, `LOCALE = "en-US"`, `LayoutDirection::Ltr`, `AppLifecycle::Active`, `WindowInsets::default()`) and runs the initial tick.

### Querying the Tree
- `harness.find_label_text() -> Vec<String>` — All rendered label strings.
- `harness.has_label("text") -> bool` — Check if any label matches.
- `harness.find_accessibility_label("Save") -> Option<Accessibility>` — Inspect accessibility metadata.
- `harness.root() -> MockView` — Direct access to the full in-memory `MockNode` tree.

### Simulating User Interactions *(automatically ticks)*
- `harness.tap_button("Title") -> bool`
- `harness.tap_pressable("Label text") -> bool`
- `harness.type_text("hello") -> bool`
- `harness.set_toggle(true) -> bool`
- `harness.select_tab(1) -> bool`
- `harness.select_picker(2) -> bool`
- `harness.press_alert_action("Delete") -> bool`
- `harness.dismiss_sheet() -> bool`
- `harness.trigger_menu_item("Duplicate") -> bool`
- `harness.request_window_close() -> bool`

### Simulating OS Context Changes *(automatically ticks)*
- `harness.set_color_scheme(ColorScheme::Dark)`
- `harness.set_locale("ar-SA")`
- `harness.set_layout_direction(LayoutDirection::Rtl)`
- `harness.set_lifecycle(AppLifecycle::Background)`

### Local notifications

`TestHarness::new` leaves `use_notifications(ctx)` empty, as in an embedded host without an app runner. To test an app that binds notifications, install a mock before setup and keep a clone for the test.

```rust
use kale::notifications::{NotificationError, NotificationId};
use kale::testing::{MockNotifications, TestHarness};

let mock = MockNotifications::default();
let harness = TestHarness::with_notifications(mock.clone(), setup_mailbox);
let inbox = NotificationId::new(1);
mock.set_post_result(Err(NotificationError::Unavailable));
// After changing the mailbox signal, tick the effect and its async worker.
harness.tick();
harness.tick();
let attempts = mock.operations();
harness.trigger_notification_tap(inbox);
```

Permission checks and requests default to `Granted`. Posts and withdrawals succeed by default. Use `set_permission`, `set_post_result` and `set_withdraw_result` to configure those outcomes independently. The operation history includes failed attempts in order. Taps enter the app queue and wait for an `on_open` handler.

### Manual Ticks & Teardown
- `harness.tick()` — Advance the reactive tick loop manually (e.g., after mutating a signal directly in a test).
- `harness.dispose()` — Dispose the root scope and verify all `on_cleanup` hooks run cleanly.

---

**Next:** [Part 6: Native Views and Hosts →](../06-native/native-views.md)
