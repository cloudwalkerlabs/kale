# Post-JMAP Framework Plan and Handoff

**Status** — Proposed implementation plan derived from the [JMAP Mail five-platform gap log](../demos/jmap-client/gaps.md).

Building and validating the JMAP Mail client across AppKit, UIKit, Android Views, GTK 4, and WinUI 3 exposed concrete framework, layout, interaction, and tooling gaps. This document turns those confirmed findings into a sequenced, PR-sized plan for what to build in Reactive next, aligned with [Architecture Principles](./architecture-principles.md) and tracked in the [Roadmap](./roadmap.md#jmap-app-follow-ups).

## Guiding priorities

1. **Remove backend-specific app workarounds first.** Layout sizing hacks (`width(0)` on Apple, separate Windows form sizing, extra centering rows on Android, and app-local viewport probes) affect every real app and have small, well-scoped fixes in `ui-core`.
2. **Keep shared APIs faithful to direct native ownership.** Prefer metadata on `Modifier`, reactive context signals from native hosts, and real native control states over wrapper views or fake overlays.
3. **Separate confirmed framework primitives from platform-idiomatic chrome.** Where platforms share semantics (`min_size`/`max_size`, `CONTENT_BOUNDS`, `Pressable` enabled/selected, theme selection roles, selectable text), ship a shared cross-platform API. Where OS navigation conventions diverge (Android drawers and Material bottom sheets vs. Apple sidebars and WinUI `NavigationView`), ship native host integrations and runnable recipes.
4. **Prototype before standardizing.** Source-audit candidates for later mail milestones (search chrome, multi-selection, compose/rich text, isolated HTML rendering, OS secret storage, background sync) stay in the prototype queue until exercised in the demo.

## Execution order and dependencies

| Wave | Focus | Depends on | Target PRs |
| --- | --- | --- | --- |
| **Wave 1** | Layout constraints (`min_size`/`max_size`), Android `Label` alignment, GTK initial list scroll | — | 2–3 focused PRs |
| **Wave 2** | Live `CONTENT_BOUNDS` host signal and `ListState` scroll restoration across remounts | Wave 1 (for clean responsive panes) | 2 PRs |
| **Wave 3** | `Pressable` `enabled`/`selected`, theme selection/inverse color roles, selectable reader text, and native toolbar/command slots | Wave 1 | 3–4 PRs |
| **Wave 4** | Android Material `BottomSheetDialog` sizing contract, leading-edge drawer host, and adaptive sidebar/split-view recipes | Waves 2 & 3 | 2–3 PRs |
| **Wave 5** | CLI/packaging diagnostics (`cargo-reactive` staleness check, iOS host SDK smoke check, WinUI PDB naming) and next-milestone probes | Independent | Ongoing / Phase 5 |

---

## Wave 1: Layout constraints and backend parity

Goal: Delete the platform-specific sizing and alignment branches in `demos/jmap-client/src/panes.rs` and `demos/jmap-client/src/actions.rs`.

### 1.1 Min/max sizing modifiers and min-content measurement parity *(Done; follow-up 1.1a)*

- **Follow-up 1.1a (open):** Audit narrow/zero-width wrapping leaf `MinContent` measurement across WinUI, Android, AppKit, and UIKit (confirming a wrapping `Label` measured at a narrow definite width returns a sane height without collapsing to zero or a single-character stack), ensure GTK never allocates a child below its GTK minimum after `min_width(0)`, and note that Stack/leaf measure callbacks only express limits (not exact sizes), so `min` cannot drive height-for-width re-measurement. Separately, track upgrading Taffy `0.10.1` → `0.16.x+` and revisiting the bridge `max_size` cap (`DioxusLabs/taffy#1398`) and `compute_clamped_layout` `Definite` clamp (`DioxusLabs/taffy#1298`) once those upstream fixes ship.

- **Evidence:** [Shrinking text beside fixed controls](../demos/jmap-client/gaps.md#layout-issues-still-handled-in-the-app) and [Maximum width for a centered form](../demos/jmap-client/gaps.md#layout-issues-still-handled-in-the-app).
- **Root cause:** `CommonModifiers` ([`ui-core/src/widgets/common_modifiers.rs`](../ui-core/src/widgets/common_modifiers.rs)) only exposes `width`, `height`, and `sized`. `CoreStyle` for `Modifier` ([`ui-core/src/widgets/taffy_modifier.rs`](../ui-core/src/widgets/taffy_modifier.rs)) inherits Taffy's default `min_size = auto` and `max_size = auto`. In Flexbox, `min-width: auto` prevents text children from shrinking below their intrinsic minimum width, while centered forms cannot cap width without hardcoding a preferred width that clips on narrow phones.
- **Proposed API:**
  - Extend `CommonModifiers` with `min_width`, `min_height`, `min_sized`, `max_width`, `max_height`, `max_sized` (backed by `SizeSpec` modifier keys with merging, matching `SIZES_KEY`).
  - Wire `CoreStyle::min_size` and `CoreStyle::max_size` in `ui-core/src/widgets/taffy_modifier.rs`, and honor min/max bounds in `StackLayout` ([`ui-core/src/widgets/stack.rs`](../ui-core/src/widgets/stack.rs)) where appropriate.
  - Audit leaf `min-content` measurement across AppKit, UIKit, Android, GTK, and WinUI so `min_width(0)` + `flex_grow(1.0)` truncates text cleanly without GTK minimum-width warnings or WinUI collapsing text to zero height.
- **Acceptance:**
  - Headless `FlexTaffyContainer` tests cover `min_width(0)` truncation beside fixed siblings and `max_width(460)` centered containers at 320, 460, and 1180 logical pixels.
  - JMAP Mail removes its `#[cfg]` row and setup-form sizing branches; one row definition truncates only text at 320 and 370 logical pixels, keeps timestamps and status icons visible, and emits no GTK measurement warnings.
  - Resizing the setup form through 320, 460, and 1180 logical pixels keeps it centered with every field and the primary action reachable.

### 1.2 Android `Label` text alignment parity *(Done)*

- **Evidence:** [Native label alignment](../demos/jmap-client/gaps.md#layout-issues-still-handled-in-the-app).
- **Root cause:** [`ui-core/src/android/ui/label.rs`](../ui-core/src/android/ui/label.rs) calls `setTextAlignment(View.TEXT_ALIGNMENT_*)`, which on Android `TextView` does not center text within its assigned layout bounds unless `setGravity` (or matching gravity + text alignment) is also configured consistently with LTR/RTL.
- **Proposed change:** Align `TextView` gravity and text alignment for `TextAlignment::Leading`, `Center`, and `Trailing` (using `Gravity.START`, `Gravity.CENTER_HORIZONTAL`, `Gravity.END`), and verify parity on AppKit, UIKit, GTK, and WinUI.
- **Acceptance:** Render four equal-width action slots with different caption lengths; verify each caption is centered under its icon at 1× and large font scales and in RTL; remove the extra centering row wrapper in `demos/jmap-client/src/actions.rs`.

### 1.3 GTK initial `List` scroll position *(Done)*

- **Evidence:** [Packaging and capture checks](../demos/jmap-client/gaps.md#packaging-and-capture-checks) (GTK capture harness had to scroll to row 0 because the initial snapshot showed the end of the inbox).
- **Proposed change:** Reproduce on a normal GTK 4 launch without the capture harness; determine whether focus, selection, or `ScrolledWindow` adjustment initialization moves the viewport during initial mount or after returning from a reader, and fix in `ui-core/src/gtk/ui/list_view.rs`.
- **Acceptance:** First visible row is row 0 on initial mount and after opening and closing a reader in a normal GTK launch.

---

## Wave 2: Live content bounds and adaptive layout foundation

Goal: Delete `demos/jmap-client/src/viewport.rs` and bring adaptive multi-pane layout to all five backends.

### 2.1 Shared `CONTENT_BOUNDS` reactive context signal *(Done)*

- **Evidence:** [Adaptive list and detail layout](../demos/jmap-client/gaps.md#adaptive-list-and-detail-layout) and [AppKit online window resize](../demos/jmap-client/gaps.md#demo-implementation-and-validation-notes).
- **Proposed API:**
  - Add `ContentBounds { width: f32, height: f32 }` (logical pixels) and `pub static CONTENT_BOUNDS: ContextKey<ContentBounds>` in [`ui-core/src/widgets/window.rs`](../ui-core/src/widgets/window.rs), exported alongside `CONTENT_INSETS` in the `reactive` facade.
  - Provided by native hosts (`Window`, `NavigationStack` screens, `TabView` pages) reflecting the safe-area-adjusted content viewport offered to their child subtree, and configurable in `MockPlatform` / `TestHarness`.
- **Critical runtime invariant:**
  - **Never publish `CONTENT_BOUNDS` synchronously inside a native layout pass.** Coalesce geometry updates and publish after layout returns.
  - On AppKit, schedule publication in `NSDefaultRunLoopMode` (or equivalent post-tracking boundary) so live-resize mouse tracking does not tear down an active `NSCollectionView` while AppKit is still invalidating items, preserving the 13 ms release resize responsiveness measured in `gaps.md`.
  - Keep updates quantized/deduplicated (`update_if_changes`) so identical bounds do not wake subscribers.
- **Backend touchpoints:**
  - **AppKit:** Window content host / `ReactiveFlexView` frame observer with `NSDefaultRunLoopMode` coalescing and cleanup cancellation.
  - **UIKit:** Root/screen host `viewDidLayoutSubviews` / `layoutSubviews` reporting safe-area-adjusted bounds (unlocks iPad split-screen and rotation).
  - **Android:** `ReactiveLayout` / activity content host reporting `width / density`, `height / density` (looper delivers tick after `onLayout`).
  - **GTK:** `size_allocate` / surface allocation observer posting via `glib::idle_add_local_once`.
  - **WinUI:** `FrameworkElement::SizeChanged` / `ArrangeOverride` posting via `DispatcherQueue::TryEnqueue`.
  - **MockPlatform:** Seeded from window initial size with a `TestHarness` helper to simulate resize/rotation in unit tests.
- **Acceptance:**
  - Remove `demos/jmap-client/src/viewport.rs`.
  - Headless `TestHarness` test resizes across the 960 logical-pixel breakpoint and asserts folder, selected message, and loaded body survive without refetching.
  - Native verification on AppKit, GTK, WinUI, UIKit (iPad simulator / rotation), and Android (rotation / split-screen).

### 2.2 `ListState` scroll restoration across layout remounts *(Implemented)*

- **Evidence:** [Adaptive list and detail layout](../demos/jmap-client/gaps.md#adaptive-list-and-detail-layout) (selected message survived AppKit resize, but the first visible inbox row shifted).
- **Implementation:** Keep one [`ListState`](../ui-core/src/widgets/list_state.rs) above the layout branches, as JMAP Mail does. The state holds the last settled first-visible index and offset while the replacement list is waiting for items or correcting its initial scroll. Android and GTK can apply the saved anchor before initial layout. The Apple backends and WinUI resolve the anchor against the new list's geometry. Restoration is nonanimated, and an explicit `scroll_to` takes priority.
- **Acceptance:** Scroll to a marker row mid-inbox, open a message, resize across the compact/wide threshold in both directions, and verify the same marker row remains at the top of the list on all five backends.

---

## Wave 3: Command semantics, theme roles, selectable text, and native chrome

Goal: Replace visual-only workarounds with real native semantics for custom controls, dark/selected surfaces, readable prose, and screen actions.

### 3.1 `Pressable` `enabled` and `selected` states *(Implemented)*

- **Evidence:** [Custom command semantics](../demos/jmap-client/gaps.md#layout-issues-still-handled-in-the-app) and [AppKit message rows](../demos/jmap-client/gaps.md#demo-implementation-and-validation-notes).
- [`Pressable`](../ui-core/src/widgets/pressable.rs) accepts boolean signals with `.enabled(...)` and `.selected(...)`. Buttons start enabled and unselected. Activation checks the current enabled signal before calling the command, including when a native event arrives before the next reactive tick. The application owns selection and can use these signals to style the custom content.
- AppKit binds control enablement and accessibility selection. UIKit binds control enablement, selection, and accessibility traits. Android binds view enablement and selection. GTK binds sensitivity and the accessible selected state. WinUI binds `IsEnabled` and reports selection through UI Automation `ItemStatus` on the button's Invoke peer. MockPlatform records both states and rejects disabled taps.
- JMAP Mail binds the states on toolbar commands, folder entries, and message rows. Message selection reads the live row item signal so a reused row reports its current item's state.
- WinUI keeps the normal system button colors in High Contrast, including the foreground that would otherwise use system GrayText when disabled. Use the enabled signal to make disabled custom content visually distinct. Native disabled semantics still apply.
- **Verification:** Activate an enabled command with the pointer or keyboard and confirm a disabled command ignores the same input. Change selection and confirm the old row clears its accessibility state. Scroll a long mailbox to exercise row reuse and check the reported state with the platform accessibility tooling. WinUI localized selection status and spoken screen-reader checks are follow-ups.

### 3.2 Theme semantic color roles for selection and inverse surfaces *(Implemented)*

- [`ThemeColors`](../ui-core/src/widgets/theme.rs) pairs `selection` with `on_selection`, `inverse_surface` with `on_inverse_surface`, and `accent` with `on_accent`. Defaults resolve through native palette colors. Custom components apply the pairs to their surfaces, text, and image tints.
- JMAP Mail uses the selection pair on message rows. A checkmark identifies the active message visually and `Pressable::selected` exposes the state to assistive technology.
- See the [theming manual](./manual/03-ui/modifiers-and-styling.md#4-reusable-components-projecting-theme-tokens) for usage and the [theme provider handoff](./theme-provider-handoff.md) for the separate stock Toggle and Slider accent work.

### 3.3a Selectable read-only text *(Implemented)*

- **Evidence:** [Native commands, row selection, and reader text](../demos/jmap-client/gaps.md#native-commands-row-selection-and-reader-text).
- [`Label`](../ui-core/src/widgets/label.rs) accepts a boolean signal via `.selectable(...)` (defaulting to `false` to preserve lightweight label behavior).
- AppKit binds `NSTextField::setSelectable` (aborting active editing when toggled off). UIKit keeps plain labels on `UILabel` and uses a non-editable, non-scrolling, transparent `UITextView` with zero container inset and zero line fragment padding when `.selectable(...)` is configured. Android binds `TextView::setTextIsSelectable`. GTK binds `gtk4::Label::set_selectable`. WinUI binds `TextBlock::SetIsTextSelectionEnabled`. `MockPlatform` records the reactive `selectable` flag on `MockNode`.
- JMAP Mail enables `.selectable(true)` on the message reader's subject, sender/recipient metadata, and body prose. `TextInput::read_only` remains documented in the [widgets manual](./manual/03-ui/widgets-overview.md#label) as the escape hatch when full caret/editor semantics are wanted.

### 3.3b Native toolbar commands and desktop keyboard list navigation *(Implemented)*

- **Evidence:** [Native commands, row selection, and reader text](../demos/jmap-client/gaps.md#native-commands-row-selection-and-reader-text).
- **Native toolbar/command slots:** [`NavigationStack::route_options`](../ui-core/src/widgets/navigation_stack.rs) accepts per-route [`NavRouteOptions`](../ui-core/src/widgets/navigation_stack.rs) with a reactive title and optional leading/trailing [`NavBarAction`](../ui-core/src/widgets/navigation_stack.rs) commands (reactive `title`, optional `VectorAsset` `icon`, `accessibility_label` defaulting to `title`, reactive `enabled` with synchronous invoke guard, and `on_press`). Route bar effects are scoped to each route's `HostedView` and disposed on pop.
  - **UIKit:** Maps directly to `UINavigationItem` (`title`, `leftBarButtonItems` with `leftItemsSupplementBackButton = true`, `rightBarButtonItems` reversed to preserve declared left-to-right order, template-tinted `UIBarButtonItem`s).
  - **Android:** Hosts a native `android.widget.Toolbar` per route with reactive `TextView` title, `ImageButton`/`Button` leading and trailing commands (48dp touch targets, `setEnabled`, `setContentDescription`), and a native Back button on pushed routes.
  - **AppKit:** Hosts a native 44pt header bar with `NSButton` leading/trailing commands (template-tinted `NSImage` vectors, `setEnabled`, tooltip and `accessibilityLabel`), centered `NSTextField` title, hairline `NSBox` separator, and Back button on pushed routes.
  - **GTK 4:** Hosts a `gtk4::HeaderBar` (`show-title-buttons = false`) per route with `pack_start` / `pack_end` flat `gtk4::Button` commands (`VectorPaintable` icons, sensitivity, tooltip, and accessible label) and `go-previous-symbolic` Back button on pushed routes.
  - **WinUI 3:** Hosts a Fluent 2 header bar (`Grid` + hairline `Border` + `SubtleButtonStyle` buttons with SVG vector icons, `IsEnabled`, `AutomationProperties::SetName`, `ToolTipService`, and Back button on pushed routes).
  - **`MockPlatform`:** Mounts reactive bar title and button nodes per active route for headless `TestHarness` assertions.
- **Desktop keyboard list navigation:**
  - **AppKit:** `ReactiveCollectionView` (`NSCollectionView` subclass) handles Up/Down (or Left/Right for horizontal), Home/End focus movement across recycled items, and Return/Space activation; `PressableButton` also activates on Return/Enter.
  - **GTK 4:** `gtk4::ListView` arrow/Home/End focus movement across recycled rows is wired to `connect_activate` and Space key handling to activate the focused row's sensitive `gtk4::Button` (`Pressable`).
  - **WinUI 3:** `ScrollViewer` `PreviewKeyDown` moves keyboard focus across realized and recycled rows on Up/Down (or Left/Right), Home/End, scrolling offscreen targets into view and focusing once realized; WinUI `Button` activates natively on Enter and Space.
- **Demo adoption:** JMAP Mail moves compact `Folders` and `Refresh` actions into `NavigationStack::route_options`, displays the active folder name reactively in the native bar, and removes the `#[cfg(target_os = "ios")]` custom `"Back to messages"` strip in `demos/jmap-client/src/panes.rs`.

---

## Wave 4: Native drawer, Android Material bottom sheet, and adaptive navigation recipes

Goal: Replace `Sheet` workarounds with accessible, platform-idiomatic navigation and modal surfaces.

### 4.1 Android Material `BottomSheetDialog` host and sizing contract *(Implemented)*

- **Evidence:** [Material bottom sheet on Android](../demos/jmap-client/gaps.md#material-bottom-sheet-on-android).
- **Implementation:**
  - Added [`ReactiveSheetContainer.java`](../android-lib/src/main/java/io/cloudwalkerlabs/reactive/ReactiveSheetContainer.java) to measure sheet bodies against available viewport height (accounting for status bar/cutouts and `WindowInsetsCompat.Type.ime()`), detect collapsed flex-growing `ScrollView`/`NestedScrollView`/`RecyclerView` descendants, expand naturally up to the viewport cap, and scroll beyond it.
  - Switched Android vertical `ScrollView` (`ui-core/src/android/ui/scroll_view.rs`) to `androidx.core.widget.NestedScrollView` so vertical scrolling inside a bottom sheet cooperates with `BottomSheetBehavior` drag gestures.
  - Added [`MaterialBottomSheetHost.java`](../android-lib/src/main/java/io/cloudwalkerlabs/reactive/MaterialBottomSheetHost.java) using reflection and conditional `-if` R8 keep rules in `android-lib/consumer-rules.pro`: standalone apps (via `standalone-host`) automatically present `Sheet` in a Material 3 `BottomSheetDialog`, while minimal embedding hosts without Material (including minified R8 release builds) fall back to a platform `Dialog` sharing the same container sizing, IME handling, single-update dismissal, and input + accessibility focus restoration.
  - Added `SheetOptions` (`.peek_height(...)`, `.start_expanded(...)`, `.draggable(...)`) to [`Sheet`](../ui-core/src/widgets/sheet.rs) and `MockPlatform`, plus matching collapsed-`ScrollViewer` sizing in WinUI `SheetPanel` (`ui-core/src/winui/overlay.rs`).
  - Removed the fixed `.height(390_usize)` and `.height(340_usize)` workarounds in `demos/jmap-client/src/panes.rs` and `demos/jmap-client/src/actions.rs`, and documented Material dependency and theme setup in [native-project-upgrades.md](./native-project-upgrades.md#material-components-and-bottom-sheets) and [modals-and-menus.md](./manual/04-navigation/modals-and-menus.md#presentation-options--sizing).

### 4.2 Leading-edge navigation drawer and adaptive sidebar/split-view recipes *(Implemented)*

- **Evidence:** [Drawer and native folder navigation](../demos/jmap-client/gaps.md#drawer-and-native-folder-navigation).
- **Implementation:**
  - Added [`NavigationDrawer`](../ui-core/src/widgets/drawer.rs) (`DrawerPlatform`, `.drawer_width(...)`, re-exported from `reactive::prelude`) across all five backends and `MockPlatform` (`TestHarness::is_drawer_open`, `dismiss_drawer`, `press_back`).
  - **Android:** Added [`ReactiveDrawerLayout.java`](../android-lib/src/main/java/io/cloudwalkerlabs/reactive/ReactiveDrawerLayout.java) (backed by `androidx.drawerlayout:drawerlayout:1.2.0` with `GravityCompat.START` for automatic LTR/RTL edge mirroring and edge-swipe) and `ui-core/src/android/ui/drawer.rs`. While open, isolates background content from focus (`FOCUS_BLOCK_DESCENDANTS`) and TalkBack (`IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS`), registers its scoped back handler after mounting `content` so Back closes the drawer ahead of any nested `NavigationStack` pop, and restores both input focus and accessibility focus to the trigger on close.
  - **WinUI 3:** `ui-core/src/winui/drawer.rs` mounts a leading-edge `Grid` overlay (`Border` drawer pane + scrim `Button`, `FlowDirection` RTL mirroring, Escape `PreviewKeyDown` dismissal, and background hit-test isolation).
  - **GTK 4:** `ui-core/src/gtk/ui/drawer.rs` mounts a `gtk4::Overlay` with an animated fixed-width translated pane (`get-child-position` narrow-host clamping & RTL mirroring) + scrim + Escape dismissal + background sensitivity/target isolation and focus restoration.
  - **AppKit & UIKit:** `ui-core/src/appkit/ui/drawer.rs` and `ui-core/src/uikit/ui/drawer.rs` mount native leading-edge `ReactiveDrawerView` containers with scrim, RTL mirroring, Escape/swipe-to-close dismissal, `firstResponder` restoration (AppKit), and VoiceOver `accessibilityViewIsModal` + `accessibilityElementsHidden` isolation (UIKit).
  - **Demo & docs:** JMAP Mail's compact layout (`demos/jmap-client/src/lib.rs`) now wraps its `NavigationStack` in `NavigationDrawer` instead of `Sheet`. Published the accurate five-backend control matrix in [navigation-and-modals.md](./navigation-and-modals.md#shipped-five-backend-control-matrix) and documented `NavigationDrawer` plus Apple/GTK/WinUI/Android adaptive sidebar & split-view recipes in [navigation-and-tabs.md](./manual/04-navigation/navigation-and-tabs.md#adaptive-sidebar--split-view-recipes).

---

## Wave 5: Tooling, packaging, and next-milestone probes

### 5.1 Tooling and packaging follow-ups (Phase 5)

- **CLI / generated-project compatibility diagnostic:** Detect when a generated iOS/Android project (such as Xcode asset catalogs for vector resources) is out of sync with the workspace's `cargo-reactive` version or declared resources, failing with an actionable message instead of launching with blank icons.
- **iOS host-SDK validation:** Keep a packaged iOS simulator build with a host-side C dependency (such as JMAP's bundled SQLite / SQLx migration macro) in validation for changes to `cargo reactive ios-build`.
- **WinUI dual bin+lib PDB naming:** Investigate Cargo's duplicate PDB warning when a package emits both a desktop binary and a mobile library (`cdylib`/`staticlib`), and verify MSVC debugger symbol loading on Windows.
- **Repeatable native smoke checks:** Document and script deterministic smoke flows (using the JMAP sample fixture) covering layout, Back/dismissal, keyboard focus, large text, dark mode, and screen-reader traversal across all five backends.

### 5.2 Next mail-workflow probes (prototype before standardizing)

These items from [Extend the demo to test the rest of the client](../demos/jmap-client/gaps.md#extend-the-demo-to-test-the-rest-of-the-client) should be prototyped in future JMAP Mail milestones before promoting into shared `ui-core` APIs:

1. **Search chrome and desktop shortcuts** *(Implemented)* — Added window-scoped keyboard shortcuts (`Key`, `KeyModifiers`, `KeyShortcut`, `ShortcutRegistry`, `SHORTCUT_REGISTRY`, `register_shortcut` in [`ui-core/src/widgets/shortcut.rs`](../ui-core/src/widgets/shortcut.rs), re-exported from `reactive::prelude`, plus `TestHarness::press_shortcut` / `submit_text`, `MockTextInput::focus`, and `MockList::state` in `MockPlatform`) with LIFO scope priority and automatic text-input focus guarding so unmodified character keys yield while typing. Native key-event dispatch is wired on the desktop backends — AppKit (`MountHost` single-dispatch responder chain `performKeyEquivalent:` / `keyDown:` / `cancelOperation:` sharing the window registry across pushed pages), GTK 4 (`EventControllerKey`), and WinUI 3 (`KeyDown` on root `Border` with layout-aware `ToUnicodeEx` character resolution and numpad Divide); UIKit and Android provide the `SHORTCUT_REGISTRY` context without hardware-keyboard dispatch yet (`KeyShortcut::has_native_dispatch()` reports native dispatch support). Prototyped search chrome in JMAP Mail ([`demos/jmap-client/src/filter.rs`](../demos/jmap-client/src/filter.rs), [`demos/jmap-client/src/lib.rs`](../demos/jmap-client/src/lib.rs)): compact `NavigationStack` bar adds a `Search` action and reactive `"Search"` title toggling expandable search chrome (`TextInput` with `FocusHandle` and `ReturnKey::Search`, `Clear` + `Cancel` actions, and filter chips), wide mode displays a platform-native shortcut hint badge (`⌘K` / `Ctrl+K`) only on backends with native dispatch, `Primary+K` / `Primary+F` / `/` focus search and `Escape` clears then dismisses (scoped to the visible `Route::Messages` in compact mode), `Primary+R` refreshes, and search chrome, query, filter, and `ListState` scroll position survive opening a message and returning via Back.
2. **Bulk actions and undo** *(Demo prototype)* — JMAP Mail keeps checked message IDs outside the row views and adaptive layouts. Select messages or use a row’s native context menu to enter selection mode. The toolbar can mark read, flag, archive, move via the native sheet, or ask for confirmation before permanent deletion. The status banner offers one undo for an archive or move in the current folder. UIKit reveals Archive with its native collection-view swipe action. Android archives with RecyclerView's trailing-edge swipe. All five backends offer Archive in the row context menu and keep Undo in the status banner. Status labels use native accessibility announcements or live regions (GTK 4.14+ for announcements).
3. **Compose, reply, and draft recovery** — token/chip recipient input, multiline `TextEditor` with IME and keyboard avoidance, native compose modal, and draft recovery across process/activity recreation.
4. **Isolated HTML reader and attachments** — native webview/rich-text embedding recipe with remote resources blocked by default and explicit external-link interception, plus OS file picker, preview, save, and share across sandboxed platforms.
5. **Account storage, OS secrets, and background sync** — private data vs. cache and backup policy (iOS/desktop/Android no-backup), OS secret storage adapters (Keychain, Android Keystore, libsecret, Windows Credential Locker), browser-based OAuth callback, and background sync + notification deep-linking on warm and cold start.
