//! One terminal: a PTY running a shell, and the emulator state it drives.
//!
//! This knows nothing about the UI, so it can be tested headlessly.

use std::borrow::Cow;
use std::collections::HashMap;
use std::os::fd::AsRawFd;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use alacritty_terminal::event::{Event, EventListener, WindowSize};
use alacritty_terminal::event_loop::{EventLoop, EventLoopSender, Msg};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::test::TermSize;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::{self, Term};
use alacritty_terminal::tty;
use alacritty_terminal::vte::ansi::Rgb;

use crate::theme;

/// Lines of scrollback per tab. Rows are allocated as they fill, so a quiet
/// tab costs little, but this bounds a chatty one.
pub const SCROLLBACK: usize = 5_000;

/// Called when the terminal has new content. The flag says whether the tab
/// is the one on screen, so background tabs can repaint lazily.
pub type Waker = Arc<dyn Fn(bool) + Send + Sync>;

/// State the PTY thread shares with the UI.
pub struct Shared {
    pub last_output_ms: AtomicU64,
    pub bell: AtomicBool,
    pub exited: AtomicBool,
    pub visible: AtomicBool,
    pub title: Mutex<Option<String>>,
    /// Text a program asked us to put on the clipboard (OSC 52).
    pub clipboard: Mutex<Option<String>>,
    size: Mutex<WindowSize>,
    sender: OnceLock<EventLoopSender>,
    waker: Waker,
}

impl Shared {
    fn write(&self, bytes: Vec<u8>) {
        if let Some(sender) = self.sender.get() {
            let _ = sender.send(Msg::Input(Cow::Owned(bytes)));
        }
    }

    fn wake(&self) {
        (self.waker)(self.visible.load(Ordering::Relaxed));
    }
}

#[derive(Clone)]
pub struct Listener(Arc<Shared>);

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        let shared = &self.0;
        match event {
            Event::Wakeup => {
                shared.last_output_ms.store(now_ms(), Ordering::Relaxed);
                shared.wake();
            }
            Event::Title(title) => {
                *shared.title.lock().unwrap() = Some(title);
                shared.wake();
            }
            Event::ResetTitle => *shared.title.lock().unwrap() = None,
            Event::Bell => {
                shared.bell.store(true, Ordering::Relaxed);
                shared.wake();
            }
            // Replies to queries the program made (cursor position, device
            // attributes, ...). TUIs like Claude Code hang without these, so
            // answer straight from the PTY thread.
            Event::PtyWrite(text) => shared.write(text.into_bytes()),
            Event::ColorRequest(index, format) => {
                let [r, g, b] = theme::palette(index);
                shared.write(format(Rgb { r, g, b }).into_bytes());
            }
            Event::TextAreaSizeRequest(format) => {
                let size = *shared.size.lock().unwrap();
                shared.write(format(size).into_bytes());
            }
            Event::ClipboardStore(_, text) => {
                *shared.clipboard.lock().unwrap() = Some(text);
                shared.wake();
            }
            Event::ChildExit(_) | Event::Exit => {
                shared.exited.store(true, Ordering::Relaxed);
                shared.wake();
            }
            _ => {}
        }
    }
}

pub struct SpawnOptions {
    pub cwd: PathBuf,
    /// The program and its arguments. `None` runs the user's login shell.
    pub program: Option<(String, Vec<String>)>,
    pub env: HashMap<String, String>,
    pub cols: u16,
    pub rows: u16,
    pub cell_width: u16,
    pub cell_height: u16,
}

pub struct Session {
    pub term: Arc<FairMutex<Term<Listener>>>,
    pub shared: Arc<Shared>,
    /// The shell (or whatever program) the PTY was started with.
    pub pid: i32,
    pub master_fd: i32,
    sender: EventLoopSender,
    cols: u16,
    rows: u16,
}

/// `$SHELL`, or the login shell from the user database when an app launched
/// from Finder doesn't have one.
pub fn user_shell() -> String {
    if let Ok(shell) = std::env::var("SHELL")
        && !shell.is_empty()
    {
        return shell;
    }
    unsafe {
        let pw = libc::getpwuid(libc::getuid());
        if !pw.is_null() && !(*pw).pw_shell.is_null() {
            let shell = std::ffi::CStr::from_ptr((*pw).pw_shell).to_string_lossy().into_owned();
            if !shell.is_empty() {
                return shell;
            }
        }
    }
    "/bin/zsh".into()
}

/// Run `command` through the user's login shell, so PATH and the rest of
/// their environment match a normal terminal even when Huckit was launched
/// from the Dock.
pub fn login_shell(command: Option<String>) -> (String, Vec<String>) {
    let shell = user_shell();
    let args = match command {
        None => vec!["-l".into()],
        Some(cmd) => vec!["-l".into(), "-i".into(), "-c".into(), cmd],
    };
    (shell, args)
}

impl Session {
    pub fn spawn(opts: SpawnOptions, waker: Waker) -> std::io::Result<Session> {
        let (program, args) = opts.program.unwrap_or_else(|| login_shell(None));

        let mut env = opts.env;
        env.insert("SHELL".into(), user_shell());
        env.insert("TERM".into(), "xterm-256color".into());
        env.insert("COLORTERM".into(), "truecolor".into());
        env.insert("TERM_PROGRAM".into(), "Huckit".into());
        env.insert("TERM_PROGRAM_VERSION".into(), env!("CARGO_PKG_VERSION").into());
        if std::env::var_os("LANG").is_none() {
            env.insert("LANG".into(), "en_US.UTF-8".into());
        }

        let window_size = WindowSize {
            num_lines: opts.rows,
            num_cols: opts.cols,
            cell_width: opts.cell_width,
            cell_height: opts.cell_height,
        };
        let pty_options = tty::Options {
            shell: Some(tty::Shell::new(program, args)),
            working_directory: Some(opts.cwd),
            drain_on_exit: true,
            env,
        };
        mark_fds_cloexec();
        let pty = tty::new(&pty_options, window_size, 0)?;
        let pid = pty.child().id() as i32;
        let master_fd = pty.file().as_raw_fd();

        let shared = Arc::new(Shared {
            last_output_ms: AtomicU64::new(0),
            bell: AtomicBool::new(false),
            exited: AtomicBool::new(false),
            visible: AtomicBool::new(false),
            title: Mutex::new(None),
            clipboard: Mutex::new(None),
            size: Mutex::new(window_size),
            sender: OnceLock::new(),
            waker,
        });
        let listener = Listener(shared.clone());

        let config = term::Config { scrolling_history: SCROLLBACK, ..Default::default() };
        let size = TermSize::new(opts.cols as usize, opts.rows as usize);
        let term = Arc::new(FairMutex::new(Term::new(config, &size, listener.clone())));

        let event_loop = EventLoop::new(term.clone(), listener, pty, true, false)?;
        let sender = event_loop.channel();
        // Set before the loop starts, so the earliest replies have somewhere to go.
        let _ = shared.sender.set(sender.clone());
        event_loop.spawn();

        Ok(Session { term, shared, pid, master_fd, sender, cols: opts.cols, rows: opts.rows })
    }

    pub fn write(&self, bytes: impl Into<Cow<'static, [u8]>>) {
        let _ = self.sender.send(Msg::Input(bytes.into()));
    }

    pub fn size(&self) -> (u16, u16) {
        (self.cols, self.rows)
    }

    pub fn resize(&mut self, cols: u16, rows: u16, cell_width: u16, cell_height: u16) {
        if (cols, rows) == (self.cols, self.rows) || cols < 2 || rows < 1 {
            return;
        }
        self.cols = cols;
        self.rows = rows;
        let window_size = WindowSize { num_lines: rows, num_cols: cols, cell_width, cell_height };
        *self.shared.size.lock().unwrap() = window_size;
        self.term.lock().resize(TermSize::new(cols as usize, rows as usize));
        let _ = self.sender.send(Msg::Resize(window_size));
    }

    pub fn exited(&self) -> bool {
        self.shared.exited.load(Ordering::Relaxed)
    }

    pub fn set_visible(&self, visible: bool) {
        self.shared.visible.store(visible, Ordering::Relaxed);
    }

    /// The visible screen as plain text, one line per row.
    /// The screen's rows, each cell's character and whether it's drawn dim,
    /// as Claude draws the suggestion in its empty input box.
    pub fn screen_cells(&self) -> Vec<Vec<(char, bool)>> {
        let term = self.term.lock();
        let grid = term.grid();
        (0..grid.screen_lines())
            .map(|line| {
                let row = &grid[Line(line as i32)];
                (0..grid.columns())
                    .map(|c| &row[Column(c)])
                    .filter(|cell| !cell.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER))
                    .map(|cell| (cell.c, cell.flags.contains(Flags::DIM)))
                    .collect()
            })
            .collect()
    }

    pub fn screen_text(&self) -> String {
        let term = self.term.lock();
        let grid = term.grid();
        let mut out = String::new();
        for line in 0..grid.screen_lines() {
            let row = &grid[Line(line as i32)];
            let text: String = (0..grid.columns()).map(|c| row[Column(c)].c).collect();
            out.push_str(text.trim_end());
            out.push('\n');
        }
        out
    }

    /// Rows as plain text, from the oldest scrollback line when
    /// `with_history`, else just the screen. Returns the grid line number of
    /// the first row (negative lines are scrollback).
    pub fn rows(&self, with_history: bool) -> (i32, Vec<String>) {
        let term = self.term.lock();
        let grid = term.grid();
        let first = if with_history { -(grid.history_size() as i32) } else { 0 };
        let rows = (first..grid.screen_lines() as i32)
            .map(|line| {
                let row = &grid[Line(line)];
                let text: String = (0..grid.columns())
                    .map(|c| &row[Column(c)])
                    .filter(|cell| !cell.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER))
                    .map(|cell| cell.c)
                    .collect();
                text.trim_end().to_string()
            })
            .collect();
        (first, rows)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // The event loop drops the PTY on its way out, which sends SIGHUP to
        // the shell and everything it's running.
        let _ = self.sender.send(Msg::Shutdown);
    }
}

/// Libraries in our process (Metal's shader cache, for one) open files
/// without close-on-exec, and every shell we start would inherit them.
fn mark_fds_cloexec() {
    let Ok(entries) = std::fs::read_dir("/dev/fd") else { return };
    let fds: Vec<i32> = entries.flatten().filter_map(|e| e.file_name().to_str()?.parse().ok()).collect();
    for fd in fds.into_iter().filter(|fd| *fd > 2) {
        unsafe {
            let flags = libc::fcntl(fd, libc::F_GETFD);
            if flags >= 0 {
                libc::fcntl(fd, libc::F_SETFD, flags | libc::FD_CLOEXEC);
            }
        }
    }
}

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn spawn(script: &str) -> Session {
        Session::spawn(
            SpawnOptions {
                cwd: std::env::temp_dir(),
                program: Some(("/bin/zsh".into(), vec!["-f".into(), "-c".into(), script.into()])),
                env: HashMap::new(),
                cols: 80,
                rows: 24,
                cell_width: 8,
                cell_height: 16,
            },
            Arc::new(|_| {}),
        )
        .unwrap()
    }

    fn wait_for(session: &Session, needle: &str) -> String {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let text = session.screen_text();
            if text.contains(needle) || Instant::now() > deadline {
                return text;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn renders_output() {
        let s = spawn("printf 'hello \\033[31mred\\033[0m world'; sleep 2");
        let text = wait_for(&s, "hello red world");
        assert!(text.contains("hello red world"), "{text}");
    }

    /// A program asks for the cursor position and waits for the answer. This
    /// only works if PtyWrite replies make it back to the PTY.
    #[test]
    fn answers_cursor_position_query() {
        // Echo goes off before the query, not with `read -s` after it: a
        // reply that lands before `read` starts would otherwise be echoed.
        let s = spawn("stty -echo; printf 'abc\\033[6n'; read -d R -t 3 reply; stty echo; printf ' got:%s' \"${reply#*\\[}\"; sleep 2");
        let text = wait_for(&s, "got:");
        assert!(text.contains("abc got:1;4"), "{text}");
    }

    #[test]
    fn input_reaches_program_and_tab_env_is_set() {
        let s = spawn("read -r line; printf 'echo:%s:%s' \"$line\" \"$TERM_PROGRAM\"; sleep 2");
        s.write(b"typed\r".as_slice());
        let text = wait_for(&s, "echo:");
        assert!(text.contains("echo:typed:Huckit"), "{text}");
    }

    #[test]
    fn resize_reaches_program() {
        let mut s = spawn("sleep 0.3; printf 'size:%s' \"$(stty size)\"; sleep 2");
        s.resize(100, 30, 8, 16);
        let text = wait_for(&s, "size:");
        assert!(text.contains("size:30 100"), "{text}");
    }

    #[test]
    fn exit_is_reported() {
        let s = spawn("exit 0");
        let deadline = Instant::now() + Duration::from_secs(5);
        while !s.exited() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(s.exited());
    }
}
