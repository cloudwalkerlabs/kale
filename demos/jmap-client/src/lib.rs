use reactive::core::ContextKey;
use reactive::prelude::*;

mod account;
mod actions;
mod body;
mod compose;
mod config;
mod dates;
mod design;
mod filter;
mod fixtures;
mod jmap;
mod mail;
mod panes;

include!(concat!(env!("OUT_DIR"), "/resources.rs"));

use account::{App, Screen};
use mail::{Folder, Mail, MessageId, Summary};

const TITLE: &str = "JMAP Mail";
const WIDE_WIDTH: usize = 960;
const FOLDERS_WIDTH: usize = 216;
const MESSAGES_WIDTH: usize = 370;
const DIVIDER_WIDTH: usize = 1;

static APP: ContextKey<App> = ContextKey::new();

fn setup_state(ctx: &mut SetupContext) {
    ctx.provide_context(&APP, App::new(ctx));
}

fn setup_view(ctx: &mut SetupContext) {
    let app = ctx.use_context(&APP).expect("app state").read();
    app.start(ctx);
    let (width, height) = if cfg!(debug_assertions)
        && std::env::var_os("REACTIVE_JMAP_COMPACT").is_some()
    {
        (780.0, 680.0)
    } else {
        (1180.0, 720.0)
    };
    ctx.child(Window::new(
        TITLE,
        ThemeProvider::new(Theme::default().into_signal(), move |_| {
            let compose_open = app.compose_open.clone();
            let compose_app = app.clone();
            Show::new(
                move || compose_open.read(),
                move || {
                    let app = compose_app.clone();
                    Box::new(move |ctx: &mut SetupContext| compose::view(ctx, app))
                },
                move || {
                    let screen = app.screen.clone();
                    let mail_app = app.clone();
                    let setup_app = app.clone();
                    Box::new(Show::new(
                        move || screen.read() == Screen::Mail,
                        move || {
                            let app = mail_app.clone();
                            Box::new(move |ctx: &mut SetupContext| mailbox(ctx, app))
                        },
                        move || {
                            let app = setup_app.clone();
                            Box::new(move |ctx: &mut SetupContext| panes::setup(ctx, app))
                        },
                    ))
                },
            )
        }),
        width,
        height,
    ));
}

fn mailbox(ctx: &mut SetupContext, app: App) {
    app.mail.dialogs.mount(ctx, app.mail.clone());
    register_mailbox_shortcuts(ctx, &app.mail);
    let bounds = ctx.use_context(&CONTENT_BOUNDS);
    ctx.child(
        column(0)
            .surface_style(
                SurfaceStyle {
                    background: Some(Color::Background),
                    ..Default::default()
                }
                .into_signal(),
            )
            .with_child(move |layout| {
                let fill = fill(&layout);
                Show::new(
                    move || {
                        bounds
                            .as_ref()
                            .is_some_and(|bounds| bounds.read().width >= WIDE_WIDTH as f32)
                    },
                    {
                        let app = app.clone();
                        let fill = fill.clone();
                        move || {
                            let app = app.clone();
                            let fill = fill.clone();
                            Box::new(move |ctx: &mut SetupContext| {
                                register_search_shortcuts(ctx, &app.mail, || true);
                                ctx.child(wide_mail(app).modifier(fill));
                            })
                        }
                    },
                    move || {
                        let app = app.clone();
                        let fill = fill.clone();
                        Box::new(move |ctx: &mut SetupContext| narrow_mail(ctx, app, fill))
                    },
                )
            }),
    );
}

fn wide_mail(app: App) -> Flex {
    let mail = app.mail.clone();
    Flex::new(
        FlexProps {
            direction: FlexDirection::Row,
            align_items: AlignItems::Stretch,
            ..Default::default()
        }
        .into_signal(),
    )
    .with_child(move |_| panes::folders(app, Modifier::new().width(FOLDERS_WIDTH)))
    .with_child(|_| {
        Divider::new(DividerOrientation::Vertical).modifier(Modifier::new().width(DIVIDER_WIDTH))
    })
    .with_child({
        let mail = mail.clone();
        move |_| {
            panes::messages(mail.clone(), false, move |id| {
                mail.select(id);
            })
            .modifier(Modifier::new().width(MESSAGES_WIDTH))
        }
    })
    .with_child(|_| {
        Divider::new(DividerOrientation::Vertical).modifier(Modifier::new().width(DIVIDER_WIDTH))
    })
    .with_child(move |layout| panes::reader(mail, false).modifier(fill(&layout)))
}

enum Route {
    Messages,
    Reader,
}

fn narrow_mail(ctx: &mut SetupContext, app: App, modifier: Modifier) {
    let nav = NavStack::new(ctx, Route::Messages);
    if app.mail.selected().read().is_some() {
        nav.push(Route::Reader);
    }
    let routes = nav.routes();
    let mail = app.mail.clone();
    let reader_nav = nav.clone();
    let nav_for_shortcuts = nav.clone();
    register_search_shortcuts(ctx, &app.mail, move || !nav_for_shortcuts.can_pop().read());
    ctx.create_effect(move |_, previous: Option<bool>| {
        let detail = routes.read().len() > 1;
        if previous == Some(true) && !detail {
            mail.clear_selection();
        } else if detail && mail.selected().read().is_none() {
            reader_nav.pop();
        }
        detail
    });

    let initial_drawer =
        cfg!(debug_assertions) && std::env::var_os("REACTIVE_JMAP_OPEN_DRAWER").is_some();
    let drawer = ctx.create_signal(initial_drawer);
    let drawer_for_pane = drawer.clone();
    let app_for_pane = app.clone();
    let drawer_for_bar = drawer.clone();
    let mail_for_bar = app.mail.clone();
    ctx.child(
        NavigationDrawer::new(
            drawer,
            move |_| panes::folder_picker(app_for_pane.clone(), drawer_for_pane.clone()),
            move |_| {
                NavigationStack::new(nav.clone(), move |route| match *route {
                    Route::Messages => {
                        let mail = app.mail.clone();
                        let nav = nav.clone();
                        Box::new(panes::messages(mail.clone(), true, move |id| {
                            if !nav.can_pop().read() && mail.select(id) {
                                nav.push(Route::Reader);
                            }
                        }))
                    }
                    Route::Reader => Box::new(panes::reader(app.mail.clone(), true)),
                })
                .route_options(move |route| match route {
                    Route::Messages => {
                        let folder = mail_for_bar.folder.clone();
                        let search_title = mail_for_bar.search.clone();
                        let search_action = mail_for_bar.search.clone();
                        let drawer = drawer_for_bar.clone();
                        let refresh = mail_for_bar.clone();
                        let refresh_enabled = mail_for_bar.clone();
                        NavRouteOptions::new(move || {
                            if search_title.is_open() {
                                "Search".into()
                            } else {
                                folder
                                    .read()
                                    .map(|f| f.name)
                                    .unwrap_or_else(|| "Mailboxes".into())
                            }
                        })
                        .leading(
                            NavBarAction::new("Folders", move || drawer.update_if_changes(true))
                                .icon(assets::icons::MENU.into_signal())
                                .accessibility_label("Folders"),
                        )
                        .trailing(
                            NavBarAction::new("Search", move || search_action.toggle_compact())
                                .icon(assets::icons::SEARCH.into_signal())
                                .accessibility_label("Search messages"),
                        )
                        .trailing(
                            NavBarAction::new("Refresh", move || refresh.refresh())
                                .icon(assets::icons::REFRESH.into_signal())
                                .accessibility_label("Refresh")
                                .enabled(move || {
                                    refresh_enabled.folder.read().is_some()
                                        && !refresh_enabled.mutating.read()
                                        && !refresh_enabled.loading.read()
                                }),
                        )
                    }
                    Route::Reader => NavRouteOptions::new("Message"),
                })
            },
        )
        .drawer_width(280.0)
        .modifier(modifier),
    );
}

fn register_mailbox_shortcuts(ctx: &SetupContext, mail: &Mail) {
    let refresh = mail.clone();
    register_shortcut(ctx, KeyShortcut::primary(Key::Char('r')), move || {
        if refresh.folder.read().is_some()
            && !refresh.mutating.read()
            && !refresh.loading.read()
        {
            refresh.refresh();
            true
        } else {
            false
        }
    });
}

fn register_search_shortcuts(
    ctx: &SetupContext,
    mail: &Mail,
    is_visible: impl Fn() -> bool + Clone + 'static,
) {
    for shortcut in [
        KeyShortcut::primary(Key::Char('k')),
        KeyShortcut::primary(Key::Char('f')),
        KeyShortcut::plain(Key::Char('/')),
    ] {
        let search = mail.search.clone();
        let visible = is_visible.clone();
        register_shortcut(ctx, shortcut, move || {
            if !visible() {
                return false;
            }
            search.open_and_focus();
            true
        });
    }

    let search = mail.search.clone();
    let visible = is_visible;
    let mail = mail.clone();
    register_shortcut(ctx, KeyShortcut::plain(Key::Escape), move || {
        if !visible() {
            return false;
        }
        if mail.selecting.read() {
            mail.end_selection();
            return true;
        }
        search.handle_escape()
    });
}

fn column(gap: usize) -> Flex {
    Flex::new(
        FlexProps {
            direction: FlexDirection::Column,
            align_items: AlignItems::Stretch,
            gap: FlexUnit::Absolute(gap),
            ..Default::default()
        }
        .into_signal(),
    )
}

fn fill(layout: &reactive::widgets::FlexScope) -> Modifier {
    Modifier::new()
        .with(layout.flex_grow(), 1.0_f32)
        .with(layout.flex_shrink(), 1.0_f32)
        .with(layout.flex_basis(), FlexUnit::Absolute(0).into_signal())
}

fn title(text: impl Signal<Value = String> + 'static, size: f64) -> Label {
    Label::new(text)
        .font_size(size)
        .font_weight(FontWeight::Bold.into_signal())
}

fn muted(text: impl Signal<Value = String> + 'static) -> Label {
    Label::new(text).color(Color::SecondaryLabel.into_signal())
}

reactive::app!(state = setup_state, view = setup_view);
