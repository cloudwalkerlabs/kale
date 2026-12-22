# Navigation, Adaptive Shells & Overlays

## `NavigationStack` & `NavStack<R>`

State-driven screen stack backed by native navigation containers. Popping a route automatically disposes its `ComponentScope`. Keep route enum variants lightweight (IDs, not full models).

```rust
use std::rc::Rc;
use kale::prelude::*;

#[derive(Clone, Debug, PartialEq)]
enum Route { Home, Detail(u64) }

fn navigation_root(ctx: &mut SetupContext) {
    let nav = NavStack::new(ctx, Route::Home);
    let nav_screen = nav.clone();

    ctx.child(
        NavigationStack::new(nav, move |route: Rc<Route>| {
            let nav = nav_screen.clone();
            match route.as_ref() {
                Route::Home => Box::new(move |ctx: &mut SetupContext| {
                    ctx.child(Button::new("Open #42", move || nav.push(Route::Detail(42))));
                }),
                Route::Detail(id) => {
                    let id = *id;
                    Box::new(move |ctx: &mut SetupContext| {
                        ctx.child(Label::new(format!("Item #{id}")));
                    })
                }
            }
        })
        .title(|r| match r {
            Route::Home => "Home".into(),
            Route::Detail(id) => format!("Item #{id}"),
        }),
    );
}
```

### `NavStack<R>` Methods
- `nav.push(route)`
- `nav.pop() -> Option<Rc<R>>` (never pops root; returns `None` at root)
- `nav.replace_top(route)`
- `nav.routes() -> ReadStoredSignal<Rc<[Rc<R>]>>`
- `nav.top() -> impl Signal<Value = Rc<R>>`
- `nav.can_pop() -> impl Signal<Value = bool>`

### Native Toolbar Actions (`.route_options`)
```rust
NavigationStack::new(nav.clone(), screen_builder)
    .route_options(move |route| match route {
        Route::Home => NavRouteOptions::new(move || folder_name.read())
            .leading(
                NavBarAction::new("Folders", move || drawer_open.update_if_changes(true))
                    .icon(icons::MENU.into_signal())
                    .accessibility_label("Folders"),
            )
            .trailing(
                NavBarAction::new("Refresh", move || refresh())
                    .icon(icons::REFRESH.into_signal())
                    .enabled(move || !loading.read()),
            ),
        Route::Detail(_) => NavRouteOptions::new("Details"),
    })
```
Pushed routes (`depth > 0`) get a native Back button wired to `NavStack::pop()`. Signals on `NavRouteOptions`/`NavBarAction` dispose when the route pops.

## `TabView`

All tabs remain mounted so each tab keeps its scroll position and local state. You can nest a `NavigationStack` inside any tab.

```rust
let selected = ctx.create_signal(0_usize);
ctx.child(
    TabView::new(selected)
        .tab("Home", |ctx| home_stack(ctx))
        .tab("Search", |_| search_screen())
        .tab("Settings", |_| settings_screen()),
);
```

## `NavigationDrawer` & Adaptive Shells (`CONTENT_BOUNDS`)

`NavigationDrawer` hosts primary content alongside a leading-edge modal drawer (mirrored in RTL) driven by `StoredSignal<bool>`. Both subtrees stay mounted; scrim taps, edge swipes, Escape (desktop), and Android Back (prioritized above nested `NavigationStack`) write `false` back to `open`.

```rust
let drawer_open = ctx.create_signal(false);
let close = drawer_open.clone();

ctx.child(
    NavigationDrawer::new(
        drawer_open,
        move |_| sidebar_view(move || close.update_if_changes(false)),
        move |_| main_nav_stack(),
    )
    .drawer_width(280.0), // defaults to DEFAULT_DRAWER_WIDTH
);
```

### Adaptive Compact vs. Wide Layout
Keep durable app state (selected folder, active item, `ListState`) **above** the breakpoint so resizing/rotating never refetches or loses selection:

```rust
const WIDE_BREAKPOINT: f32 = 960.0;

let bounds = ctx.use_context(&CONTENT_BOUNDS);
ctx.child(Show::new(
    move || bounds.as_ref().is_some_and(|b| b.read().width >= WIDE_BREAKPOINT),
    { let app = app.clone(); move || Box::new(wide_multi_pane(app.clone())) },
    move || { let app = app.clone(); Box::new(move |ctx: &mut SetupContext| compact_drawer_stack(ctx, app)) },
));
```

## `Sheet`

Declarative modal sheet driven by `StoredSignal<bool>`. Content mounts when `open` becomes `true` and disposes when closed; native dismissal updates `open` back to `false`.

```rust
let open = ctx.create_signal(false);
let close = open.clone();

Sheet::new(open, move |_ctx| {
    Flex::new(FlexProps { direction: FlexDirection::Column, gap: FlexUnit::Absolute(12), ..Default::default() }.into_signal())
        .modifier(Modifier::new().paddings(EdgeInsets::all(20)))
        .with_child(|_| Label::new("Sheet Title").font_size(20.0))
        .with_child(move |_| Button::new("Done", move || close.update_if_changes(false)).role(ButtonRole::Primary))
})
.peek_height(320.0)     // optional collapsed detent height (logical px)
.start_expanded(false)  // optional initial detent when peek_height is set
.draggable(true)        // default true; false forces fully expanded
```
Scrollable sheet bodies (a `ScrollView` with `flex_grow = 1.0` inside a column `Flex`) size automatically to the viewport and IME without hardcoded heights.

## `Alert`

```rust
Alert::new(confirm_open, "Delete Item?", "This cannot be undone.")
    .action("Cancel", AlertActionRole::Cancel, || {})
    .action("Delete", AlertActionRole::Destructive, move || delete_item())
```
- `title` and `message` accept `Signal<Value = String>`.
- `AlertActionRole`: `Default`, `Cancel`, `Destructive`.
- If no `.action(...)` is added, a default `"OK"` action is provided. Any action resets `open` to `false`.

## `ContextMenu`

Attaches a native right-click (desktop) or long-press (mobile) menu to any child component; implements `WithModifier`.

```rust
ContextMenu::new(Label::new("Row").modifier(Modifier::new().paddings(EdgeInsets::all(12))))
    .item("Duplicate", move || duplicate())
    .item_with_role("Delete", MenuItemRole::Destructive, move || delete())
```

## `ToastHost`, `provide_toast` & `use_toast`

Transient bottom feedback / snackbars with queuing and optional action button.

```rust
// Near app/window root:
let toast = provide_toast(ctx); // provides TOAST context and returns ToastController
ctx.child(ToastHost::new(toast));

// Anywhere inside descendants:
if let Some(toast) = use_toast(ctx) {
    toast.show(
        Toast::new("Archived 3 messages")
            .duration(ToastDuration::Long) // Short (2s) | Long (4s) | Custom(Duration)
            .action("Undo", move || undo_archive())
            .on_dismiss(|| {}),
    );
}
```
Other `ToastController` methods: `replace(toast)` (replaces active immediately), `dismiss()`, `dismiss_id(id)`, `clear()`, `current()`, `queued_len()`.
