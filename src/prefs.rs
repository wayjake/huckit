//! Preferences (⌘,): the editor's keys, update checks, the overview, and
//! the intro.

use eframe::egui::{self, Key, Modifiers, RichText};

use crate::dialog;
use crate::intro;
use crate::state::Keymap;
use crate::theme;

const WIDTH: f32 = 480.0;

pub enum Outcome {
    Open,
    Close,
    /// Pick these editor keys. Open editor tabs switch to them.
    Keymap(Keymap),
    CheckUpdates(bool),
    CheckNow,
    /// Open the overview by itself after a while away, or not.
    IdleOverview(bool),
    /// Add our hooks to Claude's own settings, or take them out.
    UserHooks(bool),
    Intro,
}

pub fn show(ctx: &egui::Context, keymap: Keymap, check_updates: bool, idle_overview: bool, user_hooks: bool) -> Outcome {
    let (escape, up, down) = ctx.input_mut(|i| {
        (
            i.consume_key(Modifiers::NONE, Key::Escape),
            i.consume_key(Modifiers::NONE, Key::ArrowUp),
            i.consume_key(Modifiers::NONE, Key::ArrowDown),
        )
    });
    // Scrolls in a short window; the shortest is 320 points.
    let height = (ctx.content_rect().height() - 180.0).max(80.0);
    let (outcome, outside) = dialog::modal(ctx, WIDTH, |ui| {
        let mut outcome = Outcome::Open;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Preferences").size(19.0).strong().color(theme::TEXT));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(egui::Button::new(RichText::new("Done").strong())).clicked() {
                    outcome = Outcome::Close;
                }
            });
        });

        egui::ScrollArea::vertical().max_height(height).auto_shrink([false, true]).show(ui, |ui| {
            heading(ui, "Editor keys");
            ui.add(
                egui::Label::new(
                    RichText::new("For the editor ⌘O opens. Editor tabs that are already open switch within a second.")
                        .size(13.0)
                        .color(theme::MUTED),
                )
                .wrap(),
            );
            ui.add_space(8.0);
            for option in [Keymap::Standard, Keymap::Vim] {
                if intro::keymap_option(ui, option, keymap == option).clicked() && option != keymap {
                    outcome = Outcome::Keymap(option);
                }
                ui.add_space(6.0);
            }

            heading(ui, "Updates");
            let mut on = check_updates;
            if ui.checkbox(&mut on, "Update automatically").changed() {
                outcome = Outcome::CheckUpdates(on);
            }
            ui.label(
                RichText::new(
                    "Checks GitHub every hour, downloads a new release in the background, and installs it when \
                     you quit. Off, the sidebar offers new releases and waits for you.",
                )
                .small()
                .color(theme::MUTED),
            );
            ui.add_space(4.0);
            if ui.button("Check now").clicked() {
                outcome = Outcome::CheckNow;
            }

            heading(ui, "Overview");
            let mut on = idle_overview;
            if ui.checkbox(&mut on, "Show the overview after 10 minutes away").changed() {
                outcome = Outcome::IdleOverview(on);
            }
            ui.label(
                RichText::new(
                    "What's waiting on you, what's working, and your recent sessions, when you come back. \
                     ⌘B opens it any time.",
                )
                .small()
                .color(theme::MUTED),
            );

            heading(ui, "Claude status");
            let mut on = user_hooks;
            if ui.checkbox(&mut on, "Show the status of a Claude you start by typing claude").changed() {
                outcome = Outcome::UserHooks(on);
            }
            ui.label(
                RichText::new(
                    "Huckit learns what each Claude is doing from hooks. It adds them to the Claude sessions it \
                     starts. This adds them to ~/.claude/settings.json too, so every Claude in a Huckit tab has \
                     them. They do nothing outside Huckit. A Claude reads them when it starts.",
                )
                .small()
                .color(theme::MUTED),
            );

            heading(ui, "Intro");
            if ui.button("Show the intro again").clicked() {
                outcome = Outcome::Intro;
            }
        });
        ui.add_space(10.0);
        ui.label(RichText::new("↑ ↓ to pick keys · Esc to close").small().color(theme::MUTED));
        outcome
    });
    if escape || outside {
        return Outcome::Close;
    }
    if up && keymap != Keymap::Standard {
        return Outcome::Keymap(Keymap::Standard);
    }
    if down && keymap != Keymap::Vim {
        return Outcome::Keymap(Keymap::Vim);
    }
    outcome
}

fn heading(ui: &mut egui::Ui, title: &str) {
    ui.add_space(14.0);
    ui.label(RichText::new(title).size(14.5).strong().color(theme::TEXT));
    ui.add_space(4.0);
}
