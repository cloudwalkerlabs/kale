use kale::core::ContextKey;
use kale::prelude::*;

kale::app!(state = setup_state, view = setup_view);

#[derive(Clone)]
enum ActionRequest {
    Idle,
    OpenUrl(u64, String),
    Share(u64, ShareContent),
    #[cfg(any(all(target_os = "macos", not(feature = "gtk")), target_os = "ios"))]
    ShareAppleMail(u64, String, ShareContent),
}

#[derive(Clone)]
struct DemoState {
    action_seq: StoredSignal<u64>,
    request: StoredSignal<ActionRequest>,
    action_status: ReadStoredSignal<ResourceState<String>>,
    activations: StoredSignal<Vec<String>>,
}

static DEMO: ContextKey<DemoState> = ContextKey::new();

fn setup_state(ctx: &mut SetupContext) {
    let apps = use_external_apps(ctx).expect("native app runner installs ExternalApps");
    let action_seq = ctx.create_signal(0u64);
    let request = ctx.create_signal(ActionRequest::Idle);
    let activations = ctx.create_signal(Vec::<String>::new());

    let apps_for_res = apps.clone();
    let action_status = ctx.create_resource(request.clone(), move |req| {
        let apps = apps_for_res.clone();
        async move {
            match req {
                ActionRequest::Idle => "Ready — trigger an external URL or share sheet.".into(),
                ActionRequest::OpenUrl(id, url) => match apps.open_url(&url).await {
                    Ok(true) => format!("[#{id}] Opened URL: {url}"),
                    Ok(false) => format!("[#{id}] No handler accepted URL: {url}"),
                    Err(error) => format!("[#{id}] open_url error: {error}"),
                },
                ActionRequest::Share(id, content) => match apps.share(content).await {
                    Ok(ShareOutcome::Completed) => format!("[#{id}] Share sheet completed."),
                    Ok(ShareOutcome::Cancelled) => format!("[#{id}] Share sheet cancelled."),
                    Ok(ShareOutcome::Dispatched) => format!("[#{id}] Share sheet presented by OS."),
                    Err(error) => format!("[#{id}] share error: {error}"),
                },
                #[cfg(all(target_os = "macos", not(feature = "gtk")))]
                ActionRequest::ShareAppleMail(id, subject, content) => {
                    match kale::platform::appkit::share_with_subject(
                        kale::platform::appkit::SubjectShareActivity::ComposeEmail,
                        subject,
                        content,
                    )
                    .await
                    {
                        Ok(ShareOutcome::Completed) => {
                            format!("[#{id}] Apple Mail draft completed.")
                        }
                        Ok(ShareOutcome::Cancelled) => {
                            format!("[#{id}] Apple Mail draft cancelled.")
                        }
                        Ok(ShareOutcome::Dispatched) => {
                            format!("[#{id}] Apple Mail draft dispatched.")
                        }
                        Err(error) => format!("[#{id}] Apple Mail share error: {error}"),
                    }
                }
                #[cfg(target_os = "ios")]
                ActionRequest::ShareAppleMail(id, subject, content) => {
                    match kale::platform::uikit::share_with_subject(
                        kale::platform::uikit::SubjectShareActivity::Mail,
                        subject,
                        content,
                    )
                    .await
                    {
                        Ok(ShareOutcome::Completed) => {
                            format!("[#{id}] Apple Mail draft completed.")
                        }
                        Ok(ShareOutcome::Cancelled) => {
                            format!("[#{id}] Apple Mail draft cancelled.")
                        }
                        Ok(ShareOutcome::Dispatched) => {
                            format!("[#{id}] Apple Mail draft dispatched.")
                        }
                        Err(error) => format!("[#{id}] Apple Mail share error: {error}"),
                    }
                }
            }
        }
    });

    let activations_for_cb = activations.clone();
    let _ = apps.on_activation(ctx, move |event| match event {
        ActivationEvent::OpenUrl(url) => {
            let mut items = activations_for_cb.read();
            items.insert(0, url);
            items.truncate(5);
            activations_for_cb.update(items);
        }
        _ => {}
    });

    ctx.set_static_context(
        &DEMO,
        DemoState {
            action_seq,
            request,
            action_status,
            activations,
        },
    );
}

fn setup_view(ctx: &mut SetupContext) {
    ctx.child(Window::new("Kale Inter-App Demo", contents, 560.0, 520.0));
}

fn contents(ctx: &mut SetupContext) {
    let state = ctx.use_context(&DEMO).expect("DEMO state").read();
    let scheme = ctx.use_context(&COLOR_SCHEME);
    let locale = ctx.use_context(&LOCALE);
    let direction = ctx.use_context(&LAYOUT_DIRECTION);
    let bounds = ctx.use_context(&CONTENT_BOUNDS);

    let trigger_open = {
        let seq = state.action_seq.clone();
        let req = state.request.clone();
        move |url: &'static str| {
            let next = seq.read() + 1;
            seq.update(next);
            req.update(ActionRequest::OpenUrl(next, url.to_string()));
        }
    };

    let trigger_share = {
        let seq = state.action_seq.clone();
        let req = state.request.clone();
        move || {
            let next = seq.read() + 1;
            seq.update(next);
            req.update(ActionRequest::Share(
                next,
                ShareContent::text("Check out Kale UI — fine-grained reactive native UI in Rust")
                    .with_url("https://github.com/cloudwalkerlabs/kale")
                    .with_title("Kale UI"),
            ));
        }
    };

    #[cfg(any(all(target_os = "macos", not(feature = "gtk")), target_os = "ios"))]
    let trigger_apple_mail = {
        let seq = state.action_seq.clone();
        let req = state.request.clone();
        move || {
            let next = seq.read() + 1;
            seq.update(next);
            req.update(ActionRequest::ShareAppleMail(
                next,
                "Kale UI Draft".to_string(),
                ShareContent::text("Check out Kale UI — fine-grained reactive native UI in Rust")
                    .with_url("https://github.com/cloudwalkerlabs/kale"),
            ));
        }
    };

    let status_sig = state.action_status.clone();
    let activations_sig = state.activations.clone();

    #[cfg_attr(not(target_os = "android"), allow(unused_mut))]
    let mut column = Flex::new(
        FlexProps {
            direction: FlexDirection::Column,
            gap: FlexUnit::Absolute(14),
            ..Default::default()
        }
        .into_signal(),
    )
    .modifier(Modifier::new().paddings(EdgeInsets::all(20)))
    .with_child(|_| {
        Label::new("Inter-App Interaction")
            .font_size(24.0)
            .font_weight(FontWeight::Bold.into_signal())
    })
    .with_child(|_| {
        Label::new("Semantic cross-platform URL handoff, OS share sheet, inbound deep links, and live reactive configuration.")
            .font_size(13.0)
    })
    .with_child(|_| Divider::new(DividerOrientation::Horizontal))
    .with_child(|_| {
        Label::new("Outbound Handoff & Share")
            .font_size(16.0)
            .font_weight(FontWeight::Semibold.into_signal())
    })
    .with_child(move |_| {
        let open_github = trigger_open.clone();
        let open_mail = trigger_open.clone();
        let open_bad = trigger_open.clone();
        let share_now = trigger_share.clone();
        #[cfg_attr(
            not(any(all(target_os = "macos", not(feature = "gtk")), target_os = "ios")),
            allow(unused_mut)
        )]
        let mut row = Flex::new(
            FlexProps {
                direction: FlexDirection::Row,
                wrap: FlexWrap::Wrap,
                gap: FlexUnit::Absolute(10),
                ..Default::default()
            }
            .into_signal(),
        )
        .with_child(move |_| {
            Button::new("Open GitHub", move || {
                open_github("https://github.com/cloudwalkerlabs/kale");
            })
        })
        .with_child(move |_| {
            Button::new("Open Mailto", move || {
                open_mail("mailto:hello@example.com?subject=Kale");
            })
        })
        .with_child(move |_| {
            Button::new("Share Link…", move || {
                share_now();
            })
        })
        .with_child(move |_| {
            Button::new("Test Invalid URL", move || {
                open_bad("not a valid url");
            })
        });
        #[cfg(any(all(target_os = "macos", not(feature = "gtk")), target_os = "ios"))]
        {
            let share_mail = trigger_apple_mail.clone();
            row = row.with_child(move |_| {
                Button::new("Share Mail Draft…", move || {
                    share_mail();
                })
            });
        }
        row
    })
    .with_child(move |_| {
        Label::new(move || match status_sig.read() {
            ResourceState::Loading(_) => "Dispatching…".to_string(),
            ResourceState::Ready(message) => message,
        })
        .font_size(13.0)
    })
    .with_child(|_| Divider::new(DividerOrientation::Horizontal))
    .with_child(|_| {
        Label::new("Inbound Activations (Deep Links)")
            .font_size(16.0)
            .font_weight(FontWeight::Semibold.into_signal())
    })
    .with_child(move |_| {
        Label::new(move || {
            let items = activations_sig.read();
            if items.is_empty() {
                "No inbound URL activations received yet.".to_string()
            } else {
                format!("Received ({}):\n{}", items.len(), items.join("\n"))
            }
        })
        .font_size(13.0)
    })
    .with_child(|_| Divider::new(DividerOrientation::Horizontal))
    .with_child(|_| {
        Label::new("Live Configuration Signals")
            .font_size(16.0)
            .font_weight(FontWeight::Semibold.into_signal())
    })
    .with_child(move |_| {
        Label::new(move || {
            let scheme_str = match scheme.as_ref().map(|s| s.read()) {
                Some(ColorScheme::Dark) => "Dark",
                Some(ColorScheme::Light) => "Light",
                None => "Unknown",
            };
            let locale_str = locale
                .as_ref()
                .map(|l| l.read())
                .unwrap_or_else(|| "unknown".into());
            let dir_str = match direction.as_ref().map(|d| d.read()) {
                Some(LayoutDirection::Rtl) => "RTL",
                Some(LayoutDirection::Ltr) => "LTR",
                None => "Unknown",
            };
            let bounds_str = bounds
                .as_ref()
                .map(|b| {
                    let b = b.read();
                    format!("{:.0} × {:.0}", b.width, b.height)
                })
                .unwrap_or_else(|| "unknown".into());
            format!(
                "Color scheme: {scheme_str}  ·  Locale: {locale_str}  ·  Direction: {dir_str}  ·  Viewport: {bounds_str}"
            )
        })
        .font_size(13.0)
    });

    #[cfg(target_os = "android")]
    {
        let activity_result = kale::platform::android::use_activity_result(ctx);
        let result_status = ctx.create_signal("No Android activity result yet.".to_string());
        let result_status_label = result_status.clone();
        column = column
            .with_child(|_| Divider::new(DividerOrientation::Horizontal))
            .with_child(|_| {
                Label::new("Android ActivityResult Escape Hatch")
                    .font_size(16.0)
                    .font_weight(FontWeight::Semibold.into_signal())
            })
            .with_child(move |_| {
                Button::new("Start ACTION_OPEN_DOCUMENT for Result", move || {
                    result_status.update("Waiting for external Activity…");
                    let intent = kale::platform::android::IntentSpec::action(
                        "android.intent.action.OPEN_DOCUMENT",
                    )
                    .category("android.intent.category.OPENABLE")
                    .mime_type("*/*");
                    let status = result_status.clone();
                    if let Err(err) = activity_result.start_for_result(intent, move |res| {
                        status.update(match res {
                            Ok(result) if result.is_ok() => format!(
                                "RESULT_OK · URI: {}",
                                result.data_uri().unwrap_or_else(|| "(none)".into())
                            ),
                            Ok(result) if result.is_canceled() => "RESULT_CANCELED".to_string(),
                            Ok(result) => format!("Result code: {}", result.result_code),
                            Err(err) => format!("ActivityResult error: {err}"),
                        });
                    }) {
                        result_status.update(format!("Launch failed: {err}"));
                    }
                })
            })
            .with_child(move |_| Label::new(move || result_status_label.read()).font_size(13.0));
    }

    ctx.child(ScrollView::new(ScrollDirection::Vertical, move |_| column));
}
