# Native Component Packaging & Ejected Projects

## 1. Native Companions for Component Crates

A Rust crate is the public entry point for both pure-Rust and native-backed Kale components. Declare native companions in the component crate's `Cargo.toml`:

```toml
[package.metadata.kale.component]
schema = 1
android-maven = ["org.example:map-view:1.2.3"]

[[package.metadata.kale.component.ios-swift-packages]]
name = "MapViewCompanion"        # optional; defaults to `product`
product = "MapViewCompanion"
path = "../companion"            # crate-relative local Swift package
# Or a pinned remote Swift package (mutually exclusive with `path`):
# url = "https://github.com/example/MapViewCompanion.git"
# version = "1.2.3"              # maps to XcodeGen `exactVersion`
```

### Rules & Boundaries
- **`schema = 1`** is required.
- **Android (`android-maven`):** Use fixed Maven coordinates (`group:artifact:version`). `kale-gradle-plugin` resolves them automatically before Gradle dependency resolution.
- **iOS (`ios-swift-packages`):** Specify either a crate-relative `path` OR both `url` and an exact `version`. `cargo kale generate ios` writes discovered packages and product dependencies directly into XcodeGen's `project.yml`.
- **Host responsibilities:** Maven repository URLs, Android permissions, iOS entitlements, and code signing remain in the host app — never hardcode host signing/repositories inside a component crate.
- **Conflict detection:** If two crates in the dependency graph declare incompatible coordinates or package definitions, discovery fails with the conflicting Cargo package IDs.

### Inspecting Discovered Dependencies
Query the selected app's transitive native component dependencies without compiling Rust (pass the same `--features` used by the build):

```bash
cargo kale native-dependencies --package my-app --target aarch64-linux-android
cargo kale native-dependencies --package my-app --target aarch64-apple-ios
```

Output JSON shape:
- `schema`: `1`
- `android_maven`: array of entries (each includes `packages`: originating Cargo package IDs)
- `ios_swift_packages`: array of entries (each includes `packages`: originating Cargo package IDs)

Discovery runs `cargo tree --edges normal,no-proc-macro` for the selected package, target triple, and feature flags so workspace features do not leak across apps.

---

## 2. Ejecting & Owning Native App Projects

By default, `cargo kale` generates gitignored host projects in `gen/android` and `gen/ios` and regenerates them on each run. Eject when you need custom Gradle plugins, flavors, signing configs, native SDK init, or custom iOS entitlements:

```bash
cargo kale eject android    # moves project to ./android (no longer regenerated)
cargo kale eject ios        # moves project to ./ios (no longer regenerated)
```

Commit `./android` and/or `./ios` to git.

### Android Ejected Ownership
- Applies the `io.cloudwalkerlabs.kale.android.application` Gradle plugin, which builds the Rust library via `cargo-ndk` per variant, converts `res/default/**/*.svg` and `res/night/**/*.svg` to Android `VectorDrawable`s, wires discovered `android-maven` component coordinates, and bundles Kale's runtime + `KaleActivity` + Material components AARs.
- Upgrading Kale UI in an ejected Android project only requires bumping the Gradle plugin version.

### iOS Ejected Ownership
- Generated via XcodeGen (`ios/project.yml`).
- While `ios/project.yml` exists, `cargo kale` runs XcodeGen before building — edit `ios/project.yml`, not `<Name>.xcodeproj`.
- To switch to editing `<Name>.xcodeproj` directly in Xcode: run `cargo kale generate ios`, commit `<Name>.xcodeproj`, and delete `ios/project.yml`.
- The Xcode pre-build phase delegates Rust compilation to `cargo-kale kale ios-build` pinned via `KALE_IOS_HELPER_VERSION`, keeping targets, signing, and entitlements decoupled from Rust build logic.
