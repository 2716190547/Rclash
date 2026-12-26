//! Lucide 24px 线性图标，沿用 Rplayer 的 Rune 图标定义。

use rune::{Color, El, Icon, LineCap, Shape};

macro_rules! icon {
    ($name:ident, $id:literal, $body:literal) => {
        pub const $name: Icon = Icon {
            name: $id,
            view: 24.0,
            body: $body,
        };
    };
}

icon!(
    HOUSE,
    "house",
    r#"<g fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2"><path d="M15 21v-8a1 1 0 0 0-1-1h-4a1 1 0 0 0-1 1v8"/><path d="M3 10a2 2 0 0 1 .709-1.528l7-6a2 2 0 0 1 2.582 0l7 6A2 2 0 0 1 21 10v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/></g>"#
);
icon!(
    GLOBE,
    "globe",
    r#"<g fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2"><circle cx="12" cy="12" r="10"/><path d="M12 2a14.5 14.5 0 0 0 0 20a14.5 14.5 0 0 0 0-20M2 12h20"/></g>"#
);
icon!(
    LAYERS,
    "layers",
    r#"<g fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2"><path d="M12.83 2.18a2 2 0 0 0-1.66 0L2.6 6.08a1 1 0 0 0 0 1.83l8.58 3.91a2 2 0 0 0 1.66 0l8.58-3.9a1 1 0 0 0 0-1.83z"/><path d="m22 17.65-9.17 4.16a2 2 0 0 1-1.66 0L2 17.65m20-5-9.17 4.16a2 2 0 0 1-1.66 0L2 12.65"/></g>"#
);
icon!(
    ACTIVITY,
    "activity",
    r#"<path fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M22 12h-2.48a2 2 0 0 0-1.93 1.46l-2.35 8.36a.25.25 0 0 1-.48 0L9.24 2.18a.25.25 0 0 0-.48 0l-2.35 8.36A2 2 0 0 1 4.49 12H2"/>"#
);
icon!(
    LIST_FILTER,
    "list-filter",
    r#"<path fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M3 6h18M7 12h10m-7 6h4"/>"#
);
icon!(
    TERMINAL,
    "terminal",
    r#"<path fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="m4 17 6-6-6-6m8 14h8"/>"#
);
icon!(
    SETTINGS,
    "settings",
    r#"<g fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2"><path d="M9.671 4.136a2.34 2.34 0 0 1 4.659 0a2.34 2.34 0 0 0 3.319 1.915a2.34 2.34 0 0 1 2.33 4.033a2.34 2.34 0 0 0 0 3.831a2.34 2.34 0 0 1-2.33 4.033a2.34 2.34 0 0 0-3.319 1.915a2.34 2.34 0 0 1-4.659 0a2.34 2.34 0 0 0-3.32-1.915a2.34 2.34 0 0 1-2.33-4.033a2.34 2.34 0 0 0 0-3.831A2.34 2.34 0 0 1 6.35 6.051a2.34 2.34 0 0 0 3.319-1.915"/><circle cx="12" cy="12" r="3"/></g>"#
);
icon!(
    PANEL_LEFT_CLOSE,
    "panel-left-close",
    r#"<g fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2"><rect width="18" height="18" x="3" y="3" rx="2"/><path d="M9 3v18m7-6-3-3 3-3"/></g>"#
);
icon!(
    FEATHER,
    "feather",
    r#"<g fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2"><path d="M12.67 19a2 2 0 0 0 1.416-.588l6.154-6.172a6 6 0 0 0-8.49-8.49L5.586 9.914A2 2 0 0 0 5 11.328V18a1 1 0 0 0 1 1z"/><path d="M16 8 2 22m8-13 8 8"/></g>"#
);
icon!(
    REFRESH,
    "refresh-cw",
    r#"<g fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2"><path d="M3 12a9 9 0 0 1 9-9a9.75 9.75 0 0 1 6.74 2.74L21 8"/><path d="M21 3v5h-5m5 4a9 9 0 0 1-9 9a9.75 9.75 0 0 1-6.74-2.74L3 16"/><path d="M8 16H3v5"/></g>"#
);
icon!(
    GAUGE,
    "gauge",
    r#"<path fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="m12 14 4-4M3.34 19a10 10 0 1 1 17.32 0"/>"#
);
icon!(
    CHEVRON_LEFT,
    "chevron-left",
    r#"<path fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="m15 18-6-6 6-6"/>"#
);
icon!(
    CHEVRON_RIGHT,
    "chevron-right",
    r#"<path fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="m9 18 6-6-6-6"/>"#
);
icon!(
    CHEVRON_DOWN,
    "chevron-down",
    r#"<path fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="m6 9 6 6 6-6"/>"#
);
icon!(
    CHEVRON_UP,
    "chevron-up",
    r#"<path fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="m18 15-6-6-6 6"/>"#
);
#[cfg(any(target_os = "android", target_os = "ios"))]
icon!(
    SCAN,
    "scan-line",
    r#"<path fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M3 8V5a2 2 0 0 1 2-2h3m8 0h3a2 2 0 0 1 2 2v3M3 16v3a2 2 0 0 0 2 2h3m8 0h3a2 2 0 0 0 2-2v-3M4 12h16"/>"#
);
icon!(
    PLUS,
    "plus",
    r#"<path fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M5 12h14m-7-7v14"/>"#
);
icon!(
    MINUS,
    "minus",
    r#"<path fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M5 12h14"/>"#
);
icon!(
    SEARCH,
    "search",
    r#"<g fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2"><path d="m21 21-4.34-4.34"/><circle cx="11" cy="11" r="8"/></g>"#
);
icon!(
    CLOSE,
    "x",
    r#"<path fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M18 6 6 18M6 6l12 12"/>"#
);
icon!(
    CHECK,
    "check",
    r#"<path fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M20 6 9 17l-5-5"/>"#
);
icon!(
    TRASH,
    "trash-2",
    r#"<path fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M10 11v6m4-6v6m5-11v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6M3 6h18M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"/>"#
);
icon!(
    COPY,
    "copy",
    r#"<g fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2"><rect width="14" height="14" x="8" y="8" rx="2" ry="2"/><path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"/></g>"#
);
icon!(
    MORE,
    "ellipsis",
    r#"<g fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2"><circle cx="12" cy="12" r="1"/><circle cx="19" cy="12" r="1"/><circle cx="5" cy="12" r="1"/></g>"#
);
icon!(
    ARROW_RIGHT,
    "arrow-right",
    r#"<path fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M5 12h14m-6-6 6 6-6 6"/>"#
);
icon!(
    ARROW_UP_RIGHT,
    "arrow-up-right",
    r#"<path fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M7 7h10v10M7 17 17 7"/>"#
);
icon!(
    DOWNLOAD,
    "download",
    r#"<g fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2"><path d="M12 15V3m9 12v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><path d="m7 10 5 5 5-5"/></g>"#
);
icon!(
    UPLOAD,
    "upload",
    r#"<g fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2"><path d="M12 3v12m9 0v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><path d="m17 8-5-5-5 5"/></g>"#
);
icon!(
    PLAY,
    "play",
    r#"<path fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M5 5a2 2 0 0 1 3.008-1.728l11.997 6.998a2 2 0 0 1 .003 3.458l-12 7A2 2 0 0 1 5 19z"/>"#
);
icon!(
    PAUSE,
    "pause",
    r#"<g fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2"><rect width="5" height="18" x="14" y="3" rx="1"/><rect width="5" height="18" x="5" y="3" rx="1"/></g>"#
);
icon!(
    POWER,
    "power",
    r#"<g fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2"><path d="M12 2v10"/><path d="M18.36 6.64a9 9 0 1 1-12.73 0"/></g>"#
);
icon!(
    SHIELD,
    "shield-check",
    r#"<g fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2"><path d="M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z"/><path d="m9 12 2 2 4-4"/></g>"#
);
icon!(
    FOLDER,
    "folder",
    r#"<path fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/>"#
);
icon!(
    FILE_TEXT,
    "file-text",
    r#"<g fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2"><path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7z"/><path d="M14 2v5h5M10 13H8m8 0h-4m4 4h-4m-4 0H8"/></g>"#
);
icon!(
    ALERT_TRIANGLE,
    "triangle-alert",
    r#"<g fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2"><path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3"/><path d="M12 9v4m0 4h.01"/></g>"#
);
icon!(
    LOADER,
    "loader-circle",
    r#"<path fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2" d="M21 12a9 9 0 1 1-6.219-8.56"/>"#
);
icon!(
    ROTATE_CCW,
    "rotate-ccw",
    r#"<g fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2"><path d="M3 12a9 9 0 1 0 9-9a9.75 9.75 0 0 0-6.74 2.74L3 8"/><path d="M3 3v5h5"/></g>"#
);
icon!(
    SERVER,
    "server",
    r#"<g fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2"><rect width="20" height="8" x="2" y="2" rx="2" ry="2"/><rect width="20" height="8" x="2" y="14" rx="2" ry="2"/><path d="M6 6h.01M6 18h.01"/></g>"#
);
icon!(
    SPARKLES,
    "sparkles",
    r#"<g fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2"><path d="M9.937 15.5A2 2 0 0 0 8.5 14.063l-6.135-1.582a.5.5 0 0 1 0-.962L8.5 9.936A2 2 0 0 0 9.937 8.5l1.582-6.135a.5.5 0 0 1 .963 0L14.063 8.5A2 2 0 0 0 15.5 9.937l6.135 1.581a.5.5 0 0 1 0 .964L15.5 14.063a2 2 0 0 0-1.437 1.437l-1.582 6.135a.5.5 0 0 1-.963 0z"/><path d="M20 3v4M22 5h-4M4 17v2M5 18H3"/></g>"#
);
icon!(
    SHUFFLE,
    "shuffle",
    r#"<g fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2"><path d="m18 14 4 4-4 4"/><path d="m18 2 4 4-4 4"/><path d="M2 18h1.973a4 4 0 0 0 3.3-1.7l5.454-8.6a4 4 0 0 1 3.3-1.7H22"/><path d="M2 6h1.972a4 4 0 0 1 3.6 2.2"/><path d="M22 18h-6.041a4 4 0 0 1-3.3-1.8l-.359-.45"/></g>"#
);

// Pure vector shapes from assets/brand/rclash-symbol-{ink,bridge}.svg so sidebar hover
// transitions stay on the GPU quad pass without SVG rasterization or clip_soft layers.
pub fn brand_symbol_mark(key: &'static str, size: f32, ink: Color, accent: Color) -> El {
    let shape = Shape::new()
        .view_box(256.0, 256.0)
        .fill_svg(
            "M 36 83.4 A 26.4 26.4 0 0 1 62.4 57 L 91.81 57 A 9.4 9.4 0 0 1 101.08 67.96 A 66 66 0 0 1 46.96 122.08 A 9.4 9.4 0 0 1 36 112.81 Z",
            ink,
        )
        .fill_svg("M 210 179 A 34 34 0 1 0 142 179 A 34 34 0 1 0 210 179 Z", ink)
        .fill_svg(
            "M 36 153.15 A 10.75 10.75 0 0 1 45.56 142.47 A 86 86 0 0 0 122 57 A 20 20 0 0 1 142 37 L 176 37 A 44 44 0 0 1 176 125 A 54 54 0 0 0 122 179 A 32 32 0 0 1 90 211 L 68 211 A 32 32 0 0 1 36 179 Z",
            accent,
        );
    rune::el()
        .key(key)
        .size(size, size)
        .transition(rune::Transition::none())
        .shape(shape)
}

// Pure vector panel-left-open mark so the first collapsed sidebar frame stays crisp.
// sidebar hover never stalls on on-demand SVG atlas rasterization.
pub fn panel_left_open_mark(size: f32, ink: Color) -> El {
    let stroke = 2.0 * (size / 24.0);
    let shape = Shape::new()
        .view_box(24.0, 24.0)
        .stroke_svg(
            "M5 3 H19 A2 2 0 0 1 21 5 V19 A2 2 0 0 1 19 21 H5 A2 2 0 0 1 3 19 V5 A2 2 0 0 1 5 3 Z",
            stroke,
            LineCap::Round,
            ink,
        )
        // Stop the divider at the inner edge of the frame stroke so non-isolated fades
        // do not double-blend the top/bottom junctions.
        .stroke_svg(
            "M9 4.75 V19.25 M14 9 L17 12 L14 15",
            stroke,
            LineCap::Round,
            ink,
        );
    rune::el()
        .key("sidebar-expand-icon")
        .size(size, size)
        .transition(rune::Transition::none())
        .shape(shape)
}

// Paths from assets/services/google.svg. Paint the four colours as one local shape:
// the rasterized SVG also appeared over unrelated controls on return to Home.
fn google_mark() -> Shape {
    Shape::new()
        .view_box(24.0, 24.0)
        .fill_svg(
            "M23.52 12.27c0-.85-.08-1.67-.22-2.45H12v4.64h6.46a5.52 5.52 0 0 1-2.4 3.62v3.01h3.88c2.27-2.09 3.58-5.17 3.58-8.82Z",
            Color::srgb(0x4285f4),
        )
        .fill_svg(
            "M12 24c3.24 0 5.96-1.07 7.94-2.91l-3.88-3.01c-1.07.72-2.45 1.14-4.06 1.14a7.2 7.2 0 0 1-6.73-4.96H1.26v3.11A12 12 0 0 0 12 24Z",
            Color::srgb(0x34a853),
        )
        .fill_svg(
            "M5.27 14.26a7.2 7.2 0 0 1 0-4.52V6.63H1.26a12 12 0 0 0 0 10.74Z",
            Color::srgb(0xfbbc05),
        )
        .fill_svg(
            "M12 4.78c1.76 0 3.34.6 4.58 1.79l3.43-3.43A11.52 11.52 0 0 0 12 0 12 12 0 0 0 1.26 6.63l4.01 3.11A7.2 7.2 0 0 1 12 4.78Z",
            Color::srgb(0xea4335),
        )
}

pub fn service_mark(id: &str, size: f32, ink: Color) -> Option<El> {
    static GITHUB: Icon = Icon::svg(
        "service-github",
        include_str!("../../../assets/services/github.svg"),
    );
    static YOUTUBE: Icon = Icon::svg(
        "service-youtube",
        include_str!("../../../assets/services/youtube.svg"),
    );
    static OPENAI: Icon = Icon::svg(
        "service-openai",
        include_str!("../../../assets/services/openai.svg"),
    );
    let icon = match id {
        "google" => {
            return Some(rune::memo("service-mark-google", size.to_bits(), || {
                rune::el()
                    .key("service-mark-google")
                    .size(size, size)
                    .transition(rune::Transition::none())
                    .shape(google_mark())
            }))
        }
        "github" => &GITHUB,
        "youtube" => &YOUTUBE,
        "openai" => &OPENAI,
        _ => return None,
    };
    Some(
        rune::icon(icon, size)
            .color(ink)
            .key(format!("service-mark-{id}"))
            .transition(rune::Transition::none()),
    )
}
