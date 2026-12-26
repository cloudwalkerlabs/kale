use kale::prelude::*;

kale::app!(app);

fn app(ctx: &mut SetupContext) {
    ctx.child(Window::new("Permission Demo", contents, 430.0, 340.0));
}

fn contents(ctx: &mut SetupContext) {
    let pending = ctx.create_signal(false);
    let camera = permission_row(ctx, Permission::Camera, "Camera", pending.clone());
    let microphone = permission_row(ctx, Permission::Microphone, "Microphone", pending);
    ctx.child(
        Flex::new(
            FlexProps {
                direction: FlexDirection::Column,
                gap: FlexUnit::Absolute(14),
                ..Default::default()
            }
            .into_signal(),
        )
        .modifier(Modifier::new().paddings(EdgeInsets::all(24)))
        .with_child(|_| Label::new("Device access").font_size(26.0))
        .with_child(|_| Label::new("Check access without capturing any media."))
        .with_child(move |_| camera)
        .with_child(move |_| microphone),
    );
}

fn permission_row(
    ctx: &mut SetupContext,
    permission: Permission,
    title: &'static str,
    pending: StoredSignal<bool>,
) -> Flex {
    let handle = kale::use_permission(ctx, permission);
    let status = ctx.create_signal(handle.check());
    if let Some(lifecycle) = ctx.use_context(&APP_LIFECYCLE) {
        let handle = handle.clone();
        let status = status.clone();
        ctx.create_effect(move |_, _| {
            if lifecycle.read() == AppLifecycle::Active {
                status.update_if_changes(handle.check());
            }
        });
    }
    let button = Button::new(format!("Request {}", title.to_lowercase()), {
        let pending = pending.clone();
        let status = status.clone();
        move || {
            let result = handle.request({
                let pending = pending.clone();
                let status = status.clone();
                move |result| {
                    pending.update(false);
                    status.update(result);
                }
            });
            match result {
                Ok(()) => pending.update(true),
                Err(error) => status.update(Err(error)),
            }
        }
    })
    .enabled(move || !pending.read());

    Flex::new(
        FlexProps {
            direction: FlexDirection::Column,
            gap: FlexUnit::Absolute(6),
            ..Default::default()
        }
        .into_signal(),
    )
    .with_child(move |_| {
        Label::new(move || {
            let message = match status.read() {
                Ok(PermissionStatus::Granted) => "Granted".into(),
                Ok(PermissionStatus::NotGranted) => "Not granted".into(),
                Ok(PermissionStatus::Restricted) => "Restricted".into(),
                Err(error) => error.to_string(),
            };
            format!("{title} · {message}")
        })
    })
    .with_child(move |_| button)
}
