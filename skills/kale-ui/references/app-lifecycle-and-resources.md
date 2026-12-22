# App Lifecycle, `cargo kale` & Resources

## Surviving Mobile Host Recreation (`app!(state = ..., view = ...)`)

Android destroys and recreates the `Activity` on rotation, dark-mode toggle, or multi-window resize; iOS may disconnect and reconnect a `UIWindowScene`. Split long-lived state from the view tree:

```rust
use kale::core::ContextKey;
use kale::prelude::*;

#[derive(Clone)]
struct AppState {
    counter: StoredSignal<i32>,
}
static APP_STATE: ContextKey<AppState> = ContextKey::new();

kale::app!(state = setup_state, view = setup_view);

fn setup_state(ctx: &mut SetupContext) {
    // Runs ONCE per process. Put signals, memos, NavStack, resources, and contexts here.
    // NEVER create native views or Window here!
    let counter = ctx.create_signal(0_i32);
    ctx.set_static_context(&APP_STATE, AppState { counter });
}

fn setup_view(ctx: &mut SetupContext) {
    // Re-runs whenever Android recreates Activity or iOS reconnects scene.
    let state = ctx.use_context(&APP_STATE).expect("APP_STATE").read();
    let count_label = state.counter.clone();
    let count_btn = state.counter.clone();

    ctx.child(Window::new(
        "App",
        move |ctx: &mut SetupContext| {
            ctx.child(
                Flex::new(FlexProps { direction: FlexDirection::Column, gap: FlexUnit::Absolute(12), ..Default::default() }.into_signal())
                    .with_child(move |_| Label::new(move || format!("Count: {}", count_label.read())))
                    .with_child(move |_| Button::new("+1", move || count_btn.update(count_btn.read() + 1))),
            );
        },
        360.0,
        200.0,
    ));
}
```

### Observing `APP_LIFECYCLE`
```rust
if let Some(lifecycle) = ctx.use_context(&APP_LIFECYCLE) {
    ctx.create_effect(move |_, prev: Option<AppLifecycle>| {
        let cur = lifecycle.read();
        if prev != Some(cur) && cur == AppLifecycle::Background {
            flush_drafts();
        }
        cur
    });
}
```
- `AppLifecycle`: `Active` | `Inactive` | `Background`.
- In `setup_view`, tracks that window/scene; in `setup_state`, tracks the most active host.

---

## `cargo kale` CLI & `Cargo.toml` Metadata

```bash
cargo kale doctor                            # check toolchains & targets
cargo kale new <dir> [--name ...] [--identifier ...]
cargo kale run [-p pkg] [--target host|macos|linux|android|ios] [--device <id>] [--release]
cargo kale build [-p pkg] [--target ...] [--release]
cargo kale generate android|ios [-p pkg]     # regenerate gen/<platform>
cargo kale open android|ios [-p pkg]         # open in Android Studio / Xcode
cargo kale eject android|ios [-p pkg]        # move to ./android or ./ios (permanent)
```

App metadata in `Cargo.toml`:

```toml
[package.metadata.kale]
name = "My App"
identifier = "com.example.my_app"
icon = "assets/icon.png"                # square PNG, 1024x1024

[package.metadata.kale.android]
min_sdk = 26
target_sdk = 36
compile_sdk = 36
version_code = 1
permissions = ["android.permission.INTERNET"]
abis = ["arm64-v8a", "x86_64"]

[package.metadata.kale.ios]
deployment_target = "16.0"
development_team = "ABCDE12345"         # required for physical devices
build_number = "1"
```

Platform prerequisites:
- **macOS (AppKit):** default desktop backend; enable `kale`'s `gtk` feature to test GTK on macOS.
- **iOS (UIKit):** Xcode + `xcodegen` (`brew install xcodegen`).
- **Android:** Android SDK/NDK + `cargo-ndk`.
- **Linux (GTK 4):** GTK 4.12+ (`libgtk-4-dev`, `librsvg2-dev`).
- **Windows (WinUI 3):** Windows App SDK runtime (attached dynamically at startup).

---

## Assets, Translations & Native Vectors (`kale-resources`)

Add `kale-resources = { version = "0.7", features = ["reactive"] }` to `[dependencies]` and `kale-resources-build = "0.7"` to `[build-dependencies]`.

```rust
// build.rs
fn main() {
    kale_resources_build::generate("res", "strings").expect("generate resources");
}

// src/lib.rs
mod res {
    include!(concat!(env!("OUT_DIR"), "/resources.rs"));
}
```

### Directory Layout
```text
res/
  default/
    icons/settings.svg       # -> res::assets::icons::SETTINGS (VectorAsset)
    images/logo.png          # -> res::assets::images::LOGO (AssetDescriptor<BinaryData>)
  night/
    images/logo.png          # dark-mode raster variant
    illustrations/sky.svg    # dark-mode vector variant
  xhdpi/
    images/logo.png          # density-qualified raster variant (NOT allowed for .svg)
strings/
  en-US.ftl                  # or strings/en-US/home.ftl
  fr.ftl
```

### Native SVG Vectors (Preferred for Icons & Illustrations)
- Drop `.svg` files into `res/default/` (and optionally `res/night/`).
- Every `.svg` must have a positive `viewBox` (or numeric `width`/`height`). Avoid `<filter>`, `<mask>`, `<text>`, `<foreignObject>`, and `<image>` (unsupported by Android `VectorDrawable`; emits `cargo:warning=`).
- Density/locale qualifiers on `.svg` and canonical name collisions (`star-filled.svg` vs `star_filled.svg`) fail the build.
- Render directly with `Image::vector(res::assets::icons::SETTINGS, Some("Settings")).tint(...)` — no `ImageCodec` needed.

### Reactive Raster Assets & Fluent (`.ftl`) Strings
```rust
use kale_resources::reactive::{provide_resource_context, use_resource_context};
use kale_resources::{ColorScheme as ResColorScheme, Density, LanguageIdentifier, ResourceContext};

let res_ctx = provide_resource_context(ctx, ResourceContext {
    locale: "en-US".parse::<LanguageIdentifier>().unwrap(),
    density: Density::Xhdpi,
    color_scheme: ResColorScheme::Light,
});
// Sync `res_ctx` with `COLOR_SCHEME` / `LOCALE` via `ctx.create_effect`.

// In descendant components:
let r = use_resource_context(ctx);
let title = r.resolve_translation(ctx, res::strings::WELCOME);
let status = r.translate_with(ctx, res::strings::ITEMS_LEFT, move || {
    res::strings::ItemsLeft { count: remaining.read().to_string() }
});
let raw = r.resolve_asset(ctx, res::assets::images::LOGO);
let img = ctx.create_memo(move || ImageCodec::decode_static(raw.read().data()).expect("PNG"));
```
