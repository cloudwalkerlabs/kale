# Reactivity, Control Flow, Context & Async

All reactive primitives come from `kale::core` (most re-exported in `kale::prelude::*`).

## Signals

```rust
pub trait Signal: Any {
    type Value: 'static;
    fn read(&self) -> Self::Value;
}
```

Any `.read()` inside an effect, memo, resource input, or container layout pass automatically records the dependency. `.read()` clones `T`, so wrap large collections in `Rc<[T]>` or `Rc<T>`.

### `StoredSignal<T>` & `ReadStoredSignal<T>`

```rust
let count: StoredSignal<i32> = ctx.create_signal(0);
let current = count.read();

count.update(current + 1);            // always notifies subscribers
count.update_if_changes(0);           // notifies only if != current (requires PartialEq)
count.update_with(|v| {               // mutate in place; return true to notify
    if *v < 10 { *v += 1; true } else { false }
});

let ro: ReadStoredSignal<i32> = count.clone().read_only();
```

### Transforming & Constant Signals

- **Closures (`Fn() -> T`):** `Label::new(move || format!("{} {}", first.read(), last.read()))`
- **Single-signal transform (`SignalExt::map_value`):**
  ```rust
  let label = open.clone().map_value(|v| if v { "Hide" } else { "Show" }.to_string());
  ```
- **Static structs/enums (`IntoSignal::into_signal`):**
  - Direct `Signal` impls: primitives, `String`, `&'static str`, `EdgeInsets`, `Alignment`, `Accessibility`, `VectorAsset`.
  - Wrap with `.into_signal()`: `FlexProps`, `Color`, `FontWeight`, `TextAlignment`, `SurfaceStyle`, `ContentFit`, `Range<usize>`, `Option<usize>`, `Vec<String>`, etc.

## Derived Closures vs. `create_memo`

- **Derived closure (`move || ...`):** zero allocation, re-evaluates on every `.read()`. Best for cheap formatting or single-consumer expressions.
- **`ctx.create_memo(move || ...)` → `ReadStoredSignal<T>`:** cached, recomputes once per upstream change, cloneable across multiple children. Use for filtering/sorting `Rc<[T]>`, expensive transforms, or shared derived state.

```rust
let visible: ReadStoredSignal<Rc<[Task]>> = ctx.create_memo({
    let tasks = tasks.clone();
    let show_done = show_done.clone();
    move || {
        let all = tasks.read();
        if show_done.read() {
            all
        } else {
            all.iter().filter(|t| !t.done).cloned().collect::<Rc<[Task]>>()
        }
    }
});
```

## Effects, Cleanup & Tick Batching

```rust
ctx.create_effect(move |_scope, prev: Option<String>| {
    let current = query.read();
    if prev.as_deref() != Some(current.as_str()) {
        // side effect only (logging, I/O, imperative controller calls)
    }
    current
});

ctx.on_cleanup(move || handle.unsubscribe());
```

- Avoid using `create_effect` to copy one signal into another — use a derived closure or `create_memo`.
- Effects run immediately on creation; zero-dependency effects become inert after the first run.
- Signal updates do **not** run effects synchronously; they schedule a single batched **tick** on the platform main loop (GCD on Apple, `ALooper` on Android, GLib on GTK, `DispatcherQueue` on WinUI). `sig.read()` reflects the new value immediately; downstream effects run on the tick.
- Disposing a `ComponentScope` (e.g., `Show` flip, popped route, dropped list row) recursively disposes children, drops effects and in-flight futures, runs `on_cleanup`, and removes native views.

## Control Flow (`Show`, `Switch`, `Match`)

### `Show` (boolean)
```rust
Show::new(
    move || is_open.read(),
    || Box::new(Label::new("Open")),
    || Box::new(()), // `()` is a no-op Component
)
```

### `Switch` (multiple boolean predicates, first match wins)
```rust
Switch::new(|| Box::new(Label::new("Fallback")))
    .case({ let s = status.clone(); move || s.read() == 0 }, || Box::new(Label::new("Idle")))
    .case({ let s = status.clone(); move || s.read() == 1 }, || Box::new(ProgressIndicator::new_spinner()))
```

### `Match` + `extract!` (enums with payloads)
When the matched variant stays the same and only the payload changes, `Match` updates the inner `ReadStoredSignal<E>` **in place without rebuilding native views**.

```rust
use kale::core::extract;
use kale::prelude::*;

Match::new(state, || Label::new("Idle"))
    .case(
        extract!(LoadState::Loading(msg) => msg),
        |msg: ReadStoredSignal<String>| Label::new(msg),
    )
    .case(
        extract!(LoadState::Ready(items) => items),
        |items: ReadStoredSignal<Rc<[String]>>| {
            Label::new(move || format!("{} items", items.read().len()))
        },
    )
```

## Context (`ContextKey`)

Define a static key (`kale::core::ContextKey<T>`). Lookup walks up the component ownership tree to the nearest provider and returns `Option<Rc<dyn Signal<Value = T>>>`.

```rust
use kale::core::ContextKey;

static SETTINGS: ContextKey<AppSettings> = ContextKey::new();

// Provide (pick one):
let sig: StoredSignal<AppSettings> = ctx.provide_context(&SETTINGS, initial);
ctx.set_context(&SETTINGS, derived_signal);      // any Signal<Value = T>
ctx.set_static_context(&SERVICE_KEY, handle);    // constant handle / controller

// Consume:
let settings = ctx.use_context(&SETTINGS).expect("SETTINGS provided");
```

### Built-In System Contexts (re-exported in `kale::prelude`)

| Context Key | Value Type | Purpose |
|---|---|---|
| `COLOR_SCHEME` | `ColorScheme` (`Light` \| `Dark`) | OS light/dark appearance |
| `CONTENT_INSETS` | `WindowInsets` (`safe_area`, `ime`) | Remaining overlap in nearest host viewport |
| `WINDOW_INSETS` | `WindowInsets` (`safe_area`, `ime`) | Window-edge insets |
| `CONTENT_BOUNDS` | `ContentBounds` (`width`, `height`) | Logical size of nearest window/screen/tab viewport |
| `APP_LIFECYCLE` | `AppLifecycle` (`Active` \| `Inactive` \| `Background`) | Foreground/background state |
| `LOCALE` | `String` | Active BCP-47 locale tag (e.g., `"en-US"`) |
| `LAYOUT_DIRECTION` | `LayoutDirection` (`Ltr` \| `Rtl`) | Active layout direction |
| `THEME` | `Theme` | Nearest `ThemeProvider` (helper: `use_theme(ctx)`) |
| `TOAST` | `ToastController` | Nearest toast controller (helpers: `provide_toast`, `use_toast`) |
| `SHORTCUT_REGISTRY` | `Rc<ShortcutRegistry>` | Window shortcut registry (helper: `register_shortcut`) |

## Async: `create_resource` & `create_stream`

Enable `kale = { version = "0.7", features = ["tokio"] }` if using Tokio timers, `reqwest`, or `kale::run_in_background`. Kale enters a multi-threaded Tokio runtime before `setup`.

### `create_resource`
Returns `ReadStoredSignal<ResourceState<T>>` where `ResourceState<T> = Loading(Option<T>) | Ready(T)` (stale-while-revalidate: `Loading` retains the previous `Ready` value). Changing the input cancels/drops the previous future immediately.

```rust
let query = ctx.create_signal("rust".to_string());
let results: ReadStoredSignal<ResourceState<Vec<Hit>>> =
    ctx.create_resource(query.clone(), |q| async move {
        // Offload sendable network + JSON decoding to a Tokio worker:
        kale::run_in_background(fetch_and_decode(q))
            .await
            .unwrap_or_default()
    });
```

- Resource futures are polled on the UI thread; use `kale::run_in_background(...)` for sendable network/decode work and `tokio::task::spawn_blocking(...)` for heavy sync CPU work.
- One-shot load on mount: pass `()` as the input signal (`ctx.create_resource((), |_| async { ... })`).
- Manual refetch: pair with a `reload: StoredSignal<u64>` counter and increment it.

### `create_stream`
Subscribes to any `futures::Stream<Item = T>` keyed by an input signal; changing the input replaces the stream and drops the old one.

```rust
let latest: ReadStoredSignal<String> = ctx.create_stream(
    "Connecting…".to_string(),
    channel.clone(),
    |chan| subscribe_channel(chan),
);
```
