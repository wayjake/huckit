//! A small terminal text editor for the folder it's started in:
//! `huckit edit [path]`. It opens on a listing of the folder. Opening a file
//! shows it with a collapsible file tree on the right. Mouse and keyboard
//! both work everywhere.
//!
//! Inside Huckit, ⌘ shortcuts reach it too: Huckit sends them as CSI-u keys
//! with the Super modifier while this editor is in the foreground (see
//! `input::encode_super`). In other terminals the ⌃ versions work.

pub mod buffer;
mod changes;
mod doc;
mod files;
mod highlight;
mod view;
pub mod vim;

use std::io::{Stdout, Write, stdout};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::crossterm::event::{
    self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture, Event, KeyCode,
    KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::crossterm::{cursor, execute, terminal};
use ratatui::layout::Rect;

use buffer::{EditKind, Pos};
use changes::{Changes, Hunk, Update, Watcher};
use doc::Doc;
use files::{Listing, Tree};
use vim::{Action, Env, Vim};

use crate::state::{self, Keymap};

static HANGUP: AtomicBool = AtomicBool::new(false);

/// The open file's unsaved text, kept current for the watchdog.
static UNSAVED: Mutex<Option<(PathBuf, String)>> = Mutex::new(None);

extern "C" fn on_hangup(_: libc::c_int) {
    HANGUP.store(true, Ordering::Relaxed);
}

/// The terminal is gone: we were sent SIGHUP or SIGTERM, the shell that ran
/// us exited, or the tty reports a hangup.
fn hung_up() -> bool {
    if HANGUP.load(Ordering::Relaxed) || unsafe { libc::getppid() } == 1 {
        return true;
    }
    let mut fds = libc::pollfd { fd: 0, events: 0, revents: 0 };
    let n = unsafe { libc::poll(&mut fds, 1, 0) };
    n > 0 && fds.revents & (libc::POLLHUP | libc::POLLNVAL) != 0
}

/// Keep unsaved edits if the terminal goes away. crossterm spins forever
/// reading a hung-up tty (a read of 0 bytes never ends its loop), so the
/// main thread may never notice. This thread does, saves, and exits.
fn start_watchdog() {
    std::thread::spawn(|| {
        loop {
            std::thread::sleep(Duration::from_millis(300));
            if hung_up() {
                // Give the main thread a moment to finish on its own.
                std::thread::sleep(Duration::from_millis(700));
                if let Ok(guard) = UNSAVED.lock()
                    && let Some((path, text)) = guard.as_ref()
                {
                    Doc::write_recovery(path, text);
                }
                unsafe { libc::_exit(0) };
            }
        }
    });
}

/// `huckit edit [path]`. Returns the process exit code.
pub fn main(args: &[String]) -> i32 {
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!(
            "usage: huckit edit [--diff[=<branch>]] [path]\n\nEdit files in path (default: this folder). A file path opens that file.\n--diff marks what changed since the branch this one came from, or since <branch>."
        );
        return 0;
    }
    // --diff, or --diff=<branch>.
    let diff = args.iter().find_map(|a| match a.strip_prefix("--diff") {
        Some("") => Some(None),
        Some(rest) => rest.strip_prefix('=').map(|b| Some(b.to_string())),
        None => None,
    });
    let path = args.iter().find(|a| !a.starts_with("--"));
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/"));
    let (root, open) = match path {
        None => (cwd, None),
        Some(arg) => {
            let p = cwd.join(arg);
            let p = p.canonicalize().unwrap_or(p);
            if p.is_dir() {
                (p, None)
            } else if p.starts_with(&cwd) {
                (cwd, Some(p))
            } else {
                (p.parent().map(Path::to_path_buf).unwrap_or(cwd), Some(p))
            }
        }
    };

    // Closing the tab hangs up the terminal. Catch that, so unsaved edits can
    // be kept for next time instead of lost.
    unsafe {
        libc::signal(libc::SIGHUP, on_hangup as *const () as libc::sighandler_t);
        libc::signal(libc::SIGTERM, on_hangup as *const () as libc::sighandler_t);
    }

    let mut term = match setup() {
        Ok(t) => t,
        Err(e) => {
            restore();
            eprintln!("huckit edit: {e}");
            return 1;
        }
    };
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        restore();
        prev(info);
    }));

    start_watchdog();
    let mut app = App::new(root, open, diff);
    let result = app.run(&mut term);
    let gone = hung_up();
    if (gone || result.is_err())
        && let Some(doc) = &app.doc
        && let Some(text) = doc.unsaved()
    {
        Doc::write_recovery(&doc.path, &text);
    }
    if gone {
        // Nothing to restore, and writing to the dead tty could block.
        return 0;
    }
    restore();
    match result {
        Err(e) => {
            eprintln!("huckit edit: {e}");
            1
        }
        _ => 0,
    }
}

type Term = Terminal<CrosstermBackend<Stdout>>;

fn setup() -> std::io::Result<Term> {
    terminal::enable_raw_mode()?;
    execute!(
        stdout(),
        terminal::EnterAlternateScreen,
        EnableMouseCapture,
        EnableBracketedPaste,
        cursor::SetCursorStyle::SteadyBar
    )?;
    Terminal::new(CrosstermBackend::new(stdout()))
}

fn restore() {
    let _ = terminal::disable_raw_mode();
    let _ = execute!(
        stdout(),
        DisableBracketedPaste,
        DisableMouseCapture,
        terminal::LeaveAlternateScreen,
        cursor::SetCursorStyle::DefaultUserShape,
        cursor::Show
    );
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum View {
    Listing,
    Editor,
}

#[derive(Clone, Debug)]
pub enum After {
    Quit,
    Open(PathBuf),
    Close,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Button {
    Save,
    Discard,
    Cancel,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tone {
    Info,
    Warn,
    Error,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Drag {
    None,
    Text,
    Divider,
}

/// Where things were drawn last frame, for mouse hit-testing.
#[derive(Default)]
pub struct Hit {
    /// The text area, gutter included.
    pub text: Rect,
    pub gutter: u16,
    pub tree: Rect,
    pub divider: Option<u16>,
    pub toggle: Rect,
    /// The tree's "changed" / "all files" switch, while reviewing.
    pub tree_mode: Rect,
    pub header_path: Rect,
    pub list: Rect,
    /// Breadcrumb segments in the listing header.
    pub crumbs: Vec<(Rect, PathBuf)>,
    pub buttons: Vec<(Rect, Button)>,
    pub body: Rect,
}

fn inside(r: Rect, x: u16, y: u16) -> bool {
    x >= r.x && x < r.x + r.width && y >= r.y && y < r.y + r.height
}

pub struct App {
    pub root: PathBuf,
    pub view: View,
    pub listing: Listing,
    pub tree: Tree,
    pub tree_visible: bool,
    pub tree_width: u16,
    pub show_hidden: bool,
    /// While reviewing, the tree lists only the changed files.
    pub changed_only: bool,
    pub doc: Option<Doc>,
    /// Waiting on "save changes?" before doing this.
    pub prompt: Option<After>,
    pub find: Option<String>,
    last_find: String,
    pub message: Option<(String, Instant, Tone)>,
    clipboard: String,
    /// Time, cell and count of the last click, for double and triple clicks.
    last_click: Option<(Instant, u16, u16, u8)>,
    drag: Drag,
    pub hit: Hit,
    /// Scroll the open file so the cursor shows, on the next draw.
    pub follow: bool,
    /// Scroll the listing so the selected row shows, on the next draw.
    pub list_follow: bool,
    typeahead: (String, Instant),
    last_disk_check: Instant,
    last_refresh: Instant,
    title: String,
    quit: bool,
    /// The keys chosen in Huckit's Preferences, read from its state file.
    pub keymap: Keymap,
    /// Vim's modes and commands, while the keymap is Vim.
    pub vim: Option<Vim>,
    /// When the state file last changed, to notice a new keymap.
    state_modified: Option<SystemTime>,
    /// Where a vim `/` or `?` search started, while its bar is open.
    search_from: Option<Pos>,
    /// The direction of the last vim search, for n and N.
    search_forward: bool,
    /// The terminal's cursor is a block (vim's Normal mode), not a bar.
    block_cursor: bool,
    /// With `--diff`: what changed since the base branch.
    pub review: Option<Review>,
}

/// `--diff`: the changes since the base branch, kept current by a thread.
pub struct Review {
    watcher: Watcher,
    /// None until git has answered, or when it couldn't say.
    pub changes: Option<Changes>,
    /// The open file's changed lines.
    pub hunks: Vec<Hunk>,
    /// Why there's nothing to show, when git couldn't say.
    pub failed: Option<String>,
    /// The first answer opens the first changed file.
    answered: bool,
}

/// Hidden files start out shown, dimmed: .env, .github and .claude are
/// often what you came to edit. ⌘⇧. hides them.
const SHOW_HIDDEN: bool = true;

impl App {
    fn new(root: PathBuf, open: Option<PathBuf>, diff: Option<Option<String>>) -> App {
        let (keymap, light, state_modified) = state::load_editor_prefs();
        crate::theme::set_light(light);
        let mut tree = Tree::new(root.clone());
        tree.rebuild(SHOW_HIDDEN, None);
        let mut app = App {
            listing: Listing::new(root.clone(), SHOW_HIDDEN),
            root,
            view: View::Listing,
            tree,
            tree_visible: true,
            tree_width: 30,
            show_hidden: SHOW_HIDDEN,
            changed_only: true,
            doc: None,
            prompt: None,
            find: None,
            last_find: String::new(),
            message: None,
            clipboard: String::new(),
            last_click: None,
            drag: Drag::None,
            hit: Hit::default(),
            follow: true,
            list_follow: true,
            typeahead: (String::new(), Instant::now()),
            last_disk_check: Instant::now(),
            last_refresh: Instant::now(),
            title: String::new(),
            quit: false,
            keymap,
            vim: (keymap == Keymap::Vim).then(Vim::new),
            state_modified,
            search_from: None,
            search_forward: true,
            block_cursor: false,
            review: None,
        };
        app.review = diff.map(|base| Review {
            watcher: Watcher::start(app.root.clone(), base),
            changes: None,
            hunks: Vec::new(),
            failed: None,
            answered: open.is_some(),
        });
        // A tab closed with unsaved edits left them behind; reopen that file.
        let target = open.or_else(|| Doc::recoveries_under(&app.root).into_iter().next());
        if let Some(path) = target {
            app.open(&path);
        }
        app
    }

    fn run(&mut self, term: &mut Term) -> std::io::Result<()> {
        let mut published: Option<(PathBuf, u64)> = None;
        while !self.quit && !hung_up() {
            self.update_title();
            self.update_cursor_shape();
            term.draw(|f| view::render(self, f))?;
            if event::poll(Duration::from_millis(250))? {
                self.handle(event::read()?);
                // Handle everything queued before drawing again.
                while !self.quit && !hung_up() && event::poll(Duration::ZERO)? {
                    self.handle(event::read()?);
                }
            }
            self.tick();
            self.publish_unsaved(&mut published);
        }
        Ok(())
    }

    /// Hand the watchdog the latest unsaved text, when it changed.
    fn publish_unsaved(&self, published: &mut Option<(PathBuf, u64)>) {
        let now = self.doc.as_ref().filter(|d| d.buffer.dirty()).map(|d| (d.path.clone(), d.buffer.revision()));
        if now == *published {
            return;
        }
        let text = self.doc.as_ref().and_then(|d| Some((d.path.clone(), d.unsaved()?)));
        if let Ok(mut guard) = UNSAVED.lock() {
            *guard = text;
        }
        *published = now;
    }

    fn update_title(&mut self) {
        let title = match (&self.view, &self.doc) {
            (View::Editor, Some(doc)) => format!("✎ {}{}", doc.name(), if doc.buffer.dirty() { " ●" } else { "" }),
            _ => format!("✎ {}", self.listing.dir.file_name().map(|n| n.to_string_lossy()).unwrap_or_default()),
        };
        if title != self.title {
            let _ = execute!(stdout(), terminal::SetTitle(&title));
            self.title = title;
        }
    }

    /// A block cursor in vim's Normal and Visual modes, a bar otherwise.
    fn update_cursor_shape(&mut self) {
        let block = self.view == View::Editor
            && self.find.is_none()
            && self.prompt.is_none()
            && self.vim.as_ref().is_some_and(Vim::block_cursor);
        if block != self.block_cursor {
            let shape = if block { cursor::SetCursorStyle::SteadyBlock } else { cursor::SetCursorStyle::SteadyBar };
            let _ = execute!(stdout(), shape);
            self.block_cursor = block;
        }
    }

    /// Picks up a keymap changed in Huckit's Preferences, and a switch
    /// between light and dark.
    fn check_keymap(&mut self) {
        let modified = state::state_modified();
        if modified == self.state_modified {
            return;
        }
        self.state_modified = modified;
        let (keymap, light, _) = state::load_editor_prefs();
        crate::theme::set_light(light);
        if keymap == self.keymap {
            return;
        }
        if let (Some(vim), Some(doc)) = (self.vim.as_mut(), self.doc.as_mut()) {
            vim.finish(&mut doc.buffer);
        }
        self.keymap = keymap;
        self.vim = (keymap == Keymap::Vim).then(Vim::new);
        if let (Some(vim), Some(doc)) = (self.vim.as_mut(), self.doc.as_mut()) {
            vim.sync(&mut doc.buffer);
        }
        self.say(
            match keymap {
                Keymap::Vim => "Vim keys are on. i to type, Esc for Normal mode, :w to save.",
                Keymap::Standard => "Standard keys are on.",
            },
            Tone::Info,
        );
    }

    pub fn search_forward(&self) -> bool {
        self.search_forward
    }

    /// Picks the wording for the keymap in use.
    pub fn keys<'a>(&self, standard: &'a str, vim: &'a str) -> &'a str {
        if self.vim.is_some() { vim } else { standard }
    }

    fn tick(&mut self) {
        self.take_changes();
        if self.last_disk_check.elapsed() >= Duration::from_secs(1) {
            self.last_disk_check = Instant::now();
            self.check_keymap();
            if let Some(doc) = &mut self.doc {
                let was = doc.changed_on_disk;
                if doc.check_disk() {
                    self.say("Reloaded: the file changed on disk.", Tone::Info);
                    self.refresh_hunks();
                } else if doc.changed_on_disk && !was {
                    self.say("The file changed on disk.", Tone::Warn);
                }
            }
        }
        if self.last_refresh.elapsed() >= Duration::from_secs(2) {
            self.last_refresh = Instant::now();
            self.listing.refresh(self.show_hidden);
            self.rebuild_tree();
        }
    }

    /// Read the file tree again: only the changes while reviewing with
    /// `changed_only`, or everything.
    fn rebuild_tree(&mut self) {
        let changes = self.review.as_ref().and_then(|r| r.changes.as_ref()).filter(|_| self.changed_only);
        self.tree.rebuild(self.show_hidden, changes);
    }

    /// Scroll the tree so `path`'s row shows.
    fn scroll_tree_to(&mut self, path: &Path) {
        if let Some(i) = self.tree.rows.iter().position(|r| r.path == path) {
            let h = self.hit.tree.height.max(1) as usize;
            if i < self.tree.scroll || i >= self.tree.scroll + h {
                self.tree.scroll = i.saturating_sub(h / 3);
            }
        }
    }

    /// ⌃L (⌘L): the tree lists only changed files, or all of them.
    fn toggle_changed_only(&mut self) {
        if self.review.as_ref().and_then(|r| r.changes.as_ref()).is_none() {
            self.say("Not showing changes. Open this from a worktree in Huckit's sidebar, or run huckit edit --diff.", Tone::Info);
            return;
        }
        self.changed_only = !self.changed_only;
        self.tree_visible = true;
        self.tree.scroll = 0;
        self.rebuild_tree();
        if let Some(path) = self.doc.as_ref().map(|d| d.path.clone()) {
            self.scroll_tree_to(&path);
        }
        self.say(if self.changed_only { "Files: changed only" } else { "Files: all" }, Tone::Info);
    }

    /// Take in what the review's thread found.
    fn take_changes(&mut self) {
        let Some(review) = &mut self.review else { return };
        let Some(update) = review.watcher.rx.try_iter().last() else { return };
        let first = !review.answered;
        review.answered = true;
        let changes = match update {
            Update::Failed(why) => {
                let new = review.failed.as_ref() != Some(&why);
                review.failed = Some(why.clone());
                review.changes = None;
                review.hunks.clear();
                if new {
                    self.say(why, Tone::Warn);
                }
                return;
            }
            Update::Changes(changes) => changes,
        };
        review.failed = None;
        let opened = changes.present().first().map(|p| p.to_path_buf());
        let base = changes.base.name.clone();
        let none = changes.files.is_empty();
        if first {
            // Open the folders on the way to each change, within reason,
            // for when the tree shows all files.
            for path in changes.present().into_iter().take(200) {
                self.tree.reveal(path);
            }
        }
        if let Some(review) = &mut self.review {
            review.changes = Some(changes);
        }
        self.rebuild_tree();
        if first && self.doc.is_none() {
            match opened {
                Some(path) => self.open(&path),
                None if none => self.say(format!("No changes from {base} yet."), Tone::Info),
                None => self.say(format!("Only deletions since {base}."), Tone::Info),
            }
        }
        self.refresh_hunks();
    }

    /// Ask git again which lines of the open file changed.
    fn refresh_hunks(&mut self) {
        let (Some(review), Some(doc)) = (&mut self.review, &self.doc) else { return };
        review.hunks = match &review.changes {
            Some(c) => changes::hunks(&c.top, &c.base.commit, &doc.path, c.status(&doc.path), doc.buffer.lines.len()),
            None => Vec::new(),
        };
    }

    /// ⌘J: the next change (⌘⇧J the one before), going on to the next
    /// changed file after the last.
    fn next_change(&mut self, forward: bool) {
        let Some(changes) = self.review.as_ref().and_then(|r| r.changes.clone()) else {
            self.say("Not showing changes. Open this from a worktree in Huckit's sidebar, or run huckit edit --diff.", Tone::Info);
            return;
        };
        let here = self.doc.as_ref().map(|d| (d.path.clone(), d.buffer.cursor.line));
        let lines = self.doc.as_ref().map_or(1, |d| d.buffer.lines.len());
        // Where each change shows: a removal from the end is on the last line.
        let starts: Vec<usize> = self.review.as_ref().unwrap().hunks.iter().map(|h| h.start.min(lines - 1)).collect();
        if let Some((path, line)) = &here
            && changes.status(path).is_some()
        {
            let target = if forward {
                starts.iter().copied().find(|s| s > line)
            } else {
                starts.iter().copied().rev().find(|s| s < line)
            };
            if let Some(start) = target {
                self.go_to_line(start);
                return;
            }
        }
        let files: Vec<PathBuf> = changes.present().into_iter().cloned().collect();
        if files.is_empty() {
            self.say(format!("No changes from {}.", changes.base.name), Tone::Info);
            return;
        }
        let at = here.as_ref().and_then(|(p, _)| files.iter().position(|f| f == p));
        let next = match (at, forward) {
            (Some(i), true) => (i + 1) % files.len(),
            (Some(i), false) => (i + files.len() - 1) % files.len(),
            (None, true) => files.iter().position(|f| here.as_ref().is_none_or(|(p, _)| changes::tree_order(f, p).is_gt())).unwrap_or(0),
            (None, false) => files.iter().rposition(|f| here.as_ref().is_none_or(|(p, _)| changes::tree_order(f, p).is_lt())).unwrap_or(files.len() - 1),
        };
        let path = files[next].clone();
        if here.as_ref().is_some_and(|(p, _)| *p == path) {
            // The only changed file: round to its first change, or its last.
            if let Some(&s) = if forward { starts.first() } else { starts.last() } {
                self.go_to_line(s);
            }
            return;
        }
        if self.doc.as_ref().is_some_and(|d| d.buffer.dirty()) {
            self.prompt = Some(After::Open(path));
        } else {
            self.open(&path);
            if !forward && let Some(h) = self.review.as_ref().and_then(|r| r.hunks.last()).copied() {
                self.go_to_line(h.start);
            }
        }
    }

    fn go_to_line(&mut self, line: usize) {
        let Some(doc) = &mut self.doc else { return };
        let line = line.min(doc.buffer.lines.len().saturating_sub(1));
        doc.buffer.move_to(Pos::new(line, 0), false);
        // Show some of what's above it.
        let h = self.hit.text.height.max(1) as usize;
        if line < doc.scroll_y || line >= doc.scroll_y + h {
            doc.scroll_y = line.saturating_sub(h / 4);
        }
        if let (Some(vim), Some(doc)) = (self.vim.as_mut(), self.doc.as_mut()) {
            vim.sync(&mut doc.buffer);
        }
        self.view = View::Editor;
        self.follow = true;
    }

    pub fn say(&mut self, text: impl Into<String>, tone: Tone) {
        self.message = Some((text.into(), Instant::now(), tone));
    }

    // ---- files -----------------------------------------------------------

    /// Open a file, first asking about unsaved edits to the current one.
    fn request_open(&mut self, path: &Path) {
        if let Some(doc) = &self.doc {
            if doc.path == path {
                self.view = View::Editor;
                return;
            }
            if doc.buffer.dirty() {
                self.prompt = Some(After::Open(path.to_path_buf()));
                return;
            }
        }
        self.open(path);
    }

    fn open(&mut self, path: &Path) {
        match Doc::open(path) {
            Ok(mut doc) => {
                if doc.take_recovery() {
                    let keys = self.keys("⌃S keeps them, ⌃R goes back", ":w keeps them, :e! goes back");
                    self.say(format!("Restored unsaved edits from a closed tab. {keys} to the file."), Tone::Warn);
                } else if let Some(why) = &doc.read_only {
                    self.say(why.clone(), Tone::Warn);
                } else {
                    self.message = None;
                }
                self.tree.reveal(path);
                self.rebuild_tree();
                self.scroll_tree_to(path);
                self.doc = Some(doc);
                self.view = View::Editor;
                self.find = None;
                self.follow = true;
                self.refresh_hunks();
                if let Some(first) = self.review.as_ref().and_then(|r| r.hunks.first()).copied() {
                    self.go_to_line(first.start);
                }
            }
            Err(e) => self.say(e, Tone::Error),
        }
    }

    fn close_doc(&mut self) {
        if let Some(doc) = self.doc.take() {
            if let Some(dir) = doc.path.parent() {
                self.listing = Listing::new(dir.to_path_buf(), self.show_hidden);
                self.listing.select_name(&doc.name());
            }
        }
        self.view = View::Listing;
        self.find = None;
    }

    fn request(&mut self, after: After) {
        if self.doc.as_ref().is_some_and(|d| d.buffer.dirty()) {
            self.prompt = Some(after);
        } else {
            self.finish(after);
        }
    }

    fn finish(&mut self, after: After) {
        self.prompt = None;
        match after {
            After::Quit => self.quit = true,
            After::Open(p) => self.open(&p),
            After::Close => self.close_doc(),
        }
    }

    fn answer(&mut self, button: Button) {
        let Some(after) = self.prompt.clone() else { return };
        match button {
            Button::Save => {
                if self.save() {
                    self.finish(after);
                } else {
                    self.prompt = None;
                }
            }
            Button::Discard => self.finish(after),
            Button::Cancel => self.prompt = None,
        }
    }

    fn save(&mut self) -> bool {
        let Some(doc) = &mut self.doc else { return false };
        match doc.save() {
            Ok(()) => {
                let name = doc.name();
                self.say(format!("Saved {name}"), Tone::Info);
                self.rebuild_tree();
                self.refresh_hunks();
                if let Some(r) = &self.review {
                    r.watcher.poke();
                }
                true
            }
            Err(e) => {
                self.say(e, Tone::Error);
                false
            }
        }
    }

    fn enter_dir(&mut self, dir: PathBuf) {
        let from = self.listing.dir.clone();
        self.listing = Listing::new(dir, self.show_hidden);
        self.list_follow = true;
        // Going up selects the folder we came from.
        if let Ok(rest) = from.strip_prefix(&self.listing.dir)
            && let Some(first) = rest.components().next()
        {
            self.listing.select_name(&first.as_os_str().to_string_lossy());
        }
        self.view = View::Listing;
    }

    fn activate_row(&mut self, row: usize) {
        self.listing.selected = row;
        match self.listing.entry(row).cloned() {
            None => {
                if let Some(parent) = self.listing.dir.parent() {
                    self.enter_dir(parent.to_path_buf());
                }
            }
            Some(e) if e.is_dir => self.enter_dir(e.path),
            Some(e) => self.request_open(&e.path),
        }
    }

    fn toggle_hidden(&mut self) {
        self.show_hidden = !self.show_hidden;
        self.listing.refresh(self.show_hidden);
        self.rebuild_tree();
        self.say(if self.show_hidden { "Showing hidden files" } else { "Hiding hidden files" }, Tone::Info);
    }

    // ---- clipboard -------------------------------------------------------

    fn copy(&mut self, text: String) {
        let copied = cfg!(target_os = "macos")
            && std::process::Command::new("pbcopy")
                .stdin(std::process::Stdio::piped())
                .spawn()
                .and_then(|mut child| {
                    child.stdin.take().unwrap().write_all(text.as_bytes())?;
                    child.wait()
                })
                .is_ok_and(|s| s.success());
        if !copied {
            // OSC 52: the terminal puts it on the clipboard.
            let _ = write!(stdout(), "\x1b]52;c;{}\x07", base64(text.as_bytes()));
            let _ = stdout().flush();
        }
        self.clipboard = text;
    }

    fn paste_text(&self) -> String {
        system_paste(&self.clipboard)
    }

    // ---- events ----------------------------------------------------------

    fn handle(&mut self, ev: Event) {
        match ev {
            Event::Key(k) if k.kind != KeyEventKind::Release => self.key(k),
            Event::Mouse(m) => self.mouse(m),
            Event::Paste(text) => self.paste(&text),
            _ => {}
        }
    }

    fn paste(&mut self, text: &str) {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        if let Some(q) = &mut self.find {
            q.push_str(text.lines().next().unwrap_or(""));
            self.find_next(true, true);
            return;
        }
        if self.view == View::Editor && self.editable() {
            let doc = self.doc.as_mut().unwrap();
            doc.buffer.insert(&text, EditKind::Other);
            self.follow = true;
            if let Some(vim) = self.vim.as_mut() {
                vim.sync(&mut doc.buffer);
            }
        }
    }

    /// The open file can be changed; says why not if it can't.
    fn editable(&mut self) -> bool {
        match self.doc.as_ref().map(|d| d.read_only.clone()) {
            Some(None) => true,
            Some(Some(why)) => {
                self.say(format!("Read-only. {why}"), Tone::Warn);
                false
            }
            None => false,
        }
    }

    fn key(&mut self, k: KeyEvent) {
        let m = k.modifiers;
        let ctrl = m.contains(KeyModifiers::CONTROL);
        let sup = m.contains(KeyModifiers::SUPER);

        if self.prompt.is_some() {
            match k.code {
                KeyCode::Char('s' | 'S') => self.answer(Button::Save),
                KeyCode::Char('d' | 'D' | 'n' | 'N') => self.answer(Button::Discard),
                KeyCode::Esc | KeyCode::Char('c' | 'C') => self.answer(Button::Cancel),
                KeyCode::Enter => self.answer(Button::Save),
                _ => {}
            }
            return;
        }
        if (ctrl || sup) && matches!(k.code, KeyCode::Char('q')) {
            self.request(After::Quit);
            return;
        }
        // ⌘⇧. hides or shows hidden files anywhere, as in Finder.
        if sup && matches!(k.code, KeyCode::Char('.' | '>')) {
            self.toggle_hidden();
            return;
        }
        match self.view {
            View::Listing => self.listing_key(k),
            View::Editor if self.find.is_some() && self.vim.is_some() => self.vim_find_key(k),
            View::Editor if self.find.is_some() => self.find_key(k),
            View::Editor if self.vim.is_some() && self.doc.is_some() => self.vim_key(k),
            View::Editor => self.editor_key(k),
        }
    }

    // ---- vim -------------------------------------------------------------

    fn vim_key(&mut self, k: KeyEvent) {
        let page = self.hit.text.height.max(1) as usize;
        let fallback = self.clipboard.clone();
        let clipboard = move || system_paste(&fallback);
        let (Some(vim), Some(doc)) = (self.vim.as_mut(), self.doc.as_mut()) else { return };
        let env = Env { page, top: doc.scroll_y, read_only: doc.read_only.is_some(), clipboard: &clipboard };
        let out = vim.key(&mut doc.buffer, k, &env);
        self.follow = true;
        if !out.handled {
            // ⌘ and ⌃ shortcuts vim doesn't use: save, find, the file tree.
            self.editor_key(k);
            if let (Some(vim), Some(doc)) = (self.vim.as_mut(), self.doc.as_mut()) {
                vim.sync(&mut doc.buffer);
            }
        }
        for action in out.actions {
            self.vim_action(action);
        }
    }

    fn vim_action(&mut self, action: Action) {
        let dirty = self.doc.as_ref().is_some_and(|d| d.buffer.dirty());
        match action {
            Action::Save => {
                self.save();
            }
            Action::Quit if dirty => self.say("Unsaved changes. :w saves them, :q! quits without saving.", Tone::Warn),
            Action::Quit | Action::ForceQuit => self.quit = true,
            Action::SaveQuit { always } => {
                if (!always && !dirty) || self.save() {
                    self.quit = true;
                }
            }
            Action::Reload => {
                let Some(doc) = self.doc.as_mut() else { return };
                match doc.reload() {
                    Ok(()) => self.say("Reloaded from disk", Tone::Info),
                    Err(e) => self.say(e, Tone::Error),
                }
                self.refresh_hunks();
                if let (Some(vim), Some(doc)) = (self.vim.as_mut(), self.doc.as_mut()) {
                    vim.sync(&mut doc.buffer);
                }
            }
            Action::Search { forward } => {
                self.search_forward = forward;
                self.search_from = self.doc.as_ref().map(|d| d.buffer.cursor);
                self.find = Some(String::new());
            }
            Action::SearchNext { reverse } => {
                let query = self.last_find.clone();
                self.vim_search(&query, self.search_forward != reverse);
            }
            Action::SearchWord { word, forward } => {
                self.last_find = word.clone();
                self.search_forward = forward;
                self.vim_search(&word, forward);
            }
            Action::Copy(text) => self.copy(text),
            Action::Info(text) => self.say(text, Tone::Info),
            Action::Warn(text) => self.say(text, Tone::Warn),
            Action::ReadOnly => {
                self.editable();
            }
        }
    }

    /// Moves to the next match of `query` after the cursor (or before it).
    fn vim_search(&mut self, query: &str, forward: bool) {
        if query.is_empty() {
            self.say("No previous search", Tone::Warn);
            return;
        }
        let (Some(vim), Some(doc)) = (self.vim.as_mut(), self.doc.as_mut()) else { return };
        let from = doc.buffer.cursor;
        match doc.buffer.find_from(query, from, Pos::new(from.line, from.col + 1), forward) {
            Some((s, _)) => {
                vim.jump(&mut doc.buffer, s);
                self.follow = true;
            }
            None => self.say(format!("No match for “{query}”"), Tone::Warn),
        }
    }

    /// The search bar under vim keys: it searches from where it was opened,
    /// Enter goes to the match and Esc goes back.
    fn vim_find_key(&mut self, k: KeyEvent) {
        let Some(doc) = self.doc.as_ref() else { return };
        let origin = *self.search_from.get_or_insert(doc.buffer.cursor);
        let typing = !k.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::SUPER);
        let q = self.find.as_mut().unwrap();
        match k.code {
            KeyCode::Esc => self.end_vim_search(None, origin),
            KeyCode::Enter => {
                let query = std::mem::take(q);
                self.end_vim_search(Some(query), origin);
            }
            KeyCode::Backspace => {
                if q.pop().is_none() {
                    self.end_vim_search(None, origin);
                } else {
                    self.vim_search_preview(origin);
                }
            }
            KeyCode::Char(c) if typing => {
                q.push(c);
                self.vim_search_preview(origin);
            }
            _ => {}
        }
    }

    /// Selects the match the search would go to, as it's typed.
    fn vim_search_preview(&mut self, origin: Pos) {
        let query = self.find.clone().unwrap_or_default();
        let forward = self.search_forward;
        let Some(doc) = self.doc.as_mut() else { return };
        let b = &mut doc.buffer;
        match b.find_from(&query, origin, Pos::new(origin.line, origin.col + 1), forward) {
            Some((s, e)) => b.select(s, e),
            None => b.move_to(origin, false),
        }
        self.follow = true;
    }

    fn end_vim_search(&mut self, query: Option<String>, origin: Pos) {
        self.find = None;
        self.search_from = None;
        let query = query.filter(|q| !q.is_empty());
        if let Some(q) = &query {
            self.last_find = q.clone();
        }
        let found = query.as_deref().and_then(|q| {
            let b = &self.doc.as_ref()?.buffer;
            b.find_from(q, origin, Pos::new(origin.line, origin.col + 1), self.search_forward).map(|(s, _)| s)
        });
        if let Some(q) = &query
            && found.is_none()
        {
            self.say(format!("No match for “{q}”"), Tone::Warn);
        }
        if let (Some(vim), Some(doc)) = (self.vim.as_mut(), self.doc.as_mut()) {
            vim.jump(&mut doc.buffer, found.unwrap_or(origin));
        }
        self.follow = true;
    }

    fn listing_key(&mut self, k: KeyEvent) {
        self.list_follow = true;
        let n = self.listing.len();
        let page = self.hit.list.height.max(2) as usize - 1;
        let sel = self.listing.selected;
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        match k.code {
            KeyCode::Up => self.listing.selected = sel.saturating_sub(1),
            KeyCode::Down => self.listing.selected = (sel + 1).min(n.saturating_sub(1)),
            KeyCode::PageUp => self.listing.selected = sel.saturating_sub(page),
            KeyCode::PageDown => self.listing.selected = (sel + page).min(n.saturating_sub(1)),
            KeyCode::Home => self.listing.selected = 0,
            KeyCode::End => self.listing.selected = n.saturating_sub(1),
            KeyCode::Enter | KeyCode::Right => self.activate_row(sel),
            KeyCode::Left | KeyCode::Backspace => {
                if let Some(parent) = self.listing.dir.parent() {
                    self.enter_dir(parent.to_path_buf());
                }
            }
            KeyCode::Esc if self.doc.is_some() => self.view = View::Editor,
            KeyCode::Char('j' | 'J') if k.modifiers.contains(KeyModifiers::SUPER) => {
                self.next_change(!k.modifiers.contains(KeyModifiers::SHIFT))
            }
            KeyCode::Char(c) if !ctrl && !k.modifiers.contains(KeyModifiers::SUPER) => {
                // Starting a name with . shows hidden files, to jump to one.
                let new_name = self.typeahead.0.is_empty() || self.typeahead.1.elapsed() > Duration::from_millis(900);
                if c == '.' && new_name && !self.show_hidden {
                    self.toggle_hidden();
                }
                // Type the start of a name to jump to it.
                let (typed, at) = &mut self.typeahead;
                if at.elapsed() > Duration::from_millis(900) {
                    typed.clear();
                }
                typed.extend(c.to_lowercase());
                *at = Instant::now();
                let typed = typed.clone();
                let off = self.listing.has_parent() as usize;
                if let Some(i) = self.listing.entries.iter().position(|e| e.name.to_lowercase().starts_with(&typed)) {
                    self.listing.selected = i + off;
                }
            }
            _ => {}
        }
    }

    fn find_key(&mut self, k: KeyEvent) {
        let q = self.find.as_mut().unwrap();
        match k.code {
            KeyCode::Esc => self.find = None,
            // Shift+Enter arrives as Alt+Enter from Huckit.
            KeyCode::Enter if k.modifiers.intersects(KeyModifiers::SHIFT | KeyModifiers::ALT) => {
                self.find_next(false, false)
            }
            KeyCode::Enter | KeyCode::Down => self.find_next(true, false),
            KeyCode::Up => self.find_next(false, false),
            KeyCode::Backspace => {
                q.pop();
                self.find_next(true, true);
            }
            KeyCode::Char('f' | 'g') if k.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::SUPER) => {
                self.find_next(!k.modifiers.contains(KeyModifiers::SHIFT), false)
            }
            KeyCode::Char(c) if !k.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::SUPER) => {
                q.push(c);
                self.find_next(true, true);
            }
            _ => {}
        }
    }

    /// Select the next match. `again` searches from the current match's start,
    /// so typing more of the query keeps the same match when it still fits.
    fn find_next(&mut self, forward: bool, again: bool) {
        let query = self.find.clone().unwrap_or_else(|| self.last_find.clone());
        if query.is_empty() {
            return;
        }
        self.last_find = query.clone();
        let Some(doc) = &mut self.doc else { return };
        let b = &mut doc.buffer;
        if again && let Some((s, _)) = b.selection() {
            b.move_to(s, false);
        }
        match b.find(&query, forward) {
            Some((s, e)) => {
                b.select(s, e);
                self.follow = true;
            }
            None => self.say(format!("No match for “{query}”"), Tone::Warn),
        }
    }

    fn editor_key(&mut self, k: KeyEvent) {
        let m = k.modifiers;
        let ctrl = m.contains(KeyModifiers::CONTROL);
        let sup = m.contains(KeyModifiers::SUPER);
        let alt = m.contains(KeyModifiers::ALT);
        let shift = m.contains(KeyModifiers::SHIFT);
        let cmd = ctrl || sup;
        let text_h = self.hit.text.height.max(2) as usize;
        if self.doc.is_none() {
            self.view = View::Listing;
            return;
        }
        self.follow = true;

        // Shortcuts that don't change the text.
        if cmd && let KeyCode::Char(c) = k.code {
            let c = c.to_ascii_lowercase();
            match c {
                's' => {
                    self.save();
                    return;
                }
                'f' => {
                    let seed = self.doc.as_ref().and_then(|d| d.buffer.selected_text()).filter(|t| !t.contains('\n'));
                    self.find = Some(seed.unwrap_or_default());
                    return;
                }
                'g' => {
                    self.find_next(!shift, false);
                    return;
                }
                'b' => {
                    self.tree_visible = !self.tree_visible;
                    return;
                }
                'l' => {
                    self.toggle_changed_only();
                    return;
                }
                'j' if sup => {
                    self.next_change(!shift);
                    return;
                }
                'c' => {
                    if let Some(t) = self.doc.as_ref().and_then(|d| d.buffer.selected_text()) {
                        self.copy(t);
                    }
                    return;
                }
                'w' if ctrl => {
                    self.request(After::Close);
                    return;
                }
                'o' if ctrl => {
                    self.view = View::Listing;
                    return;
                }
                'r' if ctrl => {
                    let doc = self.doc.as_mut().unwrap();
                    match doc.reload() {
                        Ok(()) => self.say("Reloaded from disk", Tone::Info),
                        Err(e) => self.say(e, Tone::Error),
                    }
                    self.refresh_hunks();
                    return;
                }
                'a' if sup => {
                    self.doc.as_mut().unwrap().buffer.select_all();
                    self.follow = false;
                    return;
                }
                'a' if ctrl => {
                    self.doc.as_mut().unwrap().buffer.home(shift);
                    return;
                }
                'e' if ctrl => {
                    self.doc.as_mut().unwrap().buffer.line_end(shift);
                    return;
                }
                _ => {}
            }
        }

        // Movement.
        {
            let b = &mut self.doc.as_mut().unwrap().buffer;
            let moved = match k.code {
                KeyCode::Left if sup => {
                    b.home(shift);
                    true
                }
                KeyCode::Right if sup => {
                    b.line_end(shift);
                    true
                }
                KeyCode::Left if alt || ctrl => {
                    let p = b.word_left_of(b.cursor);
                    b.move_to(p, shift);
                    true
                }
                KeyCode::Right if alt || ctrl => {
                    let p = b.word_right_of(b.cursor);
                    b.move_to(p, shift);
                    true
                }
                // ⌥← and ⌥→ arrive as ESC b and ESC f.
                KeyCode::Char('b') if alt && !ctrl => {
                    let p = b.word_left_of(b.cursor);
                    b.move_to(p, shift);
                    true
                }
                KeyCode::Char('f') if alt && !ctrl => {
                    let p = b.word_right_of(b.cursor);
                    b.move_to(p, shift);
                    true
                }
                KeyCode::Left => {
                    b.left(shift);
                    true
                }
                KeyCode::Right => {
                    b.right(shift);
                    true
                }
                KeyCode::Up if sup || ctrl => {
                    b.move_to(Pos::default(), shift);
                    true
                }
                KeyCode::Down if sup || ctrl => {
                    b.move_to(b.end(), shift);
                    true
                }
                KeyCode::Up => {
                    b.vertical(-1, shift);
                    true
                }
                KeyCode::Down => {
                    b.vertical(1, shift);
                    true
                }
                KeyCode::PageUp => {
                    b.vertical(-(text_h as isize - 1), shift);
                    true
                }
                KeyCode::PageDown => {
                    b.vertical(text_h as isize - 1, shift);
                    true
                }
                KeyCode::Home if ctrl => {
                    b.move_to(Pos::default(), shift);
                    true
                }
                KeyCode::End if ctrl => {
                    b.move_to(b.end(), shift);
                    true
                }
                KeyCode::Home => {
                    b.home(shift);
                    true
                }
                KeyCode::End => {
                    b.line_end(shift);
                    true
                }
                KeyCode::Esc => {
                    b.anchor = None;
                    true
                }
                _ => false,
            };
            if moved {
                return;
            }
        }

        // Everything below changes the text.
        let changes = match k.code {
            KeyCode::Char(c) => !(cmd || alt) || (cmd && matches!(c.to_ascii_lowercase(), 'x' | 'v' | 'z' | 'y' | 'u')) || (alt && c == 'd'),
            KeyCode::Enter | KeyCode::Tab | KeyCode::BackTab | KeyCode::Backspace | KeyCode::Delete => true,
            _ => false,
        };
        if !changes || !self.editable() {
            return;
        }
        let pasted = if cmd && matches!(k.code, KeyCode::Char('v' | 'V')) { Some(self.paste_text()) } else { None };
        let mut cut = None;
        let doc = self.doc.as_mut().unwrap();
        let b = &mut doc.buffer;
        match k.code {
            KeyCode::Char(c) if cmd => match c.to_ascii_lowercase() {
                'z' if shift => {
                    b.redo();
                }
                'z' => {
                    b.undo();
                }
                'y' => {
                    b.redo();
                }
                'x' => {
                    if let Some(t) = b.selected_text() {
                        cut = Some(t);
                        b.insert("", EditKind::Other);
                    }
                }
                'v' => {
                    let text = pasted.unwrap_or_default().replace("\r\n", "\n");
                    b.insert(&text, EditKind::Other);
                }
                'u' => {
                    let start = Pos::new(b.cursor.line, 0);
                    b.delete_to(start);
                }
                _ => {}
            },
            KeyCode::Char('d') if alt => {
                let p = b.word_right_of(b.cursor);
                b.delete_to(p);
            }
            KeyCode::Char(c) => {
                let mut s = [0u8; 4];
                b.insert(c.encode_utf8(&mut s), EditKind::Typing);
            }
            KeyCode::Enter => b.newline(),
            KeyCode::Tab => b.tab(),
            KeyCode::BackTab => b.indent_lines(false),
            KeyCode::Backspace if sup => {
                let start = Pos::new(b.cursor.line, 0);
                b.delete_to(start);
            }
            KeyCode::Backspace if alt || ctrl => {
                let p = b.word_left_of(b.cursor);
                b.delete_to(p);
            }
            KeyCode::Backspace => b.backspace(),
            KeyCode::Delete if alt || ctrl => {
                let p = b.word_right_of(b.cursor);
                b.delete_to(p);
            }
            KeyCode::Delete => b.delete(),
            _ => {}
        }
        if let Some(t) = cut {
            self.copy(t);
        }
    }

    // ---- mouse -----------------------------------------------------------

    fn mouse(&mut self, m: MouseEvent) {
        // A click ends vim's Visual mode; a finished drag starts it.
        if let (Some(vim), Some(doc)) = (self.vim.as_mut(), self.doc.as_mut()) {
            match m.kind {
                MouseEventKind::Down(MouseButton::Left) => vim.mouse_down(&mut doc.buffer),
                MouseEventKind::Up(_) => {
                    self.mouse_events(m);
                    if let (Some(vim), Some(doc)) = (self.vim.as_mut(), self.doc.as_mut()) {
                        vim.sync(&mut doc.buffer);
                    }
                    return;
                }
                _ => {}
            }
        }
        self.mouse_events(m);
    }

    fn mouse_events(&mut self, m: MouseEvent) {
        let (x, y) = (m.column, m.row);
        match m.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                let count = match self.last_click {
                    Some((t, lx, ly, n)) if t.elapsed() < Duration::from_millis(450) && lx == x && ly == y => n % 3 + 1,
                    _ => 1,
                };
                self.last_click = Some((Instant::now(), x, y, count));
                self.click(x, y, count, m.modifiers.contains(KeyModifiers::SHIFT));
            }
            MouseEventKind::Drag(MouseButton::Left) => match self.drag {
                Drag::Text => {
                    let t = self.hit.text;
                    if let Some(doc) = &mut self.doc {
                        if y < t.y {
                            doc.scroll_y = doc.scroll_y.saturating_sub(1);
                        } else if y >= t.y + t.height {
                            doc.scroll_y = (doc.scroll_y + 1).min(doc.buffer.lines.len().saturating_sub(1));
                        }
                    }
                    if let Some(p) = self.pos_at(x, y) {
                        self.doc.as_mut().unwrap().buffer.move_to(p, true);
                    }
                }
                Drag::Divider => {
                    let body = self.hit.body;
                    let right = body.x + body.width;
                    self.tree_width = right.saturating_sub(x + 1).clamp(12, (body.width / 2).max(12));
                }
                Drag::None => {}
            },
            MouseEventKind::Up(_) => self.drag = Drag::None,
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                let delta: isize = if m.kind == MouseEventKind::ScrollUp { -3 } else { 3 };
                self.scroll(x, y, delta);
            }
            _ => {}
        }
    }

    fn scroll(&mut self, x: u16, y: u16, delta: isize) {
        let add = |v: usize, max: usize| (v as isize + delta).clamp(0, max as isize) as usize;
        if self.view == View::Listing {
            let max = self.listing.len().saturating_sub(self.hit.list.height as usize);
            self.listing.scroll = add(self.listing.scroll, max);
        } else if self.tree_visible && inside(self.hit.tree, x, y) {
            let max = self.tree.rows.len().saturating_sub(self.hit.tree.height as usize);
            self.tree.scroll = add(self.tree.scroll, max);
        } else if let Some(doc) = &mut self.doc {
            doc.scroll_y = add(doc.scroll_y, doc.buffer.lines.len().saturating_sub(1));
            self.follow = false;
        }
    }

    /// The text position under a cell of the text area (or nearest to it).
    fn pos_at(&self, x: u16, y: u16) -> Option<Pos> {
        let doc = self.doc.as_ref()?;
        let t = self.hit.text;
        let row = y.clamp(t.y, (t.y + t.height).saturating_sub(1)) - t.y;
        let line = doc.scroll_y + row as usize;
        if line >= doc.buffer.lines.len() {
            return Some(doc.buffer.end());
        }
        let left = t.x + self.hit.gutter;
        let dx = x.saturating_sub(left) as usize;
        let col = buffer::col_at_display(&doc.buffer.lines[line], doc.scroll_x + dx);
        Some(Pos::new(line, col))
    }

    fn click(&mut self, x: u16, y: u16, count: u8, shift: bool) {
        if self.prompt.is_some() {
            if let Some(&(_, b)) = self.hit.buttons.iter().find(|(r, _)| inside(*r, x, y)) {
                self.answer(b);
            }
            return;
        }
        if self.view == View::Listing {
            if let Some((_, dir)) = self.hit.crumbs.iter().find(|(r, _)| inside(*r, x, y)) {
                self.enter_dir(dir.clone());
            } else if inside(self.hit.list, x, y) {
                let row = self.listing.scroll + (y - self.hit.list.y) as usize;
                if row < self.listing.len() {
                    self.activate_row(row);
                }
            }
            return;
        }
        if inside(self.hit.toggle, x, y) {
            self.tree_visible = !self.tree_visible;
            return;
        }
        if inside(self.hit.tree_mode, x, y) {
            self.toggle_changed_only();
            return;
        }
        if inside(self.hit.header_path, x, y) {
            if let Some(dir) = self.doc.as_ref().and_then(|d| d.path.parent()).map(Path::to_path_buf) {
                let name = self.doc.as_ref().unwrap().name();
                self.listing = Listing::new(dir, self.show_hidden);
                self.listing.select_name(&name);
                self.view = View::Listing;
            }
            return;
        }
        if self.hit.divider.is_some_and(|d| x == d) && inside(self.hit.body, x, y) {
            self.drag = Drag::Divider;
            return;
        }
        if self.tree_visible && inside(self.hit.tree, x, y) {
            let i = self.tree.scroll + (y - self.hit.tree.y) as usize;
            if let Some(row) = self.tree.rows.get(i).cloned() {
                if row.is_dir {
                    self.tree.toggle(&row.path);
                    self.rebuild_tree();
                } else {
                    self.request_open(&row.path);
                }
            }
            return;
        }
        if inside(self.hit.text, x, y)
            && let Some(p) = self.pos_at(x, y)
        {
            self.find = None;
            let b = &mut self.doc.as_mut().unwrap().buffer;
            match count {
                1 => b.move_to(p, shift),
                2 => {
                    let (s, e) = b.word_at(p);
                    b.select(s, e);
                }
                _ => {
                    let next = if p.line + 1 < b.lines.len() { Pos::new(p.line + 1, 0) } else { Pos::new(p.line, b.line_len(p.line)) };
                    b.select(Pos::new(p.line, 0), next);
                }
            }
            self.drag = Drag::Text;
            self.follow = false;
        }
    }
}

/// The system clipboard, or `fallback` (our own last copy) where there's none.
fn system_paste(fallback: &str) -> String {
    if cfg!(target_os = "macos")
        && let Ok(out) = std::process::Command::new("pbpaste").output()
        && out.status.success()
    {
        return String::from_utf8_lossy(&out.stdout).into_owned();
    }
    fallback.to_string()
}

fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_files_are_shown_and_dot_jumps_to_them() {
        let dir = std::env::temp_dir().join(format!("huckit-hidden-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        for name in [".env", "main.rs", "README.md"] {
            std::fs::write(dir.join(name), "x").unwrap();
        }
        let mut app = App::new(dir.clone(), None, None);
        let names = |app: &App| app.listing.entries.iter().map(|e| e.name.clone()).collect::<Vec<_>>();
        assert!(names(&app).contains(&".env".to_string()));
        let press = |app: &mut App, c: char, m: KeyModifiers| app.key(KeyEvent::new(KeyCode::Char(c), m));
        let selected = |app: &App| {
            let off = app.listing.has_parent() as usize;
            app.listing.entries[app.listing.selected - off].name.clone()
        };

        // . starts a name; it no longer hides them.
        press(&mut app, '.', KeyModifiers::NONE);
        press(&mut app, 'e', KeyModifiers::NONE);
        assert!(app.show_hidden);
        assert_eq!(selected(&app), ".env");

        // ⌘⇧. hides them, as in Finder...
        press(&mut app, '.', KeyModifiers::SUPER | KeyModifiers::SHIFT);
        assert!(!names(&app).contains(&".env".to_string()));
        // ...and typing a . brings them back to jump to one.
        app.typeahead.0.clear();
        press(&mut app, '.', KeyModifiers::NONE);
        assert!(app.show_hidden);
        assert_eq!(selected(&app), ".env");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn base64() {
        assert_eq!(super::base64(b"hi"), "aGk=");
        assert_eq!(super::base64(b"abc"), "YWJj");
        assert_eq!(super::base64(b"a"), "YQ==");
    }
}
