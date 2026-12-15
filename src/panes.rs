//! Tabs as panes, the way an OS treats windows.
//!
//! - Desk mode (⌘\): the sidebar goes away, the pane sits in a window frame
//!   on the desk, and the top bar lists every pane, like a dock.
//! - The switcher (hold ⌃, tap Tab): every pane as a card, the one you used
//!   last first, as ⌘Tab does for apps. Letting go of ⌃ goes to the chosen
//!   one, so a quick ⌃Tab flips between the last two.
//! - The launchpad (⌘L): every pane as a live square. Click one to zoom into
//!   it, or drag it to a new place.
//!
//! `App` hands over plain `Card`s and paints each live picture itself (a
//! `Thumb`), so the ordering here can be tested on its own.

use std::time::Duration;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, Event, FontId, Key, Modifiers, Order, Pos2, Rect, Sense, Stroke, StrokeKind,
    Vec2, epaint::Shadow,
};

use crate::theme;

/// One pane, as the switcher, the launchpad and the dock show it.
pub struct Card {
    pub id: u64,
    pub label: String,
    /// The sidebar folder's name.
    pub folder: String,
    /// The status icon, as in the sidebar.
    pub glyph: String,
    pub color: Color32,
    /// What it's doing or asking, if anything.
    pub detail: Option<String>,
}

/// Paints tab `id`'s terminal, scaled to fit the rect, at this opacity.
pub type Thumb<'a> = dyn FnMut(&mut egui::Ui, u64, Rect, f32) + 'a;

pub enum Outcome {
    Open,
    Close,
    /// Go to this tab.
    Go(u64),
    /// Move this tab to that place in the launchpad's order.
    Move { id: u64, to: usize },
}

// ---- ordering ------------------------------------------------------------

/// Puts `id` at the front of the most-recently-used list.
pub fn touch(recent: &mut Vec<u64>, id: u64) {
    recent.retain(|r| *r != id);
    recent.insert(0, id);
}

/// The switcher's order: the most recently used first, then any tab not
/// used yet, in `ids` order. Ids that are gone are dropped.
pub fn recent_first(recent: &[u64], ids: &[u64]) -> Vec<u64> {
    let mut order: Vec<u64> = recent.iter().copied().filter(|id| ids.contains(id)).collect();
    order.extend(ids.iter().copied().filter(|id| !recent.contains(id)));
    order
}

/// Moves the item at `from` so that it ends up at `to`.
pub fn move_to<T>(list: &mut Vec<T>, from: usize, to: usize) {
    if from >= list.len() {
        return;
    }
    let item = list.remove(from);
    list.insert(to.min(list.len()), item);
}

const MIN_TILE: f32 = 96.0;
const MAX_TILE: f32 = 300.0;
const CAPTION: f32 = 40.0;
const GAP: f32 = 28.0;

/// How many columns, and how big a square, fit `n` tiles (each with its
/// caption under it) best in `area`.
pub fn grid(n: usize, area: Vec2) -> (usize, f32) {
    let n = n.max(1);
    let mut best = (n, 0.0f32);
    for cols in 1..=n {
        let rows = n.div_ceil(cols);
        let w = (area.x - GAP * (cols as f32 - 1.0)) / cols as f32;
        let h = (area.y - GAP * (rows as f32 - 1.0)) / rows as f32 - CAPTION;
        let side = w.min(h).min(MAX_TILE);
        if side > best.1 {
            best = (cols, side);
        }
    }
    (best.0, best.1.max(MIN_TILE))
}

/// The slot nearest `p`, for a tile being dragged.
fn slot_at(p: Pos2, origin: Pos2, cols: usize, side: f32, n: usize) -> usize {
    let col = ((p.x - origin.x + GAP / 2.0) / (side + GAP)).floor().clamp(0.0, cols as f32 - 1.0) as usize;
    let row = ((p.y - origin.y + GAP / 2.0) / (side + CAPTION + GAP)).floor().max(0.0) as usize;
    (row * cols + col).min(n.saturating_sub(1))
}

fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

fn lerp_rect(a: Rect, b: Rect, t: f32) -> Rect {
    Rect::from_min_max(a.min.lerp(b.min, t), a.max.lerp(b.max, t))
}

fn presses(ctx: &egui::Context) -> Vec<(Key, Modifiers)> {
    ctx.input(|i| {
        i.events
            .iter()
            .filter_map(|e| match e {
                Event::Key { key, pressed: true, modifiers, .. } => Some((*key, *modifiers)),
                _ => None,
            })
            .collect()
    })
}

fn fit(painter: &egui::Painter, text: &str, font: FontId, max: f32) -> String {
    let width = |s: &str| painter.layout_no_wrap(s.to_string(), font.clone(), Color32::WHITE).size().x;
    if width(text) <= max {
        return text.to_string();
    }
    let mut chars: Vec<char> = text.chars().collect();
    while !chars.is_empty() {
        chars.pop();
        let s: String = chars.iter().collect::<String>() + "…";
        if width(&s) <= max {
            return s;
        }
    }
    String::new()
}

// ---- desk mode -----------------------------------------------------------

/// Height of a pane's title bar.
pub const TITLE_BAR: f32 = 30.0;
const RADIUS: u8 = 10;
/// Room for the window's traffic lights at the top left.
pub const TRAFFIC_LIGHTS: f32 = 78.0;

/// Where the pane's window sits on the desk.
pub fn window_rect(area: Rect) -> Rect {
    area.shrink2(Vec2::new(16.0, 12.0))
}

/// The desk, and a pane on it as a window: shadow, frame and title bar.
/// Returns where the terminal goes, and the corners it should round.
pub fn window(painter: &egui::Painter, area: Rect, card: Option<&Card>, place: &str) -> (Rect, CornerRadius) {
    painter.rect_filled(area, 0.0, theme::desk());
    let win = window_rect(area);
    painter.add(Shadow { offset: [0, 12], blur: 36, spread: 0, color: theme::shadow() }.as_shape(win, RADIUS));
    painter.rect(win, RADIUS, theme::rgb(theme::bg()), Stroke::new(1.0, theme::pane_edge()), StrokeKind::Outside);
    let bar = Rect::from_min_size(win.min, Vec2::new(win.width(), TITLE_BAR));
    painter.rect_filled(bar, CornerRadius { nw: RADIUS, ne: RADIUS, sw: 0, se: 0 }, theme::sidebar_bg());
    painter.hline(bar.x_range(), bar.bottom(), Stroke::new(1.0, theme::pane_edge()));
    if let Some(card) = card {
        let font = FontId::proportional(12.5);
        let left = bar.left() + 14.0;
        painter.text(Pos2::new(left, bar.center().y), Align2::LEFT_CENTER, &card.glyph, FontId::monospace(13.0), card.color);
        let right = painter.text(
            Pos2::new(bar.right() - 14.0, bar.center().y),
            Align2::RIGHT_CENTER,
            fit(painter, place, FontId::proportional(11.5), bar.width() * 0.4),
            FontId::proportional(11.5),
            theme::muted(),
        );
        let room = right.left() - (left + 20.0) - 16.0;
        painter.text(
            Pos2::new(left + 20.0, bar.center().y),
            Align2::LEFT_CENTER,
            fit(painter, &card.label, font.clone(), room),
            font,
            theme::text(),
        );
    }
    let content = Rect::from_min_max(Pos2::new(win.left(), bar.bottom() + 1.0), win.max);
    (content, CornerRadius { nw: 0, ne: 0, sw: RADIUS, se: RADIUS })
}

/// The top bar in desk mode: a pill for each pane, in the launchpad's
/// order. Returns the one clicked, or `Some(None)` for "+N more", which
/// opens the launchpad.
pub fn dock(ui: &mut egui::Ui, rect: Rect, cards: &[Card], active: Option<u64>) -> Option<Option<u64>> {
    let painter = ui.painter_at(rect);
    let font = FontId::proportional(12.0);
    let mut x = rect.left();
    let mut clicked = None;
    for (i, card) in cards.iter().enumerate() {
        let label = fit(&painter, &card.label, font.clone(), 150.0);
        let text_w = painter.layout_no_wrap(label.clone(), font.clone(), Color32::WHITE).size().x;
        let w = text_w + 34.0;
        let more = cards.len() - i;
        if x + w > rect.right() - if more > 1 { 44.0 } else { 0.0 } {
            let r = Rect::from_min_size(Pos2::new(x, rect.top() + 4.0), Vec2::new(40.0, rect.height() - 8.0));
            let resp = ui.interact(r, ui.scope_id().with("dock-more"), Sense::click()).on_hover_text("Every pane  ⌘L");
            if resp.hovered() {
                painter.rect_filled(r, 6.0, theme::sidebar_hover());
            }
            painter.text(r.center(), Align2::CENTER_CENTER, format!("+{more}"), font.clone(), theme::muted());
            if resp.clicked() {
                clicked = Some(None);
            }
            break;
        }
        let r = Rect::from_min_size(Pos2::new(x, rect.top() + 4.0), Vec2::new(w, rect.height() - 8.0));
        let resp = ui.interact(r, ui.scope_id().with(("dock", card.id)), Sense::click());
        let on = active == Some(card.id);
        if on {
            painter.rect_filled(r, 6.0, theme::sidebar_active());
        } else if resp.hovered() {
            painter.rect_filled(r, 6.0, theme::sidebar_hover());
        }
        painter.text(Pos2::new(r.left() + 10.0, r.center().y), Align2::LEFT_CENTER, &card.glyph, FontId::monospace(12.0), card.color);
        painter.text(
            Pos2::new(r.left() + 24.0, r.center().y),
            Align2::LEFT_CENTER,
            label,
            font.clone(),
            if on { theme::text() } else { theme::soft() },
        );
        if resp.clicked() {
            clicked = Some(Some(card.id));
        }
        x += w + 4.0;
    }
    clicked
}

// ---- the switcher --------------------------------------------------------

pub struct Switcher {
    /// Every pane, the most recently used first.
    pub order: Vec<u64>,
    pub at: usize,
    opened: Option<f64>,
}

/// How long ⌃Tab has to be held before the switcher shows, so a quick flip
/// between two panes doesn't flash it.
const SWITCHER_DELAY: f64 = 0.12;

impl Switcher {
    /// Opens on the pane before this one (⌃Tab), or the oldest (⌃⇧Tab).
    pub fn new(order: Vec<u64>, back: bool) -> Switcher {
        let at = if back { order.len().saturating_sub(1) } else { 1.min(order.len().saturating_sub(1)) };
        Switcher { order, at, opened: None }
    }

    pub fn describe(&self) -> String {
        format!("switcher at={} order={:?}", self.at, self.order)
    }
}

/// The switcher, while ⌃ is held. Tab moves on, ⇧Tab back; letting go of ⌃
/// (or Enter, or a click) goes to the chosen pane, and Esc stays put.
pub fn switcher(ctx: &egui::Context, sw: &mut Switcher, cards: &[Card], thumb: &mut Thumb) -> Outcome {
    let now = ctx.input(|i| i.time);
    // The ⌃Tab that opened it is still in this frame's events.
    let fresh = sw.opened.is_none();
    let opened = *sw.opened.get_or_insert(now);
    let n = sw.order.len();
    if n == 0 {
        return Outcome::Close;
    }
    if !fresh {
        for (key, m) in presses(ctx) {
            match key {
                Key::Tab | Key::ArrowRight | Key::ArrowLeft => {
                    let back = key == Key::ArrowLeft || (key == Key::Tab && m.shift);
                    sw.at = if back { (sw.at + n - 1) % n } else { (sw.at + 1) % n };
                }
                Key::Escape => return Outcome::Close,
                Key::Enter => return Outcome::Go(sw.order[sw.at]),
                _ => {}
            }
        }
    }
    if !ctx.input(|i| i.modifiers.ctrl) {
        return Outcome::Go(sw.order[sw.at]);
    }
    if now - opened < SWITCHER_DELAY {
        ctx.request_repaint_after(Duration::from_millis(30));
        return Outcome::Open;
    }

    let screen = ctx.content_rect();
    let avail = (screen.width() - 120.0).max(200.0);
    let gap = 14.0;
    let w = ((avail - gap * (n as f32 - 1.0)) / n as f32).clamp(120.0, 210.0);
    let cols = (((avail + gap) / (w + gap)).floor() as usize).clamp(1, n);
    let rows = n.div_ceil(cols);
    let thumb_h = w * 0.66;
    let card_h = thumb_h + 44.0;
    let pad = 18.0;
    let size = Vec2::new(cols as f32 * (w + gap) - gap + pad * 2.0, rows as f32 * (card_h + gap) - gap + pad * 2.0);
    let panel = Rect::from_center_size(screen.center(), size);
    let mut outcome = Outcome::Open;
    egui::Area::new(egui::Id::unique("pane-switcher")).order(Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
        let (_, _) = ui.allocate_exact_size(screen.size(), Sense::hover());
        let painter = ui.painter().clone();
        painter.add(Shadow { offset: [0, 16], blur: 48, spread: 0, color: theme::shadow() }.as_shape(panel, 16));
        painter.rect(panel, 16, theme::sidebar_bg(), Stroke::new(1.0, theme::pane_edge()), StrokeKind::Outside);
        for (i, id) in sw.order.iter().enumerate() {
            let Some(card) = cards.iter().find(|c| c.id == *id) else { continue };
            let (row, col) = (i / cols, i % cols);
            let r = Rect::from_min_size(
                panel.min + Vec2::new(pad + col as f32 * (w + gap), pad + row as f32 * (card_h + gap)),
                Vec2::new(w, card_h),
            );
            let chosen = i == sw.at;
            let resp = ui.interact(r, ui.scope_id().with(("switch", *id)), Sense::click());
            if chosen {
                painter.rect_filled(r.expand(6.0), 12, theme::sidebar_active());
            } else if resp.hovered() {
                painter.rect_filled(r.expand(6.0), 12, theme::sidebar_hover());
            }
            let shot = Rect::from_min_size(r.min, Vec2::new(w, thumb_h));
            painter.rect(shot, 8, theme::rgb(theme::bg()), Stroke::new(1.0, theme::pane_edge()), StrokeKind::Outside);
            thumb(ui, *id, shot.shrink(4.0), 1.0);
            caption(&painter, Rect::from_min_max(Pos2::new(r.left(), shot.bottom() + 6.0), r.max), card, chosen);
            if resp.clicked() {
                outcome = Outcome::Go(*id);
            }
        }
    });
    ctx.request_repaint_after(Duration::from_millis(120));
    outcome
}

/// Status icon and name, then the folder (or what it's doing) under them.
fn caption(painter: &egui::Painter, r: Rect, card: &Card, strong: bool) {
    let font = FontId::proportional(12.5);
    let glyph_w = 16.0;
    let label = fit(painter, &card.label, font.clone(), r.width() - glyph_w - 4.0);
    let label_w = painter.layout_no_wrap(label.clone(), font.clone(), Color32::WHITE).size().x;
    let left = r.center().x - (glyph_w + label_w) / 2.0;
    painter.text(Pos2::new(left, r.top() + 8.0), Align2::LEFT_CENTER, &card.glyph, FontId::monospace(12.5), card.color);
    painter.text(
        Pos2::new(left + glyph_w, r.top() + 8.0),
        Align2::LEFT_CENTER,
        label,
        font,
        if strong { theme::text() } else { theme::soft() },
    );
    let below = card.detail.as_deref().map(|d| format!("{} · {d}", card.folder)).unwrap_or_else(|| card.folder.clone());
    let small = FontId::proportional(11.0);
    painter.text(
        Pos2::new(r.center().x, r.top() + 25.0),
        Align2::CENTER_CENTER,
        fit(painter, &below, small.clone(), r.width()),
        small,
        theme::muted(),
    );
}

// ---- the launchpad -------------------------------------------------------

pub struct Launchpad {
    opened: Option<f64>,
    /// The keyboard's tile.
    pub selected: usize,
    drag: Option<Drag>,
    /// Zooming into a pane (or fading away, with no pane), since when.
    leaving: Option<(Option<u64>, f64)>,
    cols: usize,
}

struct Drag {
    id: u64,
    /// From the tile's corner to the pointer.
    grab: Vec2,
}

const OPEN_FOR: f32 = 0.2;
const ZOOM_FOR: f32 = 0.24;

impl Launchpad {
    pub fn new(selected: usize) -> Launchpad {
        Launchpad { opened: None, selected, drag: None, leaving: None, cols: 1 }
    }

    /// Fade away, as ⌘L does a second time.
    pub fn close(&mut self, now: f64) {
        if self.leaving.is_none() {
            self.leaving = Some((None, now));
        }
    }

    pub fn describe(&self) -> String {
        format!(
            "launchpad selected={} cols={} dragging={:?} leaving={:?}",
            self.selected,
            self.cols,
            self.drag.as_ref().map(|d| d.id),
            self.leaving.map(|(id, _)| id)
        )
    }
}

/// Every pane as a square, over the whole window. `pane` is where the
/// terminal is drawn, which a chosen tile zooms into.
pub fn launchpad(ctx: &egui::Context, lp: &mut Launchpad, cards: &[Card], pane: Rect, thumb: &mut Thumb) -> Outcome {
    let now = ctx.input(|i| i.time);
    let fresh = lp.opened.is_none();
    let opened = *lp.opened.get_or_insert(now);
    let n = cards.len();
    if n == 0 {
        return Outcome::Close;
    }
    lp.selected = lp.selected.min(n - 1);

    // Leaving: zoom the chosen tile into the pane, or fade out.
    let leave_t = lp.leaving.map(|(_, at)| ease(((now - at) as f32) / ZOOM_FOR));
    if let (Some((id, _)), Some(t)) = (lp.leaving, leave_t)
        && t >= 1.0
    {
        return id.map(Outcome::Go).unwrap_or(Outcome::Close);
    }

    let mut moved = None;
    if !fresh && lp.leaving.is_none() && lp.drag.is_none() {
        let cols = lp.cols.max(1);
        for (key, m) in presses(ctx) {
            let step: isize = match key {
                Key::ArrowLeft => -1,
                Key::ArrowRight => 1,
                Key::ArrowUp => -(cols as isize),
                Key::ArrowDown => cols as isize,
                Key::Tab if m.shift => -1,
                Key::Tab => 1,
                Key::Escape => {
                    lp.leaving = Some((None, now));
                    0
                }
                Key::Enter => {
                    lp.leaving = Some((Some(cards[lp.selected].id), now));
                    0
                }
                _ => 0,
            };
            if step == 0 {
                continue;
            }
            let to = (lp.selected as isize + step).clamp(0, n as isize - 1) as usize;
            // ⌥ carries the tile along.
            if m.alt && to != lp.selected {
                moved = Some(Outcome::Move { id: cards[lp.selected].id, to });
            }
            lp.selected = to;
        }
    }

    let open_t = ease(((now - opened) as f32) / OPEN_FOR);
    let fade = open_t * (1.0 - leave_t.unwrap_or(0.0));
    let screen = ctx.content_rect();
    let area = Rect::from_min_max(screen.min + Vec2::new(48.0, 64.0), screen.max - Vec2::new(48.0, 44.0));
    let (cols, side) = grid(n, area.size());
    lp.cols = cols;
    let rows = n.div_ceil(cols);
    let used = Vec2::new(cols as f32 * (side + GAP) - GAP, rows as f32 * (side + CAPTION + GAP) - GAP);
    let origin = Pos2::new(area.center().x - used.x / 2.0, area.top() + ((area.height() - used.y) / 2.0).max(0.0));
    let slot = |i: usize| {
        Rect::from_min_size(
            origin + Vec2::new((i % cols) as f32 * (side + GAP), (i / cols) as f32 * (side + CAPTION + GAP)),
            Vec2::splat(side),
        )
    };
    // Tiles grow into place as it opens.
    let scale = 0.92 + 0.08 * open_t;
    let center = area.center();
    let settle = |r: Rect| Rect::from_center_size(center + (r.center() - center) * scale, r.size() * scale);

    let pointer = ctx.input(|i| i.pointer.interact_pos());
    // While dragging, the others make room where it would land.
    let dragging = lp.drag.as_ref().map(|d| d.id);
    let target = match (dragging, pointer) {
        (Some(_), Some(p)) => Some(slot_at(p, origin, cols, side, n)),
        _ => None,
    };
    let mut order: Vec<u64> = cards.iter().map(|c| c.id).collect();
    if let (Some(id), Some(to)) = (dragging, target)
        && let Some(from) = order.iter().position(|o| *o == id)
    {
        move_to(&mut order, from, to);
    }

    // A move from the keyboard still draws this frame, then takes effect.
    let mut outcome = moved.unwrap_or(Outcome::Open);
    egui::Area::new(egui::Id::unique("pane-launchpad")).order(Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
        let (full, backdrop) = ui.allocate_exact_size(screen.size(), Sense::click());
        ui.memory_mut(|m| m.set_modal_layer(ui.layer_id()));
        let painter = ui.painter().clone();
        painter.rect_filled(full, 0.0, theme::desk().gamma_multiply(fade));
        if backdrop.clicked() && lp.leaving.is_none() {
            lp.leaving = Some((None, now));
        }
        let mut text_painter = painter.clone();
        text_painter.set_opacity(fade);
        text_painter.text(
            Pos2::new(full.center().x, full.top() + 34.0),
            Align2::CENTER_CENTER,
            format!("{n} pane{}", if n == 1 { "" } else { "s" }),
            FontId::proportional(15.0),
            theme::text(),
        );
        text_painter.text(
            Pos2::new(full.center().x, full.bottom() - 20.0),
            Align2::CENTER_CENTER,
            "click to go  ·  drag to reorder  ·  arrows and Enter  ·  ⌥ arrows move a pane  ·  Esc or ⌘L closes",
            FontId::proportional(11.5),
            theme::muted(),
        );

        let mut on_top: Option<(u64, Rect)> = None;
        for (slot_i, id) in order.iter().enumerate() {
            let Some(card) = cards.iter().find(|c| c.id == *id) else { continue };
            let home = settle(slot(slot_i));
            let tid = ui.scope_id().with(("tile", *id));
            // Glide to a new slot rather than jump. A tile being dragged sits
            // under the pointer, so when it's let go it glides from there.
            let held = lp.drag.as_ref().filter(|d| d.id == *id).and_then(|d| pointer.map(|p| p - d.grab));
            let (aim, secs) = match held {
                Some(at) => (at, 0.0),
                None => (home.min, 0.16),
            };
            let x = ui.ctx().animate_value_with_time(tid.with("x"), aim.x, secs);
            let y = ui.ctx().animate_value_with_time(tid.with("y"), aim.y, secs);
            let mut r = Rect::from_min_size(Pos2::new(x, y), home.size());
            let resp = ui.interact(r, tid, Sense::click_and_drag());
            if resp.drag_started() && lp.leaving.is_none() {
                let grab = pointer.map(|p| p - r.min).unwrap_or_default();
                lp.drag = Some(Drag { id: *id, grab });
            }
            if lp.drag.as_ref().is_some_and(|d| d.id == *id) {
                r = r.expand(r.width() * 0.03);
                on_top = Some((*id, r));
                if resp.drag_stopped() {
                    let to = target.unwrap_or(slot_i);
                    lp.selected = to;
                    lp.drag = None;
                    outcome = Outcome::Move { id: *id, to };
                }
                continue;
            }
            if resp.clicked() && lp.leaving.is_none() {
                lp.leaving = Some((Some(*id), now));
                lp.selected = slot_i;
            }
            if let Some((Some(leaving), _)) = lp.leaving
                && leaving == *id
            {
                on_top = Some((*id, lerp_rect(r, pane, leave_t.unwrap_or(0.0))));
                continue;
            }
            let selected = slot_i == lp.selected && lp.drag.is_none();
            tile(ui, &painter, r, card, fade, selected || resp.hovered(), selected, thumb);
        }
        if let Some((id, r)) = on_top
            && let Some(card) = cards.iter().find(|c| c.id == id)
        {
            let zooming = lp.leaving.is_some_and(|(l, _)| l == Some(id));
            if zooming {
                // Into the pane: no caption, and the frame fades as it lands.
                let t = leave_t.unwrap_or(0.0);
                painter.rect_filled(r, CornerRadius::same((12.0 * (1.0 - t)) as u8), theme::rgb(theme::bg()));
                thumb(ui, id, r.shrink(8.0 * (1.0 - t)), 1.0);
            } else {
                tile(ui, &painter, r, card, 1.0, true, false, thumb);
            }
        }
    });
    if lp.drag.is_some() && !ctx.input(|i| i.pointer.any_down()) {
        lp.drag = None;
    }
    ctx.request_repaint_after(if fade < 1.0 || lp.drag.is_some() {
        Duration::from_millis(16)
    } else {
        Duration::from_millis(120)
    });
    outcome
}

#[allow(clippy::too_many_arguments)]
fn tile(ui: &mut egui::Ui, painter: &egui::Painter, r: Rect, card: &Card, alpha: f32, lifted: bool, selected: bool, thumb: &mut Thumb) {
    let mut p = painter.clone();
    p.set_opacity(alpha);
    let blur = if lifted { 30 } else { 16 };
    p.add(Shadow { offset: [0, if lifted { 10 } else { 5 }], blur, spread: 0, color: theme::shadow() }.as_shape(r, 12));
    let edge = if selected { Stroke::new(2.0, theme::text()) } else { Stroke::new(1.0, theme::pane_edge()) };
    p.rect(r, 12, theme::rgb(theme::bg()), edge, StrokeKind::Outside);
    thumb(ui, card.id, r.shrink(8.0), alpha);
    caption(&p, Rect::from_min_max(Pos2::new(r.left(), r.bottom() + 6.0), Pos2::new(r.right(), r.bottom() + CAPTION)), card, selected);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_comes_first_then_the_rest_in_order() {
        assert_eq!(recent_first(&[5, 2], &[1, 2, 3, 5]), vec![5, 2, 1, 3]);
        // A closed tab drops out.
        assert_eq!(recent_first(&[9, 2], &[1, 2]), vec![2, 1]);
    }

    #[test]
    fn touch_moves_to_the_front() {
        let mut recent = vec![1, 2, 3];
        touch(&mut recent, 3);
        assert_eq!(recent, vec![3, 1, 2]);
        touch(&mut recent, 7);
        assert_eq!(recent, vec![7, 3, 1, 2]);
    }

    #[test]
    fn move_to_lands_where_asked() {
        let mut v = vec!['a', 'b', 'c', 'd'];
        move_to(&mut v, 0, 2);
        assert_eq!(v, vec!['b', 'c', 'a', 'd']);
        move_to(&mut v, 3, 0);
        assert_eq!(v, vec!['d', 'b', 'c', 'a']);
        move_to(&mut v, 1, 99);
        assert_eq!(v, vec!['d', 'c', 'a', 'b']);
    }

    #[test]
    fn switcher_starts_on_the_previous_pane() {
        assert_eq!(Switcher::new(vec![1, 2, 3], false).at, 1);
        assert_eq!(Switcher::new(vec![1, 2, 3], true).at, 2);
        assert_eq!(Switcher::new(vec![1], false).at, 0);
    }

    #[test]
    fn grid_fills_a_wide_area_in_one_row() {
        let (cols, side) = grid(3, Vec2::new(1200.0, 500.0));
        assert_eq!(cols, 3);
        assert!(side <= MAX_TILE && side >= MIN_TILE);
        // Many panes wrap.
        let (cols, _) = grid(12, Vec2::new(1200.0, 700.0));
        assert!(cols > 1 && cols < 12);
    }

    #[test]
    fn a_drag_lands_on_the_nearest_slot() {
        let origin = Pos2::ZERO;
        let side = 100.0;
        assert_eq!(slot_at(Pos2::new(10.0, 10.0), origin, 3, side, 6), 0);
        assert_eq!(slot_at(Pos2::new(side + GAP + 5.0, 10.0), origin, 3, side, 6), 1);
        assert_eq!(slot_at(Pos2::new(5.0, side + CAPTION + GAP + 5.0), origin, 3, side, 6), 3);
        // Past the end, the last slot.
        assert_eq!(slot_at(Pos2::new(900.0, 900.0), origin, 3, side, 5), 4);
    }
}
