use kale::prelude::*;
use std::rc::Rc;

include!(concat!(env!("OUT_DIR"), "/resources.rs"));

kale::app!(app);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Presence {
    Online,
    Away,
    Paused,
}

impl Presence {
    fn label(self) -> &'static str {
        match self {
            Self::Online => "Online",
            Self::Away => "Away",
            Self::Paused => "Paused",
        }
    }
}

#[derive(Clone)]
struct TrayDemoState {
    window_open: StoredSignal<bool>,
    #[allow(dead_code)]
    tray_visible: StoredSignal<bool>,
    presence: StoredSignal<Presence>,
    auto_sync: StoredSignal<bool>,
    use_color_badge: StoredSignal<bool>,
    show_title: StoredSignal<bool>,
    recent_alerts: StoredSignal<Rc<[String]>>,
    last_event: StoredSignal<String>,
    click_count: StoredSignal<usize>,
    #[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
    dock_visibility: StoredSignal<kale::desktop::DockVisibility>,
}

impl TrayDemoState {
    fn new(ctx: &SetupContext) -> Self {
        Self {
            window_open: ctx.create_signal(true),
            tray_visible: ctx.create_signal(true),
            presence: ctx.create_signal(Presence::Online),
            auto_sync: ctx.create_signal(true),
            use_color_badge: ctx.create_signal(false),
            show_title: ctx.create_signal(true),
            recent_alerts: ctx.create_signal(Rc::from([
                "Sync completed".to_string(),
                "2 items updated".to_string(),
            ])),
            last_event: ctx
                .create_signal("Ready — click or right-click the system tray icon".to_string()),
            click_count: ctx.create_signal(0),
            #[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
            dock_visibility: ctx.create_signal(kale::desktop::DockVisibility::WhenWindowOpen),
        }
    }

    fn log(&self, msg: impl Into<String>) {
        self.last_event.update(msg.into());
    }
}

/// Generates a crisp 32×32 colored RGBA status badge for demonstrating
/// `TrayIcon::rgba(...)`.
#[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
fn colored_badge_icon(presence: Presence) -> kale::desktop::TrayIcon {
    let (r, g, b) = match presence {
        Presence::Online => (34u8, 197u8, 94u8),
        Presence::Away => (245u8, 158u8, 11u8),
        Presence::Paused => (148u8, 163u8, 184u8),
    };
    let size = 32u32;
    let mut pixels = vec![0u8; (size * size * 4) as usize];
    let center = (size as f32) * 0.5;
    let radius = 12.0_f32;
    for y in 0..size {
        for x in 0..size {
            let dx = (x as f32 + 0.5) - center;
            let dy = (y as f32 + 0.5) - center;
            let dist = (dx * dx + dy * dy).sqrt();
            let alpha = ((radius - dist + 0.75).clamp(0.0, 1.0) * 255.0).round() as u8;
            let idx = ((y * size + x) * 4) as usize;
            pixels[idx] = r;
            pixels[idx + 1] = g;
            pixels[idx + 2] = b;
            pixels[idx + 3] = alpha;
        }
    }
    kale::desktop::TrayIcon::rgba(size, size, pixels)
}

fn app(ctx: &mut SetupContext) {
    let state = TrayDemoState::new(ctx);

    kale::cfg_desktop! {
        ctx.child(desktop_tray::system_tray(state.clone()));
    }

    let open_sig = state.window_open.clone();
    let state_for_window = state.clone();
    ctx.child(Show::new(
        move || open_sig.read(),
        move || {
            let state = state_for_window.clone();
            let content = move |ctx: &mut SetupContext| main_content(ctx, state);
            #[cfg(any(target_os = "ios", target_os = "android"))]
            let window = Window::hosted("Kale System Tray Demo", content);
            kale::cfg_desktop! {
                use kale::desktop::DesktopWindow;
                let close_state = state_for_window.clone();
                let window = Window::new("Kale System Tray Demo", content, 640.0, 480.0)
                    .with_close_request(move || {
                        close_state.window_open.update_if_changes(false);
                        close_state.log("Window closed to tray (app remains resident)");
                        false
                    });
            }
            Box::new(window)
        },
        || Box::new(()),
    ));
}

kale::cfg_desktop! {
    mod desktop_tray {
        use super::{Presence, TrayDemoState, assets, colored_badge_icon};
        use kale::desktop::*;
        use kale::prelude::*;

        pub(super) fn system_tray(state: TrayDemoState) -> SystemTray {
            let presence_icon = state.presence.clone();
            let badge_flag = state.use_color_badge.clone();
            let presence_title = state.presence.clone();
            let show_title = state.show_title.clone();
            let presence_tip = state.presence.clone();
            let sync_tip = state.auto_sync.clone();

            let s_click = state.clone();
            let s_dbl = state.clone();
            let s_sec = state.clone();
            let s_mid = state.clone();
            let s_scroll = state.clone();
            let s_open = state.clone();
            let s_close = state.clone();
            let s_menu = state.clone();

            SystemTray::new(move || {
                let presence = presence_icon.read();
                if badge_flag.read() {
                    colored_badge_icon(presence)
                } else if presence == Presence::Paused {
                    TrayIcon::template(assets::icons::TRAY_PAUSED)
                } else {
                    TrayIcon::template(assets::icons::TRAY_ACTIVE)
                }
            })
            .id("io.cloudwalkerlabs.kale.traydemo")
            .title(move || {
                if show_title.read() {
                    format!(" {}", presence_title.read().label())
                } else {
                    String::new()
                }
            })
            .tooltip(move || {
                format!(
                    "Kale Tray Demo — {} (Auto-Sync: {})",
                    presence_tip.read().label(),
                    if sync_tip.read() { "On" } else { "Off" }
                )
            })
            .visible(state.tray_visible.clone())
            .dock_visibility(state.dock_visibility.clone())
            .on_click(move || {
                let next_clicks = s_click.click_count.read() + 1;
                s_click.click_count.update(next_clicks);
                let next_open = !s_click.window_open.read();
                s_click.window_open.update_if_changes(next_open);
                s_click.log(format!(
                    "TrayEvent::Click (#{next_clicks}) — window {}",
                    if next_open { "shown" } else { "hidden" }
                ));
            })
            .on_double_click(move || {
                s_dbl.window_open.update_if_changes(true);
                s_dbl.log("TrayEvent::DoubleClick — window shown");
            })
            .on_secondary_click(move || {
                s_sec.log("TrayEvent::SecondaryClick");
            })
            .on_middle_click(move || {
                let next = !s_mid.auto_sync.read();
                s_mid.auto_sync.update_if_changes(next);
                s_mid.log(format!(
                    "TrayEvent::MiddleClick — Auto-Sync {}",
                    if next { "On" } else { "Off" }
                ));
            })
            .on_scroll(move |delta, orientation| {
                s_scroll.log(format!("TrayEvent::Scroll ({orientation:?}, delta={delta})"));
            })
            .on_menu_open(move || {
                s_open.log("TrayEvent::MenuOpening");
            })
            .on_menu_close(move || {
                s_close.log("TrayEvent::MenuClosed");
            })
            .menu(move |m| {
                let s_win = s_menu.clone();
                let open_label = s_menu.window_open.clone();
                m.item(
                    move || {
                        if open_label.read() {
                            "Hide Window".to_string()
                        } else {
                            "Show Window".to_string()
                        }
                    },
                    move || {
                        let next = !s_win.window_open.read();
                        s_win.window_open.update_if_changes(next);
                        s_win.log(format!(
                            "Tray Menu > {}",
                            if next { "Show Window" } else { "Hide Window" }
                        ));
                    },
                );

                m.separator();

                let s_sync = s_menu.clone();
                m.checkbox("Auto-Sync", s_menu.auto_sync.clone(), move |checked| {
                    s_sync.auto_sync.update_if_changes(checked);
                    s_sync.log(format!(
                        "Tray Menu > Auto-Sync: {}",
                        if checked { "On" } else { "Off" }
                    ));
                });

                let s_pres = s_menu.clone();
                m.submenu("Status", move |sub| {
                    sub.radio_group(
                        s_pres.presence.clone(),
                        [
                            (Presence::Online, "Online"),
                            (Presence::Away, "Away"),
                            (Presence::Paused, "Paused"),
                        ],
                        move |mode| {
                            s_pres.presence.update_if_changes(mode);
                            s_pres.log(format!("Tray Menu > Status > {}", mode.label()));
                        },
                    );
                });

                let alerts = s_menu.recent_alerts.clone();
                let s_alerts = s_menu.clone();
                m.submenu("Recent Activity", move |sub| {
                    let s_open_alert = s_alerts.clone();
                    sub.dynamic(alerts, move |items, dyn_m| {
                        if items.is_empty() {
                            dyn_m.item("No recent activity", || {}).enabled(false);
                        } else {
                            for item in items.iter().cloned() {
                                let s = s_open_alert.clone();
                                let msg = item.clone();
                                dyn_m.item(item, move || {
                                    s.log(format!("Tray Menu > Activity: {msg}"));
                                });
                            }
                        }
                    });
                });

                let s_resume = s_menu.clone();
                let is_paused = s_menu.presence.clone();
                m.when(
                    move || is_paused.read() == Presence::Paused,
                    move |dyn_m| {
                        dyn_m.separator();
                        let s = s_resume.clone();
                        dyn_m.item("Resume Sync Now", move || {
                            s.presence.update_if_changes(Presence::Online);
                            s.log("Tray Menu > Resume Sync Now");
                        });
                    },
                );

                m.separator();
                m.standard(StandardMenuItem::Quit);
            })
        }
    }
}

fn main_content(ctx: &mut SetupContext, state: TrayDemoState) {
    let last_event = state.last_event.clone();
    let presence_sig = state.presence.clone();
    let sync_sig = state.auto_sync.clone();
    let badge_sig = state.use_color_badge.clone();
    let title_sig = state.show_title.clone();
    let clicks_sig = state.click_count.clone();

    let s_status = state.clone();
    let s_badge = state.clone();
    let s_title = state.clone();
    let s_alert = state.clone();
    let s_hide = state.clone();

    ctx.child(
        Flex::new(
            FlexProps {
                direction: FlexDirection::Column,
                gap: FlexUnit::Absolute(12),
                align_items: AlignItems::Stretch,
                ..Default::default()
            }
            .into_signal(),
        )
        .modifier(Modifier::new().paddings(EdgeInsets::all(20)))
        .with_child(|_| {
            Label::new(if kale::IS_DESKTOP {
                "Kale Desktop System Tray Demo"
            } else {
                "Kale Tray Demo (Mobile target — desktop tray disabled)"
            })
            .font_size(22.0)
            .font_weight(FontWeight::Bold.into_signal())
        })
        .with_child(move |_| {
            Label::new(move || format!("Last event: {}", last_event.read())).font_size(14.0)
        })
        .with_child(move |_| {
            Label::new(move || {
                format!(
                    "Status: {}  •  Auto-Sync: {}  •  Icon: {}  •  Clicks: {}",
                    presence_sig.read().label(),
                    if sync_sig.read() { "On" } else { "Off" },
                    if badge_sig.read() {
                        "Color RGBA Badge"
                    } else {
                        "Template Vector"
                    },
                    clicks_sig.read(),
                )
            })
            .font_size(13.0)
        })
        .with_child(|_| Divider::new(DividerOrientation::Horizontal))
        .with_child(move |_| {
            Flex::new(
                FlexProps {
                    direction: FlexDirection::Row,
                    gap: FlexUnit::Absolute(8),
                    ..Default::default()
                }
                .into_signal(),
            )
            .with_child(move |_| {
                let s = s_status.clone();
                Button::new("Cycle Status", move || {
                    let next = match s.presence.read() {
                        Presence::Online => Presence::Away,
                        Presence::Away => Presence::Paused,
                        Presence::Paused => Presence::Online,
                    };
                    s.presence.update_if_changes(next);
                    s.log(format!("Status switched to {}", next.label()));
                })
            })
            .with_child(move |_| {
                let s = s_badge.clone();
                let b = s_badge.use_color_badge.clone();
                Button::new(
                    move || {
                        if b.read() {
                            "Use Template Icon".to_string()
                        } else {
                            "Use Color RGBA Badge".to_string()
                        }
                    },
                    move || {
                        let next = !s.use_color_badge.read();
                        s.use_color_badge.update_if_changes(next);
                    },
                )
            })
            .with_child(move |_| {
                let s = s_title.clone();
                let t = title_sig.clone();
                Button::new(
                    move || {
                        if t.read() {
                            "Hide Tray Label".to_string()
                        } else {
                            "Show Tray Label".to_string()
                        }
                    },
                    move || {
                        let next = !s.show_title.read();
                        s.show_title.update_if_changes(next);
                    },
                )
            })
        })
        .with_child(move |_| {
            Flex::new(
                FlexProps {
                    direction: FlexDirection::Row,
                    gap: FlexUnit::Absolute(8),
                    ..Default::default()
                }
                .into_signal(),
            )
            .with_child(move |_| {
                let s = s_alert.clone();
                Button::new("Add Activity Item", move || {
                    let mut list = s.recent_alerts.read().to_vec();
                    let n = list.len() + 1;
                    list.insert(0, format!("Event #{n} recorded"));
                    s.recent_alerts.update(Rc::from(list));
                    s.log(format!("Added Event #{n} to tray Recent Activity submenu"));
                })
            })
            .with_child(move |_| {
                let s = s_hide.clone();
                Button::new("Close to Tray", move || {
                    s.window_open.update_if_changes(false);
                    s.log("Window hidden — reopen from system tray");
                })
            })
            .with_child(|_| {
                Button::new("Quit App", || {
                    kale::cfg_desktop! {
                        kale::desktop::quit();
                    }
                })
                .role(ButtonRole::Destructive)
            })
        })
        .with_child(move |_| {
            #[cfg(target_os = "macos")]
            {
                let dock_sig = state.dock_visibility.clone();
                let s_dock = state.clone();
                Flex::new(
                    FlexProps {
                        direction: FlexDirection::Row,
                        gap: FlexUnit::Absolute(8),
                        align_items: AlignItems::Center,
                        ..Default::default()
                    }
                    .into_signal(),
                )
                .with_child(move |_| {
                    Label::new(move || format!("macOS Dock Policy: {:?}", dock_sig.read()))
                        .font_size(13.0)
                })
                .with_child(move |_| {
                    let s = s_dock.clone();
                    Button::new("Cycle Dock Policy", move || {
                        use kale::desktop::DockVisibility;
                        let next = match s.dock_visibility.read() {
                            DockVisibility::Always => DockVisibility::WhenWindowOpen,
                            DockVisibility::WhenWindowOpen => DockVisibility::Never,
                            DockVisibility::Never => DockVisibility::Always,
                        };
                        s.dock_visibility.update_if_changes(next);
                        s.log(format!("Dock visibility set to {next:?}"));
                    })
                })
            }
            #[cfg(not(target_os = "macos"))]
            {
                let _ = state;
                Label::new("")
            }
        }),
    );
}
