//! Drawing the editor. Everything clickable records where it was drawn in
//! `App::hit`, so the mouse handlers can find it.

use std::path::{Path, PathBuf};
use std::time::Duration;

use ratatui::Frame;
use ratatui::buffer::Buffer as Cells;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Color, Modifier, Style};
use unicode_width::UnicodeWidthStr;

use super::buffer::{Pos, char_width, display_col};
use super::changes::{self, Changes, Mark, Status};
use super::files::{age, human_size};
use super::highlight::{self, Kind};
use super::vim::Mode;
use super::{App, Button, Tone, View};

const BAR: Color = Color::Rgb(0x1a, 0x1d, 0x23);
const PANEL: Color = Color::Rgb(0x0f, 0x10, 0x14);
const SELECTION: Color = Color::Rgb(0x33, 0x3d, 0x52);
const MATCH: Color = Color::Rgb(0x4a, 0x41, 0x26);
const MUTED: Color = Color::Rgb(0x6b, 0x72, 0x80);
const FAINT: Color = Color::Rgb(0x3e, 0x44, 0x51);
const TEXT: Color = Color::Rgb(0xd8, 0xdb, 0xe2);
const ACCENT: Color = Color::Rgb(0xd9, 0x77, 0x57);
const FOLDER: Color = Color::Rgb(0x7c, 0xc5, 0xff);
const WARN: Color = Color::Rgb(0xe5, 0xc0, 0x7b);
const ERROR: Color = Color::Rgb(0xff, 0x7a, 0x85);
const GOOD: Color = Color::Rgb(0x98, 0xc3, 0x79);
/// Behind lines changed since the base branch.
const ADDED_BG: Color = Color::Rgb(0x1a, 0x29, 0x1d);
const MODIFIED_BG: Color = Color::Rgb(0x2a, 0x26, 0x18);

fn status_color(status: Status) -> Color {
    match status {
        Status::Added => GOOD,
        Status::Modified => WARN,
        Status::Deleted => ERROR,
    }
}

/// The review's changes, once git has said.
fn review_changes(app: &App) -> Option<&Changes> {
    app.review.as_ref().and_then(|r| r.changes.as_ref())
}

/// "vs main · 3 changed", for a header.
fn review_label(changes: &Changes) -> String {
    let deleted = changes.deleted();
    let what = match (changes.files.len() - deleted, deleted) {
        (0, 0) => "no changes".to_string(),
        (n, 0) => format!("{n} changed"),
        (0, d) => format!("{d} deleted"),
        (n, d) => format!("{n} changed, {d} deleted"),
    };
    format!("vs {} · {what}", changes.base.name)
}

fn kind_style(kind: Kind) -> Style {
    let fg = |r, g, b| Style::new().fg(Color::Rgb(r, g, b));
    match kind {
        Kind::Keyword => fg(0xc6, 0x78, 0xdd),
        Kind::Type => fg(0xe5, 0xc0, 0x7b),
        Kind::Function => fg(0x61, 0xaf, 0xef),
        Kind::String => fg(0x98, 0xc3, 0x79),
        Kind::Number | Kind::Constant => fg(0xd1, 0x9a, 0x66),
        Kind::Comment => fg(0x6b, 0x72, 0x80).add_modifier(Modifier::ITALIC),
        Kind::Attr => fg(0x56, 0xb6, 0xc2),
        Kind::Tag => fg(0xe0, 0x6c, 0x75),
        Kind::Heading => fg(0x61, 0xaf, 0xef).add_modifier(Modifier::BOLD),
    }
}

/// `~/Work/x` for paths under home.
fn tildify(path: &Path) -> String {
    if let Some(home) = std::env::var_os("HOME")
        && let Ok(rest) = path.strip_prefix(&home)
    {
        return if rest.as_os_str().is_empty() { "~".into() } else { format!("~/{}", rest.display()) };
    }
    path.display().to_string()
}

/// Write `text` at (x, y), clipped to `max` cells. Returns the cells used.
fn put(buf: &mut Cells, x: u16, y: u16, text: &str, max: u16, style: Style) -> u16 {
    if max == 0 {
        return 0;
    }
    let (end, _) = buf.set_stringn(x, y, text, max as usize, style);
    end - x
}

fn fill(buf: &mut Cells, r: Rect, bg: Color) {
    buf.set_style(r, Style::new().bg(bg));
}

/// Shorten to `max` cells with an ellipsis.
fn ellipsize(s: &str, max: usize) -> String {
    if s.width() <= max {
        return s.to_string();
    }
    let mut out = String::new();
    let mut w = 0;
    for c in s.chars() {
        let cw = unicode_width::UnicodeWidthChar::width(c).unwrap_or(1);
        if w + cw + 1 > max {
            break;
        }
        out.push(c);
        w += cw;
    }
    out.push('…');
    out
}

pub fn render(app: &mut App, f: &mut Frame) {
    let area = f.area();
    app.hit.buttons.clear();
    app.hit.crumbs.clear();
    app.hit.toggle = Rect::default();
    app.hit.header_path = Rect::default();
    if area.height < 3 || area.width < 10 {
        return;
    }
    if app.view == View::Editor && app.doc.is_some() {
        editor(app, f, area);
    } else {
        listing(app, f, area);
    }
}

// ---- listing -----------------------------------------------------------

fn listing(app: &mut App, f: &mut Frame, area: Rect) {
    let buf = f.buffer_mut();
    let header = Rect { height: 1, ..area };
    let status = Rect { y: area.y + area.height - 1, height: 1, ..area };
    let list = Rect { y: area.y + 1, height: area.height - 2, ..area };
    app.hit.list = list;
    fill(buf, header, BAR);
    fill(buf, status, BAR);

    // Breadcrumbs: each part of the path opens that folder.
    let dir = app.listing.dir.clone();
    let shown = tildify(&dir);
    let mut x = header.x + 1;
    let mut parts: Vec<(String, PathBuf)> = Vec::new();
    {
        let mut acc = PathBuf::new();
        let home = std::env::var_os("HOME").map(PathBuf::from);
        for comp in dir.components() {
            acc.push(comp);
            if home.as_deref() == Some(acc.as_path()) {
                parts.clear();
                parts.push(("~".into(), acc.clone()));
                continue;
            }
            let name = comp.as_os_str().to_string_lossy().into_owned();
            if name == "/" {
                parts.push(("/".into(), acc.clone()));
            } else {
                parts.push((name, acc.clone()));
            }
        }
    }
    let right = format!(
        "{}{}{} ",
        review_changes(app).map(|c| format!("{} · ", review_label(c))).unwrap_or_default(),
        if app.show_hidden { "hidden shown · " } else { "" },
        count_label(&app.listing.entries)
    );
    let room = header.width.saturating_sub(right.width() as u16 + 2);
    if shown.width() as u16 > room {
        put(buf, x, header.y, &ellipsize(&shown, room as usize), room, Style::new().fg(TEXT).bg(BAR));
    } else {
        let n = parts.len();
        for (i, (name, path)) in parts.into_iter().enumerate() {
            let last = i + 1 == n;
            let style = if last { Style::new().fg(TEXT).bg(BAR).add_modifier(Modifier::BOLD) } else { Style::new().fg(MUTED).bg(BAR) };
            let w = put(buf, x, header.y, &name, room, style);
            app.hit.crumbs.push((Rect::new(x, header.y, w, 1), path));
            x += w;
            if !last && name != "/" {
                x += put(buf, x, header.y, "/", 1, Style::new().fg(FAINT).bg(BAR));
            }
        }
    }
    let rw = right.width() as u16;
    put(buf, (header.x + header.width).saturating_sub(rw), header.y, &right, rw, Style::new().fg(MUTED).bg(BAR));

    // Rows: name, size, age.
    let sel = app.listing.selected;
    let h = list.height as usize;
    if app.list_follow {
        if sel < app.listing.scroll {
            app.listing.scroll = sel;
        } else if sel >= app.listing.scroll + h {
            app.listing.scroll = sel + 1 - h;
        }
        app.list_follow = false;
    }
    app.listing.scroll = app.listing.scroll.min(app.listing.len().saturating_sub(h));
    let meta_w: u16 = 20;
    let name_w = list.width.saturating_sub(meta_w + 3);
    let current = app.doc.as_ref().map(|d| d.path.clone());
    for i in 0..h {
        let row = app.listing.scroll + i;
        if row >= app.listing.len() {
            break;
        }
        let y = list.y + i as u16;
        let selected = row == sel;
        let bg = if selected { SELECTION } else { Color::Reset };
        fill(buf, Rect::new(list.x, y, list.width, 1), bg);
        let base = Style::new().bg(bg);
        match app.listing.entry(row) {
            None => {
                put(buf, list.x + 2, y, "..", name_w, base.fg(MUTED));
            }
            Some(e) => {
                let changes = review_changes(app);
                let status = changes.and_then(|c| c.status(&e.path));
                let changed_dir = e.is_dir && changes.is_some_and(|c| c.dirs.contains(&e.path));
                let (name, style) = if e.is_dir {
                    (format!("{}/", e.name), base.fg(FOLDER).add_modifier(Modifier::BOLD))
                } else if let Some(status) = status {
                    (e.name.clone(), base.fg(status_color(status)))
                } else if current.as_ref() == Some(&e.path) {
                    (e.name.clone(), base.fg(ACCENT))
                } else if e.name.starts_with('.') {
                    (e.name.clone(), base.fg(MUTED))
                } else {
                    (e.name.clone(), base.fg(TEXT))
                };
                let w = put(buf, list.x + 2, y, &ellipsize(&name, name_w as usize), name_w, style);
                if let Some(status) = status {
                    put(buf, list.x + 2 + w + 1, y, status.letter(), name_w.saturating_sub(w + 1), base.fg(status_color(status)));
                } else if changed_dir {
                    put(buf, list.x + 2 + w + 1, y, "•", name_w.saturating_sub(w + 1), base.fg(WARN));
                }
                let size = if e.is_dir { String::new() } else { human_size(e.size) };
                let meta = format!("{size:>8}  {:>9}", age(e.modified));
                let mw = meta.width() as u16;
                if mw + 2 < list.width.saturating_sub(name_w) {
                    put(buf, list.x + list.width - mw - 1, y, &meta, mw, base.fg(MUTED));
                }
            }
        }
    }
    if app.listing.len() <= app.listing.has_parent() as usize {
        put(buf, list.x + 2, list.y + app.listing.has_parent() as u16, "(empty folder)", list.width, Style::new().fg(MUTED));
    }

    // Status line.
    let back = app.doc.as_ref().map(|d| format!("  esc back to {}", d.name())).unwrap_or_default();
    let next = if app.review.is_some() { "  ⌘J next change" } else { "" };
    let hints = format!(" ↑↓ move  ↵ open  ← up  type to jump  . hidden{next}{back}  ⌃Q quit");
    status_line(app, buf, status, &hints, "");
}

fn count_label(entries: &[super::files::Entry]) -> String {
    let dirs = entries.iter().filter(|e| e.is_dir).count();
    let files = entries.len() - dirs;
    let plural = |n: usize, w: &str| format!("{n} {w}{}", if n == 1 { "" } else { "s" });
    format!("{}, {}", plural(dirs, "folder"), plural(files, "file"))
}

// ---- editor ------------------------------------------------------------

fn editor(app: &mut App, f: &mut Frame, area: Rect) {
    let header = Rect { height: 1, ..area };
    let status = Rect { y: area.y + area.height - 1, height: 1, ..area };
    let body = Rect { y: area.y + 1, height: area.height - 2, ..area };
    app.hit.body = body;

    let show_tree = app.tree_visible && body.width >= 40;
    let tree_w = if show_tree { app.tree_width.clamp(12, body.width / 2) } else { 0 };
    let text = Rect { width: body.width - if show_tree { tree_w + 1 } else { 0 }, ..body };
    let tree = Rect { x: text.x + text.width + 1, width: tree_w, ..body };
    app.hit.text = text;
    app.hit.tree = if show_tree { tree } else { Rect::default() };
    app.hit.divider = show_tree.then_some(text.x + text.width);

    let doc = app.doc.as_mut().unwrap();
    let lines = doc.buffer.lines.len();
    let gutter = (lines.to_string().len().max(3) + 2) as u16;
    app.hit.gutter = gutter;
    let text_w = text.width.saturating_sub(gutter) as usize;
    let text_h = text.height as usize;

    // Keep the cursor on screen after keyboard moves.
    let cursor = doc.buffer.cursor;
    let cursor_x = display_col(&doc.buffer.lines[cursor.line], cursor.col);
    if app.follow {
        if cursor.line < doc.scroll_y {
            doc.scroll_y = cursor.line;
        } else if cursor.line >= doc.scroll_y + text_h {
            doc.scroll_y = cursor.line + 1 - text_h;
        }
        if cursor_x < doc.scroll_x {
            doc.scroll_x = cursor_x.saturating_sub(8);
        } else if text_w > 0 && cursor_x >= doc.scroll_x + text_w {
            doc.scroll_x = cursor_x + 8 - text_w.min(cursor_x + 8);
        }
        app.follow = false;
    }
    doc.scroll_y = doc.scroll_y.min(lines.saturating_sub(1));

    let buf = f.buffer_mut();
    fill(buf, header, BAR);
    fill(buf, status, BAR);

    // Header: the file's path (click for its folder), and the tree toggle.
    let rel = doc.path.strip_prefix(&app.root).map(|p| p.display().to_string()).unwrap_or_else(|_| tildify(&doc.path));
    let toggle = if show_tree { " files › " } else { " ‹ files " };
    let tw = toggle.width() as u16;
    let vs = app.review.as_ref().and_then(|r| r.changes.as_ref()).map(|c| format!("  vs {}", c.base.name)).unwrap_or_default();
    let room = header.width.saturating_sub(tw + 4);
    let mut x = header.x + 1;
    let pw = put(buf, x, header.y, &ellipsize(&rel, room as usize), room, Style::new().fg(TEXT).bg(BAR).add_modifier(Modifier::BOLD));
    app.hit.header_path = Rect::new(x, header.y, pw, 1);
    x += pw;
    if doc.buffer.dirty() {
        x += put(buf, x, header.y, " ●", 2, Style::new().fg(ACCENT).bg(BAR));
    } else if doc.read_only.is_some() {
        x += put(buf, x, header.y, " read-only", 10, Style::new().fg(MUTED).bg(BAR));
    }
    // What the marks compare with, so a wrong guess shows.
    let before_toggle = (header.x + header.width).saturating_sub(tw + 1);
    let left = if show_tree { tree.x.saturating_sub(1) } else { before_toggle };
    if !vs.is_empty() && x + (vs.width() as u16) < left {
        put(buf, x, header.y, &vs, vs.width() as u16, Style::new().fg(MUTED).bg(BAR));
    }
    if show_tree {
        let root = app.root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "/".into());
        let rw = tree.width.saturating_sub(tw + 1);
        put(buf, tree.x, header.y, &ellipsize(&format!("{root}/"), rw as usize), rw, Style::new().fg(MUTED).bg(BAR));
    }
    let tx = header.x + header.width - tw;
    put(buf, tx, header.y, toggle, tw, Style::new().fg(TEXT).bg(SELECTION));
    app.hit.toggle = Rect::new(tx, header.y, tw, 1);

    // Text.
    let sel = app.vim.as_ref().and_then(|v| v.selection(&doc.buffer)).or(doc.buffer.selection());
    let query = app.find.clone().filter(|q| !q.is_empty());
    let read_only_empty = doc.read_only.is_some() && doc.buffer.lines.len() == 1 && doc.buffer.lines[0].is_empty();
    let hunks = app.review.as_ref().map(|r| r.hunks.as_slice()).unwrap_or_default();
    for row in 0..text_h {
        let i = doc.scroll_y + row;
        let y = text.y + row as u16;
        if i >= lines {
            break;
        }
        let num = format!("{:>w$} ", i + 1, w = gutter as usize - 2);
        let mark = changes::mark(hunks, i, lines);
        let num_style = match mark {
            _ if i == cursor.line => Style::new().fg(TEXT),
            Some(Mark::Added) => Style::new().fg(GOOD),
            Some(Mark::Modified) => Style::new().fg(WARN),
            _ => Style::new().fg(FAINT),
        };
        put(buf, text.x, y, &num, gutter, num_style);
        // The mark sits in the space after the number.
        let (bar, bar_color) = match mark {
            Some(Mark::Added) => ("▎", GOOD),
            Some(Mark::Modified) => ("▎", WARN),
            Some(Mark::RemovedAbove) => ("▔", ERROR),
            Some(Mark::RemovedBelow) => ("▁", ERROR),
            None => ("", FAINT),
        };
        put(buf, text.x + gutter - 2, y, bar, 1, Style::new().fg(bar_color));
        let tint = match mark {
            Some(Mark::Added) => Some(ADDED_BG),
            Some(Mark::Modified) => Some(MODIFIED_BG),
            _ => None,
        };
        if let Some(bg) = tint {
            fill(buf, Rect::new(text.x + gutter, y, text_w as u16, 1), bg);
        }
        let state = doc.state_at(i);
        let line = &doc.buffer.lines[i];
        let (spans, _) = highlight::line(doc.lang, line, state);
        let sel_cols = sel.and_then(|(s, e)| line_range(i, s, e, line.chars().count()));
        let matches = query.as_deref().map(|q| find_in_line(line, q)).unwrap_or_default();
        draw_line(
            buf,
            Rect::new(text.x + gutter, y, text_w as u16, 1),
            line,
            &spans,
            sel_cols,
            &matches,
            doc.scroll_x,
            sel.is_some_and(|(s, e)| i >= s.line && i < e.line),
        );
    }
    if read_only_empty && let Some(why) = &doc.read_only {
        let w = why.width() as u16;
        let x = text.x + text.width.saturating_sub(w) / 2;
        put(buf, x, text.y + text.height / 3, why, text.width, Style::new().fg(MUTED));
    }

    // Divider and tree.
    if show_tree {
        let dx = text.x + text.width;
        for y in body.y..body.y + body.height {
            put(buf, dx, y, "│", 1, Style::new().fg(FAINT));
        }
        fill(buf, tree, PANEL);
        let h = tree.height as usize;
        app.tree.scroll = app.tree.scroll.min(app.tree.rows.len().saturating_sub(h));
        for row in 0..h {
            let Some(r) = app.tree.rows.get(app.tree.scroll + row) else { break };
            let y = tree.y + row as u16;
            let current = r.path == doc.path;
            let bg = if current { SELECTION } else { PANEL };
            fill(buf, Rect::new(tree.x, y, tree.width, 1), bg);
            let marker = if !r.is_dir { "  " } else if r.expanded { "▾ " } else { "▸ " };
            let label = format!("{}{marker}{}", "  ".repeat(r.depth), r.name);
            let changes = app.review.as_ref().and_then(|r| r.changes.as_ref());
            let status = changes.and_then(|c| c.status(&r.path));
            let changed_dir = r.is_dir && changes.is_some_and(|c| c.dirs.contains(&r.path));
            // The status letter (or a dot for a folder with changes) at the right edge.
            let flag = match status {
                Some(s) => Some((s.letter(), status_color(s))),
                None if changed_dir => Some(("•", WARN)),
                None => None,
            };
            let flag_w = if flag.is_some() { 2 } else { 0 };
            let style = if r.is_dir {
                Style::new().fg(FOLDER)
            } else if let Some(s) = status {
                let st = Style::new().fg(status_color(s));
                if current { st.add_modifier(Modifier::BOLD) } else { st }
            } else if current {
                Style::new().fg(TEXT).add_modifier(Modifier::BOLD)
            } else if r.name.starts_with('.') {
                Style::new().fg(MUTED)
            } else {
                Style::new().fg(TEXT)
            };
            let room = tree.width.saturating_sub(1 + flag_w);
            put(buf, tree.x + 1, y, &ellipsize(&label, room as usize), room, style.bg(bg));
            if let Some((letter, color)) = flag {
                put(buf, tree.x + tree.width - 2, y, letter, 1, Style::new().fg(color).bg(bg));
            }
        }
    }

    // Status: messages or hints on the left, position on the right.
    let pos = format!(
        "Ln {}, Col {}   {}{} ",
        cursor.line + 1,
        cursor_x + 1,
        doc.lang.name,
        if doc.eol == "\r\n" { "  CRLF" } else { "" }
    );
    let pending = app.vim.as_ref().map(|v| v.pending()).filter(|p| !p.is_empty());
    let pos = match pending {
        Some(p) => format!("{p}   {pos}"),
        None => pos,
    };
    let next = if app.review.is_some() { "  ⌘J next change" } else { "" };
    let hints = match app.vim.as_ref() {
        None => format!(" ⌃S save  ⌃F find  ⌃Z undo{next}  ⌃B files  ⌃W close  ⌃Q quit"),
        Some(v) => match v.mode {
            Mode::Normal => format!(" {}   i insert  v select  :w save  :q quit  / find  u undo{next}  ⌘B files", v.mode_label()),
            Mode::Insert => format!(" {}   esc Normal mode  ⌘S save", v.mode_label()),
            _ => format!(" {}   d delete  y copy  c change  > indent  esc cancel", v.mode_label()),
        },
    };
    let changed = doc.changed_on_disk;
    let cursor_screen = (cursor.line >= doc.scroll_y && cursor.line < doc.scroll_y + text_h && cursor_x >= doc.scroll_x && cursor_x - doc.scroll_x < text_w)
        .then(|| Position::new(text.x + gutter + (cursor_x - doc.scroll_x) as u16, text.y + (cursor.line - doc.scroll_y) as u16));

    let buf = f.buffer_mut();
    // Vim's : line.
    if let Some(line) = app.vim.as_ref().and_then(|v| v.cmdline.clone()).filter(|_| app.prompt.is_none()) {
        let x = status.x + put(buf, status.x, status.y, ":", status.width, Style::new().fg(TEXT).bg(BAR));
        let w = put(buf, x, status.y, &line, status.width.saturating_sub(x - status.x), Style::new().fg(TEXT).bg(BAR));
        right_text(buf, status, &pos);
        f.set_cursor_position(Position::new(x + w, status.y));
        return;
    }
    if let Some(q) = app.find.clone().filter(|_| app.prompt.is_none()) {
        let vim = app.vim.is_some();
        let label = match (vim, app.search_forward()) {
            (false, _) => " Find: ",
            (true, true) => " /",
            (true, false) => " ?",
        };
        let mut x = status.x;
        x += put(buf, x, status.y, label, status.width, Style::new().fg(MUTED).bg(BAR));
        let qw = put(buf, x, status.y, &q, status.width.saturating_sub(x), Style::new().fg(TEXT).bg(BAR));
        let cursor_at = Position::new(x + qw, status.y);
        x += qw + 3;
        let keys = if vim { "↵ go  esc cancel" } else { "↵ next  ⇧↵ previous  esc done" };
        put(buf, x, status.y, keys, status.width.saturating_sub(x), Style::new().fg(FAINT).bg(BAR));
        right_text(buf, status, &pos);
        f.set_cursor_position(cursor_at);
        return;
    }
    if changed && app.prompt.is_none() && !fresh_message(app) {
        let warn = app.keys(
            " Changed on disk. ⌃R reloads it and drops your edits; ⌃S overwrites it.",
            " Changed on disk. :e! reloads it and drops your edits; :w overwrites it.",
        );
        put(buf, status.x, status.y, warn, status.width, Style::new().fg(WARN).bg(BAR));
        right_text(buf, status, &pos);
    } else {
        status_line(app, buf, status, &hints, &pos);
    }
    if app.prompt.is_none()
        && let Some(p) = cursor_screen
    {
        f.set_cursor_position(p);
    }
}

/// Whether a message was shown recently enough to still be up.
fn fresh_message(app: &App) -> bool {
    app.message.as_ref().is_some_and(|(_, at, _)| at.elapsed() < Duration::from_secs(4))
}

fn right_text(buf: &mut Cells, status: Rect, text: &str) {
    let w = text.width() as u16;
    if w < status.width {
        put(buf, status.x + status.width - w, status.y, text, w, Style::new().fg(MUTED).bg(BAR));
    }
}

/// The bottom line: the save prompt, a recent message, or the hints.
fn status_line(app: &mut App, buf: &mut Cells, status: Rect, hints: &str, right: &str) {
    if let Some(_after) = &app.prompt {
        let name = app.doc.as_ref().map(|d| d.name()).unwrap_or_default();
        let mut x = status.x;
        x += put(buf, x, status.y, &format!(" Save changes to {name}?  "), status.width, Style::new().fg(WARN).bg(BAR));
        for (label, b) in [(" Save (s) ", Button::Save), (" Don't save (d) ", Button::Discard), (" Cancel (esc) ", Button::Cancel)] {
            let style = if b == Button::Save {
                Style::new().fg(Color::Rgb(0x14, 0x16, 0x1b)).bg(ACCENT).add_modifier(Modifier::BOLD)
            } else {
                Style::new().fg(TEXT).bg(SELECTION)
            };
            let w = put(buf, x, status.y, label, status.width.saturating_sub(x - status.x), style);
            app.hit.buttons.push((Rect::new(x, status.y, w, 1), b));
            x += w + 1;
        }
        return;
    }
    if fresh_message(app) {
        let (text, _, tone) = app.message.as_ref().unwrap();
        let color = match tone {
            Tone::Info => GOOD,
            Tone::Warn => WARN,
            Tone::Error => ERROR,
        };
        put(buf, status.x, status.y, &format!(" {text}"), status.width, Style::new().fg(color).bg(BAR));
    } else {
        let room = status.width.saturating_sub(right.width() as u16 + 1);
        put(buf, status.x, status.y, hints, room, Style::new().fg(MUTED).bg(BAR));
    }
    right_text(buf, status, right);
}

/// The selected chars of line `i`, if the selection touches it.
fn line_range(i: usize, s: Pos, e: Pos, len: usize) -> Option<(usize, usize)> {
    if i < s.line || i > e.line {
        return None;
    }
    let from = if i == s.line { s.col } else { 0 };
    let to = if i == e.line { e.col } else { len };
    Some((from, to))
}

/// Char ranges where `query` occurs in `line`, matching case only when the
/// query has capitals (as `Buffer::find` does).
fn find_in_line(line: &str, query: &str) -> Vec<(usize, usize)> {
    let fold = !query.chars().any(char::is_uppercase);
    let norm = |s: &str| -> Vec<char> { if fold { s.chars().flat_map(char::to_lowercase).collect() } else { s.chars().collect() } };
    let hay = norm(line);
    let q = norm(query);
    if q.is_empty() || hay.len() != line.chars().count() || q.len() > hay.len() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut i = 0;
    while i + q.len() <= hay.len() {
        if hay[i..i + q.len()] == q[..] {
            out.push((i, i + q.len()));
            i += q.len();
        } else {
            i += 1;
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn draw_line(
    buf: &mut Cells,
    area: Rect,
    line: &str,
    spans: &[highlight::Span],
    sel: Option<(usize, usize)>,
    matches: &[(usize, usize)],
    scroll_x: usize,
    newline_selected: bool,
) {
    let n = line.chars().count();
    let mut kinds: Vec<Option<Kind>> = vec![None; n];
    for s in spans {
        for k in kinds.iter_mut().take(s.end.min(n)).skip(s.start) {
            *k = Some(s.kind);
        }
    }
    let width = area.width as usize;
    let mut at = 0;
    for (i, c) in line.chars().enumerate() {
        let w = char_width(c, at);
        let start = at;
        at += w;
        if start < scroll_x {
            continue;
        }
        if start + w > scroll_x + width {
            break;
        }
        let mut style = kinds[i].map(kind_style).unwrap_or(Style::new().fg(TEXT));
        if matches.iter().any(|&(s, e)| i >= s && i < e) {
            style = style.bg(MATCH);
        }
        if sel.is_some_and(|(s, e)| i >= s && i < e) {
            style = style.bg(SELECTION);
        }
        let x = area.x + (start - scroll_x) as u16;
        let symbol: String = match c {
            '\t' => " ".repeat(w),
            c if c.is_control() => {
                style = style.fg(FAINT);
                "·".into()
            }
            c => c.to_string(),
        };
        buf.set_stringn(x, area.y, &symbol, w, style);
    }
    // A selected line break shows as one selected cell past the end.
    if newline_selected && at >= scroll_x && at < scroll_x + width {
        let x = area.x + (at - scroll_x) as u16;
        buf.set_stringn(x, area.y, " ", 1, Style::new().bg(SELECTION));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_in_line() {
        assert_eq!(find_in_line("foo Foo foo", "foo"), [(0, 3), (4, 7), (8, 11)]);
        assert_eq!(find_in_line("foo Foo", "Foo"), [(4, 7)]);
        assert_eq!(find_in_line("", "x"), []);
    }

    #[test]
    fn selection_per_line() {
        let (s, e) = (Pos::new(1, 2), Pos::new(3, 1));
        assert_eq!(line_range(0, s, e, 5), None);
        assert_eq!(line_range(1, s, e, 5), Some((2, 5)));
        assert_eq!(line_range(2, s, e, 4), Some((0, 4)));
        assert_eq!(line_range(3, s, e, 4), Some((0, 1)));
    }
}
