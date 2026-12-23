//! Region mark geometry in the original 94 × 80 design space.
use std::sync::OnceLock;

pub fn region_code(region: Option<&str>) -> Option<[u8; 2]> {
    region
        .and_then(|s| <[u8; 2]>::try_from(s.trim().as_bytes()).ok())
        .filter(|cc| cc.iter().all(u8::is_ascii_alphabetic))
        .map(|cc| cc.map(|c| c.to_ascii_uppercase()))
}

// Anton 2.116 (SIL OFL, see assets/brand/Anton-OFL.txt). A–Z outlines in font
// units, left aligned and vertically centered. Build a single mask per region.
pub fn lettering(code: [u8; 2]) -> String {
    if !code.iter().all(u8::is_ascii_uppercase) {
        return String::new();
    }
    static CAPS: OnceLock<[(u16, &str); 26]> = OnceLock::new();
    let caps = CAPS.get_or_init(|| {
        serde_json::from_str(include_str!("../../../assets/brand/anton-caps.json"))
            .expect("bundled Anton capitals")
    });
    let [(w1, left), (w2, right)] = code.map(|c| caps[(c - b'A') as usize]);
    let advance = w1 + 180;
    let width = f32::from(advance + w2);
    let sy = 24.5 / 1792.0_f32;
    let sx = sy.min(32.0 / width);
    let x = -width / 2.;
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 40 40">
        <g transform="translate(20 20) skewX(-10) scale({sx} {sy}) translate({x} 0)">
        <path d="{left}"/><path transform="translate({advance} 0)" d="{right}"/></g></svg>"#
    )
}

pub type Point = [f32; 2];

pub enum Segment {
    Move(Point),
    Line(Point),
    Quad(Point, Point),
    Cubic(Point, Point, Point),
}

pub struct Outline {
    pub shard: [Segment; 6],
    pub bridge: [Segment; 11],
    pub center: Point,
    pub radius: f32,
}

pub fn outline(t: f32) -> Outline {
    use Segment::*;
    let mix = |a: f32, b: f32| a + (b - a) * t;
    let p = |x, y, u, v| [mix(x, u), mix(y, v)];
    Outline {
        shard: [
            Move(p(0., 21.3, 0., 14.)),
            Cubic(
                p(0., 14.6, 0., 8.),
                p(5.4, 9.2, 4., 4.),
                p(12.1, 9.2, 10., 4.),
            ),
            Line(p(25.7, 9.2, 19., 4.)),
            Quad(p(30.9, 9.2, 23., 4.), p(29.9, 14.25, 22., 8.)),
            Cubic(
                p(28., 27., 20., 17.),
                p(17.9, 37.6, 13., 24.),
                p(5., 39.1, 4., 25.),
            ),
            Quad(p(0., 40., 0., 26.), p(0., 34.9, 0., 22.)),
        ],
        bridge: [
            Move(p(0., 53.4, 0., 37.)),
            Quad(p(0., 49., 0., 32.), p(4.4, 48.5, 5., 31.)),
            Cubic(
                p(24.3, 46.2, 18., 29.),
                p(39.55, 29., 27., 21.),
                p(39.55, 9.2, 28., 9.),
            ),
            Quad(p(39.55, 0., 29., 0.), p(48.75, 0., 38., 0.)),
            Line(p(64.4, 0., 71., 0.)),
            Cubic(
                p(75.6, 0., 84., 0.),
                p(84.6, 9., 94., 10.),
                p(84.6, 20.23, 94., 24.),
            ),
            Cubic(
                p(84.6, 31.4, 94., 38.),
                p(75.6, 40.46, 86., 48.),
                p(64.4, 40.46, 73., 49.),
            ),
            Cubic(
                p(50.63, 40.46, 63., 50.),
                p(39.57, 51.52, 56., 56.),
                p(39.57, 65.29, 55., 65.),
            ),
            Cubic(
                p(39.57, 73.4, 54., 74.),
                p(33., 80., 48., 80.),
                p(24.86, 80., 38., 80.),
            ),
            Line(p(14.7, 80., 18., 80.)),
            Cubic(
                p(6.59, 80., 8., 80.),
                p(0., 73.41, 0., 72.),
                p(0., 65.29, 0., 62.),
            ),
        ],
        center: p(64.4, 64.37, 78., 67.),
        radius: mix(15.63, 13.),
    }
}
