use gpui::*;
use rclash_core::config::{CustomThemePreferences, Preferences, ThemeMode};
use rclash_core::models::EndpointHealth;
use rclash_core::theme::{readable, NetworkSemanticColors, PaletteSpec, RgbColor};

fn to_hsla(c: RgbColor) -> Hsla {
    rgb(c.to_hex_u32()).into()
}

fn hsla_to_rgb(c: Hsla) -> RgbColor {
    let rgb = c.to_rgb();
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    RgbColor::new(byte(rgb.r), byte(rgb.g), byte(rgb.b))
}

pub use mark_ui::tooltip::TooltipColors;

#[derive(Debug, Clone, Hash)]
pub struct ThemeColors {
    pub id: &'static str,
    pub name: &'static str,
    pub is_dark: bool,
    pub bg: Hsla,
    pub surface: Hsla,
    pub border: Hsla,
    pub text_primary: Hsla,
    pub text_muted: Hsla,
    pub accent: Hsla,
    pub code_bg: Hsla,
    pub delay_fast: Hsla,
    pub delay_medium: Hsla,
    pub delay_slow: Hsla,
    pub delay_timeout: Hsla,
    pub route_direct: Hsla,
    pub route_proxy: Hsla,
    pub route_reject: Hsla,
    pub health_connected: Hsla,
    pub health_reconnecting: Hsla,
    pub health_error: Hsla,
    pub chart_upload: Hsla,
    pub chart_download: Hsla,
}

impl ThemeColors {
    pub fn from_spec(spec: PaletteSpec) -> Self {
        let sem: NetworkSemanticColors = spec.network_colors();
        Self {
            id: spec.id,
            name: spec.name,
            is_dark: spec.is_dark,
            bg: to_hsla(spec.bg),
            surface: to_hsla(spec.surface),
            border: to_hsla(spec.border),
            text_primary: to_hsla(spec.text_primary),
            text_muted: to_hsla(spec.text_muted),
            accent: to_hsla(spec.accent),
            code_bg: to_hsla(spec.code_bg),
            delay_fast: to_hsla(sem.delay_fast),
            delay_medium: to_hsla(sem.delay_medium),
            delay_slow: to_hsla(sem.delay_slow),
            delay_timeout: to_hsla(sem.delay_timeout),
            route_direct: to_hsla(sem.route_direct),
            route_proxy: to_hsla(sem.route_proxy),
            route_reject: to_hsla(sem.route_reject),
            health_connected: to_hsla(sem.health_connected),
            health_reconnecting: to_hsla(sem.health_reconnecting),
            health_error: to_hsla(sem.health_error),
            chart_upload: to_hsla(sem.chart_upload),
            chart_download: to_hsla(sem.chart_download),
        }
    }

    pub fn resolve(palette_id: &str, is_dark: bool, custom: &CustomThemePreferences) -> Self {
        let spec = PaletteSpec::resolve_with_custom(palette_id, is_dark, custom);
        Self::from_spec(spec)
    }

    pub fn from_preferences(prefs: &Preferences, system_dark: bool) -> Self {
        let is_dark = match prefs.theme_mode {
            ThemeMode::System => system_dark,
            ThemeMode::Light => false,
            ThemeMode::Dark => true,
        };
        Self::resolve(&prefs.palette, is_dark, &prefs.custom_theme)
    }

    pub fn lighten(color: Hsla, amount: f32) -> Hsla {
        Hsla {
            l: (color.l + amount).clamp(0.0, 1.0),
            ..color
        }
    }

    pub fn canvas_bg(&self) -> Hsla {
        self.bg
    }

    /// Use the final opaque backgrounds, including hover and selection tints.
    pub fn readable_on<const N: usize>(fg: Hsla, backgrounds: [Hsla; N]) -> Hsla {
        to_hsla(readable(
            hsla_to_rgb(fg),
            &backgrounds.map(hsla_to_rgb),
            4.5,
        ))
    }

    pub fn sidebar_bg(&self) -> Hsla {
        if self.id == "default" || self.id == "moss-sage" {
            if self.is_dark {
                rgb(0x161615).into()
            } else {
                rgb(0xEFECE5).into()
            }
        } else {
            self.bg
        }
    }

    pub fn reading_surface(&self) -> Hsla {
        self.canvas_bg()
    }

    pub fn selection_text(&self) -> Hsla {
        if self.id == "solarized" {
            if self.is_dark {
                rgb(0xeee8d5).into()
            } else {
                rgb(0x073642).into()
            }
        } else {
            let bg = hsla_to_rgb(self.control_selection_bg());
            to_hsla(readable(hsla_to_rgb(self.accent), &[bg], 4.5))
        }
    }

    pub fn on_accent_text(&self) -> Hsla {
        let lum = hsla_to_rgb(self.accent).relative_luminance();
        if lum > 0.32 {
            rgb(0x1B1B1A).into()
        } else {
            rgb(0xFAF9F6).into()
        }
    }

    pub fn segmented_thumb_text(&self) -> Hsla {
        self.text_primary
    }

    pub fn segmented_inactive_text(&self) -> Hsla {
        self.text_muted
    }

    pub fn destructive_text(&self) -> Hsla {
        if self.is_dark {
            rgb(0xff8a80).into()
        } else {
            rgb(0xb42318).into()
        }
    }

    pub fn tooltip_colors(&self) -> TooltipColors {
        let base_bg = if self.is_dark {
            Self::lighten(self.surface, 0.05)
        } else {
            self.surface
        };
        let bg_rgb = hsla_to_rgb(base_bg);
        let text = to_hsla(readable(hsla_to_rgb(self.text_muted), &[bg_rgb], 4.5));
        let subtitle =
            to_hsla(readable(hsla_to_rgb(self.text_muted), &[bg_rgb], 3.5)).opacity(0.82);
        TooltipColors {
            bg: base_bg.opacity(0.96),
            border: self.border,
            text,
            subtitle,
        }
    }

    pub fn card_bg(&self) -> Hsla {
        self.surface
    }

    pub fn card_border(&self) -> Hsla {
        self.border
    }

    pub fn hairline(&self) -> Hsla {
        self.border.opacity(if self.is_dark { 0.85 } else { 0.75 })
    }

    pub fn control_bg(&self) -> Hsla {
        self.text_primary
            .opacity(if self.is_dark { 0.075 } else { 0.055 })
    }

    pub fn control_hover_bg(&self) -> Hsla {
        self.text_primary
            .opacity(if self.is_dark { 0.13 } else { 0.095 })
    }

    pub fn hover_bg(&self) -> Hsla {
        self.text_primary
            .opacity(if self.is_dark { 0.055 } else { 0.04 })
    }

    pub fn sidebar_hover_bg(&self) -> Hsla {
        self.text_primary
            .opacity(if self.is_dark { 0.04 } else { 0.028 })
    }

    pub fn sidebar_selection_bg(&self) -> Hsla {
        let weight = if self.is_dark { 0.24 } else { 0.19 };
        self.surface.blend(self.accent.opacity(weight))
    }

    pub fn text_subtle(&self) -> Hsla {
        self.text_muted
            .opacity(if self.is_dark { 0.80 } else { 0.78 })
    }

    pub fn card_shadow(&self) -> Vec<BoxShadow> {
        let color = if self.is_dark {
            rgba(0x00000033)
        } else {
            rgba(0x1C19140B)
        };
        let blur = if self.is_dark { 3.0 } else { 2.5 };
        vec![BoxShadow {
            color: color.into(),
            offset: point(px(0.), px(1.)),
            blur_radius: px(blur),
            spread_radius: px(0.),
            inset: false,
        }]
    }

    pub fn thumb_shadow(&self) -> Vec<BoxShadow> {
        if self.is_dark {
            vec![BoxShadow {
                color: rgba(0x0000004D).into(),
                offset: point(px(0.), px(1.)),
                blur_radius: px(3.),
                spread_radius: px(0.),
                inset: false,
            }]
        } else {
            vec![
                BoxShadow {
                    color: rgba(0x1C191418).into(),
                    offset: point(px(0.), px(1.)),
                    blur_radius: px(2.5),
                    spread_radius: px(0.),
                    inset: false,
                },
                BoxShadow {
                    color: rgba(0x1C19140F).into(),
                    offset: point(px(0.), px(0.5)),
                    blur_radius: px(1.),
                    spread_radius: px(0.),
                    inset: false,
                },
            ]
        }
    }

    pub fn thumb_border(&self) -> Hsla {
        if self.is_dark {
            self.text_primary.opacity(0.08)
        } else {
            self.border.opacity(0.55)
        }
    }

    pub fn control_selection_bg(&self) -> Hsla {
        let weight = if self.is_dark { 0.20 } else { 0.13 };
        let tint = self.accent.to_rgb();
        let base = self.surface.to_rgb();
        let mut weighted = base;
        weighted.r += (tint.r - base.r) * weight;
        weighted.g += (tint.g - base.g) * weight;
        weighted.b += (tint.b - base.b) * weight;
        weighted.a = 1.0;
        weighted.into()
    }

    pub fn segmented_track_bg(&self) -> Hsla {
        self.control_bg()
    }

    pub fn segmented_thumb_bg(&self) -> Hsla {
        if self.is_dark {
            Self::lighten(self.surface, 0.07)
        } else {
            self.surface
        }
    }

    pub fn delay_color(&self, delay: Option<u32>) -> Hsla {
        match delay {
            Some(ms) if ms > 0 && ms < 150 => self.delay_fast,
            Some(ms) if ms >= 150 && ms <= 400 => self.delay_medium,
            Some(ms) if ms > 400 => self.delay_slow,
            _ => self.delay_timeout,
        }
    }

    pub fn health_dot_color(&self, health: &EndpointHealth) -> Hsla {
        match health {
            EndpointHealth::Connected => self.health_connected,
            EndpointHealth::Reconnecting | EndpointHealth::RequiresSecret => {
                self.health_reconnecting
            }
            EndpointHealth::Disconnected => self.text_muted,
            EndpointHealth::Error(_) => self.health_error,
        }
    }
}

pub fn init_components(cx: &mut App) {
    if !cx.has_global::<gpui_component::Theme>() {
        gpui_component::init(cx);
        gpui_component::Theme::set_scrollbar_mode(gpui_component::scroll::ScrollbarMode::Hover, cx);
    }
}

pub fn sync_component_theme(theme: &ThemeColors, zoom: f32, window: &mut Window, cx: &mut App) {
    use gpui_component::{scroll::ScrollbarMode, Theme, ThemeMode as CompThemeMode};
    let mode = if theme.is_dark {
        CompThemeMode::Dark
    } else {
        CompThemeMode::Light
    };
    if Theme::global(cx).mode != mode {
        Theme::change(mode, None, cx);
    }
    let mut colors = Theme::global(cx).colors;
    colors.background = theme.surface;
    colors.foreground = theme.text_primary;
    colors.muted_foreground = theme.text_muted;
    colors.muted = theme.hover_bg();
    colors.accent = theme.control_selection_bg();
    colors.accent_foreground = theme.text_primary;
    colors.primary = theme.accent;
    colors.border = theme.border;
    colors.input = theme.border;
    colors.popover = theme.surface;
    colors.popover_foreground = theme.text_primary;
    colors.caret = theme.text_primary.opacity(0.85);
    colors.scrollbar = gpui::transparent_black();
    colors.scrollbar_thumb = theme.text_muted.opacity(0.45);
    colors.scrollbar_thumb_hover = theme.text_muted.opacity(0.75);

    // GPUI resolves the default mono family to an installed fallback. Reapplying
    // a missing default on every render would refresh all windows indefinitely.
    #[cfg(target_os = "macos")]
    let mono_font: SharedString = crate::platform::DEFAULT_MONO_FONT.into();
    #[cfg(not(target_os = "macos"))]
    let mono_font = Theme::global(cx).mono_font_family.clone();
    let rem_size = px(crate::tokens::BASE_REM_SIZE * zoom);
    if colors != Theme::global(cx).colors
        || Theme::global(cx).scrollbar_mode != ScrollbarMode::Hover
        || Theme::global(cx).font_size != rem_size
        || Theme::global(cx).mono_font_family != mono_font
    {
        Theme::update(cx, |native| {
            native.colors = colors;
            native.scrollbar_mode = ScrollbarMode::Hover;
            native.font_size = rem_size;
            native.mono_font_family = mono_font;
        });
    }
    window.set_rem_size(rem_size);
}

impl mark_ui::Theme for ThemeColors {
    fn hover_bg(&self) -> Hsla {
        self.hover_bg()
    }
    fn accent(&self) -> gpui::Hsla {
        self.accent
    }
    fn card_bg(&self) -> gpui::Hsla {
        self.card_bg()
    }
    fn card_border(&self) -> gpui::Hsla {
        self.card_border()
    }
    fn card_shadow(&self) -> Vec<gpui::BoxShadow> {
        self.card_shadow()
    }
    fn control_bg(&self) -> gpui::Hsla {
        self.control_bg()
    }
    fn control_hover_bg(&self) -> gpui::Hsla {
        self.control_hover_bg()
    }
    fn danger(&self) -> gpui::Hsla {
        self.route_reject
    }
    fn destructive_text(&self) -> gpui::Hsla {
        self.destructive_text()
    }
    fn hairline(&self) -> gpui::Hsla {
        self.hairline()
    }
    fn on_accent_text(&self) -> gpui::Hsla {
        self.on_accent_text()
    }
    fn segmented_inactive_text(&self) -> gpui::Hsla {
        self.segmented_inactive_text()
    }
    fn segmented_thumb_bg(&self) -> gpui::Hsla {
        self.segmented_thumb_bg()
    }
    fn segmented_thumb_text(&self) -> gpui::Hsla {
        self.segmented_thumb_text()
    }
    fn text_muted(&self) -> gpui::Hsla {
        self.text_muted
    }
    fn text_primary(&self) -> gpui::Hsla {
        self.text_primary
    }
    fn thumb_border(&self) -> gpui::Hsla {
        self.thumb_border()
    }
    fn thumb_shadow(&self) -> Vec<gpui::BoxShadow> {
        self.thumb_shadow()
    }
}
