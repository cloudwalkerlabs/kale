# Reactive gaps for a full email client

The [original read-only demo](../../docs/jmap-client-plan.md) now includes
local search over loaded summaries and single-message actions in the reader
and row context menu. The next milestones should exercise server search, bulk actions,
composition, attachments, and account and background integration. The app owns
JMAP requests, mail data, sync policy, and send semantics. Reactive's work is to
make those flows straightforward to build with native controls and platform
services. The [roadmap](../../docs/roadmap.md#jmap-app-follow-ups) tracks that work.

## Findings from the five-platform mailbox redesign

The review used the sample mailbox on AppKit, UIKit, Android Views, GTK and
WinUI. Open **Saturday at the tide pools** for a long preview and a multiline
body. **Proofs for the field journal** has an attachment and **June volunteer
roster** is flagged. These make missing text and displaced trailing icons easy
to spot. The desktop captures used the native window renderers. Mobile checks
used an iPhone 17 simulator and a Pixel 8 emulator. These observations cover
the captured layouts. Large type, dark mode and screen readers still need a pass.

### Layout issues still handled in the app

| Gap | What happened and how the demo handles it | Framework acceptance check |
| --- | --- | --- |
| Shrinking text beside fixed controls *(Resolved in demo)* | Previously used a platform-conditional `width(0)` workaround in [the row helper](src/panes.rs). Now uses shared `CommonModifiers::min_width(0)` across all five backends with GTK `measure_axis` clamped to `for_size >= minimum`, keeping timestamps and status icons visible with no GTK measurement warnings. | Verified across AppKit, UIKit, Android, GTK, and WinUI (including 320 and 370 logical px) plus headless `FlexTaffyContainer` tests. |
| Maximum width for a centered form *(Resolved in demo)* | Previously used a separate `#[cfg(target_os = "windows")]` rule in the [setup form](src/panes.rs). Now uses shared `CommonModifiers::min_width(0)` + `max_width(460)` with flex grow/shrink across all five backends, plus WinUI `FlexState::measure` re-layout when clamping an auto-sized container to a finite available width. | Verified across AppKit, UIKit, Android, GTK, and WinUI (including 320 logical px) plus headless nested-Flex `FlexTaffyContainer` tests. |
| Native label alignment *(Resolved in demo)* | Previously the [action strip](src/actions.rs) wrapped each centered caption in an extra row because Android `TextView` only set `textAlignment` without matching `gravity`. Android now sets both `Gravity.TOP \| START/CENTER_HORIZONTAL/END` and `TEXT_ALIGNMENT_*`, AppKit/UIKit/GTK/WinUI resolve `TextAlignment` against `LAYOUT_DIRECTION` (with GTK `Justification` for wrapped lines), and the extra wrapper row is removed. | Verified across AppKit, UIKit, Android, GTK, and WinUI plus `TextAlignment::resolve` unit tests. |
| Custom command semantics | [Pressable](../../ui-core/src/widgets/pressable.rs) has no shared enabled or selected signal. The demo guards clicks, dims unavailable actions and adds selection to accessibility labels. A dimmed action can still appear enabled to assistive technology. | Bind enabled and selected state to native controls. Verify keyboard, pointer, VoiceOver and TalkBack behavior while a change is pending and after a rejected change. Restore focus after a modal closes. |
| Color roles | Platform secondary backgrounds alone did not distinguish the selected message in light AppKit. | Wave 3.2 supplies paired theme colors. Message rows use `selection` and `on_selection` plus a checkmark and native selection semantics. The sidebar and toolbar retain their [brand colors](src/design.rs). |

### Backend fixes made during capture

- **AppKit scroll background.** The folder list showed a white rectangle
  inside the dark sidebar, including below the last row. The [scroll host](../../ui-core/src/appkit/ui/scroll_view.rs)
  now leaves the background to its parent. Setup supplies its own background.
  Check both short and overflowing content over a colored surface.
- **GTK and WinUI pressables.** Custom rows inherited ordinary button chrome.
  [GTK](../../ui-core/src/gtk/ui/pressable.rs) now uses the flat style.
  [WinUI](../../ui-core/src/winui/pressable.rs) uses the subtle style with zero
  padding and stretches both the host and its content. Confirm the entire row
  is clickable and the focus ring, hover and pressed states remain visible.
  These changes affect every custom pressable, including other demos.

### Packaging and capture checks

An older installed CLI generated an iOS project without the new image sets.
The app launched with blank menu, refresh and action icons. Rebuilding
`cargo-reactive` from this checkout and regenerating the project staged all
18 image sets. A successful Rust build alone cannot catch this mismatch.
Check that the generated catalog contains every vector referenced by the
app and that the installed simulator app renders the plane and search icons.
A CLI compatibility diagnostic would make this failure easier to find.

*(Resolved)* The GTK capture harness previously requested row zero after the first layout because the initial snapshot showed the end of the inbox. Reproduced on a normal GTK 4 launch: when `LazyList` initially mounted a trailing item (such as "Load more messages") and then prepended inbox rows at index 0, `GtkListView` anchored on that trailing item and scrolled to the bottom (`upper - page`). `ui-core/src/gtk/ui/list_view.rs` now resets the anchor to row 0 whenever items are inserted at index 0 while the list is at the start or not yet mapped, keeping row 0 visible on initial mount and after opening and closing a reader.

## Start with the gaps the reader exposed

### Drawer and native folder navigation *(Resolved)*

Reactive now ships [`NavigationDrawer`](../../ui-core/src/widgets/drawer.rs) (`DrawerPlatform`) across all five backends and `MockPlatform`: Android uses `ReactiveDrawerLayout` (`androidx.drawerlayout.widget.DrawerLayout` with `GravityCompat.START` RTL mirroring, edge-swipe, focus containment, TalkBack isolation, Back priority ahead of nested `NavigationStack` pops, and input + accessibility focus restoration), WinUI 3 uses a leading-edge `Grid` overlay drawer (`Border` pane + scrim `Button` with `FlowDirection` RTL mirroring and Escape dismissal), GTK 4 uses `gtk4::Overlay` with an animated leading-edge pane, and AppKit/UIKit use native leading-edge drawer views with scrim, RTL mirroring, VoiceOver/responder isolation, and focus restoration. Compact JMAP Mail (`src/lib.rs`) now wraps its `NavigationStack` in `NavigationDrawer`, while wide layouts keep the persistent sidebar driven by the same shared folder and selection signals above `CONTENT_BOUNDS`. Platform-idiomatic split-view recipes (Apple `UISplitViewController`/`NSSplitViewController`, GTK `AdwOverlaySplitView`/`gtk4::Paned`, WinUI `NavigationView`) and the accurate five-backend control matrix are documented in [navigation-and-tabs.md](../../docs/manual/04-navigation/navigation-and-tabs.md#adaptive-sidebar--split-view-recipes) and [navigation-and-modals.md](../../docs/navigation-and-modals.md#shipped-five-backend-control-matrix). [Demo shell](src/lib.rs) ·
[Folder choices](src/panes.rs) · [Android drawer host](../../android-lib/src/main/java/io/cloudwalkerlabs/reactive/ReactiveDrawerLayout.java)

**Acceptance.** The folder picker opens from the toolbar, follows the leading
edge in RTL, exposes the selected folder to assistive technology, and closes on
selection or native dismissal. While modal, it contains focus and isolates the
inbox. Back closes it before popping a message, and dismissal without a choice
returns focus to the trigger.

### Material bottom sheet on Android *(Resolved)*

Android `Sheet` now mounts inside a Material 3 `BottomSheetDialog` via `MaterialBottomSheetHost` whenever `com.google.android.material:material` is on the classpath (provided automatically by `standalone-host`, with a platform `Dialog` fallback for minimal embedding hosts). `ReactiveSheetContainer` measures flex-growing scrollable sheet bodies against the available viewport height (accounting for system bars and IME insets) so sheets expand naturally up to the viewport cap and scroll beyond it, and vertical `ScrollView` uses `NestedScrollView` for nested bottom-sheet drag handoff. `Sheet` exposes `.peek_height(...)`, `.start_expanded(...)`, and `.draggable(...)` via `SheetOptions`, restores focus on close, and delivers a single state update across Back, scrim tap, drag, and explicit dismissal. WinUI `SheetPanel` applies the matching collapsed-`ScrollViewer` sizing contract in `ContentDialog`. The fixed `height(390)` and `height(340)` workarounds in `src/panes.rs` and `src/actions.rs` have been removed, and Material setup for custom/ejected Android hosts is documented in [native-project-upgrades.md](../../docs/native-project-upgrades.md#material-components-and-bottom-sheets). [Android host](../../android-lib/src/main/java/io/cloudwalkerlabs/reactive/ReactiveDialogs.java) ·
[Material host](../../android-lib/src/main/java/io/cloudwalkerlabs/reactive/MaterialBottomSheetHost.java) ·
[Sheet container](../../android-lib/src/main/java/io/cloudwalkerlabs/reactive/ReactiveSheetContainer.java)

**Acceptance.** A long folder list measures against the available viewport and
scrolls or expands naturally with large text and the keyboard open. Back,
scrim tap, drag, and explicit dismissal update the open state once and restore
focus. The app can remove its fixed-height workaround.

### Adaptive list and detail layout

The demo hand-builds fixed-width columns and switches to a navigation stack at
960 logical pixels using the shared `CONTENT_BOUNDS` context signal across all
five backends (the local `src/viewport.rs` probes have been removed). The
selected message survived AppKit resize, but the first visible inbox row
shifted. Preserve `ListState` scroll position across layout remounts (Wave 2.2)
and provide an adaptive list/detail recipe or host with a resizable sidebar on
desktop and a stack on compact screens. [Shell](src/lib.rs) ·
[Window API](../../ui-core/src/widgets/window.rs)

**Acceptance.** Resize an iPad or desktop window and rotate or split-screen an
Android device with marker rows and a message open. Preserve the current folder,
message, list anchor and offset, and logical Back destination. Verify the panes
at large system text sizes.

### Native commands, row selection, and reader text *(Resolved)*

Compact navigation now places Folders, the active folder title, and Refresh in
the native `NavigationStack` bar via `NavigationStack::route_options`
(`UINavigationItem` on UIKit, `android.widget.Toolbar` on Android, native
header bars on AppKit, GTK 4, and WinUI 3), and pushed reader screens use the
native Back button (removing the `#[cfg(target_os = "ios")]` back-bar
workaround). Message rows use `Pressable::selected`, paired `ThemeColors`
selection roles, and reactive accessibility labels. The reader's subject,
header metadata, and body opt into native text selection via
`Label::selectable(true)` across all five backends. Recycled desktop lists
(`NSCollectionView`, `gtk4::ListView`, WinUI `List`) support arrow-key,
Home/End, and Enter/Space keyboard navigation and row activation.
[Mail shell](src/lib.rs) · [Mail panes](src/panes.rs) ·
[NavigationStack API](../../ui-core/src/widgets/navigation_stack.rs) ·
[List API](../../ui-core/src/widgets/list.rs) · [Label API](../../ui-core/src/widgets/label.rs)

**Acceptance.** Arrow keys and activation work in a recycled desktop list,
assistive technology announces selection and asynchronous status changes, and
users can select and copy readable message text. Exercise the same commands
through platform menus or touch controls as appropriate.

## Extend the demo to test the rest of the client

These are source-audit candidates and next-workflow probes. Each needs a native
prototype before committing to a shared API.

| Mail workflow | Reactive gap to investigate | Milestone check |
| --- | --- | --- |
| Search and thread navigation *(Search chrome & shortcuts prototyped)* | Shipped window-scoped `register_shortcut` (`KeyShortcut`, `KeyModifiers::PRIMARY`, LIFO scoping, text-input focus guarding) with native dispatch on desktop backends (AppKit, GTK 4, WinUI 3) and `MockPlatform`; UIKit and Android provide the registry context without hardware-keyboard dispatch yet. JMAP Mail wires `Primary+K`/`Primary+F`/`/` (focus search) and `Escape` (clear then dismiss) scoped to visible messages plus `Primary+R` (refresh), adds a compact `NavigationStack` Search bar action with expandable search chrome (`FocusHandle`, `ReturnKey::Search`, Clear/Cancel, filter chips), shows a `⌘K`/`Ctrl+K` hint in wide mode only when `KeyShortcut::has_native_dispatch()` is true, and retains search chrome, query, filter, and list scroll across Back. Grouped thread rows remain a future recipe. | Verified search chrome, `ReturnKey::Search` submit, Back query & scroll retention, and shortcut behavior across AppKit, UIKit, Android, GTK 4, WinUI 3, and headless `TestHarness`. |
| Archive, move, flag, and delete *(Bulk actions, move undo, and swipe prototyped)* | Checked IDs survive row recycling, filtering, and layout changes within a folder. The toolbar uses the native move sheet and delete confirmation. Swipe a row toward the leading edge to reveal Archive on UIKit or to archive directly on Android. The row context menu offers Archive on every backend. The status label uses VoiceOver announcements, Android's polite live region, GTK's announcement API on 4.14+, and a WinUI UI Automation notification. | The sample tests check inbox order after single-row and bulk undo. The online tests cover partial failure recovery and preserve pre-existing destination memberships on undo. Native simulator checks exercise swipe and Undo on UIKit and Android. TalkBack's speech display confirmed the first and repeated archive announcements. A Windows UI Automation listener received both notifications. Narrator speech still needs manual verification. |
| Compose, reply, and draft recovery | Prototype recipient entry with suggestions and removable tokens, multiline composition and attachments with the keyboard visible, and a native compose presentation. Use `TextEditor` and test plain text first. Evaluate rich text and formatting commands with real editing requirements. | Create a draft, add recipients using keyboard and touch, edit with an IME, dismiss or recreate the screen, recover the draft, and send or retry a failed send. |
| Read HTML and open attachments | The demo deliberately extracts inert text. Provide a native embedding recipe for an isolated message renderer with blocked remote resources by default and explicit external-link handling. Verify system file picking, preview, open/save, and share across sandboxed platforms. | Read formatted mail without fetching remote content, open a link through the OS, attach a file picked by the OS, and preview or save a received file. |
| Account setup and offline mail | The demo resolves app-data directories per platform and saves a test token in SQLite. Provide guidance or a service adapter for private storage, cache and backup policy, OS secret storage, and browser-based sign-in with a native callback. Use lifecycle and idempotent work recipes for offline drafts and queued operations. | Sign in again after relaunch, recover a draft or queued send after process termination, reconnect safely, and forget the account's credentials and cached data. |
| Background updates and notification open | Document or wrap per-platform scheduling, notification permissions and delivery, and cold-start routing to a message. Drive scheduling probes with a fixture. | Open a new-mail notification into the correct account, folder, and message on both warm and cold launch, with a usable fallback for removed mail. |

## Developer experience and platform guidance

- **Show which controls ship and how they behave.** The roadmap previously
  called `Sheet` a bottom sheet across backends. Publish the actual backend
  mappings, supported behaviors, and runnable recipes for a compact inbox,
  sidebar, native toolbar, and modal actions. Use the mail shell to check how
  each platform expects Back, focus, shortcuts, system text sizing, and RTL to
  work. [Navigation and modals](../../docs/navigation-and-modals.md)
- **Make native integrations easy to adopt and maintain.** The native-view
  guide covers view embedding. Add a runnable example of hosting a Reactive
  form inside a controller- or dialog-owned surface. Document adding a Material
  dependency and theme to the Android build, registering platform callbacks,
  disposing the hosted subtree, and maintaining those changes through native
  project upgrades. Test the recipe from a clean generated project.
  [Native-view guide](../../docs/manual/06-native/native-views.md) ·
  [Native project upgrades](../../docs/native-project-upgrades.md)
- **Make it repeatable to verify native behavior.** Keep the fixture flows
  deterministic and document how to run the same mail smoke scenarios on each
  backend. Pair headless state and navigation assertions with native checks for
  layout, Back and dismissal, keyboard focus, and assistive technology.
  [Testing guide](../../docs/manual/05-app/testing.md)

## Demo implementation and validation notes

| Area | Finding and follow-up |
| --- | --- |
| AppKit message rows | The native button used by `Pressable` drew its default title over custom content. The backend now clears the stock title. Each message row still supplies a reactive accessibility label. Exercise a recycled row using keyboard and VoiceOver after the item changes. Confirm that the new label and native activation are both available. |
| AppKit online window resize | The original viewport probe wrote its width signal during native layout. AppKit could recycle a row and synchronously tick the reactive scope, which replaced the active collection before AppKit finished laying it out. The probe coalesces measurements and publishes after native layout, in the default run-loop mode. During a live drag the current layout stays mounted until mouse tracking ends, so AppKit can finish invalidating the outgoing collection’s items before its data source is detached. Verified 1180 × 720 → 850 × 720 → 1180 × 720 and 1180 × 720 → 850 × 700 → 1180 × 720 with an online inbox and a message open. The selected body survived both round trips without another detail request. Repeated window-edge drags also exercised fresh setup, the sample inbox, the open reader, and setup after closing the sample account. The selected body survived the reader drags. |
| AppKit setup and reader sizing | AppKit sized the scroll document to its intrinsic width while the viewport already filled the window. The document now follows the viewport frame. The wide reader uses the remaining Flex width and wraps its body without an explicit width signal. Verified a 1180 × 720 setup and a 680 × 260 setup with a vertical scrollbar. The document matched the available width at both sizes. |
| AppKit resize responsiveness | The three-pane screen applied a reactive reader width on every resize step. AppKit also re-applied identical frames and sent layout diagnostics through Unified Logging before filtering. The reader now follows native Flex sizing, and layout changes publish a reactive value only at the breakpoint. In a 73-step programmatic resize with a sample message open, median synchronous resize and layout time dropped from 105 ms to 33 ms in debug. The updated release build measured 13 ms. |
| iOS packaging with native dependencies | Xcode supplied the iOS SDK to Cargo, which also builds SQLite's C dependency for the macOS host through the migration macro. The host compile failed with a missing standard header. The CLI now supplies the macOS SDK to the Cargo invocation so that host builds can resolve headers and the target tooling can select the iOS SDK. Keep a packaged simulator build with a host-side C dependency in validation for changes to the iOS helper. |
| Windows build output | Cargo warns that the desktop executable and the library produce the same PDB name. The debug build completed and launched on WinUI. Check debugger symbol loading on MSVC and investigate naming for packages that emit desktop binaries and mobile libraries together. |

## Fixture shell coverage

- **AppKit, macOS.** Built the demo and captured setup and the three-pane reader. The wide screenshot starts with a fixture message selected in a temporary capture build.
- **Android emulator.** Built and installed through `cargo reactive`. Opened the Inbox and a message, returned with hardware Back, opened and dismissed the folder picker, switched to Drafts and Archive, and disconnected. Appended an Inbox page while scrolled and verified the same visible rows after opening a message and returning with Back. Rotated between compact and wide at a test density and verified that the open message remained selected in both directions.
- **UIKit, iPhone simulator.** Built and installed through `cargo reactive`. Opened the Inbox and a message, returned with the native edge swipe, opened the picker, and selected the empty Drafts folder.
- **GTK, Linux.** Built on Linux and captured setup and the compact reader under Xvfb. The reader screenshot uses a temporary capture build with a fixture message selected.
- **WinUI, Windows 11.** Built on Windows and used UI Automation to open the Inbox in an interactive desktop session. Captured setup and Inbox with the native renderer.

The headless tests cover page lengths and stable IDs, selection and page retention through refresh, folder changes, and reset. Full screen-reader traversal, focus restoration, and native list scroll restoration across a width change remain unverified.

## Online browsing coverage

- **AppKit, macOS.** Captured setup and a wide inbox populated via HTTPS by a localhost JMAP fixture. The temporary build trusted the fixture CA and started from an isolated SQLite profile. The fixture exercised connect, save, rejection of a replacement token, reopening, a three-page inbox, an empty folder, and disconnect. The server supplied an 18-ID query limit, a seven-ID get limit, out-of-order get responses, and a missing ID at a page boundary.
- **Android emulator.** Packaged and installed the app with internet permission and bundled SQLite. Captured setup and sample mail. Verified native Back, folder selection, the empty Drafts state, and returning to setup.
- **UIKit, iPhone simulator.** Packaged and installed with the updated iOS build helper. Captured setup and sample mail. Verified edge-swipe Back and the empty Drafts state.
- **GTK, Linux.** Built and launched on Linux. Captured setup and sample mail in Xvfb using GTK’s Cairo renderer after Vulkan produced blank frames.
- **WinUI, Windows 11.** Built and launched on Windows. Captured setup and sample mail in the interactive desktop session using WinUI’s renderer.

The localhost fixture used synthetic messages and credentials. A hosted JMAP
provider and a real test account remain to be verified.

## Reader coverage

| Backend | Exercised in this milestone |
| --- | --- |
| AppKit, macOS | Reconnected to a synthetic HTTPS JMAP server using a temporary build with a fixture CA and isolated settings. Opened an HTML-only message, verified that its tracking image received no request, and exercised truncation, retry, unavailable and removed messages, and disconnect. Verified selection and body retention through both window resize round trips. |
| Android emulator | Opened the sample Inbox and reader, checked the body through UI automation, and used hardware Back. Dismissed the folder picker with Back, switched to Drafts and Archive, and returned to setup. |
| UIKit, iPhone simulator | Opened the sample Inbox and reader, returned with the native edge swipe, and selected empty Drafts from the folder picker. |
| GTK, Linux | Opened the sample Inbox and reader under Xvfb using an isolated D-Bus session and the Cairo renderer. |
| WinUI, Windows 11 | Launched in an interactive desktop session, opened the sample Inbox and reader through UI Automation, and verified the body text. |

Headless tests cover ordered multipart and HTML-only bodies, missing parts,
truncation, removed messages, and stale replies after selection, refresh, folder
change, and disconnect. The detail request lives above the native layout so
remounting the reader leaves its selected message and loaded detail available.
A hosted provider, full screen-reader traversal, large system text, and multi-page
reader scrolling still need validation. AppKit inbox scroll restoration needs
the adaptive layout follow-up above.
