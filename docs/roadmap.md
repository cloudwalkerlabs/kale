# Roadmap

Where the project stands and what comes next, in priority order. Tick items off as they land, and add new findings to the right phase. Backend-specific detail lives in the backend docs: [android.md](./android.md) and [text-editing-research.md](./text-editing-research.md).

_Last reviewed 2026-12-13, after the JMAP Mail five-platform redesign and gap review (#55)._

## Where we are

**Core (`core/`)** is feature-complete for its current scope: signals, effects, memos, resources, streams, context, and the `Show` / `Switch` / `Match` / `ForEach` control-flow components. It has the bulk of the test coverage.

**Shared UI layer (`ui-core/src/widgets/`)** has the widget traits, `NativeView` and the view registry, modifiers, the Taffy flex bridge, the `List` trait with its shared row host, and list diffing. List diffing and the row host are tested, and so is the Taffy bridge: headless tests with a fake view and measurer cover ordering, measurement, gap and padding, flex items and wrap, plus one test for layout invalidation.

**Tooling.** `cargo kale` (`new` / `run` / `build` / `eject`) with Gradle and Xcode templates, the `kale` facade crate with `kale::app!`, and the `io.cloudwalkerlabs.kale.android` Gradle plugin with `android-lib`.

### Widgets per backend

| Widget | AppKit | GTK | UIKit | Android | WinUI 3 |
|---|---|---|---|---|---|
| Label, Button, Image, Flex, Window | ✅ | ✅ | ✅ | ✅ | ✅ |
| Slider, ProgressIndicator | ✅ | ✅ | ✅ | ✅ | ✅ |
| TextInput | ✅ | ✅ | ✅ | ✅ | ✅ |
| Stack | ✅ | ✅ | ✅ | ✅ | ✅ |
| List | ✅ | ✅ | ✅ | ✅ | ✅ |
| Back handler | n/a | n/a | n/a | ✅ | n/a |

### How far each backend has been verified

| Backend | Verified |
|---|---|
| Android | Run on a Samsung A52, a Samsung A32 (lists) and an API 36 emulator (see android.md) |
| AppKit | `list-demo`, `text-demo`, and `widgets-demo` run on macOS 27. Native controls were exercised in-process. |
| GTK | Builds on Linux. `list-demo` and `text-demo` run on macOS with the `gtk` feature, checked in-process (widget sizes, buffer edits and an offscreen render). |
| UIKit | All four demos run on the iOS 26.4 simulator (iPhone 17). Native text and widget interactions were exercised in-process. |
| WinUI 3 | `flex-demo`, `widgets-demo`, `text-demo`, and `list-demo` built and run on Windows 11 with Windows App Runtime 1.8 (Fluent 2), verified via `RenderTargetBitmap` captures. |

Every backend type-checks from a Linux host, Apple targets included (`cargo check --target aarch64-apple-darwin` / `aarch64-apple-ios`), so CI can cover all four from one Linux runner.

## Phase 0: Hygiene

- [x] Fix the `encoding.rs` doctests, clear the warnings, gate the Apple-only dependencies (#6)
- [x] Replace the AppKit `todo!()` panics with a placeholder and a no-op (#6)
- [x] Point `CLAUDE.md` at `AGENTS.md` (#6)
- [x] CI on GitHub Actions (#8): `cargo fmt --check`, `cargo test --workspace`, `cargo check` of `kale-ui-core` with each backend feature on its target, and `cargo check -p flex-demo` for Android and macOS. Warnings are errors.
- [x] CI: add the Android Gradle build (#9): the Gradle plugin's unit tests and a debug APK build of `flex-demo` through `cargo kale build --target android`
- [x] Drop `dexer`, `dexer-macros` and `android-macros` (about 3.2k lines that `kale-ui-core` no longer used) from the workspace (#10). They are preserved at the `archive/dexer` tag.

## Phase 1: Layout correctness (all backends)

The layout model is the heart of the framework, so it comes before widget breadth.

- [x] **Make modifier signals trigger a relayout** (#11). Each Flex backend runs its measure and layout passes under a `FunctionTracker`, which records the signals they read (modifiers, flex props) and invalidates the platform layout when one changes: `requestLayout` on Android, `queue_resize` on GTK, `setNeedsLayout` / `invalidateIntrinsicContentSize` on AppKit and UIKit. This needed a core fix: the tracker never called back before. Not yet seen running on a device.
- [x] Headless tests for `FlexTaffyContainer` using a fake view and a recording measurer (#12): ordering (including nested components and remove/re-insert), measurement modes, gap and padding, flex grow/shrink, justify/align, and wrap. Findings: in `PerformLayout`, taffy measures leaves with no known dimensions and passes the size as definite available space, so backend measurers must treat that as a constraint. `flex_shrink` defaults to 0, not CSS's 1.
- [x] Add `WithModifier` to the shared `Image` trait so a parent Flex can size images (#13). Every backend's `Image` is already a `NativeView`, so only the trait bound changed. The flex demo now sizes its badge to 48×48.
- [x] Order children in z-order and accessibility order by component order rather than insertion order (#15). `FlexTaffyContainer::insert_child` returns the next sibling in component order, and each backend places the native view before it: `addSubview:positioned:relativeTo:` on AppKit, `insertSubview:belowSubview:` on UIKit, `addView(view, index)` on Android, `insert_before` on GTK. Show/Switch re-inserts no longer land at the end. Not yet seen running on a device.

- [x] Fix the JMAP AppKit resize crash by publishing the demo's measured width
  after native layout. Verified width-only and combined width and height changes
  with a loaded online inbox and an open reader.
  [JMAP resize evidence](../demos/jmap-client/gaps.md)

## Phase 2: Widget parity

- [x] **Lists, part 1.** `List` is in the `Platform` trait and takes modifiers. Backends share `ListRow`, which sets up a row component under the list, captures its native view and disposes it on drop, and `DiffResult::old_index_for_new`. GTK `ListView` keeps a store object per item across moves and content changes, so rows survive both; run under Xvfb (insert, remove, content change, reverse, truncate, hide/show). AppKit `ListView` is an `NSTableView` whose cells own their rows; type-checked only. UIKit and Android get placeholders.
- [x] **Lists, part 2: Android.** `RecyclerView` on top of `ListRow`. List changes reach it as `notifyItem*` calls from the new shared `sequential_updates`, so it animates them and keeps the rows of items that stay. A recycled row ticks at once, so it never shows its old item for a frame. Rows wrap text at the list's width. Run on a Samsung A32 with the new `list-demo` example. Found and fixed along the way: a disposed component stayed in its parent's `children`, so a list recycling rows kept growing that `Vec`.
- [x] **Lists, part 3: UIKit.** A `UICollectionView` with a one-item-wide compositional layout, vertical or horizontal, whose cells own `ListRow`s. Cells size themselves by measuring the row Flex at the layout's width (or height), so text in a row wraps. List changes go through the shared diff into `performBatchUpdates:`, so inserts, removes and moves animate and cells of items that stay are kept. A reused cell ticks at once (the new Apple `tick_now`) so it never shows its old item. Run on the iOS simulator with `list-demo`; CI now type-checks `list-demo` for iOS.
- [x] **Lists, part 4: AppKit.** The `NSTableView` is replaced by an `NSCollectionView` with the UIKit list's compositional layout, so lists can be horizontal too. Items size themselves at the list's width (or height), so text in a row wraps and re-wraps when the window resizes. List changes go through the shared diff into an animated `performBatchUpdates:`. Two AppKit gaps needed handling by hand: it doesn't re-size items after an animated batch or a content change, so the list passes mis-sized visible items back through the layout's self-sizing invalidation; and label, font and button-title changes now relayout their enclosing Flexes (`invalidate_layout`, as on UIKit). Found and fixed along the way: a nested Flex counted its padding twice when its parent measured it, so list rows were 20pt too tall on AppKit and UIKit. `FlexTaffyContainer::measure_as_leaf` now measures inside the padding.
- [x] Fix the same nested-Flex double padding on Android and GTK. Both measured a nested Flex through the native measure call (`View.measure`, `gtk_widget_measure`), which returns its whole size, padding included, and taffy added the padding again. Their child measurers now recognise a nested Flex (`attached_layout` on Android finds the Rust layout behind a `KaleLayout`) and measure it with `measure_as_leaf`. `list-demo` task rows were 20dp too tall on both. Checked on an API 36 emulator and with GTK on macOS.
- [x] **Lists, part 5: `LazyList`.** Backends keep the data signal's value (`ListItems`) instead of copying it into a `Vec` on each change, and list data is meant to be cheap to clone (`Rc<[T]>`). On top of the `List` trait alone, `LazyList` declares a list section by section, as Compose's `LazyColumn` does: `item`, `item_when`, `items`, `items_keyed`, `items_with_comparator` and `items_count`, mixed freely. `list-demo` splits its tasks into "To do" and "Bumped" sections with headers and a footer; run on the iOS simulator, an Android emulator, AppKit and GTK. Not yet: recycle pools per section (a row reused for another section rebuilds its content), sticky headers and counted sections that don't need an entry per row.
- [x] **Lists, part 6: scroll state.** An app-owned `ListState` for `List` and `LazyList`: the first visible index, the offset within it, the visible range, scrolling and can-scroll flags as signals, and `scroll_to(index, align, animated)`; implemented on all four backends. Offset changes wake the runtime when the signal has an active reader. Design and decisions: [list-scroll-state.md](./list-scroll-state.md).
- [x] **TextInput, part 1: the editor contract, on AppKit and GTK.** Following [text-editing-research.md](./text-editing-research.md), `TextInput::new` takes a `TextEditor`, a Rust model that owns the text, the selection and the IME composition (UTF-8 byte offsets). Native edits are proposed to it synchronously, and its edit filter accepts, rejects or replaces each one; selection changes go through a selection filter. App changes reach the views as range edits replayed from a revision log, never as whole-string sets. Marked text is accepted while it is being composed, and the filter judges the composition's net edit when it is committed. Native undo is off. AppKit vetoes edits in `textView:shouldChangeTextInRange:replacementString:` and transforms selections before they apply; GTK handles `insert-text` / `delete-range` before their default handlers and corrects selections after `mark-set`. The new `text-demo` example (digits rejected, "Shout" upper-cases) runs on macOS with AppKit and with GTK, driven in-process: typing, rejection, replacement, composition (accepted, rejected on commit, cancelled), app edits at the caret, typing over a selection, select all and clear all keep the view and the model equal. On GTK, typing over a selection reaches the editor as a deletion and then an insertion, so the filter can reject the insertion alone.
- [x] **TextInput, part 2: UIKit.** A `KaleTextView` (`UITextView` subclass, its own delegate) with the part 1 contract. Edits are proposed in `textView:shouldChangeTextInRange:replacementText:`. UIKit has no hook before a selection change, so `textViewDidChangeSelection:` proposes the new selection and puts back the editor's choice at once. Marked text is a composition. Some input methods set it without asking the delegate, so the `setMarkedText:selectedRange:` override proposes any change the delegate didn't see, found with the new `Edit::between`. App edits are replayed through `replaceRange:withText:`, inside `textWillChange:` / `textDidChange:` (and the selection pair) to the `inputDelegate`, after unmarking any marked text. The view has no undo manager. Type-checked for iOS only: no Mac was available to run `text-demo` on the simulator.
- [x] **TextInput, part 3: Android.** `io.cloudwalkerlabs.kale.KaleEditText`, an `EditText` whose `Editable` (a `SpannableStringBuilder` from `setEditableFactory`) forwards each `replace()` to Rust synchronously and lets it land only if the editor accepts it unchanged. The text stays on the Java side. Selection changes are proposed from `onSelectionChanged` and corrected at once; after a rejected or replaced edit, the input method's caret move is overridden by the editor's. Text with a `SPAN_COMPOSING` span is a composition, which ends when a batch edit finishes without one. App edits drop composing spans and restart input first. Run on a Samsung A32 with the Samsung keyboard. Found and fixed along the way, for every backend: when the filter corrected a committed composition, the caret landed after the corrected characters rather than after the whole commit ("z " upper-cased to "Z " left it before the space).
- [x] **Android:** Slider (`SeekBar`, user changes through `NativeCallback`, now also an `OnSeekBarChangeListener`), ProgressIndicator (a horizontal determinate `ProgressBar`, or the default spinner) and Stack. Stack is a `KaleLayout` running a new shared `StackLayout` rather than a `FrameLayout`, so AppKit and UIKit can share its sizing and placement: children overlap in component order, each at its fixed size or measured size (at most the stack's), placed by `Alignment`. Android has no placeholders left. A new `widgets-demo` example (slider driving a progress bar, a spinner, and a badge stepping through every stack alignment) runs on a Samsung A32. Found and fixed along the way: the AppKit progress bar never showed its value, and an inherent `new_bar(f64)` shadowed the trait's.
- [x] **Stack** on AppKit, UIKit and GTK, all on the shared `StackLayout`. AppKit and UIKit host it in a container view subclass (`layout` / `layoutSubviews`, `sizeThatFits:`, `intrinsicContentSize`; on AppKit an `NSControl`, like Flex, so a parent Flex measures it), and `invalidate_layout` now walks up through stacks as well as Flexes. GTK replaces the `Overlay`, which sized itself to no child and never removed one, with a widget subclass whose `measure` and `size_allocate` run the layout. No backend has placeholders left. `widgets-demo` runs with GTK under Xvfb (slider dragged, ±10, alignments stepped); AppKit and UIKit are type-checked only, as no Mac was available. Found and fixed along the way: the GTK slider bound its value before its range, so it started clamped to 0.

## Phase 3: Runtime and platform hardening

- [x] Run the flex demo on the iOS simulator with `cargo kale run --target ios`. It builds, launches and lays out correctly; nothing needed fixing. Interaction (taps, rotation) is not yet checked by hand.
- [x] **Apple runtime verification.** Ran `text-demo` and `widgets-demo` on macOS 27.2 AppKit and on the iPhone 17 simulator with iOS 26.4. In-process checks covered digit rejection, uppercase replacement, marked-text commit and caret placement, selection and app edits, slider and progress synchronization, the spinner, and every Stack alignment. Fixed a UIKit path where `insertText:` could bypass the editor filter. Physical-device verification stays in Phase 5.
- [x] **Android Back.** `register_back_handler` uses the activity's `OnBackPressedDispatcher`, which connects to the platform dispatcher on supported versions. On the emulator, a handler consumed Back and a later Back fell through to native navigation.
- [x] **Lifecycle and state survival.** All backends expose `APP_LIFECYCLE`. `app!(state = setup_state, view = setup_view)` keeps the state scope alive while Android recreates an Activity or UIKit reconnects a scene. Verified state retention on the Android emulator and by exercising the native scene callbacks on the iOS simulator.
- [x] **Logging and crash safety.** Default `tracing` output goes to logcat, Apple Unified Logging, or stderr on other desktops. iOS logs panics through its panic hook. Android reports JNI library registration failures to the JVM and exposes `JavaObject::try_call` for recoverable operations. Widget calls retain their existing fail-fast behavior for JNI contract errors.
- [x] **Subscriber-indexed scheduling.** The runtime starts from subscribed components and woken futures. It preserves component order and skips scheduler wakeups for unread signals, including list scroll offsets.
- [x] **Android layout JNI.** Cached the method IDs for child measure, measured size, and layout. Verified on the Android emulator. Batching remains a profiling-driven follow-up.
- [x] **Embedding.** `mount_view` mounts a subtree inside an Android Activity or Fragment, an AppKit `NSView`, or a UIKit `UIView` such as an existing controller's view. Verified mounting and cleanup on AppKit and both mobile simulators.

## Phase 4: Production app foundations

[PR #33](https://github.com/cloudwalkerlabs/reactive/pull/33) merged the production app foundations and records native screenshots from all five backends.

Native interaction checks used `navigation-demo`:

- On AppKit, GTK, and Windows 11 WinUI, the home counter stayed at 1 after pushing Details and popping Home, and again after switching to Settings and back. Cancelling an alert and dismissing a sheet both updated the Settings action label.
- On the iPhone 17 simulator (iOS 26.4), UIKit reported a cancelled interactive pop after a short edge swipe. Details stayed visible. A completed edge swipe returned to Home with the counter at 1, as did the demo’s Return home button. The alert, sheet, and long-press context menu each updated the action label.
- The Android emulator checks recorded in PR #33 covered hardware Back, app-driven and native tab switching with retained state, and native alert presentation and dismissal.

- [x] **Forms, focus and everyday controls** ([forms-and-interaction.md](./forms-and-interaction.md)):
  - [x] `TextInput` placeholder, enabled and read-only state on all five backends.
  - [x] App-owned `FocusHandle` (`is_focused`, `request_focus`, `blur`) for form navigation and dismissing mobile keyboards.
  - [x] Native `Toggle` (switch) and `Divider` (separator) on all five backends.
  - [x] Single-line text entry and return-key submission. Keyboard hints on Android, UIKit, and GTK.
  - [x] `SecureInput` with a native password field and `TextEditor` text on all five backends.
  - [x] Non-virtualized `ScrollView` with a retained child subtree on all five backends.
  - [x] Native `Picker` with reactive choices and selection on all five backends.
  - [x] `Pressable` for native button behavior around custom row or card content.
- [x] **Styling, theming and mobile insets** ([styling-and-insets.md](./styling-and-insets.md)):
  - [x] Semantic and explicit `Color`, `Label` color, font weight and ellipsis, and `Image` content fit.
  - [x] Kale UI `COLOR_SCHEME` (Light/Dark) context signal in hosted views.
  - [x] Native `Button` roles.
  - [x] `SurfaceStyle` for backgrounds, corners, borders, and opacity on Flex and Stack.
  - [x] Kale UI `WINDOW_INSETS` (`safe_area` + `ime` keyboard overlap) and opt-in edge-to-edge `Window` mode.
- [x] **Navigation, modals and multi-screen flows** ([navigation-and-modals.md](./navigation-and-modals.md)):
  - [x] Shared `HostedView` primitive (generalizing `ListRow`'s private-registry host) for mounting and disposing subtrees.
  - [x] App-owned `NavStack<R>` route state.
  - [x] `NavigationStack` with iOS interactive swipe-back and Android back-handler integration.
  - [x] `TabView` native implementations across all five backends, verified on Android, UIKit, AppKit, GTK, and WinUI 3 plus headless `TestHarness` state-retention tests.
  - [x] Transient native surfaces: `Alert`, `Sheet`, `ContextMenu`, and desktop secondary `Window::on_close_request` hooks on all five backends.
- [x] **Accessibility, localization and app testing** ([production-readiness.md](./production-readiness.md)):
  - [x] `Accessibility` metadata (`label`, `hint`, `role`, `hidden`) on `NativeView` for VoiceOver, TalkBack, AT-SPI, and UI Automation.
  - [x] `LOCALE` and `LAYOUT_DIRECTION` (RTL) signals wired into Taffy across all five backends.
  - [x] Headless `MockPlatform` + `TestHarness` (`test-utils` feature) so app authors can unit-test components in `cargo test`.
- [x] **Windows backend (WinUI 3)** ([windows-research.md](./windows-research.md)):
  - Native Windows backend in `ui-core/src/winui/` using WinUI 3 (`naui-winui3` + `windows`) with a custom `Panel` subclass for `FlexTaffyContainer`/`StackLayout`, `DispatcherQueue` tick loop, viewport-virtualized `ScrollViewer` + `Panel` `List` with row recycling and `ListState`, and `TextBox` editor; all four demos (`flex-demo`, `widgets-demo`, `text-demo`, `list-demo`) run on Windows 11, and CI runs `windows-latest`.
  - Follow-up: `DesktopWindowXamlSource` embedding and Windows packaging (self-contained / MSIX) in `cargo kale`.

### JMAP app follow-ups

The [post-JMAP framework plan and handoff](./jmap-framework-handoff.md) sequences
the confirmed gaps from the [email client gap review](../demos/jmap-client/gaps.md)
into PR-sized waves with backend touchpoints and acceptance checks. Prioritize
removing the backend-specific sizing and viewport workarounds in `demos/jmap-client`
before adding new structural hosts.

**Wave 1 — Layout constraints and backend parity**

- [x] **Min/max sizing modifiers.** Added `min_width`, `min_height`, `min_sized`,
  `max_width`, `max_height`, and `max_sized` to `CommonModifiers`, Taffy
  `CoreStyle`, and `StackLayout`, guarded GTK `measure_axis` against
  `for_size < minimum` warnings, added `FlexTaffyContainer::compute_clamped_layout`
  so WinUI auto-sized containers re-layout children to fit finite bounds (e.g.
  320px), and removed the platform-specific row and setup-form sizing
  workarounds in `demos/jmap-client`.
- [ ] **Narrow-width leaf `MinContent` and GTK allocation audit (Wave 1.1a).**
  Verify and fix narrow/zero-width wrapping leaf measurement across WinUI,
  Android, AppKit, and UIKit so a wrapping `Label` measured at a narrow definite
  width returns a sane height (never collapsing to zero or a single-character
  column); ensure GTK never allocates a child below its GTK minimum after
  `min_width(0)`; and note that Stack/leaf measure callbacks only express limits
  (not exact sizes), so `min_width`/`min_height` alone cannot drive
  height-for-width re-measurement.
- [ ] **Upgrade Taffy 0.10.1 → 0.16.x+.** Dedicated PR validated against
  `taffy_tests.rs` and the five-backend demo checks. Once
  [DioxusLabs/taffy#1298](https://github.com/DioxusLabs/taffy/pull/1298) and
  [DioxusLabs/taffy#1398](https://github.com/DioxusLabs/taffy/pull/1398) ship,
  revisit the leaf `max_size` cap in `FlexTaffyContainer::compute_child_layout`
  and the `Definite` clamp in `compute_clamped_layout`.
- [x] **Android `Label` text alignment parity.** Resolved `Label::alignment`
  (and default `Leading` labels) through `LAYOUT_DIRECTION` across all five
  backends: Android uses `TEXT_ALIGNMENT_GRAVITY` with physical
  `Gravity.LEFT`/`CENTER_HORIZONTAL`/`RIGHT`, GTK and WinUI set native
  direction (`set_direction` / `FlowDirection`) directly from
  `LAYOUT_DIRECTION` (with GTK multiline `Justification`), and AppKit/UIKit
  resolve to physical `NSTextAlignment`. Removed the extra centering wrapper
  row in `demos/jmap-client/src/actions.rs`.
- [x] **GTK initial `List` scroll position.** Reproduced and fixed the GTK 4
  `ListView` anchor shift in `ui-core/src/gtk/ui/list_view.rs`: prepending or
  replacing items at index 0 while at the start (or before first layout) now
  routes a low-priority pin-to-start through `GtkListScroll` so newly mounted
  inboxes start at row 0 without overriding explicit `ListState` requests.
- [x] **Cross-backend `List` start-of-list anchoring parity and 10k-item scalability.**
  Brought Android (`KaleListAdapter.StartAnchor` + `pinToStart`) and WinUI
  (`ViewportModel::is_at_start` + bounded global measured-extent estimate) up
  to the documented start-of-list anchoring contract on index-0 prepend and
  dataset replacement, bounded `list_diff` prefix/suffix stripping and Myers
  trace memory for 10,000+ item replacements/filters, and verified WinUI 3
  viewport virtualization on 10,000-item lists on Windows 11.

**Wave 2 — Live content bounds and adaptive layout**

- [x] **Shared `CONTENT_BOUNDS` context signal.** Exposed `ContentBounds` and
  `CONTENT_BOUNDS` from `Window`, `NavigationStack`, and `TabView` hosts across
  AppKit (`MountHost` + `NSDefaultRunLoopMode`), UIKit (`RootView` + safe-area
  bounds), Android (`KaleWindowLayout` + `View.post`), GTK
  (`KaleViewportHost` + `glib::idle_add_local_once`), WinUI (`Border` +
  `SizeChanged` + `DispatcherQueue::TryEnqueue`), and `MockPlatform`
  (`TestHarness::set_content_bounds`). Deleted `demos/jmap-client/src/viewport.rs`
  and its macOS `objc2` dependencies so desktop, tablet, and mobile backends
  share the same adaptive layout branch.
- [x] **`ListState` scroll restoration across layout remounts.** Preserve the
  last settled first-visible index and offset across compact/wide remounts.
  Wait for the replacement list's native scroll to settle before publishing
  its position. Explicit scroll requests take precedence.

**Wave 3 — Command semantics, theme roles, and reader/chrome ergonomics**

- [x] **`Pressable` `enabled` and `selected` states.** Bound both signals across
  the five native backends and `MockPlatform`, and adopted them in JMAP Mail
  commands, folder entries, and message rows. WinUI exposes selection through
  UI Automation item status.
- [x] **Theme color roles for selection and inverse surfaces.** Added paired
  selection, inverse surface, and accent foreground roles to `ThemeColors`.
  JMAP Mail uses the selection pair and a checkmark on its active message row.
  See the [theming manual](./manual/03-ui/modifiers-and-styling.md#4-reusable-components-projecting-theme-tokens).
- [x] **Selectable read-only text.** Added opt-in `.selectable(...)` on `Label`
  across AppKit (`NSTextField`), UIKit (non-editable non-scrolling `UITextView`
  while keeping plain labels on `UILabel`), Android (`TextView`), GTK
  (`gtk4::Label`), WinUI (`TextBlock`), and `MockPlatform`, and enabled it on
  JMAP Mail reader prose and headers.
- [x] **Native toolbar commands and desktop keyboard list navigation.** Added
  `NavigationStack::route_options`, `NavRouteOptions`, and `NavBarAction`
  (reactive title, icon, accessibility label, enabled, and callback) across
  UIKit (`UINavigationItem`), Android (`android.widget.Toolbar`), AppKit, GTK 4
  (`gtk4::HeaderBar`), WinUI 3, and `MockPlatform`; added arrow-key, Home/End,
  and Enter/Space keyboard list navigation across AppKit, GTK 4, and WinUI 3;
  and moved JMAP Mail's compact Folders/Refresh/Back controls into native bar
  chrome (deleting the `#[cfg(target_os = "ios")]` back-bar workaround).

**Wave 4 — Native drawer, Android Material bottom sheet, and adaptive recipes**

- [x] **Android Material `BottomSheetDialog` host and sizing contract.** Added
  `KaleSheetContainer` (viewport-capped natural sizing for flex-growing
  scrollable sheets + `WindowInsetsCompat.Type.ime()` avoidance), switched
  Android vertical `ScrollView` to `NestedScrollView` for nested sheet drag,
  added `MaterialBottomSheetHost` (`BottomSheetDialog` when Material is on the
  classpath with platform `Dialog` fallback, focus restoration, and single
  dismissal updates), exposed `SheetOptions` (`peek_height`, `start_expanded`,
  `draggable`), matched collapsed-`ScrollViewer` sizing in WinUI `SheetPanel`,
  removed the fixed-height workarounds in `demos/jmap-client`, and documented
  Material setup in [native-project-upgrades.md](./native-project-upgrades.md#material-components-and-bottom-sheets).
- [x] **Leading-edge drawer and adaptive sidebar/split-view recipes.** Added
  `NavigationDrawer` (`DrawerPlatform`) across all five backends and
  `MockPlatform`: Android `KaleDrawerLayout` (`androidx.drawerlayout.widget.DrawerLayout`
  with `GravityCompat.START` RTL mirroring, focus containment, TalkBack isolation,
  Back priority ahead of `NavigationStack`, and focus restoration), WinUI 3
  leading-edge `Grid` overlay drawer, GTK 4 `Overlay` translated drawer, and AppKit/UIKit leading-edge
  drawer hosts; adopted `NavigationDrawer` in `demos/jmap-client`; and published
  the five-backend control matrix in [navigation-and-modals.md](./navigation-and-modals.md#shipped-five-backend-control-matrix)
  plus Apple/GTK/WinUI/Android adaptive sidebar & split-view recipes in
  [navigation-and-tabs.md](./manual/04-navigation/navigation-and-tabs.md#adaptive-sidebar--split-view-recipes).

**Wave 5 — Next mail-workflow probes (prototype in demo before standardizing)**

- [x] **Search chrome and desktop shortcuts.** Added window-scoped keyboard
  shortcuts (`Key`, `KeyModifiers`, `KeyShortcut`, `ShortcutRegistry`,
  `register_shortcut`, and `TestHarness::press_shortcut`) with native dispatch
  on AppKit, GTK 4, and WinUI 3 (LIFO scoping, automatic cleanup, layout-aware
  character resolution, and text-input focus guarding; UIKit and Android provide
  the registry context without hardware-keyboard dispatch yet), and prototyped
  JMAP Mail search chrome (compact `NavigationStack` Search action + expandable
  bar with `FocusHandle`, `ReturnKey::Search`, Clear/Cancel, and filter chips;
  wide `⌘K`/`Ctrl+K` hint badge gated on `KeyShortcut::has_native_dispatch()`;
  `Primary+K`/`Primary+F`/`/`/`Escape` scoped to visible messages + `Primary+R`
  refresh; query, filter, and scroll retention across reader Back navigation).
- [x] Prototype keyed multi-selection, bulk actions, and move/archive undo in JMAP Mail.
- [x] Prototype swipe-to-archive on UIKit and Android, with the row context menu
  offering Archive across all backends. Mail status banners request native
  accessibility announcements on all five backends (GTK 4.14+ for speech).
- [ ] Prototype compose/IME/draft recovery, isolated HTML reader and OS attachment handling,
  OS secret storage and offline recovery, and background sync + notification
  deep-linking.

## Phase 5: Distribution

- [ ] Add a `cargo-kale` compatibility diagnostic so out-of-date generated
  native projects (such as missing iOS vector asset catalogs) fail loudly
  instead of launching with blank icons. Keep the JMAP bundled SQLite simulator
  build as a smoke check for the iOS helper's Cargo host SDK, and verify WinUI
  debugger symbols for packages with both a desktop binary and a native library.
  [JMAP packaging evidence](../demos/jmap-client/gaps.md)

- [x] **Upgradeable ejected native projects** ([native-project-upgrades.md](./native-project-upgrades.md)): Android `io.cloudwalkerlabs.kale.android.application` standalone host convention (#37), versioned iOS `cargo-kale kale ios-build` helper (#38), and desktop `kale_main` export + CMake GTK4 consumer contract validation (#39).
- [x] **Native component packaging & crate layout** (#86): Cargo-first companion metadata under `[package.metadata.kale.component]` (`schema = 1`), `cargo kale native-dependencies` discovery (#110), Android Gradle plugin AAR integration (#112) and end-to-end fixture (#113), iOS Swift package probe (#111) and XcodeGen wiring (#129), plus the decision to keep the current crate boundaries for now (#130). Follow-up: public registry/device distribution testing and optional `LazyList` extraction if independent releases become useful.
- [ ] Publish a shared `Kale` CMake config package (`KaleConfig.cmake`, `KaleConfigVersion.cmake`, `kale.h`, `kale_add_crate` / `kale_install_crate`) for native GTK and Windows CMake hosts, implementing the `cdylib` and relocatable linkage contract validated in [native-project-upgrades.md](./native-project-upgrades.md) (#39).
- [ ] Release packaging in `cargo kale` ([production-readiness.md](./production-readiness.md)): Android AAB + release signing + `android-lib` R8/ProGuard keep rules, iOS archive/export + real-device run, macOS `.app` bundling, and bundling `resources/` into mobile packages.
- [ ] Publish `android-lib` and the Gradle plugin to Maven Central and the Gradle Plugin Portal.
- [ ] Publish `kale-core`, `kale-resources`, `kale-ui-core`, `kale`, `kale-resources-build`, and `cargo-kale` to crates.io.
- [ ] A second example app that exercises lists, text input and async resources. The flex demo no longer covers async resources after #6. `list-demo` covers lists and `text-demo` text input.
- [ ] Expand `getting-started.md` into a short guide covering signals → components → layout → native escape hatch.
