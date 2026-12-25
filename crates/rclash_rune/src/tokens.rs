// Rune Kit uses 44 pt for touch targets. Keep our custom controls in logical units.
pub const MOBILE: bool = cfg!(any(target_os = "ios", target_os = "android"));
const fn adaptive(desktop: f32, mobile: f32) -> f32 {
    if MOBILE {
        mobile
    } else {
        desktop
    }
}
pub const TOUCH_TARGET: f32 = if cfg!(target_os = "android") {
    48.
} else {
    44.
};
pub const SWITCH_THUMB: f32 = adaptive(16., 24.);
pub const SWITCH_TRAVEL: f32 = adaptive(16., 20.);
pub const TEXT_DESCRIPTION: f32 = adaptive(11.5, 13.);
pub const CONTROL_H: f32 = adaptive(28.0, TOUCH_TARGET);
pub const HERO_ACTION_SIZE: f32 = 64.0;
pub const HERO_ACTION_RADIUS: f32 = 15.0;
pub const HERO_ACTION_ICON: f32 = 28.0;
pub const GAP_INLINE: f32 = 4.0;
pub const GAP_TOOLBAR: f32 = 12.0;
pub const CONTROL_PX: f32 = 12.0;
pub const RADIUS: f32 = adaptive(6.0, 11.);
pub const RADIUS_INNER: f32 = RADIUS - TRACK_INSET;
pub const RADIUS_CARD: f32 = adaptive(10.0, 16.);
pub const TRACK_INSET: f32 = 2.0;
pub const CARD_PX: f32 = 16.0;
pub const ROW_PY: f32 = 12.0;
pub const TITLE_GAP: f32 = 6.0;
pub const SECTION_GAP: f32 = 20.0;
pub const CONTENT_PAD: f32 = 24.0;
pub const GAP_CARD: f32 = 14.0;
pub const SIDEBAR_W: f32 = 200.0;
pub const SIDEBAR_MIN_EXPANDED_W: f32 = 156.0;
pub const SIDEBAR_MAX_W: f32 = 300.0;
pub const SIDEBAR_COLLAPSED_W: f32 = 56.0;
pub const SIDEBAR_COLLAPSE_THRESHOLD: f32 = 76.0;
pub const NAV_GAP: f32 = 4.0;
pub const NAV_ITEM_H: f32 = adaptive(36.0, TOUCH_TARGET);
pub const NAV_COLLAPSED_W: f32 = 46.0;
pub const NAV_COLLAPSED_RADIUS: f32 = 11.0;
pub const SIDEBAR_BRAND_ICON: f32 = 22.0;
pub const SIDEBAR_BRAND_TEXT: f32 = 15.5;
pub const SIDEBAR_NAV_ICON: f32 = adaptive(17.5, 20.);
pub const SIDEBAR_TOGGLE_ICON: f32 = 16.5;
pub const TABLE_ROW_H: f32 = adaptive(32.0, TOUCH_TARGET);
pub const GAP_COMPACT: f32 = 8.0;
pub const HEADER_H: f32 = adaptive(40.0, TOUCH_TARGET);
pub const PAGE_TOP_PAD: f32 = 16.0;
pub const LOG_ACTION_LABELS_W: f32 = 720.0;
pub const TEXT_TITLE: f32 = adaptive(22.0, 24.);
pub const TEXT_SECTION: f32 = adaptive(15.0, 18.);
pub const TEXT_NAV: f32 = adaptive(14.0, 16.);
pub const TEXT_SUBTITLE: f32 = adaptive(14.0, 16.);
pub const TEXT_LABEL: f32 = adaptive(13.0, 16.);
pub const TEXT_BODY: f32 = adaptive(12.0, 15.);
pub const TEXT_SMALL: f32 = adaptive(11.0, 13.);
pub const BASE_REM_SIZE: f32 = 14.0;
pub const CHECK_SIZE: f32 = 16.;
