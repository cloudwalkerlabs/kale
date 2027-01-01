# Android `mount_view` Back-forwarding fixture

Exercises an existing Android `ComponentActivity` (`HostActivity`, not `KaleActivity`) that embeds two independent Kale screens via `kale::platform::android::mount_view` and forwards system Back through `OnBackPressedDispatcher` without recursive callback dispatch.

The Rust library uses a custom `JNI_OnLoad` calling `kale::platform::android::on_load_with_state` alongside app-owned JNI methods, coordinating with the #140 host coexistence pattern.

Run from the repository root with Python 3, JDK 21, Android SDK 36, build-tools, the NDK, `cargo-ndk`, and Rust's `aarch64-linux-android` target installed:

```sh
python3 tests/android-mount-back/check.py
```

The build check stages the Rust crate and Android project into a temporary directory, assembles the debug APK through `io.cloudwalkerlabs.kale.android`, and verifies that the APK hosts `HostActivity` (not `KaleActivity`) and exports the host JNI entry points.

To run the live Android integration test on a connected arm64 device or emulator (and optionally save screenshots to a directory outside the repository):

```sh
python3 tests/android-mount-back/check.py --serial <adb-serial>
python3 tests/android-mount-back/check.py --serial <adb-serial> --screenshot-dir /tmp/kale-191-shots
```

The device check verifies:
1. Modal priority (`NavigationDrawer` closes before nested scoped handlers and `NavigationStack`).
2. Nested screens LIFO order and scoped handler removal on unmount (`Show` branch disposal).
3. `NavigationStack` popping back to root.
4. Native fallback to the host's lower-priority `OnBackPressedCallback` when every handler declines, with zero recursive re-entry into the Kale callback.
5. Independence of two concurrent `mount_view` screens (`Primary` and `Secondary`).
6. Handler closure disposal when a `MountedView` is dropped.
7. Remounting a disposed screen without duplicating Back dispatch.
