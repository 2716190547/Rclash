use crate::{
    icons,
    shell::{tk, Page},
    ui::{
        button, card, color, icon_button, label, mono_label, motion, press_feel, segmented,
        setting_card, setting_row, switch, text_action_base, ButtonKind, Palette,
    },
    Client,
};
use rclash_core::{
    config::{
        normalize_hex_rgb, CustomThemePalette, CustomThemePreferences, SupportedLocale, ThemeMode,
        CUSTOM_PALETTE_ID,
    },
    theme::{PaletteSpec, RgbColor},
};
use rune::{col, el, row, El, TextEdit};

type Fields = [TextEdit; 6];
pub(crate) struct ThemeDrafts([Fields; 2]);

impl ThemeDrafts {
    pub(crate) fn new(theme: &CustomThemePreferences) -> Self {
        Self([Self::fields(&theme.light), Self::fields(&theme.dark)])
    }

    fn fields(theme: &CustomThemePalette) -> Fields {
        [
            &theme.bg,
            &theme.surface,
            &theme.border,
            &theme.text_primary,
            &theme.text_muted,
            &theme.accent,
        ]
        .map(|v| TextEdit::new(v.as_deref().unwrap_or_default()))
    }

    fn parsed(&self, dark: bool) -> Option<CustomThemePalette> {
        let [bg, surface, border, text_primary, text_muted, accent] =
            self.0[dark as usize].each_ref().map(|v| {
                let text = v.text.trim();
                if text.is_empty() {
                    Some(None)
                } else {
                    normalize_hex_rgb(text).map(Some)
                }
            });
        Some(CustomThemePalette {
            bg: bg?,
            surface: surface?,
            border: border?,
            text_primary: text_primary?,
            text_muted: text_muted?,
            accent: accent?,
        })
    }
}

impl Client {
    fn apply_theme(&mut self, dark: bool, value: CustomThemePalette) {
        self.theme_drafts.0[dark as usize] = ThemeDrafts::fields(&value);
        let theme = &mut self.preferences.custom_theme;
        if dark {
            theme.dark = value
        } else {
            theme.light = value
        }
        self.save_preferences();
    }
}

impl Page<'_> {
    pub(super) fn appearance(&self) -> El {
        let t = self.strings;
        let p = self.palette;
        let prefs = &self.client.preferences;
        let themes = segmented::<Client, ThemeMode>(
            "settings-theme-segments",
            prefs.theme_mode,
            [
                (
                    "settings-theme-system",
                    ThemeMode::System,
                    t.settings_theme_system,
                ),
                (
                    "settings-theme-light",
                    ThemeMode::Light,
                    t.settings_theme_light,
                ),
                (
                    "settings-theme-dark",
                    ThemeMode::Dark,
                    t.settings_theme_dark,
                ),
            ],
            true,
            p,
            |s, mode| {
                s.preferences.theme_mode = mode;
                s.save_preferences();
            },
        )
        .w(tk::SETTINGS_THEME_W)
        .shrink();
        let motion = switch::<Client>(
            "settings-reduce-motion",
            prefs.reduce_motion,
            t.settings_reduce_motion,
            p,
            |s| {
                s.preferences.reduce_motion = !s.preferences.reduce_motion;
                s.save_preferences();
            },
        );
        let language = self.picker(
            "settings-language",
            t.settings_language,
            prefs.effective_locale(),
            SupportedLocale::ALL.map(|v| (v, v.native_name())),
            |s, locale| {
                s.preferences.locale = Some(locale);
                s.save_preferences();
            },
        );
        setting_card(
            t.settings_appearance,
            vec![
                setting_row(t.settings_theme_mode, "", themes, p),
                setting_row(t.settings_ui_zoom, "", self.zoom_control(), p),
                setting_row(
                    t.settings_reduce_motion,
                    t.settings_reduce_motion_desc,
                    motion,
                    p,
                ),
                setting_row(t.settings_language, "", language, p),
            ],
            p,
        )
    }

    fn zoom_control(&self) -> El {
        let t = self.strings;
        let p = self.palette;
        let pct = (self.client.preferences.clamped_zoom() * 100.).round() as i32;
        let step = |key, icon, tip: &'static str, delta: i32| {
            let next = (pct + delta).clamp(80_i32, 150);
            let btn = icon_button(
                key,
                icon,
                tip,
                tk::CONTROL_H - 2. * tk::TRACK_INSET,
                tk::TEXT_LABEL,
                color(p.text_primary),
                p,
            );
            if next == pct {
                btn.disabled(true).opacity(0.4)
            } else {
                btn.on_press(move |s: &mut Client| {
                    s.preferences.ui_zoom = next as f32 / 100.;
                    s.save_preferences();
                })
            }
        };
        row()
            .items_center()
            .h(tk::CONTROL_H)
            .padding(tk::TRACK_INSET)
            .radius(tk::RADIUS)
            .fill(p.control_bg())
            .child(step(
                "settings-zoom-out",
                &icons::MINUS,
                t.settings_zoom_out_tip,
                -10,
            ))
            .child(
                text_action_base("settings-zoom-reset", t.settings_zoom_reset_tip, p)
                    .help(t.settings_zoom_reset_tip)
                    .h_full()
                    .min_w(58.)
                    .child(mono_label(
                        format!("{pct}%"),
                        tk::TEXT_BODY,
                        600.,
                        color(p.text_primary),
                    ))
                    .on_press(|s: &mut Client| {
                        s.preferences.ui_zoom = 1.;
                        s.save_preferences();
                    }),
            )
            .child(step(
                "settings-zoom-in",
                &icons::PLUS,
                t.settings_zoom_in_tip,
                10,
            ))
    }

    pub(super) fn palette_section(&self, width: f32) -> El {
        let t = self.strings;
        let p = self.palette;
        let columns = if width >= 920. {
            5
        } else if width >= 680. {
            4
        } else if width >= tk::NARROW_PAGE_W {
            3
        } else {
            2
        };
        let cards = PaletteSpec::ALL_IDS
            .into_iter()
            .chain([CUSTOM_PALETTE_ID])
            .map(|id| self.palette_card(id));
        let custom = p.id == CUSTOM_PALETTE_ID;
        let mut editor = col()
            .key("settings-custom-editor")
            .w_full()
            .animated_height_auto(custom, motion::REFLOW);
        if custom {
            editor = editor.child(self.custom_theme_editor(width));
        }
        col()
            .w_full()
            .gap(tk::TITLE_GAP)
            .child(label(
                t.settings_palette,
                tk::TEXT_BODY,
                600.,
                color(p.text_muted),
            ))
            .child(
                el().w_full()
                    .equal_columns(columns)
                    .gap(tk::GAP_COMPACT)
                    .children(cards),
            )
            .child(editor)
    }

    fn palette_card(&self, id: &'static str) -> El {
        let p = self.palette;
        let active = p.id == id;
        let name = self.strings.palette_name(id);
        let preview = Palette::from(PaletteSpec::resolve_with_custom(
            id,
            p.is_dark,
            &self.client.preferences.custom_theme,
        ));
        let ink = color(preview.text_primary);
        let mut swatches = row().items_center().gap(tk::GAP_INLINE).child(
            el().size(10., 10.)
                .radius(3.)
                .fill(color(preview.surface))
                .border(1., color(preview.border)),
        );
        if id == CUSTOM_PALETTE_ID {
            swatches = swatches.children(
                [preview.colors.chart_upload, preview.colors.chart_download]
                    .map(|v| el().size(8., 8.).radius(4.).fill(color(v))),
            );
        }
        swatches = swatches.child(el().size(22., 4.).radius(2.).fill(color(preview.accent)));
        press_feel(
            col()
                .key(format!("settings-palette-{id}"))
                .role("radio")
                .checked(active)
                .label(name)
                .focusable(true)
                .min_w(0.)
                .padding(tk::CONTROL_PX)
                .gap(10.)
                .radius(tk::RADIUS_CARD)
                .continuous_corners()
                .fill(color(preview.bg))
                .hover_brightness(if p.is_dark { 1.08 } else { 0.97 })
                .border(
                    2.,
                    if active {
                        color(p.accent)
                    } else {
                        p.hairline()
                    },
                )
                .focus_border(color(p.accent))
                .child(
                    row()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .child(label("Aa", tk::TEXT_SECTION, 700., ink))
                        .child(swatches),
                )
                .child(label(name, tk::TEXT_BODY, 500., ink).truncate_fade()),
        )
        .on_press(move |s: &mut Client| {
            if s.preferences.palette != id {
                s.preferences.palette = id.into();
                s.save_preferences();
            }
        })
    }

    fn custom_theme_editor(&self, width: f32) -> El {
        let p = self.palette;
        let t = self.strings;
        let dark = p.is_dark;
        let mode = if dark {
            t.settings_theme_dark
        } else {
            t.settings_theme_light
        };
        let drafts = &self.client.theme_drafts;
        let columns = if width >= 640. {
            3
        } else if width >= 400. {
            2
        } else {
            1
        };
        let defaults = PaletteSpec::resolve("default", dark);
        let fields = [
            ("palette-bg", t.settings_custom_bg, defaults.bg),
            (
                "palette-surface",
                t.settings_custom_surface,
                defaults.surface,
            ),
            ("palette-border", t.settings_custom_border, defaults.border),
            (
                "palette-text",
                t.settings_custom_text,
                defaults.text_primary,
            ),
            (
                "palette-muted",
                t.settings_custom_muted,
                defaults.text_muted,
            ),
            ("palette-accent", t.settings_custom_accent, defaults.accent),
        ]
        .into_iter()
        .enumerate()
        .map(|(i, (key, title, fallback))| {
            let edit = &drafts.0[dark as usize][i];
            let rgb = RgbColor::from_hex_str(&edit.text);
            let invalid = !edit.text.trim().is_empty() && rgb.is_none();
            let ink = if invalid {
                p.destructive_text()
            } else {
                color(p.text_muted)
            };
            let input = self
                .input(edit, key, title)
                .min_w(0.)
                .placeholder(
                    format!("#{:06X}", fallback.to_hex_u32()),
                    color(p.text_muted),
                )
                .on_edit(move |s: &mut Client| &mut s.theme_drafts.0[dark as usize][i]);
            let input = if invalid {
                input.border(1., ink).focus_border(ink)
            } else {
                input
            };
            let mut heading = row()
                .items_center()
                .gap(tk::TITLE_GAP)
                .child(
                    el().size(12., 12.)
                        .radius(4.)
                        .fill(color(rgb.unwrap_or(fallback)))
                        .border(1., p.hairline()),
                )
                .child(
                    label(title, tk::TEXT_BODY, 500., ink)
                        .shrink()
                        .truncate_fade(),
                );
            if invalid {
                heading = heading.child(mono_label("#RRGGBB", tk::TEXT_SMALL, 500., ink));
            }
            col()
                .min_w(0.)
                .gap(tk::GAP_INLINE)
                .child(heading)
                .child(input.w_full())
        });
        let valid = drafts.parsed(dark).is_some();
        let save = button::<Client>(
            "settings-custom-save",
            Some(&icons::CHECK),
            t.settings_save,
            tk::CONTROL_H,
            ButtonKind::Primary,
            p,
            move |s| {
                if let Some(value) = s.theme_drafts.parsed(dark) {
                    s.apply_theme(dark, value);
                }
            },
        );
        let actions = row()
            .items_center()
            .gap(tk::GAP_COMPACT)
            .child(button::<Client>(
                "settings-custom-reset",
                Some(&icons::ROTATE_CCW),
                t.settings_custom_reset,
                tk::CONTROL_H,
                ButtonKind::Secondary,
                p,
                move |s| s.apply_theme(dark, CustomThemePalette::default()),
            ))
            .child(if valid {
                save
            } else {
                save.disabled(true).opacity(0.45)
            });
        card(p)
            .padding(tk::GAP_CARD)
            .gap(tk::GAP_TOOLBAR)
            .child(
                row()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .flex_wrap()
                    .gap(tk::GAP_COMPACT)
                    .child(
                        label(
                            format!("{} · {mode}", t.settings_custom_theme),
                            tk::TEXT_LABEL,
                            600.,
                            color(p.text_primary),
                        )
                        .wrap(),
                    )
                    .child(actions),
            )
            .child(
                el().w_full()
                    .equal_columns(columns)
                    .gap(tk::GAP_COMPACT)
                    .children(fields),
            )
    }
}
