# Common Pitfalls & Quick Diagnostics

| Symptom | Cause | Fix |
|---|---|---|
| Widget text/prop never updates after `.update()` | `.read()` was called eagerly during setup instead of inside a closure | Pass `move \|\| format!(..., sig.read())` or `sig.clone().map_value(...)` |
| Conditional widget never appears or disappears | Plain Rust `if` / `match` used in setup | Use `Show::new(...)`, `Switch::new(...)`, or `Match::new(...)` + `kale::core::extract!` |
| `Match` branch rebuilds native views when data changes | Branching with `Show`/`Switch` on an enum, or payload doesn't implement `PartialEq` | Use `Match` with `extract!(Enum::Var(x) => x)` and derive `PartialEq` on `x` |
| `List` / `LazyList` rows show wrong item after scrolling | Row factory called `item.read()` eagerly or stored item state in a row-local signal | Read `item.read()` inside closures (`move \|\| item.read().title`); store item state in the model keyed by ID |
| `List` updates/filtering are slow | Storing `Vec<T>` in a signal (`.read()` clones entire `Vec`) | Store `Rc<[T]>` in signals and return `Rc<[T]>` from `create_memo` |
| `List` editing an item flashes remove+insert instead of updating in place | Default `List::new` uses `PartialEq` for both identity and content | Use `LazyList` with `list.items_keyed(data, \|x\| x.id, factory)` or `List::new_with_comparator` |
| Panic: `already mutably borrowed` inside `update_with` | Calling `.read()` or `.update()` on the same signal inside its own `.update_with(\|v\| ...)` | Mutate `v` directly and return `true` (changed) or `false` (unchanged) |
| Effect didn't run on the line right after `sig.update(...)` | Notifications batch into a platform main-loop tick | Expect effects on the next tick; in unit tests call `harness.tick()` |
| State resets on Android rotation / dark-mode toggle or iOS scene reconnect | Long-lived signals created inside `kale::app!(app)` view setup | Use `kale::app!(state = setup_state, view = setup_view)` and provide state via context in `setup_state` |
| Crash creating views in `setup_state` | No `Activity` or `UIWindowScene` exists yet during `setup_state` | Create only signals/memos/resources/contexts in `setup_state`; build `Window` and widgets in `setup_view` |
| Panic: `there is no reactor running` with Tokio / `reqwest` | `tokio` feature not enabled on `kale` | Add `kale = { version = "0.7", features = ["tokio"] }` in `Cargo.toml` |
| UI stutters during network fetch / JSON parsing in `create_resource` | Resource futures poll on the UI thread | Wrap sendable network/decode work in `kale::run_in_background(work).await` |
| Type error passing `FlexProps`, `Color`, `FontWeight`, `SurfaceStyle`, `Range<usize>` | Those types do not implement `Signal` directly | Call `.into_signal()` (e.g., `Color::Accent.into_signal()`) |
| `ScrollView` collapses to 0 height inside a `Flex` | No main-axis flex growth assigned | Attach `.modifier(Modifier::new().with(scope.flex_grow(), 1.0_f32))` |
| `BoxWithBounds` flickers or loops between branches | Children determine the box's size on the breakpoint axis | Give `BoxWithBounds` a parent-controlled size on the breakpoint axis, or use `CONTENT_BOUNDS` for viewport breakpoints |
| `TextEditor` edit filter breaks CJK/dead-key IME or deletions | Filter rejects empty-string edits or assumes UTF-16 indices | Always `Accept` when `edit.text.is_empty()`; use UTF-8 byte offsets; let IME compose (filter runs on commit) |
