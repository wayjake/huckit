//! Small windows that ask something before a tab opens: which folder a new
//! tab goes in (⌘N), what to call a fork (⌘D) or a worktree (⌘⇧E). Also
//! renaming a tab, writing a to-do (⌘J), and confirming a worktree's removal.
//!
//! While one is open the terminal gets no keys. Enter, Esc, the arrows and
//! Tab are taken here before the text field sees them, so a single-line
//! field doesn't drop focus on Enter or hand it on with Tab.

use std::path::PathBuf;

use eframe::egui::{
    self, Align2, EventFilter, FontId, Key, Margin, Modifiers, Order, RichText, Sense, Stroke, Vec2,
};

use crate::picker::Picker;
use crate::theme;

const WIDTH: f32 = 520.0;
/// Every key goes to the field (and so to us), none to egui's focus moves.
const KEEP_FOCUS: EventFilter = EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true };

pub enum Outcome<T> {
    Open,
    Cancel,
    Done(T),
}

struct Keys {
    escape: bool,
    enter: bool,
    cmd_enter: bool,
    up: bool,
    down: bool,
    tab: bool,
}

fn take_keys(ctx: &egui::Context) -> Keys {
    ctx.input_mut(|i| Keys {
        escape: i.consume_key(Modifiers::NONE, Key::Escape),
        // Before plain Enter, which would also match ⌘Enter's key.
        cmd_enter: i.consume_key(Modifiers::COMMAND, Key::Enter),
        enter: i.consume_key(Modifiers::NONE, Key::Enter),
        up: i.consume_key(Modifiers::NONE, Key::ArrowUp),
        down: i.consume_key(Modifiers::NONE, Key::ArrowDown),
        tab: i.consume_key(Modifiers::NONE, Key::Tab),
    })
}

/// A card `width` wide over a dimmed window, and whether the dimmed part was
/// clicked (which cancels). Also used by Help and Preferences.
pub fn modal<R>(ctx: &egui::Context, width: f32, add: impl FnOnce(&mut egui::Ui) -> R) -> (R, bool) {
    let screen = ctx.content_rect();
    let outside = egui::Area::new(egui::Id::unique("dialog-backdrop"))
        .order(Order::Foreground)
        .anchor(Align2::LEFT_TOP, Vec2::ZERO)
        .show(ctx, |ui| {
            // Clicks close the dialog, but Tab skips it: Sense::click() would
            // also make it focusable.
            let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::CLICK);
            ui.painter().rect_filled(rect, 0.0, theme::backdrop());
            // Tab and clicks stay in the dialog: what's behind it can't take
            // focus.
            ui.memory_mut(|m| m.set_modal_layer(ui.layer_id()));
            resp.clicked()
        })
        .inner;
    let inner = egui::Area::new(egui::Id::unique("dialog-card"))
        .order(Order::Tooltip)
        .anchor(Align2::CENTER_TOP, Vec2::new(0.0, (screen.height() * 0.14).max(40.0)))
        .show(ctx, |ui| {
            ui.set_width(width.min(screen.width() - 40.0));
            egui::Frame::new()
                .fill(theme::sidebar_bg())
                .stroke(Stroke::new(1.0, theme::sidebar_active()))
                .corner_radius(12)
                .inner_margin(Margin::same(16))
                .show(ui, add)
                .inner
        })
        .inner;
    (inner, outside)
}

/// The text field every dialog starts with. It keeps the focus for as long
/// as the dialog is open.
fn field(ui: &mut egui::Ui, text: &mut String, hint: &str, cursor_to_end: bool) {
    let mut output = egui::TextEdit::singleline(text)
        .hint_text(RichText::new(hint).color(theme::muted()))
        .font(FontId::proportional(15.0))
        .text_color(theme::text())
        .desired_width(f32::INFINITY)
        .margin(Margin::symmetric(10, 8))
        .background_color(theme::rgb(theme::bg()))
        .event_filter(KEEP_FOCUS)
        .show(ui);
    output.response.request_focus();
    if cursor_to_end {
        let end = egui::text::CCursor::new(text.chars().count());
        output.state.cursor.set_char_range(Some(egui::text::CCursorRange::one(end)));
        output.state.store(ui.ctx(), output.response.id);
    }
}

fn heading(ui: &mut egui::Ui, title: &str) {
    ui.label(RichText::new(title).size(13.0).strong().color(theme::text()));
    ui.add_space(8.0);
}

fn hint(ui: &mut egui::Ui, text: &str) {
    ui.add_space(10.0);
    ui.label(RichText::new(text).small().color(theme::muted()));
}

fn section(ui: &mut egui::Ui, title: &str) {
    ui.add_space(6.0);
    ui.label(RichText::new(title).small().strong().color(theme::muted()));
    ui.add_space(2.0);
}

/// Pick a folder. Done gives the folder, and whether to start Claude there
/// (⌘Enter) rather than a shell.
pub fn folder(ctx: &egui::Context, picker: &mut Picker) -> Outcome<(PathBuf, bool)> {
    let keys = take_keys(ctx);
    if keys.escape {
        return Outcome::Cancel;
    }
    if keys.up {
        picker.select(-1);
    }
    if keys.down {
        picker.select(1);
    }
    let completed = keys.tab && picker.complete();
    if keys.enter || keys.cmd_enter {
        return match picker.chosen() {
            Some(dir) => Outcome::Done((dir, keys.cmd_enter)),
            None => Outcome::Open,
        };
    }
    let moved = keys.up || keys.down;

    let (clicked, outside) = modal(ctx, WIDTH, |ui| {
        heading(ui, "New tab in…");
        field(ui, &mut picker.query, "Search folders, or type a path like Desktop/site", completed);
        picker.refresh();

        let mut clicked = None;
        egui::ScrollArea::vertical().max_height(340.0).auto_shrink([false, true]).show(ui, |ui| {
            let filtering = !picker.query.trim().is_empty();
            let first_found = picker.first_found();
            if picker.entries.is_empty() {
                ui.add_space(8.0);
                let text = match picker.chosen() {
                    Some(dir) => format!("No folders inside. Enter opens {}", picker.display(&dir)),
                    None if picker.query.contains('/') => "No folder there".into(),
                    None => "No folders match. Only recent folders and what's near them are searched: \
                             type a path like Desktop/ to look anywhere"
                        .into(),
                };
                ui.label(RichText::new(text).color(theme::muted()));
            }
            for (i, entry) in picker.entries.iter().enumerate() {
                if !filtering && i == 0 && entry.recent {
                    section(ui, "RECENT");
                }
                if !filtering && Some(i) == first_found {
                    section(ui, "HOME");
                }
                let selected = i == picker.selected;
                let resp = row(ui, &picker.display(&entry.path), entry.recent && filtering, selected, true);
                if selected && moved {
                    resp.scroll_to_me(None);
                }
                if resp.clicked() {
                    clicked = Some(entry.path.clone());
                }
            }
        });
        hint(ui, "↑↓ choose   Tab look inside the folder   ⏎ shell   ⌘⏎ Claude   Esc cancel");
        clicked
    });
    match (clicked, outside) {
        (Some(dir), _) => Outcome::Done((dir, false)),
        (None, true) => Outcome::Cancel,
        _ => Outcome::Open,
    }
}

/// Pick the Linear project a folder's to-dos sync with. A project with
/// more than one team is listed once per team, since new issues need one.
pub fn linear_project(
    ctx: &egui::Context,
    folder: &str,
    projects: Option<&crate::linear::Projects>,
    query: &mut String,
    selected: &mut usize,
) -> Outcome<crate::linear::Project> {
    use crate::linear::Projects;
    let keys = take_keys(ctx);
    if keys.escape {
        return Outcome::Cancel;
    }
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    let shown: Vec<&crate::linear::Project> = match projects {
        Some(Projects::Loaded(list)) => list
            .iter()
            .filter(|p| {
                let hay = format!("{} {}", p.name, p.team_key).to_lowercase();
                words.iter().all(|w| hay.contains(w))
            })
            .collect(),
        _ => Vec::new(),
    };
    *selected = (*selected).min(shown.len().saturating_sub(1));
    if keys.up {
        *selected = selected.saturating_sub(1);
    }
    if keys.down && *selected + 1 < shown.len() {
        *selected += 1;
    }
    if keys.enter || keys.cmd_enter {
        return match shown.get(*selected) {
            Some(p) => Outcome::Done((*p).clone()),
            None => Outcome::Open,
        };
    }
    let moved = keys.up || keys.down;
    let before = query.clone();
    let (clicked, outside) = modal(ctx, WIDTH, |ui| {
        heading(ui, &format!("Sync {folder}'s to-dos with a Linear project"));
        field(ui, query, "Search projects", false);
        let mut clicked = None;
        egui::ScrollArea::vertical().max_height(340.0).auto_shrink([false, true]).show(ui, |ui| {
            let empty = match projects {
                None | Some(Projects::Loading) => Some("Loading your workspace's projects…".to_string()),
                Some(Projects::Failed(e)) => Some(format!("Couldn't load the projects: {e}")),
                Some(Projects::Loaded(list)) if list.is_empty() => Some("The workspace has no open projects.".into()),
                Some(Projects::Loaded(_)) if shown.is_empty() => Some("No projects match.".into()),
                _ => None,
            };
            if let Some(text) = empty {
                ui.add_space(8.0);
                ui.label(RichText::new(text).color(theme::muted()));
            }
            let teams = |id: &str| shown.iter().filter(|p| p.id == id).count();
            for (i, p) in shown.iter().enumerate() {
                let label = if teams(&p.id) > 1 { format!("{} · {}", p.name, p.team_key) } else { p.name.clone() };
                let resp = row(ui, &label, false, i == *selected, false);
                if i == *selected && moved {
                    resp.scroll_to_me(None);
                }
                if resp.clicked() {
                    clicked = Some((*p).clone());
                }
            }
        });
        ui.add_space(6.0);
        ui.label(
            RichText::new(
                "Open issues assigned to you there become this folder's to-dos, and a to-do you send becomes \
                 an issue there, assigned to you.",
            )
            .size(12.0)
            .color(theme::muted()),
        );
        hint(ui, "↑↓ choose   ⏎ sync with it   Esc cancel");
        clicked
    });
    if *query != before {
        *selected = 0;
    }
    match (clicked, outside) {
        (Some(p), _) => Outcome::Done(p),
        (None, true) => Outcome::Cancel,
        _ => Outcome::Open,
    }
}

/// One folder in the list: its name, then where it is.
/// `tab_hint` marks the selected row with Tab ›, for a list Tab can look
/// inside.
fn row(ui: &mut egui::Ui, shown: &str, recent_tag: bool, selected: bool, tab_hint: bool) -> egui::Response {
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 26.0), Sense::click());
    let painter = ui.painter();
    if selected {
        painter.rect_filled(rect, 5.0, theme::sidebar_active());
    } else if resp.hovered() {
        painter.rect_filled(rect, 5.0, theme::sidebar_hover());
    }
    let (parent, name) = match shown.rsplit_once('/') {
        Some((parent, name)) if !name.is_empty() => (format!("{parent}/"), name.to_string()),
        _ => (String::new(), shown.to_string()),
    };
    let name_color = if selected { theme::text() } else { theme::soft() };
    let name_galley = painter.layout_no_wrap(name, FontId::proportional(13.5), name_color);
    let y = rect.center().y;
    let x = rect.left() + 10.0;
    painter.galley(egui::pos2(x, y - name_galley.size().y / 2.0), name_galley.clone(), name_color);
    // The selected row says how to look inside it, since that's easy to miss.
    let mut right = rect.right() - 10.0;
    if selected && tab_hint {
        let cap = painter.layout_no_wrap("Tab ›".into(), FontId::proportional(11.0), theme::text());
        let cap_rect = egui::Rect::from_min_size(
            egui::pos2(right - cap.size().x - 10.0, y - cap.size().y / 2.0 - 2.0),
            cap.size() + Vec2::new(10.0, 4.0),
        );
        painter.rect_stroke(cap_rect, 4.0, Stroke::new(1.0, theme::muted()), egui::StrokeKind::Inside);
        painter.galley(cap_rect.min + Vec2::new(5.0, 2.0), cap, theme::text());
        right = cap_rect.left() - 8.0;
    }
    if recent_tag {
        painter.text(egui::pos2(right, y), Align2::RIGHT_CENTER, "recent", FontId::proportional(11.0), theme::muted());
        right -= 50.0;
    }
    let mut job = egui::text::LayoutJob::single_section(
        parent,
        egui::TextFormat::simple(FontId::proportional(12.0), theme::muted()),
    );
    let left = x + name_galley.size().x + 10.0;
    job.wrap = egui::text::TextWrapping::truncate_at_width((right - left).max(0.0));
    let galley = painter.layout_job(job);
    painter.galley(egui::pos2(left, y - galley.size().y / 2.0), galley, theme::muted());
    resp
}

/// Ask for a name. `action` labels the button ("Fork", "Rename").
pub fn name(ctx: &egui::Context, title: &str, note: &str, placeholder: &str, action: &str, text: &mut String) -> Outcome<()> {
    match ask_text(ctx, title, note, placeholder, action, None, text) {
        Outcome::Open => Outcome::Open,
        Outcome::Cancel => Outcome::Cancel,
        Outcome::Done(_) => Outcome::Done(()),
    }
}

/// Ask for a line of text. Done says whether it was ⌘Enter, which does
/// `alt` instead when given (its hint at the bottom).
pub fn ask_text(
    ctx: &egui::Context,
    title: &str,
    note: &str,
    placeholder: &str,
    action: &str,
    alt: Option<&str>,
    text: &mut String,
) -> Outcome<bool> {
    let keys = take_keys(ctx);
    if keys.escape {
        return Outcome::Cancel;
    }
    if keys.enter || keys.cmd_enter {
        return Outcome::Done(keys.cmd_enter && alt.is_some());
    }
    let ((ok, cancel), outside) = modal(ctx, WIDTH, |ui| {
        heading(ui, title);
        field(ui, text, placeholder, false);
        ui.add_space(6.0);
        ui.label(RichText::new(note).size(12.0).color(theme::muted()));
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let ok = ui.add(egui::Button::new(RichText::new(action).strong().color(theme::sidebar_bg())).fill(theme::claude())).clicked();
                let cancel = ui.button("Cancel").clicked();
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    let mut keys = format!("⏎ {}", action.to_lowercase());
                    if let Some(alt) = alt {
                        keys.push_str(&format!("   ⌘⏎ {alt}"));
                    }
                    keys.push_str("   Esc cancel");
                    ui.label(RichText::new(keys).small().color(theme::muted()));
                });
                (ok, cancel)
            })
            .inner
        })
        .inner
    });
    if ok {
        Outcome::Done(false)
    } else if cancel || outside {
        Outcome::Cancel
    } else {
        Outcome::Open
    }
}

/// Ask before doing something that can't be undone. `lines` say what it
/// does; `check`, if given, labels a checkbox for `checked`. Enter confirms,
/// unless `click_only`, for when confirming loses work.
pub fn confirm(
    ctx: &egui::Context,
    title: &str,
    lines: &[String],
    check: Option<&str>,
    checked: &mut bool,
    action: &str,
    click_only: bool,
) -> Outcome<()> {
    let keys = take_keys(ctx);
    if keys.escape {
        return Outcome::Cancel;
    }
    if (keys.enter || keys.cmd_enter) && !click_only {
        return Outcome::Done(());
    }
    let ((ok, cancel), outside) = modal(ctx, WIDTH, |ui| {
        heading(ui, title);
        for line in lines {
            ui.label(RichText::new(line).size(13.0).color(theme::text()));
        }
        if let Some(check) = check {
            ui.add_space(8.0);
            ui.checkbox(checked, RichText::new(check).size(13.0).color(theme::text()));
        }
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let ok = ui.add(egui::Button::new(RichText::new(action).strong().color(theme::sidebar_bg())).fill(theme::needs_input())).clicked();
                let cancel = ui.button("Cancel").clicked();
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    let keys = if click_only { "Esc cancel".to_string() } else { format!("⏎ {}   Esc cancel", action.to_lowercase()) };
                    ui.label(RichText::new(keys).small().color(theme::muted()));
                });
                (ok, cancel)
            })
            .inner
        })
        .inner
    });
    if ok {
        Outcome::Done(())
    } else if cancel || outside {
        Outcome::Cancel
    } else {
        Outcome::Open
    }
}
