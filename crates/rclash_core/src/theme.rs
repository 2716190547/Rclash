use crate::config::{CustomThemePreferences, CUSTOM_PALETTE_ID};
use std::sync::LazyLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RgbColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl RgbColor {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    pub const fn from_hex(hex: u32) -> Self {
        Self {
            r: ((hex >> 16) & 0xff) as u8,
            g: ((hex >> 8) & 0xff) as u8,
            b: (hex & 0xff) as u8,
        }
    }

    pub fn from_hex_str(s: &str) -> Option<Self> {
        let hex_digits = s.trim().strip_prefix('#').unwrap_or(s.trim());
        if hex_digits.len() != 6 || !hex_digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let hex = u32::from_str_radix(hex_digits, 16).ok()?;
        Some(Self::from_hex(hex))
    }

    pub fn to_hex_u32(self) -> u32 {
        ((self.r as u32) << 16) | ((self.g as u32) << 8) | (self.b as u32)
    }

    /// WCAG 2.1 relative luminance in `[0.0, 1.0]`.
    pub fn relative_luminance(self) -> f64 {
        // Each sRGB channel has just 256 inputs, shared across all palettes and frames.
        static LINEAR: LazyLock<[f64; 256]> = LazyLock::new(|| {
            std::array::from_fn(|channel| {
                let c = channel as f64 / 255.0;
                if c <= 0.04045 {
                    c / 12.92
                } else {
                    ((c + 0.055) / 1.055).powf(2.4)
                }
            })
        });
        let linear = &*LINEAR;
        0.2126 * linear[self.r as usize]
            + 0.7152 * linear[self.g as usize]
            + 0.0722 * linear[self.b as usize]
    }

    pub fn contrast_ratio(self, other: Self) -> f64 {
        let l1 = self.relative_luminance();
        let l2 = other.relative_luminance();
        let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
        (hi + 0.05) / (lo + 0.05)
    }

    /// Alpha-composites `fg` (`self`) over `bg` (`other`) with `alpha` in `[0.0, 1.0]`.
    pub fn over(self, bg: Self, alpha: f32) -> Self {
        let a = alpha.clamp(0.0, 1.0);
        let inv = 1.0 - a;
        Self {
            r: (self.r as f32 * a + bg.r as f32 * inv).round() as u8,
            g: (self.g as f32 * a + bg.g as f32 * inv).round() as u8,
            b: (self.b as f32 * a + bg.b as f32 * inv).round() as u8,
        }
    }
}

/// Adjusts `fg` tone toward black or white until `contrast_ratio >= min_contrast` against every background.
pub fn readable(fg: RgbColor, backgrounds: &[RgbColor], min_contrast: f64) -> RgbColor {
    let min_score = |c: RgbColor| -> f64 {
        backgrounds
            .iter()
            .map(|&bg| c.contrast_ratio(bg))
            .fold(f64::INFINITY, f64::min)
    };
    if min_score(fg) >= min_contrast {
        return fg;
    }
    let black = RgbColor::new(0, 0, 0);
    let white = RgbColor::new(255, 255, 255);
    let target = if min_score(black) >= min_score(white) {
        black
    } else {
        white
    };
    for step in 1..=20 {
        let candidate = target.over(fg, step as f32 / 20.0);
        if min_score(candidate) >= min_contrast {
            return candidate;
        }
    }
    target
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PaletteSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub is_dark: bool,
    pub bg: RgbColor,
    pub surface: RgbColor,
    pub border: RgbColor,
    pub text_primary: RgbColor,
    pub text_muted: RgbColor,
    pub accent: RgbColor,
    pub code_bg: RgbColor,
    pub preview_color: RgbColor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NetworkSemanticColors {
    pub delay_fast: RgbColor,
    pub delay_medium: RgbColor,
    pub delay_slow: RgbColor,
    pub delay_timeout: RgbColor,
    pub route_direct: RgbColor,
    pub route_proxy: RgbColor,
    pub route_reject: RgbColor,
    pub health_connected: RgbColor,
    pub health_reconnecting: RgbColor,
    pub health_error: RgbColor,
    pub chart_upload: RgbColor,
    pub chart_download: RgbColor,
}

impl PaletteSpec {
    pub const ALL_IDS: [&'static str; 9] = [
        "default",
        "moss-sage",
        "claude",
        "macos",
        "tokyo-night",
        "nord",
        "github",
        "solarized",
        "one-dark",
    ];

    pub fn card_bg(&self) -> RgbColor {
        self.surface
    }

    pub fn pill_bg(&self) -> RgbColor {
        self.text_primary
            .over(self.surface, if self.is_dark { 0.08 } else { 0.06 })
    }

    /// Computes WCAG >= 4.5:1 verified network semantic colors on `[surface, card_bg, pill_bg]`.
    pub fn network_colors(&self) -> NetworkSemanticColors {
        let backgrounds = [self.surface, self.card_bg(), self.pill_bg()];
        let delay_fast = readable(RgbColor::from_hex(0x2E8B57), &backgrounds, 4.5);
        let delay_medium = readable(RgbColor::from_hex(0xC6831E), &backgrounds, 4.5);
        let delay_slow = readable(RgbColor::from_hex(0xB8423E), &backgrounds, 4.5);
        let delay_timeout = readable(self.text_muted, &backgrounds, 4.5);
        let route_direct = readable(RgbColor::from_hex(0x2A7B76), &backgrounds, 4.5);
        let route_proxy = readable(self.accent, &backgrounds, 4.5);
        let chart_download = self.accent;
        let upload_base = if self.id == "claude" {
            if self.is_dark {
                0x6DA69C
            } else {
                0x4A7C74
            }
        } else if self.is_dark {
            0xD99366
        } else {
            0xC27646
        };
        let chart_upload = readable(RgbColor::from_hex(upload_base), &backgrounds, 3.0);
        NetworkSemanticColors {
            delay_fast,
            delay_medium,
            delay_slow,
            delay_timeout,
            route_direct,
            route_proxy,
            route_reject: delay_slow,
            health_connected: delay_fast,
            health_reconnecting: delay_medium,
            health_error: delay_slow,
            chart_upload,
            chart_download,
        }
    }

    pub fn resolve(palette_id: &str, is_dark: bool) -> Self {
        let raw = match palette_id {
            "moss-sage" => Self::moss_sage(is_dark),
            "claude" => Self::claude_warm(is_dark),
            "macos" => Self::macos(is_dark),
            "tokyo-night" => Self::tokyo_night(is_dark),
            "nord" => Self::nord(is_dark),
            "github" => Self::github(is_dark),
            "solarized" => Self::solarized(is_dark),
            "one-dark" => Self::one_dark(is_dark),
            _ => Self::default_palette(is_dark),
        };
        Self::ensure_wcag(raw)
    }

    pub fn resolve_with_custom(
        palette_id: &str,
        is_dark: bool,
        custom: &CustomThemePreferences,
    ) -> Self {
        if palette_id != CUSTOM_PALETTE_ID {
            return Self::resolve(palette_id, is_dark);
        }
        let mut raw = Self::default_palette(is_dark);
        raw.id = CUSTOM_PALETTE_ID;
        raw.name = "Custom";
        let ov = custom.variant(is_dark);
        if let Some(c) = ov.bg.as_deref().and_then(RgbColor::from_hex_str) {
            raw.bg = c;
        }
        if let Some(c) = ov.surface.as_deref().and_then(RgbColor::from_hex_str) {
            raw.surface = c;
        }
        if let Some(c) = ov.border.as_deref().and_then(RgbColor::from_hex_str) {
            raw.border = c;
        }
        if let Some(c) = ov.text_primary.as_deref().and_then(RgbColor::from_hex_str) {
            raw.text_primary = c;
        }
        if let Some(c) = ov.text_muted.as_deref().and_then(RgbColor::from_hex_str) {
            raw.text_muted = c;
        }
        if let Some(c) = ov.accent.as_deref().and_then(RgbColor::from_hex_str) {
            raw.accent = c;
            raw.preview_color = c;
        }
        Self::ensure_wcag(raw)
    }

    fn ensure_wcag(mut spec: Self) -> Self {
        let bgs = [spec.bg, spec.surface, spec.card_bg(), spec.pill_bg()];
        spec.text_primary = readable(spec.text_primary, &bgs, 4.5);
        spec.text_muted = readable(spec.text_muted, &bgs, 4.5);
        spec
    }

    fn default_palette(is_dark: bool) -> Self {
        if is_dark {
            Self {
                id: "default",
                name: "Warm Paper",
                is_dark: true,
                bg: RgbColor::from_hex(0x1B1B1A),
                surface: RgbColor::from_hex(0x232321),
                border: RgbColor::from_hex(0x31302D),
                text_primary: RgbColor::from_hex(0xF0EDE6),
                text_muted: RgbColor::from_hex(0xB8B5AC),
                accent: RgbColor::from_hex(0x729BD1),
                code_bg: RgbColor::from_hex(0x2A2926),
                preview_color: RgbColor::from_hex(0x3D6599),
            }
        } else {
            Self {
                id: "default",
                name: "Warm Paper",
                is_dark: false,
                bg: RgbColor::from_hex(0xF4F2ED),
                surface: RgbColor::from_hex(0xFAF9F6),
                border: RgbColor::from_hex(0xDFDCD3),
                text_primary: RgbColor::from_hex(0x232321),
                text_muted: RgbColor::from_hex(0x6D6A62),
                accent: RgbColor::from_hex(0x3D6599),
                code_bg: RgbColor::from_hex(0xEFECE5),
                preview_color: RgbColor::from_hex(0x3D6599),
            }
        }
    }

    fn moss_sage(is_dark: bool) -> Self {
        if is_dark {
            Self {
                id: "moss-sage",
                name: "Moss Sage",
                is_dark: true,
                bg: RgbColor::from_hex(0x1B1A18),
                surface: RgbColor::from_hex(0x242320),
                border: RgbColor::from_hex(0x32302D),
                text_primary: RgbColor::from_hex(0xEFECE5),
                text_muted: RgbColor::from_hex(0xB8B4AB),
                accent: RgbColor::from_hex(0x6C9B85),
                code_bg: RgbColor::from_hex(0x282623),
                preview_color: RgbColor::from_hex(0x36634E),
            }
        } else {
            Self {
                id: "moss-sage",
                name: "Moss Sage",
                is_dark: false,
                bg: RgbColor::from_hex(0xF3F1EC),
                surface: RgbColor::from_hex(0xFAF9F6),
                border: RgbColor::from_hex(0xDDD9CF),
                text_primary: RgbColor::from_hex(0x242320),
                text_muted: RgbColor::from_hex(0x5B5953),
                accent: RgbColor::from_hex(0x36634E),
                code_bg: RgbColor::from_hex(0xECE9E1),
                preview_color: RgbColor::from_hex(0x36634E),
            }
        }
    }

    fn claude_warm(is_dark: bool) -> Self {
        if is_dark {
            Self {
                id: "claude",
                name: "Claude Warm",
                is_dark: true,
                bg: RgbColor::from_hex(0x1A1917),
                surface: RgbColor::from_hex(0x24221F),
                border: RgbColor::from_hex(0x36332E),
                text_primary: RgbColor::from_hex(0xEAE7E1),
                text_muted: RgbColor::from_hex(0x9E978C),
                accent: RgbColor::from_hex(0xF59E0B),
                code_bg: RgbColor::from_hex(0x2C2925),
                preview_color: RgbColor::from_hex(0xD97706),
            }
        } else {
            Self {
                id: "claude",
                name: "Claude Warm",
                is_dark: false,
                bg: RgbColor::from_hex(0xFAF9F6),
                surface: RgbColor::from_hex(0xF3EFEA),
                border: RgbColor::from_hex(0xE6DFD5),
                text_primary: RgbColor::from_hex(0x2A2723),
                text_muted: RgbColor::from_hex(0x6C665C),
                accent: RgbColor::from_hex(0xD97706),
                code_bg: RgbColor::from_hex(0xF6F5EF),
                preview_color: RgbColor::from_hex(0xD97706),
            }
        }
    }

    fn macos(is_dark: bool) -> Self {
        if is_dark {
            Self {
                id: "macos",
                name: "macOS Vibrant",
                is_dark: true,
                bg: RgbColor::from_hex(0x1C1C1E),
                surface: RgbColor::from_hex(0x2C2C2E),
                border: RgbColor::from_hex(0x3A3A3C),
                text_primary: RgbColor::from_hex(0xF5F5F7),
                text_muted: RgbColor::from_hex(0x98989D),
                accent: RgbColor::from_hex(0x2997FF),
                code_bg: RgbColor::from_hex(0x252528),
                preview_color: RgbColor::from_hex(0x0071E3),
            }
        } else {
            Self {
                id: "macos",
                name: "macOS Vibrant",
                is_dark: false,
                bg: RgbColor::from_hex(0xEEEEEF),
                surface: RgbColor::from_hex(0xFFFFFF),
                border: RgbColor::from_hex(0xDCDCE0),
                text_primary: RgbColor::from_hex(0x1D1D1F),
                text_muted: RgbColor::from_hex(0x6E6E73),
                accent: RgbColor::from_hex(0x0071E3),
                code_bg: RgbColor::from_hex(0xF0F0F2),
                preview_color: RgbColor::from_hex(0x0071E3),
            }
        }
    }

    fn tokyo_night(is_dark: bool) -> Self {
        if is_dark {
            Self {
                id: "tokyo-night",
                name: "Tokyo Night",
                is_dark: true,
                bg: RgbColor::from_hex(0x1A1B26),
                surface: RgbColor::from_hex(0x1F2335),
                border: RgbColor::from_hex(0x292E42),
                text_primary: RgbColor::from_hex(0xC0CAF5),
                text_muted: RgbColor::from_hex(0x7AA2F7),
                accent: RgbColor::from_hex(0x7AA2F7),
                code_bg: RgbColor::from_hex(0x24283B),
                preview_color: RgbColor::from_hex(0x7AA2F7),
            }
        } else {
            Self {
                id: "tokyo-night",
                name: "Tokyo Night",
                is_dark: false,
                bg: RgbColor::from_hex(0xE1E2E7),
                surface: RgbColor::from_hex(0xD5D6DB),
                border: RgbColor::from_hex(0xB4B5B9),
                text_primary: RgbColor::from_hex(0x343B58),
                text_muted: RgbColor::from_hex(0x4C5477),
                accent: RgbColor::from_hex(0x3D59A1),
                code_bg: RgbColor::from_hex(0xE1E2E7),
                preview_color: RgbColor::from_hex(0x3D59A1),
            }
        }
    }

    fn nord(is_dark: bool) -> Self {
        if is_dark {
            Self {
                id: "nord",
                name: "Nord",
                is_dark: true,
                bg: RgbColor::from_hex(0x2E3440),
                surface: RgbColor::from_hex(0x3B4252),
                border: RgbColor::from_hex(0x434C5E),
                text_primary: RgbColor::from_hex(0xECEFF4),
                text_muted: RgbColor::from_hex(0xD8DEE9),
                accent: RgbColor::from_hex(0x88C0D0),
                code_bg: RgbColor::from_hex(0x3B4252),
                preview_color: RgbColor::from_hex(0x88C0D0),
            }
        } else {
            Self {
                id: "nord",
                name: "Nord",
                is_dark: false,
                bg: RgbColor::from_hex(0xECEFF4),
                surface: RgbColor::from_hex(0xE5E9F0),
                border: RgbColor::from_hex(0xD8DEE9),
                text_primary: RgbColor::from_hex(0x2E3440),
                text_muted: RgbColor::from_hex(0x4C566A),
                accent: RgbColor::from_hex(0x5E81AC),
                code_bg: RgbColor::from_hex(0xE5E9F0),
                preview_color: RgbColor::from_hex(0x5E81AC),
            }
        }
    }

    fn github(is_dark: bool) -> Self {
        if is_dark {
            Self {
                id: "github",
                name: "GitHub Light",
                is_dark: true,
                bg: RgbColor::from_hex(0x0D1117),
                surface: RgbColor::from_hex(0x161B22),
                border: RgbColor::from_hex(0x30363D),
                text_primary: RgbColor::from_hex(0xE6EDF3),
                text_muted: RgbColor::from_hex(0x8B949E),
                accent: RgbColor::from_hex(0x2F81F7),
                code_bg: RgbColor::from_hex(0x1F242C),
                preview_color: RgbColor::from_hex(0x0969DA),
            }
        } else {
            Self {
                id: "github",
                name: "GitHub Light",
                is_dark: false,
                bg: RgbColor::from_hex(0xF4F6F8),
                surface: RgbColor::from_hex(0xFFFFFF),
                border: RgbColor::from_hex(0xD0D7DE),
                text_primary: RgbColor::from_hex(0x1F2328),
                text_muted: RgbColor::from_hex(0x656D76),
                accent: RgbColor::from_hex(0x0969DA),
                code_bg: RgbColor::from_hex(0xF1F5F9),
                preview_color: RgbColor::from_hex(0x0969DA),
            }
        }
    }

    fn solarized(is_dark: bool) -> Self {
        if is_dark {
            Self {
                id: "solarized",
                name: "Solarized Light",
                is_dark: true,
                bg: RgbColor::from_hex(0x002B36),
                surface: RgbColor::from_hex(0x073642),
                border: RgbColor::from_hex(0x586E75),
                text_primary: RgbColor::from_hex(0x93A1A1),
                text_muted: RgbColor::from_hex(0x839496),
                accent: RgbColor::from_hex(0x2AA198),
                code_bg: RgbColor::from_hex(0x073642),
                preview_color: RgbColor::from_hex(0x268BD2),
            }
        } else {
            Self {
                id: "solarized",
                name: "Solarized Light",
                is_dark: false,
                bg: RgbColor::from_hex(0xFDF6E3),
                surface: RgbColor::from_hex(0xEEE8D5),
                border: RgbColor::from_hex(0x93A1A1),
                text_primary: RgbColor::from_hex(0x475B62),
                text_muted: RgbColor::from_hex(0x586E75),
                accent: RgbColor::from_hex(0x268BD2),
                code_bg: RgbColor::from_hex(0xEEE8D5),
                preview_color: RgbColor::from_hex(0x268BD2),
            }
        }
    }

    fn one_dark(is_dark: bool) -> Self {
        if is_dark {
            Self {
                id: "one-dark",
                name: "One Dark Pro",
                is_dark: true,
                bg: RgbColor::from_hex(0x21252B),
                surface: RgbColor::from_hex(0x282C34),
                border: RgbColor::from_hex(0x353B45),
                text_primary: RgbColor::from_hex(0xABB2BF),
                text_muted: RgbColor::from_hex(0x8E939D),
                accent: RgbColor::from_hex(0x61AFEF),
                code_bg: RgbColor::from_hex(0x1E2227),
                preview_color: RgbColor::from_hex(0x61AFEF),
            }
        } else {
            Self {
                id: "one-dark",
                name: "One Dark Pro",
                is_dark: false,
                bg: RgbColor::from_hex(0xFAFAFA),
                surface: RgbColor::from_hex(0xF0F0F0),
                border: RgbColor::from_hex(0xE0E0E0),
                text_primary: RgbColor::from_hex(0x383A42),
                text_muted: RgbColor::from_hex(0x5C5E66),
                accent: RgbColor::from_hex(0x4078F2),
                code_bg: RgbColor::from_hex(0xF4F4F4),
                preview_color: RgbColor::from_hex(0x4078F2),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn luminance_matches_the_srgb_curve_for_every_channel_value() {
        for value in 0..=u8::MAX {
            let c = f64::from(value) / 255.0;
            let expected = if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            };
            let gray = RgbColor::new(value, value, value);
            assert!((gray.relative_luminance() - expected).abs() < 1e-12);
        }
        assert_eq!(RgbColor::new(0, 255, 0).relative_luminance(), 0.7152);
    }

    #[test]
    fn all_builtin_palettes_meet_wcag_aa_4_5() {
        for id in PaletteSpec::ALL_IDS {
            for is_dark in [false, true] {
                let spec = PaletteSpec::resolve(id, is_dark);
                let card = spec.card_bg();
                let pill = spec.pill_bg();
                let bgs = [spec.bg, spec.surface, card, pill];

                for bg in bgs {
                    assert!(
                        spec.text_primary.contrast_ratio(bg) >= 4.5,
                        "text_primary failed WCAG on {id} (dark={is_dark})"
                    );
                    assert!(
                        spec.text_muted.contrast_ratio(bg) >= 4.5,
                        "text_muted failed WCAG on {id} (dark={is_dark})"
                    );
                }

                let sem = spec.network_colors();
                for fg in [
                    sem.delay_fast,
                    sem.delay_medium,
                    sem.delay_slow,
                    sem.delay_timeout,
                    sem.route_direct,
                    sem.route_proxy,
                    sem.route_reject,
                    sem.health_connected,
                    sem.health_reconnecting,
                    sem.health_error,
                ] {
                    for bg in [spec.surface, card, pill] {
                        assert!(
                            fg.contrast_ratio(bg) >= 4.5,
                            "semantic color failed WCAG on {id} (dark={is_dark})"
                        );
                    }
                }
            }
        }
    }
}
