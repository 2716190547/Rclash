/// Logical dimensions shared by the native UI and the desktop preview.
#[derive(Debug)]
pub struct Sizes {
    pub mobile: bool,
    pub touch_target: f32,
    pub switch_thumb: f32,
    pub switch_travel: f32,
    pub control_h: f32,
    pub radius: f32,
    pub radius_inner: f32,
    pub radius_card: f32,
    pub nav_item_h: f32,
    pub sidebar_nav_icon: f32,
    pub table_row_h: f32,
    pub header_h: f32,
    pub text_title: f32,
    pub text_section: f32,
    pub text_nav: f32,
    pub text_subtitle: f32,
    pub text_label: f32,
    pub text_body: f32,
    pub text_small: f32,
    pub text_description: f32,
}

impl Sizes {
    const fn new(mobile: bool, touch_target: f32) -> Self {
        let radius = if mobile { 11. } else { 6. };
        Self {
            mobile,
            touch_target,
            switch_thumb: if mobile { 24. } else { 16. },
            switch_travel: if mobile { 20. } else { 16. },
            control_h: if mobile { touch_target } else { 28. },
            radius,
            radius_inner: radius - TRACK_INSET,
            radius_card: if mobile { 16. } else { 10. },
            nav_item_h: if mobile { touch_target } else { 36. },
            sidebar_nav_icon: if mobile { 20. } else { 17.5 },
            table_row_h: if mobile { touch_target } else { 32. },
            header_h: if mobile { touch_target } else { 40. },
            text_title: if mobile { 24. } else { 22. },
            text_section: if mobile { 18. } else { 15. },
            text_nav: if mobile { 16. } else { 14. },
            text_subtitle: if mobile { 16. } else { 14. },
            text_label: if mobile { 16. } else { 13. },
            text_body: if mobile { 15. } else { 12. },
            text_small: if mobile { 13. } else { 11. },
            text_description: if mobile { 13. } else { 11.5 },
        }
    }
}

const DESKTOP: &Sizes = &Sizes::new(false, 44.);
const IOS: &Sizes = &Sizes::new(true, 44.);
const ANDROID: &Sizes = &Sizes::new(true, 48.);
pub const NATIVE_SIZES: &Sizes = if cfg!(target_os = "android") {
    ANDROID
} else if cfg!(target_os = "ios") {
    IOS
} else {
    DESKTOP
};

#[cfg(all(debug_assertions, rclash_desktop))]
pub const PREVIEW_MIN_W: f32 = 320.;
pub const PREVIEW_WINDOW_SIZE: (f32, f32) = (390., 844.);
pub const PREVIEW_CONTROL_W: f32 = 360.;

#[cfg(all(debug_assertions, rclash_desktop))]
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum SizePreview {
    #[default]
    Auto,
    Desktop,
    Ios,
    Android,
}

#[cfg(all(debug_assertions, rclash_desktop))]
impl SizePreview {
    pub fn sizes(self, window_width: f32) -> &'static Sizes {
        match self {
            Self::Auto if window_width < NARROW_PAGE_W => IOS,
            Self::Auto | Self::Desktop => DESKTOP,
            Self::Ios => IOS,
            Self::Android => ANDROID,
        }
    }
}

pub const HERO_ACTION_SIZE: f32 = 64.0;
pub const HERO_ACTION_RADIUS: f32 = 15.0;
pub const HERO_ACTION_ICON: f32 = 28.0;
pub const GAP_INLINE: f32 = 4.0;
pub const GAP_TOOLBAR: f32 = 12.0;
pub const CONTROL_PX: f32 = 12.0;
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
pub const NAV_COLLAPSED_W: f32 = 46.0;
pub const NAV_COLLAPSED_RADIUS: f32 = 11.0;
pub const SIDEBAR_BRAND_ICON: f32 = 22.0;
pub const SIDEBAR_BRAND_TEXT: f32 = 15.5;
pub const SIDEBAR_TOGGLE_ICON: f32 = 16.5;
pub const GAP_COMPACT: f32 = 8.0;
pub const PAGE_TOP_PAD: f32 = 16.0;
pub const LOG_ACTION_LABELS_W: f32 = 720.0;
pub const BASE_REM_SIZE: f32 = 14.0;
pub const CHECK_SIZE: f32 = 16.;

#[cfg(all(test, debug_assertions, rclash_desktop))]
mod preview_tests {
    use super::*;

    #[test]
    fn auto_uses_window_width_independently_of_bottom_navigation() {
        let auto = SizePreview::default();
        assert_eq!(auto.sizes(PREVIEW_WINDOW_SIZE.0).control_h, 44.);
        assert!(auto.sizes(NARROW_PAGE_W - 0.5).mobile);
        assert!(!auto.sizes(NARROW_PAGE_W).mobile);
        assert!(!auto.sizes(BOTTOM_NAV_BREAKPOINT - 1.).mobile);
    }

    #[test]
    fn overrides_keep_control_and_list_sizes_consistent_at_any_width() {
        for width in [PREVIEW_MIN_W, WINDOW_DEFAULT_SIZE.0] {
            let desktop = SizePreview::Desktop.sizes(width);
            assert!(!desktop.mobile);
            assert_eq!(
                (desktop.text_body, desktop.control_h, desktop.table_row_h),
                (12., 28., 32.)
            );
            for (mode, height) in [(SizePreview::Ios, 44.), (SizePreview::Android, 48.)] {
                let sizes = mode.sizes(width);
                assert!(sizes.mobile);
                assert_eq!(sizes.text_body, 15.);
                assert_eq!(sizes.control_h, height);
                assert_eq!(sizes.table_row_h, height);
                assert_eq!(sizes.header_h, height);
                assert_eq!(sizes.touch_target, height);
            }
        }
    }
}
