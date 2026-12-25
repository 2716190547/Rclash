//! Draw both rates in the same macOS template image as the status mark.
//! The system tints the whole image, including when the menu is highlighted.
use core_foundation::{
    attributed_string::CFMutableAttributedString,
    base::{CFRange, TCFType},
    string::CFString,
};
use core_graphics::{
    base::{kCGBitmapByteOrder32Big, kCGImageAlphaPremultipliedLast},
    color_space::CGColorSpace,
    context::CGContext,
};
use core_text::{font, line::CTLine, string_attributes::kCTFontAttributeName};
use rune::TrayIcon;

// Pixel metrics for the existing 22 pt @2x tray masks, independent of app zoom.
const SIDE: usize = 44;
const ROW: usize = SIDE / 2;
const FONT_SIZE: f64 = 18.;
const TEXT_WIDTH: usize = 9 * 11;
const GAP: usize = 4;
const WIDTH: usize = SIDE + GAP + TEXT_WIDTH + 1;

pub(super) fn render(mask: &[u8], rows: &[String; 2]) -> Option<TrayIcon> {
    let font = font::new_from_name("Menlo-Bold", FONT_SIZE).ok()?;
    let mut canvas = CGContext::create_bitmap_context(
        None,
        WIDTH,
        SIDE,
        8,
        WIDTH * 4,
        &CGColorSpace::create_device_rgb(),
        kCGBitmapByteOrder32Big | kCGImageAlphaPremultipliedLast,
    );
    canvas.data().fill(0);
    canvas.set_should_smooth_fonts(false);
    for (i, row) in rows.iter().enumerate() {
        let mut text = CFMutableAttributedString::new();
        text.replace_str(&CFString::new(row), CFRange::init(0, 0));
        // SAFETY: Core Text exports this immutable font attribute key.
        text.set_attribute(
            CFRange::init(0, text.char_len()),
            unsafe { kCTFontAttributeName },
            &font,
        );
        let line = CTLine::new_with_attributed_string(text.as_concrete_TypeRef());
        let bounds = line.get_typographic_bounds();
        let baseline = (SIDE - i * ROW) as f64 - (ROW as f64 + bounds.ascent - bounds.descent) / 2.;
        canvas.set_text_position(
            ((WIDTH - 1) as f64 - bounds.width).round(),
            baseline.round(),
        );
        line.draw(&canvas);
    }
    let pixels = canvas.data();
    for (row, alpha) in pixels
        .chunks_exact_mut(WIDTH * 4)
        .zip(mask.chunks_exact(SIDE))
    {
        for (pixel, &a) in row.chunks_exact_mut(4).zip(alpha) {
            pixel[3] = a;
        }
    }
    Some(TrayIcon::rgba(WIDTH as u32, SIDE as u32, pixels.to_vec()).template(true))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speed_icon_draws_both_rows_beside_the_mask() {
        let rows = rclash_core::formatting::format_speed_rows(0, 1536);
        let icon = render(&[0; SIDE * SIDE], &rows).unwrap();
        assert_eq!((icon.width, icon.height), (WIDTH as u32, SIDE as u32));
        for half in icon.rgba.chunks_exact(WIDTH * ROW * 4) {
            assert!(half
                .chunks_exact(WIDTH * 4)
                .any(|line| { line[SIDE * 4..].chunks_exact(4).any(|pixel| pixel[3] != 0) }));
        }
    }
}
