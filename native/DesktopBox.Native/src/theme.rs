//! Material tokens only. No windows, timers, layout or background capture.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum MaterialStyle {
    Acrylic,
    Solid,
    LiquidGlass,
    /// A future material still falls back to the legacy acrylic preference.
    #[serde(other)]
    Unknown,
}

/// Cached wallpaper tone; never sampled from the screen on an idle timer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GlassTone {
    #[default]
    Dark,
    Light,
}

impl GlassTone {
    pub fn from_color(color: Color) -> Self {
        if color.luminance() > 0.18 {
            Self::Light
        } else {
            Self::Dark
        }
    }
}

impl MaterialStyle {
    pub fn is_translucent(self) -> bool {
        self != Self::Solid
    }

    pub fn config_value(self) -> &'static str {
        match self {
            Self::Acrylic | Self::Unknown => "acrylic",
            Self::Solid => "solid",
            Self::LiquidGlass => "liquidGlass",
        }
    }

    pub fn palette(self) -> Palette {
        let mut palette = Palette {
            body: Color::rgb8(39, 49, 61, if self.is_translucent() { 0.60 } else { 1.0 }),
            header: Color::white(56.0 / 255.0),
            border: Color::white(130.0 / 255.0),
            button_fill: Color::white(20.0 / 255.0),
            button_border: Color::white(36.0 / 255.0),
            button_ink: Color {
                r: 0.79,
                g: 0.79,
                b: 0.79,
                a: 1.0,
            },
            tab_fill: Color {
                r: 0.24,
                g: 0.70,
                b: 1.0,
                a: 0.25,
            },
            tab_strip: Color::white(26.0 / 255.0),
            selection_fill: Color::rgb8(96, 205, 255, 77.0 / 255.0),
            selection_border: Color::rgb8(139, 218, 255, 0.8),
            text_shadow: Color::white(0.0),
            primary_ink: Color {
                r: 0.97,
                g: 0.98,
                b: 1.0,
                a: 1.0,
            },
            secondary_ink: Color {
                r: 0.80,
                g: 0.86,
                b: 0.94,
                a: 0.92,
            },
            top_sheen: 0.0,
            rim_top: 0.0,
            rim_bottom: 0.0,
        };
        if self == Self::LiquidGlass {
            // A continuous neutral material, not a collection of caption tiles.
            // Background remains shared; glyph contours provide local contrast.
            palette.body = Color::rgb8(23, 30, 41, 0.28);
            palette.header = Color::rgb8(21, 28, 39, 0.24);
            palette.text_shadow = Color::rgb8(10, 17, 28, 0.24);
            palette.secondary_ink = Color::rgb8(223, 232, 244, 1.0);
            palette.border = Color::white(0.14);
            palette.button_fill = Color::white(0.055);
            palette.button_border = Color::white(0.12);
            palette.button_ink = Color::rgb8(238, 244, 252, 0.96);
            palette.tab_fill = Color::white(0.075);
            palette.tab_strip = Color::white(0.018);
            palette.selection_fill = Color::white(0.05);
            palette.selection_border = Color::white(0.28);
            palette.top_sheen = 0.045;
            palette.rim_top = 0.26;
            palette.rim_bottom = 0.10;
        }
        palette
    }

    pub fn palette_for_tone(self, tone: GlassTone) -> Palette {
        let mut palette = self.palette();
        if self == Self::LiquidGlass && tone == GlassTone::Light {
            palette.body = Color::white(0.20);
            palette.header = Color::white(0.18);
            palette.primary_ink = Color::rgb8(24, 33, 46, 1.0);
            palette.secondary_ink = Color::rgb8(30, 41, 57, 1.0);
            palette.text_shadow.a = 0.0;
            palette.border = Color::rgb8(36, 48, 64, 0.12);
            palette.button_fill = Color::rgb8(36, 48, 64, 0.025);
            palette.button_border = Color::rgb8(36, 48, 64, 0.075);
            palette.button_ink = palette.primary_ink;
            palette.tab_fill = Color::rgb8(36, 48, 64, 0.025);
            palette.tab_strip = Color::white(0.018);
            palette.selection_fill = Color::rgb8(36, 48, 64, 0.025);
            palette.selection_border = Color::rgb8(36, 48, 64, 0.16);
            palette.rim_top = 0.085;
            palette.rim_bottom = 0.14;
        }
        palette
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    pub fn luminance(self) -> f32 {
        fn linear(value: f32) -> f32 {
            if value <= 0.04045 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        }
        0.2126 * linear(self.r) + 0.7152 * linear(self.g) + 0.0722 * linear(self.b)
    }

    pub const fn rgb8(r: u8, g: u8, b: u8, a: f32) -> Self {
        Self {
            r: r as f32 / 255.0,
            g: g as f32 / 255.0,
            b: b as f32 / 255.0,
            a,
        }
    }

    pub const fn white(a: f32) -> Self {
        Self {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub body: Color,
    pub header: Color,
    pub border: Color,
    pub button_fill: Color,
    pub button_border: Color,
    pub button_ink: Color,
    pub tab_fill: Color,
    pub tab_strip: Color,
    pub selection_fill: Color,
    pub selection_border: Color,
    pub text_shadow: Color,
    pub primary_ink: Color,
    pub secondary_ink: Color,
    pub top_sheen: f32,
    pub rim_top: f32,
    pub rim_bottom: f32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_material_tokens_remain_unchanged() {
        let acrylic = MaterialStyle::Acrylic.palette();
        let solid = MaterialStyle::Solid.palette();
        assert_eq!(acrylic.body, Color::rgb8(39, 49, 61, 0.60));
        assert_eq!(solid.body, Color::rgb8(39, 49, 61, 1.0));
        assert_eq!(acrylic.header, Color::white(56.0 / 255.0));
        assert_eq!(acrylic.border, Color::white(130.0 / 255.0));
        assert_eq!(solid.button_fill, acrylic.button_fill);
        assert_eq!(
            acrylic.selection_fill,
            Color::rgb8(96, 205, 255, 77.0 / 255.0)
        );
        assert_eq!(acrylic.selection_border, Color::rgb8(139, 218, 255, 0.8));
        assert_eq!(acrylic.top_sheen, 0.0);
        assert_eq!(solid.top_sheen, 0.0);
        assert_eq!(acrylic.text_shadow.a, 0.0);
        assert_eq!(solid.text_shadow.a, 0.0);
        assert_eq!(
            acrylic.secondary_ink,
            Color {
                r: 0.80,
                g: 0.86,
                b: 0.94,
                a: 0.92
            }
        );
    }

    #[test]
    fn glass_is_continuous_and_uses_neutral_selection_tokens() {
        let glass = MaterialStyle::LiquidGlass.palette();
        assert!(glass.header.a < glass.body.a);
        assert!(glass.body.a <= 0.30 && glass.header.a <= 0.26);
        assert!(glass.body.a < MaterialStyle::Acrylic.palette().body.a);
        assert_eq!(glass.selection_fill.r, glass.selection_fill.g);
        assert_eq!(glass.selection_fill.g, glass.selection_fill.b);
        assert!(glass.selection_border.a <= 0.40);
        assert!(glass.text_shadow.a <= 0.28);
        assert!(glass.rim_top <= 0.28 && glass.top_sheen <= 0.05);
        assert!(glass.rim_bottom < glass.rim_top);
        assert!(MaterialStyle::LiquidGlass.is_translucent());
        assert!(!MaterialStyle::Solid.is_translucent());
    }

    #[test]
    fn glass_uses_direct_text_contrast_with_cached_light_and_dark_tones() {
        fn over(top: Color, bottom: Color) -> Color {
            Color {
                r: top.r * top.a + bottom.r * (1.0 - top.a),
                g: top.g * top.a + bottom.g * (1.0 - top.a),
                b: top.b * top.a + bottom.b * (1.0 - top.a),
                a: 1.0,
            }
        }
        for level in [0.0, 0.25, 0.46, 0.47, 0.65, 1.0] {
            let backdrop = Color {
                r: level,
                g: level,
                b: level,
                a: 1.0,
            };
            let tone = GlassTone::from_color(backdrop);
            let glass = MaterialStyle::LiquidGlass.palette_for_tone(tone);
            let body = over(glass.body, backdrop);
            let header = over(Color::white(glass.top_sheen), over(glass.header, backdrop));
            let tab = over(glass.tab_fill, over(glass.tab_strip, body));
            let selection = over(glass.selection_fill, body);
            for (ink, background) in [
                (glass.primary_ink, header),
                (glass.primary_ink, tab),
                (glass.primary_ink, selection),
                (glass.secondary_ink, body),
            ] {
                let (first, second) = (ink.luminance(), background.luminance());
                let contrast = (first.max(second) + 0.05) / (first.min(second) + 0.05);
                assert!(
                    contrast >= 4.5,
                    "contrast={contrast}, tone={tone:?}, level={level}"
                );
            }
        }
    }

    #[test]
    fn only_glass_changes_ink_with_cached_wallpaper_tone() {
        for material in [MaterialStyle::Acrylic, MaterialStyle::Solid] {
            assert_eq!(
                material.palette_for_tone(GlassTone::Light).primary_ink,
                material.palette().primary_ink
            );
            assert_eq!(
                material.palette_for_tone(GlassTone::Light).body,
                material.palette().body
            );
        }
        let light = MaterialStyle::LiquidGlass.palette_for_tone(GlassTone::Light);
        assert_eq!(light.text_shadow.a, 0.0);
        assert!(light.primary_ink.luminance() < 0.05);
    }
}
