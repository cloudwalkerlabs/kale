//! A text input whose text and selection live in a `TextEditor`. The editor's
//! filter rejects digits and, with "Shout" on, turns typed letters upper
//! case. The buttons change the text from the app, and the labels below show
//! the model, so what the view shows can be compared with what the app has.

use kale::prelude::*;

kale::app!(app);

fn app(ctx: &mut SetupContext) {
    ctx.child(Window::new("Text demo", text_demo, 560.0, 740.0));
}

fn text_demo(ctx: &mut SetupContext) {
    let shout = ctx.create_signal(false);
    let emphasize = ctx.create_signal(true);
    let live_font = ctx.create_signal(FontFamily::Monospace);
    let window_insets = ctx.use_context(&WINDOW_INSETS).expect("text demo window");
    let focus = FocusHandle::new(ctx);
    let access = ctx.create_signal(EditAccess::Editable);
    let sys_sample_input = TextEditor::new(ctx, "0O1lI-Pass#42");
    let mono_sample_input = TextEditor::new(ctx, "0O1lI-Pass#42");
    let live_input = TextEditor::new(ctx, "https://vault.example/0O1lI");
    let live_password = TextEditor::new(ctx, "Kale#42");
    let password_focus = FocusHandle::new(ctx);
    let revealed = ctx.create_signal(false);
    let enabled = ctx.create_signal(true);
    let submits = ctx.create_signal(0usize);
    let email = TextEditor::new(ctx, "");
    let email_focus = FocusHandle::new(ctx);
    let submitted = ctx.create_signal(String::new());
    let password = TextEditor::new(ctx, "sample");
    let editor = TextEditor::new(ctx, "Hello, editor").with_edit_filter({
        let shout = shout.clone();
        move |_, edit| {
            if edit.text.chars().any(|c| c.is_ascii_digit()) {
                EditDecision::Reject
            } else if shout.read() && edit.text.chars().any(char::is_lowercase) {
                EditDecision::Replace(Edit::new(edit.range.clone(), edit.text.to_uppercase()))
            } else {
                EditDecision::Accept
            }
        }
    });

    let column = FlexProps {
        direction: FlexDirection::Column,
        align_items: AlignItems::Stretch,
        gap: FlexUnit::Absolute(8),
        ..Default::default()
    };
    let toolbar = FlexProps {
        direction: FlexDirection::Row,
        wrap: FlexWrap::Wrap,
        align_items: AlignItems::Center,
        gap: FlexUnit::Absolute(8),
        ..Default::default()
    };
    let pair_row = FlexProps {
        direction: FlexDirection::Row,
        align_items: AlignItems::Stretch,
        gap: FlexUnit::Absolute(8),
        ..Default::default()
    };

    ctx.child(ScrollView::new(ScrollDirection::Vertical, move |_| {
        Flex::new(column.into_signal())
            .modifier(Modifier::new().paddings(EdgeInsets::all(12)))
            .with_child(|_| {
                Label::new("FontFamily: System vs. Monospace")
                    .font_size(15.0)
                    .font_weight(FontWeight::Semibold.into_signal())
            })
            .with_child(|_| {
                Label::new("System:    0O1lI-Pass#42 · https://vault.example/0O1lI")
                    .font_size(14.0)
                    .font_family(FontFamily::System)
            })
            .with_child(|_| {
                Label::new("Monospace: 0O1lI-Pass#42 · https://vault.example/0O1lI")
                    .font_size(14.0)
                    .font_family(FontFamily::Monospace)
            })
            .with_child(move |_| {
                Flex::new(pair_row.into_signal())
                    .with_child({
                        let sys_sample_input = sys_sample_input.clone();
                        move |flex| {
                            TextInput::new(sys_sample_input)
                                .font_size(14.0)
                                .font_family(FontFamily::System)
                                .placeholder("System input")
                                .single_line(true)
                                .modifier(
                                    Modifier::new()
                                        .height(36usize)
                                        .with(flex.flex_grow(), 1.0_f32),
                                )
                        }
                    })
                    .with_child({
                        let mono_sample_input = mono_sample_input.clone();
                        move |flex| {
                            TextInput::new(mono_sample_input)
                                .font_size(14.0)
                                .font_family(FontFamily::Monospace)
                                .placeholder("Monospace input")
                                .single_line(true)
                                .modifier(
                                    Modifier::new()
                                        .height(36usize)
                                        .with(flex.flex_grow(), 1.0_f32),
                                )
                        }
                    })
            })
            .with_child({
                let live_font = live_font.clone();
                move |_| {
                    let toggle = live_font.clone();
                    let label_font = live_font.clone();
                    Flex::new(toolbar.into_signal())
                        .with_child(move |_| {
                            Button::new(
                                live_font.map_value(|f| {
                                    match f {
                                        FontFamily::System => "Live font: System",
                                        FontFamily::Monospace => "Live font: Monospace",
                                    }
                                    .to_string()
                                }),
                                move || {
                                    let next = match toggle.read() {
                                        FontFamily::System => FontFamily::Monospace,
                                        FontFamily::Monospace => FontFamily::System,
                                    };
                                    toggle.update(next);
                                },
                            )
                        })
                        .with_child(move |_| {
                            Label::new("0O1lI-Pass#42 (reactive)")
                                .font_size(14.0)
                                .font_family(label_font)
                        })
                }
            })
            .with_child({
                let live_font = live_font.clone();
                let live_input = live_input.clone();
                move |_| {
                    TextInput::new(live_input)
                        .font_size(14.0)
                        .font_family(live_font)
                        .placeholder("Reactive TextInput (0O1lI)")
                        .single_line(true)
                        .modifier(Modifier::new().height(36usize))
                }
            })
            .with_child({
                let revealed = revealed.clone();
                let enabled = enabled.clone();
                let focus = password_focus.clone();
                let submits = submits.clone();
                move |_| {
                    SecureInput::new(live_password)
                        .placeholder("Password")
                        .font_family(live_font)
                        .focus(focus)
                        .enabled(enabled)
                        .revealed(revealed)
                        .return_key(ReturnKey::Done, move || submits.update(submits.read() + 1))
                        .modifier(Modifier::new().height(36usize))
                }
            })
            .with_child(move |_| {
                let focused = password_focus.is_focused();
                Flex::new(toolbar.into_signal())
                    .with_child(move |_| {
                        Button::new(
                            revealed
                                .clone()
                                .map_value(|show| if show { "Hide" } else { "Reveal" }.to_string()),
                            move || revealed.update(!revealed.read()),
                        )
                    })
                    .with_child(move |_| {
                        Button::new("Focus password", move || password_focus.request_focus())
                    })
                    .with_child(move |_| {
                        Button::new(
                            enabled
                                .clone()
                                .map_value(|on| if on { "Disable" } else { "Enable" }.to_string()),
                            move || enabled.update(!enabled.read()),
                        )
                    })
                    .with_child(move |_| {
                        Label::new(move || {
                            let focus = if focused.read() {
                                "Focused"
                            } else {
                                "Unfocused"
                            };
                            format!("{focus} · Submits {}", submits.read())
                        })
                    })
            })
            .with_child(|_| Divider::new(DividerOrientation::Horizontal))
            .with_child(move |_| {
                Label::new(move || {
                    let keyboard = window_insets.read().ime.bottom;
                    format!(
                        "Digits are rejected. Shout uppercases letters. Keyboard inset: {keyboard}"
                    )
                })
                .font_size(13.0)
            })
            .with_child({
                let editor = editor.clone();
                let focus = focus.clone();
                let access = access.clone();
                move |flex| {
                    TextInput::new(editor)
                        .font_size(15.0)
                        .placeholder("Type some text")
                        .focus(focus)
                        .enabled(
                            access
                                .clone()
                                .map_value(|mode| mode != EditAccess::Disabled),
                        )
                        .read_only(access.map_value(|mode| mode == EditAccess::ReadOnly))
                        .modifier(
                            Modifier::new()
                                .height(88usize)
                                .with(flex.flex_shrink(), 0.0_f32),
                        )
                }
            })
            .with_child(move |_| {
                let is_focused = focus.is_focused();
                Flex::new(toolbar.into_signal())
                    .with_child({
                        let focus = focus.clone();
                        move |_| Button::new("Focus editor", move || focus.request_focus())
                    })
                    .with_child(move |_| Button::new("Blur editor", move || focus.blur()))
                    .with_child(move |_| {
                        Label::new(move || {
                            if is_focused.read() {
                                "Focused"
                            } else {
                                "Unfocused"
                            }
                            .to_string()
                        })
                    })
                    .with_child(move |_| {
                        Button::new(access.clone().map_value(EditAccess::label), move || {
                            access.update(access.read().next());
                        })
                    })
            })
            .with_child({
                let editor = editor.clone();
                let shout = shout.clone();
                move |_| {
                    let insert = {
                        let editor = editor.clone();
                        move || {
                            let at = editor.selection().range();
                            editor.edit(Edit::new(at, " [inserted] "));
                        }
                    };
                    let select_all = {
                        let editor = editor.clone();
                        move || {
                            let len = editor.text().len();
                            editor.set_selection(Selection::new(0, len));
                        }
                    };
                    let clear = {
                        let editor = editor.clone();
                        move || editor.set_text("")
                    };
                    let toggle = shout.clone();
                    Flex::new(toolbar.into_signal())
                        .with_child(move |_| Button::new("Insert at caret", insert))
                        .with_child(move |_| Button::new("Select all", select_all))
                        .with_child(move |_| Button::new("Clear", clear))
                        .with_child(move |_| {
                            Button::new(
                                shout.map_value(|on| {
                                    if on { "Shout: on" } else { "Shout: off" }.to_string()
                                }),
                                move || toggle.update(!toggle.read()),
                            )
                        })
                }
            })
            .with_child({
                let editor = editor.clone();
                move |_| {
                    Label::new(move || editor.with_state(|s| format!("Model text: {:?}", s.text)))
                        .font_size(13.0)
                }
            })
            .with_child(move |_| {
                Label::new(move || {
                    editor.with_state(|s| {
                        let selection = s.selection.range();
                        format!(
                            "Selection {}..{} · composition {:?} · revision {}",
                            selection.start, selection.end, s.composition, s.revision
                        )
                    })
                })
                .font_size(13.0)
            })
            .with_child({
                let submitted = submitted.clone();
                move |_| {
                    TextInput::new(email.clone())
                        .placeholder("Email address")
                        .single_line(true)
                        .keyboard_type(KeyboardType::Email)
                        .focus(email_focus.clone())
                        .return_key(ReturnKey::Done, move || {
                            submitted.update(email.text());
                            email_focus.blur();
                        })
                        .modifier(Modifier::new().height(36usize))
                }
            })
            .with_child(move |_| {
                Label::new(move || match submitted.read() {
                    value if value.is_empty() => "Submit the email with Done".to_string(),
                    value => format!("Submitted: {value}"),
                })
                .font_size(13.0)
            })
            .with_child(move |_| rich_preview(emphasize))
            .with_child(move |_| {
                SecureInput::new(password)
                    .placeholder("Password")
                    .font_family(FontFamily::Monospace)
                    .modifier(Modifier::new().height(36usize))
            })
    }));
}

fn rich_preview(emphasize: StoredSignal<bool>) -> impl Component {
    let toggle = emphasize.clone();
    Flex::new(
        FlexProps {
            direction: FlexDirection::Column,
            align_items: AlignItems::Start,
            gap: FlexUnit::Absolute(8),
            ..Default::default()
        }
        .into_signal(),
    )
    .with_child(move |_| {
        Label::rich(move || {
            let mut content = RichText::builder();
            content.push("Select and copy ");
            content.push_styled(
                "one native label 🦀",
                RichTextStyle {
                    weight: emphasize.read().then_some(FontWeight::Bold),
                    color: Some(Color::Accent),
                    ..Default::default()
                },
            );
            content.push(". ");
            content.push_styled(
                "Café · café · مرحبًا",
                RichTextStyle {
                    italic: true,
                    underline: true,
                    ..Default::default()
                },
            );
            content.push(" · <literal text> wraps at the offered width. Only the last visible line should end with an ellipsis when this paragraph exceeds three lines.");
            content.build()
        })
        .font_size(18.0)
        .max_lines(Some(3).into_signal())
        .selectable(true)
        .modifier(Modifier::new().max_width(360usize))
    })
    .with_child(move |_| Button::new("Toggle bold", move || toggle.update(!toggle.read())))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum EditAccess {
    Editable,
    ReadOnly,
    Disabled,
}

impl EditAccess {
    fn next(self) -> Self {
        match self {
            Self::Editable => Self::ReadOnly,
            Self::ReadOnly => Self::Disabled,
            Self::Disabled => Self::Editable,
        }
    }

    fn label(self) -> String {
        match self {
            Self::Editable => "Editable",
            Self::ReadOnly => "Read only",
            Self::Disabled => "Disabled",
        }
        .into()
    }
}
