<p align="center">
  <img src="branding/icon.svg" alt="" width="88" height="88">
</p>
<h1 align="center">Kale UI</h1>

Kale UI is a Rust framework for building native apps on macOS, Windows,
Linux, iOS, and Android. You write the UI and app logic in Rust. Each
platform supplies its own widgets.

Build for one platform or share screens across several. You can keep the
same app state and actions while choosing a different native control or
screen host for each target. The [native view guide](docs/manual/06-native/native-views.md)
shows how to mount your own control, customize a Kale button, or embed
Kale UI in an existing AppKit, UIKit, or Android app.

[Quick start](docs/manual/01-welcome/getting-started.md) ·
[Manual](docs/manual/README.md) ·
[Examples](examples)

## The same app on five platforms

The Settings screen from [`widgets-demo`](examples/widgets-demo).
Select a screenshot to see it at full size.

<p align="center">
  <a href="website/screenshots/kale-macos.webp"><img src="website/screenshots/kale-macos.webp" alt="Settings on macOS" width="23%"></a>
  <a href="website/screenshots/kale-windows.webp"><img src="website/screenshots/kale-windows.webp" alt="Settings on Windows" width="19%"></a>
  <a href="website/screenshots/kale-linux.webp"><img src="website/screenshots/kale-linux.webp" alt="Settings on Linux" width="19%"></a>
  <a href="website/screenshots/kale-ios.webp"><img src="website/screenshots/kale-ios.webp" alt="Settings on iOS" width="15%"></a>
  <a href="website/screenshots/kale-android.webp"><img src="website/screenshots/kale-android.webp" alt="Settings on Android" width="15%"></a>
</p>

## A counter

The button updates a signal. Kale UI updates the label that reads it.

```rust
use kale::prelude::*;

kale::app!(app);

fn app(ctx: &mut SetupContext) {
    ctx.child(Window::new("Counter", counter, 320.0, 180.0));
}

fn counter(ctx: &mut SetupContext) {
    let count = ctx.create_signal(0);
    let label_count = count.clone();
    let layout = FlexProps {
        direction: FlexDirection::Column,
        gap: FlexUnit::Absolute(8),
        ..Default::default()
    };

    ctx.child(
        Flex::new(layout.into_signal())
            .modifier(Modifier::new().paddings(EdgeInsets::all(16)))
            .with_child(|_| Label::new(move || format!("Count: {}", label_count.read())))
            .with_child(|_| Button::new("+1", move || count.update(count.read() + 1))),
    );
}
```

## Try it

From a checkout of this repository, run the demo on your desktop.

```sh
cargo install --path cargo-kale
cargo kale doctor
cargo kale run -p widgets-demo
```

To run the counter, follow the [quick start](docs/manual/01-welcome/getting-started.md)
and paste the example into your new app's `src/lib.rs`.

[MIT license](LICENSE)
