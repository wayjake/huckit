//! Painting a terminal grid with egui.
//!
//! Runs of plain ASCII in one style become a single text shape. Every other
//! character is placed on its own cell, so a fallback glyph with a different
//! advance can't push the rest of the row out of alignment. Box-drawing
//! characters are drawn as lines so borders join up across cells.

use alacritty_terminal::index::Point;
use alacritty_terminal::term::Term;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::color::Colors;
use alacritty_terminal::vte::ansi::{Color, CursorShape, NamedColor};
use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{
    Align2, Color32, FontFamily, FontId, Painter, Pos2, Rect, Shape, Stroke, Vec2, epaint,
};

use crate::session::Listener;
use crate::theme;

pub const BOLD_FAMILY: &str = "mono-bold";

#[derive(Clone, Debug)]
pub struct Metrics {
    pub ppp: f32,
    pub cell_w: f32,
    pub cell_h: f32,
    pub regular: FontId,
    pub bold: FontId,
    // Extra space after each glyph, so a run of text advances by exactly
    // `cell_w`. Without it the text advances by the font's own (unsnapped)
    // width, and it drifts away from the cursor and the backgrounds.
    regular_spacing: f32,
    bold_spacing: f32,
}

impl Metrics {
    pub fn new(ctx: &eframe::egui::Context, font_size: f32) -> Metrics {
        let regular = FontId::monospace(font_size);
        let bold = FontId::new(font_size, FontFamily::Name(BOLD_FAMILY.into()));
        let ppp = ctx.pixels_per_point();
        let (w, h, bold_w) = ctx.fonts_mut(|f| {
            (f.glyph_width(&regular, 'M'), f.row_height(&regular), f.glyph_width(&bold, 'M'))
        });
        // Snap cells to whole physical pixels so columns stay crisp.
        let snap = |v: f32| (v * ppp).round() / ppp;
        let cell_w = snap(w);
        Metrics {
            ppp,
            cell_w,
            cell_h: snap(h).max(1.0),
            regular,
            bold,
            regular_spacing: cell_w - w,
            bold_spacing: cell_w - bold_w,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Style {
    fg: Color32,
    bold: bool,
}

struct TextRun {
    style: Style,
    x: f32,
    y: f32,
    text: String,
}

pub struct Frame<'a> {
    pub painter: &'a Painter,
    pub origin: Pos2,
    pub metrics: &'a Metrics,
    pub focused: bool,
}

fn resolve(color: Color, colors: &Colors) -> Color32 {
    let idx = match color {
        Color::Spec(rgb) => return Color32::from_rgb(rgb.r, rgb.g, rgb.b),
        Color::Named(named) => named as usize,
        Color::Indexed(i) => i as usize,
    };
    match colors[idx] {
        Some(rgb) => Color32::from_rgb(rgb.r, rgb.g, rgb.b),
        None => theme::rgb(theme::palette(idx)),
    }
}

/// Bold text in one of the eight base colors is drawn with the bright one.
fn brighten(color: Color) -> Color {
    match color {
        Color::Named(n) if (n as usize) < 8 => Color::Indexed(n as u8 + 8),
        Color::Indexed(i) if i < 8 => Color::Indexed(i + 8),
        other => other,
    }
}

pub fn paint(frame: &Frame, term: &Term<Listener>) {
    let m = frame.metrics;
    let painter = frame.painter;
    let content = term.renderable_content();
    let colors = content.colors;
    let offset = content.display_offset as i32;
    let selection = content.selection;
    let cursor = content.cursor;
    let default_bg = resolve(Color::Named(NamedColor::Background), colors);
    let cursor_color = theme::rgb(theme::cursor());
    let block_cursor = frame.focused && cursor.shape == CursorShape::Block;

    // Backgrounds are merged into runs and emitted when a run ends, which can
    // be after glyphs on top of them were drawn. Reserve a slot underneath
    // everything and fill it at the end.
    let bg_slot = painter.add(Shape::Noop);
    let bg_shapes = std::cell::RefCell::new(Vec::<Shape>::new());

    let mut run: Option<TextRun> = None;
    let mut bg_run: Option<(f32, f32, f32, Color32)> = None; // x0, x1, y, color
    let mut current_row = i32::MIN;

    let flush_text = |run: &mut Option<TextRun>| {
        if let Some(r) = run.take() {
            let (font_id, extra_letter_spacing) = if r.style.bold {
                (m.bold.clone(), m.bold_spacing)
            } else {
                (m.regular.clone(), m.regular_spacing)
            };
            let format = TextFormat { font_id, color: r.style.fg, extra_letter_spacing, ..Default::default() };
            let galley = painter.layout_job(LayoutJob::single_section(r.text.trim_end().to_owned(), format));
            painter.galley(Pos2::new(r.x, r.y), galley, r.style.fg);
        }
    };
    let flush_bg = |bg_run: &mut Option<(f32, f32, f32, Color32)>| {
        if let Some((x0, x1, y, color)) = bg_run.take() {
            bg_shapes.borrow_mut().push(Shape::rect_filled(
                Rect::from_min_max(Pos2::new(x0, y), Pos2::new(x1, y + m.cell_h)),
                0.0,
                color,
            ));
        }
    };

    for indexed in content.display_iter {
        let point = indexed.point;
        let cell = indexed.cell;
        let row = point.line.0 + offset;
        if row != current_row {
            flush_text(&mut run);
            flush_bg(&mut bg_run);
            current_row = row;
        }
        if cell.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
            continue;
        }

        let flags = cell.flags;
        let bold = flags.contains(Flags::BOLD);
        let mut fg = resolve(if bold { brighten(cell.fg) } else { cell.fg }, colors);
        let mut bg = resolve(cell.bg, colors);
        if flags.contains(Flags::DIM) {
            fg = fg.gamma_multiply(0.66);
        }
        if flags.contains(Flags::INVERSE) {
            std::mem::swap(&mut fg, &mut bg);
        }
        if flags.contains(Flags::HIDDEN) {
            fg = bg;
        }
        if selection.is_some_and(|s| s.contains(Point::new(point.line, point.column))) {
            bg = theme::selection();
        }
        if block_cursor && point == cursor.point {
            bg = cursor_color;
            fg = default_bg;
        }

        let cells = if flags.contains(Flags::WIDE_CHAR) { 2.0 } else { 1.0 };
        let x = frame.origin.x + point.column.0 as f32 * m.cell_w;
        let y = frame.origin.y + row as f32 * m.cell_h;
        let x_end = x + cells * m.cell_w;

        // Backgrounds, merged along the row.
        match &mut bg_run {
            Some((_, x1, _, color)) if *color == bg && (*x1 - x).abs() < 0.01 => *x1 = x_end,
            _ => {
                flush_bg(&mut bg_run);
                if bg != default_bg {
                    bg_run = Some((x, x_end, y, bg));
                }
            }
        }

        let c = cell.c;
        let style = Style { fg, bold };
        let blank = c == ' ' || c == '\0' || flags.contains(Flags::HIDDEN);

        if blank {
            // Spaces can ride along inside a run of the same style.
            if let Some(r) = &mut run
                && r.style == style
            {
                r.text.push(' ');
            } else {
                flush_text(&mut run);
            }
        } else if c.is_ascii() && cell.zerowidth().is_none() {
            match &mut run {
                Some(r) if r.style == style => r.text.push(c),
                _ => {
                    flush_text(&mut run);
                    run = Some(TextRun { style, x, y, text: c.to_string() });
                }
            }
        } else {
            flush_text(&mut run);
            let rect = Rect::from_min_size(Pos2::new(x, y), Vec2::new(cells * m.cell_w, m.cell_h));
            if !draw_box_char(painter, c, rect, fg, bold) {
                let mut text = c.to_string();
                if let Some(extra) = cell.zerowidth() {
                    text.extend(extra);
                }
                let font = if bold { m.bold.clone() } else { m.regular.clone() };
                painter.text(rect.center_top(), Align2::CENTER_TOP, text, font, fg);
            }
        }

        if flags.intersects(Flags::ALL_UNDERLINES) {
            let uy = y + m.cell_h - 1.5;
            painter.line_segment([Pos2::new(x, uy), Pos2::new(x_end, uy)], Stroke::new(1.0, fg));
        }
        if flags.contains(Flags::STRIKEOUT) {
            let sy = y + m.cell_h * 0.55;
            painter.line_segment([Pos2::new(x, sy), Pos2::new(x_end, sy)], Stroke::new(1.0, fg));
        }
    }
    flush_text(&mut run);
    flush_bg(&mut bg_run);
    painter.set(bg_slot, Shape::Vec(bg_shapes.into_inner()));

    // Cursor shapes other than a focused block are drawn on top.
    let row = cursor.point.line.0 + offset;
    if row >= 0 && cursor.shape != CursorShape::Hidden && !block_cursor {
        let x = frame.origin.x + cursor.point.column.0 as f32 * m.cell_w;
        let y = frame.origin.y + row as f32 * m.cell_h;
        let rect = Rect::from_min_size(Pos2::new(x, y), Vec2::new(m.cell_w, m.cell_h));
        let shape = if frame.focused { cursor.shape } else { CursorShape::HollowBlock };
        match shape {
            CursorShape::Beam => {
                painter.rect_filled(Rect::from_min_size(rect.min, Vec2::new(2.0, m.cell_h)), 0.0, cursor_color)
            }
            CursorShape::Underline => painter.rect_filled(
                Rect::from_min_max(Pos2::new(rect.min.x, rect.max.y - 2.0), rect.max),
                0.0,
                cursor_color,
            ),
            _ => painter.rect_stroke(
                rect.shrink(0.5),
                0.0,
                Stroke::new(1.0, cursor_color),
                epaint::StrokeKind::Inside,
            ),
        };
    }
}

/// Draw box-drawing and block characters as geometry. Returns false for
/// characters we leave to the font.
fn draw_box_char(painter: &Painter, c: char, rect: Rect, color: Color32, bold: bool) -> bool {
    // (up, down, left, right, heavy)
    let lines = match c {
        '─' => (false, false, true, true, false),
        '━' => (false, false, true, true, true),
        '│' => (true, true, false, false, false),
        '┃' => (true, true, false, false, true),
        '┌' => (false, true, false, true, false),
        '┐' => (false, true, true, false, false),
        '└' => (true, false, false, true, false),
        '┘' => (true, false, true, false, false),
        '├' => (true, true, false, true, false),
        '┤' => (true, true, true, false, false),
        '┬' => (false, true, true, true, false),
        '┴' => (true, false, true, true, false),
        '┼' => (true, true, true, true, false),
        '╭' | '╮' | '╯' | '╰' => return draw_round_corner(painter, c, rect, color),
        c if quadrants(c).is_some() => {
            let bits = quadrants(c).unwrap_or(0);
            let (min, mid, max) = (rect.min, rect.center(), rect.max);
            let parts = [
                (1, Rect::from_min_max(min, mid)),
                (2, Rect::from_min_max(Pos2::new(mid.x, min.y), Pos2::new(max.x, mid.y))),
                (4, Rect::from_min_max(Pos2::new(min.x, mid.y), Pos2::new(mid.x, max.y))),
                (8, Rect::from_min_max(mid, max)),
            ];
            for (bit, part) in parts {
                if bits & bit != 0 {
                    painter.rect_filled(part, 0.0, color);
                }
            }
            return true;
        }
        _ => return false,
    };
    let (up, down, left, right, heavy) = lines;
    let stroke = Stroke::new(if heavy || bold { 2.0 } else { 1.0 }, color);
    let center = rect.center();
    // Extend half a stroke past the center so the arms meet without a notch.
    let half = stroke.width / 2.0;
    if left || right {
        let x0 = if left { rect.min.x } else { center.x - half };
        let x1 = if right { rect.max.x } else { center.x + half };
        painter.line_segment([Pos2::new(x0, center.y), Pos2::new(x1, center.y)], stroke);
    }
    if up || down {
        let y0 = if up { rect.min.y } else { center.y - half };
        let y1 = if down { rect.max.y } else { center.y + half };
        painter.line_segment([Pos2::new(center.x, y0), Pos2::new(center.x, y1)], stroke);
    }
    true
}

/// Block characters made of cell quarters: 1 upper-left, 2 upper-right,
/// 4 lower-left, 8 lower-right.
fn quadrants(c: char) -> Option<u8> {
    Some(match c {
        '▘' => 1,
        '▝' => 2,
        '▀' => 3,
        '▖' => 4,
        '▌' => 5,
        '▞' => 6,
        '▛' => 7,
        '▗' => 8,
        '▚' => 9,
        '▐' => 10,
        '▜' => 11,
        '▄' => 12,
        '▙' => 13,
        '▟' => 14,
        '█' => 15,
        _ => return None,
    })
}

fn draw_round_corner(painter: &Painter, c: char, rect: Rect, color: Color32) -> bool {
    let center = rect.center();
    let r = (rect.width().min(rect.height()) / 2.0).min(6.0);
    // Each corner joins two edges of the cell through the center.
    let (vertical_end, horizontal_end, dy, dx) = match c {
        '╭' => (rect.max.y, rect.max.x, 1.0, 1.0),
        '╮' => (rect.max.y, rect.min.x, 1.0, -1.0),
        '╯' => (rect.min.y, rect.min.x, -1.0, -1.0),
        _ => (rect.min.y, rect.max.x, -1.0, 1.0), // '╰'
    };
    let stroke = Stroke::new(1.0, color);
    let start = Pos2::new(center.x, center.y + dy * r);
    let end = Pos2::new(center.x + dx * r, center.y);
    painter.line_segment([Pos2::new(center.x, vertical_end), start], stroke);
    painter.add(Shape::QuadraticBezier(epaint::QuadraticBezierShape::from_points_stroke(
        [start, center, end],
        false,
        Color32::TRANSPARENT,
        stroke,
    )));
    painter.line_segment([end, Pos2::new(horizontal_end, center.y)], stroke);
    true
}
