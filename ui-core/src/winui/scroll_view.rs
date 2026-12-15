use crate::widgets::scroll_view::host_content;
use crate::widgets::{self, NativeView, ScrollDirection};
use naui_winui3::Microsoft::UI::Xaml::Controls::{ScrollBarVisibility, ScrollMode, ScrollViewer};
use naui_winui3::Microsoft::UI::Xaml::{
    FrameworkElement, HorizontalAlignment, SizeChangedEventHandler, VerticalAlignment,
};
use reactive_core::{Component, SetupContext};
use windows_core::Interface;

pub type ScrollView = NativeView<super::NativeViewHandle, ScrollViewer>;

fn sync_cross_axis(direction: ScrollDirection, child: &FrameworkElement, width: f64, height: f64) {
    match direction {
        ScrollDirection::Vertical if width > 0.0 => {
            let current = child.Width().unwrap_or(f64::NAN);
            if !current.is_finite() || (current - width).abs() >= 0.5 {
                super::ignore_error(child.SetWidth(width));
            }
        }
        ScrollDirection::Horizontal if height > 0.0 => {
            let current = child.Height().unwrap_or(f64::NAN);
            if !current.is_finite() || (current - height).abs() >= 0.5 {
                super::ignore_error(child.SetHeight(height));
            }
        }
        _ => {}
    }
}

impl widgets::ScrollView for ScrollView {
    fn new<C: Component + 'static>(
        direction: ScrollDirection,
        content: impl FnOnce(&mut SetupContext) -> C + 'static,
    ) -> Self {
        NativeView::from_parts(
            move |ctx| {
                let view = ScrollViewer::new().expect("failed to create WinUI ScrollViewer");
                let (vertical, horizontal) = match direction {
                    ScrollDirection::Vertical => (ScrollMode::Auto, ScrollMode::Disabled),
                    ScrollDirection::Horizontal => (ScrollMode::Disabled, ScrollMode::Auto),
                };
                let bar = |mode| {
                    if mode == ScrollMode::Disabled {
                        ScrollBarVisibility::Disabled
                    } else {
                        ScrollBarVisibility::Auto
                    }
                };
                super::ignore_error(view.SetVerticalScrollMode(vertical));
                super::ignore_error(view.SetHorizontalScrollMode(horizontal));
                super::ignore_error(view.SetVerticalScrollBarVisibility(bar(vertical)));
                super::ignore_error(view.SetHorizontalScrollBarVisibility(bar(horizontal)));
                super::ignore_error(view.SetHorizontalContentAlignment(HorizontalAlignment::Left));
                super::ignore_error(view.SetVerticalContentAlignment(VerticalAlignment::Top));

                let view_for_attach = view.clone();
                host_content::<super::platform::WinUI, C>(ctx, content, move |child| {
                    if let Ok(fe) = child.cast::<FrameworkElement>() {
                        super::ignore_error(fe.SetHorizontalAlignment(HorizontalAlignment::Left));
                        super::ignore_error(fe.SetVerticalAlignment(VerticalAlignment::Top));
                        let w = view_for_attach.ActualWidth().unwrap_or(0.0);
                        let h = view_for_attach.ActualHeight().unwrap_or(0.0);
                        sync_cross_axis(direction, &fe, w, h);
                    }
                    super::ignore_error(view_for_attach.SetContent(&child));
                });

                let token = view.SizeChanged(&SizeChangedEventHandler::new(move |sender, args| {
                    let (Some(sender), Some(args)) = (sender.as_ref(), args.as_ref()) else {
                        return Ok(());
                    };
                    let Ok(size) = args.NewSize() else {
                        return Ok(());
                    };
                    if let Some(fe) = sender
                        .cast::<ScrollViewer>()
                        .ok()
                        .and_then(|sv| sv.Content().ok())
                        .and_then(|c| c.cast::<FrameworkElement>().ok())
                    {
                        sync_cross_axis(
                            direction,
                            &fe,
                            f64::from(size.Width),
                            f64::from(size.Height),
                        );
                    }
                    Ok(())
                }));
                let view_for_cleanup = view.clone();
                ctx.on_cleanup(move || {
                    if let Ok(token) = token {
                        super::ignore_error(view_for_cleanup.RemoveSizeChanged(token));
                    }
                });
                view
            },
            |view| super::to_element(&view),
            |_, _| {},
            Default::default(),
            &super::VIEW_REGISTRY_KEY,
        )
    }
}
