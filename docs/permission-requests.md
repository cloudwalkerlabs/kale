# Runtime permission requests

Use `kale::use_permission` for camera and microphone access on Android, iOS and macOS (AppKit). Check access without a prompt, or ask in response to a user action and receive the current decision on the UI thread. The native host owns the prompt. The app owns the explanation and what happens next.

Consider a voice note. When the user presses Record, the app needs to know whether it can start recording. On Android the system may grant access once. On iOS and macOS the system remembers the decision. On a desktop the recording API itself may be the first place the app learns that access is blocked. The app needs to handle failure when opening the device even after a successful check.

## API

The [permission handle](../ui-core/src/widgets/permission.rs) follows the component ownership model of [FilePicker](../ui-core/src/widgets/file_picker.rs). Generic components can use `P::permission(ctx, permission)` with a `P: PermissionPlatform` bound. The [facade](../kale/src/lib.rs) exposes `kale::use_permission(ctx, permission)` on every default platform.

```rust
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
#[non_exhaustive]
pub enum Permission {
    Camera,
    Microphone,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PermissionStatus {
    Granted,
    NotGranted,
    Restricted,
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum PermissionError {
    Unsupported,
    HostUnavailable,
    MissingDeclaration,
    Busy,
    Disposed,
    Native(String),
}

pub type PermissionResult = Result<PermissionStatus, PermissionError>;

// Methods on a cloneable, UI-thread PermissionHandle.
// fn check(&self) -> PermissionResult
// fn request(&self, complete: impl FnOnce(PermissionResult) + 'static)
//     -> Result<(), PermissionError>
```

| Result | What the app can conclude |
| --- | --- |
| `Granted` | The OS reports access now. Try the operation and handle device errors. |
| `NotGranted` | Access is absent. The OS may still offer a prompt. A request can also finish with this result without displaying a prompt. |
| `Restricted` | The OS explicitly reports a restriction, such as parental controls. Offer an alternative. |
| `Err(Unsupported)` | This backend or host cannot answer this question through Kale. The app can use its native capture path. |

Use `Restricted` only when the OS reports a restriction explicitly. Android's rationale hint can be false on a first request and after a denial. Keep that hint in the Android API, alongside the native permission name. Avoid storing request history to infer a permanent denial. [Android permission workflow](https://developer.android.com/training/permissions/requesting)

### A Record button

The [permission demo](../examples/permission-demo/src/lib.rs) displays both permissions without capturing any media. In a voice note app, `start_recording` would handle device errors and `show_error` would update an app-owned signal. Show an explanation before asking if the user needs one.

```rust
use kale::prelude::*;

let microphone = kale::use_permission(ctx, Permission::Microphone);
let pending = ctx.create_signal(false);
let record = Button::new("Record", {
    let pending = pending.clone();
    move || {
        let done = pending.clone();
        let result = microphone.request(move |result| {
            done.update(false);
            match result {
                Ok(PermissionStatus::Granted) => start_recording(),
                Ok(PermissionStatus::NotGranted) => show_recording_alternative(),
                Ok(PermissionStatus::Restricted) => show_restriction(),
                Err(error) => show_error(error),
            }
        });
        match result {
            Ok(()) => pending.update(true),
            Err(error) => show_error(error),
        }
    }
}).enabled(move || !pending.read());
ctx.child(record);
```

`request` checks first. An existing grant or explicit restriction completes without launching a native request. Every accepted request delivers its result on a later UI turn, including these fast paths. This lets the caller set a pending signal after a successful launch without racing the callback. A launch error returns directly and schedules no callback.

Use `check()` for a passive status display. For a reactive display, refresh an app-owned signal when [APP_LIFECYCLE](../ui-core/src/widgets/platform.rs) becomes active and after completion. Check again at the point of use. A foreground transition can occur while a prompt is outstanding. It must never start another request or complete the pending one.

## Platform boundaries

| Host | Check and request | Configuration and limits |
| --- | --- | --- |
| Android | Use `ContextCompat.checkSelfPermission` and AndroidX `RequestPermission` for `CAMERA` or `RECORD_AUDIO`. Recheck after the result. | Declare the permission in the manifest. A one-time grant can expire. The app may use `shouldShowRequestPermissionRationale` to decide when to explain. [Android workflow](https://developer.android.com/training/permissions/requesting) · [Contract](https://developer.android.com/reference/androidx/activity/result/contract/ActivityResultContracts.RequestPermission) |
| UIKit and AppKit | Share an AVFoundation adapter. Query `AVCaptureDevice.authorizationStatus` for video or audio. Call `requestAccess` only for `notDetermined`. Map `denied` and `notDetermined` to `NotGranted`, and `restricted` to `Restricted`. | Supply `NSCameraUsageDescription` or `NSMicrophoneUsageDescription`. Check the main bundle before requesting because a missing description can raise an exception. Configure macOS signing entitlements where required. [AVFoundation](https://developer.apple.com/documentation/avfoundation/requesting-authorization-to-capture-and-save-media) · [Camera entitlement](https://developer.apple.com/documentation/BundleResources/Entitlements/com.apple.security.device.camera) · [Audio input entitlement](https://developer.apple.com/documentation/BundleResources/Entitlements/com.apple.security.device.audio-input) |
| WinUI | Start with `Unsupported`. Evaluate `AppCapability.CheckAccess` and `RequestAccessAsync` for packaged hosts. Test each capture path before enabling it. | Desktop privacy settings can apply to a class of apps. Handle access denial when initializing capture. For a supported capability, map `NotDeclaredByApp` to `MissingDeclaration` and preserve system versus user denial. [Windows privacy](https://support.microsoft.com/en-us/windows/privacy/windows-camera-microphone-and-privacy) · [Capability states](https://learn.microsoft.com/en-us/uwp/api/windows.security.authorization.appcapabilityaccess.appcapabilityaccessstatus?view=winrt-26100) · [Camera errors](https://learn.microsoft.com/windows/apps/develop/camera/camera-privacy-setting) |
| GTK | Start with `Unsupported`. On Linux, integrate the camera portal with a future capture API that can use its PipeWire connection. GTK on macOS can use the Apple adapter once the host supplies the same bundle configuration. | The portal's camera presence property describes hardware. A successful request allows opening a PipeWire remote. A separate permission check would lose the connection the caller needs. [Camera portal](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Camera.html) · [Flatpak permissions](https://docs.flatpak.org/en/latest/sandbox-permissions.html) |

The host owns declarations, signing and usage text. For generated projects, add only the entries your app needs to [Cargo.toml](../examples/permission-demo/Cargo.toml).

```toml
[package.metadata.kale.android]
permissions = ["android.permission.CAMERA", "android.permission.RECORD_AUDIO"]

[package.metadata.kale.apple]
camera_usage_description = "Take a photo for your profile."
microphone_usage_description = "Record a voice note."
```

The [macOS bundle](../cargo-kale/src/apple.rs) and [iOS template](../cargo-kale/templates/ios/project.yml) use the same purpose strings. Ejected and embedded apps supply their own manifest or Info.plist entries. Link `AVFoundation.framework` in existing iOS host projects. A missing Android declaration or missing Apple purpose string at prompt time returns `MissingDeclaration`.

## Ownership and delivery

1. **Bind the handle to the component.** Resolve the native host from context at setup. A clone shares the same lifetime. On cleanup, clear the callback and release host references. A retained clone returns `Disposed`. A missing host returns `HostUnavailable`.
2. **Keep one request outstanding per host.** Share the slot across handles in the same Android activity or Apple application. Reserve it before calling native code. A second request returns `Busy`. Release the slot on launch failure or when delivering the result, before invoking app code. If the component disappears, detach its callback and let the host drain the result. A new request must never receive the old result.
3. **Deliver once on the UI thread.** A component resource waits for a one-shot completion and rechecks current access before calling the app. A callback may immediately start another request.

### Android

Use `kale::platform::android::should_show_permission_rationale(&handle)` to read the native hint from setup, an effect or an event handler. [KalePermissions](../android-lib/src/main/java/io/cloudwalkerlabs/kale/KalePermissions.java) registers one AndroidX launcher per activity with a stable key. `KaleActivity` installs it automatically. For an embedded `ComponentActivity`, implement `KalePermissions.Host` and return a single `KalePermissions` constructed in `onCreate` after `super.onCreate`. Without a launcher, passive checks work and a prompt returns `HostUnavailable`.

The host saves whether a request is outstanding. On recreation it drains the restored result without delivering it to a new component. The new tree checks current access. [Activity result restoration](https://developer.android.com/training/basics/intents/result)

### Apple

The [Apple adapter](../ui-core/src/apple/permissions.rs) sends a one-shot completion from AVFoundation's arbitrary callback queue. Kale's scheduler polls the resource on the UI thread, where it reads the current authorization status. [AVFoundation completion threading](https://developer.apple.com/documentation/avfoundation/avcapturedevice/requestaccess%28for%3Acompletionhandler%3A%29)

## Testing

In a `TestHarness`, use `MockPlatform::permission` and [MockPermissions](../ui-core/src/mock/permissions.rs). The mock starts with `NotGranted`. Set a passive result with `set`, inspect the current prompt with `pending`, and call `respond` followed by `harness.tick()` to deliver a result. See the [contract tests](../ui-core/src/widgets/permission/tests.rs).

- **Shared contract** — check never prompts. Exercise an existing grant, a deferred decision, launch failure followed by retry, two handles competing, a callback starting another request, duplicate completion and disposal before delivery.
- **Android** — test first request, denial, repeated denial, one-time access, revocation in Settings, rotation during a prompt and a mounted host without a launcher. Verify that a restored result cannot complete a later request.
- **Apple** — test missing usage text, first grant, denial, restriction, return from Settings and disposal while the prompt is open. Confirm UI-thread delivery on both UIKit and AppKit.
- **Desktop fallback** — verify unsupported checks and requests return errors without callbacks. Before enabling a desktop adapter, test the actual capture operation with access enabled and disabled.

Keep document selection in `FilePicker`. It gives the caller a specific resource through the system picker. Location needs precision and foreground scope, notifications have their own settings and dismissal behavior, and photo libraries can grant access to a subset. Give those features typed results when Kale supports them. [Android documents](https://developer.android.com/training/data-storage/shared/documents-files) · [Location](https://developer.android.com/develop/sensors-and-location/location/permissions/runtime) · [Notifications](https://developer.android.com/develop/ui/views/notifications/notification-permission) · [Partial photo access](https://developer.android.com/about/versions/14/changes/partial-photo-video-access)
