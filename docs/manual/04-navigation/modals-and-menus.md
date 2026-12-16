# Sheets, Alerts & Context Menus

Modal overlays and contextual actions in Reactive are declarative components driven by `StoredSignal<bool>` (or attached directly to a child widget for `ContextMenu`).

---

## `Sheet`

A `Sheet` presents modal content when its `open: StoredSignal<bool>` becomes `true`. When the user dismisses the sheet natively (e.g., swiping down on iOS or pressing Back on Android), Reactive sets `open` back to `false` automatically.

```rust
fn settings_trigger(ctx: &mut SetupContext) {
    let sheet_open = ctx.create_signal(false);
    let open_for_btn = sheet_open.clone();
    let open_for_close = sheet_open.clone();

    ctx.child(
        Flex::new(FlexProps::default().into_signal())
            .with_child(move |_| {
                Button::new("Open Sheet", move || open_for_btn.update_if_changes(true))
            })
            .with_child(move |_| {
                Sheet::new(sheet_open, move |_ctx| {
                    let close = open_for_close.clone();
                    Flex::new(
                        FlexProps {
                            direction: FlexDirection::Column,
                            gap: FlexUnit::Absolute(12),
                            ..Default::default()
                        }
                        .into_signal(),
                    )
                    .modifier(Modifier::new().paddings(EdgeInsets::all(20)))
                    .with_child(|_| Label::new("Modal Sheet").font_size(20.0))
                    .with_child(move |_| {
                        Button::new("Done", move || close.update_if_changes(false))
                            .role(ButtonRole::Primary)
                    })
                })
            }),
    );
}
```

> **Note:** The `Sheet` content closure runs each time `open` transitions to `true`, and its component scope is disposed when the sheet closes.

### Presentation options & sizing

`Sheet` supports optional presentation modifiers for bottom-sheet hosts (such as Android Material `BottomSheetDialog`):

- `.peek_height(height)` — sets a collapsed peek height in logical pixels and enables the collapsed detent. When omitted, the sheet opens fully expanded to its natural (or viewport-capped) height and skips the collapsed state when dragged.
- `.start_expanded(bool)` — overrides whether a draggable sheet with a `peek_height` opens expanded (`true`) or collapsed (`false`). Ignored when `.draggable(false)` is set.
- `.draggable(bool)` — controls whether the user can drag the sheet to expand or dismiss it (default `true`). When `false`, the sheet always opens expanded (overriding `.start_expanded(false)`) so content below the peek height stays reachable.

Scrollable sheet bodies (such as a `ScrollView` using flex grow inside a column `Flex`) measure naturally against the available viewport height and scroll when content exceeds the viewport or when the soft keyboard (IME) is open—no hardcoded sheet height is required.

On Android, `Sheet` presents inside a Material `BottomSheetDialog` whenever `com.google.android.material:material` is on the classpath (included automatically by `io.cloudwalkerlabs.reactive.android.application` / `standalone-host`) and falls back to a platform `Dialog` with the same viewport-sizing, IME-avoidance, and focus-restoration behavior in minimal embedding hosts. Dismissal via Back, scrim tap, drag, or setting `open` to `false` updates `open` once and restores focus to the previously focused view. See [Upgrading an ejected native project](../../native-project-upgrades.md#material-components-and-bottom-sheets) for adding Material to a custom host.

---

## `Alert`

`Alert` presents a native confirmation or information dialog when `open: StoredSignal<bool>` is `true`:

```rust
let confirm_delete = ctx.create_signal(false);
let trigger = confirm_delete.clone();

ctx.child(
    Flex::new(FlexProps::default().into_signal())
        .with_child(move |_| {
            Button::new("Delete Account", move || trigger.update_if_changes(true))
                .role(ButtonRole::Destructive)
        })
        .with_child(move |_| {
            Alert::new(
                confirm_delete,
                "Delete Account?",
                "This action cannot be undone.",
            )
            .action("Cancel", AlertActionRole::Cancel, || {})
            .action("Delete", AlertActionRole::Destructive, || {
                println!("Account deleted");
            })
        }),
);
```

- `title` and `message` accept any `Signal<Value = String>`.
- `AlertActionRole`: `Default`, `Cancel`, or `Destructive` (styled according to each OS's conventions).
- If you add no `.action(...)` calls, `Alert` automatically provides a default `"OK"` button.
- Pressing any action automatically resets `open` to `false`.

---

## `ContextMenu`

`ContextMenu` attaches a native right-click (desktop) or long-press (mobile) menu to any child component:

```rust
ContextMenu::new(
    Label::new("Right-click or long-press me")
        .modifier(Modifier::new().paddings(EdgeInsets::all(12))),
)
.item("Duplicate", || println!("Duplicated"))
.item("Share…", || println!("Sharing"))
.item_with_role("Delete", MenuItemRole::Destructive, || {
    println!("Deleted");
})
```

- `MenuItemRole::Default` or `MenuItemRole::Destructive`.
- `ContextMenu` implements `WithModifier`, so it participates naturally in `Flex` and `Stack` layouts.

---

**See Also:** [NavigationStack, TabView & NavigationDrawer](./navigation-and-tabs.md#navigationdrawer) for leading-edge navigation drawers and adaptive sidebar recipes, [Navigation & Modals Backend Matrix](../../navigation-and-modals.md#shipped-five-backend-control-matrix) for exact per-platform host mappings, and [`examples/navigation-demo`](../../../examples/navigation-demo/src/lib.rs) for a complete runnable demo of `Sheet`, `Alert`, and `ContextMenu`.

**Next:** [Part 5: App Lifecycle & State Survival →](../05-app/app-lifecycle.md)
