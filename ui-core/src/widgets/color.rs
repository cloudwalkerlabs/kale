/// A platform semantic color or an explicit sRGB color. Explicit channels
/// are normalized to the inclusive range 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Color {
    Label,
    SecondaryLabel,
    Background,
    SecondaryBackground,
    Accent,
    /// Fill for selected rows and navigation entries.
    Selection,
    /// Foreground on the platform selection fill.
    OnSelection,
    /// Foreground on the platform accent fill.
    OnAccent,
    /// Opaque contrasting fill for banners, sidebars, and similar regions.
    InverseSurface,
    Destructive,
    Separator,
    Rgba {
        r: f32,
        g: f32,
        b: f32,
        a: f32,
    },
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ColorScheme {
    #[default]
    Light,
    Dark,
}

/// Effective light or dark appearance of the enclosing native host.
pub static COLOR_SCHEME: reactive_core::ContextKey<ColorScheme> = reactive_core::ContextKey::new();

/// Black has at least as much contrast as white above this sRGB luminance.
#[cfg(any(target_os = "macos", target_os = "ios", target_os = "android"))]
pub(crate) fn prefers_black_foreground(r: f32, g: f32, b: f32) -> bool {
    relative_luminance(r, g, b) >= 0.17913
}

pub(super) fn relative_luminance(r: f32, g: f32, b: f32) -> f32 {
    fn linear(c: f32) -> f32 {
        let c = c.clamp(0.0, 1.0);
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }

    0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
}

impl Color {
    pub const fn rgba(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self::Rgba { r, g, b, a }
    }

    /// Explicit sRGB channels, as 8-bit values.
    pub fn rgba8(self) -> Option<[u8; 4]> {
        match self {
            Self::Rgba { r, g, b, a } => {
                Some([r, g, b, a].map(|value| (value.clamp(0.0, 1.0) * 255.0).round() as u8))
            }
            _ => None,
        }
    }
}
