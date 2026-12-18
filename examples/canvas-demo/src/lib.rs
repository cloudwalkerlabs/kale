//! Prototype demo showcasing the cross-platform `Canvas` + `DrawContext` API:
//! - Reactive circular gauge / progress ring driven by a `Slider`
//! - Sparkline / bar chart with smooth Bézier curve & dashed baseline
//! - Vector primitives panel (transforms, rounded rects, ovals, star path, clipping)

use speck_ui::prelude::*;
use std::f32::consts::{FRAC_PI_2, TAU};

speck_ui::app!(app);

fn card_surface() -> SurfaceStyle {
    SurfaceStyle {
        background: Some(Color::SecondaryBackground),
        corner_radius: 12.0,
        border: Some((1.0, Color::Separator)),
        opacity: 1.0,
    }
}

fn app(ctx: &mut SetupContext) {
    let progress = ctx.create_signal(72usize);
    let show_bars = ctx.create_signal(true);

    let root_props = FlexProps {
        direction: FlexDirection::Column,
        gap: FlexUnit::Absolute(16),
        ..Default::default()
    };
    let top_row_props = FlexProps {
        direction: FlexDirection::Row,
        gap: FlexUnit::Absolute(16),
        align_items: AlignItems::Stretch,
        ..Default::default()
    };
    let controls_props = FlexProps {
        direction: FlexDirection::Row,
        gap: FlexUnit::Absolute(16),
        align_items: AlignItems::Center,
        ..Default::default()
    };

    let root = Flex::new(root_props.into_signal())
        .modifier(Modifier::new().paddings(EdgeInsets::all(20)))
        .with_child(|_| {
            Label::new("Cross-Platform Canvas Prototype")
                .font_size(20.0)
                .font_weight(FontWeight::Bold.into_signal())
        })
        .with_child(|_| {
            Label::new(
                "Native 2D drawing (Core Graphics / Cairo / Android Canvas / Direct2D) driven by reactive signals.",
            )
            .color(Color::SecondaryLabel.into_signal())
        })
        .with_child({
            let progress = progress.clone();
            let show_bars = show_bars.clone();
            move |_| {
                Flex::new(top_row_props.into_signal())
                    .with_child({
                        let p = progress.clone();
                        move |_| gauge_card(p)
                    })
                    .with_child(move |flex| chart_card(progress, show_bars, flex))
            }
        })
        .with_child({
            let progress = progress.clone();
            move |_| primitives_card(progress)
        })
        .with_child(move |_| {
            let p_label = progress.clone();
            let p_slider = progress.clone();
            let s_toggle = show_bars.clone();
            Flex::new(controls_props.into_signal())
                .with_child(move |_| {
                    Label::new(move || format!("Progress: {}%", p_label.read()))
                        .modifier(Modifier::new().width(110usize))
                })
                .with_child(move |flex| {
                    Slider::new(progress, (0..101).into_signal(), move |v| {
                        p_slider.update(v);
                    })
                    .modifier(Modifier::new().with(flex.flex_grow(), 1.0f32))
                })
                .with_child(|_| Label::new("Bars"))
                .with_child(move |_| {
                    Toggle::new(show_bars, move |v| {
                        s_toggle.update(v);
                    })
                })
        });

    ctx.child(Window::new("Speck UI Canvas Demo", root, 700.0, 560.0));
}

fn gauge_card(progress: StoredSignal<usize>) -> impl Component {
    let props = FlexProps {
        direction: FlexDirection::Column,
        gap: FlexUnit::Absolute(8),
        align_items: AlignItems::Center,
        ..Default::default()
    };
    Flex::new(props.into_signal())
        .surface_style(card_surface().into_signal())
        .modifier(
            Modifier::new()
                .paddings(EdgeInsets::all(14))
                .width(210usize),
        )
        .with_child(|_| {
            Label::new("Reactive Gauge").font_weight(FontWeight::Semibold.into_signal())
        })
        .with_child(move |_| {
            let p_draw = progress.clone();
            Stack::new()
                .alignment(Alignment::Center.into_signal())
                .child(
                    Canvas::new(move |dc, size| {
                        let pct = (p_draw.read() as f32 / 100.0).clamp(0.0, 1.0);
                        let center = Point::new(size.width * 0.5, size.height * 0.5);
                        let radius = size.width.min(size.height) * 0.5 - 14.0;
                        if radius <= 0.0 {
                            return;
                        }

                        // Background track
                        let mut track = Path::new();
                        track.circle(center, radius);
                        dc.stroke_path(
                            &track,
                            Color::Separator,
                            &StrokeStyle::new(14.0).cap(LineCap::Round),
                        );

                        // Active arc
                        if pct > 0.0 {
                            let mut arc = Path::new();
                            arc.arc(center, radius, -FRAC_PI_2, TAU * pct, false);
                            dc.stroke_path(
                                &arc,
                                Color::Accent,
                                &StrokeStyle::new(14.0).cap(LineCap::Round),
                            );
                        }

                        // Tick marks around inner ring
                        for i in 0..12 {
                            let angle = -FRAC_PI_2 + TAU * (i as f32 / 12.0);
                            let (s, c) = angle.sin_cos();
                            let inner = radius - 18.0;
                            let outer = radius - 12.0;
                            dc.draw_line(
                                Point::new(center.x + inner * c, center.y + inner * s),
                                Point::new(center.x + outer * c, center.y + outer * s),
                                Color::SecondaryLabel,
                                &StrokeStyle::new(1.5).cap(LineCap::Round),
                            );
                        }
                    })
                    .modifier(Modifier::new().sized(160usize, 160usize)),
                )
                .child(
                    Label::new(move || format!("{}%", progress.read()))
                        .font_size(24.0)
                        .font_weight(FontWeight::Bold.into_signal()),
                )
        })
}

fn chart_card(
    progress: StoredSignal<usize>,
    show_bars: StoredSignal<bool>,
    flex: speck_ui::widgets::FlexScope,
) -> impl Component {
    let props = FlexProps {
        direction: FlexDirection::Column,
        gap: FlexUnit::Absolute(8),
        ..Default::default()
    };
    Flex::new(props.into_signal())
        .surface_style(card_surface().into_signal())
        .modifier(
            Modifier::new()
                .paddings(EdgeInsets::all(14))
                .with(flex.flex_grow(), 1.0f32),
        )
        .with_child(|_| {
            Label::new("Sparkline & Bars").font_weight(FontWeight::Semibold.into_signal())
        })
        .with_child(move |_| {
            Canvas::new(move |dc, size| {
                let p = progress.read() as f32 / 100.0;
                let bars_enabled = show_bars.read();
                let pad_x = 12.0;
                let pad_y = 14.0;
                let w = (size.width - pad_x * 2.0).max(1.0);
                let h = (size.height - pad_y * 2.0).max(1.0);

                // Dashed reference lines
                let dash = StrokeStyle::new(1.0).dash([4.0, 4.0], 0.0);
                for row in 0..=3 {
                    let y = pad_y + h * (row as f32 / 3.0);
                    dc.draw_line(
                        Point::new(pad_x, y),
                        Point::new(pad_x + w, y),
                        Color::Separator,
                        &dash,
                    );
                }

                let base = [0.28f32, 0.52, 0.41, 0.74, 0.60, 0.88, 0.67, 0.92];
                let values: Vec<f32> = base
                    .iter()
                    .enumerate()
                    .map(|(i, &v)| {
                        let wave = ((i as f32 * 0.9) + p * TAU).sin() * 0.12;
                        (v * (0.4 + 0.6 * p) + wave).clamp(0.08, 0.98)
                    })
                    .collect();

                let count = values.len();
                let step = w / count as f32;

                // Optional bars
                if bars_enabled {
                    let bar_w = (step * 0.52).max(6.0);
                    let bar_color = Color::rgba(0.20, 0.56, 0.95, 0.28);
                    for (i, &v) in values.iter().enumerate() {
                        let bh = h * v;
                        let x = pad_x + i as f32 * step + (step - bar_w) * 0.5;
                        let y = pad_y + h - bh;
                        dc.fill_rounded_rect(Rect::new(x, y, bar_w, bh), 4.0, bar_color);
                    }
                }

                // Smooth sparkline path + data points
                let pts: Vec<Point> = values
                    .iter()
                    .enumerate()
                    .map(|(i, &v)| {
                        Point::new(pad_x + (i as f32 + 0.5) * step, pad_y + h * (1.0 - v))
                    })
                    .collect();

                let mut line = Path::new();
                line.move_to(pts[0]);
                for pair in pts.windows(2) {
                    let mid_x = (pair[0].x + pair[1].x) * 0.5;
                    line.cubic_to(
                        Point::new(mid_x, pair[0].y),
                        Point::new(mid_x, pair[1].y),
                        pair[1],
                    );
                }
                dc.stroke_path(
                    &line,
                    Color::Accent,
                    &StrokeStyle::new(2.5)
                        .cap(LineCap::Round)
                        .join(LineJoin::Round),
                );

                for pt in pts {
                    dc.fill_oval(
                        Rect::new(pt.x - 4.0, pt.y - 4.0, 8.0, 8.0),
                        Color::Background,
                    );
                    dc.stroke_oval(
                        Rect::new(pt.x - 4.0, pt.y - 4.0, 8.0, 8.0),
                        Color::Accent,
                        &StrokeStyle::new(2.0),
                    );
                }
            })
            .modifier(Modifier::new().height(160usize))
        })
}

fn primitives_card(progress: StoredSignal<usize>) -> impl Component {
    let props = FlexProps {
        direction: FlexDirection::Column,
        gap: FlexUnit::Absolute(8),
        ..Default::default()
    };
    Flex::new(props.into_signal())
        .surface_style(card_surface().into_signal())
        .modifier(Modifier::new().paddings(EdgeInsets::all(14)))
        .with_child(|_| {
            Label::new("Primitives: Transforms, Clipping, Rounded Rects, Star Path & Dashes")
                .font_weight(FontWeight::Semibold.into_signal())
        })
        .with_child(move |_| {
            Canvas::new(move |dc, size| {
                let angle = (progress.read() as f32 / 100.0) * TAU;
                let cy = size.height * 0.5;

                // 1. Clipped stripes inside a rect
                let clip_box = Rect::new(16.0, cy - 36.0, 110.0, 72.0);
                dc.save();
                dc.clip_rect(clip_box);
                dc.fill_rect(clip_box, Color::rgba(0.14, 0.70, 0.54, 0.18));
                let stripe_color = Color::rgba(0.14, 0.70, 0.54, 0.65);
                for i in -4..10 {
                    let x = clip_box.x + i as f32 * 16.0;
                    dc.draw_line(
                        Point::new(x, clip_box.bottom() + 8.0),
                        Point::new(x + 48.0, clip_box.y - 8.0),
                        stripe_color,
                        &StrokeStyle::new(6.0),
                    );
                }
                dc.restore();
                dc.stroke_rect(
                    clip_box,
                    Color::rgba(0.14, 0.70, 0.54, 1.0),
                    &StrokeStyle::new(2.0),
                );

                // 2. Rotating star path via save/translate/rotate/restore
                let star_center = Point::new(210.0, cy);
                dc.save();
                dc.translate(star_center.x, star_center.y);
                dc.rotate(angle);
                let mut star = Path::new();
                for i in 0..10 {
                    let r = if i % 2 == 0 { 34.0 } else { 15.0 };
                    let a = -FRAC_PI_2 + TAU * (i as f32 / 10.0);
                    let pt = Point::new(r * a.cos(), r * a.sin());
                    if i == 0 {
                        star.move_to(pt);
                    } else {
                        star.line_to(pt);
                    }
                }
                star.close();
                dc.fill_path(&star, Color::rgba(0.95, 0.65, 0.15, 0.85));
                dc.stroke_path(
                    &star,
                    Color::rgba(0.76, 0.42, 0.05, 1.0),
                    &StrokeStyle::new(2.0).join(LineJoin::Round),
                );
                dc.restore();

                // 3. Concentric ovals with dashed stroke
                let oval_rect = Rect::new(295.0, cy - 34.0, 120.0, 68.0);
                dc.fill_oval(oval_rect, Color::rgba(0.55, 0.36, 0.96, 0.22));
                dc.stroke_oval(
                    oval_rect,
                    Color::rgba(0.55, 0.36, 0.96, 1.0),
                    &StrokeStyle::new(2.5)
                        .cap(LineCap::Round)
                        .dash([8.0, 6.0], angle * 10.0),
                );

                // 4. Quadratic Bézier wave
                let wave_x0 = 455.0;
                let wave_w = (size.width - wave_x0 - 20.0).max(80.0);
                let mut wave = Path::new();
                wave.move_to(Point::new(wave_x0, cy));
                wave.quad_to(
                    Point::new(wave_x0 + wave_w * 0.25, cy - 38.0),
                    Point::new(wave_x0 + wave_w * 0.5, cy),
                );
                wave.quad_to(
                    Point::new(wave_x0 + wave_w * 0.75, cy + 38.0),
                    Point::new(wave_x0 + wave_w, cy),
                );
                dc.stroke_path(
                    &wave,
                    Color::Destructive,
                    &StrokeStyle::new(3.5).cap(LineCap::Round),
                );
            })
            .modifier(Modifier::new().height(100usize))
        })
}
