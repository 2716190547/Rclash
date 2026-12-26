use crate::{
    icons,
    shell::{tk, Page},
    ui::{
        button, card, color, icon_button, label, mono_label, motion, press_feel, segmented,
        setting_group, setting_row, switch, text_action_base, ButtonKind, Palette,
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
use rune_kit_core::{ColorPicker, Hsv, Kit, PaletteSeed};
use std::cell::Cell;

type Fields = [TextEdit; 6];
pub(crate) struct ThemeDrafts {
    pub(crate) fields: [Fields; 2],
    pub(crate) selected: Cell<Option<(bool, usize)>>,
}

impl ThemeDrafts {
    pub(crate) fn new(theme: &CustomThemePreferences) -> Self {
        Self {
            fields: [Self::fields(&theme.light), Self::fields(&theme.dark)],
            selected: Cell::new(None),
        }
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
            self.fields[dark as usize].each_ref().map(|v| {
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
    fn set_theme_draft_color(&mut self, dark: bool, index: usize, hsv: Hsv) {
        self.theme_drafts.fields[dark as usize][index] = TextEdit::new(hsv.hex());
    }

    fn select_theme_color(&mut self, dark: bool, index: usize) {
        self.theme_drafts.selected.set(Some((dark, index)));
    }

    fn apply_theme(&mut self, dark: bool, value: CustomThemePalette) {
        let mut prefs = self.preferences.clone();
        let theme = &mut prefs.custom_theme;
        if dark {
            theme.dark = value
        } else {
            theme.light = value
        }
        self.commit_settings(prefs);
        self.theme_drafts.fields[dark as usize] =
            ThemeDrafts::fields(self.preferences.custom_theme.variant(dark));
    }
}

impl Page<'_> {
    pub(super) fn appearance(&self, width: f32) -> El {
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
                s.change_appearance(|prefs| prefs.theme_mode = mode);
            },
        )
        .w(tk::SETTINGS_THEME_W)
        .max_w_full()
        .shrink();
        let themes = if width < tk::NARROW_PAGE_W {
            themes.w_full()
        } else {
            themes
        };
        let motion = switch::<Client>(
            "settings-reduce-motion",
            prefs.reduce_motion,
            t.settings_reduce_motion,
            p,
            |s| {
                s.change_appearance(|prefs| prefs.reduce_motion = !prefs.reduce_motion);
            },
        );
        let language = self.picker(
            "settings-language",
            t.settings_language,
            prefs.effective_locale(),
            SupportedLocale::ALL.map(|v| (v, v.native_name())),
            |s, locale| {
                s.change_appearance(|prefs| prefs.locale = Some(locale));
            },
        );
        setting_group(
            vec![
                setting_row(t.settings_theme_mode, "", themes, p),
                setting_row(t.settings_ui_zoom, "", self.zoom_control(), p),
                #[cfg(all(debug_assertions, rclash_desktop))]
                self.size_preview_row(width),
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

    #[cfg(all(debug_assertions, rclash_desktop))]
    fn size_preview_row(&self, width: f32) -> El {
        use tk::SizePreview;
        let p = self.palette;
        let (title, auto, desktop) = match self.client.preferences.effective_locale() {
            SupportedLocale::ZhCn => ("界面模拟", "自动", "桌面"),
            SupportedLocale::En => ("UI preview", "Auto", "Desktop"),
            SupportedLocale::Ja => ("表示プレビュー", "自動", "デスクトップ"),
            SupportedLocale::Ko => ("화면 미리보기", "자동", "데스크톱"),
            SupportedLocale::De => ("UI-Vorschau", "Auto", "Desktop"),
            SupportedLocale::Es => ("Vista previa", "Auto", "Escritorio"),
            SupportedLocale::Fr => ("Aperçu", "Auto", "Bureau"),
            SupportedLocale::Id => ("Pratinjau UI", "Otomatis", "Desktop"),
            SupportedLocale::It => ("Anteprima", "Auto", "Desktop"),
            SupportedLocale::Pt => ("Prévia da interface", "Auto", "Desktop"),
            SupportedLocale::Ru => ("Предпросмотр", "Авто", "ПК"),
            SupportedLocale::Vi => ("Xem trước giao diện", "Tự động", "Máy tính"),
        };
        let choices = [
            ("preview-auto", SizePreview::Auto, auto),
            ("preview-desktop", SizePreview::Desktop, desktop),
            ("preview-ios", SizePreview::Ios, "iOS"),
            ("preview-android", SizePreview::Android, "Android"),
        ];
        let selected = self.client.size_preview;
        let select = |s: &mut Client, mode| s.size_preview = mode;
        let control = if width < tk::PREVIEW_CONTROL_W {
            self.picker(
                "settings-size-preview",
                title,
                selected,
                choices.map(|(_, mode, name)| (mode, name)),
                select,
            )
        } else {
            segmented("settings-size-preview", selected, choices, true, p, select)
                .w(tk::PREVIEW_CONTROL_W)
                .max_w_full()
                .shrink()
        };
        let (active, unit) = match selected {
            SizePreview::Android => ("Android", "dp"),
            _ if p.sizes.mobile => ("iOS", "pt"),
            _ => (desktop, "px"),
        };
        setting_row(
            title,
            format!("{active} · {} {unit}", p.sizes.control_h),
            control,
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
                p.sizes.control_h - 2. * tk::TRACK_INSET,
                p.sizes.text_label,
                color(p.text_primary),
                p,
            );
            if next == pct {
                btn.disabled(true).opacity(0.4)
            } else {
                btn.on_press(move |s: &mut Client| {
                    s.change_appearance(|prefs| prefs.ui_zoom = next as f32 / 100.);
                })
            }
        };
        row()
            .items_center()
            .h(p.sizes.control_h)
            .padding(tk::TRACK_INSET)
            .radius(p.sizes.radius)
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
                        p.sizes.text_body,
                        600.,
                        color(p.text_primary),
                    ))
                    .on_press(|s: &mut Client| {
                        s.change_appearance(|prefs| prefs.ui_zoom = 1.);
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
                p.sizes.text_body,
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
                .radius(p.sizes.radius_card)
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
                        .child(label("Aa", p.sizes.text_section, 700., ink))
                        .child(swatches),
                )
                .child(label(name, p.sizes.text_body, 500., ink).truncate_fade()),
        )
        .on_press(move |s: &mut Client| {
            if s.preferences.palette != id {
                s.change_appearance(|prefs| prefs.palette = id.into());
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
        let field_specs = [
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
        ];
        let fields = field_specs
            .iter()
            .copied()
            .enumerate()
            .map(|(i, (key, title, fallback))| {
                let edit = &drafts.fields[dark as usize][i];
                let rgb = RgbColor::from_hex_str(&edit.text);
                let invalid = !edit.text.trim().is_empty() && rgb.is_none();
                let ink = if invalid {
                    p.destructive_text()
                } else {
                    color(p.text_muted)
                };
                let input = self
                    .input(edit, key, title)
                    .placeholder(
                        format!("#{:06X}", fallback.to_hex_u32()),
                        color(p.text_muted),
                    )
                    .on_edit(move |s: &mut Client| &mut s.theme_drafts.fields[dark as usize][i]);
                let input = self.validated_input(input, !invalid);
                let selected = drafts.selected.get() == Some((dark, i));
                let swatch = press_feel(
                    el().key(format!("palette-swatch-{i}"))
                        .role("button")
                        .label(format!("{title} color picker"))
                        .focusable(true)
                        .size(16., 16.)
                        .radius(4.)
                        .fill(color(rgb.unwrap_or(fallback)))
                        .border(
                            2.,
                            if selected {
                                color(p.accent)
                            } else {
                                p.hairline()
                            },
                        ),
                )
                .on_press(move |s: &mut Client| s.select_theme_color(dark, i));
                let mut heading = row().items_center().gap(tk::TITLE_GAP).child(swatch).child(
                    label(title, p.sizes.text_body, 500., ink)
                        .shrink()
                        .truncate_fade(),
                );
                if invalid {
                    heading = heading.child(mono_label("#RRGGBB", p.sizes.text_small, 500., ink));
                }
                col()
                    .min_w(0.)
                    .gap(tk::GAP_INLINE)
                    .child(heading)
                    .child(input.w_full())
            });
        let value = drafts.parsed(dark);
        let changed = value
            .as_ref()
            .is_some_and(|v| v != self.client.preferences.custom_theme.variant(dark));
        let save = self.settings_save("settings-custom-save", changed, move |s| {
            if let Some(value) = s.theme_drafts.parsed(dark) {
                s.apply_theme(dark, value);
            }
        });
        let actions = row()
            .max_w_full()
            .flex_wrap()
            .items_center()
            .gap(tk::GAP_COMPACT)
            .child(button::<Client>(
                "settings-custom-reset",
                Some(&icons::ROTATE_CCW),
                t.settings_custom_reset,
                p.sizes.control_h,
                ButtonKind::Secondary,
                p,
                move |s| s.apply_theme(dark, CustomThemePalette::default()),
            ))
            .child(save);
        let picker = drafts.selected.get().and_then(|(selected_dark, index)| {
            if selected_dark != dark || index >= field_specs.len() {
                return None;
            }
            let edit = &drafts.fields[dark as usize][index];
            let hsv = Hsv::from_hex(edit.text.trim())
                .unwrap_or_else(|| Hsv::from_hex(defaults_for_picker(index)).unwrap());
            let picker_edit = TextEdit::new(hsv.hex());
            let title = field_specs[index].1;
            let kit = Kit::from_palette(PaletteSeed {
                bg: color(p.bg),
                fg: color(p.text_primary),
                accent: color(p.accent),
            });
            let picker_width = (width - tk::GAP_CARD * 2.).clamp(180., 280.);
            Some(
                card(p)
                    .key("settings-color-picker")
                    .transition(crate::ui::content_fade_transition())
                    .transition_motion(motion::content_enter(), rune::Curve::Instant)
                    .w(picker_width + tk::GAP_COMPACT * 2.)
                    .padding(tk::GAP_COMPACT)
                    .child(
                        ColorPicker::new(hsv)
                            .label(title)
                            .size(picker_width, if width < 400. { 108. } else { 128. })
                            .hex_field(&picker_edit, move |s: &mut Client| {
                                &mut s.theme_drafts.fields[dark as usize][index]
                            })
                            .on_change(move |s: &mut Client, hsv, _tx| {
                                s.set_theme_draft_color(dark, index, hsv);
                            })
                            .on_commit(move |s: &mut Client, hsv, _tx| {
                                s.set_theme_draft_color(dark, index, hsv);
                            })
                            .build(&kit),
                    ),
            )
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
                            p.sizes.text_label,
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
            .children(picker)
    }
}

fn defaults_for_picker(index: usize) -> &'static str {
    [
        "#171716", "#222220", "#454541", "#F4F1EA", "#AAA69D", "#7AA2F7",
    ][index]
}
