//! Visual treatment shared by the sidebar, mailbox and reader.
use super::*;
use assets::icons;
use panes::{icon, icon_row};

pub const NAVY: Color = Color::rgba(0.083, 0.112, 0.225, 1.);
pub const PANEL: Color = Color::rgba(0.145, 0.187, 0.33, 1.);
pub const WHITE: Color = Color::rgba(1., 1., 1., 1.);
pub const FOG: Color = Color::rgba(0.755, 0.81, 0.935, 1.);
pub const MINT: Color = Color::rgba(0.36, 0.91, 0.81, 1.);
pub const BLUE: Color = Color::rgba(0.265, 0.288, 0.845, 1.);
pub const GOLD: Color = Color::rgba(0.92, 0.55, 0.12, 1.);
pub const WASH: Color = Color::rgba(0.38, 0.47, 0.95, 0.13);

pub fn paint(background: Color, corner_radius: f32) -> SurfaceStyle {
    SurfaceStyle {
        background: Some(background),
        corner_radius,
        ..Default::default()
    }
}
pub fn glyph(asset: VectorAsset, size: usize, color: Color) -> Image {
    icon(asset, size, Some(color).into_signal())
}
pub fn brand() -> Flex {
    icon_row(11)
        .with_child(|_| {
            Image::vector(icons::PLANE, None::<&str>)
                .modifier(Modifier::new().sized(38_usize, 38_usize))
        })
        .with_child(|_| title(TITLE, 22.).color(WHITE.into_signal()))
}
pub fn centered(gap: usize) -> Flex {
    Flex::new(
        FlexProps {
            direction: FlexDirection::Row,
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            gap: FlexUnit::Absolute(gap),
            ..Default::default()
        }
        .into_signal(),
    )
}

pub fn command(
    asset: VectorAsset,
    label: impl Signal<Value = String> + 'static,
    foreground: Color,
    background: Color,
    enabled: impl Fn() -> bool + 'static,
    on_press: impl Fn() + 'static,
) -> Pressable {
    let enabled = std::rc::Rc::new(enabled);
    let show = enabled.clone();
    let label = std::rc::Rc::new(label);
    let content = label.clone();
    Pressable::new(
        move |_| {
            centered(7)
                .modifier(Modifier::new().paddings(EdgeInsets::symmetric(12, 10)))
                .surface_style(move || SurfaceStyle {
                    opacity: if show() { 1. } else { 0.48 },
                    ..paint(background, 10.)
                })
                .with_child(move |_| glyph(asset, 17, foreground))
                .with_child(move |_| {
                    Label::new(move || content.read())
                        .color(foreground.into_signal())
                        .font_size(13.)
                        .font_weight(FontWeight::Semibold.into_signal())
                        .max_lines(Some(1).into_signal())
                })
        },
        move || {
            if enabled() {
                on_press()
            }
        },
    )
    .modifier(Modifier::new().accessibility(move || Accessibility::new().label(label.read())))
}

pub fn icon_action(
    asset: VectorAsset,
    label: &'static str,
    on_press: impl Fn() + 'static,
) -> Pressable {
    Pressable::new(
        move |_| {
            centered(0)
                .modifier(Modifier::new().sized(40_usize, 40_usize))
                .surface_style(paint(PANEL, 12.).into_signal())
                .with_child(move |_| glyph(asset, 20, WHITE))
        },
        on_press,
    )
    .modifier(Modifier::new().accessibility(Accessibility::new().label(label)))
}
