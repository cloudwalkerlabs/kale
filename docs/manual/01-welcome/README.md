# What is Kale UI?

**Kale UI** lets you build a native app in Rust for a single platform or share screens across targets. Each target uses its own native widgets.

| Target | Native Backend |
|---|---|
| **macOS** | AppKit (`NSView`, `NSCollectionView`, `NSTextView`, …) — or GTK 4 with the `gtk` feature |
| **iOS** | UIKit (`UIView`, `UICollectionView`, `UITextView`, …) |
| **Android** | Android View system (`View`, `RecyclerView`, `EditText`, …) via JNI |
| **Linux** | GTK 4 (4.12+) |
| **Windows** | WinUI 3 (Windows App SDK) |

## Design Philosophy

Kale UI is built on three core ideas (see [Architecture Principles](../../architecture-principles.md) for the full design rationale):

1. **Fine-grained reactivity, no Virtual DOM.** Inspired by [SolidJS](https://www.solidjs.com/), a component's setup function runs **once**. Signals wire directly to individual native view properties, so updating a counter updates only that label's text — never diffing a tree of widget descriptions.
2. **Shared behavior.** Use `Flex` for a layout that follows the same rules on each target. When an interaction varies, keep the state and action in the parent component and choose the presentation in a platform module.
3. **Native integration.** The [native view guide](../06-native/native-views.md) explains how to mount an app-supplied view such as `MKMapView`, customize a built-in button, or use `mount_view` to add a Kale UI subtree to an existing iOS, Android, or macOS app.

## What Makes a Kale UI App Look Like?

```rust
use kale::prelude::*;

kale::app!(app);

fn app(ctx: &mut SetupContext) {
    let count = ctx.create_signal(0_i32);

    ctx.child(Window::new(
        "Counter",
        move |ctx: &mut SetupContext| {
            let count_for_label = count.clone();
            let count_for_btn = count.clone();

            ctx.child(
                Flex::new(
                    FlexProps {
                        direction: FlexDirection::Column,
                        gap: FlexUnit::Absolute(12),
                        ..Default::default()
                    }
                    .into_signal(),
                )
                .modifier(Modifier::new().paddings(EdgeInsets::all(24)))
                .with_child(move |_| {
                    Label::new(move || format!("Count: {}", count_for_label.read()))
                })
                .with_child(move |_| {
                    Button::new("Increment", move || {
                        count_for_btn.update(count_for_btn.read() + 1);
                    })
                }),
            );
        },
        360.0,
        200.0,
    ));
}
```

Notice what happens when you click **Increment**:
- `app` does **not** run again.
- `Window`, `Flex`, and `Button` are **not** recreated or diffed.
- Only the `Label`'s text effect re-runs and calls the platform's native text setter.

## How to Read This Manual

- **Start with the mental model:** [Thinking in Fine-Grained Reactivity](./thinking-in-kale.md) explains *why* Kale UI works this way, what it gives you, and what trade-offs it makes.
- **Get hands-on:** [Quick Start](./getting-started.md) walks through `cargo kale` and running your first app.
- **Learn the runtime:** [Part 2: Core Reactivity](../02-reactivity/signals.md) covers signals, memos, effects, control flow, context, and async resources.
- **Build real interfaces:** [Part 3: Building UI](../03-ui/widgets-overview.md) and [Part 4: Navigation & Overlays](../04-navigation/navigation-and-tabs.md) cover widgets, layout, forms, lists, and multi-screen flows.

---

**Next:** [Thinking in Fine-Grained Reactivity →](./thinking-in-kale.md)
