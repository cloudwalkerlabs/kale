use kale::prelude::*;
use std::rc::Rc;

kale::app!(app);

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DensityMode {
    Compact,
    Comfortable,
    Spacious,
}

impl DensityMode {
    fn label(self) -> &'static str {
        match self {
            Self::Compact => "Compact",
            Self::Comfortable => "Comfortable",
            Self::Spacious => "Spacious",
        }
    }
}

#[derive(Clone)]
struct DemoState {
    last_action: StoredSignal<String>,
    dirty: StoredSignal<bool>,
    word_wrap: StoredSignal<bool>,
    show_inspector: StoredSignal<bool>,
    dev_mode: StoredSignal<bool>,
    density: StoredSignal<DensityMode>,
    recent_files: StoredSignal<Rc<[String]>>,
    about_open: StoredSignal<bool>,
    settings_open: StoredSignal<bool>,
    editor: TextEditor,
}

impl DemoState {
    fn new(ctx: &SetupContext) -> Self {
        let editor = TextEditor::new(
            ctx,
            "Try Edit > Cut / Copy / Paste or press Primary+S to save.",
        );
        Self {
            last_action: ctx
                .create_signal("Ready — choose a command from the menu bar".to_string()),
            dirty: ctx.create_signal(true),
            word_wrap: ctx.create_signal(true),
            show_inspector: ctx.create_signal(true),
            dev_mode: ctx.create_signal(false),
            density: ctx.create_signal(DensityMode::Comfortable),
            recent_files: ctx.create_signal(Rc::from([
                "quarterly-notes.md".to_string(),
                "roadmap.md".to_string(),
            ])),
            about_open: ctx.create_signal(false),
            settings_open: ctx.create_signal(false),
            editor,
        }
    }

    fn log(&self, message: impl Into<String>) {
        self.last_action.update(message.into());
    }
}

fn app(ctx: &mut SetupContext) {
    let state = DemoState::new(ctx);

    ctx.child(Window::new(
        "Kale Desktop Menus",
        move |ctx: &mut SetupContext| {
            kale::cfg_desktop! {
                ctx.child(desktop_menus::menu_bar(state.clone()));
            }
            ctx.child(move |ctx: &mut SetupContext| main_content(ctx, state));
        },
        680.0,
        460.0,
    ));
}

kale::cfg_desktop! {
    mod desktop_menus {
        use super::{DemoState, DensityMode};
        use kale::desktop::*;
        use kale::prelude::*;

        pub(super) fn menu_bar(state: DemoState) -> MenuBar {
            MenuBar::new(move |bar| {
                bar.menu("File", {
                    let state = state.clone();
                    move |m| {
                        let s_new = state.clone();
                        m.item("New Document", move || {
                            s_new.editor.set_text("");
                            s_new.dirty.update_if_changes(true);
                            s_new.log("File > New Document");
                        })
                        .shortcut(KeyShortcut::primary(Key::char('n')));

                        let s_save = state.clone();
                        m.item("Save", move || {
                            s_save.dirty.update_if_changes(false);
                            s_save.log("File > Save (marked clean)");
                        })
                        .shortcut(KeyShortcut::primary(Key::char('s')))
                        .enabled(state.dirty.clone());

                        let recent = state.recent_files.clone();
                        let s_recent = state.clone();
                        m.submenu("Open Recent", move |sub| {
                            let s_open = s_recent.clone();
                            sub.dynamic(recent, move |files, dyn_m| {
                                if files.is_empty() {
                                    dyn_m.item("No Recent Files", || {}).enabled(false);
                                } else {
                                    for file in files.iter().cloned() {
                                        let s = s_open.clone();
                                        let name = file.clone();
                                        dyn_m.item(file, move || {
                                            s.log(format!("Opened recent file: {name}"));
                                        });
                                    }
                                }
                            });
                            sub.separator();
                            let s_clear = s_recent.clone();
                            sub.item("Clear Recent", move || {
                                s_clear.recent_files.update(std::rc::Rc::from([]));
                                s_clear.log("Cleared recent files");
                            })
                            .enabled({
                                let recent = s_recent.recent_files.clone();
                                move || !recent.read().is_empty()
                            });
                        });

                        m.separator();

                        let s_prefs = state.clone();
                        m.item("Settings…", move || {
                            s_prefs.settings_open.update_if_changes(true);
                            s_prefs.log("Opened Settings");
                        })
                        .shortcut(KeyShortcut::primary(Key::char(',')))
                        .role(MenuActionRole::Preferences);

                        m.separator();
                        m.standard(StandardMenuItem::CloseWindow);
                        m.standard(StandardMenuItem::Quit);
                    }
                });

                bar.menu("Edit", |m| {
                    m.standard(StandardMenuItem::Undo);
                    m.standard(StandardMenuItem::Redo);
                    m.separator();
                    m.standard(StandardMenuItem::Cut);
                    m.standard(StandardMenuItem::Copy);
                    m.standard(StandardMenuItem::Paste);
                    m.standard(StandardMenuItem::SelectAll);
                });

                bar.menu("View", {
                    let state = state.clone();
                    move |m| {
                        let s_wrap = state.clone();
                        m.checkbox("Word Wrap", state.word_wrap.clone(), move |checked| {
                            s_wrap.word_wrap.update_if_changes(checked);
                            s_wrap.log(format!(
                                "View > Word Wrap: {}",
                                if checked { "On" } else { "Off" }
                            ));
                        })
                        .shortcut(KeyShortcut::new(Key::char('z'), KeyModifiers::ALT));

                        let s_insp = state.clone();
                        let insp_sig = state.show_inspector.clone();
                        m.item(
                            move || {
                                if insp_sig.read() {
                                    "Hide Inspector".to_string()
                                } else {
                                    "Show Inspector".to_string()
                                }
                            },
                            move || {
                                let next = !s_insp.show_inspector.read();
                                s_insp.show_inspector.update_if_changes(next);
                                s_insp.log(format!(
                                    "Inspector {}",
                                    if next { "shown" } else { "hidden" }
                                ));
                            },
                        )
                        .shortcut(KeyShortcut::new(
                            Key::char('i'),
                            KeyModifiers::PRIMARY_SHIFT,
                        ));

                        m.separator();

                        let s_density = state.clone();
                        m.submenu("Density", move |sub| {
                            sub.radio_group(
                                s_density.density.clone(),
                                [
                                    (DensityMode::Compact, "Compact"),
                                    (DensityMode::Comfortable, "Comfortable"),
                                    (DensityMode::Spacious, "Spacious"),
                                ],
                                move |mode| {
                                    s_density.density.update_if_changes(mode);
                                    s_density.log(format!("View > Density > {}", mode.label()));
                                },
                            );
                        });

                        let s_dev = state.clone();
                        m.when(state.dev_mode.clone(), move |dyn_m| {
                            dyn_m.separator();
                            let s = s_dev.clone();
                            dyn_m.item("Dump Menu State", move || {
                                s.log("Developer > Dump Menu State triggered");
                            });
                        });
                    }
                });

                bar.menu("Window", |m| {
                    m.standard(StandardMenuItem::Minimize);
                    m.standard(StandardMenuItem::Zoom);
                    m.separator();
                    m.standard(StandardMenuItem::ToggleFullscreen);
                })
                .role(MenuRole::Window);

                bar.menu("Help", {
                    let state = state.clone();
                    move |m| {
                        let s_about = state.clone();
                        m.item("About Menu Demo", move || {
                            s_about.about_open.update_if_changes(true);
                            s_about.log("Help > About Menu Demo");
                        })
                        .role(MenuActionRole::About);
                    }
                })
                .role(MenuRole::Help);
            })
        }
    }
}

fn main_content(ctx: &mut SetupContext, state: DemoState) {
    let about_open = state.about_open.clone();
    let settings_open = state.settings_open.clone();

    ctx.child(Alert::new(
        about_open,
        "Kale Desktop Menus",
        "Declarative fine-grained reactive menu bar demo across AppKit, GTK 4, and WinUI 3.",
    ));
    ctx.child(Alert::new(
        settings_open,
        "Settings",
        "Preferences relocated automatically to the macOS Application menu and kept in File on Linux and Windows.",
    ));

    let s_dirty = state.clone();
    let s_recent = state.clone();
    let s_dev = state.clone();
    let last_action = state.last_action.clone();
    let dirty_sig = state.dirty.clone();
    let wrap_sig = state.word_wrap.clone();
    let insp_sig = state.show_inspector.clone();
    let density_sig = state.density.clone();
    let dev_sig = state.dev_mode.clone();
    let recent_sig = state.recent_files.clone();
    let editor = state.editor.clone();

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
                "Kale Desktop Menu Bar Demo"
            } else {
                "Kale Menu Demo (Mobile target — desktop menu bar disabled)"
            })
            .font_size(22.0)
            .font_weight(FontWeight::Bold.into_signal())
        })
        .with_child(move |_| {
            Label::new(move || format!("Status: {}", last_action.read())).font_size(14.0)
        })
        .with_child(move |_| {
            Label::new(move || {
                format!(
                    "Dirty (Save enabled): {}  •  Word Wrap: {}  •  Inspector: {}  •  Density: {}  •  Recent: {}",
                    if dirty_sig.read() { "Yes" } else { "No" },
                    if wrap_sig.read() { "On" } else { "Off" },
                    if insp_sig.read() { "Shown" } else { "Hidden" },
                    density_sig.read().label(),
                    recent_sig.read().len(),
                )
            })
            .font_size(13.0)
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
                let s = s_dirty.clone();
                let d = s_dirty.dirty.clone();
                Button::new(
                    move || {
                        if d.read() {
                            "Mark Clean".to_string()
                        } else {
                            "Mark Dirty".to_string()
                        }
                    },
                    move || {
                        let next = !s.dirty.read();
                        s.dirty.update_if_changes(next);
                        s.log(format!(
                            "Document marked {}",
                            if next { "dirty (Save enabled)" } else { "clean (Save disabled)" }
                        ));
                    },
                )
            })
            .with_child(move |_| {
                let s = s_recent.clone();
                Button::new("Add Recent File", move || {
                    let mut list = s.recent_files.read().to_vec();
                    let next_num = list.len() + 1;
                    list.insert(0, format!("draft-{next_num}.md"));
                    s.recent_files.update(Rc::from(list));
                    s.log(format!("Added draft-{next_num}.md to Open Recent"));
                })
            })
            .with_child(move |_| {
                let s = s_dev.clone();
                Button::new(
                    move || {
                        if dev_sig.read() {
                            "Hide Dev Menu Item".to_string()
                        } else {
                            "Show Dev Menu Item".to_string()
                        }
                    },
                    move || {
                        let next = !s.dev_mode.read();
                        s.dev_mode.update_if_changes(next);
                        s.log(format!(
                            "Conditional Developer menu item {}",
                            if next { "enabled" } else { "hidden" }
                        ));
                    },
                )
            })
        })
        .with_child(|_| Divider::new(DividerOrientation::Horizontal))
        .with_child(|_| {
            Label::new("Scratchpad (test Edit > Cut / Copy / Paste / Select All):").font_size(13.0)
        })
        .with_child(move |layout| {
            TextInput::new(editor)
                .font_size(14.0)
                .modifier(Modifier::new().with(layout.flex_grow(), 1.0f32).min_height(140_usize))
        }),
    );
}
