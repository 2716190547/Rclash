use gpui::{AssetSource, Result, SharedString};
use std::borrow::Cow;

const BRAND_SYMBOL_INK_SVG: &[u8] = include_bytes!("../../../assets/brand/rclash-symbol-ink.svg");
const BRAND_SYMBOL_BRIDGE_SVG: &[u8] =
    include_bytes!("../../../assets/brand/rclash-symbol-bridge.svg");

pub const BRAND_SYMBOL_INK_PATH: &str = "brand/rclash-symbol-ink.svg";
pub const BRAND_SYMBOL_BRIDGE_PATH: &str = "brand/rclash-symbol-bridge.svg";

pub struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if path == BRAND_SYMBOL_INK_PATH {
            return Ok(Some(Cow::Borrowed(BRAND_SYMBOL_INK_SVG)));
        }
        if path == BRAND_SYMBOL_BRIDGE_PATH {
            return Ok(Some(Cow::Borrowed(BRAND_SYMBOL_BRIDGE_SVG)));
        }
        // Cold icon loads should not enumerate the entire asset bundle.
        Ok(gpui_kit_assets::AllAssets::get(path).map(|file| file.data))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut items = gpui_kit_assets::AllAssets.list(path)?;
        if path.is_empty() || path.starts_with("brand") {
            items.push(BRAND_SYMBOL_INK_PATH.into());
            items.push(BRAND_SYMBOL_BRIDGE_PATH.into());
        }
        Ok(items)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TrayIconMode {
    #[default]
    Off,
    SystemProxy,
    Tun,
}

/// Taskbar / panel background polarity used to pick a high-contrast color tray icon.
/// `Light` targets light taskbars (dark ink foreground); `Dark` targets dark taskbars (light foreground).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TrayIconTheme {
    #[default]
    Light,
    Dark,
}

/// Decodes the official Rclash small-companion tray icon for the active takeover mode and taskbar theme.
/// Uses 44x44 (@2x Retina) black template PNGs on macOS and 32x32 color PNGs elsewhere.
pub fn tray_icon_rgba_for_mode_and_theme(
    mode: TrayIconMode,
    theme: TrayIconTheme,
) -> (Vec<u8>, u32, u32) {
    #[cfg(target_os = "macos")]
    let png_bytes: &[u8] = {
        let _ = theme;
        match mode {
            TrayIconMode::Off => {
                include_bytes!("../../../assets/brand/rclash-tray-template-off-44.png")
            }
            TrayIconMode::SystemProxy => {
                include_bytes!("../../../assets/brand/rclash-tray-template-44.png")
            }
            TrayIconMode::Tun => {
                include_bytes!("../../../assets/brand/rclash-tray-template-tun-44.png")
            }
        }
    };
    #[cfg(not(target_os = "macos"))]
    let png_bytes: &[u8] = match (mode, theme) {
        (TrayIconMode::Off, TrayIconTheme::Light) => {
            include_bytes!("../../../assets/brand/rclash-tray-color-off-32.png")
        }
        (TrayIconMode::SystemProxy, TrayIconTheme::Light) => {
            include_bytes!("../../../assets/brand/rclash-tray-color-32.png")
        }
        (TrayIconMode::Tun, TrayIconTheme::Light) => {
            include_bytes!("../../../assets/brand/rclash-tray-color-tun-32.png")
        }
        (TrayIconMode::Off, TrayIconTheme::Dark) => {
            include_bytes!("../../../assets/brand/rclash-tray-color-off-dark-32.png")
        }
        (TrayIconMode::SystemProxy, TrayIconTheme::Dark) => {
            include_bytes!("../../../assets/brand/rclash-tray-color-dark-32.png")
        }
        (TrayIconMode::Tun, TrayIconTheme::Dark) => {
            include_bytes!("../../../assets/brand/rclash-tray-color-tun-dark-32.png")
        }
    };

    let decoded = image::load_from_memory(png_bytes)
        .expect("embedded tray icon PNG must be valid")
        .into_rgba8();
    let (w, h) = decoded.dimensions();
    (decoded.into_raw(), w, h)
}

/// Decodes the official Rclash small-companion tray icon for the active takeover mode.
/// Uses 44x44 (@2x Retina) black template PNGs on macOS and 32x32 light-taskbar color PNGs elsewhere.
pub fn tray_icon_rgba_for_mode(mode: TrayIconMode) -> (Vec<u8>, u32, u32) {
    tray_icon_rgba_for_mode_and_theme(mode, TrayIconTheme::Light)
}

/// Decodes the active System Proxy tray icon (legacy convenience wrapper).
pub fn tray_icon_rgba() -> (Vec<u8>, u32, u32) {
    tray_icon_rgba_for_mode(TrayIconMode::SystemProxy)
}

#[cfg(test)]
mod tests {
    use super::{
        tray_icon_rgba, tray_icon_rgba_for_mode, AppAssets, TrayIconMode, BRAND_SYMBOL_BRIDGE_PATH,
        BRAND_SYMBOL_INK_PATH,
    };
    use gpui::AssetSource;

    #[test]
    fn brand_symbol_layers_load() {
        let assets = AppAssets;
        let ink = assets.load(BRAND_SYMBOL_INK_PATH).unwrap().unwrap();
        let bridge = assets.load(BRAND_SYMBOL_BRIDGE_PATH).unwrap().unwrap();
        assert!(!ink.is_empty());
        assert!(!bridge.is_empty());
    }

    #[test]
    fn tray_icon_rgba_decodes_official_brand_png() {
        let (rgba, w, h) = tray_icon_rgba();
        assert!(w >= 32 && h >= 32, "unexpected tray icon size: {w}x{h}");
        assert_eq!(rgba.len(), (w * h * 4) as usize);
        assert!(rgba.chunks_exact(4).any(|px| px[3] == 0));
        assert!(rgba.chunks_exact(4).any(|px| px[3] > 200));
    }

    #[test]
    fn tray_icon_modes_decode_and_are_distinct() {
        let off = tray_icon_rgba_for_mode(TrayIconMode::Off);
        let sys = tray_icon_rgba_for_mode(TrayIconMode::SystemProxy);
        let tun = tray_icon_rgba_for_mode(TrayIconMode::Tun);
        assert_eq!(off.1, sys.1);
        assert_eq!(sys.1, tun.1);
        assert_ne!(off.0, sys.0);
        assert_ne!(sys.0, tun.0);
        assert_ne!(off.0, tun.0);
        let min_fg = if cfg!(target_os = "macos") { 80 } else { 180 };
        for (label, (rgba, _, _)) in [("off", &off), ("sys", &sys), ("tun", &tun)] {
            assert!(
                rgba.chunks_exact(4).any(|px| px[3] == 0),
                "{label} tray icon must contain transparent background pixels"
            );
            assert!(
                rgba.chunks_exact(4).any(|px| px[3] >= min_fg),
                "{label} tray icon must contain visible foreground pixels (alpha >= {min_fg})"
            );
        }
    }

    #[test]
    fn color_tray_pngs_have_transparent_background_and_theme_contrast() {
        fn decode(bytes: &[u8], label: &str) -> Vec<u8> {
            let img = image::load_from_memory(bytes)
                .expect("embedded color tray PNG must be valid")
                .into_rgba8();
            let (w, h) = img.dimensions();
            assert_eq!((w, h), (32, 32), "{label} must be 32x32");
            let raw = img.into_raw();
            for (cx, cy) in [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)] {
                let idx = ((cy * w + cx) * 4) as usize;
                assert_eq!(
                    raw[idx + 3],
                    0,
                    "{label} corner ({cx},{cy}) must be transparent"
                );
            }
            assert!(
                raw.chunks_exact(4).any(|px| px[3] == 0),
                "{label} must contain transparent pixels"
            );
            assert!(
                raw.chunks_exact(4).any(|px| px[3] >= 180),
                "{label} must contain visible foreground pixels"
            );
            raw
        }

        fn avg_fg_luma(rgba: &[u8]) -> f64 {
            let (sum, count) = rgba.chunks_exact(4).filter(|px| px[3] >= 180).fold(
                (0.0_f64, 0_usize),
                |(acc, n), px| {
                    let luma =
                        0.2126 * px[0] as f64 + 0.7152 * px[1] as f64 + 0.0722 * px[2] as f64;
                    (acc + luma, n + 1)
                },
            );
            assert!(count > 0, "expected foreground pixels");
            sum / count as f64
        }

        let light_off = decode(
            include_bytes!("../../../assets/brand/rclash-tray-color-off-32.png"),
            "light_off",
        );
        let light_sys = decode(
            include_bytes!("../../../assets/brand/rclash-tray-color-32.png"),
            "light_sys",
        );
        let light_tun = decode(
            include_bytes!("../../../assets/brand/rclash-tray-color-tun-32.png"),
            "light_tun",
        );

        let dark_off = decode(
            include_bytes!("../../../assets/brand/rclash-tray-color-off-dark-32.png"),
            "dark_off",
        );
        let dark_sys = decode(
            include_bytes!("../../../assets/brand/rclash-tray-color-dark-32.png"),
            "dark_sys",
        );
        let dark_tun = decode(
            include_bytes!("../../../assets/brand/rclash-tray-color-tun-dark-32.png"),
            "dark_tun",
        );

        assert_ne!(light_off, light_sys);
        assert_ne!(light_sys, light_tun);
        assert_ne!(light_off, light_tun);

        assert_ne!(dark_off, dark_sys);
        assert_ne!(dark_sys, dark_tun);
        assert_ne!(dark_off, dark_tun);

        assert_ne!(light_off, dark_off);
        assert_ne!(light_sys, dark_sys);
        assert_ne!(light_tun, dark_tun);

        assert!(avg_fg_luma(&dark_off) > avg_fg_luma(&light_off));
        assert!(avg_fg_luma(&dark_sys) > avg_fg_luma(&light_sys));
        assert!(avg_fg_luma(&dark_tun) > avg_fg_luma(&light_tun));
    }
}
