# Shared API audit for single-platform apps

[Issue #168](https://github.com/cloudwalkerlabs/kale/issues/168) · Reviewed at [`38a8e2d`](https://github.com/cloudwalkerlabs/kale/commit/38a8e2d009623def05e1b53f1cb4ae9c33a85977). Source links point to that revision. This is a source review. The examples use `kale::prelude::*` inside setup with `ctx: &mut SetupContext`, or an async callback for service calls. Desktop examples also import `kale::desktop::*`.

## Priorities

| Priority | Decision | Next step |
| --- | --- | --- |
| P1 | Make static route titles visible wherever Kale builds navigation bars. | Test title-only stacks and preserve the barless default. |
| P1 | Separate desktop window controls from mobile hosting. | Introduce a mobile constructor and stage a capability migration. |
| P2 | Keep desktop menus and tray items shared. | Fix GTK's double-click interaction with the primary menu and document event availability. |
| P2 | Keep the share outcome contract. | Document GTK errors and scope share metadata to the backends that consume it. |
| P2 | Make notification bindings testable in app code. | Add an opt-in notification service to the harness. |
| P3 | Keep Android launcher actions and activity results native. | Continue shortcut design in #93 and use the existing #159 launcher. |

## Navigation

```rust
let nav = NavStack::new(ctx, "Inbox");
nav.push("Message");
ctx.child(
    NavigationStack::new(nav, |route| Box::new(Label::new(*route)))
        .title(|route| route.to_string()),
);
```

**Silent omission.** [Route resolution](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/widgets/navigation_stack.rs#L135-L187) computes a title, but [Android](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/android/ui/navigation_stack.rs#L582-L604), [AppKit](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/appkit/ui/navigation_stack.rs#L344-L365), [GTK](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/gtk/ui/navigation_stack.rs#L66-L88) and [WinUI](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/winui/navigation_stack.rs#L875-L896) mount the bar only when `route_options` was supplied. The example shows the message without its title or a bar Back button. Android still registers system Back. [UIKit](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/uikit/ui/navigation_stack.rs#L138-L162) sets the controller title. The [mock](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/mock/mod.rs#L2140-L2177) records the title on the stack even when it omits the label and Back button.

**Decision.** Keep `title` as a static shorthand. Track explicit configuration separately from the default empty title. Give `route_options` precedence and leave stacks with neither option barless on the four conditional hosts. Test root, push, pop and an explicit empty title. A title-only stack will gain a bar and lose that much content space. Apps with their own header can remove `title` on those targets. Today the portable replacement is `.route_options(|route| NavRouteOptions::new(route.to_string()))`. The [manual](manual/04-navigation/navigation-and-tabs.md) uses that form.

**Native chrome.** The [shared options](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/widgets/navigation_stack.rs#L71-L109) describe title and commands. An iOS reader that needs a large title or a per-route back-button policy needs a native controller configuration point. Keep that under UIKit, with the route's controller lifetime. For a screen that needs this today, own the navigation controller in the native host and [mount Kale content](manual/06-native/native-views.md) inside it. Verify the need with a concrete screen before adding a route hook.

[Tab titles](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/widgets/tab_view.rs#L26-L39) are owned strings supplied once. A live unread count needs a reactive title API or a native badge. Keep the static API and use native badges for platform-specific presentation. A shared reactive title would need to update the existing tab without recreating its page or losing selection. [Tab binding](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/widgets/tab_view.rs#L82-L122)

## Platform and windows

[Platform](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/widgets/platform.rs#L144-L175) already deprecates the empty non-Android Back hook. Follow [#167](https://github.com/cloudwalkerlabs/kale/issues/167) and its 0.8 removal plan. Use `kale::platform::android::register_scoped_back_handler(ctx, || false)` for a screen or `register_back_handler` for an activity, behind an Android target gate. The [mock runner](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/mock/mod.rs#L870-L879) sets up a harness and returns immediately. Use `TestHarness::new` directly for tests that need to drive ticks or dispatch events.

```rust
let focus = FocusHandle::new(ctx);
ctx.child(
    Window::new("Inbox", Label::new("Mail"), 480.0, 320.0)
        .min_size(400.0, 280.0)
        .icon(WindowIcon::rgba(1, 1, vec![255u8; 4]))
        .focus_handle(focus.clone())
        .on_close_request(|| false),
);
focus.request_focus();
```

**Host-owned size.** [Android](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/android/ui/window.rs#L275-L340) uses the activity's content view and title. It drops both dimensions. [UIKit](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/uikit/ui/window.rs#L513-L547) fills the scene. Neither requests a resize. Desktop uses the dimensions as an initial request, for example [GTK](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/gtk/ui/window.rs#L294-L309) and [WinUI](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/winui/window.rs#L710-L733). The [mock](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/mock/mod.rs#L1855-L1874) can seed geometry from them. In a mobile test, set the viewport explicitly with `harness.set_content_bounds(ContentBounds::new(360.0, 640.0))`.

**Silent controls.** Both mobile hosts discard the [desktop properties and close callback](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/widgets/window.rs#L371-L412). The minimum never constrains the activity or scene, the icon never changes, the focus handle stays unbound and the close callback cannot veto dismissal. The [mock handles these properties](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/mock/mod.rs#L1891-L1920). On desktop the [focus binding](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/widgets/window.rs#L300-L311) requests presentation and reports actual focus. A declined activation is an OS decision. [GTK](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/gtk/ui/window.rs#L406-L455) applies window icons only on Linux X11. WinUI binds an icon, while [AppKit](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/appkit/ui/window.rs#L651-L725) uses application-level identity.

**Decision and migration.** Add a size-free mobile constructor and a desktop window capability for minimum size, activation and close interception. Keep the old entry points during deprecation. Move desktop-only calls into a desktop module, import the new trait and add the capability bound to generic callers before removing those methods from `Window` in a breaking release. Keep the existing desktop constructor. On mobile, read `ctx.use_context(&CONTENT_BOUNDS)` inside the child, use a control's focus handle and put dismissal logic in the native host. Keep icon choice in the backend or application packaging. Test mobile layout under split-screen and desktop close vetoes, including an app-driven disposal.

**Insets.** `Window`, `NavigationStack` and `TabView` accept `.edge_to_edge(true)`. [Android](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/android/ui/tab_view.rs#L9-L28) and [UIKit](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/uikit/ui/tab_view.rs#L29-L55) propagate it to page hosts. Desktop content has [zero system insets](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/widgets/window.rs#L59-L69). Keep this portable layout preference and document the mobile scope. A page can only use space its parent offers.

## Desktop menus and tray

```rust
ctx.child(MenuBar::new(|bar| {
    bar.menu("App", |items| {
        items.standard(StandardMenuItem::Hide);
        items.standard(StandardMenuItem::Preferences);
    });
}));
```

**Documented filtering.** [Standard items](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/widgets/menu_bar.rs#L67-L96) specify that Hide is macOS-only and Preferences is disabled. [GTK, WinUI and the mock](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/widgets/menu_bar.rs#L731-L772) strip Hide. [AppKit](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/widgets/menu_bar.rs#L779-L836) moves application commands into the application menu. [The mock](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/mock/mod.rs#L2480-L2494) uses the standard resolver, so check placement on AppKit itself. Keep these semantics. For a working settings action, use `items.item("Settings", open_settings).role(MenuActionRole::Preferences)`. Keep window-specific menus inside the window. [Menu hosts](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/widgets/menu_bar.rs#L1-L18)

```rust
ctx.child(
    SystemTray::new(TrayIcon::rgba(1, 1, vec![255u8; 4]))
        .title("Inbox")
        .dock_visibility(DockVisibility::Never)
        .menu(|items| {
            items.standard(StandardMenuItem::CloseWindow);
            items.standard(StandardMenuItem::Quit);
        })
        .on_double_click(|| {})
        .on_scroll(|_, _| {}),
);
```

**Presentation limits.** [The tray API](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/widgets/system_tray.rs#L330-L385) documents title support on AppKit and compatible Linux panels, and Dock policy only on AppKit. [GTK](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/gtk/ui/tray.rs#L1230-L1252) exports a label that the panel may ignore. WinUI consumes the icon and tooltip but ignores title and Dock policy. The [mock](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/mock/mod.rs#L2502-L2566) records both. Use an icon and tooltip on Windows. [Tray filtering](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/widgets/system_tray.rs#L482-L540) removes CloseWindow on every backend, retains Quit everywhere and allows About on AppKit. Use a custom item with an explicit window target. Keep the shared builders and document the filter at the call site.

**Silent event registration.** [GTK](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/gtk/ui/tray.rs#L1298-L1355) has no double-click dispatch. [WinUI](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/winui/tray.rs#L892-L916) has no scroll dispatch. [AppKit](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/appkit/ui/tray.rs#L134-L168) handles double clicks with custom handling. [The harness](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/mock/mod.rs#L3193-L3207) can inject events independently of backend support. A GTK double-click handler also changes the [default menu policy](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/widgets/system_tray.rs#L267-L290), causing GTK to advertise `ItemIsMenu = false` even when the app has no single-click handler. The panel chooses the actual behavior.

**Decision.** Keep the unified event stream. Compute GTK's default using only supported primary handlers and respect explicit overrides. Test the exported property with a menu, a double-click handler alone, a click handler and both override values. Apps can use `.menu_on_left_click(true)` now and provide a menu command for any essential action. Use native integrations for interactions that require a specific shell.

## Inter-app services

```rust
let apps = use_external_apps(ctx).expect("app runner");
let outcome = apps.share(ShareContent::text("Draft").with_title("Subject")).await;
```

**Explicit result.** [Shared validation](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/inter_app.rs#L262-L295) rejects empty content and invalid URLs before dispatch. [GTK](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/gtk/inter_app.rs#L25-L54) returns `Err(InterAppError::Unsupported)` for a valid share, including when the service exists. Handle that result with an app-provided copy action. Keep the shared result and document it on `share`. `open_url` still works independently. GTK maps cancellation and missing handlers to `Ok(false)`. A [missing runner](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/inter_app.rs#L18-L24) gives `None`, while a missing presenter can give `Unavailable`. [The mock](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/mock/mod.rs#L2581-L2612) defaults to `Completed`. Set `harness.set_share_result(Err(InterAppError::Unsupported))` before triggering the action.

**Silent metadata loss.** [Android](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/android/inter_app.rs#L90-L111) passes the [chooser title and subject](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/android-lib/src/main/java/io/cloudwalkerlabs/kale/KaleInterApp.java#L79-L99). [WinUI](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/winui/inter_app.rs#L90-L127) sets the share title. [AppKit](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/appkit/inter_app.rs#L58-L91) and [UIKit](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/uikit/inter_app.rs#L113-L150) build items from text and URL alone. A caller cannot rely on the subject reaching a mail target. Keep the optional hint and document its scope. For a required subject, use a native sharing path that supports the selected activity and verify the resulting draft. Keep `Dispatched` for Android, AppKit and WinUI and handle UIKit completion and cancellation separately. [Outcomes](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/inter_app.rs#L106-L117)

**Native results and quick actions.** [#159](https://github.com/cloudwalkerlabs/kale/issues/159) already supplies Android's [activity result launcher](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/android/activity_result.rs#L453-L513). Import `kale::platform::android::{use_activity_result, IntentSpec}`, create `let launcher = use_activity_result(ctx);` during component setup, and call `launcher.start_for_result(IntentSpec::action("android.intent.action.OPEN_DOCUMENT").mime_type("text/plain"), |_| {})?` in a fallible Android action. A second pending request on the same launcher returns an error. Keep the native launcher and the shared [URL activation queue](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/inter_app.rs#L239-L260). For [#93](https://github.com/cloudwalkerlabs/kale/issues/93), a launcher shortcut such as Compose needs Android registration and intent routing. A deep link can route to Compose, but it cannot publish a shortcut. Scope that work to Android and verify cold launch and delivery to an existing activity before considering any common API.

## Notifications

```rust
let service = use_notifications(ctx).expect("app runner");
let status = service.request_permission().await;
```

**Permission and display.** [GTK](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/gtk/notifications.rs#L31-L52) returns `Ok(Unknown)` without prompting and submits through GIO. [WinUI](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/winui/notifications.rs#L131-L166) reads the setting without prompting and rejects a blocked post. [Android](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/android/notifications.rs#L87-L136) and [Apple](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/apple/notifications.rs#L169-L226) can request permission and reject a blocked post. Keep the shared outcomes. Allow submission with unknown permission and handle errors. [Successful submission](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/notifications.rs#L197-L213) leaves display to the OS. Use the [notification demo](platform-notifications.md#try-the-demo) to check delivery.

**Revision contract.** With `let id = NotificationId::new(1);` and a signal `desired` holding `Option<NotificationContent>`, call `service.bind(ctx, id, desired, Some(4), |_| {})?`. A restored revision 4 or a text-only change does not post. A new revision alerts and `None` withdraws. Keep this behavior and document the revision rule at `bind`. For unbound IDs use `post` directly. [Binding](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/notifications.rs#L220-L299) · [Regression test](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/notifications/tests.rs#L50-L78)

**Test gap.** `TestHarness::new(|ctx| assert!(use_notifications(ctx).is_none()))` succeeds. [The harness](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/mock/mod.rs#L2635-L2665) installs external apps but no notification service. [Internal tests](https://github.com/cloudwalkerlabs/kale/blob/38a8e2d009623def05e1b53f1cb4ae9c33a85977/ui-core/src/notifications/tests.rs#L8-L38) use a private fake. Keep absence as the default for embedded-host tests. Add opt-in installation before setup, record posts and withdrawals, configure permission and errors, and inject taps through the same queue. Test one restored revision, one failure and one tap in a headless app. This complements #98 and #144.
