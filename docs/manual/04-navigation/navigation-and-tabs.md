# NavigationStack & TabView

Kale UI provides two built-in navigation containers backed by native platform patterns:

- **`NavigationStack`** — Push/pop screen stack driven by a reactive `NavStack<R>`.
- **`TabView`** — Multi-tab container driven by a `StoredSignal<usize>`.

---

## How State-Driven Navigation Works

```mermaid
flowchart LR
    State["NavStack<Route>\n[Home, Detail(42)]"] --> Stack["NavigationStack"]
    Stack --> R1["Home (kept mounted)"]
    Stack --> R2["Detail(42) (active top screen)"]
    Pop["nav.pop() / Back button"] --> State
    State -.->|"disposes popped screen"| R2
```

Your route stack is a plain Rust `enum` inside `NavStack<R>`. Platform back navigation (iOS swipe-back/nav bar, Android system back button, desktop back controls) stays in sync with `NavStack<R>`, and popping a route disposes its `ComponentScope` automatically.

> **Tips:**
> - Keep route enum variants lightweight (e.g., `Route::Detail(u64)` rather than full records) and load details inside the screen.
> - All `TabView` tabs stay mounted so each tab preserves its scroll position and local state.

---

## `NavigationStack` and `NavStack`

1. Define a route enum.
2. Create a `NavStack::new(ctx, Route::Home)`.
3. Render `NavigationStack::new(nav, |route| ...)` with `.title(|route| ...)` for static titles across all platforms, or `.route_options(|route| ...)` for reactive titles and toolbar actions.

```rust
use std::rc::Rc;
use kale::prelude::*;

#[derive(Clone, Debug, PartialEq)]
enum Route {
    Home,
    Detail(u64),
}

fn app_navigation(ctx: &mut SetupContext) {
    let nav = NavStack::new(ctx, Route::Home);
    let nav_for_screens = nav.clone();

    ctx.child(
        NavigationStack::new(nav, move |route: Rc<Route>| {
            let nav = nav_for_screens.clone();
            match route.as_ref() {
                Route::Home => Box::new(move |ctx: &mut SetupContext| {
                    ctx.child(Button::new("Open Item #42", move || {
                        nav.push(Route::Detail(42));
                    }));
                }),
                Route::Detail(id) => {
                    let id = *id;
                    Box::new(move |ctx: &mut SetupContext| {
                        // Screen-local state: lives as long as this route is on the stack
                        let likes = ctx.create_signal(0_u32);
                        let likes_label = likes.clone();

                        ctx.child(
                            Flex::new(
                                FlexProps {
                                    direction: FlexDirection::Column,
                                    gap: FlexUnit::Absolute(12),
                                    ..Default::default()
                                }
                                .into_signal(),
                            )
                            .modifier(Modifier::new().paddings(EdgeInsets::all(16)))
                            .with_child(move |_| {
                                Label::new(move || format!("Item #{id} — {} likes", likes_label.read()))
                            })
                            .with_child(move |_| {
                                Button::new("Like", move || likes.update(likes.read() + 1))
                            })
                            .with_child(move |_| {
                                Button::new("Back", move || {
                                    nav.pop();
                                })
                            }),
                        );
                    })
                }
            }
        })
        .title(|route| match route {
            Route::Home => "Home".into(),
            Route::Detail(id) => format!("Item #{id}"),
        }),
    );
}
```

### `NavStack<R>` API Summary
- `nav.push(route)` — Push a new screen onto the stack.
- `nav.pop() -> Option<Rc<R>>` — Pop the top screen (never pops the root route; returns `None` if already at root).
- `nav.replace_top(route)` — Replace the current top screen without adding to history.
- `nav.routes() -> ReadStoredSignal<Rc<[Rc<R>]>>` — Kale UI snapshot of the full stack.
- `nav.top() -> impl Signal<Value = Rc<R>>` — Kale UI current top route.
- `nav.can_pop() -> impl Signal<Value = bool>` — `true` when stack depth > 1.

### Native Navigation Bar & Toolbar Actions

Calling `.title(|route| ...)` displays a static route title and a pushed-route Back button in the native navigation bar across all five backends (UIKit, Android, AppKit, GTK 4, and WinUI 3) as well as `MockPlatform`. Even an explicit empty title (`.title(|_| String::new())`) mounts the bar so pushed routes still expose a Back button.

- **Barless default & content-height impact:** Leaving both `.title(...)` and `.route_options(...)` unset keeps `NavigationStack` barless on Android, AppKit, GTK 4, WinUI 3, and `MockPlatform` (UIKit keeps its default `UINavigationController` bar). Supplying `.title(...)` mounts the native bar on those hosts and reduces each screen's available content height by the bar's height (56dp on Android, 44pt on AppKit, `HeaderBar` height on GTK 4, 48 DIP on WinUI 3). Apps that draw their own headers and want full-height barless content on those hosts should omit `.title(...)` and `.route_options(...)`.
- **Precedence:** If you call both `.title(...)` and `.route_options(...)` (in either order), `.route_options(...)` takes precedence.

For a reactive title or native leading/trailing toolbar commands, use `NavRouteOptions` and `NavBarAction`:

```rust
NavigationStack::new(nav.clone(), |route| /* ... */)
    .route_options(move |route| match route {
        Route::Home => NavRouteOptions::new(move || active_folder.read())
            .leading(
                NavBarAction::new("Folders", move || show_folders.update(true))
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

- Every signal on `NavRouteOptions` and `NavBarAction` (`title`, `icon`, `accessibility_label`, `enabled`) is scoped to that route and disposed automatically when the route is popped.
- Pushed routes (`depth > 0`) automatically include a native Back button wired to `NavStack::pop()`.
- Backend mapping: `UINavigationItem` / `UIBarButtonItem` (UIKit), `android.widget.Toolbar` (Android), native header bar with `NSButton`s (AppKit), `gtk4::HeaderBar` (GTK 4), and Fluent 2 header bar with `SubtleButtonStyle` buttons (WinUI 3).

---

## `TabView`

`TabView` takes a `StoredSignal<usize>` for the active tab index and chains `.tab(title, content)` calls:

```rust
fn main_tabs(ctx: &mut SetupContext) {
    let selected_tab = ctx.create_signal(0_usize);

    ctx.child(
        TabView::new(selected_tab)
            .tab("Home", |ctx| {
                // You can nest a NavigationStack inside a tab!
                app_navigation(ctx);
            })
            .tab("Search", |_ctx| Label::new("Search tab"))
            .tab("Profile", |_ctx| Label::new("Profile tab")),
    );
}
```

Because `selected_tab` is a normal `StoredSignal<usize>`, you can switch tabs programmatically from anywhere (`selected_tab.update_if_changes(2)`) or observe the active tab in other widgets.

---

## `NavigationDrawer`

`NavigationDrawer` hosts primary screen content alongside a modal leading-edge drawer (left in LTR, right in RTL) driven by an app-owned `StoredSignal<bool>`:

```rust
let drawer_open = ctx.create_signal(false);
let close_drawer = drawer_open.clone();
let open_from_bar = drawer_open.clone();

ctx.child(
    NavigationDrawer::new(
        drawer_open,
        move |_| folder_sidebar(mail.clone(), move || close_drawer.update_if_changes(false)),
        move |_| {
            NavigationStack::new(nav.clone(), |route| /* ... */)
                .route_options(move |route| match route {
                    Route::Messages => NavRouteOptions::new("Inbox").leading(
                        NavBarAction::new("Folders", move || {
                            open_from_bar.update_if_changes(true);
                        })
                        .icon(icons::MENU.into_signal())
                        .accessibility_label("Folders"),
                    ),
                    Route::Reader => NavRouteOptions::new("Message"),
                })
        },
    )
    .drawer_width(280.0),
);
```

- **Back & dismissal priority:** On Android (`DrawerLayout` via `KaleDrawerLayout`), an open `NavigationDrawer` registers its scoped back handler above any nested `NavigationStack`, so pressing Back closes the drawer before popping a pushed detail route. Scrim taps, swipe gestures (Android edge-swipe / UIKit swipe-to-close), and Escape (AppKit, GTK 4, WinUI 3) write `false` back to `open` once.
- **RTL & accessibility:** All five backends mirror the drawer to the trailing edge under `LayoutDirection::Rtl`, isolate background content from pointer/focus/assistive-technology traversal while open, and restore focus to the trigger when dismissed.
- **State preservation:** Both `drawer` and `content` subtrees stay mounted for the lifetime of the `NavigationDrawer` so edge-swipe gestures and drawer scroll position work seamlessly.

---

## Adaptive Sidebar & Split-View Recipes

Keep durable navigation state (active folder, selected item, loaded detail, and `ListState`) **above** the layout breakpoint so resizing a desktop window, rotating a tablet, or entering split-screen preserves user context without refetching.

### 1. Shared Cross-Platform Adaptive Shell (`CONTENT_BOUNDS`)

Switch between a compact `NavigationDrawer` + `NavigationStack` and a wide multi-pane layout using the host-provided `CONTENT_BOUNDS` signal (this is the exact pattern used in [`demos/jmap-client/src/lib.rs`](../../../demos/jmap-client/src/lib.rs)):

```rust
const WIDE_BREAKPOINT: f32 = 960.0;

fn adaptive_mail_shell(ctx: &mut SetupContext, app: App) {
    let bounds = ctx.use_context(&CONTENT_BOUNDS);
    ctx.child(Show::new(
        move || {
            bounds
                .as_ref()
                .is_some_and(|b| b.read().width >= WIDE_BREAKPOINT)
        },
        {
            let app = app.clone();
            move || Box::new(wide_three_pane(app.clone()))
        },
        move || {
            let app = app.clone();
            Box::new(move |ctx: &mut SetupContext| compact_drawer_and_stack(ctx, app))
        },
    ));
}
```

### 2. Platform-Idiomatic Native Split Hosts (Escape-Hatch Recipes)

When an app wants platform-specific split chrome (collapsible desktop sidebars, user-resizable dividers, or OS navigation panes) while still driving all panes from the same shared reactive signals:

- **Apple (UIKit `UISplitViewController` / AppKit `NSSplitViewController`):**
  Create the native split view controller in your scene/window host and mount each column's Kale UI subtree with `HostedView` (or `kale_ui_core::uikit::mount_view` / `kale_ui_core::appkit::mount_view`), passing the same `App` context signal (`provide_context` at root). Selection in the sidebar column updates the shared `folder` signal, and the detail column's `Show` / `NavigationStack` reacts immediately without rebuilding the sidebar.
- **GTK 4 (`gtk4::Paned` or `AdwOverlaySplitView`):**
  In a native GTK host (see [Native Views](../06-native/native-views.md)), place a `gtk4::Paned` (for a user-resizable desktop divider) or libadwaita's `AdwOverlaySplitView` (for automatic collapsed-to-overlay sidebar transitions) as the root widget, and attach Kale UI's sidebar and detail `gtk4::Widget`s to `start_child` / `end_child` (or `sidebar` / `content`) driven by the same `folder` and `selected` signals.
- **WinUI 3 (`NavigationView`):**
  For a Fluent 2 collapsible left pane with built-in compact/expanded adaptive display modes (`NavigationViewPaneDisplayMode::Auto`), host a `NavigationView` (via `kale::platform::winui`) whose `MenuItems` bind to your shared folder signal and whose `Content` hosts the Kale UI message list + reader subtree. For an overlay-only leading drawer, `NavigationDrawer` provides a leading-edge `Grid` overlay with scrim and Escape dismissal.
- **Android (`DrawerLayout` + persistent pane):**
  On phones (`CONTENT_BOUNDS.width < 960`), `NavigationDrawer` mounts a native `androidx.drawerlayout.widget.DrawerLayout` with edge-swipe, scrim, TalkBack isolation, and Back priority. On tablets and foldables (`width >= 960`), the `Show` branch swaps to a persistent leading navigation rail/pane beside the list and reader using the same shared signals.

See [Navigation & Modals Architecture](../../navigation-and-modals.md#shipped-five-backend-control-matrix) for the complete five-backend control matrix.

---

**See Also:** [`demos/jmap-client`](../../../demos/jmap-client/src/lib.rs) for an adaptive five-platform mail shell using `CONTENT_BOUNDS`, `NavigationDrawer`, `NavigationStack`, and `ListState`, and [`examples/navigation-demo`](../../../examples/navigation-demo/src/lib.rs) for `TabView`, `NavigationStack`, `Sheet`, `Alert`, and `ContextMenu`.

**Next:** [Sheets, Alerts & Context Menus →](./modals-and-menus.md)
