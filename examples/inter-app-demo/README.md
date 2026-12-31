# Inter-App Interaction Demo

Demonstrates Kale's inter-app capabilities (`use_external_apps`), live reactive configuration signals, Apple native subject-aware mail sharing (`kale::platform::{appkit,uikit}::share_with_subject`), and the Android `ActivityResult` escape hatch (`kale::platform::android::use_activity_result`).

## Run

```bash
# macOS (AppKit)
cargo run -p inter-app-demo

# macOS / Linux (GTK 4)
cargo run -p inter-app-demo --features gtk

# iOS Simulator
cargo kale run --target ios -p inter-app-demo

# Android
cargo kale run --target android -p inter-app-demo
```

## Triggering Inbound URL Activations

- **GTK 4 (Linux/macOS):** `cargo run -p inter-app-demo --features gtk -- "kale-demo://open/hello"`
- **iOS Simulator:** Register `kale-demo` in the host’s `CFBundleURLTypes` before installing the app, then run `xcrun simctl openurl booted "kale-demo://open/hello"`
- **Android:** `adb shell am start -a android.intent.action.VIEW -d "kale-demo://open/hello" io.cloudwalkerlabs.kale.interappdemo/io.cloudwalkerlabs.kale.KaleActivity`
