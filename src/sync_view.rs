//! The sidebar's list of Claude sessions on your other Macs (`sync`), above
//! the fleet panel. A Mac we're not hearing from is dimmed, with when it was
//! last seen.

use std::time::Duration;

use eframe::egui::{self, Align2, Color32, FontFamily, FontId, Pos2, Sense, Stroke, Vec2};

use crate::overview;
use crate::render;
use crate::sync::{Blocked, Card, CardStatus, Device, Others, Seen};
use crate::theme;

/// Sessions listed per Mac before the rest are counted.
const MAX_ROWS: usize = 6;

/// How a Mac is doing, beside its name: "online", "quit 3h ago".
pub fn presence(seen: Seen, age: Duration) -> String {
    let ago = overview::age(age);
    let ago = if ago == "now" { "just now".to_string() } else { format!("{ago} ago") };
    match seen {
        Seen::Online => "online".into(),
        Seen::Asleep => format!("asleep since {ago}"),
        Seen::Quit => format!("quit {ago}"),
        Seen::Lost | Seen::Old => format!("last seen {ago}"),
    }
}

/// What a session's row shows when hovered: where it is, its branch, and
/// what was said last.
pub fn tooltip(device: &Device, card: &Card) -> String {
    let mut tip = format!("{} · {}\n{}", device.name, card.name, card.folder);
    if let Some(git) = &card.git {
        let mut line = git.branch.clone().unwrap_or_else(|| format!("detached at {}", &git.head[..git.head.len().min(8)]));
        match git.pushed {
            Some(true) => line.push_str(" · pushed"),
            Some(false) => line.push_str(" · has commits not pushed"),
            None => line.push_str(" · no upstream"),
        }
        if git.dirty {
            line.push_str(" · uncommitted changes");
        }
        tip.push_str(&format!("\n{line}"));
    }
    if let Some(first) = &card.first_prompt {
        tip.push_str(&format!("\n\nStarted with: {first}"));
    }
    if let Some(last) = card.prompts.last().filter(|p| Some(*p) != card.first_prompt.as_ref()) {
        tip.push_str(&format!("\nLatest: {last}"));
    }
    if let Some(message) = &card.last_message {
        tip.push_str(&format!("\n\nClaude: {message}"));
    }
    tip
}

/// What the sidebar says when the shared folder can't be opened, which
/// would otherwise look like no other Mac has any sessions.
pub fn blocked_note(blocked: &Blocked) -> String {
    let what = "Can't open the shared folder, so your other Macs don't show here and don't see this one.";
    match blocked {
        Blocked::Denied => format!(
            "{what} macOS hasn't let Huckit in: in System Settings → Privacy & Security → Full Disk Access, \
            turn on Huckit (or remove it and add it again), then quit and reopen Huckit."
        ),
        Blocked::Other(e) => format!("{what} {e}. Preferences (⌘,) shows which folder it is."),
    }
}

/// The Macs to list, and how each is doing. A Mac not heard from in a week
/// is left out.
fn listed(others: &Others, now: u64, lost_after: Duration) -> Vec<(&Device, Seen)> {
    others.devices.iter().map(|d| (d, Seen::of(d, now, lost_after))).filter(|(_, seen)| *seen != Seen::Old).collect()
}

/// Whether there's anything to draw, so an empty list takes no room.
pub fn has_rows(others: &Others, lost_after: Duration) -> bool {
    others.blocked.is_some() || others.unreadable > 0 || !listed(others, crate::sync::now_secs(), lost_after).is_empty()
}

pub fn show(ui: &mut egui::Ui, others: &Others, lost_after: Duration, zoom: f32) {
    let s = |v: f32| (v * zoom * 8.0).round() / 8.0;
    let now = crate::sync::now_secs();
    let devices = listed(others, now, lost_after);
    let width = ui.available_width();
    let painter = ui.painter().clone();
    let top = ui.cursor().top();
    painter.hline(ui.max_rect().x_range(), top, Stroke::new(1.0, theme::sidebar_active()));
    ui.add_space(s(4.0));

    let bold = FontId::new(s(10.5), FontFamily::Name(render::BOLD_FAMILY.into()));
    if let Some(blocked) = &others.blocked {
        ui.label(egui::RichText::new("YOUR OTHER MACS").font(bold.clone()).color(theme::soft()));
        ui.add(egui::Label::new(egui::RichText::new(blocked_note(blocked)).size(s(10.5)).color(theme::muted())).wrap());
        ui.add_space(s(4.0));
    }
    for (device, seen) in devices {
        // A Mac we're not hearing from is drawn at half strength.
        let dim = |c: Color32| if seen.live() { c } else { c.gamma_multiply(0.45) };
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, s(20.0)), Sense::hover());
        let status = presence(seen, Duration::from_secs(now.saturating_sub(device.beat)));
        let status_g = painter.layout_no_wrap(status.clone(), FontId::proportional(s(10.5)), theme::muted());
        let name_room = rect.width() - status_g.size().x - s(14.0);
        let mut job = egui::text::LayoutJob::simple_singleline(device.name.to_uppercase(), bold.clone(), dim(theme::soft()));
        job.wrap = egui::text::TextWrapping::truncate_at_width(name_room);
        let name_g = painter.layout_job(job);
        painter.galley(Pos2::new(rect.left() + s(4.0), rect.center().y - name_g.size().y / 2.0), name_g, dim(theme::soft()));
        painter.galley(
            Pos2::new(rect.right() - s(6.0) - status_g.size().x, rect.center().y - status_g.size().y / 2.0),
            status_g,
            theme::muted(),
        );
        resp.on_hover_text(format!("{}: {status}. Its sessions as it last listed them.", device.name));

        if device.sessions.is_empty() {
            ui.label(egui::RichText::new("   No Claude sessions open").size(s(10.5)).color(dim(theme::muted())));
        }
        for (n, card) in device.sessions.iter().enumerate() {
            if n == MAX_ROWS {
                let more = device.sessions.len() - MAX_ROWS;
                ui.label(egui::RichText::new(format!("   {more} more")).size(s(10.5)).color(dim(theme::muted())));
                break;
            }
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, s(20.0)), Sense::hover());
            if resp.hovered() {
                painter.rect_filled(rect, 4.0, theme::sidebar_hover());
            }
            let (glyph, color) = match card.status {
                CardStatus::Working => ("⠋", theme::busy()),
                CardStatus::Waiting => ("◆", theme::needs_input()),
                CardStatus::Idle => ("✻", theme::claude()),
            };
            painter.text(
                Pos2::new(rect.left() + s(12.0), rect.center().y),
                Align2::CENTER_CENTER,
                glyph,
                FontId::proportional(s(11.0)),
                dim(color),
            );
            let x = rect.left() + s(22.0);
            let mut job = egui::text::LayoutJob::default();
            job.append(&card.name, 0.0, egui::TextFormat::simple(FontId::proportional(s(12.0)), dim(theme::text())));
            let folder = card.folder.rsplit('/').next().unwrap_or(&card.folder);
            job.append(&format!("  {folder}"), 0.0, egui::TextFormat::simple(FontId::proportional(s(10.5)), dim(theme::muted())));
            job.wrap = egui::text::TextWrapping::truncate_at_width(rect.right() - x - s(4.0));
            let g = painter.layout_job(job);
            painter.galley(Pos2::new(x, rect.center().y - g.size().y / 2.0), g, theme::text());
            resp.on_hover_text(tooltip(device, card));
        }
        ui.add_space(s(4.0));
    }
    if others.unreadable > 0 {
        let files = if others.unreadable == 1 { "One Mac's sessions" } else { "Some Macs' sessions" };
        ui.add(
            egui::Label::new(
                egui::RichText::new(format!("{files} can't be read: they use another key. Preferences (⌘,) can take it."))
                    .size(s(10.5))
                    .color(theme::muted()),
            )
            .wrap(),
        );
        ui.add_space(s(4.0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sync::{Place, Presence};

    #[test]
    fn presence_says_when() {
        assert_eq!(presence(Seen::Online, Duration::from_secs(20)), "online");
        assert_eq!(presence(Seen::Quit, Duration::from_secs(3 * 3600)), "quit 3h ago");
        assert_eq!(presence(Seen::Lost, Duration::from_secs(12 * 60)), "last seen 12m ago");
        assert_eq!(presence(Seen::Asleep, Duration::from_secs(10)), "asleep since just now");
    }

    #[test]
    fn a_folder_macos_refuses_says_how_to_allow_it() {
        let note = blocked_note(&Blocked::Denied);
        assert!(note.contains("Full Disk Access"), "{note}");
        assert!(note.contains("quit and reopen"), "{note}");
        let others = Others { blocked: Some(Blocked::Denied), ..Others::default() };
        assert!(has_rows(&others, Duration::from_secs(300)));
        assert!(blocked_note(&Blocked::Other("No such file or directory (os error 2)".into())).contains("No such file"));
    }

    #[test]
    fn tooltip_has_the_branch_and_the_words() {
        let device = Device { id: "a".into(), name: "Air".into(), beat: 0, presence: Presence::Online, sessions: Vec::new() };
        let card = Card {
            session: "s".into(),
            name: "sync".into(),
            status: CardStatus::Waiting,
            since: 0,
            folder: "~/Work/huckit".into(),
            git: Some(Place { branch: Some("session-sync".into()), head: "abc".into(), pushed: Some(false), dirty: true, ..Default::default() }),
            first_prompt: Some("start".into()),
            prompts: vec!["start".into()],
            last_message: Some("Done.".into()),
        };
        let tip = tooltip(&device, &card);
        assert!(tip.contains("session-sync · has commits not pushed · uncommitted changes"));
        assert!(tip.contains("Started with: start"));
        // The latest prompt is the first one: not said twice.
        assert!(!tip.contains("Latest:"));
        assert!(tip.contains("Claude: Done."));
    }
}
