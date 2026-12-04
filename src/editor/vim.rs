//! Vim keys for the editor, for those who pick them (in the intro, or in
//! Preferences). It's a state machine over [`Buffer`] with no UI, so it's
//! tested on its own.
//!
//! The editor hands it every key in an open file. What only the editor can do
//! (save, quit, search, the clipboard) comes back as [`Action`]s. ⌃ and ⌘ keys
//! it doesn't use come back unhandled, and the standard keys take them, so ⌘S,
//! ⌘Z, ⌘F, ⌘B and ⌃W work in every mode.
//!
//! Covered: Normal, Insert, Visual and Visual Line modes; counts; the motions
//! h j k l w b e W B E 0 ^ $ gg G f F t T ; , % { } H M L + - Enter, and
//! ⌃D ⌃U ⌃F ⌃B; the operators d c y > < with a motion, a text object (iw aw iW
//! aW i" a" i' a' i` a` i( a( ib i{ a{ iB i[ a[ i< a<) or doubled (dd cc yy >>
//! <<); x X s S D C Y r J ~ p P u ⌃R . i a I A o O v V ZZ ZQ; / ? n N * #; and
//! :w :q :q! :wq :x :e! :<line>. Not covered: registers other than the one
//! (yanks also go to the system clipboard), marks, macros, visual block mode,
//! :s and other ex commands, and counts on inserts.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::buffer::{Buffer, EditKind, Pos, col_at_display, display_col};

const CTRL_B: char = '\x02';
const CTRL_D: char = '\x04';
const CTRL_F: char = '\x06';
const CTRL_R: char = '\x12';
const CTRL_U: char = '\x15';
const CTRL_V: char = '\x16';
/// Counts above this are cut down, so `999999p` can't stall the editor.
const MAX_COUNT: usize = 9999;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Normal,
    Insert,
    Visual,
    VisualLine,
}

impl Mode {
    pub fn visual(self) -> bool {
        matches!(self, Mode::Visual | Mode::VisualLine)
    }
}

/// Something only the editor around us can do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Save,
    /// `:q`. The editor refuses while there are unsaved edits.
    Quit,
    /// `:q!`: quit and drop unsaved edits.
    ForceQuit,
    /// `:wq` (`always`), or `:x` and `ZZ`, which save only when there are edits.
    SaveQuit { always: bool },
    /// `:e!`: reload the file from disk.
    Reload,
    /// `/` or `?`: open the search bar.
    Search { forward: bool },
    /// `n`, or `N` (`reverse`).
    SearchNext { reverse: bool },
    /// `*` or `#`.
    SearchWord { word: String, forward: bool },
    /// Put this on the system clipboard (every yank and delete).
    Copy(String),
    Info(String),
    Warn(String),
    /// A change was refused because the file is read-only.
    ReadOnly,
}

/// What the vim layer needs to know about the editor.
pub struct Env<'a> {
    /// Rows of text on screen.
    pub page: usize,
    /// The first line on screen, for H, M and L.
    pub top: usize,
    pub read_only: bool,
    /// The system clipboard, read only when pasting.
    pub clipboard: &'a dyn Fn() -> String,
}

pub struct Outcome {
    /// False for a key the standard keys should handle instead.
    pub handled: bool,
    pub actions: Vec<Action>,
}

#[derive(Default, Clone)]
struct Register {
    text: String,
    linewise: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Op {
    Delete,
    Change,
    Yank,
    Indent,
    Outdent,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Motion {
    Left,
    Right,
    Up,
    Down,
    WordFwd(bool),
    WordBack(bool),
    WordEnd(bool),
    LineStart,
    FirstNonBlank,
    LineEnd,
    FileStart,
    FileEnd,
    Find { ch: char, forward: bool, till: bool },
    RepeatFind { reverse: bool },
    MatchPair,
    ParaFwd,
    ParaBack,
    ScreenTop,
    ScreenMid,
    ScreenBottom,
    NextLine,
    PrevLine,
    HalfDown,
    HalfUp,
    PageDown,
    PageUp,
}

impl Motion {
    fn linewise(self) -> bool {
        use Motion::*;
        matches!(
            self,
            Up | Down
                | FileStart
                | FileEnd
                | ScreenTop
                | ScreenMid
                | ScreenBottom
                | NextLine
                | PrevLine
                | HalfDown
                | HalfUp
                | PageDown
                | PageUp
        )
    }

    fn inclusive(self) -> bool {
        use Motion::*;
        matches!(self, WordEnd(_) | LineEnd | MatchPair | Find { forward: true, .. })
    }
}

enum Target {
    Motion(Motion),
    Object { around: bool, kind: char },
    /// The operator doubled: dd, cc, yy, >>, <<.
    Lines,
}

enum Cmd {
    Motion(Motion),
    Op { op: Op, target: Target },
    /// A one-key command, such as x, p or i.
    Key(char),
    /// `r` and the character to put in.
    Replace(char),
    /// A text object in Visual mode: viw, vi(.
    Select { around: bool, kind: char },
    /// ZZ or ZQ.
    Z(char),
}

enum Parse {
    Incomplete,
    Invalid,
    Done { count: Option<usize>, cmd: Cmd },
}

/// Charwise, `start..end` (end exclusive); linewise, lines `start.line` to
/// `end.line`.
#[derive(Clone, Copy, Debug)]
struct Range {
    start: Pos,
    end: Pos,
    linewise: bool,
}

pub struct Vim {
    pub mode: Mode,
    /// The keys of the command typed so far, for the status line.
    pending: Vec<char>,
    /// The same keys as they came, for `.`.
    keys: Vec<KeyEvent>,
    /// The other end of a Visual selection; the cursor is this end.
    anchor: Pos,
    register: Register,
    /// The keys of the last change, which `.` plays again.
    last_change: Vec<KeyEvent>,
    /// An insert that a change started: its keys so far.
    recording: Option<Vec<KeyEvent>>,
    /// The last f, F, t or T, for ; and ,.
    last_find: Option<(char, bool, bool)>,
    /// The motion being run is a ; or , repeat.
    repeat_find: bool,
    /// The `:` line while it's open.
    pub cmdline: Option<String>,
    /// Nested `.` replays, so a broken one can't loop forever.
    depth: u8,
}

impl Default for Vim {
    fn default() -> Self {
        Vim::new()
    }
}

impl Vim {
    pub fn new() -> Vim {
        Vim {
            mode: Mode::Normal,
            pending: Vec::new(),
            keys: Vec::new(),
            anchor: Pos::default(),
            register: Register::default(),
            last_change: Vec::new(),
            recording: None,
            last_find: None,
            repeat_find: false,
            cmdline: None,
            depth: 0,
        }
    }

    /// The mode for the status line, as vim shows it.
    pub fn mode_label(&self) -> &'static str {
        match self.mode {
            Mode::Normal => "NORMAL",
            Mode::Insert => "-- INSERT --",
            Mode::Visual => "-- VISUAL --",
            Mode::VisualLine => "-- VISUAL LINE --",
        }
    }

    /// The command typed so far, with ⌃ keys spelled out.
    pub fn pending(&self) -> String {
        self.pending
            .iter()
            .map(|&c| match c {
                '\r' => "⏎".to_string(),
                c if (c as u32) < 0x20 => format!("^{}", ((c as u8) + b'@') as char),
                c => c.to_string(),
            })
            .collect()
    }

    /// A block cursor in Normal and Visual, a bar while typing.
    pub fn block_cursor(&self) -> bool {
        self.mode != Mode::Insert && self.cmdline.is_none()
    }

    /// The Visual selection as `(start, end)`, end exclusive, for drawing.
    pub fn selection(&self, b: &Buffer) -> Option<(Pos, Pos)> {
        if !self.mode.visual() {
            return None;
        }
        let r = self.visual_range(b);
        if r.linewise {
            let end = if r.end.line + 1 < b.lines.len() {
                Pos::new(r.end.line + 1, 0)
            } else {
                Pos::new(r.end.line, b.line_len(r.end.line))
            };
            Some((r.start, end))
        } else {
            Some((r.start, r.end))
        }
    }

    pub fn key(&mut self, b: &mut Buffer, k: KeyEvent, env: &Env) -> Outcome {
        let mut out = Outcome { handled: true, actions: Vec::new() };
        if self.cmdline.is_some() {
            self.cmdline_key(b, k, &mut out);
        } else if self.mode == Mode::Insert {
            self.insert_key(b, k, &mut out);
        } else {
            self.normal_key(b, k, env, &mut out);
        }
        out
    }

    /// A click ends Visual mode, as in vim.
    pub fn mouse_down(&mut self, b: &mut Buffer) {
        self.pending.clear();
        self.keys.clear();
        if self.mode.visual() {
            self.mode = Mode::Normal;
            b.anchor = None;
        }
    }

    /// After the mouse or a standard key moved the cursor or selected text:
    /// a selection becomes Visual mode, and the cursor stays on a character.
    pub fn sync(&mut self, b: &mut Buffer) {
        if self.mode == Mode::Insert {
            return;
        }
        self.adopt_selection(b);
        if self.mode == Mode::Normal {
            clamp(b);
        }
    }

    /// The editor jumped to `p` (a search match).
    pub fn jump(&mut self, b: &mut Buffer, p: Pos) {
        b.anchor = None;
        b.cursor = b.clamp(p);
        b.want_col = None;
        if self.mode == Mode::Normal {
            clamp(b);
        }
    }

    /// Leaving vim keys for the standard ones.
    pub fn finish(&mut self, b: &mut Buffer) {
        b.end_group();
        b.anchor = None;
    }

    // ---- insert ----------------------------------------------------------

    fn insert_key(&mut self, b: &mut Buffer, k: KeyEvent, out: &mut Outcome) {
        let m = k.modifiers;
        let ctrl = m.contains(KeyModifiers::CONTROL);
        let plain = !m.intersects(KeyModifiers::CONTROL | KeyModifiers::SUPER | KeyModifiers::ALT);
        let shift_only = !m.intersects(KeyModifiers::CONTROL | KeyModifiers::SUPER | KeyModifiers::ALT);
        let handled = match k.code {
            KeyCode::Esc => {
                self.leave_insert(b, k);
                return;
            }
            KeyCode::Char('[') if ctrl => {
                self.leave_insert(b, k);
                return;
            }
            KeyCode::Char(c) if plain => {
                let mut s = [0u8; 4];
                b.insert(c.encode_utf8(&mut s), EditKind::Typing);
                true
            }
            KeyCode::Char('w') if ctrl => {
                let p = b.word_left_of(b.cursor);
                b.delete_to(p);
                true
            }
            KeyCode::Char('u') if ctrl => {
                let line = b.cursor.line;
                let first = first_non_blank(b, line);
                let to = if b.cursor.col > first { first } else { 0 };
                b.delete_to(Pos::new(line, to));
                true
            }
            KeyCode::Char('h') if ctrl => {
                b.backspace();
                true
            }
            // Vim inserts a register here; the standard ⌃R would reload the
            // file and drop what was typed.
            KeyCode::Char('r') if ctrl => true,
            KeyCode::Enter if plain => {
                b.newline();
                true
            }
            KeyCode::Tab if plain => {
                b.tab();
                true
            }
            KeyCode::BackTab if shift_only => {
                b.indent_lines(false);
                true
            }
            KeyCode::Backspace if plain => {
                b.backspace();
                true
            }
            KeyCode::Delete if plain => {
                b.delete();
                true
            }
            KeyCode::Left if plain => {
                b.left(false);
                true
            }
            KeyCode::Right if plain => {
                b.right(false);
                true
            }
            KeyCode::Up if plain => {
                b.vertical(-1, false);
                true
            }
            KeyCode::Down if plain => {
                b.vertical(1, false);
                true
            }
            KeyCode::Home if plain => {
                b.home(false);
                true
            }
            KeyCode::End if plain => {
                b.line_end(false);
                true
            }
            _ => false,
        };
        if handled {
            if let Some(keys) = &mut self.recording {
                keys.push(k);
            }
        } else {
            out.handled = false;
        }
    }

    fn leave_insert(&mut self, b: &mut Buffer, k: KeyEvent) {
        b.end_group();
        if let Some(mut keys) = self.recording.take() {
            keys.push(k);
            self.last_change = keys;
        }
        self.mode = Mode::Normal;
        b.anchor = None;
        if b.cursor.col > 0 {
            b.cursor.col -= 1;
        }
        b.want_col = None;
        clamp(b);
    }

    fn enter_insert(&mut self, b: &mut Buffer) {
        self.mode = Mode::Insert;
        b.anchor = None;
        b.want_col = None;
    }

    // ---- normal and visual -----------------------------------------------

    fn normal_key(&mut self, b: &mut Buffer, k: KeyEvent, env: &Env, out: &mut Outcome) {
        self.adopt_selection(b);
        let m = k.modifiers;
        if k.code == KeyCode::Esc || (m.contains(KeyModifiers::CONTROL) && k.code == KeyCode::Char('[')) {
            if self.pending.is_empty() && self.mode.visual() {
                self.mode = Mode::Normal;
            }
            self.pending.clear();
            self.keys.clear();
            b.anchor = None;
            clamp(b);
            return;
        }
        // ⌘C and ⌘X copy and cut a Visual selection.
        let mut k = k;
        if self.mode.visual() && m.contains(KeyModifiers::SUPER) {
            match k.code {
                KeyCode::Char('c') => k = KeyEvent::new(KeyCode::Char('y'), KeyModifiers::NONE),
                KeyCode::Char('x') => k = KeyEvent::new(KeyCode::Char('d'), KeyModifiers::NONE),
                _ => {}
            }
        }
        let Some(ch) = key_char(&k) else {
            // ⌘ and ⌃ keys go to the standard keys. Anything else (Tab, ⌥
            // keys) would type into the file, so it's dropped here.
            out.handled = !k.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::SUPER);
            return;
        };
        self.pending.push(ch);
        self.keys.push(k);
        let parsed = if self.mode.visual() { parse_visual(&self.pending) } else { parse(&self.pending) };
        match parsed {
            Parse::Incomplete => {}
            Parse::Invalid => {
                self.pending.clear();
                self.keys.clear();
            }
            Parse::Done { count, cmd } => {
                self.pending.clear();
                let keys = std::mem::take(&mut self.keys);
                let was_visual = self.mode.visual();
                let changed = self.exec(b, count, cmd, env, out);
                if changed && !was_visual {
                    if self.mode == Mode::Insert {
                        self.recording = Some(keys);
                    } else {
                        self.last_change = keys;
                    }
                }
                if self.mode == Mode::Normal {
                    b.anchor = None;
                    clamp(b);
                }
            }
        }
    }

    /// A selection made with the mouse or ⌘A becomes Visual mode.
    fn adopt_selection(&mut self, b: &mut Buffer) {
        let Some((s, e)) = b.selection() else {
            b.anchor = None;
            return;
        };
        let cursor_at_end = b.cursor == e;
        b.anchor = None;
        // Whole lines, as a triple-click selects them.
        if s.col == 0 && e.col == 0 && e.line > s.line {
            self.mode = Mode::VisualLine;
            let last = Pos::new(e.line - 1, 0);
            (self.anchor, b.cursor) = if cursor_at_end { (s, last) } else { (last, s) };
            return;
        }
        // The selection ends before `e`; Visual mode includes the character
        // under the cursor.
        let last = prev_pos(b, e);
        self.mode = Mode::Visual;
        (self.anchor, b.cursor) = if cursor_at_end { (s, last) } else { (last, s) };
    }

    /// Runs a parsed command. Returns whether it changed the text, for `.`.
    fn exec(&mut self, b: &mut Buffer, count: Option<usize>, cmd: Cmd, env: &Env, out: &mut Outcome) -> bool {
        let n = count.unwrap_or(1);
        let changes = match &cmd {
            Cmd::Motion(_) | Cmd::Select { .. } => false,
            Cmd::Op { op, .. } => *op != Op::Yank,
            Cmd::Key(c) => {
                if self.mode.visual() {
                    "dxXDcsCSR><~uUJpP".contains(*c)
                } else {
                    "xXsSDCpPJ~iaIAoO".contains(*c)
                }
            }
            Cmd::Replace(_) => true,
            Cmd::Z(_) => false,
        };
        if changes && env.read_only {
            out.actions.push(Action::ReadOnly);
            return false;
        }
        match cmd {
            Cmd::Motion(m) => {
                self.move_by(b, m, count, env);
                false
            }
            Cmd::Select { around, kind } => {
                if let Some(r) = object(b, b.cursor, around, kind) {
                    self.anchor = r.start;
                    if r.linewise {
                        self.mode = Mode::VisualLine;
                        b.cursor = Pos::new(r.end.line, 0);
                    } else {
                        b.cursor = prev_pos(b, r.end).max(r.start);
                    }
                }
                false
            }
            Cmd::Op { op, target } => {
                let range = match target {
                    Target::Lines => {
                        let l = b.cursor.line;
                        let last = (l + n - 1).min(b.lines.len() - 1);
                        Some(Range { start: Pos::new(l, 0), end: Pos::new(last, 0), linewise: true })
                    }
                    Target::Object { around, kind } => object(b, b.cursor, around, kind),
                    Target::Motion(m) => self.motion_range(b, op, m, count, env),
                };
                match range {
                    Some(r) => {
                        self.operate(b, op, r, out);
                        true
                    }
                    None => false,
                }
            }
            Cmd::Replace(ch) => self.replace_chars(b, ch, n),
            Cmd::Z(c) => {
                out.actions.push(if c == 'Z' { Action::SaveQuit { always: false } } else { Action::ForceQuit });
                false
            }
            Cmd::Key(c) if self.mode.visual() => self.visual_command(b, c, env, out),
            Cmd::Key(c) => self.command(b, c, count, env, out),
        }
    }

    fn command(&mut self, b: &mut Buffer, c: char, count: Option<usize>, env: &Env, out: &mut Outcome) -> bool {
        let n = count.unwrap_or(1);
        let line = b.cursor.line;
        let op = |op, m| Cmd::Op { op, target: Target::Motion(m) };
        match c {
            'x' => return self.exec(b, count, op(Op::Delete, Motion::Right), env, out),
            'X' => return self.exec(b, count, op(Op::Delete, Motion::Left), env, out),
            'D' => return self.exec(b, count, op(Op::Delete, Motion::LineEnd), env, out),
            'C' => return self.exec(b, count, op(Op::Change, Motion::LineEnd), env, out),
            'S' => return self.exec(b, count, Cmd::Op { op: Op::Change, target: Target::Lines }, env, out),
            'Y' => return self.exec(b, count, Cmd::Op { op: Op::Yank, target: Target::Lines }, env, out),
            's' => {
                if b.line_len(line) == 0 {
                    b.begin_group();
                    self.enter_insert(b);
                    return true;
                }
                return self.exec(b, count, op(Op::Change, Motion::Right), env, out);
            }
            'p' | 'P' => {
                self.put(b, c == 'P', n, env);
            }
            'u' => {
                let mut undone = false;
                for _ in 0..n {
                    undone |= b.undo();
                }
                if !undone {
                    out.actions.push(Action::Info("Already at the oldest change".into()));
                }
                b.anchor = None;
            }
            CTRL_R => {
                let mut redone = false;
                for _ in 0..n {
                    redone |= b.redo();
                }
                if !redone {
                    out.actions.push(Action::Info("Already at the newest change".into()));
                }
            }
            'i' | 'a' | 'I' | 'A' => {
                let len = b.line_len(line);
                b.cursor.col = match c {
                    'i' => b.cursor.col,
                    'a' => (b.cursor.col + 1).min(len),
                    'I' => first_non_blank(b, line),
                    _ => len,
                };
                b.begin_group();
                self.enter_insert(b);
            }
            'o' => {
                let indent = indent_of(b, line);
                let len = b.line_len(line);
                b.begin_group();
                b.replace(Pos::new(line, len), Pos::new(line, len), &format!("\n{indent}"), EditKind::Other);
                self.enter_insert(b);
            }
            'O' => {
                let indent = indent_of(b, line);
                b.begin_group();
                b.replace(Pos::new(line, 0), Pos::new(line, 0), &format!("{indent}\n"), EditKind::Other);
                b.cursor = Pos::new(line, indent.chars().count());
                self.enter_insert(b);
            }
            'v' | 'V' => {
                self.mode = if c == 'v' { Mode::Visual } else { Mode::VisualLine };
                self.anchor = b.cursor;
            }
            'J' => {
                b.begin_group();
                join(b, line, n.max(2));
                b.end_group();
            }
            '~' => {
                let len = b.line_len(line);
                if len == 0 {
                    return false;
                }
                let start = b.cursor;
                let end = Pos::new(line, (start.col + n).min(len));
                let text: String = b.text_in(start, end).chars().flat_map(toggle_case).collect();
                b.replace(start, end, &text, EditKind::Other);
                b.cursor = Pos::new(line, end.col.min(len - 1));
            }
            '.' => {
                if self.depth > 0 || self.last_change.is_empty() {
                    return false;
                }
                self.depth += 1;
                let keys = self.last_change.clone();
                for _ in 0..n {
                    for k in &keys {
                        let o = self.key(b, *k, env);
                        out.actions.extend(o.actions);
                    }
                }
                self.depth -= 1;
                return false;
            }
            'n' | 'N' => out.actions.push(Action::SearchNext { reverse: c == 'N' }),
            '*' | '#' => {
                let (s, e) = word_bounds(b, b.cursor);
                let word = b.text_in(s, e);
                if word.trim().is_empty() {
                    return false;
                }
                // Search from the word's start, so # skips the word itself.
                b.cursor = s;
                out.actions.push(Action::SearchWord { word, forward: c == '*' });
            }
            ':' => self.cmdline = Some(String::new()),
            '/' | '?' => out.actions.push(Action::Search { forward: c == '/' }),
            CTRL_V => out.actions.push(Action::Info("Visual block mode isn't supported. v and V are.".into())),
            _ => return false,
        }
        "xXsSDCpPJ~iaIAoO".contains(c)
    }

    fn visual_command(&mut self, b: &mut Buffer, c: char, env: &Env, out: &mut Outcome) -> bool {
        let r = self.visual_range(b);
        let lines = Range { start: Pos::new(r.start.line, 0), end: Pos::new(r.end.line, 0), linewise: true };
        let mut done = true;
        match c {
            'd' | 'x' => self.operate(b, Op::Delete, r, out),
            'X' | 'D' => self.operate(b, Op::Delete, lines, out),
            'c' | 's' => self.operate(b, Op::Change, r, out),
            'C' | 'S' | 'R' => self.operate(b, Op::Change, lines, out),
            'y' => self.operate(b, Op::Yank, r, out),
            'Y' => self.operate(b, Op::Yank, lines, out),
            '>' => self.operate(b, Op::Indent, lines, out),
            '<' => self.operate(b, Op::Outdent, lines, out),
            '~' | 'u' | 'U' => {
                let (s, e) = char_span(b, r);
                let text: String = b
                    .text_in(s, e)
                    .chars()
                    .flat_map(|ch| -> Vec<char> {
                        match c {
                            '~' => toggle_case(ch).collect(),
                            'u' => ch.to_lowercase().collect(),
                            _ => ch.to_uppercase().collect(),
                        }
                    })
                    .collect();
                b.replace(s, e, &text, EditKind::Other);
                b.cursor = s;
            }
            'J' => {
                b.begin_group();
                join(b, r.start.line, (r.end.line - r.start.line + 1).max(2));
                b.end_group();
            }
            'p' | 'P' => {
                let (text, linewise) = self.paste_source(env);
                let (s, e) = char_span(b, r);
                let text = if r.linewise || !linewise { text.strip_suffix('\n').unwrap_or(&text).to_string() } else { text };
                b.replace(s, e, &text, EditKind::Other);
                b.cursor = s;
            }
            'o' | 'O' => {
                std::mem::swap(&mut self.anchor, &mut b.cursor);
                done = false;
            }
            'v' | 'V' => {
                let want = if c == 'v' { Mode::Visual } else { Mode::VisualLine };
                self.mode = if self.mode == want { Mode::Normal } else { want };
                return false;
            }
            ':' => {
                self.mode = Mode::Normal;
                self.cmdline = Some(String::new());
                return false;
            }
            // Searching moves the cursor, which extends the selection.
            '/' | '?' | 'n' | 'N' | '*' | '#' => {
                self.command(b, c, None, env, out);
                return false;
            }
            _ => done = false,
        }
        if done && self.mode.visual() {
            self.mode = Mode::Normal;
        }
        done
    }

    fn visual_range(&self, b: &Buffer) -> Range {
        let (s, e) = if self.anchor <= b.cursor { (self.anchor, b.cursor) } else { (b.cursor, self.anchor) };
        let (s, e) = (b.clamp(s), b.clamp(e));
        if self.mode == Mode::VisualLine {
            Range { start: Pos::new(s.line, 0), end: Pos::new(e.line, 0), linewise: true }
        } else {
            Range { start: s, end: next_pos_nl(b, e), linewise: false }
        }
    }

    fn replace_chars(&mut self, b: &mut Buffer, ch: char, n: usize) -> bool {
        if self.mode.visual() {
            let r = self.visual_range(b);
            let (s, e) = char_span(b, r);
            let text: String = b.text_in(s, e).chars().map(|c| if c == '\n' { c } else { ch }).collect();
            b.replace(s, e, &text, EditKind::Other);
            b.cursor = s;
            self.mode = Mode::Normal;
            return true;
        }
        let c = b.cursor;
        let len = b.line_len(c.line);
        if c.col + n > len {
            return false;
        }
        let end = Pos::new(c.line, c.col + n);
        if ch == '\r' {
            b.replace(c, end, "\n", EditKind::Other);
        } else {
            b.replace(c, end, &ch.to_string().repeat(n), EditKind::Other);
            b.cursor = Pos::new(c.line, c.col + n - 1);
        }
        true
    }

    // ---- operators -------------------------------------------------------

    fn motion_range(&mut self, b: &mut Buffer, op: Op, m: Motion, count: Option<usize>, env: &Env) -> Option<Range> {
        let from = b.cursor;
        let m = self.resolve(m)?;
        if m.linewise() {
            let to = self.motion(b, m, count, env, true)?;
            let (s, e) = if to.line < from.line { (to.line, from.line) } else { (from.line, to.line) };
            return Some(Range { start: Pos::new(s, 0), end: Pos::new(e, 0), linewise: true });
        }
        // cw on a word changes to its end, leaving the space after it.
        if op == Op::Change
            && let Motion::WordFwd(big) = m
            && class_at(b, from, big) != Class::Space
        {
            let end = cw_end(b, from, big, count.unwrap_or(1).min(MAX_COUNT));
            return Some(Range { start: from, end: next_pos(b, end), linewise: false });
        }
        let to = self.motion(b, m, count, env, true)?;
        let (s, mut e) = if to < from { (to, from) } else { (from, to) };
        if m.inclusive() {
            e = next_pos(b, e);
        }
        // dw on a line's last word stops at the line's end.
        if matches!(m, Motion::WordFwd(_)) && e.line > s.line && b.line_len(s.line) > s.col {
            e = Pos::new(s.line, b.line_len(s.line));
        }
        Some(Range { start: s, end: e, linewise: false })
    }

    fn operate(&mut self, b: &mut Buffer, op: Op, r: Range, out: &mut Outcome) {
        let text = range_text(b, r);
        match op {
            Op::Yank => {
                self.set_register(text, r.linewise, out);
                if r.linewise {
                    if r.start.line < b.cursor.line {
                        b.cursor = Pos::new(r.start.line, b.cursor.col);
                    }
                } else {
                    b.cursor = r.start;
                }
                b.anchor = None;
            }
            Op::Delete => {
                self.set_register(text, r.linewise, out);
                delete_range(b, r);
            }
            Op::Change => {
                self.set_register(text, r.linewise, out);
                b.begin_group();
                if r.linewise {
                    let indent = indent_of(b, r.start.line);
                    let end = Pos::new(r.end.line, b.line_len(r.end.line));
                    b.replace(Pos::new(r.start.line, 0), end, &indent, EditKind::Other);
                    b.cursor = Pos::new(r.start.line, indent.chars().count());
                } else {
                    b.replace(r.start, r.end, "", EditKind::Other);
                    b.cursor = r.start;
                }
                self.enter_insert(b);
            }
            Op::Indent | Op::Outdent => {
                let last = r.end.line.max(r.start.line);
                // The cursor at the start, so undo puts it back there.
                b.select(Pos::new(last, b.line_len(last)), Pos::new(r.start.line, 0));
                b.indent_lines(op == Op::Indent);
                b.anchor = None;
                b.cursor = Pos::new(r.start.line, first_non_blank(b, r.start.line));
            }
        }
    }

    fn set_register(&mut self, text: String, linewise: bool, out: &mut Outcome) {
        if text.is_empty() {
            return;
        }
        self.register = Register { text: text.clone(), linewise };
        out.actions.push(Action::Copy(text));
    }

    /// What `p` puts: the system clipboard when something else was copied
    /// there since our last yank, otherwise our register.
    fn paste_source(&self, env: &Env) -> (String, bool) {
        let clip = (env.clipboard)().replace("\r\n", "\n");
        if !clip.is_empty() && clip != self.register.text {
            let linewise = clip.ends_with('\n');
            return (clip, linewise);
        }
        (self.register.text.clone(), self.register.linewise)
    }

    fn put(&mut self, b: &mut Buffer, before: bool, n: usize, env: &Env) {
        let (text, linewise) = self.paste_source(env);
        if text.is_empty() {
            return;
        }
        let c = b.cursor;
        if linewise {
            let body = text.strip_suffix('\n').unwrap_or(&text);
            let block = vec![body; n].join("\n");
            if before {
                b.replace(Pos::new(c.line, 0), Pos::new(c.line, 0), &format!("{block}\n"), EditKind::Other);
                b.cursor = Pos::new(c.line, first_non_blank(b, c.line));
            } else {
                let len = b.line_len(c.line);
                b.replace(Pos::new(c.line, len), Pos::new(c.line, len), &format!("\n{block}"), EditKind::Other);
                b.cursor = Pos::new(c.line + 1, first_non_blank(b, c.line + 1));
            }
        } else {
            let text = text.repeat(n);
            let at = if before || b.line_len(c.line) == 0 { c } else { Pos::new(c.line, c.col + 1) };
            b.replace(at, at, &text, EditKind::Other);
            if text.contains('\n') {
                b.cursor = at;
            } else {
                b.cursor.col = b.cursor.col.saturating_sub(1);
            }
        }
    }

    // ---- motions ---------------------------------------------------------

    /// ; and , become the f or t they repeat.
    fn resolve(&mut self, m: Motion) -> Option<Motion> {
        match m {
            Motion::RepeatFind { reverse } => {
                self.repeat_find = true;
                let (ch, forward, till) = self.last_find?;
                Some(Motion::Find { ch, forward: forward != reverse, till })
            }
            Motion::Find { ch, forward, till } => {
                self.repeat_find = false;
                self.last_find = Some((ch, forward, till));
                Some(m)
            }
            m => Some(m),
        }
    }

    fn move_by(&mut self, b: &mut Buffer, m: Motion, count: Option<usize>, env: &Env) {
        let Some(m) = self.resolve(m) else { return };
        let vertical = matches!(
            m,
            Motion::Up | Motion::Down | Motion::HalfDown | Motion::HalfUp | Motion::PageDown | Motion::PageUp
        );
        // Up and down keep to the column they started from.
        let c = b.cursor;
        let want = b.want_col.unwrap_or_else(|| display_col(&b.lines[c.line], c.col));
        let Some(p) = self.motion(b, m, count, env, false) else { return };
        b.cursor = p;
        b.anchor = None;
        b.want_col = match m {
            _ if vertical => Some(want),
            Motion::LineEnd => Some(usize::MAX),
            _ => None,
        };
    }

    /// Where motion `m` goes from the cursor, or None where vim would beep.
    /// `for_op`: an operator's target, which may be just past a line's end.
    fn motion(&mut self, b: &mut Buffer, m: Motion, count: Option<usize>, env: &Env, for_op: bool) -> Option<Pos> {
        let c = b.cursor;
        let n = count.unwrap_or(1).min(MAX_COUNT);
        let last = b.lines.len() - 1;
        let len = b.line_len(c.line);
        let first_nb = |b: &Buffer, line: usize| Pos::new(line, first_non_blank(b, line));
        let p = match m {
            Motion::Left => {
                if c.col == 0 {
                    return None;
                }
                Pos::new(c.line, c.col.saturating_sub(n))
            }
            Motion::Right => {
                let max = if for_op { len } else { len.saturating_sub(1) };
                let col = (c.col + n).min(max);
                if col == c.col {
                    return None;
                }
                Pos::new(c.line, col)
            }
            Motion::Up | Motion::Down | Motion::HalfDown | Motion::HalfUp | Motion::PageDown | Motion::PageUp => {
                let half = (env.page / 2).max(1);
                let page = env.page.saturating_sub(2).max(1);
                let delta: isize = match m {
                    Motion::Up => -(n as isize),
                    Motion::Down => n as isize,
                    Motion::HalfDown => (half * n) as isize,
                    Motion::HalfUp => -((half * n) as isize),
                    Motion::PageDown => (page * n) as isize,
                    _ => -((page * n) as isize),
                };
                let line = (c.line as isize + delta).clamp(0, last as isize) as usize;
                if line == c.line {
                    return None;
                }
                let want = b.want_col.unwrap_or_else(|| display_col(&b.lines[c.line], c.col));
                let len = b.line_len(line);
                let col = if want == usize::MAX { len } else { col_at_display(&b.lines[line], want) };
                Pos::new(line, col.min(len.saturating_sub(1)))
            }
            Motion::WordFwd(big) => {
                let mut p = c;
                for _ in 0..n {
                    p = word_fwd(b, p, big);
                }
                p
            }
            Motion::WordBack(big) => {
                let mut p = c;
                for _ in 0..n {
                    p = word_back(b, p, big);
                }
                p
            }
            Motion::WordEnd(big) => {
                let mut p = c;
                for _ in 0..n {
                    p = word_end(b, p, big);
                }
                p
            }
            Motion::LineStart => Pos::new(c.line, 0),
            Motion::FirstNonBlank => first_nb(b, c.line),
            Motion::LineEnd => {
                let line = (c.line + n - 1).min(last);
                Pos::new(line, b.line_len(line).saturating_sub(1))
            }
            Motion::FileStart => first_nb(b, count.map(|n| n - 1).unwrap_or(0).min(last)),
            Motion::FileEnd => first_nb(b, count.map(|n| n - 1).unwrap_or(last).min(last)),
            Motion::Find { ch, forward, till } => {
                let chars: Vec<char> = b.lines[c.line].chars().collect();
                let mut col = c.col;
                for i in 0..n {
                    // A repeated t mustn't stop on the character it stopped before.
                    let skip = if till && (i > 0 || self.repeat_find) { 1 } else { 0 };
                    col = if forward {
                        (col + 1 + skip..chars.len()).find(|&i| chars[i] == ch)?
                    } else {
                        (0..col.saturating_sub(skip)).rev().find(|&i| chars[i] == ch)?
                    };
                }
                let col = match (till, forward) {
                    (true, true) => col - 1,
                    (true, false) => col + 1,
                    _ => col,
                };
                Pos::new(c.line, col)
            }
            Motion::RepeatFind { .. } => return None,
            Motion::MatchPair => match_pair(b, c)?,
            Motion::ParaFwd | Motion::ParaBack => {
                let mut line = c.line;
                for _ in 0..n {
                    line = if m == Motion::ParaFwd {
                        (line + 1..=last).find(|&l| b.lines[l].is_empty() && !b.lines[l - 1].is_empty()).unwrap_or(last)
                    } else {
                        (0..line).rev().find(|&l| b.lines[l].is_empty() && b.lines.get(l + 1).is_some_and(|n| !n.is_empty())).unwrap_or(0)
                    };
                }
                if m == Motion::ParaFwd && line == last && !b.lines[last].is_empty() {
                    Pos::new(last, b.line_len(last))
                } else {
                    Pos::new(line, 0)
                }
            }
            Motion::ScreenTop => first_nb(b, (env.top + n - 1).min(last)),
            Motion::ScreenMid => {
                let shown = env.page.min(b.lines.len().saturating_sub(env.top)).max(1);
                first_nb(b, (env.top + (shown - 1) / 2).min(last))
            }
            Motion::ScreenBottom => {
                let bottom = (env.top + env.page.max(1) - 1).min(last);
                first_nb(b, bottom.saturating_sub(n - 1).max(env.top.min(last)))
            }
            Motion::NextLine => {
                if c.line + n > last {
                    return None;
                }
                first_nb(b, c.line + n)
            }
            Motion::PrevLine => {
                if c.line < n {
                    return None;
                }
                first_nb(b, c.line - n)
            }
        };
        Some(p)
    }

    // ---- the : line ------------------------------------------------------

    fn cmdline_key(&mut self, b: &mut Buffer, k: KeyEvent, out: &mut Outcome) {
        let Some(line) = self.cmdline.as_mut() else { return };
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        match k.code {
            KeyCode::Esc => self.cmdline = None,
            KeyCode::Char('[') if ctrl => self.cmdline = None,
            KeyCode::Enter => {
                let cmd = self.cmdline.take().unwrap_or_default();
                self.ex(b, cmd.trim(), out);
            }
            KeyCode::Backspace => {
                if line.pop().is_none() {
                    self.cmdline = None;
                }
            }
            KeyCode::Char('u') if ctrl => line.clear(),
            KeyCode::Char(c) if !k.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::SUPER) => line.push(c),
            _ => {}
        }
    }

    fn ex(&mut self, b: &mut Buffer, cmd: &str, out: &mut Outcome) {
        if self.mode.visual() {
            self.mode = Mode::Normal;
        }
        let action = match cmd {
            "" | "noh" | "nohlsearch" => return,
            "w" | "write" => Action::Save,
            "q" | "quit" | "qa" | "qall" | "close" => Action::Quit,
            "q!" | "quit!" | "qa!" | "qall!" | "cq" => Action::ForceQuit,
            "wq" | "wq!" | "wqa" | "wqall" => Action::SaveQuit { always: true },
            "x" | "xit" | "exit" | "xa" | "xall" => Action::SaveQuit { always: false },
            "e!" | "edit!" => Action::Reload,
            "e" | "edit" => {
                if b.dirty() {
                    Action::Warn("Unsaved changes. :e! drops them and reloads the file.".into())
                } else {
                    Action::Reload
                }
            }
            "h" | "help" => Action::Info("Huckit's Help (the ? at the top right, or ⌘/) lists the vim keys.".into()),
            "$" => {
                let last = b.lines.len() - 1;
                self.jump(b, Pos::new(last, first_non_blank(b, last)));
                return;
            }
            _ => match cmd.parse::<usize>() {
                Ok(n) => {
                    let line = n.saturating_sub(1).min(b.lines.len() - 1);
                    self.jump(b, Pos::new(line, first_non_blank(b, line)));
                    return;
                }
                Err(_) => Action::Warn(format!("Not an editor command: {cmd}")),
            },
        };
        out.actions.push(action);
    }
}

// ---- parsing ---------------------------------------------------------------

fn key_char(k: &KeyEvent) -> Option<char> {
    let m = k.modifiers;
    if m.intersects(KeyModifiers::SUPER | KeyModifiers::ALT) {
        return None;
    }
    if m.contains(KeyModifiers::CONTROL) {
        return match k.code {
            KeyCode::Char(c @ ('b' | 'd' | 'f' | 'r' | 'u' | 'v')) => Some(((c as u8) & 0x1f) as char),
            _ => None,
        };
    }
    Some(match k.code {
        KeyCode::Char(c) => c,
        KeyCode::Left | KeyCode::Backspace => 'h',
        KeyCode::Right => 'l',
        KeyCode::Up => 'k',
        KeyCode::Down => 'j',
        KeyCode::Home => '0',
        KeyCode::End => '$',
        KeyCode::Enter => '\r',
        KeyCode::Delete => 'x',
        KeyCode::PageUp => CTRL_B,
        KeyCode::PageDown => CTRL_F,
        _ => return None,
    })
}

/// A count, if one starts at `i`: digits, the first not 0 (a lone 0 is a
/// motion).
fn count_at(keys: &[char], i: &mut usize) -> Option<usize> {
    if !keys.get(*i).is_some_and(|c| ('1'..='9').contains(c)) {
        return None;
    }
    let mut n: usize = 0;
    while let Some(d) = keys.get(*i).and_then(|c| c.to_digit(10)) {
        n = n.saturating_mul(10).saturating_add(d as usize);
        *i += 1;
    }
    Some(n.min(MAX_COUNT))
}

fn times(a: Option<usize>, b: Option<usize>) -> Option<usize> {
    match (a, b) {
        (None, None) => None,
        (a, b) => Some((a.unwrap_or(1) * b.unwrap_or(1)).min(MAX_COUNT)),
    }
}

enum MotionParse {
    Incomplete,
    Invalid,
    Done(Motion),
}

fn parse_motion(keys: &[char]) -> MotionParse {
    use MotionParse::*;
    let Some(&c) = keys.first() else { return Incomplete };
    let arg = keys.get(1).copied();
    Done(match c {
        'h' => Motion::Left,
        'l' | ' ' => Motion::Right,
        'k' => Motion::Up,
        'j' => Motion::Down,
        'w' => Motion::WordFwd(false),
        'W' => Motion::WordFwd(true),
        'b' => Motion::WordBack(false),
        'B' => Motion::WordBack(true),
        'e' => Motion::WordEnd(false),
        'E' => Motion::WordEnd(true),
        '0' => Motion::LineStart,
        '^' => Motion::FirstNonBlank,
        '$' => Motion::LineEnd,
        'G' => Motion::FileEnd,
        'g' => match arg {
            None => return Incomplete,
            Some('g') => Motion::FileStart,
            Some(_) => return Invalid,
        },
        'f' | 'F' | 't' | 'T' => match arg {
            None => return Incomplete,
            Some(ch) => Motion::Find { ch, forward: c == 'f' || c == 't', till: c == 't' || c == 'T' },
        },
        ';' => Motion::RepeatFind { reverse: false },
        ',' => Motion::RepeatFind { reverse: true },
        '%' => Motion::MatchPair,
        '}' => Motion::ParaFwd,
        '{' => Motion::ParaBack,
        'H' => Motion::ScreenTop,
        'M' => Motion::ScreenMid,
        'L' => Motion::ScreenBottom,
        '+' | '\r' => Motion::NextLine,
        '-' => Motion::PrevLine,
        CTRL_D => Motion::HalfDown,
        CTRL_U => Motion::HalfUp,
        CTRL_F => Motion::PageDown,
        CTRL_B => Motion::PageUp,
        _ => return Invalid,
    })
}

/// Skips a `"x` register prefix. There is only one register, and it's always
/// mirrored to the system clipboard, so `"+y` works as a vim user expects.
fn skip_register(keys: &[char]) -> Option<usize> {
    match keys.first() {
        Some('"') if keys.len() < 2 => None,
        Some('"') => Some(2),
        _ => Some(0),
    }
}

fn parse(keys: &[char]) -> Parse {
    let Some(mut i) = skip_register(keys) else { return Parse::Incomplete };
    let count1 = count_at(keys, &mut i);
    let Some(&c) = keys.get(i) else { return Parse::Incomplete };
    let op = match c {
        'd' => Some(Op::Delete),
        'c' => Some(Op::Change),
        'y' => Some(Op::Yank),
        '>' => Some(Op::Indent),
        '<' => Some(Op::Outdent),
        _ => None,
    };
    if let Some(op) = op {
        i += 1;
        let count2 = count_at(keys, &mut i);
        let count = times(count1, count2);
        let Some(&m) = keys.get(i) else { return Parse::Incomplete };
        if m == c {
            return Parse::Done { count, cmd: Cmd::Op { op, target: Target::Lines } };
        }
        if m == 'i' || m == 'a' {
            return match keys.get(i + 1) {
                None => Parse::Incomplete,
                Some(&kind) => Parse::Done { count, cmd: Cmd::Op { op, target: Target::Object { around: m == 'a', kind } } },
            };
        }
        return match parse_motion(&keys[i..]) {
            MotionParse::Incomplete => Parse::Incomplete,
            MotionParse::Invalid => Parse::Invalid,
            MotionParse::Done(m) => Parse::Done { count, cmd: Cmd::Op { op, target: Target::Motion(m) } },
        };
    }
    let arg = keys.get(i + 1).copied();
    match c {
        'r' => match arg {
            None => Parse::Incomplete,
            Some(ch) => Parse::Done { count: count1, cmd: Cmd::Replace(ch) },
        },
        'Z' => match arg {
            None => Parse::Incomplete,
            Some(z @ ('Z' | 'Q')) => Parse::Done { count: None, cmd: Cmd::Z(z) },
            Some(_) => Parse::Invalid,
        },
        _ => match parse_motion(&keys[i..]) {
            MotionParse::Incomplete => Parse::Incomplete,
            MotionParse::Done(m) => Parse::Done { count: count1, cmd: Cmd::Motion(m) },
            MotionParse::Invalid if "xXsSDCYpPuiaIAoOvVJ~.nN*#:/?\x12\x16".contains(c) => {
                Parse::Done { count: count1, cmd: Cmd::Key(c) }
            }
            MotionParse::Invalid => Parse::Invalid,
        },
    }
}

fn parse_visual(keys: &[char]) -> Parse {
    let Some(mut i) = skip_register(keys) else { return Parse::Incomplete };
    let count = count_at(keys, &mut i);
    let Some(&c) = keys.get(i) else { return Parse::Incomplete };
    let arg = keys.get(i + 1).copied();
    match c {
        'i' | 'a' => match arg {
            None => Parse::Incomplete,
            Some(kind) => Parse::Done { count, cmd: Cmd::Select { around: c == 'a', kind } },
        },
        'r' => match arg {
            None => Parse::Incomplete,
            Some(ch) => Parse::Done { count, cmd: Cmd::Replace(ch) },
        },
        c if "dxXDcsCSRyY><~uUJpPoOvV:/?nN*#".contains(c) => Parse::Done { count, cmd: Cmd::Key(c) },
        _ => match parse_motion(&keys[i..]) {
            MotionParse::Incomplete => Parse::Incomplete,
            MotionParse::Invalid => Parse::Invalid,
            MotionParse::Done(m) => Parse::Done { count, cmd: Cmd::Motion(m) },
        },
    }
}

// ---- text ------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Class {
    Space,
    Word,
    Punct,
}

fn class_of(c: char, big: bool) -> Class {
    if c.is_whitespace() {
        Class::Space
    } else if big || c.is_alphanumeric() || c == '_' {
        Class::Word
    } else {
        Class::Punct
    }
}

fn class_at(b: &Buffer, p: Pos, big: bool) -> Class {
    b.lines[p.line].chars().nth(p.col).map(|c| class_of(c, big)).unwrap_or(Class::Space)
}

/// Walks the text a character at a time. Each line's end (`col == len`)
/// counts as a newline, which is whitespace.
struct Walk<'a> {
    b: &'a Buffer,
    line: usize,
    col: usize,
    chars: Vec<char>,
}

impl<'a> Walk<'a> {
    fn new(b: &'a Buffer, p: Pos) -> Walk<'a> {
        let p = b.clamp(p);
        Walk { b, line: p.line, col: p.col, chars: b.lines[p.line].chars().collect() }
    }

    fn pos(&self) -> Pos {
        Pos::new(self.line, self.col)
    }

    fn ch(&self) -> Option<char> {
        self.chars.get(self.col).copied()
    }

    fn class(&self, big: bool) -> Class {
        self.ch().map(|c| class_of(c, big)).unwrap_or(Class::Space)
    }

    fn empty_line(&self) -> bool {
        self.chars.is_empty()
    }

    fn next(&mut self) -> bool {
        if self.col < self.chars.len() {
            self.col += 1;
        } else if self.line + 1 < self.b.lines.len() {
            self.line += 1;
            self.chars = self.b.lines[self.line].chars().collect();
            self.col = 0;
        } else {
            return false;
        }
        true
    }

    fn prev(&mut self) -> bool {
        if self.col > 0 {
            self.col -= 1;
        } else if self.line > 0 {
            self.line -= 1;
            self.chars = self.b.lines[self.line].chars().collect();
            self.col = self.chars.len();
        } else {
            return false;
        }
        true
    }
}

/// `w`: the start of the next word. An empty line counts as a word.
fn word_fwd(b: &Buffer, p: Pos, big: bool) -> Pos {
    let mut w = Walk::new(b, p);
    let start = w.class(big);
    if start != Class::Space {
        loop {
            if !w.next() {
                return w.pos();
            }
            if w.class(big) != start {
                break;
            }
        }
    }
    loop {
        if w.class(big) != Class::Space || (w.empty_line() && w.pos() != p) {
            return w.pos();
        }
        if !w.next() {
            return w.pos();
        }
    }
}

/// `e`: the end of this word, or of the next one when already at the end.
fn word_end(b: &Buffer, p: Pos, big: bool) -> Pos {
    let mut w = Walk::new(b, p);
    if !w.next() {
        return p;
    }
    while w.class(big) == Class::Space {
        if !w.next() {
            return p;
        }
    }
    let c = w.class(big);
    while w.col + 1 < w.chars.len() && class_of(w.chars[w.col + 1], big) == c {
        w.col += 1;
    }
    w.pos()
}

/// The end of the word under `p`, then of `n - 1` more: what `cw` changes.
fn cw_end(b: &Buffer, p: Pos, big: bool, n: usize) -> Pos {
    let chars: Vec<char> = b.lines[p.line].chars().collect();
    let c = class_of(chars[p.col], big);
    let mut col = p.col;
    while col + 1 < chars.len() && class_of(chars[col + 1], big) == c {
        col += 1;
    }
    let mut end = Pos::new(p.line, col);
    for _ in 1..n {
        end = word_end(b, end, big);
    }
    end
}

/// `b`: the start of this word, or of the previous one when already there.
fn word_back(b: &Buffer, p: Pos, big: bool) -> Pos {
    let mut w = Walk::new(b, p);
    if !w.prev() {
        return p;
    }
    while w.class(big) == Class::Space {
        if w.empty_line() || !w.prev() {
            return w.pos();
        }
    }
    let c = w.class(big);
    while w.col > 0 && class_of(w.chars[w.col - 1], big) == c {
        w.col -= 1;
    }
    w.pos()
}

/// The run of word characters (or punctuation) under `p`, for `*` and `#`.
fn word_bounds(b: &Buffer, p: Pos) -> (Pos, Pos) {
    b.word_at(p)
}

/// `%`: the bracket matching the first one at or after the cursor on its line.
fn match_pair(b: &Buffer, p: Pos) -> Option<Pos> {
    let chars: Vec<char> = b.lines[p.line].chars().collect();
    let (col, &c) = chars.iter().enumerate().skip(p.col).find(|(_, c)| "()[]{}".contains(**c))?;
    let (other, forward) = match c {
        '(' => (')', true),
        '[' => (']', true),
        '{' => ('}', true),
        ')' => ('(', false),
        ']' => ('[', false),
        _ => ('{', false),
    };
    let mut w = Walk::new(b, Pos::new(p.line, col));
    let mut depth = 0;
    loop {
        let moved = if forward { w.next() } else { w.prev() };
        if !moved {
            return None;
        }
        match w.ch() {
            Some(x) if x == c => depth += 1,
            Some(x) if x == other => {
                if depth == 0 {
                    return Some(w.pos());
                }
                depth -= 1;
            }
            _ => {}
        }
    }
}

fn object(b: &Buffer, p: Pos, around: bool, kind: char) -> Option<Range> {
    match kind {
        'w' | 'W' => word_object(b, p, around, kind == 'W'),
        '"' | '\'' | '`' => quote_object(b, p, around, kind),
        '(' | ')' | 'b' => bracket_object(b, p, around, '(', ')'),
        '{' | '}' | 'B' => bracket_object(b, p, around, '{', '}'),
        '[' | ']' => bracket_object(b, p, around, '[', ']'),
        '<' | '>' => bracket_object(b, p, around, '<', '>'),
        _ => None,
    }
}

fn word_object(b: &Buffer, p: Pos, around: bool, big: bool) -> Option<Range> {
    let chars: Vec<char> = b.lines[p.line].chars().collect();
    if chars.is_empty() {
        return None;
    }
    let len = chars.len();
    let i = p.col.min(len - 1);
    let k = class_of(chars[i], big);
    let (mut s, mut e) = (i, i);
    while s > 0 && class_of(chars[s - 1], big) == k {
        s -= 1;
    }
    while e < len && class_of(chars[e], big) == k {
        e += 1;
    }
    if around {
        if k == Class::Space {
            // The spaces and the word after them.
            if e < len {
                let k2 = class_of(chars[e], big);
                while e < len && class_of(chars[e], big) == k2 {
                    e += 1;
                }
            }
        } else {
            // The word and the spaces after it, or before it if there are none.
            let mut e2 = e;
            while e2 < len && chars[e2].is_whitespace() {
                e2 += 1;
            }
            if e2 > e {
                e = e2;
            } else {
                while s > 0 && chars[s - 1].is_whitespace() {
                    s -= 1;
                }
            }
        }
    }
    Some(Range { start: Pos::new(p.line, s), end: Pos::new(p.line, e), linewise: false })
}

fn quote_object(b: &Buffer, p: Pos, around: bool, q: char) -> Option<Range> {
    let chars: Vec<char> = b.lines[p.line].chars().collect();
    let quotes: Vec<usize> = (0..chars.len()).filter(|&i| chars[i] == q && (i == 0 || chars[i - 1] != '\\')).collect();
    let pairs: Vec<(usize, usize)> = quotes.chunks_exact(2).map(|c| (c[0], c[1])).collect();
    let &(open, close) = pairs
        .iter()
        .find(|(o, c)| *o <= p.col && p.col <= *c)
        .or_else(|| pairs.iter().find(|(o, _)| *o > p.col))?;
    let (s, e) = if around {
        let mut e = close + 1;
        while e < chars.len() && chars[e].is_whitespace() {
            e += 1;
        }
        (open, e)
    } else {
        (open + 1, close)
    };
    Some(Range { start: Pos::new(p.line, s), end: Pos::new(p.line, e), linewise: false })
}

fn bracket_object(b: &Buffer, p: Pos, around: bool, open: char, close: char) -> Option<Range> {
    // The open bracket around `p`: `p` itself, or the nearest unmatched one
    // before it.
    let mut w = Walk::new(b, p);
    let start = if w.ch() == Some(open) {
        p
    } else {
        let mut depth = 0;
        loop {
            if !w.prev() {
                return None;
            }
            match w.ch() {
                Some(x) if x == close => depth += 1,
                Some(x) if x == open => {
                    if depth == 0 {
                        break w.pos();
                    }
                    depth -= 1;
                }
                _ => {}
            }
        }
    };
    let mut w = Walk::new(b, start);
    let mut depth = 0;
    let end = loop {
        if !w.next() {
            return None;
        }
        match w.ch() {
            Some(x) if x == open => depth += 1,
            Some(x) if x == close => {
                if depth == 0 {
                    break w.pos();
                }
                depth -= 1;
            }
            _ => {}
        }
    };
    if around {
        return Some(Range { start, end: Pos::new(end.line, end.col + 1), linewise: false });
    }
    let inner = Pos::new(start.line, start.col + 1);
    // Brackets on their own lines: the lines between them.
    let close_alone = b.lines[end.line].chars().take(end.col).all(char::is_whitespace);
    if end.line > start.line && inner.col >= b.line_len(start.line) && close_alone {
        if end.line - start.line < 2 {
            return None;
        }
        return Some(Range { start: Pos::new(start.line + 1, 0), end: Pos::new(end.line - 1, 0), linewise: true });
    }
    Some(Range { start: inner, end, linewise: false })
}

// ---- helpers ---------------------------------------------------------------

fn first_non_blank(b: &Buffer, line: usize) -> usize {
    b.lines[line].chars().take_while(|c| c.is_whitespace()).count()
}

fn indent_of(b: &Buffer, line: usize) -> String {
    b.lines[line].chars().take_while(|c| *c == ' ' || *c == '\t').collect()
}

/// Normal mode keeps the cursor on a character, never past the last one.
fn clamp(b: &mut Buffer) {
    b.cursor = b.clamp(b.cursor);
    let len = b.line_len(b.cursor.line);
    if b.cursor.col >= len {
        b.cursor.col = len.saturating_sub(1);
    }
}

/// One character on, stopping at the line's end.
fn next_pos(b: &Buffer, p: Pos) -> Pos {
    Pos::new(p.line, (p.col + 1).min(b.line_len(p.line)))
}

/// One character on, past the line's end onto the next line.
fn next_pos_nl(b: &Buffer, p: Pos) -> Pos {
    if p.col < b.line_len(p.line) {
        Pos::new(p.line, p.col + 1)
    } else if p.line + 1 < b.lines.len() {
        Pos::new(p.line + 1, 0)
    } else {
        p
    }
}

fn prev_pos(b: &Buffer, p: Pos) -> Pos {
    if p.col > 0 {
        Pos::new(p.line, p.col - 1)
    } else if p.line > 0 {
        Pos::new(p.line - 1, b.line_len(p.line - 1))
    } else {
        p
    }
}

fn range_text(b: &Buffer, r: Range) -> String {
    if r.linewise {
        let mut text = b.lines[r.start.line..=r.end.line].join("\n");
        text.push('\n');
        text
    } else {
        b.text_in(r.start, r.end)
    }
}

/// A range as the characters it covers, whole lines included.
fn char_span(b: &Buffer, r: Range) -> (Pos, Pos) {
    if r.linewise {
        (Pos::new(r.start.line, 0), Pos::new(r.end.line, b.line_len(r.end.line)))
    } else {
        (r.start, r.end)
    }
}

fn delete_range(b: &mut Buffer, r: Range) {
    if !r.linewise {
        b.replace(r.start, r.end, "", EditKind::Other);
        b.cursor = r.start;
        return;
    }
    let (s, e) = (r.start.line, r.end.line);
    let n = b.lines.len();
    if e + 1 < n {
        b.replace(Pos::new(s, 0), Pos::new(e + 1, 0), "", EditKind::Other);
    } else if s > 0 {
        let prev_len = b.line_len(s - 1);
        b.replace(Pos::new(s - 1, prev_len), Pos::new(e, b.line_len(e)), "", EditKind::Other);
    } else {
        b.replace(Pos::new(0, 0), Pos::new(e, b.line_len(e)), "", EditKind::Other);
    }
    let line = s.min(b.lines.len() - 1);
    b.cursor = Pos::new(line, first_non_blank(b, line));
}

/// `J`: joins `count` lines from `line` with single spaces.
fn join(b: &mut Buffer, line: usize, count: usize) {
    let joins = (count - 1).min(b.lines.len() - 1 - line);
    for _ in 0..joins {
        let len = b.line_len(line);
        let next = &b.lines[line + 1];
        let lead = next.chars().take_while(|c| c.is_whitespace()).count();
        let rest = next.trim_start();
        let here = &b.lines[line];
        let sep = if rest.is_empty() || here.is_empty() || here.ends_with(' ') || rest.starts_with(')') { "" } else { " " };
        b.replace(Pos::new(line, len), Pos::new(line + 1, lead), sep, EditKind::Other);
        b.cursor = Pos::new(line, len);
    }
}

fn toggle_case(c: char) -> std::vec::IntoIter<char> {
    let v: Vec<char> = if c.is_lowercase() {
        c.to_uppercase().collect()
    } else if c.is_uppercase() {
        c.to_lowercase().collect()
    } else {
        vec![c]
    };
    v.into_iter()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Keys as vim writes them: `<esc>`, `<cr>`, `<bs>` and `<c-x>` for ⌃X.
    fn keys(s: &str) -> Vec<KeyEvent> {
        let mut out = Vec::new();
        let mut rest = s;
        while let Some(c) = rest.chars().next() {
            if c == '<'
                && let Some(end) = rest.find('>')
                && end > 1
            {
                let name = &rest[1..end];
                let k = match name {
                    "esc" => Some(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)),
                    "cr" => Some(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
                    "bs" => Some(KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE)),
                    n if n.starts_with("c-") => {
                        Some(KeyEvent::new(KeyCode::Char(n.chars().nth(2).unwrap()), KeyModifiers::CONTROL))
                    }
                    _ => None,
                };
                if let Some(k) = k {
                    out.push(k);
                    rest = &rest[end + 1..];
                    continue;
                }
            }
            let m = if c.is_uppercase() { KeyModifiers::SHIFT } else { KeyModifiers::NONE };
            out.push(KeyEvent::new(KeyCode::Char(c), m));
            rest = &rest[c.len_utf8()..];
        }
        out
    }

    struct T {
        b: Buffer,
        v: Vim,
        actions: Vec<Action>,
        clipboard: String,
    }

    impl T {
        fn new(text: &str, line: usize, col: usize) -> T {
            let mut b = Buffer::new(text);
            b.cursor = Pos::new(line, col);
            T { b, v: Vim::new(), actions: Vec::new(), clipboard: String::new() }
        }

        fn run(&mut self, s: &str) -> &mut T {
            let clip = self.clipboard.clone();
            let get = move || clip.clone();
            let env = Env { page: 10, top: 0, read_only: false, clipboard: &get };
            for k in keys(s) {
                let out = self.v.key(&mut self.b, k, &env);
                assert!(out.handled, "{k:?} not handled");
                for a in out.actions {
                    if let Action::Copy(t) = &a {
                        self.clipboard = t.clone();
                    }
                    self.actions.push(a);
                }
            }
            self
        }

        fn text(&self) -> String {
            self.b.text()
        }

        fn at(&self) -> (usize, usize) {
            (self.b.cursor.line, self.b.cursor.col)
        }
    }

    #[test]
    fn word_motions() {
        let mut t = T::new("foo.bar  baz\n\n  qux", 0, 0);
        t.run("w");
        assert_eq!(t.at(), (0, 3));
        t.run("w");
        assert_eq!(t.at(), (0, 4));
        t.run("w");
        assert_eq!(t.at(), (0, 9));
        t.run("w");
        assert_eq!(t.at(), (1, 0), "an empty line is a word");
        t.run("w");
        assert_eq!(t.at(), (2, 2));
        t.run("b");
        assert_eq!(t.at(), (1, 0));
        t.run("b");
        assert_eq!(t.at(), (0, 9));
        t.run("gg").run("W");
        assert_eq!(t.at(), (0, 9));
        t.run("0").run("e");
        assert_eq!(t.at(), (0, 2));
        t.run("e");
        assert_eq!(t.at(), (0, 3));
        t.run("2e");
        assert_eq!(t.at(), (0, 11));
    }

    #[test]
    fn hjkl_stay_on_text() {
        let mut t = T::new("abcdef\nxy\nlonger line", 0, 5);
        t.run("l");
        assert_eq!(t.at(), (0, 5), "l stops on the last character");
        t.run("j");
        assert_eq!(t.at(), (1, 1));
        t.run("j");
        assert_eq!(t.at(), (2, 5), "the column is kept");
        t.run("k").run("k");
        assert_eq!(t.at(), (0, 5));
        t.run("k");
        assert_eq!(t.at(), (0, 5));
        t.run("$").run("jj");
        assert_eq!(t.at(), (2, 10), "$ sticks to the end");
        t.run("3h");
        assert_eq!(t.at(), (2, 7));
    }

    #[test]
    fn delete_word_and_line() {
        let mut t = T::new("one two three\nfour", 0, 4);
        t.run("dw");
        assert_eq!(t.text(), "one three\nfour");
        t.run("dw");
        assert_eq!(t.text(), "one \nfour", "dw stops at the line's end");
        t.run("dd");
        assert_eq!(t.text(), "four");
        t.run("p");
        assert_eq!(t.text(), "four\none ");
        assert_eq!(t.at(), (1, 0));
        t.run("u").run("u");
        assert_eq!(t.text(), "one \nfour");
        t.run("<c-r>");
        assert_eq!(t.text(), "four");
    }

    #[test]
    fn change_word_and_repeat() {
        let mut t = T::new("let a = old; let b = old;", 0, 8);
        t.run("cwnew<esc>");
        assert_eq!(t.text(), "let a = new; let b = old;");
        assert_eq!(t.at(), (0, 10));
        assert_eq!(t.v.mode, Mode::Normal);
        t.run("fo.");
        assert_eq!(t.text(), "let a = new; let b = new;");
        t.run("u");
        assert_eq!(t.text(), "let a = new; let b = old;", "one undo per change");
    }

    #[test]
    fn text_objects() {
        let mut t = T::new(r#"call(a, "hi there", (b))"#, 0, 10);
        t.run(r#"ci"yo<esc>"#);
        assert_eq!(t.text(), r#"call(a, "yo", (b))"#);
        t.run("0f(l").run("di(");
        assert_eq!(t.text(), "call()");
        let mut t = T::new("fn f() {\n    body;\n    more;\n}", 1, 4);
        t.run("di{");
        assert_eq!(t.text(), "fn f() {\n}");
        let mut t = T::new("one two three", 0, 5);
        t.run("daw");
        assert_eq!(t.text(), "one three");
        t.run("yiw").run("$p");
        assert_eq!(t.text(), "one threethree");
    }

    #[test]
    fn counts_and_operators() {
        let mut t = T::new("a\nb\nc\nd\ne", 1, 0);
        t.run("2dd");
        assert_eq!(t.text(), "a\nd\ne");
        t.run("dG");
        assert_eq!(t.text(), "a");
        let mut t = T::new("abcdef", 0, 1);
        t.run("3x");
        assert_eq!(t.text(), "aef");
        t.run(".");
        assert_eq!(t.text(), "a");
        let mut t = T::new("one\ntwo\nthree", 0, 0);
        t.run("dj");
        assert_eq!(t.text(), "three");
    }

    #[test]
    fn find_char_motions() {
        let mut t = T::new("a,b,c,d", 0, 0);
        t.run("f,");
        assert_eq!(t.at(), (0, 1));
        t.run(";");
        assert_eq!(t.at(), (0, 3));
        t.run(",");
        assert_eq!(t.at(), (0, 1));
        t.run("0dt,");
        assert_eq!(t.text(), ",b,c,d");
        t.run("$dF,");
        assert_eq!(t.text(), ",b,cd");
    }

    #[test]
    fn match_pair_and_paragraphs() {
        let mut t = T::new("if (a[0]) {\n}\n\nnext", 0, 0);
        t.run("%");
        assert_eq!(t.at(), (0, 8));
        t.run("%");
        assert_eq!(t.at(), (0, 3));
        t.run("}");
        assert_eq!(t.at(), (2, 0));
        t.run("}");
        assert_eq!(t.at(), (3, 3));
        t.run("{");
        assert_eq!(t.at(), (2, 0));
    }

    #[test]
    fn inserts_and_open_lines() {
        let mut t = T::new("    one", 0, 6);
        t.run("otwo<esc>");
        assert_eq!(t.text(), "    one\n    two");
        t.run("Ozero<esc>");
        assert_eq!(t.text(), "    one\n    zero\n    two");
        t.run("A;<esc>I// <esc>");
        assert_eq!(t.text(), "    one\n    // zero;\n    two");
        t.run("u");
        assert_eq!(t.text(), "    one\n    zero;\n    two");
        t.run("j.");
        assert_eq!(t.text(), "    one\n    zero;\n    // two");
    }

    #[test]
    fn visual_modes() {
        let mut t = T::new("one two\nthree four", 0, 4);
        t.run("vjd");
        assert_eq!(t.text(), "one  four");
        assert_eq!(t.v.mode, Mode::Normal);
        let mut t = T::new("a\nb\nc", 0, 0);
        t.run("Vj>");
        assert_eq!(t.text(), "    a\n    b\nc");
        t.run("u");
        assert_eq!((t.text().as_str(), t.at()), ("a\nb\nc", (0, 0)));
        t.run("<c-r>");
        t.run("ggVjy").run("Gp");
        assert_eq!(t.text(), "    a\n    b\nc\n    a\n    b");
        let mut t = T::new("hello world", 0, 0);
        t.run("veU");
        assert_eq!(t.text(), "HELLO world");
        t.run("wviwd");
        assert_eq!(t.text(), "HELLO ");
    }

    #[test]
    fn search_from_visual_mode() {
        let mut t = T::new("one two one", 0, 0);
        t.run("v/");
        assert_eq!(t.actions, vec![Action::Search { forward: true }]);
        assert_eq!(t.v.mode, Mode::Visual, "the search extends the selection");
        t.run("<esc>n");
        assert_eq!(t.actions.last(), Some(&Action::SearchNext { reverse: false }));
    }

    #[test]
    fn mouse_selection_becomes_visual() {
        let mut t = T::new("hello world", 0, 0);
        t.b.select(Pos::new(0, 0), Pos::new(0, 5));
        t.v.sync(&mut t.b);
        assert_eq!(t.v.mode, Mode::Visual);
        assert_eq!(t.v.selection(&t.b), Some((Pos::new(0, 0), Pos::new(0, 5))));
        t.run("d");
        assert_eq!(t.text(), " world");
    }

    #[test]
    fn join_replace_and_case() {
        let mut t = T::new("a\n    b\nc", 0, 0);
        t.run("J");
        assert_eq!(t.text(), "a b\nc");
        t.run("3J");
        assert_eq!(t.text(), "a b c");
        t.run("0rx");
        assert_eq!(t.text(), "x b c");
        t.run("~~");
        assert_eq!(t.text(), "X b c");
    }

    #[test]
    fn ex_commands() {
        let mut t = T::new("a\nb\nc", 0, 0);
        t.run(":w<cr>");
        t.run(":wq<cr>");
        t.run(":q!<cr>");
        t.run(":nope<cr>");
        assert_eq!(
            t.actions,
            vec![
                Action::Save,
                Action::SaveQuit { always: true },
                Action::ForceQuit,
                Action::Warn("Not an editor command: nope".into())
            ]
        );
        t.run(":3<cr>");
        assert_eq!(t.at(), (2, 0));
        t.run(":<esc>");
        assert!(t.v.cmdline.is_none());
    }

    #[test]
    fn read_only_refuses_changes() {
        let mut b = Buffer::new("text");
        let mut v = Vim::new();
        let get = String::new;
        let env = Env { page: 10, top: 0, read_only: true, clipboard: &get };
        for k in keys("dwix") {
            v.key(&mut b, k, &env);
        }
        assert_eq!(b.text(), "text");
        assert_eq!(v.mode, Mode::Normal);
    }

    #[test]
    fn command_keys_pass_through() {
        let mut b = Buffer::new("text");
        let mut v = Vim::new();
        let get = String::new;
        let env = Env { page: 10, top: 0, read_only: false, clipboard: &get };
        let cmd_s = KeyEvent::new(KeyCode::Char('s'), KeyModifiers::SUPER);
        assert!(!v.key(&mut b, cmd_s, &env).handled);
        let tab = KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE);
        assert!(v.key(&mut b, tab, &env).handled, "Tab doesn't type in Normal mode");
        assert_eq!(b.text(), "text");
    }

    #[test]
    fn paste_prefers_newer_clipboard() {
        let mut t = T::new("abc", 0, 0);
        t.run("yl");
        t.clipboard = "XY".into();
        t.run("p");
        assert_eq!(t.text(), "aXYbc");
        t.clipboard = "line\n".into();
        t.run("P");
        assert_eq!(t.text(), "line\naXYbc");
    }
}
