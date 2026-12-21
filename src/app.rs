//! The window: folders in a sidebar, the active session filling the rest.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant, SystemTime};

use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::TermMode;
use eframe::egui::{
    self, Align2, Color32, Event, EventFilter, FontFamily, FontId, Key, Modifiers, PointerButton,
    Pos2, Rect, Sense, Stroke, Vec2, ViewportCommand,
};

use crate::capslock::CapsEsc;
use crate::changelog;
use crate::claude::{self, Activity, AgentStatus, ClaudeLaunch};
use crate::dialog::{self, Outcome};
use crate::help::{self, Help};
use crate::input::{self, MouseButton};
use crate::intro::{self, Choice};
use crate::linear::{self, Linear};
use crate::links;
use crate::overview;
use crate::panes;
use crate::picker::{self, Picker};
use crate::prefs;
use crate::procinfo;
use crate::prompts::{self, PromptLog};
use crate::relay::{self, Inboxes};
use crate::render::{self, Metrics};
use crate::seek;
use crate::session::{self, Session, SpawnOptions, Waker};
use crate::snapshot;
use crate::sync::{self, Syncer};
use crate::sync_view;
use crate::state::{self, Appearance, Keymap, Saved, SavedTab};
use crate::theme;
use crate::todo::{self, Todos};
use crate::update::{self, Phase, Updater};
use crate::worktree::{self, DiffStat, Worktree};

const SIDEBAR_WIDTH: f32 = 236.0;
/// How far the sidebar can be dragged, margins included.
const SIDEBAR_MIN: f32 = 170.0;
const SIDEBAR_MAX: f32 = 520.0;
const PROMPTS_WIDTH: f32 = 320.0;
const HEADER_HEIGHT: f32 = 30.0;
const PAD: f32 = 8.0;
const DEFAULT_FONT_SIZE: f32 = 13.0;
/// How far the sidebar and the ⌘P panel zoom out and in.
const ZOOM_MIN: f32 = 0.75;
const ZOOM_MAX: f32 = 2.0;
const POLL_EVERY: Duration = Duration::from_millis(400);
/// Recent folders kept for the ⌘N picker.
const RECENT_MAX: usize = 30;
/// How often each folder's list of git worktrees is read again.
const WORKTREES_EVERY: Duration = Duration::from_secs(2);
/// How often each repo's uncommitted changes are counted again.
const DIFFS_EVERY: Duration = Duration::from_secs(3);
/// How often the branches of checkouts shared by Claude sessions are read
/// again, for session news.
const RELAY_EVERY: Duration = Duration::from_secs(3);
/// A session that finished its turn this recently could have made the change
/// a scan just found.
const RELAY_WORKING: Duration = Duration::from_secs(8);
/// The least time between two wake-ups of one session.
const WAKE_GAP: Duration = Duration::from_secs(5 * 60);
/// A session that's been waiting longer than this isn't woken: you've left
/// it, and waking it would reread its whole conversation. The news waits for
/// its next prompt instead.
const WAKE_WITHIN: Duration = Duration::from_secs(60 * 60);
/// How long after pasting a wake-up Huckit presses Enter, so the paste and
/// the key don't reach Claude as one read.
const WAKE_ENTER_AFTER: Duration = Duration::from_millis(300);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum TabKind {
    Shell,
    Claude,
    /// `huckit edit`, the text editor.
    Editor,
}

struct Tab {
    id: u64,
    /// Names this tab's hook files, and is exported as `HUCKIT_TAB_ID`.
    uuid: String,
    session: Session,
    kind: TabKind,
    /// The shell's working folder.
    cwd: PathBuf,
    /// Claude's, as its hooks last reported it. After `claude --worktree`
    /// Claude works in a worktree while the shell stays in the repo.
    claude_cwd: Option<PathBuf>,
    /// The sidebar folder: the git repo the tab is in (a worktree's main
    /// repo, for a worktree), or else its folder.
    group: PathBuf,
    /// The linked worktree the tab is in, listed under `group`.
    worktree: Option<PathBuf>,
    /// The folder `group` and `worktree` were worked out for.
    placed_for: PathBuf,
    /// The Claude session this tab is (or was last) running.
    claude_session: Option<String>,
    transcript: Option<PathBuf>,
    forked_from: Option<String>,
    /// When we forked it (transcript timestamp format). Prompts before this
    /// were inherited from the parent.
    forked_at: Option<String>,
    /// What's in the foreground right now, e.g. "zsh", "claude", "npm".
    foreground: String,
    claude_running: bool,
    /// Claude was in the foreground at the last poll. (`claude_running` is
    /// also set for a Claude tab before Claude has started.)
    claude_seen: bool,
    /// Our own editor (`huckit edit`) is in the foreground, so ⌘ keys go to it.
    editor_running: bool,
    /// The tab was opened to show changes (`huckit edit --diff`), and which.
    review: Option<Review>,
    status: Option<AgentStatus>,
    status_at: Option<SystemTime>,
    status_message: Option<String>,
    /// Claude is asking something it can't go on without (a permission).
    asking: bool,
    /// The tool Claude is running right now, while it runs one.
    activity: Option<Activity>,
    /// Background work still going after Claude's turn ended: subagents,
    /// shells, monitors, loops.
    background: Vec<Activity>,
    /// When the turn that left them running ended.
    background_since: Option<SystemTime>,
    /// Something happened while you were looking elsewhere.
    unseen: bool,
    /// Since when Claude has been waiting on you (finished, or asking), while
    /// it is. A later idle Notification doesn't move it.
    waiting_since: Option<SystemTime>,
    /// When Claude last started or finished something, for the overview.
    active_at: Option<SystemTime>,
    /// When its current turn began, while it works: the fleet panel's
    /// "running 4m". Unlike `active_at`, a tool call doesn't move it.
    busy_since: Option<SystemTime>,
    title: Option<String>,
    /// The sidebar lists this tab's prompts under it.
    expanded: bool,
    /// ...all of them, not just the latest few.
    all_prompts: bool,
    /// A name you gave it (when forking, or with Rename), shown instead of
    /// Claude's title or the running program.
    name: Option<String>,
    /// You've typed in the tab since Claude last took a prompt, so its input
    /// box may hold a draft. Session news doesn't type over it.
    typed: bool,
    /// The turn Claude is in was started by a session-news wake-up, so how
    /// it ends isn't passed on in turn.
    relay_turn: bool,
    /// When session news last woke it.
    woken_at: Option<Instant>,
    /// When to press Enter on a wake-up just pasted.
    enter_at: Option<Instant>,
    /// What Claude said at the end of its latest turn, for your other Macs.
    last_message: Option<String>,
}

impl Tab {
    fn is_claude(&self) -> bool {
        self.claude_running || self.kind == TabKind::Claude || self.claude_session.is_some()
    }

    /// Claude is running in the tab now, not just some time before.
    fn claude_live(&self) -> bool {
        self.claude_running || (self.kind == TabKind::Claude && self.status != Some(AgentStatus::Ended))
    }

    /// Where the tab is working: Claude's folder while Claude runs, the
    /// shell's otherwise.
    fn here(&self) -> &Path {
        match &self.claude_cwd {
            Some(dir) if self.claude_live() => dir,
            _ => &self.cwd,
        }
    }

    /// Claude's turn is over but it left work running in the background.
    /// The list stays through the next turn, which this leaves out.
    fn backgrounded(&self) -> bool {
        !self.background.is_empty() && self.claude_live() && !self.mid_turn()
    }

    /// Claude is in a turn: working, or stopped on a permission prompt.
    /// Quitting now cuts the turn off.
    fn mid_turn(&self) -> bool {
        self.claude_live() && (self.status == Some(AgentStatus::Busy) || (self.status == Some(AgentStatus::NeedsInput) && self.asking))
    }

    /// Work that "Restart when idle" waits for: a turn, or a subagent or
    /// workflow left running after one. Shells, monitors and loops can run
    /// for good, and the resumed Claude starts them again, so they don't
    /// hold a restart up. Nor does a permission prompt, which can wait for
    /// good too; the resumed Claude asks again.
    fn holds_restart(&self) -> bool {
        self.status == Some(AgentStatus::Busy)
            || (self.backgrounded() && self.background.iter().any(|a| matches!(a.kind.as_str(), "agent" | "workflow")))
    }

    /// What the sidebar shows beside the name: the tool running now, or the
    /// kinds of background work ("2 agents · loop").
    fn activity_tag(&self) -> Option<String> {
        if !self.claude_live() {
            return None;
        }
        if self.mid_turn() {
            return self.activity.as_ref().map(|a| a.kind.clone());
        }
        let mut kinds: Vec<(&str, usize)> = Vec::new();
        for a in &self.background {
            match kinds.iter_mut().find(|(k, _)| *k == a.kind) {
                Some((_, n)) => *n += 1,
                None => kinds.push((&a.kind, 1)),
            }
        }
        let shown: Vec<String> = kinds.iter().take(2).map(|(k, n)| if *n > 1 { format!("{n} {k}s") } else { k.to_string() }).collect();
        (!shown.is_empty()).then(|| shown.join(" · "))
    }

    fn label(&self) -> String {
        if let Some(name) = &self.name {
            return name.clone();
        }
        if self.editor_running {
            // The editor titles the terminal "✎ <file>".
            let name = self.title.as_deref().and_then(|t| t.strip_prefix("✎ ")).filter(|t| !t.is_empty());
            return name.unwrap_or("edit").to_string();
        }
        if self.claude_live() {
            // Claude titles the terminal "✳ <topic>", with the glyph animating
            // while it works. The sidebar icon already shows that state.
            let topic = self.title.as_deref().map(strip_status_glyph).filter(|t| !t.is_empty() && *t != "Claude Code");
            return match topic {
                Some(topic) => topic.to_string(),
                None if self.forked_from.is_some() => "claude (fork)".into(),
                None => "claude".into(),
            };
        }
        // Shells: what's running, plus where in the folder when not at its root.
        match self.cwd.strip_prefix(self.worktree.as_ref().unwrap_or(&self.group)) {
            Ok(rel) if !rel.as_os_str().is_empty() => format!("{} · {}", self.foreground, rel.display()),
            _ => self.foreground.clone(),
        }
    }
}

/// What to open on launch, from the command line.
pub struct Start {
    pub dir: Option<PathBuf>,
    pub claude: bool,
}

enum Launch {
    Shell,
    Claude(ClaudeLaunch),
    /// `review` marks changes, from the branch this one came from or from
    /// the last commit.
    Editor { review: Option<Review> },
}

/// Which changes an editor tab shows (`huckit edit --diff`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Review {
    /// Since the branch it came from: a worktree's work.
    Branch,
    /// Since the last commit (`--diff=HEAD`): what isn't committed yet.
    Uncommitted,
}

/// A question asked before something happens.
enum Dialog {
    /// Which folder a new tab opens in (⌘N).
    Folder(Picker),
    /// What to call a fork of `tab` before it starts (⌘D), or a new name for
    /// `tab` itself.
    Name { tab: u64, text: String, fork: bool },
    /// How Huckit works, and every key (⌘/, or the ? at the top right).
    Help(Help),
    /// The editor's keys and update checks (⌘,).
    Prefs,
    /// The release notes, at entry `at` (newest first).
    WhatsNew { entries: Vec<changelog::Entry>, at: usize },
    /// Every session at a glance (⌘B), also opened after a while away.
    Overview(overview::View),
    /// Every pane, the last used first, while ⌃ is held after ⌃Tab.
    Switcher(panes::Switcher),
    /// Every pane as a live square, to go to or reorder (⌘L).
    Launchpad(panes::Launchpad),
    /// What to call a new worktree for Claude in the repo at `repo` (⌘⇧E).
    Worktree { repo: PathBuf, text: String },
    /// Whether to remove a worktree of `repo`, closing `tabs` (the ones in it).
    RemoveWorktree { repo: PathBuf, wt: Worktree, changes: bool, tabs: Vec<u64>, branch: bool },
    /// A new to-do in `folder`, for `session` (its ID and folder) if given,
    /// or new text for the to-do `editing`. `about` names what it's for.
    Todo { folder: PathBuf, session: Option<(String, PathBuf)>, about: String, text: String, editing: Option<String> },
    /// Which Linear project `folder` syncs with. `query` narrows the list.
    LinearProject { folder: PathBuf, query: String, selected: usize },
}

/// Something done to a to-do from the sidebar, after it's drawn.
enum TodoAct {
    /// Check it off, or not.
    Done(String, bool),
    Edit(String),
    Delete(String),
    /// Start a Claude session on its text.
    Start(String),
    /// Open its session again, in a new tab.
    Resume(String),
    /// Keep it in the folder, for no session in particular.
    Unlink(String),
    /// A new one for the session in tab `id`, or for a folder.
    Add(u64),
    AddToFolder(PathBuf),
    ToggleDone(PathBuf),
    ClearDone(PathBuf),
    /// Make a Linear issue for it, in its folder's project.
    SendToLinear(String),
    /// Open its issue in the browser.
    OpenInLinear(String),
    /// Pick a Linear project for a folder, or stop syncing it.
    LinkFolder(PathBuf),
    UnlinkFolder(PathBuf),
}

/// What a to-do's menu offers for Linear.
#[derive(Clone, Copy, Default)]
struct TodoLinear<'a> {
    /// Its issue's page, when it has one.
    url: Option<&'a str>,
    /// Its folder is linked and it has no issue yet.
    can_send: bool,
}

/// Where a to-do is listed, which says what clicking it does.
#[derive(Clone, Copy, PartialEq, Eq)]
enum TodoPlace {
    /// Under its session's tab.
    Tab,
    /// In the folder, for no session.
    Folder,
    /// In the folder, its session's tab closed.
    Closed,
    /// Checked off.
    Done,
}

pub struct App {
    tabs: Vec<Tab>,
    active: Option<u64>,
    next_id: u64,
    folder_order: Vec<PathBuf>,
    last_in_folder: HashMap<PathBuf, u64>,
    collapsed_folders: Vec<PathBuf>,
    /// Folders whose worktrees with no tabs are listed, not folded into one row.
    idle_worktrees_shown: Vec<PathBuf>,
    sidebar_width: f32,
    /// The terminal's font size. The sidebar and the ⌘P panel zoom on their
    /// own: ⌘= and ⌘- act on whichever the pointer is over.
    font_size: f32,
    sidebar_zoom: f32,
    prompts_zoom: f32,
    /// Where the sidebar and the ⌘P panel were drawn last frame.
    sidebar_rect: Rect,
    prompts_rect: Option<Rect>,
    /// A Control-click turned into a right-click, until its release.
    ctrl_click: bool,
    metrics: Option<Metrics>,
    waker: Waker,
    hooks_dir: PathBuf,
    last_poll: Instant,
    dirty_since: Option<Instant>,
    toast: Option<(String, Instant)>,
    window_focused: bool,
    window_title: String,
    fallback_cwd: PathBuf,
    wheel_accum: f32,
    mouse_down: Option<MouseButton>,
    last_mouse_cell: Option<(usize, usize)>,
    /// Frames left to keep painting while a snapshot is pending.
    snapshot_frames: u8,
    /// The right-hand list of what you asked the active Claude session.
    show_prompts: bool,
    /// What each Claude tab was asked, for the sidebar tree and the panel.
    prompt_logs: HashMap<u64, PromptLog>,
    /// A jump to a prompt in progress (fullscreen Claude scrolls in steps).
    seek: Option<Seek>,
    /// The row a jump landed on, highlighted briefly.
    flash: Option<Flash>,
    /// The first-run intro, at the card it shows; None when closed.
    intro: Option<usize>,
    /// Whether the intro was dismissed before. Saved in state.json.
    intro_seen: bool,
    /// The version whose What's new was last shown. Saved in state.json.
    seen_version: Option<String>,
    updater: Updater,
    /// Look for new releases in the background.
    check_updates: bool,
    /// "Update and restart" was clicked while Claude was mid-turn; the next
    /// click restarts anyway.
    confirm_restart: bool,
    /// "When idle" was picked: restart into the update once no tab
    /// `holds_restart`.
    restart_when_idle: bool,
    /// Each tab's (id, mid_turn, background count) at the last poll. A
    /// change is saved, so a crash resumes from the right state too.
    turn_marks: Vec<(u64, bool, usize)>,
    /// An update is staged; quit so the helper can swap it in.
    restarting: bool,
    /// The open dialog, if any. While one is open the terminal gets no input.
    dialog: Option<Dialog>,
    /// Folders tabs were opened in or moved to, most recent first.
    recent_folders: Vec<PathBuf>,
    /// Each folder's linked git worktrees, listed under it in the sidebar.
    worktrees: HashMap<PathBuf, Vec<Worktree>>,
    last_worktree_scan: Instant,
    /// Each repo folder's uncommitted changes, in its own checkout rather
    /// than a worktree, for the badge on its row. Repos with none are left out.
    diff_stats: HashMap<PathBuf, DiffStat>,
    /// The thread counting them again, while it runs.
    diff_scan: Option<Receiver<HashMap<PathBuf, DiffStat>>>,
    last_diff_scan: Instant,
    /// The editor's keys. None until chosen in the intro.
    keymap: Option<Keymap>,
    /// The keymap picked on the intro's keymap card, saved when it closes.
    intro_pick: Keymap,
    /// When a key, click or pointer move last came in.
    last_input: Instant,
    /// Open the overview after `idle_minutes` with no input.
    idle_overview: bool,
    /// The fleet panel is folded down to its header.
    fleet_folded: bool,
    /// Desk mode (⌘\): no sidebar, and the pane drawn as a window on a desk.
    desk: bool,
    /// Tabs, the most recently used first, for the ⌃Tab switcher.
    recent: Vec<u64>,
    /// Where the terminal was drawn last frame, for the launchpad to zoom into.
    pane_rect: Rect,
    /// Our hooks are in Claude's own settings, so every Claude in a tab
    /// reports its status, however it was started.
    user_hooks: bool,
    /// You said no to adding them; the fleet panel doesn't ask again.
    user_hooks_declined: bool,
    idle_minutes: u32,
    /// Caps Lock is Esc while an editor tab has the keyboard.
    caps_esc_pref: bool,
    /// Where ⌘⇧T opens a shell. None is your home folder.
    start_folder: Option<PathBuf>,
    /// The start folder's field in Preferences, as typed.
    start_folder_text: String,
    caps_esc: CapsEsc,
    /// System, Dark or Light (Preferences).
    appearance: Appearance,
    /// Pass news between the Claude sessions in a repo (Preferences).
    session_news: bool,
    /// The notes waiting for each tab's Claude.
    inboxes: Inboxes,
    /// Each shared checkout's branch and commit at the last scan, and each
    /// repo's remote default branch.
    heads: HashMap<PathBuf, relay::Head>,
    upstreams: HashMap<PathBuf, relay::Head>,
    relay_scan: Option<Receiver<relay::Scan>>,
    last_relay_scan: Instant,
    /// Your other Macs' sessions, while that's on (Preferences).
    sync: Option<Syncer>,
    sync_on: bool,
    /// The folder the Macs share. None is iCloud Drive's.
    sync_folder: Option<PathBuf>,
    /// This Mac's ID among them.
    sync_device: Option<String>,
    /// The shared folder's field in Preferences, as typed.
    sync_folder_text: String,
    /// The key field in Preferences, as pasted.
    sync_paste: String,
    /// To-dos, for a project or for one Claude session in it (⌘J).
    todos: Todos,
    /// Folders whose checked-off to-dos are listed, not folded into one row.
    done_shown: Vec<PathBuf>,
    /// To-dos synced with Linear issues, once connected (Preferences).
    linear: Linear,
    /// The API key field in Preferences, as pasted.
    linear_paste: String,
}

/// Scrolling fullscreen Claude until a prompt's row shows up.
struct Seek {
    tab: u64,
    keys: Vec<String>,
    target: usize,
    going_up: bool,
    /// Found, and paging once more to bring it up from the bottom half.
    settling: bool,
    /// Direction changes so far; a prompt that isn't there anymore (after
    /// /compact) would otherwise have us bounce forever.
    turns: u8,
    steps: u16,
    /// The screen when we last scrolled, and when.
    before: Vec<String>,
    sent_at: Option<Instant>,
}

struct Flash {
    tab: u64,
    /// Grid line: 0 is the top of the screen, negative is scrollback.
    line: i32,
    at: Instant,
}

const FLASH_FOR: Duration = Duration::from_millis(1600);
/// Prompts listed under a tab before "N earlier" takes over.
const TREE_LATEST: usize = 8;

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, start: Start) -> App {
        let start_dir = start.dir.clone();
        setup_fonts(&cc.egui_ctx);
        setup_style(&cc.egui_ctx);

        let ctx = cc.egui_ctx.clone();
        let waker: Waker = Arc::new(move |visible| {
            if visible {
                ctx.request_repaint();
            } else {
                // Background tabs only need to update their sidebar status.
                ctx.request_repaint_after(Duration::from_millis(250));
            }
        });

        let hooks_dir = claude::hooks_dir();
        let _ = std::fs::create_dir_all(&hooks_dir);
        prune_old_hook_files(&hooks_dir);

        // Opened from the Dock or Finder, Huckit starts in `/`: use your
        // start folder instead.
        let saved = state::load();
        let launch_dir = std::env::current_dir().ok().filter(|d| d != Path::new("/"));
        let fallback_cwd = start_dir.clone().or(launch_dir).unwrap_or_else(|| start_folder_or_home(saved.start_folder.as_deref()));

        let mut app = App {
            tabs: Vec::new(),
            active: None,
            next_id: 1,
            folder_order: Vec::new(),
            last_in_folder: HashMap::new(),
            collapsed_folders: Vec::new(),
            idle_worktrees_shown: Vec::new(),
            sidebar_width: SIDEBAR_WIDTH,
            font_size: DEFAULT_FONT_SIZE,
            sidebar_zoom: 1.0,
            prompts_zoom: 1.0,
            sidebar_rect: Rect::NOTHING,
            prompts_rect: None,
            ctrl_click: false,
            metrics: None,
            waker,
            hooks_dir,
            last_poll: Instant::now(),
            dirty_since: None,
            toast: None,
            window_focused: true,
            window_title: String::new(),
            fallback_cwd: fallback_cwd.clone(),
            wheel_accum: 0.0,
            mouse_down: None,
            last_mouse_cell: None,
            snapshot_frames: 0,
            show_prompts: false,
            prompt_logs: HashMap::new(),
            seek: None,
            flash: None,
            intro: None,
            intro_seen: false,
            seen_version: None,
            updater: Updater::new(),
            check_updates: true,
            confirm_restart: false,
            restart_when_idle: false,
            turn_marks: Vec::new(),
            restarting: false,
            dialog: None,
            recent_folders: Vec::new(),
            worktrees: HashMap::new(),
            last_worktree_scan: Instant::now() - WORKTREES_EVERY,
            diff_stats: HashMap::new(),
            diff_scan: None,
            last_diff_scan: Instant::now() - DIFFS_EVERY,
            keymap: None,
            intro_pick: Keymap::Standard,
            last_input: Instant::now(),
            idle_overview: true,
            fleet_folded: false,
            desk: false,
            recent: Vec::new(),
            pane_rect: Rect::NOTHING,
            user_hooks: claude::user_hooks_installed(),
            user_hooks_declined: false,
            idle_minutes: overview::IDLE_MINUTES,
            caps_esc_pref: true,
            start_folder: None,
            start_folder_text: String::new(),
            caps_esc: CapsEsc::start(),
            appearance: Appearance::System,
            session_news: true,
            inboxes: Inboxes::new(claude::hooks_dir()),
            heads: HashMap::new(),
            upstreams: HashMap::new(),
            relay_scan: None,
            last_relay_scan: Instant::now(),
            sync: None,
            sync_on: false,
            sync_folder: None,
            sync_device: None,
            sync_folder_text: String::new(),
            sync_paste: String::new(),
            todos: Todos::load(),
            done_shown: Vec::new(),
            linear: Linear::load(),
            linear_paste: String::new(),
        };

        app.restore(saved);
        // Draw the first frame in the right colors, not dark and then light.
        app.apply_appearance(&cc.egui_ctx);
        if start.dir.is_some() || start.claude {
            let dir = start.dir.unwrap_or_else(|| fallback_cwd.clone());
            let launch = if start.claude { Launch::Claude(ClaudeLaunch::New) } else { Launch::Shell };
            app.spawn(dir, launch);
        }
        if app.tabs.is_empty() {
            app.spawn(fallback_cwd, Launch::Shell);
        }
        app
    }

    // ---- tabs ------------------------------------------------------------

    fn restore(&mut self, saved: Saved) {
        self.show_prompts = saved.show_prompts;
        self.intro_seen = saved.intro_seen;
        self.seen_version = saved.seen_version.clone();
        self.check_updates = saved.check_updates.unwrap_or(true);
        self.idle_overview = saved.idle_overview.unwrap_or(true);
        self.fleet_folded = saved.fleet_folded;
        self.desk = saved.desk;
        self.user_hooks_declined = saved.user_hooks_declined;
        self.idle_minutes = saved.idle_minutes.filter(|m| *m > 0).unwrap_or(overview::IDLE_MINUTES);
        self.caps_esc_pref = saved.caps_esc.unwrap_or(true);
        self.start_folder = saved.start_folder.clone();
        self.session_news = saved.session_news.unwrap_or(true);
        self.sync_on = saved.sync;
        self.sync_folder = saved.sync_folder.clone();
        self.sync_folder_text = saved.sync_folder.as_deref().map(state::tildify).unwrap_or_default();
        self.sync_device = saved.sync_device.clone();
        self.start_sync();
        self.appearance = saved.appearance.unwrap_or_default();
        self.keymap = saved.keymap;
        self.intro_pick = saved.keymap.unwrap_or_default();
        // Someone who saw the intro before it asked about editor keys gets
        // just that card.
        self.intro = if !saved.intro_seen {
            Some(0)
        } else if saved.keymap.is_none() {
            Some(intro::KEYMAP_STEP)
        } else {
            None
        };
        self.sidebar_width = saved.sidebar_width.unwrap_or(SIDEBAR_WIDTH).clamp(SIDEBAR_MIN, SIDEBAR_MAX);
        self.font_size = saved.font_size.unwrap_or(DEFAULT_FONT_SIZE).clamp(8.0, 32.0);
        self.sidebar_zoom = saved.sidebar_zoom.unwrap_or(1.0).clamp(ZOOM_MIN, ZOOM_MAX);
        self.prompts_zoom = saved.prompts_zoom.unwrap_or(1.0).clamp(ZOOM_MIN, ZOOM_MAX);
        let mut ids = Vec::new();
        for tab in saved.tabs {
            if !tab.cwd.is_dir() {
                continue;
            }
            let has_transcript = |id: &str| {
                let recorded = tab.transcript.clone().filter(|t| t.file_stem().is_some_and(|s| s == id));
                recorded.or_else(|| claude::transcript_path(&tab.cwd, id)).is_some_and(|t| t.exists())
            };
            let parent = tab.forked_from.clone().filter(|p| p != "latest" && has_transcript(p));
            let refork = tab.claude_session.as_deref().is_some_and(|id| !has_transcript(id)) && parent.is_some();
            let launch = match &tab.claude_session {
                _ if tab.editor => Launch::Editor {
                    review: match (tab.review, tab.review_head) {
                        (false, _) => None,
                        (true, false) => Some(Review::Branch),
                        (true, true) => Some(Review::Uncommitted),
                    },
                },
                Some(id) if has_transcript(id) => Launch::Claude(ClaudeLaunch::Resume {
                    session: id.clone(),
                    // Pick up whatever quitting stopped.
                    prompt: claude::resume_prompt(tab.mid_turn, tab.running.as_deref(), &tab.stopped),
                }),
                // A fork nobody typed into yet has no transcript of its own.
                // Fork the parent again.
                Some(_) if parent.is_some() => Launch::Claude(ClaudeLaunch::Fork { parent, name: tab.name.clone() }),
                _ => Launch::Shell,
            };
            let id = self.spawn(tab.cwd.clone(), launch);
            if let Some(id) = id
                && let Some(t) = self.tab_mut(id)
            {
                t.forked_from = tab.forked_from.clone();
                t.expanded = tab.expanded;
                t.name = tab.name.clone();
                // A re-fork gets a fresh time from spawn; a resumed fork keeps its own.
                if !refork {
                    t.forked_at = tab.forked_at.clone();
                }
            }
            ids.push(id);
        }
        if let Some(Some(id)) = saved.active.and_then(|i| ids.get(i).copied()) {
            self.activate(id);
        }
        // After activating, which opens the active tab's folder again.
        self.collapsed_folders = saved.collapsed_folders;
        // Restoring spawned every tab, which put their folders first in
        // whatever order they came back. Keep the saved order instead.
        let spawned = std::mem::take(&mut self.recent_folders);
        self.recent_folders = saved.recent_folders.into_iter().filter(|p| p.is_dir()).collect();
        for dir in spawned {
            if !self.recent_folders.contains(&dir) {
                self.recent_folders.push(dir);
            }
        }
        self.recent_folders.truncate(RECENT_MAX);
    }

    fn spawn(&mut self, cwd: PathBuf, launch: Launch) -> Option<u64> {
        let uuid = uuid::Uuid::new_v4().to_string();
        let (kind, command, claude_session, forked_from) = match &launch {
            Launch::Shell => (TabKind::Shell, None, None, None),
            // Quitting the editor closes the tab. If it can't start, the
            // shell stays open with the error.
            Launch::Editor { review } => {
                let exe = std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|_| "huckit".into());
                let diff = match review {
                    None => "",
                    Some(Review::Branch) => " --diff",
                    Some(Review::Uncommitted) => " --diff=HEAD",
                };
                (TabKind::Editor, Some(format!("{} edit{diff} || exec \"$SHELL\" -l", claude::sh_quote(&exe))), None, None)
            }
            Launch::Claude(cl) => {
                let session_id = match cl {
                    ClaudeLaunch::Resume { session, .. } => session.clone(),
                    _ => uuid::Uuid::new_v4().to_string(),
                };
                let parent = match cl {
                    ClaudeLaunch::Fork { parent, .. } => parent.clone().or_else(|| Some("latest".into())),
                    _ => None,
                };
                // Which session gets picked isn't known until Claude says.
                let known = (!matches!(cl, ClaudeLaunch::Pick)).then_some(session_id.clone());
                // Claude would run our hooks twice if they're in its own
                // settings too. Look again: they could have been taken out.
                self.user_hooks = claude::user_hooks_installed();
                (TabKind::Claude, Some(cl.command_line_with(&session_id, !self.user_hooks)), known, parent)
            }
        };

        let mut env = HashMap::new();
        env.insert(claude::TAB_ENV.to_string(), uuid.clone());
        env.insert(claude::HOOKS_ENV.to_string(), self.hooks_dir.to_string_lossy().into_owned());

        let (cols, rows) = self.active_tab().map(|t| t.session.size()).unwrap_or((100, 30));
        let (cw, ch) = self.metrics.as_ref().map(|m| (m.cell_w as u16, m.cell_h as u16)).unwrap_or((8, 16));
        let opts = SpawnOptions {
            cwd: cwd.clone(),
            program: Some(session::login_shell(command)),
            env,
            cols,
            rows,
            cell_width: cw,
            cell_height: ch,
        };
        let session = match Session::spawn(opts, self.waker.clone()) {
            Ok(s) => s,
            Err(err) => {
                self.toast(format!("Couldn't start a shell: {err}"));
                return None;
            }
        };

        let id = self.next_id;
        self.next_id += 1;
        let (group, worktree) = place(&cwd);
        let cwd_for_recent = cwd.clone();
        self.tabs.push(Tab {
            id,
            uuid,
            session,
            kind,
            placed_for: cwd.clone(),
            cwd,
            claude_cwd: None,
            group: group.clone(),
            worktree,
            claude_session,
            transcript: None,
            forked_at: forked_from.is_some().then(prompts::iso_now),
            forked_from,
            foreground: procinfo::short_name(&session::user_shell()),
            claude_running: kind == TabKind::Claude,
            claude_seen: false,
            editor_running: kind == TabKind::Editor,
            review: match launch {
                Launch::Editor { review } => review,
                _ => None,
            },
            status: (kind == TabKind::Claude).then_some(AgentStatus::Idle),
            status_at: None,
            status_message: None,
            asking: false,
            activity: None,
            background: Vec::new(),
            background_since: None,
            unseen: false,
            waiting_since: None,
            active_at: None,
            busy_since: None,
            title: None,
            // Prompts start folded away; the arrow opens them.
            expanded: false,
            all_prompts: false,
            name: None,
            typed: false,
            relay_turn: false,
            woken_at: None,
            enter_at: None,
            last_message: None,
        });
        picker::remember(&mut self.recent_folders, &cwd_for_recent, RECENT_MAX);
        if !self.folder_order.contains(&group) {
            self.folder_order.push(group);
        }
        self.activate(id);
        self.mark_dirty();
        Some(id)
    }

    fn close(&mut self, id: u64) {
        let Some(idx) = self.tabs.iter().position(|t| t.id == id) else { return };
        let tab = self.tabs.remove(idx);
        self.recent.retain(|r| *r != id);
        self.inboxes.forget(&tab.uuid);
        claude::clear_hook_state(&self.hooks_dir, &tab.uuid);
        self.fallback_cwd = tab.cwd.clone();
        if self.active == Some(id) {
            self.active = None;
            // Stay in the same folder if it has anything left.
            let next = self
                .tabs
                .iter()
                .filter(|t| t.group == tab.group)
                .map(|t| t.id)
                .next_back()
                .or_else(|| self.tabs.get(idx.saturating_sub(1)).map(|t| t.id));
            if let Some(next) = next {
                self.activate(next);
            }
        }
        self.cleanup_folders();
        self.mark_dirty();
    }

    fn activate(&mut self, id: u64) {
        let previous = self.active;
        self.active = Some(id);
        panes::touch(&mut self.recent, id);
        for tab in &mut self.tabs {
            let visible = tab.id == id;
            tab.session.set_visible(visible);
            if visible {
                tab.unseen = false;
                self.last_in_folder.insert(tab.group.clone(), id);
            }
        }
        // The active session has to be visible, so its folder opens.
        if let Some(group) = self.tab(id).map(|t| t.group.clone()) {
            self.expand_folder(&group);
        }
        if previous != Some(id) {
            self.refresh_prompts();
            self.send_focus(previous, false);
            self.send_focus(Some(id), true);
            self.mark_dirty();
        }
    }

    /// Tell programs that asked (focus reporting) when their tab gains or
    /// loses focus.
    fn send_focus(&self, id: Option<u64>, focused: bool) {
        if let Some(tab) = id.and_then(|id| self.tab(id))
            && tab.session.term.lock().mode().contains(TermMode::FOCUS_IN_OUT)
        {
            tab.session.write(if focused { &b"\x1b[I"[..] } else { &b"\x1b[O"[..] });
        }
    }

    fn tab(&self, id: u64) -> Option<&Tab> {
        self.tabs.iter().find(|t| t.id == id)
    }

    fn tab_mut(&mut self, id: u64) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|t| t.id == id)
    }

    fn active_tab(&self) -> Option<&Tab> {
        self.active.and_then(|id| self.tab(id))
    }

    fn active_tab_mut(&mut self) -> Option<&mut Tab> {
        let id = self.active?;
        self.tab_mut(id)
    }

    /// The live directory of the focused tab, asked fresh from the OS.
    fn current_cwd(&self) -> PathBuf {
        self.active_tab()
            .map(|t| match &t.claude_cwd {
                Some(dir) if t.claude_live() => dir.clone(),
                _ => procinfo::cwd_of(t.session.pid).unwrap_or_else(|| t.cwd.clone()),
            })
            .unwrap_or_else(|| self.fallback_cwd.clone())
    }

    fn new_shell(&mut self) {
        let cwd = self.current_cwd();
        self.spawn(cwd, Launch::Shell);
    }

    /// ⌘⇧T: a new shell in your start folder, wherever you are.
    fn new_shell_at_start(&mut self) {
        let dir = start_folder_or_home(self.start_folder.as_deref());
        self.spawn(dir, Launch::Shell);
    }

    fn new_editor(&mut self) {
        let cwd = self.current_cwd();
        self.spawn(cwd, Launch::Editor { review: None });
    }

    fn new_claude(&mut self) {
        let cwd = self.current_cwd();
        self.spawn(cwd, Launch::Claude(ClaudeLaunch::New));
    }

    /// ⌘R: pick a past Claude session of this folder to resume, from
    /// Claude's own list.
    fn resume_claude(&mut self, cwd: Option<PathBuf>) {
        let cwd = cwd.unwrap_or_else(|| self.current_cwd());
        self.spawn(cwd, Launch::Claude(ClaudeLaunch::Pick));
    }

    /// ⌘⇧E: ask what to call a new worktree, then start Claude in it. The
    /// worktree comes off the main repo even from a tab in another worktree.
    fn ask_worktree(&mut self, repo: Option<PathBuf>) {
        let repo = repo.or_else(|| self.active_tab().map(|t| t.group.clone())).unwrap_or_else(|| self.current_cwd());
        if !repo.join(".git").is_dir() {
            self.toast(format!("{} isn't a git repo, so it can't have worktrees", state::folder_name(&repo)));
            return;
        }
        self.open_dialog(Dialog::Worktree { repo, text: String::new() });
    }

    /// Ask before removing a worktree, saying what would be lost.
    fn ask_remove_worktree(&mut self, repo: PathBuf, wt: Worktree) {
        let tabs: Vec<u64> = self.tabs.iter().filter(|t| t.worktree.as_ref() == Some(&wt.path)).map(|t| t.id).collect();
        let changes = worktree::has_changes(&wt.path);
        self.open_dialog(Dialog::RemoveWorktree { repo, wt, changes, tabs, branch: true });
    }

    fn remove_worktree(&mut self, repo: &Path, wt: &Worktree, force: bool, branch: bool, tabs: &[u64]) {
        let closing_claude = tabs.iter().any(|id| self.tab(*id).is_some_and(Tab::claude_live));
        match worktree::remove(repo, wt, force, branch, closing_claude) {
            Ok(done) => {
                for id in tabs {
                    self.close(*id);
                }
                self.toast(done);
            }
            Err(why) => self.toast(format!("Couldn't remove “{}”: {why}", wt.name())),
        }
        self.scan_worktrees();
    }

    /// Reads every folder's worktrees again.
    fn scan_worktrees(&mut self) {
        self.worktrees = self.folder_order.iter().map(|f| (f.clone(), worktree::list(f))).filter(|(_, w)| !w.is_empty()).collect();
        self.last_worktree_scan = Instant::now();
    }

    /// Counts each repo folder's uncommitted changes again, every
    /// `DIFFS_EVERY`. git runs on a thread, since a big repo makes it slow,
    /// and the counts from last time stay up until the new ones are in.
    fn scan_diffs(&mut self) {
        if let Some(rx) = &self.diff_scan {
            match rx.try_recv() {
                Ok(stats) => self.diff_stats = stats,
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {}
            }
            self.diff_scan = None;
        }
        if self.last_diff_scan.elapsed() < DIFFS_EVERY {
            return;
        }
        self.last_diff_scan = Instant::now();
        // A folder whose `.git` is a folder is a repo's own checkout.
        let repos: Vec<PathBuf> = self.folder_order.iter().filter(|f| f.join(".git").is_dir()).cloned().collect();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let stats = repos.into_iter().filter_map(|r| worktree::uncommitted(&r).map(|s| (r, s))).collect();
            let _ = tx.send(stats);
        });
        self.diff_scan = Some(rx);
    }

    // ---- session news ----------------------------------------------------

    /// Session news, each poll: passes on the turns that just ended
    /// (`stops`), reads the shared checkouts' branches every `RELAY_EVERY`,
    /// and brings the inbox files up to date.
    fn relay(&mut self, stops: Vec<(String, String)>) {
        // A Claude that's gone, or a tab back at a shell, keeps no news.
        let gone: Vec<String> = self.tabs.iter().filter(|t| !t.claude_live()).map(|t| t.uuid.clone()).collect();
        for tab in gone {
            self.inboxes.forget(&tab);
        }
        if !self.session_news {
            let all: Vec<String> = self.tabs.iter().map(|t| t.uuid.clone()).collect();
            for tab in all {
                self.inboxes.forget(&tab);
            }
            self.heads.clear();
            self.upstreams.clear();
            self.relay_scan = None;
            return;
        }
        self.press_wake_enters();
        let peers = self.peers();
        let mut deliveries = Vec::new();
        for (tab, message) in stops {
            deliveries.extend(relay::route_turn(&peers, &tab, &message));
        }

        if let Some(rx) = &self.relay_scan {
            match rx.try_recv() {
                Ok(scan) => {
                    self.relay_scan = None;
                    deliveries.extend(self.apply_relay_scan(scan, &peers));
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => self.relay_scan = None,
            }
        }
        if self.relay_scan.is_none() && self.last_relay_scan.elapsed() >= RELAY_EVERY {
            self.start_relay_scan(&peers);
        }

        let mut wake: Vec<String> = Vec::new();
        for d in deliveries {
            if d.urgent && !wake.contains(&d.to) {
                wake.push(d.to.clone());
            }
            self.inboxes.push(&d.to, d.text);
        }
        for tab in wake {
            self.wake(&tab);
        }
        self.inboxes.sync();
    }

    /// Starts, restarts or stops listing your other Macs' sessions, after
    /// it's turned on or off or its folder changed.
    fn start_sync(&mut self) {
        if let Some(mut old) = self.sync.take() {
            old.goodbye();
        }
        if !self.sync_on {
            return;
        }
        // iCloud Drive's folder is made if it isn't there; one you picked
        // has to be.
        let (folder, make) = match &self.sync_folder {
            Some(folder) => (folder.clone(), false),
            None => match sync::icloud_folder() {
                Some(folder) => (folder, true),
                None => return,
            },
        };
        let id = self.sync_device.get_or_insert_with(|| uuid::Uuid::new_v4().to_string()).clone();
        // A test copy keeps its key in its own data folder, so it never
        // touches the real one in the keychain.
        let key_home = if state::custom_data_dir() {
            sync::KeyHome::File(state::data_dir().join("sync-key"))
        } else {
            sync::KeyHome::Keychain(sync::KEYCHAIN_SERVICE)
        };
        self.sync = Some(Syncer::new(folder, make, key_home, id, sync::computer_name()));
        self.mark_dirty();
    }

    /// This Mac's Claude sessions, as cards for the other Macs.
    fn sync_cards(&self, sync: &Syncer) -> (Vec<sync::Card>, Vec<PathBuf>) {
        let mut cards = Vec::new();
        let mut dirs = Vec::new();
        // Claude itself in the foreground: a Claude tab whose Claude never
        // started, or has handed back to the shell, has nothing to carry on.
        for tab in self.tabs.iter().filter(|t| t.claude_live() && t.claude_running) {
            let Some(session) = tab.claude_session.clone() else { continue };
            let dir = tab.here().to_path_buf();
            let prompts = self.prompt_logs.get(&tab.id).map(|l| l.prompts.as_slice()).unwrap_or_default();
            let status = match tab.status {
                Some(AgentStatus::Busy) => sync::CardStatus::Working,
                Some(AgentStatus::Done | AgentStatus::NeedsInput) => sync::CardStatus::Waiting,
                _ => sync::CardStatus::Idle,
            };
            cards.push(sync::Card {
                session,
                name: tab.label(),
                status,
                // Not "now" when unknown: that would change the card, and
                // rewrite the file, every second.
                since: tab.status_at.map(sync::secs).unwrap_or(0),
                folder: state::tildify(&dir),
                git: sync.place(&dir).cloned(),
                first_prompt: prompts.first().map(|p| sync::clip(&p.text, 600)),
                prompts: prompts[prompts.len().saturating_sub(3)..].iter().map(|p| sync::clip(&p.text, 400)).collect(),
                last_message: tab.last_message.as_deref().map(|m| sync::clip(m, 1500)),
            });
            if !dirs.contains(&dir) {
                dirs.push(dir);
            }
        }
        (cards, dirs)
    }

    fn sync_tick(&mut self) {
        let Some(mut sync) = self.sync.take() else { return };
        let (cards, dirs) = self.sync_cards(&sync);
        sync.tick(cards, dirs);
        self.sync = Some(sync);
    }

    /// Every live Claude, as session news sees it.
    fn peers(&self) -> Vec<relay::Peer> {
        self.tabs
            .iter()
            .filter(|t| t.claude_live())
            .map(|t| relay::Peer {
                tab: t.uuid.clone(),
                label: t.label(),
                repo: t.group.clone(),
                checkout: t.worktree.clone().unwrap_or_else(|| t.group.clone()),
                working: t.status == Some(AgentStatus::Busy)
                    || t.waiting_since.is_some_and(|w| w.elapsed().unwrap_or_default() < RELAY_WORKING),
            })
            .collect()
    }

    /// Reads, on a thread, the branch of each checkout in a repo where two
    /// or more Claudes work, and the remote default branch of each such repo.
    /// A repo with one Claude has no one to tell.
    fn start_relay_scan(&mut self, peers: &[relay::Peer]) {
        self.last_relay_scan = Instant::now();
        let shared = |repo: &Path| peers.iter().filter(|p| p.repo == repo).count() > 1;
        let mut checkouts: Vec<(PathBuf, Option<relay::Head>)> = Vec::new();
        let mut repos: Vec<(PathBuf, Option<relay::Head>)> = Vec::new();
        for p in peers.iter().filter(|p| shared(&p.repo)) {
            if !checkouts.iter().any(|(c, _)| *c == p.checkout) {
                checkouts.push((p.checkout.clone(), self.heads.get(&p.checkout).cloned()));
            }
            if p.repo.join(".git").is_dir() && !repos.iter().any(|(r, _)| *r == p.repo) {
                repos.push((p.repo.clone(), self.upstreams.get(&p.repo).cloned()));
            }
        }
        if checkouts.is_empty() {
            self.heads.clear();
            self.upstreams.clear();
            return;
        }
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(relay::scan(checkouts, repos));
        });
        self.relay_scan = Some(rx);
    }

    /// Keeps a scan's heads, and says who to tell about what moved. A
    /// checkout left out of it is forgotten, so it starts afresh if it comes
    /// back rather than reporting old news.
    fn apply_relay_scan(&mut self, scan: relay::Scan, peers: &[relay::Peer]) -> Vec<relay::Delivery> {
        let mut out = Vec::new();
        self.heads.clear();
        for (checkout, head, change) in scan.heads {
            let Some(head) = head else { continue };
            if let (Some(change), Some(p)) = (&change, peers.iter().find(|p| p.checkout == checkout)) {
                out.extend(relay::route_checkout(peers, &p.repo, &checkout, &head, change));
            }
            self.heads.insert(checkout, head);
        }
        self.upstreams.clear();
        for (repo, head, change) in scan.upstreams {
            let Some(head) = head else { continue };
            if let Some(change) = &change {
                out.extend(relay::route_upstream(peers, &repo, &head, change));
            }
            self.upstreams.insert(repo, head);
        }
        out
    }

    /// Types a tab's news into its Claude and submits it, when that's safe:
    /// Claude itself is in the foreground (not a shell or an editor it
    /// opened), waiting for you since less than `WAKE_WITHIN` and not asking
    /// anything (Enter would answer it), its input box is empty, you're not
    /// looking at it, and it wasn't woken in the last `WAKE_GAP`. Otherwise
    /// the news waits in its inbox for the next prompt or tool call.
    fn wake(&mut self, uuid: &str) {
        let looking = self.window_focused.then_some(self.active).flatten();
        let Some(tab) = self.tabs.iter_mut().find(|t| t.uuid == uuid) else { return };
        let waiting = matches!(tab.status, Some(AgentStatus::Done | AgentStatus::NeedsInput))
            && !tab.asking
            && tab.waiting_since.is_some_and(|w| w.elapsed().unwrap_or_default() < WAKE_WITHIN);
        let mode = *tab.session.term.lock().mode();
        if !tab.claude_running
            || !waiting
            || tab.typed
            || tab.editor_running
            || looking == Some(tab.id)
            || tab.enter_at.is_some()
            || tab.woken_at.is_some_and(|at| at.elapsed() < WAKE_GAP)
            // Without bracketed paste, each line of it would be an Enter.
            || !mode.contains(TermMode::BRACKETED_PASTE)
            // A draft can outlast `typed`: a background task's notice
            // starts a turn without sending it.
            || seek::input_box_empty(&tab.session.screen_cells()) != Some(true)
        {
            return;
        }
        let notes = self.inboxes.take(uuid);
        if notes.is_empty() {
            return;
        }
        tab.session.write(input::encode_paste(&relay::wake_prompt(&notes), mode));
        tab.enter_at = Some(Instant::now() + WAKE_ENTER_AFTER);
        tab.woken_at = Some(Instant::now());
        tab.relay_turn = true;
    }

    /// Presses Enter on the wake-ups pasted a moment ago, unless you've
    /// started typing there since: then it's yours to send.
    fn press_wake_enters(&mut self) {
        for tab in &mut self.tabs {
            let Some(at) = tab.enter_at else { continue };
            if Instant::now() < at {
                continue;
            }
            tab.enter_at = None;
            if tab.typed || !tab.claude_running || tab.asking {
                tab.relay_turn = false;
                continue;
            }
            tab.session.write(b"\r".to_vec());
        }
    }

    /// Shows the uncommitted changes in `repo`'s own checkout in the editor,
    /// going back to the editor tab already showing them if there is one.
    fn show_uncommitted(&mut self, repo: PathBuf) {
        let open = self.tabs.iter().find(|t| {
            t.group == repo && t.worktree.is_none() && t.editor_running && t.review == Some(Review::Uncommitted)
        });
        match open.map(|t| t.id) {
            Some(id) => self.activate(id),
            None => {
                self.spawn(repo, Launch::Editor { review: Some(Review::Uncommitted) });
            }
        }
    }

    /// The worktrees listed under `folder`: git's, plus any a tab is in that
    /// git no longer lists, by name.
    fn folder_worktrees(&self, folder: &Path) -> Vec<Worktree> {
        let mut all = self.worktrees.get(folder).cloned().unwrap_or_default();
        for tab in self.tabs.iter().filter(|t| t.group == folder) {
            if let Some(path) = &tab.worktree
                && !all.iter().any(|w| &w.path == path)
            {
                all.push(Worktree { path: path.clone(), branch: None, lock: None });
            }
        }
        all.sort_by_key(|w| w.name().to_lowercase());
        all
    }

    /// ⌘D: ask what to call a fork of the active session, then fork it.
    fn ask_fork(&mut self) {
        let Some(tab) = self.active_tab() else { return };
        if !tab.is_claude() {
            self.toast("No Claude session in this tab to fork. ⌘E starts one.".into());
            return;
        }
        let id = tab.id;
        self.open_dialog(Dialog::Name { tab: id, text: String::new(), fork: true });
    }

    /// Fork tab `id` into a new tab. An empty name leaves naming to Claude.
    fn fork_tab(&mut self, id: u64, name: Option<String>) {
        // It may have closed while the dialog was up.
        let Some(tab) = self.tab(id).filter(|t| t.is_claude()) else {
            self.toast("That session closed before it could fork".into());
            return;
        };
        // A hand-typed `claude` never reported its ID; `--continue` forks the
        // most recent conversation in the folder instead.
        let parent = tab.claude_session.clone();
        let cwd = tab.here().to_path_buf();
        let parent_label = tab.label();
        let launch = Launch::Claude(ClaudeLaunch::Fork { parent, name: name.clone() });
        if let Some(child) = self.spawn(cwd, launch) {
            if let Some(t) = self.tab_mut(child) {
                t.name = name;
            }
            self.toast(format!("Forked “{parent_label}”"));
        }
    }

    /// ⌘N: a new shell in a folder you pick.
    fn ask_folder(&mut self) {
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| "/".into());
        self.open_dialog(Dialog::Folder(Picker::new(self.recent_folders.clone(), home)));
    }

    fn ask_rename(&mut self, id: u64) {
        let text = self.tab(id).and_then(|t| t.name.clone()).unwrap_or_default();
        self.open_dialog(Dialog::Name { tab: id, text, fork: false });
    }

    /// ⌘J: a to-do for the Claude session in tab `id` (the active one if
    /// None), or for its folder when it has none.
    fn ask_todo(&mut self, id: Option<u64>) {
        let Some(tab) = id.map_or_else(|| self.active_tab(), |id| self.tab(id)) else { return };
        let folder = tab.group.clone();
        let session = tab.claude_session.clone().filter(|_| tab.is_claude()).map(|s| (s, tab.here().to_path_buf()));
        let about = if session.is_some() { tab.label() } else { state::folder_name(&folder) };
        self.open_dialog(Dialog::Todo { folder, session, about, text: String::new(), editing: None });
    }

    fn ask_folder_todo(&mut self, folder: PathBuf) {
        let about = state::folder_name(&folder);
        self.open_dialog(Dialog::Todo { folder, session: None, about, text: String::new(), editing: None });
    }

    fn ask_edit_todo(&mut self, id: &str) {
        let Some(t) = self.todos.get(id) else { return };
        let (folder, text) = (t.folder.clone(), t.text.clone());
        self.open_dialog(Dialog::Todo { about: state::folder_name(&folder), folder, session: None, text, editing: Some(id.to_string()) });
    }

    /// A to-do's Linear side: what its menu offers, and its issue's ID
    /// for the row (DUB-123), or "sending" while that's being made.
    fn todo_linear<'a>(&'a self, t: &todo::Todo) -> (TodoLinear<'a>, Option<&'a str>) {
        if self.linear.connected().is_none() {
            return (TodoLinear::default(), None);
        }
        match self.linear.state.tracked_for(&t.id) {
            Some(tr) => {
                let badge = if tr.pending || tr.identifier.is_empty() { "sending" } else { tr.identifier.as_str() };
                (TodoLinear { url: Some(tr.url.as_str()).filter(|u| !u.is_empty()), can_send: false }, Some(badge))
            }
            None => (TodoLinear { url: None, can_send: self.linear.state.link_for(&t.folder).is_some() }, None),
        }
    }

    /// Whether a tab has this Claude session open.
    fn session_open(&self, session: &str) -> bool {
        self.tabs.iter().any(|t| t.claude_session.as_deref() == Some(session))
    }

    /// A new tab with Claude started on the to-do's text, which then
    /// belongs to that session.
    fn start_todo(&mut self, id: &str) {
        let Some(t) = self.todos.get(id) else { return };
        let (folder, prompt) = (t.folder.clone(), t.text.clone());
        if !folder.is_dir() {
            self.toast(format!("{} isn't there anymore", state::tildify(&folder)));
            return;
        }
        let Some(tab) = self.spawn(folder, Launch::Claude(ClaudeLaunch::Start { prompt })) else { return };
        let session = self.tab(tab).and_then(|t| t.claude_session.clone().map(|s| (s, t.here().to_path_buf())));
        if self.todos.link(id, session) {
            self.todos.save();
        }
    }

    /// Opens the to-do's session again, in a new tab. If its conversation
    /// is gone, the to-do stays, for the folder.
    fn resume_todo(&mut self, id: &str) {
        let Some(t) = self.todos.get(id) else { return };
        let Some(session) = t.session.clone() else { return };
        if let Some(open) = self.tabs.iter().find(|t| t.claude_session.as_deref() == Some(&session)).map(|t| t.id) {
            self.activate(open);
            return;
        }
        let cwd = t.cwd.clone().filter(|c| c.is_dir()).unwrap_or_else(|| t.folder.clone());
        let exists = claude::transcript_path(&cwd, &session).is_some_and(|p| p.exists());
        if !exists || !cwd.is_dir() {
            self.todos.link(id, None);
            self.todos.save();
            self.toast("That session's conversation is gone. The to-do stays, for the folder.".into());
            return;
        }
        self.spawn(cwd, Launch::Claude(ClaudeLaunch::Resume { session, prompt: None }));
    }

    fn todo_act(&mut self, act: TodoAct) {
        let changed = match act {
            TodoAct::Done(id, done) => {
                let text = self.todos.get(&id).map(|t| t.text.clone()).unwrap_or_default();
                let changed = self.todos.set_done(&id, done);
                self.linear.touched(&id);
                if changed && done {
                    self.toast(format!("Done: {}", truncate(&text, 60)));
                }
                changed
            }
            TodoAct::Edit(id) => {
                self.ask_edit_todo(&id);
                false
            }
            TodoAct::Delete(id) => {
                let removed = self.todos.remove(&id);
                // A linked one's issue stays in Linear; the next sync notes
                // that it was dismissed here.
                self.linear.nudge();
                removed
            }
            TodoAct::Start(id) => {
                self.start_todo(&id);
                false
            }
            TodoAct::Resume(id) => {
                self.resume_todo(&id);
                false
            }
            TodoAct::Unlink(id) => self.todos.link(&id, None),
            TodoAct::Add(tab) => {
                self.ask_todo(Some(tab));
                false
            }
            TodoAct::AddToFolder(folder) => {
                self.ask_folder_todo(folder);
                false
            }
            TodoAct::ToggleDone(folder) => {
                match self.done_shown.iter().position(|f| *f == folder) {
                    Some(i) => {
                        self.done_shown.remove(i);
                    }
                    None => self.done_shown.push(folder),
                }
                false
            }
            TodoAct::ClearDone(folder) => self.todos.clear_done(&folder),
            TodoAct::SendToLinear(id) => {
                if let Some(t) = self.todos.get(&id).cloned()
                    && let Err(e) = self.linear.send(&t)
                {
                    self.toast(e);
                }
                false
            }
            TodoAct::OpenInLinear(url) => {
                open_link(&url);
                false
            }
            TodoAct::LinkFolder(folder) => {
                self.linear.load_projects();
                self.open_dialog(Dialog::LinearProject { folder, query: String::new(), selected: 0 });
                false
            }
            TodoAct::UnlinkFolder(folder) => {
                self.linear.unlink(&folder, &self.todos);
                self.toast(format!("{} no longer syncs with Linear. Its to-dos stay.", state::folder_name(&folder)));
                false
            }
        };
        if changed {
            self.todos.save();
        }
    }

    /// Picks up what Linear sent and starts the next sync when it's due.
    fn linear_tick(&mut self) {
        let tick = self.linear.tick(&mut self.todos);
        if tick.todos_changed {
            self.todos.save();
        }
        match tick.connected {
            Some(Ok(account)) => {
                self.linear_paste.clear();
                self.toast(format!("Connected to Linear: {} as {}", account.workspace, account.name));
            }
            Some(Err(e)) => self.toast(format!("Couldn't connect to Linear: {e}")),
            None => {}
        }
        match tick.notes.as_slice() {
            [] => {}
            [one] => self.toast(one.clone()),
            [first, rest @ ..] => self.toast(format!("{first} (and {} more from Linear)", rest.len())),
        }
    }

    /// The sidebar's folders: every one with tabs, then those with only
    /// to-dos left, which have no ⌘ number.
    fn sidebar_folders(&self) -> Vec<(PathBuf, Vec<u64>)> {
        let mut list = self.folders();
        for folder in self.todos.open_folders() {
            if !list.iter().any(|(f, _)| *f == folder) {
                list.push((folder, Vec::new()));
            }
        }
        list
    }

    fn open_dialog(&mut self, dialog: Dialog) {
        // The intro is up; one thing at a time.
        if self.intro.is_some() {
            return;
        }
        // A jump in progress would keep paging the terminal behind it.
        self.seek = None;
        self.dialog = Some(dialog);
    }

    /// What's new, at this version's notes (or the newest, if it has none).
    fn show_whats_new(&mut self) {
        let entries = changelog::entries();
        let at = changelog::index_of(&entries, update::VERSION);
        self.dialog = None;
        self.open_dialog(Dialog::WhatsNew { entries, at });
    }

    /// The first time this version runs (after an update or an install),
    /// show what's new in it, once the intro and any dialog are out of the way.
    fn whats_new_on_first_run(&mut self, ctx: &egui::Context) {
        if self.seen_version.as_deref() == Some(update::VERSION) || self.intro.is_some() || self.dialog.is_some() {
            return;
        }
        // Not on a frame with a key down: the Enter that closed the intro
        // would close this too.
        if ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Key { .. }))) {
            ctx.request_repaint();
            return;
        }
        self.seen_version = Some(update::VERSION.to_string());
        self.mark_dirty();
        let entries = changelog::entries();
        if entries.iter().any(|e| e.version == update::VERSION) {
            self.show_whats_new();
        }
    }

    /// Opens Help, or closes it when it's already open (⌘/).
    fn toggle_help(&mut self) {
        if matches!(self.dialog, Some(Dialog::Help(_))) {
            self.dialog = None;
        } else if self.dialog.is_none() || matches!(self.dialog, Some(Dialog::Prefs)) {
            self.dialog = None;
            self.open_dialog(Dialog::Help(Help::new(self.keymap.unwrap_or_default())));
        }
    }

    /// Opens Preferences, or closes it when it's already open (⌘,).
    fn toggle_prefs(&mut self) {
        if matches!(self.dialog, Some(Dialog::Prefs)) {
            self.dialog = None;
        } else if self.dialog.is_none() || matches!(self.dialog, Some(Dialog::Help(_))) {
            self.dialog = None;
            self.start_folder_text = self.start_folder.as_deref().map(state::tildify).unwrap_or_default();
            self.open_dialog(Dialog::Prefs);
        }
    }

    /// Opens the overview, or closes it when it's already open (⌘B).
    fn toggle_overview(&mut self) {
        if matches!(self.dialog, Some(Dialog::Overview(_))) {
            self.dialog = None;
            self.last_input = Instant::now();
        } else if self.dialog.is_none() || matches!(self.dialog, Some(Dialog::Help(_) | Dialog::Prefs)) {
            self.dialog = None;
            self.open_dialog(Dialog::Overview(overview::View::new(None)));
        }
    }

    // ---- panes -----------------------------------------------------------

    /// ⌃Tab (⌃⇧Tab): the switcher, on the pane used before this one (or the
    /// oldest). It stays while ⌃ is held.
    fn open_switcher(&mut self, back: bool) {
        if self.dialog.is_some() {
            return;
        }
        let ids: Vec<u64> = self.tabs.iter().map(|t| t.id).collect();
        let order = panes::recent_first(&self.recent, &ids);
        if order.len() < 2 {
            self.toast("Only one pane".into());
            return;
        }
        self.open_dialog(Dialog::Switcher(panes::Switcher::new(order, back)));
    }

    /// ⌘L: every pane as a square, or put them away again.
    fn toggle_launchpad(&mut self, ctx: &egui::Context) {
        match &mut self.dialog {
            Some(Dialog::Launchpad(lp)) => lp.close(ctx.input(|i| i.time)),
            None => {
                if self.tabs.is_empty() {
                    return;
                }
                let at = self.active.and_then(|id| self.tabs.iter().position(|t| t.id == id)).unwrap_or(0);
                self.open_dialog(Dialog::Launchpad(panes::Launchpad::new(at)));
            }
            _ => {}
        }
    }

    /// ⌘\: desk mode on or off.
    fn toggle_desk(&mut self) {
        self.desk = !self.desk;
        self.toast(if self.desk { "Desk mode  ·  ⌘\\ for the sidebar".into() } else { "Sidebar".into() });
        self.mark_dirty();
    }

    /// A pane dragged to a new place in the launchpad. That's the tabs' own
    /// order, which the sidebar keeps within each folder.
    fn move_tab(&mut self, id: u64, to: usize) {
        if let Some(from) = self.tabs.iter().position(|t| t.id == id) {
            panes::move_to(&mut self.tabs, from, to);
            self.mark_dirty();
        }
    }

    /// Every tab as the switcher, the launchpad and the dock show it.
    fn pane_cards(&self, now: f64) -> Vec<panes::Card> {
        self.tabs
            .iter()
            .map(|t| {
                let (glyph, color) = status_icon(t, now);
                let detail = match t.status {
                    Some(AgentStatus::NeedsInput) if t.claude_live() => t.status_message.clone(),
                    _ => t.activity_tag(),
                };
                panes::Card { id: t.id, label: t.label(), folder: state::folder_name(&t.group), glyph, color, detail }
            })
            .collect()
    }

    /// After a while with no input, the overview opens by itself, so it's
    /// there when you come back. Not over the intro or another dialog.
    fn overview_when_idle(&mut self, ctx: &egui::Context) {
        if !self.idle_overview || self.dialog.is_some() || self.intro.is_some() {
            return;
        }
        if self.last_input.elapsed() >= overview::idle_after(self.idle_minutes) {
            self.open_dialog(Dialog::Overview(overview::View::new(Some(self.last_input))));
            ctx.request_repaint();
        }
    }

    /// What the overview shows: each Claude tab, and each folder.
    fn overview_board(&self) -> overview::Board {
        let state_of = |t: &Tab| match t.status {
            _ if !t.claude_live() => overview::State::Ended,
            Some(AgentStatus::Busy) => overview::State::Working,
            _ if t.backgrounded() => overview::State::Background,
            Some(AgentStatus::NeedsInput) => overview::State::NeedsInput,
            Some(AgentStatus::Done) => overview::State::Done,
            Some(AgentStatus::Ended) => overview::State::Ended,
            _ => overview::State::Idle,
        };
        let items = self
            .tabs
            .iter()
            .filter(|t| t.is_claude())
            .map(|t| {
                let state = state_of(t);
                let detail = match state {
                    overview::State::NeedsInput => t.status_message.clone(),
                    _ => t.activity_tag(),
                };
                let prompt = self.prompt_logs.get(&t.id).and_then(|log| log.prompts.last()).map(|p| p.text.clone());
                overview::Item {
                    id: t.id,
                    label: t.label(),
                    folder: state::folder_name(&t.group),
                    state,
                    waiting_since: t.waiting_since,
                    active_at: t.active_at,
                    busy_since: t.busy_since,
                    unseen: t.unseen,
                    asking: t.asking && t.status == Some(AgentStatus::NeedsInput),
                    prompt,
                    detail,
                }
            })
            .collect();
        let folders = self
            .folders()
            .into_iter()
            .map(|(folder, ids)| {
                let tabs: Vec<&Tab> = ids.iter().filter_map(|id| self.tab(*id)).collect();
                overview::Folder {
                    name: state::folder_name(&folder),
                    states: tabs.iter().filter(|t| t.is_claude()).map(|t| state_of(t)).collect(),
                    shells: tabs.iter().filter(|t| !t.is_claude()).count(),
                    tab: self.last_in_folder.get(&folder).copied().filter(|id| ids.contains(id)).or(ids.first().copied()),
                }
            })
            .collect();
        overview::Board { items, folders }
    }

    /// The editor's keys changed. It's saved straight away, since editor
    /// tabs read it from the state file.
    fn set_keymap(&mut self, keymap: Keymap) {
        self.keymap = Some(keymap);
        self.intro_pick = keymap;
        self.save();
    }

    fn show_intro(&mut self) {
        self.dialog = None;
        self.intro_pick = self.keymap.unwrap_or_default();
        self.intro = Some(0);
    }

    /// Draws the open dialog and acts on its answer.
    fn show_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut open) = self.dialog.take() else { return };
        match &mut open {
            Dialog::Folder(picker) => match dialog::folder(ctx, picker) {
                Outcome::Open => {}
                Outcome::Cancel => return,
                Outcome::Done((dir, claude)) => {
                    let launch = if claude { Launch::Claude(ClaudeLaunch::New) } else { Launch::Shell };
                    self.spawn(dir, launch);
                    return;
                }
            },
            Dialog::Help(help) => match help::show(ctx, help, self.keymap.unwrap_or_default()) {
                help::Outcome::Open => {}
                help::Outcome::Close => return,
                help::Outcome::Intro => {
                    self.show_intro();
                    return;
                }
                help::Outcome::Prefs => open = Dialog::Prefs,
                help::Outcome::WhatsNew => {
                    let entries = changelog::entries();
                    let at = changelog::index_of(&entries, update::VERSION);
                    open = Dialog::WhatsNew { entries, at };
                }
            },
            Dialog::Switcher(sw) => {
                let cards = self.pane_cards(ctx.input(|i| i.time));
                let outcome = {
                    let (tabs, metrics) = (&self.tabs, self.metrics.clone());
                    let mut thumb = |ui: &mut egui::Ui, id: u64, r: Rect, a: f32| paint_thumbnail(tabs, metrics.as_ref(), ui, id, r, a);
                    panes::switcher(ctx, sw, &cards, &mut thumb)
                };
                match outcome {
                    panes::Outcome::Open | panes::Outcome::Move { .. } => {}
                    panes::Outcome::Close => return,
                    panes::Outcome::Go(id) => {
                        self.activate(id);
                        ctx.request_repaint();
                        return;
                    }
                }
            }
            Dialog::Launchpad(lp) => {
                let cards = self.pane_cards(ctx.input(|i| i.time));
                let outcome = {
                    let (tabs, metrics) = (&self.tabs, self.metrics.clone());
                    let mut thumb = |ui: &mut egui::Ui, id: u64, r: Rect, a: f32| paint_thumbnail(tabs, metrics.as_ref(), ui, id, r, a);
                    panes::launchpad(ctx, lp, &cards, self.pane_rect, &mut thumb)
                };
                match outcome {
                    panes::Outcome::Open => {}
                    panes::Outcome::Close => return,
                    panes::Outcome::Go(id) => {
                        self.activate(id);
                        ctx.request_repaint();
                        return;
                    }
                    panes::Outcome::Move { id, to } => self.move_tab(id, to),
                }
            }
            Dialog::Overview(view) => {
                let board = self.overview_board();
                match overview::show(ctx, view, &board) {
                    overview::Outcome::Open => {}
                    overview::Outcome::Close => {
                        self.last_input = Instant::now();
                        return;
                    }
                    overview::Outcome::Go(id) => {
                        self.last_input = Instant::now();
                        self.activate(id);
                        return;
                    }
                }
            }
            Dialog::WhatsNew { entries, at } => match changelog::show(ctx, entries, at) {
                changelog::Outcome::Open => {}
                changelog::Outcome::Close => return,
            },
            Dialog::Prefs => match prefs::show(
                ctx,
                self.appearance,
                self.keymap.unwrap_or_default(),
                self.check_updates,
                self.idle_overview,
                self.idle_minutes,
                self.caps_esc_pref,
                self.user_hooks,
                self.session_news,
                &mut self.start_folder_text,
                prefs::SyncPrefs {
                    on: self.sync_on,
                    folder: &mut self.sync_folder_text,
                    default_folder: sync::icloud_folder().map(|p| state::tildify(&p)),
                    paste: &mut self.sync_paste,
                    unreadable: self.sync.as_ref().map_or(0, |s| s.others.unreadable),
                    error: self.sync.as_ref().and_then(|s| s.error.clone()),
                    no_folder: self.sync_on && self.sync.is_none(),
                },
                prefs::LinearPrefs {
                    connected: self.linear.connected().map(|a| (a.workspace.clone(), a.name.clone())),
                    paste: &mut self.linear_paste,
                    connecting: self.linear.connecting(),
                    error: self.linear.error.clone().or_else(|| self.linear.key_error.clone()),
                    synced: self.linear.synced_at.map(|t| overview::age(SystemTime::now().duration_since(t).unwrap_or_default())).map(|a| if a == "now" { "just now".into() } else { format!("{a} ago") }),
                    links: self.linear.state.links.iter().map(|l| format!("{} with {}", state::folder_name(&l.folder), l.project)).collect(),
                },
            ) {
                prefs::Outcome::Open => {}
                prefs::Outcome::Close => return,
                prefs::Outcome::Keymap(k) => self.set_keymap(k),
                prefs::Outcome::Appearance(a) => {
                    self.appearance = a;
                    self.mark_dirty();
                }
                prefs::Outcome::CheckUpdates(on) => {
                    self.check_updates = on;
                    self.mark_dirty();
                }
                prefs::Outcome::IdleOverview(on) => {
                    self.idle_overview = on;
                    self.mark_dirty();
                }
                prefs::Outcome::UserHooks(on) => self.set_user_hooks(on),
                prefs::Outcome::SessionNews(on) => {
                    self.session_news = on;
                    self.mark_dirty();
                }
                prefs::Outcome::Sync(on) => {
                    self.sync_on = on;
                    self.start_sync();
                    self.mark_dirty();
                }
                prefs::Outcome::SyncFolder(folder) => {
                    self.sync_folder = folder;
                    self.start_sync();
                    self.mark_dirty();
                }
                prefs::Outcome::ConnectLinear(key) => self.linear.connect(&key),
                prefs::Outcome::DisconnectLinear => {
                    self.linear.disconnect();
                    self.toast("Disconnected from Linear. Your to-dos stay here.".into());
                }
                prefs::Outcome::CopySyncKey => {
                    if let Some(code) = self.sync.as_ref().and_then(|s| s.key_code()) {
                        ctx.copy_text(code);
                        self.toast("Copied this Mac's key. Paste it in Preferences on your other Mac.".into());
                    }
                }
                prefs::Outcome::UseSyncKey(text) => match sync::Key::from_code(&text) {
                    Some(key) => {
                        let result = self.sync.as_mut().map(|s| s.set_key(key));
                        match result {
                            Some(Ok(())) => {
                                self.sync_paste.clear();
                                self.toast("This Mac now uses that key.".into());
                            }
                            Some(Err(e)) => self.toast(format!("Couldn't keep the key: {e}")),
                            None => {}
                        }
                    }
                    None => self.toast("That isn't a Huckit key. It starts with huckit-sync-1-.".into()),
                },
                prefs::Outcome::IdleMinutes(minutes) => {
                    self.idle_minutes = minutes;
                    self.mark_dirty();
                }
                prefs::Outcome::CapsEsc(on) => {
                    self.caps_esc_pref = on;
                    self.mark_dirty();
                }
                prefs::Outcome::StartFolder(dir) => {
                    self.start_folder = dir;
                    self.mark_dirty();
                }
                prefs::Outcome::CheckNow => {
                    self.updater.dismissed = None;
                    self.updater.check_now();
                    self.toast("Checking for updates…".into());
                }
                prefs::Outcome::Intro => {
                    self.show_intro();
                    return;
                }
            },
            Dialog::Worktree { repo, text } => {
                let title = format!("New worktree in {}", state::folder_name(repo));
                let cleaned = worktree::clean_name(text);
                let note = if cleaned.is_empty() {
                    "Claude starts in a new git worktree, a separate checkout of this repo on its own branch. Name it, \
                     or leave it empty and Claude will."
                        .to_string()
                } else {
                    format!("Claude starts in .claude/worktrees/{cleaned}, on a new branch worktree-{cleaned}.")
                };
                match dialog::name(ctx, &title, &note, "Name this worktree", "Start Claude", text) {
                    Outcome::Open => {}
                    Outcome::Cancel => return,
                    Outcome::Done(()) => {
                        let name = Some(worktree::clean_name(text)).filter(|n| !n.is_empty());
                        let repo = repo.clone();
                        self.spawn(repo, Launch::Claude(ClaudeLaunch::Worktree { name }));
                        return;
                    }
                }
            }
            Dialog::RemoveWorktree { repo, wt, changes, tabs, branch } => {
                let mut lines = vec![format!("Deletes {}.", state::tildify(&wt.path))];
                if *changes {
                    lines.push("It has changes that aren't committed. They'll be lost.".into());
                }
                match tabs.len() {
                    0 => {}
                    1 => lines.push("Closes the tab open in it.".into()),
                    n => lines.push(format!("Closes the {n} tabs open in it.")),
                }
                let claude_here = tabs.iter().any(|id| self.tab(*id).is_some_and(Tab::claude_live));
                match wt.lock() {
                    worktree::Lock::Claude { pid: Some(_) } if !claude_here => {
                        lines.push("Claude is still working in it outside Huckit, so it can't be removed yet.".into())
                    }
                    worktree::Lock::Other(_) => {
                        lines.push("It's locked (git worktree lock), so git will refuse until it's unlocked.".into())
                    }
                    _ => {}
                }
                let branch_label = wt.branch.as_ref().map(|b| format!("Also delete branch {b}, if its commits are merged"));
                let action = if *changes { "Remove anyway" } else { "Remove" };
                let title = format!("Remove worktree “{}”?", wt.name());
                match dialog::confirm(ctx, &title, &lines, branch_label.as_deref(), branch, action, *changes) {
                    Outcome::Open => {}
                    Outcome::Cancel => return,
                    Outcome::Done(()) => {
                        let (repo, wt, force, delete, tabs) = (repo.clone(), wt.clone(), *changes, *branch, tabs.clone());
                        self.remove_worktree(&repo, &wt, force, delete, &tabs);
                        return;
                    }
                }
            }
            Dialog::Name { tab, text, fork } => {
                let Some(label) = self.tab(*tab).map(Tab::label) else { return };
                let (title, note, placeholder, action) = if *fork {
                    (
                        format!("Fork “{}”", truncate(&label, 48)),
                        "The fork starts with this conversation, in a new tab. Name it, or leave it empty and Claude will.",
                        "Name this fork",
                        "Fork",
                    )
                } else {
                    (
                        format!("Rename “{}”", truncate(&label, 48)),
                        "Leave it empty to go back to the name it would have had.",
                        "Name this tab",
                        "Rename",
                    )
                };
                match dialog::name(ctx, &title, note, placeholder, action, text) {
                    Outcome::Open => {}
                    Outcome::Cancel => return,
                    Outcome::Done(()) => {
                        let name = Some(text.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|n| !n.is_empty());
                        let id = *tab;
                        if *fork {
                            self.fork_tab(id, name);
                        } else if let Some(t) = self.tab_mut(id) {
                            t.name = name;
                            self.mark_dirty();
                        }
                        return;
                    }
                }
            }
            Dialog::LinearProject { folder, query, selected } => {
                let name = state::folder_name(folder);
                match dialog::linear_project(ctx, &name, self.linear.projects.as_ref(), query, selected) {
                    Outcome::Open => {}
                    Outcome::Cancel => return,
                    Outcome::Done(project) => {
                        let folder = folder.clone();
                        self.linear.link(&folder, &project);
                        self.toast(format!("{name} syncs with {} in Linear", project.name));
                        return;
                    }
                }
            }
            Dialog::Todo { folder, session, about, text, editing } => {
                let place = state::folder_name(folder);
                let (title, note, action, alt) = match (editing.is_some(), session.is_some()) {
                    (true, _) => ("Edit to-do".to_string(), "Leave it empty to keep it as it was.".to_string(), "Save", None),
                    (false, true) => (
                        format!("To-do for “{}”", truncate(about, 48)),
                        "Listed under this session until you check it off, even after its tab closes.".to_string(),
                        "Add",
                        Some(format!("add to {place} instead")),
                    ),
                    (false, false) => (
                        format!("To-do for {}", truncate(about, 48)),
                        format!("Listed under {place} until you check it off. Its menu can start a Claude session on it."),
                        "Add",
                        None,
                    ),
                };
                match dialog::ask_text(ctx, &title, &note, "What's left to do?", action, alt.as_deref(), text) {
                    Outcome::Open => {}
                    Outcome::Cancel => return,
                    Outcome::Done(to_folder) => {
                        let changed = match editing {
                            Some(id) => {
                                let changed = self.todos.edit(id, text);
                                if changed {
                                    self.linear.touched(id);
                                }
                                changed
                            }
                            None => {
                                let session = if to_folder { None } else { session.clone() };
                                self.todos.add(folder, text, session).is_some()
                            }
                        };
                        if changed {
                            self.todos.save();
                        }
                        return;
                    }
                }
            }
        }
        self.dialog = Some(open);
    }

    // ---- folders ---------------------------------------------------------

    fn folders(&self) -> Vec<(PathBuf, Vec<u64>)> {
        self.folder_order
            .iter()
            .map(|f| (f.clone(), self.tabs.iter().filter(|t| &t.group == f).map(|t| t.id).collect::<Vec<_>>()))
            .filter(|(_, ids)| !ids.is_empty())
            .collect()
    }

    fn cleanup_folders(&mut self) {
        let tabs = &self.tabs;
        self.folder_order.retain(|f| tabs.iter().any(|t| &t.group == f));
        for tab in &self.tabs {
            if !self.folder_order.contains(&tab.group) {
                self.folder_order.push(tab.group.clone());
            }
        }
        let order = &self.folder_order;
        self.collapsed_folders.retain(|f| order.contains(f));
    }

    fn activate_folder(&mut self, folder: &Path) {
        let remembered = self.last_in_folder.get(folder).copied().filter(|id| self.tab(*id).is_some_and(|t| t.group == folder));
        let id = remembered.or_else(|| self.tabs.iter().filter(|t| t.group == folder).map(|t| t.id).next_back());
        if let Some(id) = id {
            self.activate(id);
        }
    }

    fn collapse_folder(&mut self, folder: &Path) {
        if !self.collapsed_folders.iter().any(|f| f.as_path() == folder) {
            self.collapsed_folders.push(folder.to_path_buf());
            self.mark_dirty();
        }
    }

    fn expand_folder(&mut self, folder: &Path) {
        let before = self.collapsed_folders.len();
        self.collapsed_folders.retain(|f| f.as_path() != folder);
        if self.collapsed_folders.len() != before {
            self.mark_dirty();
        }
    }

    fn cycle_folder(&mut self, delta: isize) {
        let folders = self.folders();
        if folders.is_empty() {
            return;
        }
        let current = self.active_tab().map(|t| t.group.clone());
        let idx = folders.iter().position(|(f, _)| Some(f) == current.as_ref()).unwrap_or(0) as isize;
        let next = (idx + delta).rem_euclid(folders.len() as isize) as usize;
        let folder = folders[next].0.clone();
        self.activate_folder(&folder);
    }

    /// A folder's tabs in sidebar order: the repo's own tabs, then each
    /// worktree's by name.
    fn tabs_in_folder(&self, group: &Path) -> Vec<u64> {
        let mut tabs: Vec<&Tab> = self.tabs.iter().filter(|t| t.group == group).collect();
        tabs.sort_by_key(|t| t.worktree.as_deref().map(|w| state::folder_name(w).to_lowercase()));
        tabs.iter().map(|t| t.id).collect()
    }

    fn cycle_tab_in_folder(&mut self, delta: isize) {
        let Some(active) = self.active_tab() else { return };
        let ids = self.tabs_in_folder(&active.group.clone());
        let idx = ids.iter().position(|id| Some(*id) == self.active).unwrap_or(0) as isize;
        let next = ids[(idx + delta).rem_euclid(ids.len() as isize) as usize];
        self.activate(next);
    }

    // ---- polling ---------------------------------------------------------

    /// Refresh what we know about every tab: its directory, what's running in
    /// it, what its Claude last reported, and whether it exited.
    fn poll(&mut self) {
        // The editor is this same binary, run as `huckit edit`.
        let self_exe = std::env::current_exe()
            .and_then(|p| p.canonicalize())
            .ok()
            .map(|p| p.to_string_lossy().into_owned());
        let mut exited = Vec::new();
        let mut regrouped = false;
        let mut moved_to: Vec<PathBuf> = Vec::new();
        let mut session_changed = false;
        let mut switched: Vec<u64> = Vec::new();
        // Sessions whose ID changed (`/clear`), old and new.
        let mut relinked: Vec<(String, String)> = Vec::new();
        let window_focused = self.window_focused;
        let active = self.active;
        // Turns that just ended, and how: news for the others in the checkout.
        let mut stops: Vec<(String, String)> = Vec::new();
        for tab in &mut self.tabs {
            if tab.session.exited() {
                exited.push(tab.id);
                continue;
            }
            if let Some(cwd) = procinfo::cwd_of(tab.session.pid) {
                tab.cwd = cwd;
            }

            let fg = procinfo::foreground_pgid(tab.session.master_fd).and_then(procinfo::exe_path);
            if let Some(path) = fg {
                tab.claude_running = procinfo::is_claude_exe(&path);
                // Claude left before a session began, so no SessionEnd hook
                // comes: Esc in ⌘R's list, or a folder it wasn't trusted in.
                // (One that did begin may just have handed the terminal to
                // an editor for a moment.)
                if tab.claude_seen
                    && !tab.claude_running
                    && tab.claude_session.is_none()
                    && tab.status.is_some_and(|s| s != AgentStatus::Ended)
                {
                    tab.status = Some(AgentStatus::Ended);
                }
                tab.claude_seen = tab.claude_running;
                tab.editor_running = self_exe.as_deref() == Some(path.as_str());
                tab.foreground = procinfo::short_name(&path);
            }

            if let Some(hook) = claude::read_hook_state(&self.hooks_dir, &tab.uuid)
                && Some(hook.changed_at) != tab.status_at
            {
                tab.status_at = Some(hook.changed_at);
                if hook.session_id.is_some() && hook.session_id != tab.claude_session {
                    if let (Some(old), Some(new)) = (&tab.claude_session, &hook.session_id) {
                        relinked.push((old.clone(), new.clone()));
                    }
                    tab.claude_session = hook.session_id;
                    session_changed = true;
                    switched.push(tab.id);
                }
                if hook.transcript.is_some() {
                    tab.transcript = hook.transcript;
                }
                tab.status_message = hook.message;
                if hook.cwd.is_some() {
                    tab.claude_cwd = hook.cwd;
                }
                let looking = active == Some(tab.id) && window_focused;
                let waits = |s: Option<AgentStatus>| matches!(s, Some(AgentStatus::Done | AgentStatus::NeedsInput));
                // Finishing, or asking, while you're elsewhere. Claude's
                // reminder a minute later that it's idle doesn't bring back
                // a session you've opened since.
                if waits(Some(hook.status)) && (!waits(tab.status) || hook.asking) && !looking {
                    tab.unseen = true;
                }
                tab.asking = hook.asking;
                match (waits(tab.status), waits(Some(hook.status))) {
                    (true, true) => {}
                    (false, true) => {
                        tab.waiting_since = Some(hook.changed_at);
                        tab.active_at = Some(hook.changed_at);
                    }
                    (_, false) => {
                        tab.waiting_since = None;
                        tab.active_at = Some(hook.changed_at);
                    }
                }
                if hook.status == AgentStatus::Busy && tab.status != Some(AgentStatus::Busy) {
                    tab.busy_since = Some(hook.changed_at);
                    // It took a prompt, so the input box is empty again.
                    tab.typed = false;
                }
                // A Stop we haven't seen, just now. One from before Huckit
                // started is old news.
                if let Some(at) = hook.stopped_at
                    && Some(at) != tab.background_since
                    && at.elapsed().unwrap_or_default() < RELAY_WORKING
                {
                    if std::mem::take(&mut tab.relay_turn) {
                        // Its answer to a wake-up: for you, not the others.
                    } else if let Some(message) = &hook.last_message {
                        stops.push((tab.uuid.clone(), message.clone()));
                    }
                }
                if hook.last_message.is_some() {
                    tab.last_message = hook.last_message.clone();
                }
                tab.status = Some(hook.status);
                tab.activity = hook.activity;
                tab.background = hook.background;
                tab.background_since = hook.stopped_at;
            }

            // A tab moves with its shell's cd, and with Claude into a worktree.
            if tab.here() != tab.placed_for {
                let here = tab.here().to_path_buf();
                let (group, worktree) = place(&here);
                if group != tab.group {
                    moved_to.push(group.clone());
                }
                tab.group = group;
                tab.worktree = worktree;
                tab.placed_for = here;
                regrouped = true;
            }

            if tab.session.shared.bell.swap(false, Ordering::Relaxed)
                && (active != Some(tab.id) || !window_focused)
            {
                tab.unseen = true;
            }
            tab.title = tab.session.shared.title.lock().unwrap().clone();
        }
        for id in exited {
            self.close(id);
        }
        self.relay(stops);
        self.sync_tick();
        for dir in moved_to {
            picker::remember(&mut self.recent_folders, &dir, RECENT_MAX);
        }
        if snapshot::take_request() {
            self.write_snapshot_text();
            self.snapshot_frames = 10;
        }
        if session_changed {
            self.mark_dirty();
        }
        // A session's to-dos go with it: to its new ID after /clear, and to
        // the folder its tab is in now.
        let mut todos_changed = false;
        for (old, new) in &relinked {
            todos_changed |= self.todos.relink(old, new);
        }
        for tab in &self.tabs {
            if let Some(session) = &tab.claude_session {
                todos_changed |= self.todos.follow(session, &tab.group, tab.here());
            }
        }
        if todos_changed {
            self.todos.save();
        }
        // ⌘R can pick a session another tab already has open. Two Claudes
        // writing one conversation get tangled, so say so.
        for id in switched {
            let Some(session) = self.tab(id).and_then(|t| t.claude_session.clone()) else { continue };
            if let Some(other) = self.tabs.iter().find(|t| t.id != id && t.claude_live() && t.claude_session.as_deref() == Some(&session)) {
                let label = other.label();
                self.toast(format!("That session is also open in “{}”", truncate(&label, 40)));
            }
        }
        if regrouped || self.last_worktree_scan.elapsed() >= WORKTREES_EVERY {
            self.scan_worktrees();
        }
        self.scan_diffs();
        if regrouped {
            self.cleanup_folders();
            if let Some(tab) = self.active_tab() {
                let (group, id) = (tab.group.clone(), tab.id);
                self.last_in_folder.insert(group, id);
            }
            self.mark_dirty();
        }
    }

    fn write_snapshot_text(&self) {
        let mut out = String::new();
        for (folder, ids) in self.folders() {
            for id in ids {
                let Some(tab) = self.tab(id) else { continue };
                let active = if self.active == Some(id) { " (active)" } else { "" };
                let log = self.prompt_logs.get(&id);
                out.push_str(&format!(
                    "=== {} / {}{active}  name={:?} kind={:?} fg={} editor={} claude_running={} status={:?} session={:?} forked_from={:?} model={:?} effort={:?} cwd={} worktree={:?} activity={:?} background={:?} news_waiting={} typed={} woken={}\n",
                    state::folder_name(&folder),
                    tab.label(),
                    tab.name,
                    tab.kind,
                    tab.foreground,
                    tab.editor_running,
                    tab.claude_running,
                    tab.status,
                    tab.claude_session,
                    tab.forked_from,
                    log.and_then(|l| l.model.as_deref()),
                    log.and_then(|l| l.effort.as_deref()),
                    tab.here().display(),
                    tab.worktree.as_deref().map(state::folder_name),
                    tab.activity_tag(),
                    tab.background.iter().map(|a| a.kind.as_str()).collect::<Vec<_>>(),
                    self.inboxes.waiting(&tab.uuid),
                    tab.typed,
                    tab.woken_at.is_some(),
                ));
                out.push_str(&tab.session.screen_text());
            }
        }
        let board = self.overview_board();
        let wall = SystemTime::now();
        let ago = |t: Option<SystemTime>| t.map(|t| overview::short_age(wall.duration_since(t).unwrap_or_default()));
        let needs: Vec<String> = overview::needs_you(&board.items).iter().map(|i| format!("{} {:?}", i.label, ago(i.waiting_since))).collect();
        let running: Vec<String> = overview::running(&board.items).iter().map(|i| format!("{} {:?}", i.label, ago(i.busy_since))).collect();
        out.push_str(&format!("=== fleet folded={} needs_you={needs:?} running={running:?} todos={}\n", self.fleet_folded, self.todos.open_count()));
        out.push_str(&format!(
            "=== user_hooks installed={} declined={} unreported={:?}\n",
            self.user_hooks,
            self.user_hooks_declined,
            self.unreported_claude().map(|t| t.label())
        ));
        out.push_str(&format!("=== update phase={:?} dismissed={:?} when_idle={}\n", self.updater.phase, self.updater.dismissed, self.restart_when_idle));
        let dialog = match &self.dialog {
            None => "none".to_string(),
            Some(Dialog::Folder(p)) => {
                let shown: Vec<String> = p.entries.iter().take(12).map(|e| p.display(&e.path)).collect();
                format!("folder query={:?} selected={} entries={shown:?}", p.query, p.selected)
            }
            Some(Dialog::Name { tab, text, fork }) => format!("name tab={tab} fork={fork} text={text:?}"),
            Some(Dialog::Help(h)) => format!("help page={:?} keys={:?}", h.page, h.keys),
            Some(Dialog::Prefs) => "prefs".to_string(),
            Some(Dialog::Switcher(sw)) => sw.describe(),
            Some(Dialog::Launchpad(lp)) => lp.describe(),
            Some(Dialog::Overview(view)) => {
                let board = self.overview_board();
                let names = |list: Vec<&overview::Item>| list.iter().map(|i| i.label.clone()).collect::<Vec<_>>();
                format!(
                    "overview {} waiting={:?} working={:?} recent={:?}",
                    view.describe(),
                    names(overview::waiting(&board.items)),
                    names(overview::working(&board.items)),
                    names(overview::recent(&board.items)),
                )
            }
            Some(Dialog::WhatsNew { entries, at }) => format!("whats-new {}", entries.get(*at).map_or("", |e| e.version.as_str())),
            Some(Dialog::Worktree { repo, text }) => format!("worktree repo={} text={text:?}", repo.display()),
            Some(Dialog::RemoveWorktree { wt, changes, tabs, branch, .. }) => {
                format!("remove-worktree {} changes={changes} tabs={} branch={branch}", wt.name(), tabs.len())
            }
            Some(Dialog::LinearProject { folder, query, selected }) => {
                let shown = match &self.linear.projects {
                    None => "none".to_string(),
                    Some(linear::Projects::Loading) => "loading".to_string(),
                    Some(linear::Projects::Failed(e)) => format!("failed: {e}"),
                    Some(linear::Projects::Loaded(list)) => format!("{:?}", list.iter().map(|p| format!("{} · {}", p.name, p.team_key)).collect::<Vec<_>>()),
                };
                format!("linear-project folder={} query={query:?} selected={selected} projects={shown}", state::folder_name(folder))
            }
            Some(Dialog::Todo { folder, session, text, editing, .. }) => {
                format!("todo folder={} session={:?} editing={} text={text:?}", state::folder_name(folder), session.as_ref().map(|s| &s.0), editing.is_some())
            }
        };
        let trees: Vec<String> = self.worktrees.values().flatten().map(Worktree::name).collect();
        out.push_str(&format!("=== worktrees {trees:?}\n"));
        out.push_str(&format!("=== dialog {dialog}\n"));
        out.push_str(&format!("=== linear {}\n", self.linear.describe()));
        let folders: Vec<String> = self.sidebar_folders().iter().map(|(f, ids)| format!("{} ({} tabs)", state::folder_name(f), ids.len())).collect();
        out.push_str(&format!("=== sidebar folders {folders:?}\n"));
        for t in &self.todos.items {
            let open = t.session.as_deref().is_some_and(|s| self.session_open(s));
            out.push_str(&format!(
                "=== todo {:?} folder={} done={} session={:?} tab_open={open} cwd={:?}\n",
                t.text,
                state::folder_name(&t.folder),
                t.done.is_some(),
                t.session,
                t.cwd.as_deref().map(state::tildify),
            ));
        }
        out.push_str(&format!("=== intro {:?} pick={:?} keymap={:?}\n", self.intro, self.intro_pick, self.keymap));
        let recent: Vec<String> = self.recent_folders.iter().map(|p| state::tildify(p)).collect();
        out.push_str(&format!("=== recent {recent:?}\n"));
        if let Some(sync) = &self.sync {
            let now = sync::now_secs();
            out.push_str(&format!(
                "=== sync folder={} device={:?} unreadable={} blocked={:?} error={:?}\n",
                sync.folder().display(),
                self.sync_device,
                sync.others.unreadable,
                sync.others.blocked,
                sync.error
            ));
            for d in &sync.others.devices {
                let seen = sync::Seen::of(d, now, sync.lost_after());
                let sessions: Vec<String> = d.sessions.iter().map(|c| format!("{} [{:?}] {}", c.name, c.status, c.folder)).collect();
                out.push_str(&format!("    {} ({}) {:?} beat {}s ago: {sessions:?}\n", d.name, d.id, seen, now.saturating_sub(d.beat)));
            }
        }
        snapshot::write_text(&out);
    }

    fn mark_dirty(&mut self) {
        self.dirty_since.get_or_insert_with(Instant::now);
    }

    fn save(&mut self) {
        let tabs = self
            .tabs
            .iter()
            .map(|t| SavedTab {
                // Claude's folder, so a session in a worktree resumes there.
                cwd: t.here().to_path_buf(),
                // Resume Claude next launch unless it had exited.
                claude_session: (t.claude_running
                    || (t.kind == TabKind::Claude && t.status != Some(AgentStatus::Ended)))
                .then(|| t.claude_session.clone())
                .flatten(),
                transcript: t.transcript.clone(),
                forked_from: t.forked_from.clone(),
                forked_at: t.forked_at.clone(),
                expanded: t.expanded,
                editor: t.editor_running,
                review: t.editor_running && t.review.is_some(),
                review_head: t.editor_running && t.review == Some(Review::Uncommitted),
                name: t.name.clone(),
                // Saved every time, so a crash mid-turn picks up too.
                mid_turn: t.mid_turn(),
                running: t.activity.as_ref().filter(|_| t.status == Some(AgentStatus::Busy)).map(describe),
                stopped: if t.claude_live() { t.background.iter().map(describe).collect() } else { Vec::new() },
            })
            .collect();
        let active = self.active.and_then(|id| self.tabs.iter().position(|t| t.id == id));
        state::save(&Saved {
            tabs,
            active,
            show_prompts: self.show_prompts,
            collapsed_folders: self.collapsed_folders.clone(),
            sidebar_width: Some(self.sidebar_width),
            intro_seen: self.intro_seen,
            check_updates: Some(self.check_updates),
            recent_folders: self.recent_folders.clone(),
            keymap: self.keymap,
            font_size: Some(self.font_size),
            sidebar_zoom: Some(self.sidebar_zoom),
            prompts_zoom: Some(self.prompts_zoom),
            seen_version: self.seen_version.clone(),
            idle_overview: Some(self.idle_overview),
            fleet_folded: self.fleet_folded,
            desk: self.desk,
            user_hooks_declined: self.user_hooks_declined,
            idle_minutes: Some(self.idle_minutes),
            caps_esc: Some(self.caps_esc_pref),
            start_folder: self.start_folder.clone(),
            session_news: Some(self.session_news),
            appearance: Some(self.appearance),
            light: theme::is_light(),
            sync: self.sync_on,
            sync_folder: self.sync_folder.clone(),
            sync_device: self.sync_device.clone(),
        });
        self.dirty_since = None;
    }

    /// Draws light or dark as the Appearance preference says, following
    /// macOS on System. A switch is saved, so open editor tabs follow it.
    fn apply_appearance(&mut self, ctx: &egui::Context) {
        let preference = match self.appearance {
            Appearance::System => egui::ThemePreference::System,
            Appearance::Dark => egui::ThemePreference::Dark,
            Appearance::Light => egui::ThemePreference::Light,
        };
        if ctx.options(|o| o.theme_preference) != preference {
            ctx.set_theme(preference);
            // The title bar's buttons and native menus follow the window's
            // own appearance.
            ctx.send_viewport_cmd(ViewportCommand::SetTheme(match self.appearance {
                Appearance::System => egui::SystemTheme::SystemDefault,
                Appearance::Dark => egui::SystemTheme::Dark,
                Appearance::Light => egui::SystemTheme::Light,
            }));
        }
        if theme::set_light(ctx.theme() == egui::Theme::Light) {
            self.mark_dirty();
            ctx.request_repaint();
        }
    }

    fn toast(&mut self, message: String) {
        self.toast = Some((message, Instant::now()));
    }

    // ---- input -----------------------------------------------------------

    /// App shortcuts. Returns true if the key was ours.
    fn shortcut(&mut self, ctx: &egui::Context, key: Key, m: Modifiers) -> bool {
        let cmd = m.mac_cmd || (m.command && !cfg!(target_os = "macos"));
        if m.ctrl && key == Key::Tab {
            let delta = if m.shift { -1 } else { 1 };
            if m.alt { self.cycle_folder(delta) } else { self.open_switcher(m.shift) }
            return true;
        }
        if cmd && m.ctrl && key == Key::F {
            let full = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(!full));
            return true;
        }
        if !cmd {
            return false;
        }
        match key {
            // The editor has its own ⌘L (changed files only, or all).
            Key::L if self.active_tab().is_some_and(|t| t.editor_running) => return false,
            Key::L => self.toggle_launchpad(ctx),
            // The editor's ⌘J is the next change.
            Key::J if self.active_tab().is_some_and(|t| t.editor_running) => return false,
            Key::J => self.ask_todo(None),
            Key::Backslash => self.toggle_desk(),
            Key::T if m.shift => self.new_shell_at_start(),
            Key::T => self.new_shell(),
            Key::E if m.shift => self.ask_worktree(None),
            Key::E => self.new_claude(),
            Key::R => self.resume_claude(None),
            Key::O => self.new_editor(),
            Key::D => self.ask_fork(),
            Key::N => self.ask_folder(),
            Key::P => self.toggle_prompts(),
            Key::B => self.toggle_overview(),
            Key::Comma => self.toggle_prefs(),
            Key::Slash | Key::Questionmark => self.toggle_help(),
            // The editor asks about unsaved changes, then quits, which
            // closes the tab.
            Key::W if self.active_tab().is_some_and(|t| t.editor_running) => {
                self.write_to_active(input::encode_super(Key::Q, Modifiers::NONE).unwrap_or_default());
            }
            Key::W => {
                if let Some(id) = self.active {
                    self.close(id);
                }
            }
            Key::Q => {
                ctx.send_viewport_cmd(ViewportCommand::Close);
                ctx.request_repaint();
            }
            Key::K => {
                if let Some(tab) = self.active_tab() {
                    tab.session.term.lock().grid_mut().clear_history();
                    tab.session.write(&b"\x0c"[..]);
                }
            }
            Key::CloseBracket | Key::CloseCurlyBracket if m.shift => self.cycle_tab_in_folder(1),
            Key::OpenBracket | Key::OpenCurlyBracket if m.shift => self.cycle_tab_in_folder(-1),
            Key::ArrowDown if m.alt => self.cycle_tab_in_folder(1),
            Key::ArrowUp if m.alt => self.cycle_tab_in_folder(-1),
            Key::Equals | Key::Plus => self.zoom(ctx, Some(true)),
            Key::Minus => self.zoom(ctx, Some(false)),
            Key::Num0 => self.zoom(ctx, None),
            _ => {
                let n = match key {
                    Key::Num1 => 1, Key::Num2 => 2, Key::Num3 => 3, Key::Num4 => 4, Key::Num5 => 5,
                    Key::Num6 => 6, Key::Num7 => 7, Key::Num8 => 8, Key::Num9 => 9,
                    _ => return false,
                };
                let folders = self.folders();
                // ⌘9 is always the last folder, as in browsers.
                let idx = if n == 9 { folders.len().saturating_sub(1) } else { n - 1 };
                if let Some((folder, _)) = folders.get(idx) {
                    let folder = folder.clone();
                    self.activate_folder(&folder);
                }
            }
        }
        true
    }

    /// ⌘= / ⌘- / ⌘0: bigger, smaller, or back to normal, for the pane under
    /// the pointer. Each pane keeps its own size.
    fn zoom(&mut self, ctx: &egui::Context, bigger: Option<bool>) {
        let pointer = ctx.input(|i| i.pointer.hover_pos());
        let over = |rect: Option<Rect>| pointer.is_some_and(|p| rect.is_some_and(|r| r.contains(p)));
        let step = |zoom: f32| match bigger {
            Some(true) => ((zoom * 1.1 * 20.0).round() / 20.0).clamp(ZOOM_MIN, ZOOM_MAX),
            Some(false) => ((zoom / 1.1 * 20.0).round() / 20.0).clamp(ZOOM_MIN, ZOOM_MAX),
            None => 1.0,
        };
        if over(Some(self.sidebar_rect)) {
            self.sidebar_zoom = step(self.sidebar_zoom);
            self.toast(format!("Sidebar {:.0}%", self.sidebar_zoom * 100.0));
        } else if over(self.prompts_rect) {
            self.prompts_zoom = step(self.prompts_zoom);
            self.toast(format!("Prompts panel {:.0}%", self.prompts_zoom * 100.0));
        } else {
            let size = match bigger {
                Some(true) => self.font_size + 1.0,
                Some(false) => self.font_size - 1.0,
                None => DEFAULT_FONT_SIZE,
            };
            self.font_size = size.clamp(8.0, 32.0);
            self.metrics = None;
        }
        self.mark_dirty();
    }

    fn write_to_active(&mut self, bytes: Vec<u8>) {
        if let Some(tab) = self.active_tab_mut() {
            tab.typed = true;
            {
                let mut term = tab.session.term.lock();
                term.selection = None;
                term.scroll_display(Scroll::Bottom);
            }
            tab.session.write(bytes);
        }
    }

    fn handle_keyboard(&mut self, ctx: &egui::Context, events: &[Event]) {
        if self.intro.is_some() {
            self.intro_keys(ctx, events);
            return;
        }
        if self.dialog.is_some() {
            self.dialog_keys(ctx, events);
            return;
        }
        // Typing takes over from a jump still scrolling.
        if events.iter().any(|e| matches!(e, Event::Key { pressed: true, .. } | Event::Text(_) | Event::Paste(_))) {
            self.seek = None;
        }
        let mode = self.active_tab().map(|t| *t.session.term.lock().mode()).unwrap_or(TermMode::empty());
        // Option+key is sent as Meta, so drop the composed character macOS
        // also reports for it.
        let mut skip_text = false;
        for event in events {
            match event {
                Event::Key { key, pressed: true, modifiers, .. } => {
                    if self.shortcut(ctx, *key, *modifiers) {
                        skip_text = true;
                        continue;
                    }
                    // ⌘ keys we don't use go to the editor, which knows them.
                    if modifiers.mac_cmd && self.active_tab().is_some_and(|t| t.editor_running) {
                        if let Some(bytes) = input::encode_super(*key, *modifiers) {
                            self.write_to_active(bytes);
                        }
                        skip_text = true;
                        continue;
                    }
                    // A bare Esc followed quickly by another key reads as
                    // ⌥+key to the editor. Sent as a CSI-u key it can't be.
                    if *key == Key::Escape && modifiers.is_none() && self.active_tab().is_some_and(|t| t.editor_running) {
                        self.write_to_active(input::EDITOR_ESCAPE.to_vec());
                        continue;
                    }
                    if let Some(bytes) = input::encode_key(*key, *modifiers, mode) {
                        self.write_to_active(bytes);
                        if modifiers.alt || modifiers.ctrl {
                            skip_text = true;
                        }
                    }
                }
                Event::Text(text) if !skip_text => self.write_to_active(text.clone().into_bytes()),
                Event::Ime(egui::ImeEvent::Commit(text)) => self.write_to_active(text.clone().into_bytes()),
                Event::Paste(text) => self.write_to_active(input::encode_paste(text, mode)),
                Event::Copy | Event::Cut => {
                    if let Some(text) = self.active_tab().and_then(|t| t.session.term.lock().selection_to_string()) {
                        ctx.copy_text(text);
                    } else if self.active_tab().is_some_and(|t| t.editor_running) {
                        // No terminal selection: the editor copies its own.
                        let key = if matches!(event, Event::Cut) { Key::X } else { Key::C };
                        self.write_to_active(input::encode_super(key, Modifiers::NONE).unwrap_or_default());
                    }
                }
                Event::WindowFocused(focused) => self.window_focus(*focused),
                _ => {}
            }
        }
    }

    fn window_focus(&mut self, focused: bool) {
        if focused && !self.window_focused {
            self.updater.nudge();
            self.linear.nudge();
        }
        self.window_focused = focused;
        self.send_focus(self.active, focused);
        if focused && let Some(tab) = self.active_tab_mut() {
            tab.unseen = false;
        }
    }

    /// Caps Lock is Esc while Huckit has the keyboard with an editor tab
    /// showing. Focus is the window's own report, which a window opened in
    /// the background never makes.
    fn update_caps_esc(&mut self, ctx: &egui::Context) {
        let focused = ctx.input(|i| i.viewport().focused) == Some(true);
        let editor = self.active.and_then(|id| self.tab(id)).is_some_and(|t| t.editor_running);
        self.caps_esc.set(self.caps_esc_pref && focused && editor);
    }

    /// While a dialog is open its text field takes the typing, and nothing
    /// reaches the shell. ⌘Q still quits.
    fn dialog_keys(&mut self, ctx: &egui::Context, events: &[Event]) {
        for event in events {
            match event {
                Event::Key { key: Key::Q, pressed: true, modifiers, .. } if modifiers.mac_cmd => {
                    self.shortcut(ctx, Key::Q, *modifiers);
                }
                // ⌘/ and ⌘, close Help and Preferences, or swap one for the other.
                Event::Key { key: key @ (Key::Slash | Key::Questionmark | Key::Comma), pressed: true, modifiers, .. }
                    if modifiers.mac_cmd && matches!(self.dialog, Some(Dialog::Help(_) | Dialog::Prefs)) =>
                {
                    self.shortcut(ctx, *key, *modifiers);
                }
                // ⌘L puts the launchpad away.
                Event::Key { key: Key::L, pressed: true, modifiers, .. }
                    if modifiers.mac_cmd && matches!(self.dialog, Some(Dialog::Launchpad(_))) =>
                {
                    self.toggle_launchpad(ctx);
                }
                // ⌘B closes the overview.
                Event::Key { key: Key::B, pressed: true, modifiers, .. }
                    if modifiers.mac_cmd && matches!(self.dialog, Some(Dialog::Overview(_))) =>
                {
                    self.toggle_overview();
                }
                Event::WindowFocused(focused) => self.window_focus(*focused),
                _ => {}
            }
        }
    }

    // ---- intro -----------------------------------------------------------

    /// While the intro is up, its keys move through it, and ⌘ shortcuts still
    /// work. Everything else is dropped rather than typed into the shell.
    fn intro_keys(&mut self, ctx: &egui::Context, events: &[Event]) {
        for event in events {
            let Event::Key { key, pressed: true, modifiers, .. } = event else { continue };
            if modifiers.mac_cmd {
                self.shortcut(ctx, *key, *modifiers);
            } else if let Some(step) = self.intro
                && let Some(choice) = intro::key_choice(*key, step)
            {
                self.intro_choice(choice);
            }
        }
    }

    fn intro_choice(&mut self, choice: Choice) {
        let Some(step) = self.intro else { return };
        match choice {
            Choice::Next if step + 1 < intro::STEPS => self.intro = Some(step + 1),
            Choice::Back => self.intro = Some(step.saturating_sub(1)),
            Choice::Pick(keymap) => self.intro_pick = keymap,
            Choice::Next | Choice::Close => {
                self.intro = None;
                self.intro_seen = true;
                // Skipping keeps the pick, which starts as Standard.
                self.set_keymap(self.intro_pick);
            }
        }
    }

    // ---- drawing ---------------------------------------------------------

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        let now = ui.input(|i| i.time);
        // Room for the traffic-light buttons in the transparent title bar.
        ui.add_space(HEADER_HEIGHT + 4.0);
        let mut clicked: Option<u64> = None;
        let mut folder_clicked: Option<PathBuf> = None;
        let mut resume_in: Option<PathBuf> = None;
        let mut worktree_in: Option<PathBuf> = None;
        let mut diff_open: Option<PathBuf> = None;
        let mut wt_open: Option<u64> = None;
        let mut wt_launch: Option<(PathBuf, Launch)> = None;
        let mut wt_remove: Option<(PathBuf, Worktree)> = None;
        let mut idle_toggle: Option<PathBuf> = None;
        let mut close: Option<u64> = None;
        let mut fork: Option<u64> = None;
        let mut rename: Option<u64> = None;
        let mut toggle: Option<u64> = None;
        let mut show_all: Option<u64> = None;
        let mut jump: Option<(u64, usize)> = None;
        let mut copy: Option<String> = None;
        let mut todo_act: Option<TodoAct> = None;
        let linear_on = self.linear.connected().is_some();
        let active_group = self.active_tab().map(|t| t.group.clone());
        // Folders with only to-dos come after these, with no ⌘ number.
        let numbered = self.folders().len().min(9);
        let width = ui.available_width();
        // Everything below scales with the sidebar's own zoom (⌘= over it).
        let z = self.sidebar_zoom;
        // Whole eighths of a point, so rows stay on egui's layout grid.
        let s = |v: f32| (v * z * 8.0).round() / 8.0;

        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for (n, (folder, ids)) in self.sidebar_folders().into_iter().enumerate() {
                let is_active_folder = active_group.as_ref() == Some(&folder);
                let collapsed = self.collapsed_folders.contains(&folder);
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, s(24.0)), Sense::click());
                let painter = ui.painter();
                if resp.hovered() {
                    painter.rect_filled(rect, 4.0, theme::sidebar_hover());
                }
                let name_color = if is_active_folder { theme::text() } else { theme::muted() };
                let is_repo = folder.join(".git").is_dir();
                // Uncommitted changes in the repo's own checkout: +added −removed,
                // just left of the ⌘N shortcut. Clicking it shows them.
                let shortcut_room = if n < numbered { s(40.0) } else { 10.0 };
                let stat = self.diff_stats.get(&folder).copied().filter(|_| is_repo);
                let badge = stat.map(|stat| {
                    let font = FontId::proportional(s(11.0));
                    let added = painter.layout_no_wrap(format!("+{}", short_count(stat.added)), font.clone(), theme::done());
                    let removed = painter.layout_no_wrap(format!("−{}", short_count(stat.removed)), font, theme::removed());
                    let gap = s(4.0);
                    let pad = s(5.0);
                    let w = added.size().x + gap + removed.size().x + 2.0 * pad;
                    let h = added.size().y + s(4.0);
                    let r = Rect::from_min_size(Pos2::new(rect.right() - shortcut_room + s(4.0) - w, rect.center().y - h / 2.0), Vec2::new(w, h));
                    (r, added, removed, gap, pad)
                });
                let badge_rect = badge.as_ref().map(|b| b.0);
                let on_badge = |p: Option<Pos2>| p.zip(badge_rect).is_some_and(|(p, r)| r.contains(p));
                let badge_hovered = resp.hovered() && on_badge(resp.hover_pos());
                if let Some((r, added, removed, gap, pad)) = badge {
                    if badge_hovered {
                        painter.rect_filled(r, 4.0, theme::sidebar_active());
                    }
                    let y = r.center().y - added.size().y / 2.0;
                    let x = r.left() + pad;
                    let removed_x = x + added.size().x + gap;
                    painter.galley(Pos2::new(x, y), added, theme::done());
                    painter.galley(Pos2::new(removed_x, y), removed, theme::removed());
                }
                // Stop short of the badge and the ⌘N shortcut (and the arrow after the name).
                let right_room = match badge_rect {
                    Some(r) => rect.right() - r.left() + s(6.0),
                    None => shortcut_room,
                };
                let mut job = egui::text::LayoutJob::single_section(
                    state::folder_name(&folder),
                    egui::TextFormat::simple(FontId::new(s(13.0), FontFamily::Name(render::BOLD_FAMILY.into())), name_color),
                );
                job.wrap = egui::text::TextWrapping::truncate_at_width(width - 10.0 - right_room - if collapsed { s(16.0) } else { 0.0 });
                let galley = painter.layout_job(job);
                let name_rect = Rect::from_min_size(Pos2::new(rect.left() + 10.0, rect.center().y - galley.size().y / 2.0), galley.size());
                painter.galley(name_rect.min, galley, name_color);
                // Only a closed folder shows the arrow, just after the name. Clicking the row toggles it.
                if collapsed {
                    draw_disclosure(painter, Pos2::new(name_rect.right() + s(9.0), rect.center().y), false, z);
                }
                if n < numbered {
                    painter.text(
                        rect.right_center() - Vec2::new(10.0, 0.0),
                        Align2::RIGHT_CENTER,
                        format!("⌘{}", n + 1),
                        FontId::proportional(s(11.0)),
                        theme::muted(),
                    );
                }
                let resp = match stat.filter(|_| badge_hovered) {
                    Some(stat) => {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        resp.on_hover_text(diff_tooltip(stat))
                    }
                    None => resp.on_hover_text(state::tildify(&folder)),
                };
                if resp.clicked() {
                    if on_badge(resp.interact_pointer_pos()) {
                        diff_open = Some(folder.clone());
                    } else {
                        folder_clicked = Some(folder.clone());
                    }
                }
                resp.context_menu(|ui| {
                    if stat.is_some() && ui.button("Show uncommitted changes").clicked() {
                        diff_open = Some(folder.clone());
                    }
                    if ui.button("Resume a Claude session…  ⌘R").clicked() {
                        resume_in = Some(folder.clone());
                    }
                    if is_repo && ui.button("New worktree with Claude…  ⌘⇧E").clicked() {
                        worktree_in = Some(folder.clone());
                    }
                    ui.separator();
                    if ui.button("Add a to-do…").clicked() {
                        todo_act = Some(TodoAct::AddToFolder(folder.clone()));
                    }
                    if linear_on {
                        match self.linear.state.link_for(&folder) {
                            Some(link) => {
                                ui.label(egui::RichText::new(format!("Syncs with {} in Linear", link.project)).small().color(theme::muted()));
                                if ui.button("Stop syncing with Linear").clicked() {
                                    todo_act = Some(TodoAct::UnlinkFolder(folder.clone()));
                                }
                            }
                            None => {
                                if ui.button("Sync to-dos with a Linear project…").clicked() {
                                    todo_act = Some(TodoAct::LinkFolder(folder.clone()));
                                }
                            }
                        }
                    }
                });

                // A collapsed folder keeps its row but lists no sessions.
                let ids = if collapsed { Vec::new() } else { ids };
                let trees = if collapsed { Vec::new() } else { self.folder_worktrees(&folder) };
                let mut draw_tab = |ui: &mut egui::Ui, id: u64| {
                    let width = ui.available_width();
                    let Some(tab) = self.tab(id) else { return };
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, s(22.0)), Sense::click());
                    let painter = ui.painter();
                    let selected = self.active == Some(id);
                    if selected {
                        painter.rect_filled(rect, 4.0, theme::sidebar_active());
                    } else if resp.hovered() {
                        painter.rect_filled(rect, 4.0, theme::sidebar_hover());
                    }
                    let (icon, icon_color) = status_icon(tab, now);
                    painter.text(
                        rect.left_center() + Vec2::new(s(22.0), 0.0),
                        Align2::CENTER_CENTER,
                        icon,
                        FontId::monospace(s(12.0)),
                        icon_color,
                    );
                    let text_color = if selected { theme::text() } else { theme::soft() };
                    let log = self.prompt_logs.get(&id);
                    // A fork lists only what was asked in it. The parent's
                    // prompts it carries stay in the ⌘P panel. Each keeps its
                    // index in the log, which is what a jump goes by.
                    let forked_at = tab.forked_at.as_deref();
                    let own: Vec<(usize, &prompts::Prompt)> = log
                        .map(|l| l.prompts.iter().enumerate().filter(|(_, p)| !is_inherited(p, forked_at)).collect())
                        .unwrap_or_default();
                    let prompts = log.filter(|_| !own.is_empty());
                    // Leave room on the right for the unseen dot, the prompt
                    // count, and what Claude is busy with.
                    let mut right = 8.0 + if tab.unseen { s(14.0) } else { 0.0 } + if prompts.is_some() && !tab.expanded { s(20.0) } else { 0.0 };
                    if let Some(tag) = tab.activity_tag() {
                        let galley = painter.layout_no_wrap(tag, FontId::proportional(s(10.5)), theme::muted());
                        // Never more than a third of the row, so the name still shows.
                        if galley.size().x < (width - s(34.0)) / 3.0 {
                            let pos = Pos2::new(rect.right() - right - galley.size().x, rect.center().y - galley.size().y / 2.0);
                            painter.galley(pos, galley.clone(), theme::muted());
                            right += galley.size().x + s(8.0);
                        }
                    }
                    let mut job = egui::text::LayoutJob::single_section(
                        tab.label(),
                        egui::TextFormat::simple(FontId::proportional(s(12.5)), text_color),
                    );
                    job.wrap = egui::text::TextWrapping::truncate_at_width(width - s(34.0) - right);
                    let galley = painter.layout_job(job);
                    painter.galley(Pos2::new(rect.left() + s(34.0), rect.center().y - galley.size().y / 2.0), galley, text_color);
                    if tab.unseen {
                        painter.circle_filled(rect.right_center() - Vec2::new(s(12.0), 0.0), s(3.5), unseen_color(tab));
                    }
                    if prompts.is_some() {
                        draw_disclosure(painter, rect.left_center() + Vec2::new(s(9.0), 0.0), tab.expanded, z);
                        if !tab.expanded {
                            painter.text(
                                rect.right_center() - Vec2::new(if tab.unseen { s(24.0) } else { s(10.0) }, 0.0),
                                Align2::RIGHT_CENTER,
                                own.len().to_string(),
                                FontId::proportional(s(10.5)),
                                theme::muted(),
                            );
                        }
                    }

                    let resp = resp.on_hover_text(tab_tooltip(tab));
                    if resp.clicked() {
                        let on_arrow = resp.interact_pointer_pos().is_some_and(|p| p.x < rect.left() + s(16.0));
                        if on_arrow && prompts.is_some() {
                            toggle = Some(id);
                        } else {
                            clicked = Some(id);
                        }
                    }
                    // Its to-dos, whether or not its prompts are listed.
                    if let Some(session) = tab.claude_session.as_deref() {
                        for t in self.todos.for_session(session) {
                            let (lin, badge) = self.todo_linear(t);
                            let (resp, checked) = draw_todo(ui, s(42.0), t, TodoPlace::Tab, badge, z);
                            if checked {
                                todo_act = Some(TodoAct::Done(t.id.clone(), true));
                            } else if resp.clicked() {
                                todo_act = Some(TodoAct::Edit(t.id.clone()));
                            }
                            todo_menu(&resp, t, TodoPlace::Tab, lin, &mut todo_act);
                        }
                    }
                    // The open session shows what it runs on, unless its list is folded away.
                    let model = log.and_then(|l| l.model.as_deref()).filter(|_| selected && tab.expanded && tab.claude_live());
                    if let Some(model) = model {
                        let (r, resp) = ui.allocate_exact_size(Vec2::new(width, s(20.0)), Sense::hover());
                        let painter = ui.painter();
                        if prompts.is_some() {
                            let x = r.left() + s(22.0);
                            painter.line_segment([Pos2::new(x, r.top()), Pos2::new(x, r.bottom())], Stroke::new(1.0, theme::sidebar_active()));
                        }
                        let effort = log.and_then(|l| l.effort.as_deref());
                        let mut x = r.left() + s(34.0);
                        x = draw_badge(painter, Pos2::new(x, r.center().y), &prompts::model_label(model), theme::claude(), z).right() + s(5.0);
                        if let Some(effort) = effort {
                            // In a narrow sidebar, just the level.
                            let long = format!("{effort} effort");
                            let fits = painter.layout_no_wrap(long.clone(), FontId::proportional(s(10.5)), Color32::WHITE).size().x + s(12.0) <= r.right() - x;
                            draw_badge(painter, Pos2::new(x, r.center().y), if fits { &long } else { effort }, effort_color(effort), z);
                        }
                        resp.on_hover_text(match effort {
                            Some(effort) => format!("{model}, {effort} effort\nfrom Claude's latest reply"),
                            None => format!("{model}\nfrom Claude's latest reply"),
                        });
                    }
                    if prompts.is_some() && tab.expanded {
                        let total = own.len();
                        let from = if tab.all_prompts { 0 } else { total.saturating_sub(TREE_LATEST) };
                        if from > 0 {
                            let (r, resp) = ui.allocate_exact_size(Vec2::new(width, s(18.0)), Sense::click());
                            let color = if resp.hovered() { theme::text() } else { theme::muted() };
                            ui.painter().text(
                                r.left_center() + Vec2::new(s(34.0), 0.0),
                                Align2::LEFT_CENTER,
                                format!("⋯ {from} earlier"),
                                FontId::proportional(s(11.0)),
                                color,
                            );
                            if resp.clicked() {
                                show_all = Some(id);
                            }
                        }
                        for (k, &(i, prompt)) in own.iter().enumerate().skip(from) {
                            let (r, resp) = ui.allocate_exact_size(Vec2::new(width, s(19.0)), Sense::click());
                            let painter = ui.painter();
                            if resp.hovered() {
                                painter.rect_filled(r, 4.0, theme::sidebar_hover());
                            }
                            // Tree guide under the status icon.
                            let x = r.left() + s(22.0);
                            let last = k + 1 == total;
                            let bottom = if last { r.center().y } else { r.bottom() };
                            painter.line_segment([Pos2::new(x, r.top()), Pos2::new(x, bottom)], Stroke::new(1.0, theme::sidebar_active()));
                            painter.line_segment([Pos2::new(x, r.center().y), Pos2::new(x + s(6.0), r.center().y)], Stroke::new(1.0, theme::sidebar_active()));
                            let color = if resp.hovered() { theme::text() } else { theme::soft() };
                            let first_line = prompt.text.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
                            let mut job = egui::text::LayoutJob::single_section(
                                first_line.split_whitespace().collect::<Vec<_>>().join(" "),
                                egui::TextFormat::simple(FontId::proportional(s(11.5)), color),
                            );
                            job.wrap = egui::text::TextWrapping::truncate_at_width(width - s(34.0) - 8.0);
                            let galley = painter.layout_job(job);
                            let pos = Pos2::new(r.left() + s(34.0), r.center().y - galley.size().y / 2.0);
                            painter.galley(pos, galley, color);

                            let when = prompt.timestamp.as_deref().and_then(prompts::format_time).unwrap_or_default();
                            let resp = resp.on_hover_text(format!("{}\n\n{when}  ·  click to jump there", truncate(&prompt.text, 400)));
                            if resp.clicked() {
                                jump = Some((id, i));
                            }
                            resp.context_menu(|ui| {
                                if ui.button("Copy prompt").clicked() {
                                    copy = Some(prompt.text.clone());
                                }
                            });
                        }
                        ui.add_space(s(2.0));
                    }
                    let is_claude = tab.is_claude();
                    resp.context_menu(|ui| {
                        if is_claude && ui.button("Fork session…  ⌘D").clicked() {
                            fork = Some(id);
                        }
                        if ui.button("Rename…").clicked() {
                            rename = Some(id);
                        }
                        if ui.button("Add a to-do…  ⌘J").clicked() {
                            todo_act = Some(TodoAct::Add(id));
                        }
                        if ui.button("Close  ⌘W").clicked() {
                            close = Some(id);
                        }
                    });
                };
                // The repo's own tabs, then each worktree with its tabs under it.
                for &id in ids.iter().filter(|id| self.tab(**id).is_some_and(|t| t.worktree.is_none())) {
                    draw_tab(ui, id);
                }
                // Worktrees with a tab open in them are listed. The rest fold
                // into one row (`None` here) that lists them when clicked.
                let (open, idle): (Vec<&Worktree>, Vec<&Worktree>) =
                    trees.iter().partition(|wt| ids.iter().any(|id| self.tab(*id).is_some_and(|t| t.worktree.as_ref() == Some(&wt.path))));
                let show_idle = self.idle_worktrees_shown.contains(&folder);
                let mut rows: Vec<Option<&Worktree>> = open.into_iter().map(Some).collect();
                if !idle.is_empty() {
                    rows.push(None);
                    if show_idle {
                        rows.extend(idle.iter().copied().map(Some));
                    }
                }
                for row in rows {
                    let Some(wt) = row else {
                        let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, s(20.0)), Sense::click());
                        let painter = ui.painter();
                        if resp.hovered() {
                            painter.rect_filled(rect, 4.0, theme::sidebar_hover());
                        }
                        draw_disclosure(painter, rect.left_center() + Vec2::new(s(22.0), 0.0), show_idle, z);
                        let n = idle.len();
                        let color = if resp.hovered() { theme::text() } else { theme::muted() };
                        let mut job = egui::text::LayoutJob::single_section(
                            format!("{n} {} with no tabs", if n == 1 { "worktree" } else { "worktrees" }),
                            egui::TextFormat::simple(FontId::proportional(s(11.5)), color),
                        );
                        job.wrap = egui::text::TextWrapping::truncate_at_width(width - s(34.0) - 8.0);
                        let galley = painter.layout_job(job);
                        painter.galley(Pos2::new(rect.left() + s(34.0), rect.center().y - galley.size().y / 2.0), galley, color);
                        let resp = resp.on_hover_text(if show_idle { "Click to fold these away" } else { "Click to list them" });
                        if resp.clicked() {
                            idle_toggle = Some(folder.clone());
                        }
                        continue;
                    };
                    let in_wt: Vec<u64> = ids.iter().copied().filter(|id| self.tab(*id).is_some_and(|t| t.worktree.as_ref() == Some(&wt.path))).collect();
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, s(20.0)), Sense::click());
                    let painter = ui.painter();
                    if resp.hovered() {
                        painter.rect_filled(rect, 4.0, theme::sidebar_hover());
                    }
                    let here = in_wt.iter().any(|id| self.active == Some(*id));
                    let color = if here {
                        theme::text()
                    } else if in_wt.is_empty() {
                        theme::muted()
                    } else {
                        theme::soft()
                    };
                    draw_branch_icon(painter, rect.left_center() + Vec2::new(s(22.0), 0.0), z, color);
                    let name = wt.name();
                    // Claude's worktrees are on `worktree-<name>`, which says nothing new.
                    let branch = match wt.branch.as_deref() {
                        None => Some("detached".to_string()),
                        Some(b) if b == name || *b == format!("worktree-{name}") => None,
                        Some(b) => Some(b.to_string()),
                    };
                    let mut job = egui::text::LayoutJob::default();
                    job.append(&name, 0.0, egui::TextFormat::simple(FontId::proportional(s(12.0)), color));
                    if let Some(branch) = &branch {
                        job.append(branch, s(6.0), egui::TextFormat::simple(FontId::proportional(s(10.5)), theme::muted()));
                    }
                    job.wrap = egui::text::TextWrapping::truncate_at_width(width - s(34.0) - 8.0);
                    let galley = painter.layout_job(job);
                    painter.galley(Pos2::new(rect.left() + s(34.0), rect.center().y - galley.size().y / 2.0), galley, color);

                    let mut tip = vec![format!("Worktree at {}", state::tildify(&wt.path))];
                    tip.push(match &wt.branch {
                        Some(b) => format!("on branch {b}"),
                        None => "HEAD detached".into(),
                    });
                    if let worktree::Lock::Other(reason) = wt.lock() {
                        tip.push(if reason.is_empty() { "locked".into() } else { format!("locked: {reason}") });
                    }
                    tip.push("Click to see what changed in it since its base branch, in the editor.".into());
                    tip.push("Right-click to open a tab here, or to remove the worktree.".into());
                    let resp = resp.on_hover_text(tip.join("\n"));
                    // The editor already showing its changes, if there is one.
                    let review = in_wt.iter().copied().find(|id| self.tab(*id).is_some_and(|t| t.review.is_some() && t.editor_running));
                    let show_changes = || (wt.path.clone(), Launch::Editor { review: Some(Review::Branch) });
                    if resp.clicked() {
                        match review {
                            Some(id) => wt_open = Some(id),
                            None => wt_launch = Some(show_changes()),
                        }
                    }
                    resp.context_menu(|ui| {
                        if ui.button("Show changes in the editor").clicked() {
                            match review {
                                Some(id) => wt_open = Some(id),
                                None => wt_launch = Some(show_changes()),
                            }
                        }
                        if ui.button("New shell here").clicked() {
                            wt_launch = Some((wt.path.clone(), Launch::Shell));
                        }
                        if ui.button("New Claude session here").clicked() {
                            wt_launch = Some((wt.path.clone(), Launch::Claude(ClaudeLaunch::New)));
                        }
                        if ui.button("Resume a Claude session here…").clicked() {
                            wt_launch = Some((wt.path.clone(), Launch::Claude(ClaudeLaunch::Pick)));
                        }
                        ui.separator();
                        if ui.button("Remove worktree…").clicked() {
                            wt_remove = Some((folder.clone(), wt.clone()));
                        }
                    });
                    if !in_wt.is_empty() {
                        ui.scope(|ui| {
                            ui.spacing_mut().indent = s(12.0);
                            ui.visuals_mut().indent_has_left_vline = false;
                            ui.indent(&wt.path, |ui| {
                                for id in in_wt {
                                    draw_tab(ui, id);
                                }
                            });
                        });
                    }
                }
                if !collapsed {
                    // The folder's own to-dos, and those whose tab closed.
                    let open_session = |s: &str| self.session_open(s);
                    for t in self.todos.in_folder(&folder, open_session) {
                        let place = if t.session.is_some() { TodoPlace::Closed } else { TodoPlace::Folder };
                        let (lin, badge) = self.todo_linear(t);
                        let (resp, checked) = draw_todo(ui, s(22.0), t, place, badge, z);
                        if checked {
                            todo_act = Some(TodoAct::Done(t.id.clone(), true));
                        } else if resp.clicked() {
                            todo_act = Some(if place == TodoPlace::Closed { TodoAct::Resume(t.id.clone()) } else { TodoAct::Edit(t.id.clone()) });
                        }
                        todo_menu(&resp, t, place, lin, &mut todo_act);
                    }
                    // Checked off: folded into one row that lists them.
                    let done = self.todos.done_in(&folder);
                    if !done.is_empty() {
                        let shown = self.done_shown.contains(&folder);
                        let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, s(20.0)), Sense::click());
                        let painter = ui.painter();
                        if resp.hovered() {
                            painter.rect_filled(rect, 4.0, theme::sidebar_hover());
                        }
                        draw_disclosure(painter, rect.left_center() + Vec2::new(s(22.0), 0.0), shown, z);
                        let color = if resp.hovered() { theme::text() } else { theme::muted() };
                        painter.text(
                            rect.left_center() + Vec2::new(s(34.0), 0.0),
                            Align2::LEFT_CENTER,
                            format!("{} done", done.len()),
                            FontId::proportional(s(11.5)),
                            color,
                        );
                        let resp = resp.on_hover_text(if shown { "Click to fold these away" } else { "Click to list the to-dos you checked off" });
                        if resp.clicked() {
                            todo_act = Some(TodoAct::ToggleDone(folder.clone()));
                        }
                        resp.context_menu(|ui| {
                            if ui.button("Clear done to-dos").clicked() {
                                todo_act = Some(TodoAct::ClearDone(folder.clone()));
                            }
                        });
                        if shown {
                            for t in done {
                                let (lin, badge) = self.todo_linear(t);
                                let (resp, checked) = draw_todo(ui, s(22.0), t, TodoPlace::Done, badge, z);
                                if checked {
                                    todo_act = Some(TodoAct::Done(t.id.clone(), false));
                                }
                                todo_menu(&resp, t, TodoPlace::Done, lin, &mut todo_act);
                            }
                        }
                    }
                }
                ui.add_space(s(8.0));
            }
        });

        if let Some(folder) = folder_clicked {
            if self.collapsed_folders.iter().any(|f| *f == folder) {
                self.expand_folder(&folder);
                self.activate_folder(&folder);
            } else {
                self.collapse_folder(&folder);
            }
        }
        if let Some(folder) = resume_in {
            self.resume_claude(Some(folder));
        }
        if let Some(repo) = worktree_in {
            self.ask_worktree(Some(repo));
        }
        if let Some(repo) = diff_open {
            self.show_uncommitted(repo);
        }
        if let Some(folder) = idle_toggle {
            if let Some(i) = self.idle_worktrees_shown.iter().position(|f| *f == folder) {
                self.idle_worktrees_shown.remove(i);
            } else {
                self.idle_worktrees_shown.push(folder);
            }
        }
        if let Some(id) = wt_open {
            self.activate(id);
        }
        if let Some((dir, launch)) = wt_launch {
            self.spawn(dir, launch);
        }
        if let Some((repo, wt)) = wt_remove {
            self.ask_remove_worktree(repo, wt);
        }
        if let Some(tab) = toggle.and_then(|id| self.tab_mut(id)) {
            tab.expanded = !tab.expanded;
            tab.all_prompts = false;
            self.mark_dirty();
        }
        if let Some(tab) = show_all.and_then(|id| self.tab_mut(id)) {
            tab.all_prompts = true;
        }
        if let Some((id, index)) = jump {
            self.jump_to_prompt(id, index);
        }
        if let Some(text) = copy {
            ui.ctx().copy_text(text);
            self.toast("Copied prompt".into());
        }
        if let Some(act) = todo_act {
            self.todo_act(act);
        }
        if let Some(id) = clicked {
            self.activate(id);
        }
        if let Some(id) = fork {
            self.activate(id);
            self.ask_fork();
        }
        if let Some(id) = rename {
            self.ask_rename(id);
        }
        if let Some(id) = close {
            self.close(id);
        }
    }

    fn footer(&mut self, ui: &mut egui::Ui) {
        self.update_notice(ui);
        let version = ui
            .add(
                egui::Label::new(egui::RichText::new(intro::version_label()).small().color(theme::muted()))
                    .sense(Sense::click()),
            )
            .on_hover_text("An early build, so expect rough edges.\nBug reports: github.com/wayjake/huckit/issues\nRight-click for updates.");
        let mut whats_new = false;
        version.context_menu(|ui| {
            if ui.button("What's new").clicked() {
                whats_new = true;
            }
            if ui.button("Check for updates now").clicked() {
                self.updater.dismissed = None;
                self.updater.check_now();
            }
            if ui.checkbox(&mut self.check_updates, "Update automatically").changed() {
                self.mark_dirty();
            }
        });
        if whats_new {
            self.show_whats_new();
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let shell = ui.small_button("+ shell").on_hover_text(format!(
                "New shell here  ⌘T\n⇧-click: in {}  ⌘⇧T",
                state::tildify(&start_folder_or_home(self.start_folder.as_deref()))
            ));
            if shell.clicked() {
                if ui.input(|i| i.modifiers.shift) { self.new_shell_at_start() } else { self.new_shell() }
            }
            if ui.small_button("+ claude").on_hover_text("New Claude session here  ⌘E").clicked() {
                self.new_claude();
            }
            if ui.small_button("+ edit").on_hover_text("Edit files in this folder  ⌘O").clicked() {
                self.new_editor();
            }
            if ui.small_button("+ folder…").on_hover_text("New tab in a folder you pick  ⌘N").clicked() {
                self.ask_folder();
            }
            let can_fork = self.active_tab().is_some_and(Tab::is_claude);
            if ui
                .add_enabled(can_fork, egui::Button::new("fork").small())
                .on_hover_text("Fork this Claude session into a new tab  ⌘D")
                .clicked()
            {
                self.ask_fork();
            }
            if ui
                .add(egui::Button::new("prompts").small().selected(self.show_prompts))
                .on_hover_text("What you asked this Claude session  ⌘P")
                .clicked()
            {
                self.toggle_prompts();
            }
            if ui.small_button("intro").on_hover_text("Show the first-run intro again").clicked() {
                self.show_intro();
            }
        });
    }

    /// Add our hooks to Claude's own settings, or take them out.
    fn set_user_hooks(&mut self, on: bool) {
        let backup = state::data_dir().join("claude-settings-backup.json");
        let shown = claude::user_settings_path().map(|p| state::tildify(&p)).unwrap_or_default();
        match claude::set_user_hooks(on, &backup) {
            Ok(()) => {
                self.user_hooks = on;
                if !on {
                    self.user_hooks_declined = true;
                }
                self.mark_dirty();
                self.toast(if on {
                    format!("Added status hooks to {shown}. A Claude you start from now on shows its status.")
                } else {
                    format!("Took Huckit's hooks out of {shown}.")
                });
            }
            Err(e) => self.toast(format!("Couldn't change Claude's settings: {e}")),
        }
    }

    /// A Claude is running in a tab without ever reporting its status: one
    /// typed at the prompt, which our `--settings` never reached.
    fn unreported_claude(&self) -> Option<&Tab> {
        self.tabs.iter().find(|t| t.claude_running && t.status.is_none())
    }

    /// The fleet panel, docked above the footer: every Claude session that
    /// needs you (longest wait first) or is running (longest first), with how
    /// long. The header keeps the counts while the panel is folded.
    fn fleet(&mut self, ui: &mut egui::Ui) {
        const MAX_ROWS: usize = 8;
        let z = self.sidebar_zoom;
        let s = |v: f32| (v * z * 8.0).round() / 8.0;
        let board = self.overview_board();
        let waiting = overview::needs_you(&board.items);
        let running = overview::running(&board.items);
        let wall = SystemTime::now();
        let elapsed = |t: Option<SystemTime>| t.map(|t| overview::short_age(wall.duration_since(t).unwrap_or_default()));
        let width = ui.available_width();
        let painter = ui.painter().clone();
        let mut open: Option<u64> = None;
        let mut fold = false;
        let mut more = false;

        // A rule between the folder tree and the panel.
        let top = ui.cursor().top();
        painter.hline(ui.max_rect().x_range(), top, Stroke::new(1.0, theme::sidebar_active()));
        ui.add_space(s(4.0));

        // A Claude typed at the prompt can't report until our hooks are in
        // Claude's own settings. Offer to put them there, once.
        let mut hooks_answer: Option<bool> = None;
        if !self.user_hooks && !self.user_hooks_declined && self.unreported_claude().is_some() {
            egui::Frame::new().fill(theme::sidebar_active()).corner_radius(6.0).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    egui::RichText::new("A Claude you start by typing claude can't show its status here.")
                        .size(s(11.5))
                        .color(theme::text()),
                );
                ui.add_space(s(4.0));
                ui.horizontal_wrapped(|ui| {
                    let add = ui.add(egui::Button::new(egui::RichText::new("Add status hooks").size(s(11.0)).color(theme::INK)).fill(theme::LIME));
                    let tip = format!(
                        "Adds Huckit's hooks to {}, after a backup. They do nothing outside Huckit. \
                         A Claude you start after this shows its status; restart one that's open now.",
                        claude::user_settings_path().map(|p| state::tildify(&p)).unwrap_or_default()
                    );
                    if add.on_hover_text(tip).clicked() {
                        hooks_answer = Some(true);
                    }
                    if ui.add(egui::Button::new(egui::RichText::new("Not now").size(s(11.0)))).on_hover_text("Preferences (⌘,) can add them later.").clicked() {
                        hooks_answer = Some(false);
                    }
                });
            });
            ui.add_space(s(4.0));
        }

        // Header: fold arrow, then the counts, lime while anything needs you.
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, s(20.0)), Sense::click());
        if resp.hovered() {
            painter.rect_filled(rect, 4.0, theme::sidebar_hover());
        }
        draw_disclosure(&painter, rect.left_center() + Vec2::new(s(9.0), 0.0), !self.fleet_folded, z);
        let font = FontId::new(s(10.5), FontFamily::Name(render::BOLD_FAMILY.into()));
        let mut job = egui::text::LayoutJob::default();
        let part = |job: &mut egui::text::LayoutJob, text: &str, color: Color32| {
            job.append(text, 0.0, egui::TextFormat::simple(font.clone(), color));
        };
        // Open to-dos are counted here; the sidebar lists them.
        let todos = self.todos.open_count();
        let mut parts: Vec<(String, Color32)> = Vec::new();
        if !waiting.is_empty() {
            parts.push((format!("{} NEEDS YOU", waiting.len()), theme::lime()));
        }
        if !running.is_empty() {
            parts.push((format!("{} RUNNING", running.len()), theme::soft()));
        }
        if parts.is_empty() {
            parts.push(("ALL QUIET".into(), theme::muted()));
        }
        if todos > 0 {
            parts.push((format!("{todos} TO-DO"), theme::soft()));
        }
        for (i, (text, color)) in parts.iter().enumerate() {
            if i > 0 {
                part(&mut job, "  ·  ", theme::muted());
            }
            part(&mut job, text, *color);
        }
        job.wrap = egui::text::TextWrapping::truncate_at_width(width - s(24.0));
        let galley = painter.layout_job(job);
        painter.galley(Pos2::new(rect.left() + s(20.0), rect.center().y - galley.size().y / 2.0), galley, theme::muted());
        if resp.on_hover_text(if self.fleet_folded { "Show the sessions" } else { "Fold this panel" }).clicked() {
            fold = true;
        }

        if !self.fleet_folded {
            let pill_font = FontId::new(s(9.0), FontFamily::Name(render::BOLD_FAMILY.into()));
            // Every pill is as wide as the widest, so the names line up.
            let pill_w = painter.layout_no_wrap("NEEDS YOU".into(), pill_font.clone(), theme::INK).size().x + s(10.0);
            let rows = waiting.iter().map(|i| (*i, true)).chain(running.iter().map(|i| (*i, false)));
            for (n, (item, needs)) in rows.enumerate() {
                if n == MAX_ROWS {
                    let left = waiting.len() + running.len() - MAX_ROWS;
                    let r = ui.add(
                        egui::Label::new(egui::RichText::new(format!("   {left} more  ⌘B")).size(s(10.5)).color(theme::muted()))
                            .sense(Sense::click()),
                    );
                    more = r.clicked();
                    break;
                }
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, s(22.0)), Sense::click());
                if self.active == Some(item.id) {
                    painter.rect_filled(rect, 4.0, theme::sidebar_active());
                } else if resp.hovered() {
                    painter.rect_filled(rect, 4.0, theme::sidebar_hover());
                }
                // NEEDS YOU is filled lime; RUNNING is lime on a faint tint.
                let pill = Rect::from_min_size(Pos2::new(rect.left() + s(4.0), rect.center().y - s(7.5)), Vec2::new(pill_w, s(15.0)));
                let (fill, ink, word) =
                    if needs { (theme::LIME, theme::INK, "NEEDS YOU") } else { (theme::lime().gamma_multiply(0.12), theme::lime(), "RUNNING") };
                painter.rect_filled(pill, 3.0, fill);
                painter.text(pill.center(), Align2::CENTER_CENTER, word, pill_font.clone(), ink);

                let time = if needs { elapsed(item.waiting_since) } else { elapsed(item.busy_since) };
                // The tool it's running, or what it left running: "bash 18s".
                let tag = match item.state {
                    overview::State::Working | overview::State::Background => item.detail.clone(),
                    _ => None,
                };
                let mut right = s(6.0);
                for (text, color) in [(time, theme::muted()), (tag, theme::muted())] {
                    let Some(text) = text else { continue };
                    let g = painter.layout_no_wrap(text, FontId::proportional(s(10.5)), color);
                    // A tag gives way before the name does.
                    if right + g.size().x > (rect.width() - pill_w) / 2.0 {
                        continue;
                    }
                    painter.galley(Pos2::new(rect.right() - right - g.size().x, rect.center().y - g.size().y / 2.0), g.clone(), color);
                    right += g.size().x + s(5.0);
                }
                let name_color = if self.active == Some(item.id) { theme::text() } else { theme::soft() };
                // The folder follows the name when both fit; otherwise the
                // name gets the room.
                let x = pill.right() + s(7.0);
                let room = rect.right() - right - x;
                let line = |folder: bool| {
                    let mut job = egui::text::LayoutJob::default();
                    job.append(&item.label, 0.0, egui::TextFormat::simple(FontId::proportional(s(12.0)), name_color));
                    if folder {
                        job.append(&format!("  {}", item.folder), 0.0, egui::TextFormat::simple(FontId::proportional(s(10.5)), theme::muted()));
                    }
                    job.wrap = egui::text::TextWrapping::truncate_at_width(room);
                    painter.layout_job(job)
                };
                let g = line(true);
                let g = if g.elided { line(false) } else { g };
                painter.galley(Pos2::new(x, rect.center().y - g.size().y / 2.0), g, name_color);

                let mut tip = format!("{} · {}", item.folder, item.label);
                if let Some(detail) = &item.detail {
                    tip.push_str(&format!("\n{detail}"));
                }
                if let Some(prompt) = &item.prompt {
                    tip.push_str(&format!("\nYou asked: {}", truncate(prompt, 120)));
                }
                if resp.on_hover_text(tip).clicked() {
                    open = Some(item.id);
                }
            }
            // Elapsed times tick by the second.
            if !waiting.is_empty() || !running.is_empty() {
                ui.ctx().request_repaint_after(Duration::from_secs(1));
            }
        }
        ui.add_space(s(2.0));

        if fold {
            self.fleet_folded = !self.fleet_folded;
            self.mark_dirty();
        }
        match hooks_answer {
            Some(true) => self.set_user_hooks(true),
            Some(false) => {
                self.user_hooks_declined = true;
                self.mark_dirty();
            }
            None => {}
        }
        if let Some(id) = open {
            self.activate(id);
        }
        if more {
            self.open_dialog(Dialog::Overview(overview::View::new(None)));
        }
    }

    /// Hook state, prompts, and what the hooks can't say: a turn stopped
    /// with Esc, background tasks that have ended.
    fn poll_and_settle(&mut self) {
        self.poll();
        self.refresh_prompts();
        self.settle_interrupts();
        self.settle_background();
    }

    /// Restart into the update: at once if it's downloaded, after the
    /// download if not.
    fn restart_into_update(&mut self) {
        self.confirm_restart = false;
        self.restart_when_idle = false;
        match self.updater.phase.clone() {
            Phase::Ready(_) => {
                if self.updater.restart_now() {
                    self.restarting = true;
                }
            }
            Phase::Available(release) => self.updater.install(release),
            _ => {}
        }
    }

    /// "When idle" was picked. An update not downloaded yet starts
    /// downloading now, so the restart can wait for both.
    fn wait_for_idle(&mut self) {
        self.confirm_restart = false;
        self.restart_when_idle = true;
        if let Phase::Available(release) = self.updater.phase.clone() {
            self.updater.start_download(release);
        }
    }

    /// "When idle": restart once the update is downloaded and nothing holds
    /// it up. Gives up if the download fails or the update goes away.
    fn restart_when_idle(&mut self) {
        if !self.restart_when_idle {
            return;
        }
        match self.updater.phase {
            Phase::Downloading(_) => {}
            Phase::Ready(_) => {
                if !self.tabs.iter().any(|t| t.holds_restart()) {
                    self.restart_into_update();
                }
            }
            _ => self.restart_when_idle = false,
        }
    }

    /// The update offer above the footer buttons, while there is one.
    fn update_notice(&mut self, ui: &mut egui::Ui) {
        // Background work dies with a restart too.
        let busy = self.tabs.iter().filter(|t| t.status == Some(AgentStatus::Busy) || t.backgrounded()).count();
        let holding = self.tabs.iter().filter(|t| t.holds_restart()).count();
        let tabs = |n: usize| format!("{n} tab{}", if n == 1 { "" } else { "s" });
        let stops = format!("Claude is working in {}. Restarting stops it, and it picks up again after.", tabs(busy));
        let detail = if self.restart_when_idle {
            Some(format!("Restarts when Claude finishes in {}.", tabs(holding)))
        } else {
            (self.confirm_restart && busy > 0).then_some(stops)
        };
        let phase = self.updater.phase.clone();
        let (release, title, detail): (Option<update::Release>, String, Option<String>) = match &phase {
            Phase::Downloading(r) => (None, format!("Downloading {}…", r.version), detail.filter(|_| self.restart_when_idle)),
            Phase::Failed { release, message } => {
                let mut chars = message.chars();
                let message = chars.next().map(|c| c.to_uppercase().chain(chars).collect::<String>());
                (release.clone(), "The update didn't install".into(), message.map(|m| format!("{m}.")))
            }
            Phase::Available(_) => match self.updater.offer() {
                Some(r) => (Some(r.clone()), format!("Huckit {} is available", r.version), detail),
                None => return,
            },
            Phase::Ready(r) => (Some(r.clone()), format!("Huckit {} installs when you quit", r.version), detail),
            Phase::Idle | Phase::Checking => return,
        };

        egui::Frame::new()
            .fill(theme::sidebar_active())
            .corner_radius(6)
            .inner_margin(egui::Margin::same(8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let title = egui::Label::new(egui::RichText::new(title).size(12.0 * self.sidebar_zoom).color(theme::text())).wrap();
                if matches!(phase, Phase::Downloading(_)) {
                    ui.horizontal(|ui| {
                        ui.add(egui::Spinner::new().size(11.0));
                        ui.add(title);
                    });
                } else {
                    // Its own line, so a long title wraps.
                    ui.add(title);
                }
                if let Some(detail) = detail {
                    let color = if matches!(phase, Phase::Failed { .. }) { theme::needs_input() } else { theme::busy() };
                    ui.label(egui::RichText::new(detail).size(11.0 * self.sidebar_zoom).color(color));
                }
                // A download in progress needs nothing from you.
                if matches!(phase, Phase::Downloading(_)) {
                    return;
                }
                let Some(release) = release else {
                    ui.horizontal(|ui| {
                        if ui.small_button("Download").clicked() {
                            open_url(update::RELEASES_PAGE);
                        }
                        if ui.small_button("Dismiss").clicked() {
                            self.updater.phase = Phase::Idle;
                        }
                    });
                    return;
                };
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    // Asked to confirm, or already waiting: the restart goes
                    // ahead at once.
                    let asked = (self.confirm_restart || self.restart_when_idle) && busy > 0;
                    let installable = matches!(phase, Phase::Ready(_)) || (matches!(phase, Phase::Available(_)) && update::installable_bundle().is_ok());
                    match &phase {
                        Phase::Ready(_) | Phase::Available(_) if installable => {
                            let label = match (&phase, asked) {
                                (_, true) => "Restart anyway",
                                (Phase::Ready(_), false) => "Restart now",
                                _ => "Update and restart",
                            };
                            let tip = if matches!(phase, Phase::Ready(_)) {
                                "Restart into the new version now. Your tabs and Claude sessions come back, and Claude carries on with what it was doing."
                            } else {
                                "Download it, then restart into it. Your tabs and Claude sessions come back, and Claude carries on with what it was doing."
                            };
                            let button = egui::Button::new(egui::RichText::new(label).color(theme::sidebar_bg())).small().fill(theme::claude());
                            if ui.add(button).on_hover_text(tip).clicked() {
                                if busy > 0 && !asked {
                                    self.confirm_restart = true;
                                } else {
                                    self.restart_into_update();
                                }
                            }
                            if self.restart_when_idle {
                                if ui.small_button("Cancel").on_hover_text("Don't restart by itself.").clicked() {
                                    self.restart_when_idle = false;
                                }
                            } else if self.confirm_restart && busy > 0 {
                                let tip = "Restart once no tab has Claude mid-turn or a subagent running. Shells, monitors and loops don't hold it up: Claude starts them again.";
                                if ui.small_button("When idle").on_hover_text(tip).clicked() {
                                    self.wait_for_idle();
                                }
                            }
                        }
                        Phase::Available(_) => {
                            let why = update::installable_bundle().err().unwrap_or_default();
                            if ui.small_button("Download").on_hover_text(format!("Can't update in place: {why}.")).clicked() {
                                open_url(&release.page);
                            }
                        }
                        _ => {
                            if ui.small_button("Try again").clicked() {
                                self.updater.install(release.clone());
                            }
                        }
                    }
                    if ui.small_button("What's new").clicked() {
                        open_url(&release.page);
                    }
                    if !matches!(phase, Phase::Ready(_)) && !self.restart_when_idle && ui.small_button("Later").clicked() {
                        self.confirm_restart = false;
                        self.updater.dismissed = Some(release.version.clone());
                        self.updater.phase = Phase::Available(release.clone());
                    }
                });
            });
        ui.add_space(6.0);
    }

    // ---- prompt history ----------------------------------------------------

    fn toggle_prompts(&mut self) {
        self.show_prompts = !self.show_prompts;
        self.refresh_prompts();
        self.mark_dirty();
    }

    /// Where the active tab's Claude keeps its transcript.
    fn prompt_source(tab: &Tab) -> Option<(PathBuf, String)> {
        if let Some(id) = &tab.claude_session {
            let path = tab
                .transcript
                .clone()
                .filter(|t| t.file_stem().is_some_and(|s| s.to_string_lossy() == *id))
                .or_else(|| claude::transcript_path(tab.here(), id))?;
            // A fork's transcript only appears with its first new message.
            // Until then everything it knows is the parent's.
            if !path.exists()
                && let Some(parent) = tab.forked_from.as_deref().filter(|p| *p != "latest")
                && let Some(parent_path) = claude::transcript_path(tab.here(), parent)
            {
                return Some((parent_path, id.clone()));
            }
            return Some((path, id.clone()));
        }
        // A hand-started claude never told us its session; assume the most
        // recently active one in this folder.
        if tab.claude_running { prompts::latest_transcript(tab.here()) } else { None }
    }

    /// Reads what's new in every Claude tab's transcript. Each log keeps its
    /// place in the file, so this only parses lines added since last time.
    fn refresh_prompts(&mut self) {
        let sources: Vec<(u64, PathBuf, String)> = self
            .tabs
            .iter()
            .filter(|t| t.is_claude())
            .filter_map(|t| Self::prompt_source(t).map(|(path, session)| (t.id, path, session)))
            .collect();
        let mut logs = HashMap::new();
        for (id, path, session) in sources {
            let mut log = match self.prompt_logs.remove(&id) {
                Some(log) if log.path == path => log,
                _ => PromptLog::new(path, session),
            };
            log.refresh();
            logs.insert(id, log);
        }
        self.prompt_logs = logs;
    }

    /// Esc stops Claude mid-turn without a Stop hook, so the last hook says
    /// it's still working and the spinner would never stop. The transcript
    /// records the interruption, so a turn interrupted after its latest hook
    /// is over: Claude is back at its prompt, waiting on you. The next hook
    /// takes over as usual.
    fn settle_interrupts(&mut self) {
        for tab in &mut self.tabs {
            if tab.status != Some(AgentStatus::Busy) {
                continue;
            }
            let (Some(hook_at), Some(log)) = (tab.status_at, self.prompt_logs.get(&tab.id)) else { continue };
            let Some(at) = log.interrupted_at.as_deref() else { continue };
            if at > prompts::iso(hook_at).as_str() {
                let now = SystemTime::now();
                tab.status = Some(AgentStatus::Done);
                tab.activity = None;
                tab.waiting_since = Some(now);
                tab.active_at = Some(now);
            }
        }
    }

    /// A background task that ends while Claude is idle fires no hook until
    /// Claude's next turn, and a lost artifact watch doesn't start one at
    /// all, so the list from the last Stop would keep the tab spinning. The
    /// transcript records each end, so drop what's ended since that Stop.
    fn settle_background(&mut self) {
        for tab in &mut self.tabs {
            if tab.background.is_empty() {
                continue;
            }
            let (Some(since), Some(log)) = (tab.background_since, self.prompt_logs.get(&tab.id)) else { continue };
            let since = prompts::iso(since);
            let ended: Vec<&prompts::TaskEnd> = log.ended_tasks.iter().filter(|e| e.at.as_str() > since.as_str()).collect();
            if ended.is_empty() {
                continue;
            }
            tab.background.retain(|a| {
                !ended.iter().any(|e| {
                    (e.task_id.is_some() && e.task_id == a.task_id) || (e.url.is_some() && a.kind == "monitor" && e.url == a.url)
                })
            });
        }
    }

    /// Scroll a tab back to where you asked its `index`th prompt.
    fn jump_to_prompt(&mut self, id: u64, index: usize) {
        if self.active != Some(id) {
            self.activate(id);
        }
        self.seek = None;
        let (Some(tab), Some(log)) = (self.tab(id), self.prompt_logs.get(&id)) else { return };
        let cols = tab.session.size().0 as usize;
        let keys: Vec<String> = log.prompts.iter().map(|p| seek::key(&p.text, cols)).collect();
        if keys.get(index).is_none_or(|k| k.is_empty()) {
            self.toast("Nothing to look for in that prompt".into());
            return;
        }
        let mode = *tab.session.term.lock().mode();

        if !mode.contains(TermMode::ALT_SCREEN) {
            // Claude's classic renderer leaves the conversation in our
            // scrollback, so search it directly.
            let (first, rows) = tab.session.rows(true);
            let end = seek::content_end(&rows);
            let hits: Vec<usize> = rows[..end]
                .iter()
                .enumerate()
                .filter(|(_, r)| seek::prompt_row(r).is_some_and(|t| seek::row_matches(&t, &keys[index])))
                .map(|(i, _)| i)
                .collect();
            // Asked the same thing twice? Count matches from the bottom.
            let later_same = keys[index + 1..].iter().filter(|k| **k == keys[index]).count();
            let Some(&hit) = hits.iter().rev().nth(later_same).or(hits.first()) else {
                self.toast("That prompt isn't in the scrollback anymore".into());
                return;
            };
            let line = first + hit as i32;
            {
                let mut term = tab.session.term.lock();
                let history = term.grid().history_size() as i32;
                let current = term.grid().display_offset() as i32;
                // Two rows of context above it.
                let want = (2 - line).clamp(0, history);
                term.scroll_display(Scroll::Delta(want - current));
            }
            self.flash = Some(Flash { tab: id, line, at: Instant::now() });
            return;
        }
        // Paging sends keys, so make sure they go to Claude and not to
        // whatever replaced it.
        if !tab.claude_running {
            self.toast("Claude isn't running in this tab anymore".into());
            return;
        }
        self.seek = Some(Seek {
            tab: id,
            keys,
            target: index,
            going_up: true,
            settling: false,
            turns: 0,
            steps: 0,
            before: Vec::new(),
            sent_at: None,
        });
    }

    /// One step of a fullscreen jump: look at the screen, then page Claude's
    /// view and wait for it to redraw. PageUp/PageDown move it half a screen,
    /// so a step never skips past a prompt. (Wheel events don't work for
    /// this: Claude speeds up a burst of them by an unpredictable amount.)
    fn step_seek(&mut self, ctx: &egui::Context) {
        let Some(seek) = self.seek.as_mut() else { return };
        ctx.request_repaint_after(Duration::from_millis(16));
        let Some(tab) = self.tabs.iter().find(|t| t.id == seek.tab).filter(|t| self.active == Some(t.id)) else {
            self.seek = None;
            return;
        };
        let (_, rows) = tab.session.rows(false);
        let mut stuck = false;
        if let Some(sent) = seek.sent_at {
            let waited = sent.elapsed();
            if waited < Duration::from_millis(30) {
                return;
            }
            if rows == seek.before {
                if waited < Duration::from_millis(250) {
                    return;
                }
                // It didn't move: we're at the top or bottom.
                stuck = true;
            }
        }
        let mode = *tab.session.term.lock().mode();
        if !mode.contains(TermMode::ALT_SCREEN) || !tab.claude_running {
            self.seek = None;
            return;
        }
        let end = seek::content_end(&rows);
        let down = match seek::look(&rows, &seek.keys, seek.target) {
            // Found it. One more page down if that brings it nearer the top.
            seek::Step::Found(row) if row > end / 2 && !stuck && !seek.settling => {
                seek.settling = true;
                true
            }
            seek::Step::Found(row) => {
                self.flash = Some(Flash { tab: seek.tab, line: row as i32, at: Instant::now() });
                self.seek = None;
                return;
            }
            step => {
                let up = match step {
                    seek::Step::Up => true,
                    seek::Step::Down => false,
                    _ if stuck => !seek.going_up,
                    _ => seek.going_up,
                };
                // The first look only picks a direction.
                if up != seek.going_up && seek.steps > 0 {
                    seek.turns += 1;
                }
                // Stuck at an end with the prompt still beyond it: it's gone.
                let blocked = stuck && up == seek.going_up;
                if blocked || seek.turns > 3 || (stuck && seek.turns > 1) || seek.steps > 2000 {
                    self.seek = None;
                    self.toast("Couldn't find that prompt on screen. /compact may have folded it away, or Claude shows it differently".into());
                    return;
                }
                seek.going_up = up;
                !up
            }
        };
        let key = if down { Key::PageDown } else { Key::PageUp };
        if let Some(bytes) = input::encode_key(key, Modifiers::NONE, mode) {
            tab.session.write(bytes);
        }
        seek.before = rows;
        seek.sent_at = Some(Instant::now());
        seek.steps += 1;
    }

    fn prompts_panel(&mut self, ui: &mut egui::Ui) {
        ui.add_space(HEADER_HEIGHT - 6.0);
        let tab = self.active_tab();
        let forked_at = tab.and_then(|t| t.forked_at.clone());
        let log = self.active.and_then(|id| self.prompt_logs.get(&id));
        let inherited = |p: &prompts::Prompt| is_inherited(p, forked_at.as_deref());
        let count = log.map_or(0, |l| l.prompts.len());
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("You asked").strong().color(theme::text()));
            ui.label(egui::RichText::new(count.to_string()).color(theme::muted()));
        });
        ui.add_space(6.0);

        let Some(log) = log else {
            let why = match tab {
                Some(t) if t.is_claude() => "Nothing yet.",
                _ => "This tab isn't running Claude.",
            };
            ui.label(egui::RichText::new(why).color(theme::muted()));
            return;
        };
        if log.prompts.is_empty() {
            ui.label(egui::RichText::new("Nothing yet.").color(theme::muted()));
            return;
        }

        let mut copied: Option<String> = None;
        let mut jump: Option<usize> = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).stick_to_bottom(true).show(ui, |ui| {
            let last_inherited = log.prompts.iter().rposition(&inherited);
            for (i, prompt) in log.prompts.iter().enumerate() {
                let color = if inherited(prompt) { theme::muted() } else { theme::text() };
                let shown = truncate(&prompt.text, 600);
                let resp = egui::Frame::new()
                    .inner_margin(egui::Margin::symmetric(8, 6))
                    .corner_radius(4.0)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(format!("{}", i + 1)).color(theme::muted()).small());
                            if let Some(time) = prompt.timestamp.as_deref().and_then(prompts::format_time) {
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    ui.label(egui::RichText::new(time).color(theme::muted()).small());
                                });
                            }
                        });
                        ui.add(egui::Label::new(egui::RichText::new(shown).color(color)).wrap().selectable(false));
                    })
                    .response
                    .interact(Sense::click());
                if resp.hovered() {
                    ui.painter().rect_stroke(resp.rect, 4.0, Stroke::new(1.0, theme::sidebar_active()), egui::StrokeKind::Inside);
                }
                let resp = resp.on_hover_text("Click to jump there  ·  right-click to copy");
                if resp.clicked() {
                    jump = Some(i);
                }
                resp.context_menu(|ui| {
                    if ui.button("Copy prompt").clicked() {
                        copied = Some(prompt.text.clone());
                    }
                });
                if Some(i) == last_inherited && i + 1 < log.prompts.len() {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("↳ forked here").color(theme::claude()).small());
                    });
                }
            }
        });
        if let Some(text) = copied {
            ui.ctx().copy_text(text);
            self.toast("Copied prompt".into());
        }
        if let (Some(i), Some(id)) = (jump, self.active) {
            self.jump_to_prompt(id, i);
        }
    }

    fn header(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let resp = ui.interact(rect, ui.scope_id().with("header"), Sense::click_and_drag());
        if resp.drag_started() {
            ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
        }
        if resp.double_clicked() {
            let maximized = ui.input(|i| i.viewport().maximized.unwrap_or(false));
            ui.ctx().send_viewport_cmd(ViewportCommand::Maximized(!maximized));
        }
        // Help and Preferences, always at the top right. Added after the drag
        // area, so they get the clicks.
        let size = Vec2::splat(HEADER_HEIGHT - 6.0);
        let help_rect = Rect::from_center_size(Pos2::new(rect.right() - PAD - size.x / 2.0, rect.center().y), size);
        let prefs_rect = help_rect.translate(Vec2::new(-size.x - 2.0, 0.0));
        let overview_rect = prefs_rect.translate(Vec2::new(-size.x - 2.0, 0.0));
        let launchpad_rect = overview_rect.translate(Vec2::new(-size.x - 2.0, 0.0));
        let launchpad_hit = ui
            .interact(launchpad_rect, ui.scope_id().with("launchpad-button"), Sense::click())
            .on_hover_text("Every pane  ⌘L");
        let help_hit = ui
            .interact(help_rect, ui.scope_id().with("help-button"), Sense::click())
            .on_hover_text("Help  ⌘/");
        let prefs_hit = ui
            .interact(prefs_rect, ui.scope_id().with("prefs-button"), Sense::click())
            .on_hover_text("Preferences  ⌘,");
        let overview_hit = ui
            .interact(overview_rect, ui.scope_id().with("overview-button"), Sense::click())
            .on_hover_text("Overview  ⌘B");
        for (hit, r) in [
            (&help_hit, help_rect),
            (&prefs_hit, prefs_rect),
            (&overview_hit, overview_rect),
            (&launchpad_hit, launchpad_rect),
        ] {
            if hit.hovered() {
                ui.painter().rect_filled(r, 5.0, theme::sidebar_hover());
            }
        }
        let color = |hit: &egui::Response| if hit.hovered() { theme::text() } else { theme::muted() };
        help::draw_help_icon(ui.painter(), help_rect.center(), color(&help_hit));
        help::draw_prefs_icon(ui.painter(), prefs_rect.center(), color(&prefs_hit));
        overview::draw_icon(ui.painter(), overview_rect.center(), color(&overview_hit));
        // Nine dots: the launchpad.
        for dx in [-1.0, 0.0, 1.0] {
            for dy in [-1.0, 0.0, 1.0] {
                ui.painter().circle_filled(launchpad_rect.center() + Vec2::new(dx, dy) * 4.5, 1.4, color(&launchpad_hit));
            }
        }
        if launchpad_hit.clicked() {
            let ctx = ui.ctx().clone();
            self.toggle_launchpad(&ctx);
        }
        if overview_hit.clicked() {
            self.toggle_overview();
        }
        if help_hit.clicked() {
            self.toggle_help();
        }
        if prefs_hit.clicked() {
            self.toggle_prefs();
        }

        let mut text_area = rect;
        text_area.max.x = launchpad_rect.left() - PAD;
        if self.desk {
            // A dock of every pane, clear of the traffic lights (which full
            // screen hides).
            if !ui.input(|i| i.viewport().fullscreen.unwrap_or(false)) {
                text_area.min.x += panes::TRAFFIC_LIGHTS;
            } else {
                text_area.min.x += PAD;
            }
            let cards = self.pane_cards(ui.input(|i| i.time));
            match panes::dock(ui, text_area, &cards, self.active) {
                Some(Some(id)) => self.activate(id),
                Some(None) => {
                    let ctx = ui.ctx().clone();
                    self.toggle_launchpad(&ctx);
                }
                None => {}
            }
            return;
        }
        let painter = ui.painter_at(text_area);
        let Some(tab) = self.active_tab() else { return };
        let mut text = state::tildify(tab.here());
        if let Some(parent) = tab.forked_from.as_deref() {
            if parent == "latest" {
                text.push_str("   ↳ fork of the latest session");
            } else {
                text.push_str(&format!("   ↳ fork of {}", &parent[..parent.len().min(8)]));
            }
        }
        if let Some(message) = tab.status_message.as_deref().filter(|_| tab.status == Some(AgentStatus::NeedsInput)) {
            text.push_str(&format!("   ◆ {message}"));
        }
        painter.text(
            rect.left_center() + Vec2::new(PAD + 4.0, 0.0),
            Align2::LEFT_CENTER,
            truncate(&text, 140),
            FontId::proportional(12.0),
            theme::muted(),
        );
    }

    fn terminal(&mut self, ui: &mut egui::Ui, rect: Rect, corners: egui::CornerRadius, events: &[Event]) {
        let id = ui.scope_id().with("terminal");
        // The sidebar's resize handle reaches a few points into our left edge
        // (inside the padding). Stay out of it so dragging there resizes the
        // sidebar rather than selecting text.
        let mut hit = rect;
        hit.min.x += ui.style().interaction.resize_grab_radius_side;
        let resp = ui.interact(hit, id, Sense::click_and_drag());
        // A dialog has the keyboard while it's open, through its text field
        // or its own keys. Preferences is all controls, so there the terminal
        // lets go and Tab moves between them (the terminal keeps Tab for the
        // shell). Through memory: the response reports no focus while the
        // window isn't focused.
        if self.dialog.is_none() {
            resp.request_focus();
        } else if matches!(self.dialog, Some(Dialog::Prefs)) {
            ui.memory_mut(|m| m.surrender_focus(id));
        }
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                id,
                EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true },
            )
        });
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, corners, theme::rgb(theme::bg()));

        let metrics = match &self.metrics {
            Some(m) => m.clone(),
            None => {
                let m = Metrics::new(ui.ctx(), self.font_size);
                self.metrics = Some(m.clone());
                m
            }
        };
        let inner = rect.shrink(PAD);
        let cols = (inner.width() / metrics.cell_w).floor().max(2.0) as u16;
        let rows = (inner.height() / metrics.cell_h).floor().max(1.0) as u16;
        let origin = inner.min;
        let focused = self.window_focused;

        let Some(active) = self.active else {
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                "⌘T new shell    ⌘N new tab in…    ⌘E new Claude    ⌘O edit files",
                FontId::proportional(14.0),
                theme::muted(),
            );
            return;
        };
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == active) else { return };
        tab.session.resize(cols, rows, metrics.cell_w as u16, metrics.cell_h as u16);

        let cell_at = |pos: Pos2| -> (usize, usize, Side) {
            let x = ((pos.x - origin.x) / metrics.cell_w).max(0.0);
            let col = (x.floor() as usize).min(cols as usize - 1);
            let line = (((pos.y - origin.y) / metrics.cell_h).max(0.0).floor() as usize).min(rows as usize - 1);
            let side = if x.fract() < 0.5 { Side::Left } else { Side::Right };
            (col, line, side)
        };

        let mut writes: Vec<Vec<u8>> = Vec::new();
        let hovered = ui.rect_contains_pointer(rect);
        {
            let mut term = tab.session.term.lock();
            let mode = *term.mode();
            let shift = ui.input(|i| i.modifiers.shift);
            let reporting = mode.intersects(TermMode::MOUSE_MODE) && !shift;
            let display_offset = term.grid().display_offset() as i32;
            let to_point = |col: usize, line: usize| Point::new(Line(line as i32 - display_offset), Column(col));

            // ⌘ over a link underlines it, and ⌘-click opens it. The click
            // isn't passed on, so it neither selects nor reaches the program.
            let cmd = ui.input(|i| i.modifiers.command);
            let pointer = ui.input(|i| i.pointer.hover_pos()).filter(|p| hit.contains(*p));
            let hover_link = pointer.filter(|_| cmd).and_then(|p| {
                let (col, line, _) = cell_at(p);
                links::link_at(&term, to_point(col, line))
            });

            for event in events {
                match event {
                    Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, modifiers }
                        if modifiers.command && hit.contains(*pos) =>
                    {
                        let (col, line, _) = cell_at(*pos);
                        if let Some(link) = links::link_at(&term, to_point(col, line)) {
                            open_link(&link.uri);
                        }
                    }
                    Event::MouseWheel { unit, delta, modifiers, .. } if hovered => {
                        let lines = match unit {
                            egui::MouseWheelUnit::Point => delta.y / metrics.cell_h,
                            egui::MouseWheelUnit::Line => delta.y,
                            egui::MouseWheelUnit::Page => delta.y * rows as f32,
                        };
                        self.wheel_accum += lines;
                        let steps = self.wheel_accum.trunc() as i32;
                        if steps == 0 {
                            continue;
                        }
                        self.wheel_accum -= steps as f32;
                        if reporting {
                            let (col, line, _) = cell_at(ui.input(|i| i.pointer.hover_pos()).unwrap_or(origin));
                            let button = if steps > 0 { MouseButton::WheelUp } else { MouseButton::WheelDown };
                            for _ in 0..steps.abs() {
                                writes.push(input::encode_mouse(button, true, false, col, line, *modifiers, mode));
                            }
                        } else if mode.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL) {
                            let seq: &[u8] = match (steps > 0, mode.contains(TermMode::APP_CURSOR)) {
                                (true, true) => b"\x1bOA",
                                (true, false) => b"\x1b[A",
                                (false, true) => b"\x1bOB",
                                (false, false) => b"\x1b[B",
                            };
                            for _ in 0..steps.abs() {
                                writes.push(seq.to_vec());
                            }
                        } else {
                            term.scroll_display(Scroll::Delta(steps));
                        }
                    }
                    Event::PointerButton { pos, button, pressed, modifiers } if reporting => {
                        let button = match button {
                            PointerButton::Primary => MouseButton::Left,
                            PointerButton::Middle => MouseButton::Middle,
                            PointerButton::Secondary => MouseButton::Right,
                            _ => continue,
                        };
                        if *pressed && !hit.contains(*pos) {
                            continue;
                        }
                        if !*pressed && self.mouse_down.is_none() {
                            continue;
                        }
                        let (col, line, _) = cell_at(*pos);
                        writes.push(input::encode_mouse(button, *pressed, false, col, line, *modifiers, mode));
                        self.mouse_down = pressed.then_some(button);
                        self.last_mouse_cell = Some((col, line));
                    }
                    Event::PointerMoved(pos)
                        if reporting && mode.intersects(TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION) =>
                    {
                        if let Some(button) = self.mouse_down {
                            let (col, line, _) = cell_at(*pos);
                            if self.last_mouse_cell != Some((col, line)) {
                                self.last_mouse_cell = Some((col, line));
                                let m = ui.input(|i| i.modifiers);
                                writes.push(input::encode_mouse(button, true, true, col, line, m, mode));
                            }
                        }
                    }
                    _ => {}
                }
            }

            // Selection, when the program isn't taking the mouse (and ⌘ isn't
            // held for a link).
            if !reporting && !cmd {
                if resp.drag_started_by(PointerButton::Primary)
                    && let Some(start) = ui.input(|i| i.pointer.press_origin())
                {
                    let (col, line, side) = cell_at(start);
                    term.selection = Some(Selection::new(SelectionType::Simple, to_point(col, line), side));
                }
                if resp.dragged_by(PointerButton::Primary)
                    && let Some(pos) = resp.interact_pointer_pos()
                {
                    let (col, line, side) = cell_at(pos);
                    if let Some(sel) = term.selection.as_mut() {
                        sel.update(to_point(col, line), side);
                    }
                    // Scroll when dragging past the edges.
                    if pos.y < inner.min.y {
                        term.scroll_display(Scroll::Delta(1));
                    } else if pos.y > inner.max.y {
                        term.scroll_display(Scroll::Delta(-1));
                    }
                }
                let click_kind = if resp.triple_clicked() {
                    Some(SelectionType::Lines)
                } else if resp.double_clicked() {
                    Some(SelectionType::Semantic)
                } else {
                    None
                };
                if let (Some(kind), Some(pos)) = (click_kind, resp.interact_pointer_pos()) {
                    let (col, line, side) = cell_at(pos);
                    let mut sel = Selection::new(kind, to_point(col, line), side);
                    sel.update(to_point(col, line), side);
                    term.selection = Some(sel);
                } else if resp.clicked() {
                    term.selection = None;
                }
            }

            let frame = render::Frame { painter: &painter, origin, metrics: &metrics, focused };
            render::paint(&frame, &term);
            if let Some(link) = &hover_link {
                let offset = term.grid().display_offset() as i32;
                draw_link_hover(ui, &painter, link, origin, &metrics, offset, rows, rect);
            }

            // Where a jump to a prompt landed.
            if let Some(flash) = self.flash.as_ref().filter(|f| f.tab == active) {
                let age = flash.at.elapsed();
                let row = flash.line + display_offset;
                if age < FLASH_FOR && (0..rows as i32).contains(&row) {
                    let fade = 1.0 - age.as_secs_f32() / FLASH_FOR.as_secs_f32();
                    let top = origin.y + row as f32 * metrics.cell_h;
                    let band = Rect::from_min_size(
                        Pos2::new(rect.min.x, top),
                        Vec2::new(rect.width(), metrics.cell_h),
                    );
                    let [r, g, b, _] = theme::claude().to_array();
                    painter.rect_filled(band, 0.0, Color32::from_rgba_unmultiplied(r, g, b, (60.0 * fade) as u8));
                    painter.rect_filled(
                        Rect::from_min_size(band.min, Vec2::new(3.0, band.height())),
                        0.0,
                        Color32::from_rgba_unmultiplied(r, g, b, (255.0 * fade) as u8),
                    );
                    ui.ctx().request_repaint();
                }
            }

            // Scrollback position.
            let history = term.grid().history_size();
            let offset = term.grid().display_offset();
            if offset > 0 && history > 0 {
                let total = history + rows as usize;
                let h = (rect.height() * rows as f32 / total as f32).max(20.0);
                let top = rect.min.y + (rect.height() - h) * (1.0 - offset as f32 / history as f32);
                let bar = Rect::from_min_size(Pos2::new(rect.max.x - 5.0, top), Vec2::new(3.0, h));
                painter.rect_filled(bar, 2.0, theme::scrollbar());
            }
        }

        for bytes in writes {
            tab.session.write(bytes);
        }
        if let Some(text) = tab.session.shared.clipboard.lock().unwrap().take() {
            ui.ctx().copy_text(text);
        }
    }

    fn draw_toast(&mut self, ui: &mut egui::Ui, area: Rect) {
        let Some((message, at)) = &self.toast else { return };
        let age = at.elapsed().as_secs_f32();
        if age > 3.0 {
            self.toast = None;
            return;
        }
        let painter = ui.painter();
        let font = FontId::proportional(13.0);
        let galley = painter.layout_no_wrap(message.clone(), font, theme::text());
        let size = galley.size() + Vec2::new(24.0, 14.0);
        let rect = Rect::from_center_size(Pos2::new(area.center().x, area.max.y - 40.0), size);
        painter.rect(rect, 6.0, theme::sidebar_active(), Stroke::new(1.0, theme::muted()), egui::StrokeKind::Inside);
        painter.galley(rect.min + Vec2::new(12.0, 7.0), galley, theme::text());
        ui.ctx().request_repaint_after(Duration::from_millis(250));
    }

    fn update_window_title(&mut self, ctx: &egui::Context) {
        let title = match self.active_tab() {
            Some(tab) => format!("{} — {}", state::folder_name(&tab.group), tab.label()),
            None => "Huckit".into(),
        };
        if title != self.window_title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.window_title = title;
        }
    }
}

impl eframe::App for App {
    /// Runs every frame, and keeps running while the window is hidden or
    /// covered, so agent status, exits and saving don't depend on being seen.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.last_poll.elapsed() >= POLL_EVERY {
            self.poll_and_settle();
            let marks: Vec<(u64, bool, usize)> = self.tabs.iter().map(|t| (t.id, t.mid_turn(), t.background.len())).collect();
            if marks != self.turn_marks {
                self.turn_marks = marks;
                self.mark_dirty();
            }
            self.last_poll = Instant::now();
        }
        self.step_seek(ctx);
        self.overview_when_idle(ctx);
        self.update_caps_esc(ctx);
        self.apply_appearance(ctx);
        let auto = self.check_updates && Updater::auto_checks_apply();
        for event in self.updater.tick(auto) {
            match event {
                update::Event::Toast(message) => self.toast(message),
                // Quitting saves the tabs; the helper waits for us to exit.
                update::Event::Restart => self.restarting = true,
            }
        }
        self.restart_when_idle();
        self.linear_tick();
        if self.dirty_since.is_some_and(|t| t.elapsed() > Duration::from_secs(1)) {
            self.save();
        }
        if self.restarting {
            // A covered window only acts on Close once it paints a frame, so
            // keep asking for one until it does.
            ctx.send_viewport_cmd(ViewportCommand::Close);
            ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
            ctx.request_repaint();
        }
        if self.snapshot_frames > 0 {
            self.snapshot_frames -= 1;
            if self.snapshot_frames == 5 {
                snapshot::request_screenshot(ctx);
            } else {
                ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
                ctx.request_repaint();
            }
        }
        if snapshot::inject_pending() {
            ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
            ctx.request_repaint();
        }
        ctx.request_repaint_after(POLL_EVERY);
    }

    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        if snapshot::inject_pending() {
            raw_input.events.extend(snapshot::take_injected());
        }
        // The rects are last frame's, which is where the pointer was aimed.
        let (sidebar, prompts) = (self.sidebar_rect, self.prompts_rect);
        let menus = |p: Pos2| sidebar.contains(p) || prompts.is_some_and(|r| r.contains(p));
        input::control_click_as_secondary(&mut raw_input.events, &mut self.ctrl_click, menus);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.metrics.as_ref().is_some_and(|m| m.ppp != ctx.pixels_per_point()) {
            self.metrics = None;
        }

        let events = ui.input(|i| i.events.clone());
        // Only what a person does counts; focus changes and our own
        // screenshots don't.
        if events.iter().any(|e| {
            matches!(
                e,
                Event::Key { .. }
                    | Event::Text(_)
                    | Event::Paste(_)
                    | Event::PointerButton { .. }
                    | Event::PointerMoved(_)
                    | Event::MouseWheel { .. }
            )
        }) {
            self.last_input = Instant::now();
        }
        self.handle_keyboard(&ctx, &events);

        if self.desk {
            self.sidebar_rect = Rect::NOTHING;
        } else {
            let sidebar = egui::Panel::left("sidebar")
                .resizable(true)
                .default_size(self.sidebar_width)
                .size_range(SIDEBAR_MIN..=SIDEBAR_MAX)
                .frame(egui::Frame::new().fill(theme::sidebar_bg()).inner_margin(egui::Margin::symmetric(8, 6)))
                .show(ui, |ui| {
                    scale_style(ui, self.sidebar_zoom);
                    egui::Panel::bottom("sidebar-footer")
                        .frame(egui::Frame::new().fill(theme::sidebar_bg()).inner_margin(egui::Margin::symmetric(2, 6)))
                        .show(ui, |ui| self.footer(ui));
                    egui::Panel::bottom("sidebar-fleet")
                        .frame(egui::Frame::new().fill(theme::sidebar_bg()).inner_margin(egui::Margin::symmetric(0, 0)))
                        .show(ui, |ui| self.fleet(ui));
                    if let Some(sync) = &self.sync
                        && sync_view::has_rows(&sync.others, sync.lost_after())
                    {
                        let zoom = self.sidebar_zoom;
                        egui::Panel::bottom("sidebar-other-macs")
                            .frame(egui::Frame::new().fill(theme::sidebar_bg()).inner_margin(egui::Margin::symmetric(0, 0)))
                            .show(ui, |ui| sync_view::show(ui, &sync.others, sync.lost_after(), zoom));
                    }
                    self.sidebar(ui);
                });
            self.sidebar_rect = sidebar.response.rect;
            let width = sidebar.response.rect.width();
            if (width - self.sidebar_width).abs() >= 0.5 {
                self.sidebar_width = width;
                self.mark_dirty();
            }
        }

        self.prompts_rect = None;
        if self.show_prompts {
            let panel = egui::Panel::right("prompts")
                .resizable(false)
                .exact_size(PROMPTS_WIDTH * self.prompts_zoom)
                .frame(egui::Frame::new().fill(theme::sidebar_bg()).inner_margin(egui::Margin::symmetric(10, 6)))
                .show(ui, |ui| {
                    scale_style(ui, self.prompts_zoom);
                    self.prompts_panel(ui);
                });
            self.prompts_rect = Some(panel.response.rect);
        }

        egui::CentralPanel::no_frame().show(ui, |ui| {
            let full = ui.max_rect();
            ui.painter().rect_filled(full, 0.0, if self.desk { theme::desk() } else { theme::rgb(theme::bg()) });
            let header = Rect::from_min_size(full.min, Vec2::new(full.width(), HEADER_HEIGHT));
            let body = Rect::from_min_max(Pos2::new(full.min.x, header.max.y), full.max);
            self.header(ui, header);
            // While the intro or a dialog is up, the terminal gets no input at all.
            let blocked = self.intro.is_some() || self.dialog.is_some();
            let (pane, corners) = if self.desk {
                let cards = self.pane_cards(ctx.input(|i| i.time));
                let card = cards.iter().find(|c| Some(c.id) == self.active);
                let place = self.active_tab().map(|t| state::tildify(t.here())).unwrap_or_default();
                panes::window(ui.painter(), body, card, &place)
            } else {
                (body, egui::CornerRadius::ZERO)
            };
            self.pane_rect = pane;
            self.terminal(ui, pane, corners, if blocked { &[] } else { &events });
            self.draw_toast(ui, pane);
        });

        if let Some(step) = self.intro
            && let Some(choice) = intro::show(&ctx, step, self.intro_pick)
        {
            self.intro_choice(choice);
        }
        self.whats_new_on_first_run(&ctx);
        self.show_dialog(&ctx);

        self.update_window_title(&ctx);

        let busy = self.tabs.iter().any(|t| t.status == Some(AgentStatus::Busy) || t.backgrounded());
        ctx.request_repaint_after(if busy { Duration::from_millis(120) } else { POLL_EVERY });
    }

    fn on_exit(&mut self) {
        self.caps_esc.stop();
        // Settled too, or a turn stopped with Esc would be saved as one
        // Claude should carry on with.
        self.poll_and_settle();
        self.save();
        // A downloaded update goes in now, for the next launch.
        self.updater.on_quit();
        if let Some(sync) = &mut self.sync {
            sync.goodbye();
        }
        for tab in &self.tabs {
            claude::clear_hook_state(&self.hooks_dir, &tab.uuid);
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        let [r, g, b] = theme::bg();
        [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0]
    }
}

/// The sidebar folder for a tab working in `dir`, and the linked worktree
/// it's in, if any. A worktree goes under its main repo.
fn place(dir: &Path) -> (PathBuf, Option<PathBuf>) {
    let root = state::group_root(dir);
    match worktree::main_repo(&root) {
        Some(main) => (main, Some(root)),
        None => (root, None),
    }
}

/// Asked before the fork, so it came with the parent's conversation.
fn is_inherited(p: &prompts::Prompt, forked_at: Option<&str>) -> bool {
    p.inherited || forked_at.is_some_and(|f| p.timestamp.as_deref().is_some_and(|t| t < f))
}

/// A small triangle: pointing right when collapsed, down when open.
/// One to-do in the sidebar: a box at `x` to check it off, then its text,
/// and on the right how old it is, or that its session can be resumed.
/// Returns the row, and whether its box was clicked.
fn draw_todo(ui: &mut egui::Ui, x: f32, t: &todo::Todo, place: TodoPlace, badge: Option<&str>, z: f32) -> (egui::Response, bool) {
    let s = |v: f32| (v * z * 8.0).round() / 8.0;
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, s(20.0)), Sense::click());
    let painter = ui.painter();
    if resp.hovered() {
        painter.rect_filled(rect, 4.0, theme::sidebar_hover());
    }
    let done = place == TodoPlace::Done;
    let check = Rect::from_center_size(Pos2::new(rect.left() + x, rect.center().y), Vec2::splat(s(10.0)));
    let target = check.expand(s(4.0));
    let on_check = resp.hover_pos().is_some_and(|p| target.contains(p));
    let edge = if on_check { theme::text() } else if done { theme::muted() } else { theme::claude() };
    painter.rect_stroke(check, 2.0, Stroke::new(1.2, edge), egui::StrokeKind::Inside);
    // A tick when it's done, and a faint one over an open box as a hint.
    if done || on_check {
        let c = check.center();
        let d = check.width() * 0.32;
        let tick = vec![c + Vec2::new(-d, 0.0), c + Vec2::new(-d * 0.25, d * 0.8), c + Vec2::new(d, -d * 0.9)];
        let color = if done { theme::done() } else { theme::muted() };
        painter.add(egui::Shape::line(tick, Stroke::new(1.4, color)));
    }
    let note = match place {
        // Its Linear issue says more than its age.
        _ if badge.is_some() => badge.map(str::to_string),
        TodoPlace::Closed => Some("resume".to_string()),
        TodoPlace::Done => None,
        _ => Some(overview::age(Duration::from_secs(todo::now_secs().saturating_sub(t.created)))),
    };
    let mut right = s(8.0);
    if let Some(note) = note {
        let g = painter.layout_no_wrap(note, FontId::proportional(s(10.5)), theme::muted());
        painter.galley(Pos2::new(rect.right() - right - g.size().x, rect.center().y - g.size().y / 2.0), g.clone(), theme::muted());
        right += g.size().x + s(6.0);
    }
    let color = if done {
        theme::muted()
    } else if resp.hovered() && !on_check {
        theme::text()
    } else {
        theme::soft()
    };
    let mut format = egui::TextFormat::simple(FontId::proportional(s(11.5)), color);
    if done {
        format.strikethrough = Stroke::new(1.0, theme::muted());
    }
    let mut job = egui::text::LayoutJob::single_section(t.text.clone(), format);
    let text_x = check.right() + s(7.0);
    job.wrap = egui::text::TextWrapping::truncate_at_width(rect.right() - right - text_x);
    let galley = painter.layout_job(job);
    painter.galley(Pos2::new(text_x, rect.center().y - galley.size().y / 2.0), galley, color);
    if on_check {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let added = match overview::age(Duration::from_secs(todo::now_secs().saturating_sub(t.created))).as_str() {
        "now" => "just now".to_string(),
        age => format!("{age} ago"),
    };
    let tip = match place {
        TodoPlace::Tab => format!("{}\n\nAdded {added}. Check the box when it's done; click to edit it.", t.text),
        TodoPlace::Folder => format!("{}\n\nAdded {added}. Check the box when it's done; click to edit it. Its menu can start a Claude session on it.", t.text),
        TodoPlace::Closed => format!("{}\n\nAdded {added}, in a session whose tab is closed. Click to resume that session.", t.text),
        TodoPlace::Done => format!("{}\n\nDone. Click the box to bring it back.", t.text),
    };
    let checked = resp.clicked() && resp.interact_pointer_pos().is_some_and(|p| target.contains(p));
    (resp.on_hover_text(tip), checked)
}

/// A to-do's right-click menu.
fn todo_menu(resp: &egui::Response, t: &todo::Todo, place: TodoPlace, linear: TodoLinear, act: &mut Option<TodoAct>) {
    resp.context_menu(|ui| {
        let id = || t.id.clone();
        match place {
            TodoPlace::Done => {
                if ui.button("Not done").clicked() {
                    *act = Some(TodoAct::Done(id(), false));
                }
            }
            _ => {
                if ui.button("Done").clicked() {
                    *act = Some(TodoAct::Done(id(), true));
                }
                if ui.button("Edit…").clicked() {
                    *act = Some(TodoAct::Edit(id()));
                }
            }
        }
        match place {
            TodoPlace::Folder => {
                if ui.button("Start a Claude session on it").clicked() {
                    *act = Some(TodoAct::Start(id()));
                }
            }
            TodoPlace::Closed => {
                if ui.button("Resume its session").clicked() {
                    *act = Some(TodoAct::Resume(id()));
                }
            }
            _ => {}
        }
        if matches!(place, TodoPlace::Tab | TodoPlace::Closed) && ui.button("Keep it for the folder, not this session").clicked() {
            *act = Some(TodoAct::Unlink(id()));
        }
        if linear.can_send && place != TodoPlace::Done && ui.button("Send to Linear").clicked() {
            *act = Some(TodoAct::SendToLinear(id()));
        }
        if let Some(url) = linear.url
            && ui.button("Open in Linear").clicked()
        {
            *act = Some(TodoAct::OpenInLinear(url.to_string()));
        }
        ui.separator();
        let label = if linear.url.is_some() { "Delete here (the issue stays in Linear)" } else { "Delete" };
        if ui.button(label).clicked() {
            *act = Some(TodoAct::Delete(id()));
        }
    });
}

fn draw_disclosure(painter: &egui::Painter, c: Pos2, open: bool, zoom: f32) {
    let points = if open {
        vec![c + Vec2::new(-3.5, -2.0) * zoom, c + Vec2::new(3.5, -2.0) * zoom, c + Vec2::new(0.0, 2.5) * zoom]
    } else {
        vec![c + Vec2::new(-2.0, -3.5) * zoom, c + Vec2::new(2.5, 0.0) * zoom, c + Vec2::new(-2.0, 3.5) * zoom]
    };
    painter.add(egui::Shape::convex_polygon(points, theme::muted(), Stroke::NONE));
}

/// A git branch: a trunk, and a branch curving off it to the right.
fn draw_branch_icon(painter: &egui::Painter, c: Pos2, zoom: f32, color: Color32) {
    let p = |x: f32, y: f32| c + Vec2::new(x, y) * zoom;
    let stroke = Stroke::new(1.2 * zoom, color);
    let (bottom, top, tip) = (p(-3.0, 4.5), p(-3.0, -4.5), p(3.5, -2.5));
    painter.line_segment([bottom, top], stroke);
    let curve = [tip, p(3.5, 2.0), p(-3.0, 2.0)];
    painter.add(egui::epaint::QuadraticBezierShape::from_points_stroke(curve, false, Color32::TRANSPARENT, stroke));
    for dot in [bottom, top, tip] {
        painter.circle_filled(dot, 1.6 * zoom, color);
    }
}

fn status_icon(tab: &Tab, now: f64) -> (String, Color32) {
    const SPINNER: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
    if tab.editor_running {
        return ("✎".into(), theme::text());
    }
    if !tab.is_claude() {
        return ("$".into(), theme::muted());
    }
    match tab.status {
        _ if !tab.claude_running && tab.kind == TabKind::Shell => ("✻".into(), theme::muted()),
        Some(AgentStatus::Busy) => (SPINNER[(now * 10.0) as usize % SPINNER.len()].into(), theme::busy()),
        // Its turn ended, but work it started is still going: a slower, dimmer spinner.
        _ if tab.backgrounded() => (SPINNER[(now * 4.0) as usize % SPINNER.len()].into(), theme::busy().gamma_multiply(0.55)),
        Some(AgentStatus::NeedsInput) => ("◆".into(), theme::needs_input()),
        Some(AgentStatus::Done) if tab.unseen => ("✓".into(), theme::done()),
        Some(AgentStatus::Ended) => ("✻".into(), theme::muted()),
        _ => ("✻".into(), theme::claude()),
    }
}

/// A link from the terminal, if it's a kind that's safe to hand to `open`.
fn open_link(uri: &str) {
    if !links::openable(uri) {
        return;
    }
    // Tests log the link instead of opening a browser on the user's screen.
    if let Some(log) = std::env::var_os("HUCKIT_OPEN_LOG") {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(log) {
            let _ = writeln!(f, "{uri}");
        }
        return;
    }
    let _ = std::process::Command::new("open").arg(uri).spawn();
}

/// Underlines a ⌘-hovered link, and shows where it goes along the bottom
/// (a marked-up link's text can say anything).
#[allow(clippy::too_many_arguments)]
fn draw_link_hover(
    ui: &egui::Ui,
    painter: &egui::Painter,
    link: &links::Link,
    origin: Pos2,
    metrics: &Metrics,
    display_offset: i32,
    rows: u16,
    area: Rect,
) {
    let ok = links::openable(&link.uri);
    let color = if ok { theme::rgb(theme::palette(12)) } else { theme::muted() };
    for (line, cols) in &link.spans {
        let row = line.0 + display_offset;
        if !(0..rows as i32).contains(&row) {
            continue;
        }
        let y = origin.y + (row + 1) as f32 * metrics.cell_h - 1.0;
        let x0 = origin.x + cols.start as f32 * metrics.cell_w;
        let x1 = origin.x + cols.end as f32 * metrics.cell_w;
        painter.line_segment([Pos2::new(x0, y), Pos2::new(x1, y)], Stroke::new(1.5, color));
    }
    if ok {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    let text = if ok { link.uri.clone() } else { format!("{}   (this kind of link doesn't open)", link.uri) };
    let mut job = egui::text::LayoutJob::single_section(text, egui::TextFormat::simple(FontId::proportional(11.5), theme::text()));
    job.wrap = egui::text::TextWrapping::truncate_at_width(area.width() - 40.0);
    let galley = painter.layout_job(job);
    let bubble = Rect::from_min_size(
        Pos2::new(area.left() + 8.0, area.bottom() - galley.size().y - 18.0),
        galley.size() + Vec2::new(16.0, 8.0),
    );
    painter.rect(bubble, 5.0, theme::sidebar_bg(), Stroke::new(1.0, theme::sidebar_active()), egui::StrokeKind::Inside);
    painter.galley(bubble.min + Vec2::new(8.0, 4.0), galley, theme::text());
}

fn open_url(url: &str) {
    if url.starts_with("https://") {
        let _ = std::process::Command::new("open").arg(url).spawn();
    }
}

/// A small rounded label, left-aligned at `left`. Returns its rect.
fn draw_badge(painter: &egui::Painter, left: Pos2, text: &str, color: Color32, zoom: f32) -> Rect {
    let galley = painter.layout_no_wrap(text.to_string(), FontId::proportional(10.5 * zoom), color);
    let rect = Rect::from_min_size(
        Pos2::new(left.x, left.y - galley.size().y / 2.0 - 2.0 * zoom),
        galley.size() + Vec2::new(12.0, 4.0) * zoom,
    );
    painter.rect_filled(rect, 4.0 * zoom, color.gamma_multiply(0.14));
    painter.galley(rect.min + Vec2::new(6.0, 2.0) * zoom, galley, color);
    rect
}

/// A line count short enough for the diff badge: 950, 9.7k, 12k, 1.2M.
/// Rounded down, so it never claims more than there is.
fn short_count(n: usize) -> String {
    let tenths = |unit: usize| {
        let t = n / (unit / 10);
        if t % 10 == 0 { format!("{}", t / 10) } else { format!("{}.{}", t / 10, t % 10) }
    };
    match n {
        ..1_000 => n.to_string(),
        ..10_000 => format!("{}k", tenths(1_000)),
        ..1_000_000 => format!("{}k", n / 1_000),
        _ => format!("{}M", tenths(1_000_000)),
    }
}

/// What a repo's diff badge stands for.
fn diff_tooltip(stat: DiffStat) -> String {
    let plural = |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
    format!(
        "{} not committed: {} added, {} removed\nClick to see the changes in the editor.",
        plural(stat.files, "file", "files"),
        plural(stat.added, "line", "lines"),
        stat.removed,
    )
}

/// Effort levels shade from muted (low) to warm (max).
fn effort_color(effort: &str) -> Color32 {
    match effort {
        "low" => theme::soft(),
        "medium" => theme::info(),
        "high" => theme::busy(),
        _ => theme::needs_input(),
    }
}

fn unseen_color(tab: &Tab) -> Color32 {
    match tab.status {
        Some(AgentStatus::NeedsInput) => theme::needs_input(),
        Some(AgentStatus::Done) => theme::done(),
        _ => theme::busy(),
    }
}

/// What Claude is doing, in a line: "bash · npm test".
fn describe(a: &Activity) -> String {
    match &a.detail {
        Some(detail) => format!("{} · {detail}", a.kind),
        None => a.kind.clone(),
    }
}

fn tab_tooltip(tab: &Tab) -> String {
    let mut lines = vec![state::tildify(tab.here())];
    if let Some(id) = &tab.claude_session {
        lines.push(format!("session {id}"));
    }
    if let Some(parent) = &tab.forked_from {
        lines.push(format!("forked from {parent}"));
    }
    if let Some(msg) = &tab.status_message {
        lines.push(msg.clone());
    }
    if tab.status == Some(AgentStatus::Busy)
        && let Some(a) = &tab.activity
    {
        lines.push(format!("Now: {}", describe(a)));
    }
    if tab.backgrounded() {
        lines.push("Still going in the background:".into());
        lines.extend(tab.background.iter().map(|a| format!("  {}", describe(a))));
    }
    lines.join("\n")
}

/// Your start folder, while it's still there; your home folder otherwise.
fn start_folder_or_home(start: Option<&Path>) -> PathBuf {
    start.filter(|dir| dir.is_dir()).map(Path::to_path_buf).unwrap_or_else(|| {
        std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| "/".into())
    })
}

fn strip_status_glyph(title: &str) -> &str {
    let title = title.trim();
    match title.split_once(' ') {
        Some((first, rest)) if !first.chars().any(char::is_alphanumeric) => rest.trim(),
        _ => title,
    }
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max - 1).collect();
    out.push('…');
    out
}

/// Hook files from tabs that no longer exist (a crash, or a previous run).
fn prune_old_hook_files(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let day = Duration::from_secs(24 * 3600);
    for entry in entries.flatten() {
        let old = entry.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().unwrap_or_default() > day);
        // Session news left from the last run is old news.
        let news = entry.file_name().to_string_lossy().contains(".inbox.json");
        if old || news {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let mut mono_fallbacks = fonts.families.get(&FontFamily::Monospace).cloned().unwrap_or_default();

    // Menlo is on every Mac and has a real bold. Elsewhere, egui's built-in
    // monospace font is used for both.
    let menlo = std::fs::read("/System/Library/Fonts/Menlo.ttc").ok();
    let mut bold_family = mono_fallbacks.clone();
    if let Some(bytes) = menlo {
        let mut regular = egui::FontData::from_owned(bytes.clone());
        regular.index = 0;
        let mut bold = egui::FontData::from_owned(bytes);
        bold.index = 1;
        fonts.font_data.insert("menlo".into(), Arc::new(regular));
        fonts.font_data.insert("menlo-bold".into(), Arc::new(bold));
        mono_fallbacks.insert(0, "menlo".into());
        bold_family.insert(0, "menlo".into());
        bold_family.insert(0, "menlo-bold".into());
    }
    // Symbols Claude Code uses that Menlo lacks.
    if let Ok(bytes) = std::fs::read("/System/Library/Fonts/Apple Symbols.ttf") {
        fonts.font_data.insert("apple-symbols".into(), Arc::new(egui::FontData::from_owned(bytes)));
        mono_fallbacks.push("apple-symbols".into());
        bold_family.push("apple-symbols".into());
    }
    fonts.families.insert(FontFamily::Monospace, mono_fallbacks);
    fonts.families.insert(FontFamily::Name(render::BOLD_FAMILY.into()), bold_family);
    ctx.set_fonts(fonts);
}

/// Draws `ui`'s widgets and text `zoom` times their normal size.
fn scale_style(ui: &mut egui::Ui, zoom: f32) {
    if zoom == 1.0 {
        return;
    }
    // Whole eighths of a point, so widgets stay on egui's layout grid.
    let s = |v: f32| (v * zoom * 8.0).round() / 8.0;
    let v = |v: Vec2| Vec2::new(s(v.x), s(v.y));
    let style = ui.style_mut();
    for font in style.text_styles.values_mut() {
        font.size *= zoom;
    }
    let spacing = &mut style.spacing;
    spacing.item_spacing = v(spacing.item_spacing);
    spacing.button_padding = v(spacing.button_padding);
    spacing.interact_size = v(spacing.interact_size);
    spacing.icon_width = s(spacing.icon_width);
    spacing.icon_width_inner = s(spacing.icon_width_inner);
    spacing.icon_spacing = s(spacing.icon_spacing);
}

fn setup_style(ctx: &egui::Context) {
    // ⌘= / ⌘- / ⌘0 size each pane on its own (App::zoom), not egui's zoom.
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
    // Both styles: egui switches between them as the appearance changes.
    for (t, visuals) in [(egui::Theme::Dark, egui::Visuals::dark()), (egui::Theme::Light, egui::Visuals::light())] {
        ctx.set_visuals_of(t, visuals);
        ctx.style_mut_of(t, |style| {
            let light = t == egui::Theme::Light;
            style.visuals.panel_fill = theme::rgb(theme::terminal_bg(light));
            // egui draws idle checkboxes, radio buttons and buttons with no
            // outline, at about 1.2:1 against our dialogs. An outline at 3:1
            // makes them findable (WCAG 1.4.11).
            style.visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, theme::border_of(light));
            style.interaction.selectable_labels = false;
            // `.small()` text: hints, version lines, small buttons. egui's 9
            // points is below the 11 Apple gives as the smallest readable
            // size, so 12, like the help text in Preferences.
            if let Some(font) = style.text_styles.get_mut(&egui::TextStyle::Small) {
                font.size = 12.0;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thumbnails_show_the_busiest_lines() {
        let (y, n) = (true, false);
        // An answer at the top, an input box at the bottom: the answer wins.
        assert_eq!(busiest_window(&[y, y, y, n, n, n, n, y], 3), 0);
        // A tie goes to the latest.
        assert_eq!(busiest_window(&[y, n, n, n, y], 2), 3);
        // A window bigger than the screen starts at the top.
        assert_eq!(busiest_window(&[y, n], 5), 0);
    }

    #[test]
    fn diff_badge_counts_stay_short() {
        let cases = [(0, "0"), (999, "999"), (1_000, "1k"), (9_731, "9.7k"), (9_999, "9.9k"), (12_480, "12k"), (999_999, "999k"), (1_250_000, "1.2M")];
        for (n, want) in cases {
            assert_eq!(short_count(n), want, "{n}");
        }
    }
}

/// Where a window of `k` rows starts that holds the most used rows, the
/// latest such window on a tie.
fn busiest_window(used: &[bool], k: usize) -> usize {
    let k = k.clamp(1, used.len().max(1));
    if used.len() <= k {
        return 0;
    }
    let mut count = used[..k].iter().filter(|u| **u).count();
    let (mut best, mut at) = (count, 0);
    for start in 1..=used.len() - k {
        count = count + used[start + k - 1] as usize - used[start - 1] as usize;
        if count >= best {
            (best, at) = (count, start);
        }
    }
    at
}

/// The smallest a thumbnail draws the terminal. Smaller than this the text
/// is only texture, so the thumbnail shows the latest lines instead of the
/// whole screen.
const THUMB_MIN_SCALE: f32 = 0.42;

/// A tab's terminal in `r`, as it is now: the whole screen if it fits at a
/// readable size, otherwise its latest lines from the left edge. The PTY
/// keeps its size; this only paints its grid smaller.
fn paint_thumbnail(tabs: &[Tab], metrics: Option<&Metrics>, ui: &mut egui::Ui, id: u64, r: Rect, alpha: f32) {
    let (Some(tab), Some(m)) = (tabs.iter().find(|t| t.id == id), metrics) else { return };
    let term = tab.session.term.lock();
    let (cols, rows) = (term.columns(), term.screen_lines());
    let size = Vec2::new(cols as f32 * m.cell_w, rows as f32 * m.cell_h) + Vec2::splat(PAD * 2.0);
    let fit = (r.width() / size.x).min(r.height() / size.y).min(1.0);
    let scale = fit.max(THUMB_MIN_SCALE.min(1.0));
    // What part of the screen shows, in the terminal's own points.
    let view = r.size() / scale;
    let top = if scale > fit {
        // The lines with the most on them, the latest on a tie: Claude's
        // last answer rather than the empty space above its input box.
        let grid = term.grid();
        let used: Vec<bool> = (0..rows)
            .map(|line| {
                let row = &grid[Line(line as i32)];
                (0..cols).any(|c| !matches!(row[Column(c)].c, ' ' | '\0'))
            })
            .collect();
        let start = busiest_window(&used, (view.y / m.cell_h).floor() as usize);
        (start as f32 * m.cell_h).clamp(0.0, (size.y - view.y).max(0.0))
    } else {
        0.0
    };
    let shown = (size * scale).min(r.size());
    let corner = Pos2::new(if scale > fit { r.left() } else { r.center().x - shown.x / 2.0 }, r.top());
    let transform = egui::emath::TSTransform::new(corner.to_vec2() - Vec2::new(0.0, top * scale), scale);
    ui.with_visual_transform(transform, |ui| {
        let mut painter = ui.painter().clone();
        painter.set_clip_rect(Rect::from_min_size(Pos2::new(0.0, top), view.min(size)));
        painter.set_opacity(alpha);
        let frame = render::Frame { painter: &painter, origin: Pos2::new(PAD, PAD), metrics: m, focused: false };
        render::paint(&frame, &term);
    });
}
