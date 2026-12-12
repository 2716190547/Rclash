//! Design system size, spacing, and typography tokens (`docs/design/design-system.md`).

pub const CONTROL_H: f32 = 28.0;
pub const CONTROL_PX: f32 = 12.0;
pub const RADIUS: f32 = 6.0;
pub const RADIUS_INNER: f32 = 4.0;
pub const RADIUS_CARD: f32 = 10.0;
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
pub const SIDEBAR_COLLAPSED_W_MACOS: f32 = 80.0;
pub const MACOS_TRAFFIC_LIGHT_GAP: f32 = 5.0;
pub const SIDEBAR_COLLAPSE_THRESHOLD: f32 = 76.0;
pub const NAV_GAP: f32 = 4.0;
pub const NAV_ITEM_H: f32 = 36.0;
pub const NAV_COLLAPSED_W: f32 = 46.0;
pub const NAV_COLLAPSED_RADIUS: f32 = 11.0;
pub const SIDEBAR_BRAND_ICON: f32 = 22.0;
pub const SIDEBAR_BRAND_TEXT: f32 = 15.5;
pub const SIDEBAR_NAV_ICON: f32 = 17.5;
pub const SIDEBAR_TOGGLE_ICON: f32 = 16.5;
pub const MACOS_TRAFFIC_LIGHT_SAFE_W: f32 = SIDEBAR_COLLAPSED_W_MACOS;
pub const HERO_CTA_H: f32 = 38.0;
pub const HERO_CTA_MIN_W: f32 = 132.0;
pub const HERO_CTA_PX: f32 = 18.0;
pub const WIN_CAPTION_BTN_W: f32 = 46.0;
pub const PROXIES_GROUP_COL_W: f32 = 224.0;
pub const PROXIES_SPLIT_BREAKPOINT: f32 = 820.0;
pub const PROXY_CARD_H: f32 = 56.0;
pub const PROXY_ROW_H: f32 = 36.0;
pub const TABLE_ROW_H: f32 = 32.0;
pub const GAP_COMPACT: f32 = 8.0;
pub const HEADER_H: f32 = 40.0;

pub const TEXT_TITLE: f32 = 22.0;
pub const TEXT_SECTION: f32 = 15.0;
pub const TEXT_NAV: f32 = 14.0;
pub const TEXT_METRIC_HERO: f32 = 24.0;
pub const TEXT_SUBTITLE: f32 = 14.0;
pub const TEXT_LABEL: f32 = 13.0;
pub const TEXT_BODY: f32 = 12.0;
pub const TEXT_SMALL: f32 = 11.0;

pub const BASE_REM_SIZE: f32 = 14.0;

pub const QUICK_NODE_MIN_W: f32 = 260.0;
pub const QUICK_NODE_H: f32 = 44.0;
pub const QUICK_NODE_ROWS: usize = 3;
pub const QUICK_NODE_DELAY_W: f32 = 64.0;
pub const QUICK_GRID_H: f32 = QUICK_NODE_ROWS as f32 * (QUICK_NODE_H + GAP_COMPACT) - GAP_COMPACT;
pub const TEXT_TRAFFIC_RATE: f32 = 26.0;
pub const TRAFFIC_CHART_H: f32 = 110.0;
pub const TRAFFIC_AXIS_W: f32 = 80.0;
pub const TRAFFIC_SUMMARY_W: f32 = 166.0;
