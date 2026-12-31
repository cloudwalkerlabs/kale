use kale::prelude::*;

kale::app!(app);

#[cfg(any(target_os = "ios", target_os = "android"))]
fn app(ctx: &mut SetupContext) {
    ctx.child(Window::hosted("Window Demo", |ctx: &mut SetupContext| {
        let bounds = ctx.use_context(&CONTENT_BOUNDS).unwrap();
        let layout = bounds.clone();
        ctx.child(
            Flex::new(move || FlexProps {
                direction: if layout.read().width >= 560.0 {
                    FlexDirection::Row
                } else {
                    FlexDirection::Column
                },
                gap: FlexUnit::Absolute(24),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..Default::default()
            })
            .modifier(Modifier::new().paddings(EdgeInsets::all(24)))
            .with_child(|_| Label::new("Content bounds").font_size(24.0))
            .with_child(move |_| {
                Label::new(move || {
                    let size = bounds.read();
                    format!("{:.0} × {:.0}", size.width, size.height)
                })
                .font_size(32.0)
            }),
        );
    }));
}

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
fn app(ctx: &mut SetupContext) {
    use kale::desktop::DesktopWindow;

    let focus = FocusHandle::new(ctx);
    let focused = focus.is_focused();
    let minimum = ctx.create_signal(ContentBounds::new(360.0, 240.0));
    let allow_close = ctx.create_signal(false);
    let vetoed = ctx.create_signal(false);
    let can_close = allow_close.clone();
    let enable_close = allow_close.clone();
    let blocked = vetoed.clone();
    let size = minimum.clone();
    let increase = minimum.clone();
    let content = move |ctx: &mut SetupContext| {
        let bounds = ctx.use_context(&CONTENT_BOUNDS).unwrap();
        let status = move || {
            if allow_close.read() {
                "Closing allowed"
            } else if vetoed.read() {
                "Close request blocked"
            } else {
                "Closing blocked"
            }
            .to_owned()
        };
        ctx.child(
            Flex::new(
                FlexProps {
                    direction: FlexDirection::Column,
                    gap: FlexUnit::Absolute(12),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    ..Default::default()
                }
                .into_signal(),
            )
            .with_child(move |_| {
                Label::new(move || {
                    let size = bounds.read();
                    format!("{:.0} × {:.0}", size.width, size.height)
                })
                .font_size(28.0)
            })
            .with_child(move |_| {
                Label::new(move || {
                    let min = size.read();
                    format!("Minimum {:.0} × {:.0}", min.width, min.height)
                })
            })
            .with_child(move |_| {
                Label::new(move || {
                    if focused.read() {
                        "Window active"
                    } else {
                        "Window inactive"
                    }
                    .to_owned()
                })
            })
            .with_child(move |_| Label::new(status))
            .with_child(move |_| {
                Button::new("Increase minimum", move || {
                    increase.update(ContentBounds::new(600.0, 400.0));
                })
            })
            .with_child(move |_| Button::new("Allow closing", move || enable_close.update(true))),
        );
    };
    ctx.child(
        Window::new("Window Demo", content, 480.0, 320.0)
            .with_min_size_signal(minimum)
            .with_focus_handle(focus.clone())
            .with_close_request(move || {
                blocked.update(!can_close.read());
                can_close.read()
            }),
    );
    focus.request_focus();
}
