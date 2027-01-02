use kale::platform::winui::{MountedView, mount_view};
use kale::prelude::*;
use naui_winui3::Microsoft::UI::Dispatching::{DispatcherQueue, DispatcherQueueTimer};
use naui_winui3::Microsoft::UI::Xaml::Controls::{
    Border, Button as NativeButton, ContentControl, Orientation, StackPanel, TextBlock,
};
use naui_winui3::Microsoft::UI::Xaml::Media::SolidColorBrush;
use naui_winui3::Microsoft::UI::Xaml::{
    Application, CornerRadius, ElementTheme, FlowDirection, RoutedEventHandler, Thickness,
    Window as NativeWindow,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use windows::Foundation::{PropertyValue, TimeSpan, TypedEventHandler};
use windows::Graphics::SizeInt32;
use windows_core::{HSTRING, Result};

thread_local! {
    static HOST: RefCell<Option<Host>> = const { RefCell::new(None) };
}

struct Pane {
    view: MountedView,
    count: StoredSignal<u32>,
    rendered: Rc<Cell<u32>>,
    bounds: Rc<dyn Signal<Value = ContentBounds>>,
    lifecycle: Rc<Cell<AppLifecycle>>,
    scheme: Rc<dyn Signal<Value = ColorScheme>>,
    direction: Rc<dyn Signal<Value = LayoutDirection>>,
    shortcuts: Rc<ShortcutRegistry>,
    cleaned: Rc<Cell<bool>>,
}

fn pane(
    parent: &impl kale::platform::winui::MountContainer,
    title: &'static str,
    initial: u32,
) -> Pane {
    let mut state = None;
    let view = mount_view(parent, |ctx| {
        let count = ctx.create_signal(initial);
        let bounds = ctx.use_context(&CONTENT_BOUNDS).unwrap();
        let lifecycle = ctx.use_context(&APP_LIFECYCLE).unwrap();
        let rendered = Rc::new(Cell::new(0));
        let last_lifecycle = Rc::new(Cell::new(AppLifecycle::Inactive));
        let cleaned = Rc::new(Cell::new(false));
        ctx.on_cleanup({
            let cleaned = cleaned.clone();
            move || cleaned.set(true)
        });
        assert_eq!(
            ctx.use_context(&WINDOW_INSETS).unwrap().read(),
            WindowInsets::default()
        );
        assert_eq!(
            ctx.use_context(&CONTENT_INSETS).unwrap().read(),
            WindowInsets::default()
        );
        ctx.create_effect({
            let last_lifecycle = last_lifecycle.clone();
            move |_, _| last_lifecycle.set(lifecycle.read())
        });
        let increment = {
            let count = count.clone();
            move || count.update(count.read() + 1)
        };
        let shortcut = increment.clone();
        register_shortcut(ctx, KeyShortcut::primary(Key::char('i')), move || {
            shortcut();
            true
        });
        let total = {
            let count = count.clone();
            let rendered = rendered.clone();
            move || {
                let value = count.read();
                rendered.set(value);
                value.to_string()
            }
        };
        let size = {
            let bounds = bounds.clone();
            move || {
                let size = bounds.read();
                format!("{:.0} × {:.0} px", size.width, size.height)
            }
        };
        ctx.child(
            Flex::new(|| FlexProps {
                direction: FlexDirection::Column,
                gap: FlexUnit::Absolute(10),
                align_items: AlignItems::Start,
                ..Default::default()
            })
            .with_child(|_| {
                Label::new(title.to_owned())
                    .font_size(18.0)
                    .font_weight(|| FontWeight::Semibold)
            })
            .with_child(|_| Label::new(total).font_size(42.0).color(|| Color::Accent))
            .with_child(|_| Button::new("Add one".to_owned(), increment))
            .with_child(|_| Label::new(size).color(|| Color::SecondaryLabel))
            .modifier(Modifier::new().paddings(EdgeInsets::all(22))),
        );
        state = Some((
            count,
            rendered,
            bounds,
            last_lifecycle,
            cleaned,
            ctx.use_context(&COLOR_SCHEME).unwrap(),
            ctx.use_context(&LAYOUT_DIRECTION).unwrap(),
            ctx.use_context(&SHORTCUT_REGISTRY).unwrap().read(),
        ));
    });
    view.set_lifecycle(AppLifecycle::Active);
    let (count, rendered, bounds, lifecycle, cleaned, scheme, direction, shortcuts) =
        state.unwrap();
    Pane {
        view,
        count,
        rendered,
        bounds,
        lifecycle,
        scheme,
        direction,
        shortcuts,
        cleaned,
    }
}

struct Host {
    _window: NativeWindow,
    timer: Option<DispatcherQueueTimer>,
    cards: StackPanel,
    slot: Border,
    first: Option<Pane>,
    second: Pane,
    toggle: NativeButton,
    resize: NativeButton,
}

impl Host {
    fn toggle(&mut self) {
        if self.first.take().is_some() {
            self.toggle
                .SetContent(&PropertyValue::CreateString(&HSTRING::from("Restore tasks")).unwrap())
                .unwrap();
        } else {
            self.first = Some(pane(&self.slot, "Tasks", 3));
            self.toggle
                .SetContent(&PropertyValue::CreateString(&HSTRING::from("Remove tasks")).unwrap())
                .unwrap();
        }
    }

    fn resize(&self) {
        let width = if self.slot.Width().unwrap() == 260.0 {
            340.0
        } else {
            260.0
        };
        self.slot.SetWidth(width).unwrap();
    }
}

fn card() -> Result<Border> {
    let card = Border::new()?;
    card.SetWidth(260.0)?;
    card.SetHeight(240.0)?;
    card.SetCornerRadius(CornerRadius {
        TopLeft: 12.,
        TopRight: 12.,
        BottomLeft: 12.,
        BottomRight: 12.,
    })?;
    let brush = SolidColorBrush::new()?;
    brush.SetColor(windows::UI::Color {
        A: 255,
        R: 255,
        G: 255,
        B: 255,
    })?;
    card.SetBackground(&brush)?;
    Ok(card)
}

fn native_button(title: &str, action: fn(&mut Host)) -> Result<NativeButton> {
    let button = NativeButton::new()?;
    button.SetContent(&PropertyValue::CreateString(&HSTRING::from(title)).unwrap())?;
    button.Click(&RoutedEventHandler::new(move |_, _| {
        HOST.with_borrow_mut(|host| action(host.as_mut().unwrap()));
        Ok(())
    }))?;
    Ok(button)
}

pub(super) fn open() -> Result<()> {
    let window = NativeWindow::new()?;
    window.SetTitle(&HSTRING::from("WinUI host · Kale"))?;
    window.AppWindow()?.Resize(SizeInt32 {
        Width: 710,
        Height: 450,
    })?;
    let root = StackPanel::new()?;
    root.SetRequestedTheme(ElementTheme::Light)?;
    root.SetMargin(Thickness {
        Left: 32.,
        Top: 24.,
        Right: 32.,
        Bottom: 24.,
    })?;
    root.SetSpacing(18.)?;
    let heading = TextBlock::new()?;
    heading.SetText(&HSTRING::from("Workspace"))?;
    heading.SetFontSize(28.)?;
    root.Children()?.Append(&heading)?;
    let actions = StackPanel::new()?;
    actions.SetOrientation(Orientation::Horizontal)?;
    actions.SetSpacing(12.)?;
    let toggle = native_button("Remove tasks", Host::toggle)?;
    let resize = native_button("Resize tasks", |host| host.resize())?;
    actions.Children()?.Append(&toggle)?;
    actions.Children()?.Append(&resize)?;
    root.Children()?.Append(&actions)?;
    let cards = StackPanel::new()?;
    cards.SetSpacing(16.)?;
    cards.SetOrientation(Orientation::Horizontal)?;
    let slot = card()?;
    let other = card()?;
    let content = ContentControl::new()?;
    content.SetHorizontalContentAlignment(
        naui_winui3::Microsoft::UI::Xaml::HorizontalAlignment::Stretch,
    )?;
    content.SetVerticalContentAlignment(
        naui_winui3::Microsoft::UI::Xaml::VerticalAlignment::Stretch,
    )?;
    other.SetChild(&content)?;
    cards.Children()?.Append(&slot)?;
    cards.Children()?.Append(&other)?;
    root.Children()?.Append(&cards)?;
    let background = Border::new()?;
    let brush = SolidColorBrush::new()?;
    brush.SetColor(windows::UI::Color {
        A: 255,
        R: 241,
        G: 244,
        B: 249,
    })?;
    background.SetBackground(&brush)?;
    background.SetChild(&root)?;
    window.SetContent(&background)?;
    let first = Some(pane(&slot, "Tasks", 3));
    let second = pane(&content, "Notes", 7);
    HOST.with_borrow_mut(|host| {
        *host = Some(Host {
            _window: window.clone(),
            timer: None,
            cards,
            slot,
            first,
            second,
            toggle,
            resize,
        })
    });
    window.Activate()?;
    if std::env::args().any(|arg| arg == "--check") {
        check()?;
    }
    Ok(())
}

pub(super) fn close() {
    HOST.with_borrow_mut(|slot| slot.take());
}

fn check() -> Result<()> {
    check_container_ownership()?;
    let timer = DispatcherQueue::GetForCurrentThread()?.CreateTimer()?;
    timer.SetInterval(TimeSpan {
        Duration: 2_500_000,
    })?;
    let step = Cell::new(0);
    timer.Tick(&TypedEventHandler::<DispatcherQueueTimer, _>::new(
        move |timer, _| {
            HOST.with_borrow_mut(|host| {
                let host = host.as_mut().unwrap();
                let first = host.first.as_ref();
                match step.get() {
                    0 => {
                        let first = first.unwrap();
                        assert!(host.slot.IsLoaded().unwrap());
                        assert_eq!(first.bounds.read().width, 260.);
                        assert!(!Rc::ptr_eq(&first.shortcuts, &host.second.shortcuts));
                        assert!(
                            first
                                .shortcuts
                                .dispatch(KeyShortcut::primary(Key::char('i')), false)
                        );
                        host.second.count.update(8u32);
                        host.resize();
                        host.slot
                            .SetFlowDirection(FlowDirection::RightToLeft)
                            .unwrap();
                        host.slot.SetRequestedTheme(ElementTheme::Dark).unwrap();
                    }
                    1 => {
                        let first = first.unwrap();
                        assert_eq!(first.rendered.get(), 4);
                        assert_eq!(host.second.rendered.get(), 8);
                        assert_eq!(first.bounds.read().width, 340.);
                        assert_eq!(first.direction.read(), LayoutDirection::Rtl);
                        assert_eq!(first.scheme.read(), ColorScheme::Dark);
                        first.view.set_lifecycle(AppLifecycle::Background);
                        assert_eq!(first.lifecycle.get(), AppLifecycle::Background);
                        host.cards.Children().unwrap().RemoveAt(0).unwrap();
                    }
                    2 => {
                        let first = first.unwrap();
                        assert!(!host.slot.IsLoaded().unwrap());
                        assert!(first.view.is_mounted());
                        assert!(!first.cleaned.get());
                        host.cards
                            .Children()
                            .unwrap()
                            .InsertAt(0, &host.slot)
                            .unwrap();
                        first.view.set_lifecycle(AppLifecycle::Active);
                        first.count.update(5u32);
                    }
                    3 => {
                        let first = first.unwrap();
                        assert!(host.slot.IsLoaded().unwrap());
                        assert_eq!(first.rendered.get(), 5);
                        let cleaned = first.cleaned.clone();
                        let rendered = first.rendered.clone();
                        first.count.update(6u32);
                        host.toggle();
                        assert!(cleaned.get());
                        assert_eq!(rendered.get(), 5);
                        assert!(host.slot.Child().is_err());
                        host.second.count.update(9u32);
                    }
                    4 => {
                        assert_eq!(host.second.rendered.get(), 9);
                        assert_eq!(host.second.scheme.read(), ColorScheme::Light);
                        assert_eq!(host.second.direction.read(), LayoutDirection::Ltr);
                        assert!(host.toggle.IsLoaded().unwrap() && host.resize.IsLoaded().unwrap());
                        host.slot.SetRequestedTheme(ElementTheme::Light).unwrap();
                        host.slot
                            .SetFlowDirection(FlowDirection::LeftToRight)
                            .unwrap();
                        host.toggle();
                    }
                    5 => {
                        let first = first.unwrap();
                        assert_eq!(first.bounds.read().width, 340.);
                        assert_eq!(first.rendered.get(), 3);
                        assert_eq!(host.second.rendered.get(), 9);
                        timer.as_ref().unwrap().Stop().unwrap();
                        println!("WinUI host check passed");
                        Application::Current().unwrap().Exit().unwrap();
                    }
                    _ => unreachable!(),
                }
                step.set(step.get() + 1);
            });
            Ok(())
        },
    ))?;
    timer.SetIsRepeating(true)?;
    timer.Start()?;
    HOST.with_borrow_mut(|host| host.as_mut().unwrap().timer = Some(timer));
    Ok(())
}

// A host may replace a pane before the handle is dropped.
fn check_container_ownership() -> Result<()> {
    let grid = naui_winui3::Microsoft::UI::Xaml::Controls::Grid::new()?;
    let sibling = TextBlock::new()?;
    grid.Children()?.Append(&sibling)?;
    let mut mounted = mount_view(&grid, |_| {});
    assert_eq!(grid.Children()?.Size()?, 2);
    mounted.unmount();
    assert!(!mounted.is_mounted());
    assert_eq!(grid.Children()?.Size()?, 1);
    let slot = ContentControl::new()?;
    let mounted = mount_view(&slot, |_| {});
    let replacement = TextBlock::new()?;
    slot.SetContent(&replacement)?;
    drop(mounted);
    assert_eq!(
        slot.Content()?,
        windows_core::Interface::cast(&replacement)?
    );
    Ok(())
}
