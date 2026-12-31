# Inter-App Interaction and Reactive Configuration

Architecture decision and implementation notes for [#159](https://github.com/cloudwalkerlabs/kale/issues/159).

## Decisions

1. **Do not model Android `startActivityForResult` as a cross-platform primitive.**
   Android uses `Intent` + `ActivityResultRegistry` as a single mechanism for almost every inter-app flow. iOS, macOS, Linux, and Windows have no general-purpose "launch an arbitrary third-party app UI and receive a typed result bundle back" API. Forcing an `Intent`-shaped abstraction into shared code would leak Android details onto every other backend while hiding idiomatic platform behavior.
2. **Split inter-app interaction into shared semantic services + native escape hatches.**
   - **Shared cross-platform service (`use_external_apps`):**
     - **One-way handoff (`open_url`)** — opens external URLs (`https:`, `mailto:`, `tel:`, custom schemes) in the platform handler.
     - **OS Share Sheet (`share`)** — presents the native share UI for text/URLs where the platform provides one.
     - **Inbound activation (`on_activation`)** — delivers incoming external launches (`ActivationEvent::OpenUrl`) through a process-local FIFO queue drained on the UI thread tick, mirroring [local notifications](./platform-notifications.md).
     - **OS File Picker (`use_file_picker`)** — continues as the dedicated document-picking capability.
   - **Platform escape hatch (`kale::platform::android::activity_result`):**
     - Exposes `use_activity_result(ctx)` for launching any Android `Intent` (via a typed `IntentSpec` builder or raw `JavaObject`) for an `ActivityResult`, plus `launch_intent(ctx)` and `finish_with_result(ctx, ...)` so a Kale app can also act as the target of another app's `startActivityForResult`.
3. **Process-death recovery is explicitly out of scope.**
   Like [local notifications](./platform-notifications.md), in-flight inter-app requests and inbound activation queues are process-local. Dropping process-death persistence avoids forcing stable string keys and `savedInstanceState` state machines onto every call site, keeping every outbound call a direct one-shot request.
4. **Keep configuration signals live across platforms.**
   Window content reads the same reactive contexts on every backend. Android also declares which configuration changes its activity handles in place.
   Destroying and rebuilding `KaleActivity` on rotation, dark mode toggles, or locale/RTL switches exists for static XML layout re-inflation and does not fit Kale's reactive model. Instead, `KaleActivity` declares runtime `configChanges` and forwards configuration updates into Kale's reactive context signals (`COLOR_SCHEME`, `LOCALE`, `LAYOUT_DIRECTION`, alongside `CONTENT_BOUNDS` and `CONTENT_INSETS`). Keeping `KaleActivity` alive also means in-flight `ActivityResultRegistry` calls stay attached to the live host automatically.

*(Note: `density` and `fontScale` remain outside `android:configChanges` for now so cached `dp`/`sp` pixel metrics in `Flex` and `TextView` re-resolve cleanly until scale factors are tracked reactively.)*

## Platform Matrix

| Capability | Android | iOS (UIKit) | macOS (AppKit) | Linux (GTK 4) | Windows (WinUI 3) |
|---|---|---|---|---|---|
| `open_url` | `Intent.ACTION_VIEW` via `KaleActivity` | `UIApplication::openURL` | `NSWorkspace::openURL` | `gtk4::UriLauncher` (`xdg-desktop-portal` / `gio`) | `Windows::System::Launcher::LaunchUriAsync` |
| `share` | `Intent.ACTION_SEND` + `Intent.createChooser` | `UIActivityViewController` (with iPad popover anchor) | `NSSharingServicePicker` anchored to the active `NSWindow` | `InterAppError::Unsupported` (no universal desktop share sheet) | WinRT `DataTransferManager` (`IDataTransferManagerInterop::ShowShareUIForWindow`) |
| `on_activation` (`OpenUrl`) | `KaleActivity.getIntent()` + `onNewIntent` (consumed once, skips history & notification intents) | `KaleSceneDelegate` `UISceneConnectionOptions.URLContexts` + `scene:openURLContexts:` / `continueUserActivity:` | `NSApplicationDelegate` `application:openURLs:` | `gio::Application` (`HANDLES_OPEN`) `connect_open` | `AppInstance::GetActivatedEventArgs()` (`ExtendedActivationKind::Protocol`) + CLI URI fallback |
| Native escape hatch | `kale::platform::android::use_activity_result`, `IntentSpec`, `launch_intent`, `finish_with_result` | `kale::platform::uikit::{SubjectShareActivity, share_with_subject}`, `WINDOW_SCENE` / presenting `UIViewController` | `kale::platform::appkit::{SubjectShareActivity, can_share_with_subject, share_with_subject}`, `NSWindow` / `NSWorkspace` | `gtk4::Window` / `gio::Application` / `gio::DBusConnection` | `HWND` / `Launcher::LaunchUriForResultsAsync` |

## Rust API Surface

### Shared Cross-Platform Service (`kale::inter_app` / `kale::prelude`)

```rust
let apps = use_external_apps(ctx).expect("native app runner");

// One-way handoff
let opened: bool = apps.open_url("https://github.com/cloudwalkerlabs/kale").await?;

// Native share sheet
let outcome: ShareOutcome = apps
    .share(
        ShareContent::text("Check out Kale UI")
            .with_url("https://github.com/cloudwalkerlabs/kale")
            .with_title("Kale UI"),
    )
    .await?;

// Inbound URL launches (cold start and warm start, FIFO on UI thread tick)
apps.on_activation(ctx, move |event| match event {
    ActivationEvent::OpenUrl(url) => { /* route deep link / callback URL */ }
    _ => {}
})?;
```

`ShareOutcome` distinguishes `Completed`, `Cancelled`, and `Dispatched` (for backends like Android `ACTION_SEND` chooser, macOS `NSSharingServicePicker`, or WinUI `ShowShareUIForWindow` where the OS presents the sheet without reporting whether the target app finished sending).

`ShareContent::with_title` remains an optional hint on `ExternalApps::share`: Android forwards it as chooser title and `Intent.EXTRA_SUBJECT`, WinUI sets the share title, and AppKit and UIKit ignore it on the general share sheet because non-mail targets do not consume a subject.

### Apple Subject-Aware Mail Sharing (`kale::platform::appkit`, `kale::platform::uikit`)

When an app composes a mail draft with a required subject on Apple targets, use the backend-specific `share_with_subject` path with the same `ShareContent` payload (both `text` and `url` are preserved as distinct Cocoa/UIKit items; any optional `ShareContent::title` hint is ignored in favor of the explicit `subject`):

| Backend | Supported mail activity | Native subject mechanism | Unsupported targets & unavailable behavior |
|---|---|---|---|
| macOS (AppKit) | `SubjectShareActivity::ComposeEmail` (`NSSharingServiceNameComposeEmail`) | `NSSharingService::setSubject` before `performWithItems:` | Other AppKit services (Messages, AirDrop, Notes, Reading List, CloudSharing, `NSSharingServicePicker` extensions) do not guarantee subject delivery and are excluded. `can_share_with_subject` checks availability; `share_with_subject` returns `InterAppError::Unavailable` when the service is absent or `canPerformWithItems:` is `false`, `ShareOutcome::Completed` on `didShareItems:`, and `ShareOutcome::Cancelled` on `NSUserCancelledError`. |
| iOS (UIKit) | `SubjectShareActivity::Mail` (`UIActivityTypeMail`) | `UIActivityItemSource::activityViewController:subjectForActivityType:` inside `UIActivityViewController` | Built-in non-mail `UIActivityType` values are excluded via `excludedActivityTypes`. Third-party share extensions cannot be pre-excluded by `UIActivityViewController`, receive an empty subject, and return `InterAppError::Unsupported` if completed. On simulators or devices without Apple Mail configured, `UIActivityViewController` omits `UIActivityTypeMail` (UIKit exposes no pre-presentation availability check for `UIActivityTypeMail`), so dismissing the sheet returns `ShareOutcome::Cancelled`. Missing presenter or off-main-thread returns `InterAppError::Unavailable`. |

```rust
// macOS (AppKit)
#[cfg(all(target_os = "macos", not(feature = "gtk")))]
{
    use kale::platform::appkit::{
        SubjectShareActivity, can_share_with_subject, share_with_subject,
    };

    let draft = ShareContent::text("Draft body").with_url("https://kale.rs");
    if can_share_with_subject(SubjectShareActivity::ComposeEmail, &draft)? {
        let outcome =
            share_with_subject(SubjectShareActivity::ComposeEmail, "Quarterly Update", draft)
                .await?;
        // Completed or Cancelled
    }
}

// iOS (UIKit)
#[cfg(target_os = "ios")]
{
    use kale::platform::uikit::{SubjectShareActivity, share_with_subject};

    let draft = ShareContent::text("Draft body").with_url("https://kale.rs");
    let outcome =
        share_with_subject(SubjectShareActivity::Mail, "Quarterly Update", draft).await?;
    // Completed, Cancelled, or Err(InterAppError::Unsupported / Unavailable)
}
```

### Android Escape Hatch (`kale::platform::android`)

```rust
use kale::platform::android::{IntentSpec, use_activity_result};

let launcher = use_activity_result(ctx);
let intent = IntentSpec::action("android.intent.action.OPEN_DOCUMENT")
    .category("android.intent.category.OPENABLE")
    .mime_type("*/*");

launcher.start_for_result(intent, move |result| {
    // Runs on the UI thread with `ActivityResult { result_code, data }`.
})?;
```

Apps launched by another Android app for a result can inspect `launch_intent(ctx)` and return a result with `finish_with_result(ctx, result_code, data)`. The original `ACTION_VIEW` intent retains its URI. Later links arrive through `on_activation`.

## Reactive Configuration

Read these contexts inside window content. Each host publishes changes through the reactive tick, so a component can update its layout or appearance while keeping its state.

| Backend | Appearance and content bounds | Locale and layout direction |
|---|---|---|
| Android | Activity configuration and native layout | Activity configuration, or explicit updates from an embedding host |
| UIKit | View traits and safe-area layout | Foundation locale notifications and the root view’s effective layout direction |
| AppKit | Effective appearance and content frame | Foundation locale notifications and the app’s interface direction at setup |
| GTK 4 | GTK settings and allocated size | Process locale from `LC_ALL` or `LANG` at setup and live window direction changes |
| WinUI 3 | XAML theme and page size | Windows user locale on settings changes, with direction inferred from the locale unless the root uses RTL |

### Android Activity recreation

`android-lib/standalone-host/src/main/AndroidManifest.xml` declares:

```xml
android:configChanges="orientation|screenSize|screenLayout|smallestScreenSize|uiMode|locale|layoutDirection|keyboard|keyboardHidden|navigation|colorMode"
```

`KaleActivity.onConfigurationChanged(Configuration)` forwards `uiMode`, locale tag, and RTL layout direction to `nativeConfigurationChanged`, which updates the live `COLOR_SCHEME`, `LOCALE`, and `LAYOUT_DIRECTION` signals in `ActivityState` without recreating the activity.

## Try the Demo

Run `cargo kale run -p inter-app-demo` on desktop (or add `--target ios` / `--target android` on mobile) to test:
- Opening external URLs (`https://`, `mailto:`, custom URL input)
- Triggering the native share sheet
- Receiving inbound URL activations (e.g. `open <url>` on macOS, `xcrun simctl openurl` on iOS, `adb shell am start -a android.intent.action.VIEW -d ...` on Android, or passing a URI argument on GTK/Windows)
- Observing configuration signals as the host changes appearance, size, locale or layout direction
- Calling another Android Activity for result via `use_activity_result` on Android
