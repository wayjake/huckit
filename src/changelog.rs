//! What's new: the release notes in CHANGELOG.md, built into the app. The
//! first launch of a new version (after an install or an update) opens the
//! entry for that version, and ← → step through the older ones. Help and the
//! version label's menu open it too.

use eframe::egui::{self, Color32, FontId, Key, Modifiers, RichText};

use crate::dialog;
use crate::theme;

const TEXT: &str = include_str!("../CHANGELOG.md");
const WIDTH: f32 = 620.0;

/// One release's notes.
#[derive(Debug, PartialEq)]
pub struct Entry {
    pub version: String,
    pub date: Option<String>,
    pub blocks: Vec<Block>,
}

#[derive(Debug, PartialEq)]
pub enum Block {
    Point(String),
    Para(String),
    Heading(String),
}

/// Every release in the changelog, newest first.
pub fn entries() -> Vec<Entry> {
    parse(TEXT)
}

/// Where `version` is in `entries()`, or else the newest.
pub fn index_of(entries: &[Entry], version: &str) -> usize {
    entries.iter().position(|e| e.version == version).unwrap_or(0)
}

fn parse(text: &str) -> Vec<Entry> {
    let mut entries: Vec<Entry> = Vec::new();
    for line in text.lines() {
        if let Some(title) = line.strip_prefix("## ") {
            let (version, date) = match title.split_once(" · ") {
                Some((v, d)) => (v.trim(), Some(d.trim().to_string())),
                None => (title.trim(), None),
            };
            entries.push(Entry { version: version.to_string(), date, blocks: Vec::new() });
            continue;
        }
        // Anything before the first entry is about the file, not a release.
        let Some(entry) = entries.last_mut() else { continue };
        let blocks = &mut entry.blocks;
        if let Some(text) = line.strip_prefix("### ") {
            blocks.push(Block::Heading(text.trim().to_string()));
        } else if let Some(text) = line.strip_prefix("- ") {
            blocks.push(Block::Point(text.trim().to_string()));
        } else if line.trim().is_empty() {
            // A blank line ends a paragraph or a point; the next line starts anew.
            if let Some(Block::Para(_) | Block::Point(_)) = blocks.last() {
                blocks.push(Block::Para(String::new()));
            }
        } else {
            match blocks.last_mut() {
                // A wrapped line carries on what came before it.
                Some(Block::Point(text) | Block::Para(text)) => {
                    if !text.is_empty() {
                        text.push(' ');
                    }
                    text.push_str(line.trim());
                }
                _ => blocks.push(Block::Para(line.trim().to_string())),
            }
        }
    }
    for entry in &mut entries {
        entry.blocks.retain(|b| !matches!(b, Block::Para(t) if t.is_empty()));
    }
    entries
}

pub enum Outcome {
    Open,
    Close,
}

/// Draws the What's new window at `entries[*at]`.
pub fn show(ctx: &egui::Context, entries: &[Entry], at: &mut usize) -> Outcome {
    let (escape, enter, older, newer) = ctx.input_mut(|i| {
        (
            i.consume_key(Modifiers::NONE, Key::Escape),
            i.consume_key(Modifiers::NONE, Key::Enter),
            i.consume_key(Modifiers::NONE, Key::ArrowLeft),
            i.consume_key(Modifiers::NONE, Key::ArrowRight),
        )
    });
    if entries.is_empty() {
        return Outcome::Close;
    }
    // Older entries are further down the file.
    if older && *at + 1 < entries.len() {
        *at += 1;
    }
    if newer && *at > 0 {
        *at -= 1;
    }
    let entry = &entries[(*at).min(entries.len() - 1)];
    let screen = ctx.content_rect();
    let (close, outside) = dialog::modal(ctx, WIDTH, |ui| {
        let mut close = false;
        ui.horizontal(|ui| {
            ui.label(RichText::new("What's new").size(19.0).strong().color(theme::TEXT));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(egui::Button::new(RichText::new("Done").strong())).clicked() {
                    close = true;
                }
            });
        });
        ui.add_space(2.0);
        let mut title = format!("Huckit {}", entry.version);
        if let Some(date) = &entry.date {
            title.push_str(&format!("  ·  {date}"));
        }
        if entry.version == crate::update::VERSION {
            title.push_str("  ·  this version");
        }
        ui.label(RichText::new(title).size(13.0).color(theme::MUTED));
        ui.add_space(6.0);
        ui.separator();
        let height = (screen.height() * 0.55).min(480.0).min(screen.height() - 230.0).max(60.0);
        egui::ScrollArea::vertical().id_salt(&entry.version).max_height(height).auto_shrink([false, true]).show(ui, |ui| {
            ui.add_space(6.0);
            for (i, block) in entry.blocks.iter().enumerate() {
                match block {
                    // The entry's first line says what the release is about.
                    Block::Para(text) if i == 0 => {
                        ui.add(egui::Label::new(RichText::new(text).size(15.5).color(theme::TEXT)).wrap());
                        ui.add_space(10.0);
                    }
                    Block::Heading(text) => {
                        ui.add_space(6.0);
                        ui.label(RichText::new(text).size(14.5).strong().color(theme::TEXT));
                        ui.add_space(2.0);
                    }
                    Block::Para(text) => {
                        ui.add(egui::Label::new(rich(ui, text)).wrap());
                        ui.add_space(6.0);
                    }
                    Block::Point(text) => {
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            ui.label(RichText::new("•").size(13.5).color(theme::CLAUDE));
                            ui.add(egui::Label::new(rich(ui, text)).wrap());
                        });
                        ui.add_space(6.0);
                    }
                }
            }
        });
        ui.separator();
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let older = entries.get(*at + 1);
            let newer = (*at).checked_sub(1).and_then(|i| entries.get(i));
            if ui.add_enabled(older.is_some(), egui::Button::new(match older {
                Some(e) => format!("‹ {}", e.version),
                None => "‹ Older".into(),
            }))
            .clicked()
            {
                *at += 1;
            }
            if ui.add_enabled(newer.is_some(), egui::Button::new(match newer {
                Some(e) => format!("{} ›", e.version),
                None => "Newer ›".into(),
            }))
            .clicked()
            {
                *at -= 1;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(format!("{} of {}", *at + 1, entries.len())).small().color(theme::MUTED));
            });
        });
        ui.add_space(2.0);
        ui.label(RichText::new("← → for older and newer · Esc to close").small().color(theme::MUTED));
        close
    });
    if close || outside || escape || enter {
        Outcome::Close
    } else {
        Outcome::Open
    }
}

/// `text` with its `**bold**` and `` `code` `` drawn as such.
fn rich(ui: &egui::Ui, text: &str) -> egui::text::LayoutJob {
    let size = 13.5;
    // The interface font has no bold, so bold is the brighter text.
    let plain = egui::TextFormat::simple(FontId::proportional(size), Color32::from_gray(0xb4));
    let strong = egui::TextFormat::simple(FontId::proportional(size), Color32::WHITE);
    let code = egui::TextFormat {
        font_id: FontId::monospace(size - 1.0),
        color: Color32::from_gray(0xe0),
        background: theme::SIDEBAR_ACTIVE,
        ..Default::default()
    };
    let mut job = egui::text::LayoutJob { wrap: egui::text::TextWrapping { max_width: ui.available_width(), ..Default::default() }, ..Default::default() };
    let (mut bold, mut mono) = (false, false);
    let mut rest = text;
    while !rest.is_empty() {
        // The next marker, whichever comes first. Inside code only ` counts.
        let next = if mono { rest.find('`').map(|i| (i, 1)) } else {
            [rest.find("**").map(|i| (i, 2)), rest.find('`').map(|i| (i, 1))].into_iter().flatten().min_by_key(|(i, _)| *i)
        };
        let (end, marker) = next.unwrap_or((rest.len(), 0));
        if end > 0 {
            let format = if mono { code.clone() } else if bold { strong.clone() } else { plain.clone() };
            job.append(&rest[..end], 0.0, format);
        }
        match marker {
            2 => bold = !bold,
            1 => mono = !mono,
            _ => {}
        }
        rest = &rest[(end + marker).min(rest.len())..];
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_entries_points_and_wrapped_lines() {
        let text = "# Changelog\n\nAbout the file.\n\n## 1.2.0 · 2026-01-02\n\n- **One.** First\n  line two.\n- Two.\n\nA note\nthat wraps.\n\n### Fixes\n\n- Three.\n\n## 1.1.0\n\n- Old.\n";
        let entries = parse(text);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].version, "1.2.0");
        assert_eq!(entries[0].date.as_deref(), Some("2026-01-02"));
        assert_eq!(
            entries[0].blocks,
            [
                Block::Point("**One.** First line two.".into()),
                Block::Point("Two.".into()),
                Block::Para("A note that wraps.".into()),
                Block::Heading("Fixes".into()),
                Block::Point("Three.".into()),
            ]
        );
        assert_eq!(entries[1].date, None);
        assert_eq!(index_of(&entries, "1.1.0"), 1);
        assert_eq!(index_of(&entries, "9.9.9"), 0);
    }

    /// A release needs its notes: the changelog's newest entry is this build.
    #[test]
    fn changelog_has_this_version_first() {
        let entries = entries();
        assert_eq!(entries[0].version, crate::update::VERSION, "add a CHANGELOG.md entry for this version");
        for e in &entries {
            assert!(crate::update::Version::parse(&e.version).is_some(), "{}: not a version", e.version);
            assert!(
                matches!(e.blocks.first(), Some(Block::Para(_))) && e.blocks.len() > 1,
                "{}: start with one line on what the release is about, then its points",
                e.version
            );
        }
    }
}
