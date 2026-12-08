//! Colors for the terminal and the chrome around it.

use eframe::egui::Color32;

pub const BG: [u8; 3] = [0x14, 0x16, 0x1b];
pub const FG: [u8; 3] = [0xd8, 0xdb, 0xe2];
pub const CURSOR: [u8; 3] = [0xe8, 0xe8, 0xe8];

pub const SELECTION: Color32 = Color32::from_rgb(0x33, 0x3d, 0x52);
pub const SIDEBAR_BG: Color32 = Color32::from_rgb(0x0f, 0x10, 0x14);
pub const SIDEBAR_ACTIVE: Color32 = Color32::from_rgb(0x24, 0x28, 0x31);
pub const SIDEBAR_HOVER: Color32 = Color32::from_rgb(0x1a, 0x1d, 0x23);
pub const MUTED: Color32 = Color32::from_rgb(0x6b, 0x72, 0x80);
pub const TEXT: Color32 = Color32::from_rgb(0xd8, 0xdb, 0xe2);
pub const CLAUDE: Color32 = Color32::from_rgb(0xd9, 0x77, 0x57);
pub const BUSY: Color32 = Color32::from_rgb(0xe5, 0xc0, 0x7b);
pub const DONE: Color32 = Color32::from_rgb(0x98, 0xc3, 0x79);
pub const NEEDS_INPUT: Color32 = Color32::from_rgb(0xff, 0x8f, 0x5a);
/// Huckit's brand green, as on the site. The fleet panel's status pills.
pub const LIME: Color32 = Color32::from_rgb(0xce, 0xf9, 0x32);
/// The site's near-black, for text on lime.
pub const INK: Color32 = Color32::from_rgb(0x0d, 0x0d, 0x0b);

const ANSI: [[u8; 3]; 16] = [
    [0x1d, 0x20, 0x26], // black
    [0xe0, 0x6c, 0x75], // red
    [0x98, 0xc3, 0x79], // green
    [0xe5, 0xc0, 0x7b], // yellow
    [0x61, 0xaf, 0xef], // blue
    [0xc6, 0x78, 0xdd], // magenta
    [0x56, 0xb6, 0xc2], // cyan
    [0xab, 0xb2, 0xbf], // white
    [0x5c, 0x63, 0x70], // bright black
    [0xff, 0x7a, 0x85], // bright red
    [0xb5, 0xe8, 0x90], // bright green
    [0xff, 0xd6, 0x8a], // bright yellow
    [0x7c, 0xc5, 0xff], // bright blue
    [0xde, 0x93, 0xf5], // bright magenta
    [0x6f, 0xd3, 0xe0], // bright cyan
    [0xff, 0xff, 0xff], // bright white
];

fn dim(c: [u8; 3]) -> [u8; 3] {
    c.map(|v| (v as f32 * 0.66) as u8)
}

/// The default color for a palette index, using alacritty's numbering:
/// 0-255 are the xterm colors, then foreground, background, cursor, the eight
/// dim colors, bright foreground and dim foreground.
pub fn palette(idx: usize) -> [u8; 3] {
    match idx {
        0..=15 => ANSI[idx],
        16..=231 => {
            let i = idx - 16;
            let level = |x: usize| if x == 0 { 0 } else { (x * 40 + 55) as u8 };
            [level(i / 36), level((i / 6) % 6), level(i % 6)]
        }
        232..=255 => {
            let v = (8 + (idx - 232) * 10) as u8;
            [v, v, v]
        }
        256 => FG,
        257 => BG,
        258 => CURSOR,
        259..=266 => dim(ANSI[idx - 259]),
        267 => [0xff, 0xff, 0xff],
        268 => dim(FG),
        _ => FG,
    }
}

pub fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}
