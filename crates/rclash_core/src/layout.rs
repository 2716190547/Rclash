//! Application dimensions shared by the GPUI and Rune layouts.
pub const WINDOW_DEFAULT_SIZE: (f32, f32) = (1100., 800.);
pub const WINDOW_MIN_W: f32 = 400.0;
pub const WINDOW_MIN_H: f32 = 520.0;
pub const NARROW_PAGE_W: f32 = 480.0;
pub const NARROW_CONTENT_PAD: f32 = 16.0;
pub const NARROW_SECTION_GAP: f32 = 16.0;
pub const RULE_STACKED_ROW_H: f32 = 56.0;
pub const HOME_MODE_H: f32 = 32.0;
pub const PROXY_CARD_H: f32 = 56.0;
pub const BOTTOM_NAV_BREAKPOINT: f32 = 640.0;
pub const DESKTOP_BREAKPOINT: f32 = 840.0;
pub const QUICK_NODE_MIN_W: f32 = 204.0;
pub const HOME_RATE_LINE_H: f32 = 26.0;
pub const TRAFFIC_CHART_H: f32 = 176.0;

pub const NARROW_CARD_PX: f32 = 12.0;
pub const SIDEBAR_COLLAPSED_W_MACOS: f32 = 80.0;
pub const HOME_TITLE_SIZE: f32 = 18.0;
pub const HOME_IP_SIZE: f32 = 26.0;
pub const HOME_STAT_SIZE: f32 = 21.0;
pub const HOME_LINE_HEIGHT: f32 = 1.3;
pub const HOME_HERO_PAD_Y: f32 = 27.0;
pub const HOME_SERVICE_ROW_H: f32 = 38.0;
pub const HOME_MODE_W: f32 = 252.0;
pub const HOME_PROFILE_SIZE: f32 = 19.0;
pub const HOME_ACTION_INSET: f32 = 8.0;
pub const HOME_HERO_H: f32 = 80.0;
pub const HOME_MARK_W: f32 = 94.0;
pub const HOME_MARK_COMPACT_BELOW: f32 = 408.0;
pub const HOME_MARK_BODY_ALPHA: f32 = 0.15;
pub const HOME_MARK_TIPS_ALPHA: f32 = 0.36;
pub const HOME_ORBIT_SIZE: f32 = 232.0;
pub const HOME_ORBIT_OFFSET_X: f32 = 41.0;
pub const HOME_ORBIT_OFFSET_Y: f32 = 16.0;
pub const HOME_ORBIT_IDLE_ALPHA: f32 = 0.04;
pub const HOME_ORBIT_START_ALPHA: f32 = 0.10;
pub const HOME_ORBIT_RUNNING_ALPHA: f32 = 0.075;
pub const PROXIES_GROUP_COL_W: f32 = 240.0;
pub const PROXIES_SPLIT_BREAKPOINT: f32 = 820.0;
pub const PROXY_ROW_H: f32 = 36.0;
pub const HOME_HERO_INLINE_W: f32 = 774.0;
pub const HOME_CONTROLS_INLINE_W: f32 = 560.0;
pub const SERVICE_ICON_SIZE: f32 = 17.0;
pub const HOME_RAIL_W: f32 = 132.0;
pub const HOME_STATUS_W: f32 = 352.0;
pub const HOME_RATE_INK_MIX: f32 = 0.35;
pub const QUICK_NODE_H: f32 = 48.0;
pub const QUICK_NODE_ROWS: usize = 4;
pub const QUICK_NODE_DELAY_W: f32 = 58.0;
pub const TEXT_TRAFFIC_RATE: f32 = 22.0;
pub const TEXT_TRAFFIC_RATE_LONG: f32 = 18.0;
pub const TRAFFIC_TIME_AXIS_H: f32 = 26.0;
pub const TRAFFIC_TIME_TICK_W: f32 = 106.0;
pub const TRAFFIC_AXIS_W: f32 = 80.0;
pub const TRAFFIC_PAIR_W: f32 = 460.0;
pub const SETTINGS_THEME_W: f32 = 264.0;
pub const SETTINGS_LANGUAGE_W: f32 = 176.0;

pub const LOG_LEVEL_W: f32 = 64.0;
pub const CONNECTION_DRAWER_INLINE_W: f32 = 760.0;
pub const CONNECTION_DRAWER_MAX_W: f32 = 320.0;

pub fn connection_drawer_width(page_width: f32) -> f32 {
    (page_width * 0.34).clamp(260.0, CONNECTION_DRAWER_MAX_W)
}

// Compact navigation sits inside the system safe area.
pub const DOCK_HEIGHT: f32 = 56.;
pub const DOCK_MARGIN: f32 = 12.;
pub const DOCK_INSET: f32 = 5.;
pub const DOCK_ICON: f32 = 20.;
pub const DOCK_SHADOW_BLUR: f32 = 18.;

#[derive(Debug, PartialEq)]
pub struct DockLayout {
    pub left: f32,
    pub top: f32,
    pub width: f32,
}

impl DockLayout {
    pub const RESERVED: f32 = DOCK_HEIGHT + DOCK_MARGIN;

    /// Coordinates are relative to the window, including a possible landscape cutout.
    pub fn for_window(
        (w, h): (f32, f32),
        [top, right, bottom, left]: [f32; 4],
        keyboard: f32,
        header: f32,
    ) -> Option<Self> {
        let safe_width = w - left - right;
        let width = (safe_width - 2. * DOCK_MARGIN).min(NARROW_PAGE_W);
        if keyboard > bottom || h - top - bottom < header + 2. * DOCK_HEIGHT || width <= 0. {
            return None;
        }
        Some(Self {
            left: left + (safe_width - width) / 2.,
            top: h - bottom - Self::RESERVED,
            width,
        })
    }
}

#[cfg(test)]
mod dock_tests {
    use super::*;

    #[test]
    fn phone_and_landscape_respect_safe_edges() {
        let phone = DockLayout::for_window((416., 916.), [42., 0., 30., 0.], 0., 40.).unwrap();
        assert_eq!(phone.left, DOCK_MARGIN);
        assert_eq!(phone.width, 416. - 2. * DOCK_MARGIN);
        assert_eq!(phone.top + DOCK_HEIGHT + DOCK_MARGIN, 916. - 30.);
        let landscape = DockLayout::for_window((916., 416.), [0., 0., 20., 44.], 0., 40.).unwrap();
        assert_eq!(landscape.left * 2. + landscape.width, 916. + 44.);
        assert_eq!(landscape.width, NARROW_PAGE_W);
    }

    #[test]
    fn keyboard_and_short_windows_release_dock_space() {
        assert!(DockLayout::for_window((390., 800.), [0.; 4], 304., 40.).is_none());
        assert!(DockLayout::for_window((600., 130.), [0.; 4], 0., 40.).is_none());
    }
}
