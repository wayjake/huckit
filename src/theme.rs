//! Colors for the terminal and the chrome around it, in a dark and a light
//! palette. Which one is drawn is decided each frame (`set_light`), from the
//! Appearance preference and, on System, macOS's own setting.

use std::sync::atomic::{AtomicBool, Ordering};

use eframe::egui::Color32;

/// Huckit's brand green, as on the site: the fill of the fleet panel's
/// NEEDS YOU pill, under `INK`. As text, use `lime()`.
pub const LIME: Color32 = Color32::from_rgb(0xce, 0xf9, 0x32);
/// The site's near-black, for text on `LIME`.
pub const INK: Color32 = Color32::from_rgb(0x0d, 0x0d, 0x0b);

struct Palette {
    bg: [u8; 3],
    fg: [u8; 3],
    cursor: [u8; 3],
    /// Bright foreground (alacritty's index 267).
    bright_fg: [u8; 3],
    ansi: [[u8; 3]; 16],
    selection: Color32,
    sidebar_bg: Color32,
    /// Selected rows and keycaps: a fill, not an outline.
    sidebar_active: Color32,
    sidebar_hover: Color32,
    /// Outlines of controls such as cards, at 3:1 against `sidebar_bg`.
    border: Color32,
    /// Secondary text: descriptions, hints.
    muted: Color32,
    /// Text between `muted` and `text`, such as unselected names.
    soft: Color32,
    text: Color32,
    /// The most emphasis: hovered links, bold in What's new.
    strong: Color32,
    claude: Color32,
    busy: Color32,
    done: Color32,
    needs_input: Color32,
    /// Lines taken out, beside `done` for lines added (a repo's diff badge).
    removed: Color32,
    /// Cool blue, between muted and busy (the effort scale).
    info: Color32,
    /// The brand green as text: the fleet panel's header and RUNNING pills.
    lime: Color32,
    /// Over the window behind a dialog.
    backdrop: Color32,
    /// The scrollback position bar over the terminal.
    scrollbar: Color32,
    /// Behind the panes in desk mode and the launchpad.
    desk: Color32,
    /// A pane's window edge and its title bar's rule.
    pane_edge: Color32,
    /// The shadow under a pane.
    shadow: Color32,
}

const DARK: Palette = Palette {
    bg: [0x14, 0x16, 0x1b],
    fg: [0xd8, 0xdb, 0xe2],
    cursor: [0xe8, 0xe8, 0xe8],
    bright_fg: [0xff, 0xff, 0xff],
    ansi: [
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
    ],
    selection: Color32::from_rgb(0x33, 0x3d, 0x52),
    sidebar_bg: Color32::from_rgb(0x0f, 0x10, 0x14),
    sidebar_active: Color32::from_rgb(0x24, 0x28, 0x31),
    sidebar_hover: Color32::from_rgb(0x1a, 0x1d, 0x23),
    border: Color32::from_rgb(0x67, 0x6e, 0x7c),
    muted: Color32::from_rgb(0x8b, 0x93, 0xa1),
    soft: Color32::from_rgb(0xa8, 0xa8, 0xa8),
    text: Color32::from_rgb(0xd8, 0xdb, 0xe2),
    strong: Color32::WHITE,
    claude: Color32::from_rgb(0xd9, 0x77, 0x57),
    busy: Color32::from_rgb(0xe5, 0xc0, 0x7b),
    done: Color32::from_rgb(0x98, 0xc3, 0x79),
    needs_input: Color32::from_rgb(0xff, 0x8f, 0x5a),
    removed: Color32::from_rgb(0xe0, 0x6c, 0x75),
    info: Color32::from_rgb(0x8f, 0xa8, 0xc8),
    lime: LIME,
    backdrop: Color32::from_black_alpha(150),
    scrollbar: Color32::from_rgba_premultiplied(60, 60, 60, 60),
    desk: Color32::from_rgb(0x09, 0x0a, 0x0d),
    pane_edge: Color32::from_rgb(0x2a, 0x2e, 0x37),
    shadow: Color32::from_black_alpha(170),
};

const LIGHT: Palette = Palette {
    bg: [0xfb, 0xfb, 0xfc],
    fg: [0x24, 0x29, 0x2f],
    cursor: [0x24, 0x29, 0x2f],
    bright_fg: [0x00, 0x00, 0x00],
    ansi: [
        [0x38, 0x3a, 0x42], // black
        [0xc4, 0x1a, 0x3a], // red
        [0x2e, 0x7d, 0x32], // green
        [0x95, 0x65, 0x00], // yellow
        [0x26, 0x5d, 0xd4], // blue
        [0xa0, 0x26, 0xa4], // magenta
        [0x0b, 0x76, 0x8a], // cyan
        [0xa0, 0xa1, 0xa7], // white
        [0x69, 0x6c, 0x77], // bright black
        [0xe4, 0x56, 0x49], // bright red
        [0x4c, 0x9a, 0x4b], // bright green
        [0xc1, 0x84, 0x01], // bright yellow
        [0x40, 0x78, 0xf2], // bright blue
        [0xc0, 0x5c, 0xcf], // bright magenta
        [0x01, 0x84, 0xbc], // bright cyan
        [0xd8, 0xd9, 0xde], // bright white
    ],
    selection: Color32::from_rgb(0xc9, 0xd7, 0xf0),
    sidebar_bg: Color32::from_rgb(0xf1, 0xf2, 0xf5),
    sidebar_active: Color32::from_rgb(0xdc, 0xe0, 0xe7),
    sidebar_hover: Color32::from_rgb(0xe6, 0xe9, 0xee),
    border: Color32::from_rgb(0x76, 0x7d, 0x8a),
    muted: Color32::from_rgb(0x56, 0x5d, 0x6a),
    soft: Color32::from_rgb(0x3d, 0x43, 0x4d),
    text: Color32::from_rgb(0x1f, 0x23, 0x28),
    strong: Color32::BLACK,
    claude: Color32::from_rgb(0xa8, 0x46, 0x24),
    busy: Color32::from_rgb(0x73, 0x4d, 0x00),
    done: Color32::from_rgb(0x2e, 0x6e, 0x22),
    needs_input: Color32::from_rgb(0x94, 0x30, 0x06),
    removed: Color32::from_rgb(0xb4, 0x18, 0x35),
    info: Color32::from_rgb(0x34, 0x55, 0x7f),
    lime: Color32::from_rgb(0x3f, 0x57, 0x00),
    backdrop: Color32::from_black_alpha(90),
    scrollbar: Color32::from_black_alpha(60),
    desk: Color32::from_rgb(0xe3, 0xe6, 0xeb),
    pane_edge: Color32::from_rgb(0xc9, 0xce, 0xd6),
    shadow: Color32::from_black_alpha(45),
};

static IS_LIGHT: AtomicBool = AtomicBool::new(false);

/// Draw with the light palette, or the dark one. Returns whether that's a
/// change. The PTY threads read it too, to answer color queries.
pub fn set_light(light: bool) -> bool {
    IS_LIGHT.swap(light, Ordering::Relaxed) != light
}

pub fn is_light() -> bool {
    IS_LIGHT.load(Ordering::Relaxed)
}

fn p() -> &'static Palette {
    if is_light() { &LIGHT } else { &DARK }
}

pub fn bg() -> [u8; 3] {
    p().bg
}
/// The terminal's background in one palette or the other, whichever is
/// drawn now.
pub fn terminal_bg(light: bool) -> [u8; 3] {
    if light { LIGHT.bg } else { DARK.bg }
}
pub fn cursor() -> [u8; 3] {
    p().cursor
}
pub fn selection() -> Color32 {
    p().selection
}
pub fn sidebar_bg() -> Color32 {
    p().sidebar_bg
}
pub fn sidebar_active() -> Color32 {
    p().sidebar_active
}
pub fn sidebar_hover() -> Color32 {
    p().sidebar_hover
}
pub fn border() -> Color32 {
    p().border
}
/// `border` in one palette or the other.
pub fn border_of(light: bool) -> Color32 {
    if light { LIGHT.border } else { DARK.border }
}
pub fn muted() -> Color32 {
    p().muted
}
pub fn soft() -> Color32 {
    p().soft
}
pub fn text() -> Color32 {
    p().text
}
pub fn strong() -> Color32 {
    p().strong
}
pub fn claude() -> Color32 {
    p().claude
}
pub fn busy() -> Color32 {
    p().busy
}
pub fn done() -> Color32 {
    p().done
}
pub fn needs_input() -> Color32 {
    p().needs_input
}
pub fn removed() -> Color32 {
    p().removed
}
pub fn lime() -> Color32 {
    p().lime
}
pub fn info() -> Color32 {
    p().info
}
pub fn backdrop() -> Color32 {
    p().backdrop
}
pub fn scrollbar() -> Color32 {
    p().scrollbar
}
pub fn desk() -> Color32 {
    p().desk
}
pub fn pane_edge() -> Color32 {
    p().pane_edge
}
pub fn shadow() -> Color32 {
    p().shadow
}

/// A dim color: two thirds of the way from the background to `c`.
fn dim(c: [u8; 3]) -> [u8; 3] {
    if is_light() {
        let bg = p().bg;
        std::array::from_fn(|i| (c[i] as f32 * 0.66 + bg[i] as f32 * 0.34) as u8)
    } else {
        c.map(|v| (v as f32 * 0.66) as u8)
    }
}

/// The default color for a palette index, using alacritty's numbering:
/// 0-255 are the xterm colors, then foreground, background, cursor, the eight
/// dim colors, bright foreground and dim foreground.
pub fn palette(idx: usize) -> [u8; 3] {
    let p = p();
    match idx {
        0..=15 => p.ansi[idx],
        16..=231 => {
            let i = idx - 16;
            let level = |x: usize| if x == 0 { 0 } else { (x * 40 + 55) as u8 };
            [level(i / 36), level((i / 6) % 6), level(i % 6)]
        }
        232..=255 => {
            let v = (8 + (idx - 232) * 10) as u8;
            [v, v, v]
        }
        256 => p.fg,
        257 => p.bg,
        258 => p.cursor,
        259..=266 => dim(p.ansi[idx - 259]),
        267 => p.bright_fg,
        268 => dim(p.fg),
        _ => p.fg,
    }
}

pub fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// WCAG contrast ratio between two opaque colors.
#[cfg(test)]
pub fn contrast(a: Color32, b: Color32) -> f32 {
    fn lum(c: Color32) -> f32 {
        let ch = |v: u8| {
            let v = v as f32 / 255.0;
            if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * ch(c.r()) + 0.7152 * ch(c.g()) + 0.0722 * ch(c.b())
    }
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `fg` at `alpha` over `bg`.
    fn tint(bg: Color32, fg: Color32, alpha: f32) -> Color32 {
        let mix = |b: u8, f: u8| (b as f32 * (1.0 - alpha) + f as f32 * alpha).round() as u8;
        Color32::from_rgb(mix(bg.r(), fg.r()), mix(bg.g(), fg.g()), mix(bg.b(), fg.b()))
    }

    /// WCAG AA: 4.5:1 for text, 3:1 for the outlines of controls. Checked on
    /// every background text sits on, in both palettes.
    #[test]
    fn palettes_meet_aa_contrast() {
        for (name, p) in [("dark", &DARK), ("light", &LIGHT)] {
            let surfaces =
                [("terminal", rgb(p.bg)), ("sidebar", p.sidebar_bg), ("hover", p.sidebar_hover), ("desk", p.desk)];
            let text = [
                ("muted", p.muted),
                ("soft", p.soft),
                ("text", p.text),
                ("claude", p.claude),
                ("busy", p.busy),
                ("done", p.done),
                ("needs_input", p.needs_input),
                ("removed", p.removed),
                ("info", p.info),
                ("lime", p.lime),
                ("fg", rgb(p.fg)),
            ];
            let mut failures = Vec::new();
            for (s, bg) in surfaces {
                for (t, fg) in text {
                    let r = contrast(fg, bg);
                    if r < 4.5 {
                        failures.push(format!("{name}: {t} on {s} is {r:.2}:1"));
                    }
                }
                let r = contrast(p.border, bg);
                if r < 3.0 {
                    failures.push(format!("{name}: border on {s} is {r:.2}:1"));
                }
            }
            // Keycaps and selected rows put text on the active fill, and so
            // does a hovered diff badge.
            for (t, fg) in [("text", p.text), ("muted", p.muted), ("done", p.done), ("removed", p.removed)] {
                let r = contrast(fg, p.sidebar_active);
                if r < 4.5 {
                    failures.push(format!("{name}: {t} on active is {r:.2}:1"));
                }
            }
            // Effort badges in the sidebar: the color on a 14% tint of itself
            // (`draw_badge`), on any row.
            for (t, fg) in [("soft", p.soft), ("info", p.info), ("busy", p.busy), ("needs_input", p.needs_input)] {
                for (s, row) in [("sidebar", p.sidebar_bg), ("hover", p.sidebar_hover), ("active", p.sidebar_active)] {
                    let r = contrast(fg, tint(row, fg, 0.14));
                    if r < 4.5 {
                        failures.push(format!("{name}: {t} badge on {s} is {r:.2}:1"));
                    }
                }
            }
            // The fleet panel's RUNNING pills: lime on a 12% tint of itself.
            for (s, row) in [("sidebar", p.sidebar_bg), ("hover", p.sidebar_hover), ("active", p.sidebar_active)] {
                let r = contrast(p.lime, tint(row, p.lime, 0.12));
                if r < 4.5 {
                    failures.push(format!("{name}: lime pill on {s} is {r:.2}:1"));
                }
            }
            // Normal text in the terminal: the eight base colors programs
            // print in, other than the one meant for the background (black
            // in dark, white in light).
            let skip = if std::ptr::eq(p, &DARK) { 0 } else { 7 };
            for (i, c) in p.ansi[..8].iter().enumerate() {
                let r = contrast(rgb(*c), rgb(p.bg));
                if i != skip && r < 3.0 {
                    failures.push(format!("{name}: ANSI {i} on terminal is {r:.2}:1"));
                }
            }
            assert!(failures.is_empty(), "{}", failures.join("\n"));
        }
    }
}
