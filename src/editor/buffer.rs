//! The text of an open file, the cursor and selection, and undo. No UI here,
//! so it's tested on its own.
//!
//! Positions are (line, char index). Display columns, which differ from char
//! indexes for tabs and wide characters, come from [`display_col`] and
//! [`col_at_display`], used by both drawing and mouse hit-testing.

use std::time::{Duration, Instant};

use unicode_width::UnicodeWidthChar;

pub const TAB_WIDTH: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Pos {
    pub line: usize,
    pub col: usize,
}

impl Pos {
    pub fn new(line: usize, col: usize) -> Pos {
        Pos { line, col }
    }
}

/// How wide `c` is on screen when it starts at display column `at`.
pub fn char_width(c: char, at: usize) -> usize {
    match c {
        '\t' => TAB_WIDTH - at % TAB_WIDTH,
        c if c.is_control() => 1,
        c => c.width().unwrap_or(1),
    }
}

/// The display column where char `col` of `line` starts.
pub fn display_col(line: &str, col: usize) -> usize {
    let mut at = 0;
    for c in line.chars().take(col) {
        at += char_width(c, at);
    }
    at
}

/// The char boundary nearest to display column `x`: a click on the right half
/// of a character lands after it.
pub fn col_at_display(line: &str, x: usize) -> usize {
    let mut at = 0;
    for (i, c) in line.chars().enumerate() {
        let w = char_width(c, at);
        if x < at + w {
            // Measured from the middle of the clicked cell.
            return if (x - at) * 2 + 1 > w { i + 1 } else { i };
        }
        at += w;
    }
    line.chars().count()
}

fn byte_at(s: &str, col: usize) -> usize {
    s.char_indices().nth(col).map(|(b, _)| b).unwrap_or(s.len())
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum CharClass {
    Space,
    Word,
    Punct,
}

fn class(c: char) -> CharClass {
    if c.is_whitespace() {
        CharClass::Space
    } else if c.is_alphanumeric() || c == '_' {
        CharClass::Word
    } else {
        CharClass::Punct
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EditKind {
    Typing,
    Deleting,
    Other,
}

#[derive(Clone, Debug)]
struct Edit {
    id: u64,
    start: Pos,
    removed: String,
    inserted: String,
    cursor_before: Pos,
    anchor_before: Option<Pos>,
    cursor_after: Pos,
    kind: EditKind,
    at: Instant,
    /// Edits made between `begin_group` and `end_group` undo as one.
    group: Option<u64>,
}

/// Typing pauses longer than this start a new undo step.
const MERGE_WITHIN: Duration = Duration::from_millis(1200);

pub struct Buffer {
    pub lines: Vec<String>,
    pub cursor: Pos,
    /// The other end of the selection, when there is one.
    pub anchor: Option<Pos>,
    /// The display column up/down moves try to keep.
    pub want_col: Option<usize>,
    undo: Vec<Edit>,
    redo: Vec<Edit>,
    next_id: u64,
    saved_id: u64,
    /// The first line whose highlighting may be out of date.
    pub changed_from: usize,
    /// Indent with a tab character rather than spaces.
    pub tabs: bool,
    /// The undo group new edits join, if one is open.
    group: Option<u64>,
}

impl Buffer {
    pub fn new(text: &str) -> Buffer {
        let lines: Vec<String> = text.split('\n').map(str::to_string).collect();
        let tabs = lines.iter().filter(|l| l.starts_with('\t')).count()
            > lines.iter().filter(|l| l.starts_with("  ")).count();
        Buffer {
            lines,
            cursor: Pos::default(),
            anchor: None,
            want_col: None,
            undo: Vec::new(),
            redo: Vec::new(),
            next_id: 1,
            saved_id: 0,
            changed_from: 0,
            tabs,
            group: None,
        }
    }

    #[cfg(test)]
    pub fn text(&self) -> String {
        self.lines.join("\n")
    }

    fn state_id(&self) -> u64 {
        self.undo.last().map(|e| e.id).unwrap_or(0)
    }

    /// Changes with every edit, undo and redo.
    pub fn revision(&self) -> u64 {
        self.state_id()
    }

    pub fn dirty(&self) -> bool {
        self.state_id() != self.saved_id
    }

    pub fn mark_saved(&mut self) {
        self.saved_id = self.state_id();
    }

    /// Never matches, so the buffer reads as changed until the next save.
    pub fn mark_unsaved(&mut self) {
        self.saved_id = u64::MAX;
    }

    pub fn line_len(&self, line: usize) -> usize {
        self.lines.get(line).map(|l| l.chars().count()).unwrap_or(0)
    }

    pub fn end(&self) -> Pos {
        let last = self.lines.len() - 1;
        Pos::new(last, self.line_len(last))
    }

    pub fn clamp(&self, p: Pos) -> Pos {
        let line = p.line.min(self.lines.len() - 1);
        Pos::new(line, p.col.min(self.line_len(line)))
    }

    /// The selection as (start, end), if it isn't empty.
    pub fn selection(&self) -> Option<(Pos, Pos)> {
        let anchor = self.anchor?;
        if anchor == self.cursor {
            return None;
        }
        Some(if anchor < self.cursor { (anchor, self.cursor) } else { (self.cursor, anchor) })
    }

    pub fn text_in(&self, start: Pos, end: Pos) -> String {
        if start.line == end.line {
            let l = &self.lines[start.line];
            return l[byte_at(l, start.col)..byte_at(l, end.col)].to_string();
        }
        let mut out = String::new();
        let first = &self.lines[start.line];
        out.push_str(&first[byte_at(first, start.col)..]);
        for l in &self.lines[start.line + 1..end.line] {
            out.push('\n');
            out.push_str(l);
        }
        out.push('\n');
        let last = &self.lines[end.line];
        out.push_str(&last[..byte_at(last, end.col)]);
        out
    }

    pub fn selected_text(&self) -> Option<String> {
        self.selection().map(|(s, e)| self.text_in(s, e))
    }

    /// Replace `start..end` with `text` and return where the new text ends.
    /// Doesn't touch undo history.
    fn splice(&mut self, start: Pos, end: Pos, text: &str) -> Pos {
        let first = &self.lines[start.line];
        let head = first[..byte_at(first, start.col)].to_string();
        let last = &self.lines[end.line];
        let tail = last[byte_at(last, end.col)..].to_string();
        let mut new: Vec<String> = text.split('\n').map(str::to_string).collect();
        let end_line = start.line + new.len() - 1;
        let end_col = if new.len() == 1 {
            start.col + new[0].chars().count()
        } else {
            new.last().unwrap().chars().count()
        };
        new[0].insert_str(0, &head);
        new.last_mut().unwrap().push_str(&tail);
        self.lines.splice(start.line..=end.line, new);
        self.changed_from = self.changed_from.min(start.line);
        Pos::new(end_line, end_col)
    }

    /// Replace `start..end` with `text`, as one undoable step, and put the
    /// cursor after it.
    pub fn replace(&mut self, start: Pos, end: Pos, text: &str, kind: EditKind) {
        let (start, end) = (self.clamp(start), self.clamp(end));
        let removed = self.text_in(start, end);
        if removed.is_empty() && text.is_empty() {
            return;
        }
        let cursor_before = self.cursor;
        let anchor_before = self.anchor;
        let after = self.splice(start, end, text);
        self.cursor = after;
        self.anchor = None;
        self.want_col = None;
        self.redo.clear();

        let now = Instant::now();
        let saved = self.saved_id;
        if let Some(prev) = self.undo.last_mut()
            && kind != EditKind::Other
            && prev.kind == kind
            && prev.group == self.group
            && now.duration_since(prev.at) < MERGE_WITHIN
            && !text.contains('\n')
        {
            // One undo step for a run of typing, or of backspacing.
            let merged = match kind {
                EditKind::Typing if removed.is_empty() && prev.cursor_after == start => {
                    prev.inserted.push_str(text);
                    true
                }
                EditKind::Deleting if text.is_empty() && end == prev.start && prev.inserted.is_empty() => {
                    prev.removed.insert_str(0, &removed);
                    prev.start = start;
                    true
                }
                EditKind::Deleting if text.is_empty() && start == prev.start && prev.inserted.is_empty() => {
                    prev.removed.push_str(&removed);
                    true
                }
                _ => false,
            };
            if merged {
                prev.cursor_after = after;
                prev.at = now;
                // A step that was saved, then grew, isn't the saved state any more.
                if prev.id == saved {
                    prev.id = self.next_id;
                    self.next_id += 1;
                }
                return;
            }
        }
        self.undo.push(Edit {
            id: self.next_id,
            start,
            removed,
            inserted: text.to_string(),
            cursor_before,
            anchor_before,
            cursor_after: after,
            kind,
            at: now,
            group: self.group,
        });
        self.next_id += 1;
    }

    /// Edits from now until `end_group` undo and redo as one step: a vim
    /// change such as `cw` followed by what was typed.
    pub fn begin_group(&mut self) {
        self.group = Some(self.next_id);
        self.next_id += 1;
    }

    pub fn end_group(&mut self) {
        self.group = None;
    }

    fn end_of(start: Pos, text: &str) -> Pos {
        let mut parts = text.split('\n');
        let first = parts.next().unwrap_or("");
        let mut end = Pos::new(start.line, start.col + first.chars().count());
        for p in parts {
            end = Pos::new(end.line + 1, p.chars().count());
        }
        end
    }

    pub fn undo(&mut self) -> bool {
        self.group = None;
        let Some(first) = self.undo.pop() else { return false };
        let group = first.group;
        let mut edit = first;
        loop {
            let end = Self::end_of(edit.start, &edit.inserted);
            self.splice(edit.start, end, &edit.removed);
            self.cursor = edit.cursor_before;
            self.anchor = edit.anchor_before;
            self.redo.push(edit);
            match self.undo.last() {
                Some(next) if group.is_some() && next.group == group => edit = self.undo.pop().unwrap(),
                _ => break,
            }
        }
        self.want_col = None;
        true
    }

    pub fn redo(&mut self) -> bool {
        self.group = None;
        let Some(first) = self.redo.pop() else { return false };
        let group = first.group;
        let mut edit = first;
        loop {
            let end = Self::end_of(edit.start, &edit.removed);
            self.splice(edit.start, end, &edit.inserted);
            self.cursor = edit.cursor_after;
            self.undo.push(edit);
            match self.redo.last() {
                Some(next) if group.is_some() && next.group == group => edit = self.redo.pop().unwrap(),
                _ => break,
            }
        }
        self.anchor = None;
        self.want_col = None;
        true
    }

    // ---- editing ---------------------------------------------------------

    pub fn insert(&mut self, text: &str, kind: EditKind) {
        let (start, end) = self.selection().unwrap_or((self.cursor, self.cursor));
        self.replace(start, end, text, kind);
    }

    /// Enter: a new line indented like this one.
    pub fn newline(&mut self) {
        let line = &self.lines[self.cursor.line];
        let indent: String = line.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
        let indent: String = indent.chars().take(self.cursor.col).collect();
        self.insert(&format!("\n{indent}"), EditKind::Other);
    }

    fn indent_unit(&self) -> String {
        if self.tabs { "\t".into() } else { " ".repeat(TAB_WIDTH) }
    }

    /// Tab: indent the selected lines, or insert indentation at the cursor.
    pub fn tab(&mut self) {
        if let Some((s, e)) = self.selection()
            && s.line != e.line
        {
            self.indent_lines(true);
            return;
        }
        if self.tabs {
            self.insert("\t", EditKind::Typing);
        } else {
            let at = display_col(&self.lines[self.cursor.line], self.cursor.col);
            self.insert(&" ".repeat(TAB_WIDTH - at % TAB_WIDTH), EditKind::Typing);
        }
    }

    /// Shift+Tab, or Tab over a multi-line selection.
    pub fn indent_lines(&mut self, indent: bool) {
        let (s, e) = self.selection().unwrap_or((self.cursor, self.cursor));
        let last = if e.line > s.line && e.col == 0 { e.line - 1 } else { e.line };
        let unit = self.indent_unit();
        let mut new = Vec::new();
        for l in &self.lines[s.line..=last] {
            if indent {
                new.push(if l.is_empty() { String::new() } else { format!("{unit}{l}") });
            } else {
                let strip = if l.starts_with('\t') {
                    1
                } else {
                    l.chars().take(TAB_WIDTH).take_while(|c| *c == ' ').count()
                };
                new.push(l.chars().skip(strip).collect());
            }
        }
        let old_text = self.lines[s.line..=last].join("\n");
        let new_text = new.join("\n");
        if old_text == new_text {
            return;
        }
        let had_selection = self.selection().is_some();
        let end = Pos::new(last, self.line_len(last));
        self.replace(Pos::new(s.line, 0), end, &new_text, EditKind::Other);
        // Keep the lines selected, so Tab can be pressed again.
        if had_selection {
            self.anchor = Some(Pos::new(s.line, 0));
            self.cursor = Pos::new(last, self.line_len(last));
        }
    }

    pub fn backspace(&mut self) {
        if let Some((s, e)) = self.selection() {
            self.replace(s, e, "", EditKind::Other);
            return;
        }
        let c = self.cursor;
        if c.col == 0 {
            if c.line > 0 {
                let prev = Pos::new(c.line - 1, self.line_len(c.line - 1));
                self.replace(prev, c, "", EditKind::Deleting);
            }
            return;
        }
        // In leading spaces, delete back to the previous indent stop.
        let line = &self.lines[c.line];
        let before: String = line.chars().take(c.col).collect();
        let n = if !self.tabs && !before.is_empty() && before.chars().all(|ch| ch == ' ') {
            let w = before.len() % TAB_WIDTH;
            if w == 0 { TAB_WIDTH } else { w }
        } else {
            1
        };
        self.replace(Pos::new(c.line, c.col - n), c, "", EditKind::Deleting);
    }

    pub fn delete(&mut self) {
        if let Some((s, e)) = self.selection() {
            self.replace(s, e, "", EditKind::Other);
            return;
        }
        let c = self.cursor;
        let next = if c.col < self.line_len(c.line) {
            Pos::new(c.line, c.col + 1)
        } else if c.line + 1 < self.lines.len() {
            Pos::new(c.line + 1, 0)
        } else {
            return;
        };
        self.replace(c, next, "", EditKind::Deleting);
    }

    /// Delete from `to` (a position before or after the cursor) to the cursor,
    /// or the selection if there is one.
    pub fn delete_to(&mut self, to: Pos) {
        if let Some((s, e)) = self.selection() {
            self.replace(s, e, "", EditKind::Other);
            return;
        }
        let c = self.cursor;
        let (s, e) = if to < c { (to, c) } else { (c, to) };
        self.replace(s, e, "", EditKind::Other);
    }

    // ---- movement --------------------------------------------------------

    /// Move the cursor, extending the selection or dropping it.
    pub fn move_to(&mut self, p: Pos, extend: bool) {
        let p = self.clamp(p);
        if extend {
            self.anchor.get_or_insert(self.cursor);
        } else {
            self.anchor = None;
        }
        self.cursor = p;
        self.want_col = None;
    }

    pub fn select(&mut self, anchor: Pos, cursor: Pos) {
        self.anchor = Some(self.clamp(anchor));
        self.cursor = self.clamp(cursor);
        self.want_col = None;
    }

    pub fn select_all(&mut self) {
        self.select(Pos::default(), self.end());
    }

    pub fn left(&mut self, extend: bool) {
        if !extend && let Some((s, _)) = self.selection() {
            self.move_to(s, false);
            return;
        }
        let c = self.cursor;
        let p = if c.col > 0 {
            Pos::new(c.line, c.col - 1)
        } else if c.line > 0 {
            Pos::new(c.line - 1, self.line_len(c.line - 1))
        } else {
            c
        };
        self.move_to(p, extend);
    }

    pub fn right(&mut self, extend: bool) {
        if !extend && let Some((_, e)) = self.selection() {
            self.move_to(e, false);
            return;
        }
        let c = self.cursor;
        let p = if c.col < self.line_len(c.line) {
            Pos::new(c.line, c.col + 1)
        } else if c.line + 1 < self.lines.len() {
            Pos::new(c.line + 1, 0)
        } else {
            c
        };
        self.move_to(p, extend);
    }

    /// Up or down by `n` lines, keeping the display column.
    pub fn vertical(&mut self, delta: isize, extend: bool) {
        let c = self.cursor;
        let want = self.want_col.unwrap_or_else(|| display_col(&self.lines[c.line], c.col));
        let line = (c.line as isize + delta).clamp(0, self.lines.len() as isize - 1) as usize;
        let p = if line == c.line && delta < 0 {
            Pos::new(0, 0)
        } else if line == c.line && delta > 0 {
            Pos::new(line, self.line_len(line))
        } else {
            Pos::new(line, col_at_display(&self.lines[line], want).min(self.line_len(line)))
        };
        self.move_to(p, extend);
        self.want_col = Some(want);
    }

    /// Home: the first non-blank character, or column 0 if already there.
    pub fn home(&mut self, extend: bool) {
        let c = self.cursor;
        let first = self.lines[c.line].chars().take_while(|ch| ch.is_whitespace()).count();
        let col = if c.col == first { 0 } else { first };
        self.move_to(Pos::new(c.line, col), extend);
    }

    pub fn line_end(&mut self, extend: bool) {
        let line = self.cursor.line;
        self.move_to(Pos::new(line, self.line_len(line)), extend);
    }

    pub fn word_left_of(&self, p: Pos) -> Pos {
        if p.col == 0 {
            return if p.line > 0 { Pos::new(p.line - 1, self.line_len(p.line - 1)) } else { p };
        }
        let chars: Vec<char> = self.lines[p.line].chars().collect();
        let mut i = p.col;
        while i > 0 && class(chars[i - 1]) == CharClass::Space {
            i -= 1;
        }
        if i > 0 {
            let k = class(chars[i - 1]);
            while i > 0 && class(chars[i - 1]) == k {
                i -= 1;
            }
        }
        Pos::new(p.line, i)
    }

    pub fn word_right_of(&self, p: Pos) -> Pos {
        let chars: Vec<char> = self.lines[p.line].chars().collect();
        if p.col >= chars.len() {
            return if p.line + 1 < self.lines.len() { Pos::new(p.line + 1, 0) } else { p };
        }
        let mut i = p.col;
        while i < chars.len() && class(chars[i]) == CharClass::Space {
            i += 1;
        }
        if i < chars.len() {
            let k = class(chars[i]);
            while i < chars.len() && class(chars[i]) == k {
                i += 1;
            }
        }
        Pos::new(p.line, i)
    }

    /// The word (or run of spaces or punctuation) around `p`, for double-click.
    pub fn word_at(&self, p: Pos) -> (Pos, Pos) {
        let chars: Vec<char> = self.lines[p.line].chars().collect();
        if chars.is_empty() {
            return (p, p);
        }
        let i = p.col.min(chars.len() - 1);
        let k = class(chars[i]);
        let mut s = i;
        while s > 0 && class(chars[s - 1]) == k {
            s -= 1;
        }
        let mut e = i;
        while e < chars.len() && class(chars[e]) == k {
            e += 1;
        }
        (Pos::new(p.line, s), Pos::new(p.line, e))
    }

    /// Find `query` after (or before) the cursor, wrapping around. Lowercase
    /// queries match either case.
    pub fn find(&self, query: &str, forward: bool) -> Option<(Pos, Pos)> {
        let (from, to) = self.selection().unwrap_or((self.cursor, self.cursor));
        self.find_from(query, from, to, forward)
    }

    /// Find `query` after `from` (or at it, when `from == to`), or before
    /// `from` going backward, wrapping around.
    pub fn find_from(&self, query: &str, from: Pos, to: Pos, forward: bool) -> Option<(Pos, Pos)> {
        if query.is_empty() {
            return None;
        }
        let fold = !query.chars().any(char::is_uppercase);
        let q: Vec<char> = if fold { query.to_lowercase().chars().collect() } else { query.chars().collect() };
        let matches_in = |line: &str| -> Vec<usize> {
            let chars: Vec<char> = if fold { line.chars().flat_map(char::to_lowercase).collect() } else { line.chars().collect() };
            // to_lowercase can change the length; only trust same-length lines.
            if chars.len() != line.chars().count() {
                return Vec::new();
            }
            (0..chars.len().saturating_sub(q.len() - 1)).filter(|&i| chars[i..].starts_with(&q)).collect()
        };
        let n = self.lines.len();
        for step in 0..=n {
            let line = if forward { (from.line + step) % n } else { (from.line + n - step % n) % n };
            let hits = matches_in(&self.lines[line]);
            let pick = if forward {
                hits.into_iter().find(|&c| step > 0 || c > from.col || (c == from.col && to == from))
            } else {
                hits.into_iter().rev().find(|&c| step > 0 || c < from.col)
            };
            if let Some(c) = pick {
                return Some((Pos::new(line, c), Pos::new(line, c + q.len())));
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn buf(text: &str) -> Buffer {
        Buffer::new(text)
    }

    #[test]
    fn insert_and_undo() {
        let mut b = buf("hello");
        b.cursor = Pos::new(0, 5);
        for c in [" ", "w", "o"] {
            b.insert(c, EditKind::Typing);
        }
        assert_eq!(b.text(), "hello wo");
        assert!(b.dirty());
        assert!(b.undo());
        assert_eq!(b.text(), "hello");
        assert!(!b.dirty());
        assert!(b.redo());
        assert_eq!(b.text(), "hello wo");
        assert_eq!(b.cursor, Pos::new(0, 8));
    }

    #[test]
    fn saved_state_survives_more_typing() {
        let mut b = buf("");
        b.insert("a", EditKind::Typing);
        b.mark_saved();
        b.insert("b", EditKind::Typing);
        assert!(b.dirty());
        b.undo();
        assert_eq!(b.text(), "");
        assert!(b.dirty());
    }

    #[test]
    fn multiline_replace() {
        let mut b = buf("one\ntwo\nthree");
        b.select(Pos::new(0, 1), Pos::new(2, 2));
        assert_eq!(b.selected_text().unwrap(), "ne\ntwo\nth");
        b.insert("X\nY", EditKind::Other);
        assert_eq!(b.text(), "oX\nYree");
        assert_eq!(b.cursor, Pos::new(1, 1));
        b.undo();
        assert_eq!(b.text(), "one\ntwo\nthree");
    }

    #[test]
    fn newline_keeps_indent() {
        let mut b = buf("    let x = 1;");
        b.cursor = Pos::new(0, 14);
        b.newline();
        assert_eq!(b.text(), "    let x = 1;\n    ");
        assert_eq!(b.cursor, Pos::new(1, 4));
    }

    #[test]
    fn backspace_joins_and_dedents() {
        let mut b = buf("a\n        b");
        b.cursor = Pos::new(1, 8);
        b.backspace();
        assert_eq!(b.lines[1], "    b");
        b.move_to(Pos::new(1, 0), false);
        b.backspace();
        assert_eq!(b.text(), "a    b");
    }

    #[test]
    fn indent_selection() {
        let mut b = buf("a\nb\nc");
        b.select(Pos::new(0, 0), Pos::new(1, 1));
        b.tab();
        assert_eq!(b.text(), "    a\n    b\nc");
        b.indent_lines(false);
        assert_eq!(b.text(), "a\nb\nc");
    }

    #[test]
    fn words() {
        let b = buf("foo.bar  baz");
        assert_eq!(b.word_right_of(Pos::new(0, 0)), Pos::new(0, 3));
        assert_eq!(b.word_right_of(Pos::new(0, 7)), Pos::new(0, 12));
        assert_eq!(b.word_left_of(Pos::new(0, 9)), Pos::new(0, 4));
        assert_eq!(b.word_at(Pos::new(0, 5)), (Pos::new(0, 4), Pos::new(0, 7)));
    }

    #[test]
    fn grouped_edits_undo_together() {
        let mut b = buf("one two");
        b.begin_group();
        b.replace(Pos::new(0, 4), Pos::new(0, 7), "", EditKind::Other);
        for c in ["t", "e", "n"] {
            b.insert(c, EditKind::Typing);
        }
        b.end_group();
        b.insert("!", EditKind::Typing);
        assert_eq!(b.text(), "one ten!");
        b.undo();
        assert_eq!(b.text(), "one ten");
        b.undo();
        assert_eq!(b.text(), "one two");
        assert!(!b.dirty());
        b.redo();
        assert_eq!(b.text(), "one ten");
        assert_eq!(b.cursor, Pos::new(0, 7));
        b.redo();
        assert_eq!(b.text(), "one ten!");
    }

    #[test]
    fn display_columns() {
        assert_eq!(display_col("\tx", 1), 4);
        assert_eq!(display_col("ab\tx", 3), 4);
        assert_eq!(display_col("日本", 1), 2);
        assert_eq!(col_at_display("\tx", 1), 0);
        assert_eq!(col_at_display("\tx", 2), 1);
        assert_eq!(col_at_display("\tx", 3), 1);
        assert_eq!(col_at_display("\tx", 4), 1);
        assert_eq!(col_at_display("日本", 1), 1);
        assert_eq!(col_at_display("日本", 2), 1);
        assert_eq!(col_at_display("abc", 10), 3);
    }

    #[test]
    fn vertical_keeps_column() {
        let mut b = buf("long line\nab\nlong line");
        b.cursor = Pos::new(0, 7);
        b.vertical(1, false);
        assert_eq!(b.cursor, Pos::new(1, 2));
        b.vertical(1, false);
        assert_eq!(b.cursor, Pos::new(2, 7));
    }

    #[test]
    fn find_wraps() {
        let mut b = buf("foo\nbar foo\nFoo");
        b.cursor = Pos::new(1, 0);
        assert_eq!(b.find("foo", true), Some((Pos::new(1, 4), Pos::new(1, 7))));
        b.cursor = Pos::new(2, 3);
        assert_eq!(b.find("foo", true), Some((Pos::new(0, 0), Pos::new(0, 3))));
        assert_eq!(b.find("Foo", true), Some((Pos::new(2, 0), Pos::new(2, 3))));
        b.cursor = Pos::new(1, 4);
        assert_eq!(b.find("foo", false), Some((Pos::new(0, 0), Pos::new(0, 3))));
    }
}
