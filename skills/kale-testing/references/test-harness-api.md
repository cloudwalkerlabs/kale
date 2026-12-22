# `TestHarness` & `MockPlatform` API Reference

Verified against `kale::testing` (`kale-ui-core::mock`).

## Default Contexts Installed by `TestHarness::new(setup)`

`TestHarness::new` builds a root `ReactiveScope`, installs these default contexts, mounts `setup`, and runs the initial tick:

- `COLOR_SCHEME` = `ColorScheme::Light`
- `LOCALE` = `"en-US"`
- `LAYOUT_DIRECTION` = `LayoutDirection::Ltr`
- `APP_LIFECYCLE` = `AppLifecycle::Active`
- `WINDOW_INSETS` / `CONTENT_INSETS` = `WindowInsets::default()`
- `CONTENT_BOUNDS` = default viewport bounds
- `SHORTCUT_REGISTRY` = fresh `Rc<ShortcutRegistry>`

## Querying the Rendered Tree

| Method | Return | Description |
|---|---|---|
| `harness.root()` | `MockView` | Root node of the in-memory view tree |
| `harness.find_label_text()` | `Vec<String>` | Text of every visible `Label` in tree order |
| `harness.has_label(text)` | `bool` | `true` if any visible `Label` equals `text` |
| `harness.find_accessibility_label(label)` | `Option<Accessibility>` | First node whose accessibility label matches `label` |
| `harness.active_toast()` | `Option<(String, Option<String>)>` | Active toast `(message, action_label)` if shown |
| `harness.sheet_options()` | `Option<SheetOptions>` | Presentation options of the active `Sheet` |
| `harness.is_drawer_open()` | `bool` | Whether a `NavigationDrawer` is currently open |
| `harness.drawer_width()` | `Option<f32>` | Configured width of the `NavigationDrawer` |

## Simulating User Interactions (All Auto-Tick)

| Method | Return | Description |
|---|---|---|
| `harness.tap_button(title)` | `bool` | Clicks the first enabled `Button` matching `title` |
| `harness.tap_pressable(label_text)` | `bool` | Taps the first enabled `Pressable` containing `label_text` |
| `harness.type_text(text)` | `bool` | Proposes inserting `text` into the active/first `TextInput` or `SecureInput` |
| `harness.submit_text()` | `bool` | Fires the `return_key` callback on the active/first text input |
| `harness.set_toggle(on)` | `bool` | Sets the first `Toggle` value |
| `harness.select_tab(index)` | `bool` | Selects tab `index` on `TabView` |
| `harness.select_picker(index)` | `bool` | Selects option `index` on `Picker` |
| `harness.press_alert_action(title)` | `bool` | Presses the `Alert` action matching `title` |
| `harness.press_toast_action()` | `bool` | Triggers the active `Toast` action button |
| `harness.dismiss_toast()` | `bool` | Dismisses the active `Toast` |
| `harness.dismiss_sheet()` | `bool` | Dismisses the active `Sheet` |
| `harness.dismiss_drawer()` | `bool` | Closes an open `NavigationDrawer` |
| `harness.press_back()` | `bool` | Simulates system Back (drawer dismissal or `NavStack::pop`) |
| `harness.trigger_menu_item(title)` | `bool` | Invokes the `ContextMenu` item matching `title` |
| `harness.press_shortcut(shortcut)` | `bool` | Dispatches a `KeyShortcut` through `SHORTCUT_REGISTRY` |
| `harness.request_window_close()` | `bool` | Invokes `Window::on_close_request` |

## Simulating OS / Environment Changes (All Auto-Tick)

- `harness.set_color_scheme(ColorScheme::Dark)`
- `harness.set_locale("ar-SA")`
- `harness.set_layout_direction(LayoutDirection::Rtl)`
- `harness.set_lifecycle(AppLifecycle::Background)`
- `harness.set_content_bounds(ContentBounds { width: 1024.0, height: 768.0 })`

## Manual Tick & Teardown

- `harness.tick()` — Flushes pending reactive updates manually (needed after direct signal mutations in test code).
- `harness.dispose()` — Consumes the harness, disposes the root scope, and executes all `on_cleanup` callbacks.

## Inspecting `MockView` & `MockNode` Directly

Call `view.borrow()` to inspect any node in `harness.root()`:

- `node.kind: MockKind` — `Root`, `Window`, `Flex`, `Stack`, `Label`, `Button`, `Canvas`, `Pressable`, `Divider`, `Image`, `ProgressIndicator`, `TextInput`, `SecureInput`, `Slider`, `Toggle`, `Picker`, `ScrollView`, `List`, `NavigationStack`, `NavigationDrawer`, `TabView`, `ContextMenu`, `Sheet`, `Alert`, `Toast`.
- `node.children: Vec<(ComponentId, MockView)>` — Child views in mount order.
- Common inspectable fields: `text`, `rich_text`, `detail`, `visible`, `enabled`, `read_only`, `focused`, `selectable`, `checked`, `selected`, `pressable_selected`, `options`, `slider_value`, `progress`, `accessibility`, `editor`, `color`, `placeholder_color`, `font_size`, `font_weight`, `button_role`, `button_accent`, `vector_asset`, `tint`, `content_fit`, `layout_invalidations`, `canvas_invalidations`, `sheet_options`, `drawer_open`, `drawer_width`.
- Special helpers on `MockView`:
  - `view.draw_canvas(CanvasSize { width, height }) -> Vec<DrawCommand>` — Runs the `Canvas` draw closure against `RecordingDrawContext` and returns recorded commands.
  - `view.allocate_box(ContentBounds { width, height })` — Publishes allocated bounds to a `BoxWithBounds` stack (call `harness.tick()` afterward to observe branch switches).
