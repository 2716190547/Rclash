pub use mark_ui::tokens::*;
pub use rclash_core::layout::*;

pub const MACOS_TRAFFIC_LIGHT_GAP: f32 = 5.0;
pub const MACOS_TRAFFIC_LIGHT_SAFE_W: f32 = SIDEBAR_COLLAPSED_W_MACOS;
pub const HOME_MARK_COMPACT_W: f32 = HOME_MARK_W * HERO_ACTION_SIZE / HOME_HERO_H;
pub const WIN_CAPTION_BTN_W: f32 = 46.0;

pub const TEXT_METRIC_HERO: f32 = 24.0;

pub const HOME_SPLIT_W: f32 = HOME_RAIL_W + SECTION_GAP + QUICK_NODE_MIN_W * 2.0 + GAP_COMPACT;
pub const QUICK_GRID_H: f32 = QUICK_NODE_ROWS as f32 * (QUICK_NODE_H + GAP_COMPACT) - GAP_COMPACT;

pub const PROFILES_SPLIT_W: f32 = 780.0;
pub const PROFILE_LIST_MIN_W: f32 = 272.0;
pub const PROFILE_LIST_MAX_W: f32 = 360.0;
pub const DNS_EDITOR_H: f32 = 240.0;
