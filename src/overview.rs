//! The overview (⌘B): ASCII art over a grid of tiles showing which Claude
//! sessions are waiting on you (longest first), which are working, the ones
//! you used most recently, and each project at a glance. It also opens by
//! itself after a while with no input (`idle_after`), so coming back to the
//! window shows where everything stands.
//!
//! `App` hands over plain `Item`s and `Folder`s built from its tabs; the
//! ranking here doesn't know about tabs, so it can be tested on its own.

use std::time::{Duration, Instant, SystemTime};

use eframe::egui::{
    self, Align2, Color32, Event, FontId, Key, Modifiers, Order, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2,
};

use crate::theme;

/// How many minutes without a key, click or pointer move before it opens by
/// itself, unless Preferences says otherwise.
pub const IDLE_MINUTES: u32 = 10;

/// The waits Preferences offers, in minutes.
pub const IDLE_CHOICES: [u32; 7] = [1, 2, 5, 10, 15, 30, 60];

/// `minutes`, or `HUCKIT_IDLE_SECS` seconds, for testing.
pub fn idle_after(minutes: u32) -> Duration {
    std::env::var("HUCKIT_IDLE_SECS")
        .ok()
        .and_then(|s| s.parse().ok())
        .map(Duration::from_secs)
        .unwrap_or(Duration::from_secs(minutes.max(1) as u64 * 60))
}

/// "1 minute", "10 minutes".
pub fn minutes_label(minutes: u32) -> String {
    if minutes == 1 { "1 minute".into() } else { format!("{minutes} minutes") }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    Working,
    /// Its turn is over, but work it started is still going.
    Background,
    NeedsInput,
    Done,
    Idle,
    /// Claude exited; the tab is a shell again.
    Ended,
}

impl State {
    pub fn waiting(self) -> bool {
        matches!(self, State::NeedsInput | State::Done)
    }

    pub fn working(self) -> bool {
        matches!(self, State::Working | State::Background)
    }

    fn color(self) -> Color32 {
        match self {
            State::Working => theme::busy(),
            State::Background => theme::busy().gamma_multiply(0.55),
            State::NeedsInput => theme::needs_input(),
            State::Done => theme::done(),
            State::Idle => theme::claude(),
            State::Ended => theme::muted(),
        }
    }

    fn glyph(self, now: f64) -> &'static str {
        const SPINNER: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
        match self {
            State::Working => SPINNER[(now * 10.0) as usize % SPINNER.len()],
            State::Background => SPINNER[(now * 4.0) as usize % SPINNER.len()],
            State::NeedsInput => "◆",
            State::Done => "✓",
            State::Idle | State::Ended => "✻",
        }
    }
}

/// One Claude tab.
pub struct Item {
    pub id: u64,
    pub label: String,
    /// The sidebar folder's name.
    pub folder: String,
    pub state: State,
    /// Since when it has been waiting on you, while it is.
    pub waiting_since: Option<SystemTime>,
    /// When it last did something: started or finished a turn, or asked.
    pub active_at: Option<SystemTime>,
    /// When its current (or latest) turn began.
    pub busy_since: Option<SystemTime>,
    /// It finished or asked while you were elsewhere, and you haven't opened
    /// it since.
    pub unseen: bool,
    /// It's asking for something, such as a permission, and stays listed
    /// until you answer.
    pub asking: bool,
    /// The latest thing you asked it.
    pub prompt: Option<String>,
    /// What it's doing now ("bash", "2 agents"), or what it's asking.
    pub detail: Option<String>,
}

/// One sidebar folder.
pub struct Folder {
    pub name: String,
    /// Each Claude session in it.
    pub states: Vec<State>,
    pub shells: usize,
    /// The tab to go to: the last one used there.
    pub tab: Option<u64>,
}

pub struct Board {
    pub items: Vec<Item>,
    pub folders: Vec<Folder>,
}

/// Sessions waiting on you, the longest wait first.
pub fn waiting(items: &[Item]) -> Vec<&Item> {
    let mut list: Vec<&Item> = items.iter().filter(|i| i.state.waiting()).collect();
    // None (no time known) sorts last.
    list.sort_by_key(|i| (i.waiting_since.is_none(), i.waiting_since));
    list
}

/// Sessions working now, the most recently started first.
pub fn working(items: &[Item]) -> Vec<&Item> {
    let mut list: Vec<&Item> = items.iter().filter(|i| i.state.working()).collect();
    list.sort_by_key(|i| std::cmp::Reverse(i.active_at));
    list
}

/// The fleet panel's NEEDS YOU: sessions whose turn is over, the longest
/// wait first. That includes one that left work in the background; its turn
/// is still over, and Claude is back at its prompt. Opening a finished one
/// clears it; one that's asking stays until you answer.
pub fn needs_you(items: &[Item]) -> Vec<&Item> {
    let mut list: Vec<&Item> = items
        .iter()
        .filter(|i| i.state.waiting() || i.state == State::Background)
        .filter(|i| i.unseen || i.asking)
        .collect();
    list.sort_by_key(|i| (i.waiting_since.is_none(), i.waiting_since));
    list
}

/// The fleet panel's RUNNING: sessions in the middle of a turn, the
/// longest-running first. Its order doesn't shuffle as tools come and go.
pub fn running(items: &[Item]) -> Vec<&Item> {
    let mut list: Vec<&Item> = items.iter().filter(|i| i.state == State::Working).collect();
    list.sort_by_key(|i| (i.busy_since.is_none(), i.busy_since));
    list
}

/// Every session, the most recently active first.
pub fn recent(items: &[Item]) -> Vec<&Item> {
    let mut list: Vec<&Item> = items.iter().collect();
    list.sort_by_key(|i| std::cmp::Reverse(i.active_at));
    list
}

/// "now", "4m", "1h 20m", "3d".
pub fn age(d: Duration) -> String {
    let m = d.as_secs() / 60;
    match m {
        0 => "now".into(),
        1..=59 => format!("{m}m"),
        60..=599 if !m.is_multiple_of(60) => format!("{}h {}m", m / 60, m % 60),
        60..=1439 => format!("{}h", m / 60),
        _ => format!("{}d", m / 1440),
    }
}

/// For the fleet panel, which ticks: "12s" under a minute, then as `age`.
pub fn short_age(d: Duration) -> String {
    if d.as_secs() < 60 { format!("{}s", d.as_secs()) } else { age(d) }
}

fn since(t: Option<SystemTime>, now: SystemTime) -> Option<String> {
    t.map(|t| age(now.duration_since(t).unwrap_or_default()))
}

/// The open overview.
pub struct View {
    /// The keyboard's row, counted across every list in the order drawn.
    selected: usize,
    /// How many rows were drawn last frame.
    rows: usize,
    /// When input last came, if it opened because of the wait.
    pub away_since: Option<Instant>,
    /// `ctx` time when it opened, for the art's shimmer.
    opened: Option<f64>,
}

impl View {
    pub fn new(away_since: Option<Instant>) -> View {
        View { selected: 0, rows: 0, away_since, opened: None }
    }

    /// For the snapshot text.
    pub fn describe(&self) -> String {
        format!("selected={} rows={} idle={}", self.selected, self.rows, self.away_since.is_some())
    }
}

pub enum Outcome {
    Open,
    Close,
    /// Go to this tab.
    Go(u64),
}

const GAP: f32 = 12.0;
const ROW: f32 = 42.0;
const SHIMMER_FOR: f64 = 2.6;

/// Six rows of "HUCKIT" in block letters, each letter its own columns.
const LETTERS: [[&str; 6]; 6] = [
    ["██╗  ██╗", "██║  ██║", "███████║", "██╔══██║", "██║  ██║", "╚═╝  ╚═╝"],
    ["██╗   ██╗", "██║   ██║", "██║   ██║", "██║   ██║", "╚██████╔╝", " ╚═════╝ "],
    [" ██████╗", "██╔════╝", "██║     ", "██║     ", "╚██████╗", " ╚═════╝"],
    ["██╗  ██╗", "██║ ██╔╝", "█████╔╝ ", "██╔═██╗ ", "██║  ██╗", "╚═╝  ╚═╝"],
    ["██╗", "██║", "██║", "██║", "██║", "╚═╝"],
    ["████████╗", "╚══██╔══╝", "   ██║   ", "   ██║   ", "   ██║   ", "   ╚═╝   "],
];

pub fn art() -> Vec<String> {
    (0..6).map(|row| LETTERS.iter().map(|l| l[row]).collect::<Vec<_>>().join("")).collect()
}

/// Draws the overview over the whole window, and acts on its keys.
pub fn show(ctx: &egui::Context, view: &mut View, board: &Board) -> Outcome {
    let now = ctx.input(|i| i.time);
    let opened = *view.opened.get_or_insert(now);
    let (escape, up, down, enter, other) = ctx.input_mut(|i| {
        let escape = i.consume_key(Modifiers::NONE, Key::Escape);
        let up = i.consume_key(Modifiers::NONE, Key::ArrowUp) || i.consume_key(Modifiers::SHIFT, Key::Tab);
        let down = i.consume_key(Modifiers::NONE, Key::ArrowDown) || i.consume_key(Modifiers::NONE, Key::Tab);
        let enter = i.consume_key(Modifiers::NONE, Key::Enter);
        // Any other key, without ⌘, puts it away, like a screen saver.
        let other = i.events.iter().any(|e| matches!(e, Event::Key { pressed: true, modifiers, .. } if !modifiers.mac_cmd && !modifiers.command));
        (escape, up, down, enter, other)
    });
    if escape || other {
        return Outcome::Close;
    }
    if view.rows > 0 {
        if up {
            view.selected = (view.selected + view.rows - 1) % view.rows;
        }
        if down {
            view.selected = (view.selected + 1) % view.rows;
        }
        view.selected = view.selected.min(view.rows - 1);
    }

    let screen = ctx.content_rect();
    let mut outcome = Outcome::Open;
    egui::Area::new(egui::Id::unique("overview"))
        .order(Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            // Not focusable (Sense::click() would be), and nothing behind
            // the overview can take focus either.
            let (full, backdrop) = ui.allocate_exact_size(screen.size(), Sense::CLICK);
            ui.memory_mut(|m| m.set_modal_layer(ui.layer_id()));
            ui.painter().rect_filled(full, 0.0, theme::rgb(theme::bg()));
            if backdrop.clicked() {
                outcome = Outcome::Close;
            }

            let width = (full.width() - 48.0).clamp(200.0, 1120.0);
            // Below the traffic lights.
            let top = full.top() + 34.0;
            let column = Rect::from_min_max(
                Pos2::new(full.center().x - width / 2.0, top),
                Pos2::new(full.center().x + width / 2.0, full.bottom() - 30.0),
            );

            let mut cursor = column.top();
            let painter = ui.painter().clone();
            let compact = full.height() < 560.0 || width < 420.0;
            cursor = header(&painter, column, cursor, compact, now - opened);
            if now - opened < SHIMMER_FOR {
                ui.ctx().request_repaint_after(Duration::from_millis(33));
            }
            cursor = summary(&painter, column, cursor, board, view.away_since);

            let grid = Rect::from_min_max(Pos2::new(column.left(), cursor + 14.0), column.max);
            let mut rows = Rows { list: Vec::new(), selected: view.selected, go: None, now, wall: SystemTime::now() };
            ui.scope_builder(egui::UiBuilder::new().max_rect(grid), |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    tiles(ui, board, &mut rows);
                });
            });
            view.rows = rows.list.len();
            if enter && let Some(id) = rows.list.get(view.selected) {
                outcome = Outcome::Go(*id);
            }
            if let Some(id) = rows.go {
                outcome = Outcome::Go(id);
            }

            painter.text(
                Pos2::new(full.center().x, full.bottom() - 15.0),
                Align2::CENTER_CENTER,
                "click a session to go to it  ·  ↑ ↓ and Enter  ·  any other key closes  ·  ⌘B any time",
                FontId::proportional(11.5),
                theme::muted(),
            );
        });
    if matches!(outcome, Outcome::Open) && board.items.iter().any(|i| i.state.working()) {
        ctx.request_repaint_after(Duration::from_millis(120));
    }
    outcome
}

/// The art, or just the name in a short window. Returns where it ends.
fn header(painter: &egui::Painter, column: Rect, top: f32, compact: bool, shown_for: f64) -> f32 {
    if compact {
        painter.text(
            Pos2::new(column.center().x, top + 14.0),
            Align2::CENTER_CENTER,
            "H U C K I T",
            FontId::monospace(20.0),
            theme::claude(),
        );
        return top + 30.0;
    }
    // Drawn as shapes, not text: a font's block glyphs don't fill the line,
    // so the letters would come out as bricks with gaps.
    let lines = art();
    let cols = lines[0].chars().count();
    let cell = Vec2::new(if column.width() >= 560.0 { 10.0 } else { 8.0 }, 0.0);
    let cell = Vec2::new(cell.x, cell.x * 2.0);
    let left = (column.center().x - cols as f32 * cell.x / 2.0).round();
    // A light sweeps across once as it opens.
    let band = shown_for * 34.0 - 8.0;
    for (r, line) in lines.iter().enumerate() {
        for (c, ch) in line.chars().enumerate() {
            if ch == ' ' {
                continue;
            }
            let t = c as f32 / (cols - 1) as f32;
            let mut color = lerp(theme::claude(), theme::busy(), t);
            let d = ((c as f64 + r as f64 * 0.6) - band).abs();
            if d < 5.0 {
                color = lerp(color, theme::strong(), ((1.0 - d / 5.0) * 0.8) as f32);
            }
            let cell_rect = Rect::from_min_size(Pos2::new(left + c as f32 * cell.x, top + r as f32 * cell.y), cell);
            if ch == '█' {
                painter.rect_filled(cell_rect, 0.0, color);
                continue;
            }
            // The shadow: thin lines from the cell's middle out to the sides
            // the box-drawing character joins.
            let (l, rt, u, dn) = match ch {
                '═' => (true, true, false, false),
                '║' => (false, false, true, true),
                '╗' => (true, false, false, true),
                '╔' => (false, true, false, true),
                '╝' => (true, false, true, false),
                '╚' => (false, true, true, false),
                _ => (false, false, false, false),
            };
            let c0 = cell_rect.center();
            let stroke = Stroke::new(1.0, color.gamma_multiply(0.5));
            for (on, end) in [
                (l, Pos2::new(cell_rect.left(), c0.y)),
                (rt, Pos2::new(cell_rect.right(), c0.y)),
                (u, Pos2::new(c0.x, cell_rect.top())),
                (dn, Pos2::new(c0.x, cell_rect.bottom())),
            ] {
                if on {
                    painter.line_segment([c0, end], stroke);
                }
            }
        }
    }
    top + 6.0 * cell.y + 6.0
}

/// The clock, how long you've been away, and the counts.
fn summary(painter: &egui::Painter, column: Rect, top: f32, board: &Board, away: Option<Instant>) -> f32 {
    let waiting = board.items.iter().filter(|i| i.state.waiting()).count();
    let working = board.items.iter().filter(|i| i.state.working()).count();
    let mut parts = vec![clock()];
    if let Some(at) = away.filter(|at| at.elapsed() >= Duration::from_secs(60)) {
        parts.push(format!("away {}", age(at.elapsed())));
    }
    parts.push(match waiting {
        0 => "nothing waiting on you".into(),
        1 => "1 waiting on you".into(),
        n => format!("{n} waiting on you"),
    });
    if working > 0 {
        parts.push(format!("{working} working"));
    }
    painter.text(
        Pos2::new(column.center().x, top + 12.0),
        Align2::CENTER_CENTER,
        parts.join("   ·   "),
        FontId::proportional(13.0),
        theme::muted(),
    );
    top + 24.0
}

/// "Monday 14:05", in local time.
fn clock() -> String {
    const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let t = unsafe { libc::time(std::ptr::null_mut()) };
    unsafe { libc::localtime_r(&t, &mut tm) };
    format!("{} {:02}:{:02}", DAYS[tm.tm_wday.clamp(0, 6) as usize], tm.tm_hour, tm.tm_min)
}

/// The clickable rows drawn this frame, in order, for the keyboard.
struct Rows {
    list: Vec<u64>,
    selected: usize,
    go: Option<u64>,
    now: f64,
    wall: SystemTime,
}

/// The bento: big "waiting" tile, glance and working beside it, then
/// projects and recent. One column when narrow.
fn tiles(ui: &mut egui::Ui, board: &Board, rows: &mut Rows) {
    let area = ui.available_rect_before_wrap();
    let w = area.width();
    let wide = w >= 760.0;
    let waiting = waiting(&board.items);
    let working = working(&board.items);
    let recent = recent(&board.items);

    let rects: [Rect; 5] = if wide {
        let col = (w - 2.0 * GAP) / 3.0;
        let h = area.height().max(440.0);
        let r0 = ((h - 2.0 * GAP) * 0.27).max(118.0);
        let r1 = ((h - 2.0 * GAP) * 0.33).max(150.0);
        let r2 = (h - 2.0 * GAP - r0 - r1).max(180.0);
        let x = |c: f32| area.left() + c * (col + GAP);
        let y0 = area.top();
        let y1 = y0 + r0 + GAP;
        let y2 = y1 + r1 + GAP;
        [
            Rect::from_min_size(Pos2::new(x(0.0), y0), Vec2::new(2.0 * col + GAP, r0 + GAP + r1)),
            Rect::from_min_size(Pos2::new(x(2.0), y0), Vec2::new(col, r0)),
            Rect::from_min_size(Pos2::new(x(2.0), y1), Vec2::new(col, r1)),
            Rect::from_min_size(Pos2::new(x(0.0), y2), Vec2::new(col, r2)),
            Rect::from_min_size(Pos2::new(x(1.0), y2), Vec2::new(2.0 * col + GAP, r2)),
        ]
    } else {
        // Glance first, then the lists.
        let heights = [62.0 + ROW * waiting.len().clamp(1, 5) as f32, 104.0, 62.0 + ROW * working.len().clamp(1, 3) as f32, 62.0 + 24.0 * board.folders.len().clamp(1, 6) as f32, 62.0 + ROW * recent.len().clamp(1, 6) as f32];
        let order = [1, 0, 2, 4, 3];
        let mut rects = [Rect::NOTHING; 5];
        let mut y = area.top();
        for i in order {
            rects[i] = Rect::from_min_size(Pos2::new(area.left(), y), Vec2::new(w, heights[i]));
            y += heights[i] + GAP;
        }
        rects
    };
    let bottom = rects.iter().map(|r| r.bottom()).fold(area.top(), f32::max);
    ui.allocate_rect(Rect::from_min_max(area.min, Pos2::new(area.right(), bottom)), Sense::hover());

    // In the keyboard's order: what needs you, what's going, then the rest.
    let inner = tile(ui, rects[0], "Waiting on you", theme::needs_input(), "longest first", waiting.len());
    list(ui, inner, &waiting, rows, "waiting", "Nothing's waiting on you.", |item, wall| {
        since(item.waiting_since, wall)
    });
    let inner = tile(ui, rects[2], "Working now", theme::busy(), "", working.len());
    list(ui, inner, &working, rows, "working", "Nothing running.", |item, _| item.detail.clone());
    let inner = tile(ui, rects[4], "Recent sessions", theme::claude(), "latest first", recent.len());
    list(ui, inner, &recent, rows, "recent", "No Claude sessions yet. ⌘E starts one.", |item, wall| {
        since(item.active_at, wall)
    });
    let inner = tile(ui, rects[3], "Projects", theme::text(), "", board.folders.len());
    projects(ui, inner, &board.folders, rows);
    let inner = tile(ui, rects[1], "At a glance", theme::done(), "", 0);
    glance(ui, inner, board);
}

/// A tile's frame and title. Returns the room inside for its contents.
fn tile(ui: &mut egui::Ui, rect: Rect, title: &str, accent: Color32, note: &str, count: usize) -> Rect {
    // Takes clicks on the tile, so they don't close the overview.
    ui.interact(rect, ui.scope_id().with(("tile", title)), Sense::click());
    let painter = ui.painter();
    painter.rect(rect, 12.0, theme::sidebar_bg(), Stroke::new(1.0, theme::sidebar_active()), StrokeKind::Inside);
    let y = rect.top() + 20.0;
    painter.circle_filled(Pos2::new(rect.left() + 19.0, y), 3.5, accent);
    let title_rect = painter.text(
        Pos2::new(rect.left() + 30.0, y),
        Align2::LEFT_CENTER,
        title,
        FontId::proportional(13.5),
        theme::text(),
    );
    if count > 0 {
        painter.text(
            Pos2::new(title_rect.right() + 8.0, y),
            Align2::LEFT_CENTER,
            count.to_string(),
            FontId::proportional(12.0),
            accent,
        );
    }
    if !note.is_empty() {
        painter.text(Pos2::new(rect.right() - 16.0, y), Align2::RIGHT_CENTER, note, FontId::proportional(11.0), theme::muted());
    }
    Rect::from_min_max(Pos2::new(rect.left() + 8.0, rect.top() + 38.0), Pos2::new(rect.right() - 8.0, rect.bottom() - 8.0))
}

/// Sessions as rows: glyph, name and `right` on top, folder and the last
/// prompt under. "+ N more" when they don't all fit.
fn list(
    ui: &mut egui::Ui,
    inner: Rect,
    items: &[&Item],
    rows: &mut Rows,
    key: &str,
    empty: &str,
    right: impl Fn(&Item, SystemTime) -> Option<String>,
) {
    if items.is_empty() {
        ui.painter().text(inner.center(), Align2::CENTER_CENTER, empty, FontId::proportional(13.0), theme::muted());
        return;
    }
    let fit = ((inner.height() / ROW).floor() as usize).max(1);
    let shown = if items.len() > fit { fit.saturating_sub(1).max(1) } else { items.len() };
    for (n, item) in items.iter().take(shown).enumerate() {
        let rect = Rect::from_min_size(Pos2::new(inner.left(), inner.top() + n as f32 * ROW), Vec2::new(inner.width(), ROW - 2.0));
        let resp = row(ui, rect, ui.scope_id().with((key, n)), item.id, rows);
        let painter = ui.painter();
        let x = rect.left() + 10.0;
        let y1 = rect.top() + 13.0;
        let y2 = rect.top() + 30.0;
        painter.text(Pos2::new(x + 6.0, y1), Align2::CENTER_CENTER, item.state.glyph(rows.now), FontId::monospace(13.0), item.state.color());
        let mut room = rect.right() - 10.0 - (x + 20.0);
        if let Some(text) = right(item, rows.wall) {
            let r = text_in(painter, Pos2::new(rect.right() - 10.0, y1), Align2::RIGHT_CENTER, &text, 12.0, theme::muted(), room * 0.4);
            room -= r.width() + 10.0;
        }
        let color = if resp.hovered() { theme::strong() } else { theme::text() };
        text_in(painter, Pos2::new(x + 20.0, y1), Align2::LEFT_CENTER, &item.label, 13.5, color, room);
        let under = match &item.prompt {
            Some(p) => format!("{}  ·  {}", item.folder, p.split_whitespace().collect::<Vec<_>>().join(" ")),
            None => item.folder.clone(),
        };
        text_in(painter, Pos2::new(x + 20.0, y2), Align2::LEFT_CENTER, &under, 12.0, theme::muted(), rect.right() - 10.0 - (x + 20.0));
    }
    if items.len() > shown {
        let y = inner.top() + shown as f32 * ROW + 12.0;
        ui.painter().text(
            Pos2::new(inner.left() + 30.0, y),
            Align2::LEFT_CENTER,
            format!("+ {} more", items.len() - shown),
            FontId::proportional(12.0),
            theme::muted(),
        );
    }
}

/// A clickable row: hover and keyboard highlight, and a click goes there.
fn row(ui: &mut egui::Ui, rect: Rect, id: egui::Id, tab: u64, rows: &mut Rows) -> egui::Response {
    let index = rows.list.len();
    rows.list.push(tab);
    let resp = ui.interact(rect, id, Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    if index == rows.selected {
        ui.painter().rect_filled(rect, 7.0, theme::sidebar_active());
    } else if resp.hovered() {
        ui.painter().rect_filled(rect, 7.0, theme::sidebar_hover());
    }
    if resp.clicked() {
        rows.go = Some(tab);
    }
    resp
}

/// Each folder: its name, a dot per Claude session in its color, and shells.
fn projects(ui: &mut egui::Ui, inner: Rect, folders: &[Folder], rows: &mut Rows) {
    const H: f32 = 24.0;
    let fit = ((inner.height() / H).floor() as usize).max(1);
    for (n, folder) in folders.iter().take(fit).enumerate() {
        let rect = Rect::from_min_size(Pos2::new(inner.left(), inner.top() + n as f32 * H), Vec2::new(inner.width(), H - 2.0));
        let y = rect.center().y;
        if let Some(tab) = folder.tab {
            row(ui, rect, ui.scope_id().with(("folder", n)), tab, rows);
        }
        let painter = ui.painter();
        let mut x = rect.right() - 10.0;
        if folder.shells > 0 {
            let r = painter.text(Pos2::new(x, y), Align2::RIGHT_CENTER, format!("{} $", folder.shells), FontId::monospace(11.0), theme::muted());
            x = r.left() - 8.0;
        }
        for state in folder.states.iter().rev().take(12) {
            painter.circle_filled(Pos2::new(x - 4.0, y), 4.0, state.color());
            x -= 11.0;
        }
        let room = x - (rect.left() + 10.0) - 6.0;
        text_in(painter, Pos2::new(rect.left() + 10.0, y), Align2::LEFT_CENTER, &folder.name, 13.0, theme::text(), room);
    }
}

/// Four big numbers.
fn glance(ui: &mut egui::Ui, inner: Rect, board: &Board) {
    let count = |f: fn(State) -> bool| board.items.iter().filter(|i| f(i.state)).count();
    let stats = [
        (count(State::waiting), "waiting", theme::needs_input()),
        (count(State::working), "working", theme::busy()),
        (board.items.iter().filter(|i| i.state != State::Ended).count(), "sessions", theme::claude()),
        (board.folders.len(), "projects", theme::text()),
    ];
    let painter = ui.painter();
    let per_row = if inner.width() >= 300.0 { 4 } else { 2 };
    let cell = Vec2::new(inner.width() / per_row as f32, (inner.height() / (4 / per_row) as f32).min(70.0));
    for (n, (value, label, color)) in stats.iter().enumerate() {
        let min = inner.min + Vec2::new((n % per_row) as f32 * cell.x, (n / per_row) as f32 * cell.y);
        let c = Rect::from_min_size(min, cell).center();
        painter.text(c - Vec2::new(0.0, 8.0), Align2::CENTER_CENTER, value.to_string(), FontId::proportional(26.0), *color);
        painter.text(c + Vec2::new(0.0, 16.0), Align2::CENTER_CENTER, *label, FontId::proportional(11.5), theme::muted());
    }
}

/// Text cut short with "…" to fit `max` points.
fn text_in(painter: &egui::Painter, pos: Pos2, align: Align2, text: &str, size: f32, color: Color32, max: f32) -> Rect {
    let mut job = egui::text::LayoutJob::single_section(text.to_string(), egui::TextFormat::simple(FontId::proportional(size), color));
    job.wrap = egui::text::TextWrapping::truncate_at_width(max.max(10.0));
    let galley = painter.layout_job(job);
    let rect = align.anchor_size(pos, galley.size());
    painter.galley(rect.min, galley, color);
    rect
}

fn lerp(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(mix(a.r(), b.r()), mix(a.g(), b.g()), mix(a.b(), b.b()))
}

/// A 2×2 grid, for the header button.
pub fn draw_icon(painter: &egui::Painter, center: Pos2, color: Color32) {
    for (dx, dy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        let c = center + Vec2::new(dx * 3.25, dy * 3.25);
        painter.rect_stroke(Rect::from_center_size(c, Vec2::splat(5.0)), 1.5, Stroke::new(1.2, color), StrokeKind::Inside);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: u64, state: State, waiting: Option<u64>, active: Option<u64>) -> Item {
        let at = |s: u64| SystemTime::UNIX_EPOCH + Duration::from_secs(s);
        Item {
            id,
            label: format!("tab {id}"),
            folder: "f".into(),
            state,
            waiting_since: waiting.map(at),
            active_at: active.map(at),
            busy_since: None,
            unseen: true,
            asking: false,
            prompt: None,
            detail: None,
        }
    }

    #[test]
    fn art_rows_line_up() {
        let lines = art();
        let width = lines[0].chars().count();
        assert!(lines.iter().all(|l| l.chars().count() == width), "{lines:#?}");
        for letter in LETTERS {
            let w = letter[0].chars().count();
            assert!(letter.iter().all(|r| r.chars().count() == w), "{letter:?}");
        }
    }

    #[test]
    fn waiting_is_longest_first() {
        let items = vec![
            item(1, State::Done, Some(300), Some(300)),
            item(2, State::NeedsInput, Some(100), Some(100)),
            item(3, State::Working, None, Some(400)),
            item(4, State::Done, None, None),
        ];
        let ids: Vec<u64> = waiting(&items).iter().map(|i| i.id).collect();
        assert_eq!(ids, [2, 1, 4]);
        let ids: Vec<u64> = working(&items).iter().map(|i| i.id).collect();
        assert_eq!(ids, [3]);
        let ids: Vec<u64> = recent(&items).iter().map(|i| i.id).collect();
        assert_eq!(ids, [3, 1, 2, 4]);
    }

    #[test]
    fn running_is_longest_first() {
        let at = |s: u64| Some(SystemTime::UNIX_EPOCH + Duration::from_secs(s));
        let mut items = vec![
            item(1, State::Working, None, Some(900)),
            item(2, State::Background, None, Some(100)),
            item(3, State::Working, None, Some(500)),
            item(4, State::Done, Some(50), Some(50)),
        ];
        items[0].busy_since = at(200);
        items[1].busy_since = at(50);
        items[2].busy_since = None;
        let ids: Vec<u64> = running(&items).iter().map(|i| i.id).collect();
        assert_eq!(ids, [1, 3]);
        // A turn that's over is waiting on you, background work or not.
        items[1].waiting_since = at(60);
        let ids: Vec<u64> = needs_you(&items).iter().map(|i| i.id).collect();
        assert_eq!(ids, [4, 2]);
        // Opened since: gone, unless it's asking for something.
        items[3].unseen = false;
        let ids: Vec<u64> = needs_you(&items).iter().map(|i| i.id).collect();
        assert_eq!(ids, [2]);
        items[3].asking = true;
        let ids: Vec<u64> = needs_you(&items).iter().map(|i| i.id).collect();
        assert_eq!(ids, [4, 2]);
        assert_eq!(short_age(Duration::from_secs(12)), "12s");
        assert_eq!(short_age(Duration::from_secs(240)), "4m");
    }

    #[test]
    fn ages_read_short() {
        let m = |m: u64| Duration::from_secs(m * 60);
        assert_eq!(age(Duration::from_secs(30)), "now");
        assert_eq!(age(m(4)), "4m");
        assert_eq!(age(m(80)), "1h 20m");
        assert_eq!(age(m(120)), "2h");
        assert_eq!(age(m(11 * 60 + 5)), "11h");
        assert_eq!(age(m(3 * 1440)), "3d");
    }
}
