# Mail Demo — Portable Screen with Incremental AppKit & Android Adaptations

This workspace example answers the question posed in [#169](https://github.com/cloudwalkerlabs/kale/issues/169):

> After shipping a portable screen with `kale::prelude::*`, how much code does a developer have to change to adopt native platform features on AppKit and Android without duplicating app state, actions, or views?

## Architecture

- **`src/state.rs`** — Durable mail state (`MailState`: messages, active folder, selected message ID, reader open flag, archive counter, status text, and `ListState`) owned above the UI. Zero platform imports.
- **`src/views.rs`** — Shared message list (`list_pane` / `message_list`), message reader (`reader_pane`), and Archive action (`archive_button`), built exclusively with `kale::prelude::*`.
- **`src/portable.rs`** — Portable host built with `kale::prelude::*` (`CONTENT_BOUNDS` switching between side-by-side `Flex` panes on wide viewports and `NavigationStack` on compact viewports). Runs on all five targets (AppKit, UIKit, Android, GTK 4, WinUI 3).
- **`src/host/mod.rs`** — The target-selection boundary. `select` chooses a screen and its label for each window. `customize_archive_button` and `reader_toolbar_extra` adapt the controls.
- **`src/host/appkit.rs`** — AppKit adaptation:
  - Hosts `views::list_pane` and `views::reader_pane` inside a native macOS `NSSplitView` using [`native_view`](../../docs/manual/06-native/native-views.md) (#166) and `mount_pane`.
  - Drag the divider to hide previews below 320 points in the sidebar or simplify the reader below 440 points. Each pane reads its own `CONTENT_BOUNDS`. The list and reader stay mounted.
  - Replaces the sidebar folder switcher with a native `NSSegmentedControl` wired via `appkit::button::on_action` and a reactive `kale::Prop` (#166).
  - Customizes the shared `Archive` `Button` through its typed `NSButton` handle (#170): binds a reactive `⌘E` key equivalent via `Button::bind` and attaches a component-scoped `NSNotificationCenter` observer via `Button::on_setup` + `ctx.on_cleanup`.
- **`src/host/android.rs`** — Android adaptation:
  - Hosts `views::list_pane` and `views::reader_pane` in a native `android.widget.FrameLayout` + `android.widget.Toolbar` navigation flow using `kale::platform::android::native_view` (#166) and `mount_pane`.
  - The reader's bounds start below the native toolbar. Rotate the device to see its compact and wide layouts. The window reserves the system bars and the pane reports only the remaining overlap.
  - Uses `kale::platform::android::register_scoped_back_handler` (#167) so pressing Android Back while reading a message returns to the list while preserving `state.selected_id`, and pressing Back on the list falls through to Android's native `OnBackPressedDispatcher`.

## Running and Comparing Variants

### macOS (AppKit)
```sh
# Adapted AppKit host (NSSplitView + NSSegmentedControl + customized NSButton)
cargo run -p mail-demo

# Portable host on macOS (same binary, runtime comparison)
cargo run -p mail-demo -- --portable
# or compile out platform hosts completely:
cargo run -p mail-demo --features portable

# Automated headless AppKit verification (split view, signals, interactions, cleanup)
cargo run -p mail-demo -- --check
```

### GTK 4 (macOS / Linux)
```sh
# Uses the shared portable host unchanged
cargo run -p mail-demo --features gtk
```

### iOS Simulator (UIKit)
```sh
# Uses the shared portable host unchanged (UINavigationController)
cargo run -p cargo-kale -- kale run --target ios -p mail-demo
```

### Android
```sh
# Adapted Android host (native FrameLayout + Toolbar + #167 Back handler)
cargo run -p cargo-kale -- kale run --target android -p mail-demo

# Portable host on Android (same APK, runtime comparison)
adb shell am start -S \
  -n io.cloudwalkerlabs.kale.maildemo/io.cloudwalkerlabs.kale.KaleActivity \
  --ez portable true

# Or compile the portable-only variant:
cargo check --target aarch64-linux-android -p mail-demo --features portable
```

### Windows (WinUI 3)
```sh
# Uses the shared portable host unchanged
cargo run -p mail-demo
```

## Cost of Each Adaptation (Before & After)

The first three commits show the original adaptation steps. Later fixes handle portable Back navigation and choose the Android host per activity.

| Step | Commit | Shared core touched (`state.rs`, `views.rs`, `portable.rs`) | Host boundary & manifest diff | Platform module added |
| --- | --- | --- | --- | --- |
| 1. Portable baseline | `fb49da3` | Initial implementation | `Cargo.toml`, `src/host/mod.rs`, `src/lib.rs`, `src/main.rs` | None |
| 2. AppKit adaptation | `3bd37c9` | **0 lines** | `Cargo.toml` (+24 macOS deps), `src/host/mod.rs` (+26 / -5), `src/main.rs` (+5 for `--check`) | `src/host/appkit.rs` (270 lines host/controls + 171 lines `--check`) |
| 3. Android adaptation | `3277cbf` | **0 lines** | `Cargo.toml` (+3 for `jni`), `src/host/mod.rs` (+11) | `src/host/android.rs` (288 lines) |

### Before & After at the Boundary (`src/host/mod.rs`)

Before (portable baseline):
```rust
pub fn root_screen(ctx: &mut SetupContext, state: MailState) {
    portable::portable_screen(ctx, state);
}

pub fn customize_archive_button(button: Button, _state: &MailState) -> Button {
    button
}
```

After (adding AppKit and Android):
```rust
#[cfg(all(target_os = "android", not(feature = "portable")))]
pub mod android;
#[cfg(all(target_os = "macos", not(feature = "gtk"), not(feature = "portable")))]
pub mod appkit;

pub fn root_screen(ctx: &mut SetupContext, state: MailState) {
    #[cfg(all(target_os = "macos", not(feature = "gtk"), not(feature = "portable")))]
    if !crate::use_portable_host() {
        appkit::root_screen(ctx, state);
        return;
    }
    #[cfg(all(target_os = "android", not(feature = "portable")))]
    if !crate::use_portable_host() {
        android::root_screen(ctx, state);
        return;
    }
    portable::portable_screen(ctx, state);
}

pub fn customize_archive_button(button: Button, state: &MailState) -> Button {
    #[cfg(all(target_os = "macos", not(feature = "gtk"), not(feature = "portable")))]
    if !crate::use_portable_host() {
        return appkit::customize_archive_button(button, state);
    }
    let _ = state;
    button
}
```

Neither `state.rs`, `views.rs`, nor `portable.rs` needed any edits when adding AppKit or Android. GTK 4, UIKit, and WinUI 3 continue using `portable::portable_screen` unchanged.

## Validation Results

- **Shared state & portable unit tests:** `cargo test -p mail-demo` passes (selection, read state, archive/restore, selection preservation on `close_reader`).
- **AppKit adapted (`--check` + live window):** `cargo run -p mail-demo -- --check` verified:
  - Live `NSSplitView` mounts both shared `list_pane` and `reader_pane` at full height (`620pt`).
  - Signal updates reach native controls (`shortcut_enabled` toggles `NSButton::keyEquivalent`, `switch_folder` updates `NSSegmentedControl::selectedSegment` and `NSButton::title`).
  - Native interactions update shared state (`NSSegmentedControl` switches folders; `NSButton::performClick` archives message 1 and updates both controls).
  - Unmounting through `Show` removes `NSSplitView`, clears `target`/`action` on both controls, and removes the `NSNotificationCenter` observer; remounting preserves state with a single live handler.
- **Android adapted (real SM-A325F / Android 13 device):**
  - Tapped message 2 (`Tomasz Nowak` / `Android Back navigation checklist`) → native `android.widget.Toolbar` rendered `"Android Back navigation checklist"` above the shared `reader_pane`.
  - Pressed Android system Back (`KEYCODE_BACK`) → `#167` `register_scoped_back_handler` consumed Back, disposed the reader `HostedView`, returned to the Inbox list, and preserved `selected="true"` on `Tomasz Nowak` (`Inbox · 1 unread`).
  - Pressed Back again on the Inbox list → handler returned `false`, falling through to Android's native `OnBackPressedDispatcher`.
  - Tapped `Archive` inside the Android reader → updated shared `MailState`, advanced selection to `Q3 release train readiness`, and reactively updated the native `Toolbar` title.
  - Launched with `--ez portable true` → rendered the portable `NavigationStack` host on the same APK.
- **Remaining targets:**
  - **GTK 4:** Built and ran live (`cargo run -p mail-demo --features gtk`) using the shared portable host.
  - **iOS (UIKit):** Built and ran live on iPhone 17 Pro Simulator (`cargo kale run --target ios -p mail-demo`) using the shared portable host.
  - **WinUI 3:** Validated in Windows CI (`cargo check -p mail-demo`).

## Friction Found (Tracked on #164)

1. **Mounting Kale subtrees inside a custom `native_view` container:** The [native pane helpers](../../docs/manual/06-native/native-views.md#hosting-a-pane-inside-a-kale-app) use the existing scope and provide pane geometry. The container still owns placement and must retain each handle until removal.
2. **Android native listener callbacks (`OnClickListener`):** AppKit exposes `kale::platform::appkit::button::on_action(ctx, &control, closure)` for any `NSControl` (which let `NSSegmentedControl` connect to Rust in 5 lines with automatic cleanup). Android's `callback::new_callback` (`NativeCallback`) is currently `pub(crate)`, so an app constructing an `android.widget.Toolbar` via `native_view` cannot attach a Rust navigation click listener without writing Java glue. Exposing a component-scoped callback trampoline on `kale::platform::android` would bring Android to parity with AppKit.
