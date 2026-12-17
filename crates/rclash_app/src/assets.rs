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

/// Decodes the official Rclash small-companion tray icon for the active takeover mode.
/// Uses 44x44 (@2x Retina) black template PNGs on macOS and 32x32 color PNGs elsewhere.
pub fn tray_icon_rgba_for_mode(mode: TrayIconMode) -> (Vec<u8>, u32, u32) {
    #[cfg(target_os = "macos")]
    let png_bytes: &[u8] = match mode {
        TrayIconMode::Off => include_bytes!("../../../assets/brand/rclash-tray-template-off-44.png"),
        TrayIconMode::SystemProxy => {
            include_bytes!("../../../assets/brand/rclash-tray-template-44.png")
        }
        TrayIconMode::Tun => include_bytes!("../../../assets/brand/rclash-tray-template-tun-44.png"),
    };
    #[cfg(not(target_os = "macos"))]
    let png_bytes: &[u8] = match mode {
        TrayIconMode::Off => include_bytes!("../../../assets/brand/rclash-tray-color-off-32.png"),
        TrayIconMode::SystemProxy => {
            include_bytes!("../../../assets/brand/rclash-tray-color-32.png")
        }
        TrayIconMode::Tun => include_bytes!("../../../assets/brand/rclash-tray-color-tun-32.png"),
    };

    let decoded = image::load_from_memory(png_bytes)
        .expect("embedded tray icon PNG must be valid")
        .into_rgba8();
    let (w, h) = decoded.dimensions();
    (decoded.into_raw(), w, h)
}

/// Decodes the active System Proxy tray icon (legacy convenience wrapper).
pub fn tray_icon_rgba() -> (Vec<u8>, u32, u32) {
    tray_icon_rgba_for_mode(TrayIconMode::SystemProxy)
}

#[cfg(test)]
mod tests {
    use super::{
        tray_icon_rgba, tray_icon_rgba_for_mode, AppAssets, TrayIconMode,
        BRAND_SYMBOL_BRIDGE_PATH, BRAND_SYMBOL_INK_PATH,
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
        assert!(rgba.chunks_exact(4).any(|px| px[3] > 200));
        if cfg!(target_os = "macos") {
            // Template icons need a transparent background for system tinting.
            assert!(rgba.chunks_exact(4).any(|px| px[3] == 0));
        } else {
            // Windows and Linux use the full-color icon with its own background.
            assert!(rgba.chunks_exact(4).any(|px| px[3] > 200 && px[..3] != rgba[..3]));
        }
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
            if cfg!(target_os = "macos") {
                assert!(
                    rgba.chunks_exact(4).any(|px| px[3] == 0),
                    "{label} tray icon must contain transparent background pixels"
                );
            } else {
                assert!(
                    rgba.chunks_exact(4).any(|px| px != &rgba[..4]),
                    "{label} tray icon must not be a uniform solid square"
                );
            }
            assert!(
                rgba.chunks_exact(4).any(|px| px[3] >= min_fg),
                "{label} tray icon must contain visible foreground pixels (alpha >= {min_fg})"
            );
        }
    }
}
