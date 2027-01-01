# GTK Host Demo

Demonstrates embedding a reactive Kale pane inside an existing `gtk4::Application` that owns its own `gtk4::ApplicationWindow`, `gtk4::HeaderBar`, `gtk4::Stack` navigation, native sibling widgets, and GLib main loop.

## Run

On Linux:

```sh
cargo run -p gtk-host-demo
```

On macOS (with GTK 4 installed, e.g. `brew install gtk4`):

```sh
cargo run -p gtk-host-demo --features gtk
```

## Repeatable GTK Check

Run the non-interactive check to verify host switching, GLib main-context reuse, signal updates, native interaction, resizing (`CONTENT_BOUNDS`), unmount/remount callback cleanup, surviving native siblings, and parent-disappears-first teardown:

```sh
# Linux (use xvfb-run if headless)
cargo run -p gtk-host-demo -- --check

# macOS
cargo run -p gtk-host-demo --features gtk -- --check
```
