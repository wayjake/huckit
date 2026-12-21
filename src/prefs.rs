//! Preferences (⌘,): appearance, the start folder, the editor's keys,
//! update checks, the overview, Claude's hooks, session news, your other
//! Macs, and the intro.

use eframe::egui::{self, Key, Modifiers, RichText};

use crate::dialog;
use crate::intro;
use crate::overview;
use crate::state::{Appearance, Keymap};
use crate::theme;

const WIDTH: f32 = 480.0;

/// The "Your other Macs" section's state. The two strings are its fields'
/// text, kept between frames by the caller.
pub struct SyncPrefs<'a> {
    pub on: bool,
    pub folder: &'a mut String,
    /// What iCloud Drive's folder would be, shown when the field is empty.
    pub default_folder: Option<String>,
    pub paste: &'a mut String,
    /// Other Macs' files that this Mac's key can't open.
    pub unreadable: usize,
    pub error: Option<String>,
    /// It's on, but there's no folder: iCloud Drive is off and none was
    /// picked.
    pub no_folder: bool,
}

/// The Linear section's state. `paste` is the key field's text, kept
/// between frames by the caller.
pub struct LinearPrefs<'a> {
    /// The workspace and your name in it, once connected.
    pub connected: Option<(String, String)>,
    pub paste: &'a mut String,
    /// A pasted key is being checked.
    pub connecting: bool,
    /// The last sync's error, or why the key couldn't be read.
    pub error: Option<String>,
    /// How long ago the last sync worked ("2m"), and which folders sync.
    pub synced: Option<String>,
    pub links: Vec<String>,
}

pub enum Outcome {
    Open,
    Close,
    /// Light, dark, or as macOS is.
    Appearance(Appearance),
    /// Pick these editor keys. Open editor tabs switch to them.
    Keymap(Keymap),
    CheckUpdates(bool),
    CheckNow,
    /// Open the overview by itself after a while away, or not.
    IdleOverview(bool),
    /// Add our hooks to Claude's own settings, or take them out.
    UserHooks(bool),
    /// After this many minutes away.
    IdleMinutes(u32),
    /// Caps Lock is Esc in the editor, or not.
    CapsEsc(bool),
    /// Where ⌘⇧T opens a shell. None is your home folder.
    StartFolder(Option<std::path::PathBuf>),
    /// Pass news between the Claude sessions in a repo, or not.
    SessionNews(bool),
    /// List the sessions on your other Macs, or not.
    Sync(bool),
    /// The folder the Macs share for it. None means iCloud Drive's.
    SyncFolder(Option<std::path::PathBuf>),
    /// Put this Mac's key on the clipboard.
    CopySyncKey,
    /// Use the key pasted from another Mac.
    UseSyncKey(String),
    /// Check this Linear API key and connect with it.
    ConnectLinear(String),
    /// Forget the Linear key and what's linked.
    DisconnectLinear,
    Intro,
}

/// Help text under a setting. 12 points: egui's small style (9) is too
/// small to read comfortably.
fn help(ui: &mut egui::Ui, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).size(12.0).color(theme::muted())).wrap());
}

/// `start_folder` is the text in the start folder's field, kept between
/// frames by the caller.
#[allow(clippy::too_many_arguments)]
pub fn show(
    ctx: &egui::Context,
    appearance: Appearance,
    keymap: Keymap,
    check_updates: bool,
    idle_overview: bool,
    idle_minutes: u32,
    caps_esc: bool,
    user_hooks: bool,
    session_news: bool,
    start_folder: &mut String,
    sync: SyncPrefs,
    linear: LinearPrefs,
) -> Outcome {
    // ↑ ↓ pick the editor keys, until Tab has put the keyboard on a control:
    // then egui moves between controls with them, and Space picks.
    let tabbing = ctx.memory(|m| m.focused().is_some());
    let (escape, up, down) = ctx.input_mut(|i| {
        (
            i.consume_key(Modifiers::NONE, Key::Escape),
            !tabbing && i.consume_key(Modifiers::NONE, Key::ArrowUp),
            !tabbing && i.consume_key(Modifiers::NONE, Key::ArrowDown),
        )
    });
    // Scrolls in a short window; the shortest is 320 points.
    let height = (ctx.content_rect().height() - 180.0).max(80.0);
    let (outcome, outside) = dialog::modal(ctx, WIDTH, |ui| {
        let mut outcome = Outcome::Open;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Preferences").size(19.0).strong().color(theme::text()));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(egui::Button::new(RichText::new("Done").strong())).clicked() {
                    outcome = Outcome::Close;
                }
            });
        });

        egui::ScrollArea::vertical().max_height(height).auto_shrink([false, true]).show(ui, |ui| {
            heading(ui, "Appearance");
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                for option in Appearance::ALL {
                    if ui.radio(appearance == option, option.label()).clicked() && option != appearance {
                        outcome = Outcome::Appearance(option);
                    }
                }
            });
            help(
                ui,
                "System follows macOS. Claude Code has its own colors: pick a matching theme with /theme in Claude.",
            );

            heading(ui, "Start folder");
            let field = ui.add(
                egui::TextEdit::singleline(start_folder).hint_text("~").desired_width(f32::INFINITY),
            );
            let typed = start_folder.trim();
            let path = (!typed.is_empty()).then(|| crate::state::expand_tilde(typed));
            let usable = path.as_ref().is_none_or(|p| p.is_dir());
            if field.changed() && usable {
                outcome = Outcome::StartFolder(path);
            }
            if usable {
                help(
                    ui,
                    "Where ⌘⇧T opens a new shell, wherever you are, and where Huckit opens when it isn't \
                         started from a folder. Empty is your home folder.",
                );
            } else {
                ui.label(RichText::new("That isn't a folder, so ⌘⇧T still opens the last folder typed here.").size(12.0).color(theme::needs_input()));
            }

            heading(ui, "Editor keys");
            ui.add(
                egui::Label::new(
                    RichText::new("For the editor ⌘O opens. Editor tabs that are already open switch within a second.")
                        .size(13.0)
                        .color(theme::muted()),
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
            let mut on = caps_esc;
            if ui.checkbox(&mut on, "Caps Lock is Esc in the editor").changed() {
                outcome = Outcome::CapsEsc(on);
            }
            help(
                ui,
                "While an editor tab is in front. Huckit remaps the key with macOS's hidutil and puts it back \
                     when you switch away. Does nothing if you already remap Caps Lock.",
            );

            heading(ui, "Updates");
            let mut on = check_updates;
            if ui.checkbox(&mut on, "Update automatically").changed() {
                outcome = Outcome::CheckUpdates(on);
            }
            help(
                ui,
                "Checks GitHub every hour, downloads a new release in the background, and installs it when \
                     you quit. Off, the sidebar offers new releases and waits for you.",
            );
            ui.add_space(4.0);
            if ui.button("Check now").clicked() {
                outcome = Outcome::CheckNow;
            }

            heading(ui, "Overview");
            let mut on = idle_overview;
            let label = format!("Show the overview after {} away", overview::minutes_label(idle_minutes));
            if ui.checkbox(&mut on, label).changed() {
                outcome = Outcome::IdleOverview(on);
            }
            // A row of choices: a dropdown's popup would open behind this
            // dialog, which is drawn above popups.
            ui.add_enabled_ui(idle_overview, |ui| {
                ui.horizontal(|ui| {
                    ui.add_space(24.0);
                    for m in overview::IDLE_CHOICES {
                        if ui.selectable_label(m == idle_minutes, m.to_string()).clicked() && m != idle_minutes {
                            outcome = Outcome::IdleMinutes(m);
                        }
                    }
                    ui.label(RichText::new("minutes").color(theme::muted()));
                });
            });
            help(
                ui,
                "What's waiting on you, what's working, and your recent sessions, when you come back. \
                     ⌘B opens it any time.",
            );

            heading(ui, "Claude status");
            let mut on = user_hooks;
            if ui.checkbox(&mut on, "Show the status of a Claude you start by typing claude").changed() {
                outcome = Outcome::UserHooks(on);
            }
            help(
                ui,
                "Huckit learns what each Claude is doing from hooks. It adds them to the Claude sessions it \
                     starts. This adds them to ~/.claude/settings.json too, so every Claude in a Huckit tab has \
                     them. They do nothing outside Huckit. A Claude reads them when it starts.",
            );

            heading(ui, "Session news");
            let mut on = session_news;
            if ui.checkbox(&mut on, "Tell each Claude what the others in its repo did").changed() {
                outcome = Outcome::SessionNews(on);
            }
            help(
                ui,
                "When another session commits, switches the branch under it, or finishes a turn in the same \
                     checkout, or a merge lands on the remote, Claude hears about it with its next prompt or \
                     tool call. A session waiting for you whose branch changed is told right away, and says \
                     what it means for its work.",
            );

            heading(ui, "Your other Macs");
            if let Some(o) = sync_section(ui, sync) {
                outcome = o;
            }

            heading(ui, "Linear");
            if let Some(o) = linear_section(ui, linear) {
                outcome = o;
            }

            heading(ui, "Intro");
            if ui.button("Show the intro again").clicked() {
                outcome = Outcome::Intro;
            }
        });
        ui.add_space(10.0);
        help(ui, "↑ ↓ to pick keys · Esc to close");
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

fn sync_section(ui: &mut egui::Ui, sync: SyncPrefs) -> Option<Outcome> {
    let mut outcome = None;
    let mut on = sync.on;
    if ui.checkbox(&mut on, "List the Claude sessions open on your other Macs").changed() {
        outcome = Some(Outcome::Sync(on));
    }
    help(
        ui,
        "Each Mac writes what's open in it to a folder they all share, such as iCloud Drive or a Syncthing \
             folder, and the sidebar lists the others' sessions: what you asked, what Claude said last, and \
             the branch. Huckit encrypts it first (XAES-256-GCM), with a key that stays in each Mac's keychain.",
    );
    if !sync.on {
        return outcome;
    }

    ui.add_space(8.0);
    ui.label(RichText::new("Shared folder").size(13.0).color(theme::text()));
    let hint = sync.default_folder.clone().unwrap_or_else(|| "Pick a folder your Macs share".into());
    let field = ui.add(egui::TextEdit::singleline(sync.folder).hint_text(hint).desired_width(f32::INFINITY));
    let typed = sync.folder.trim();
    let path = (!typed.is_empty()).then(|| crate::state::expand_tilde(typed));
    // Only a folder that's there, so typing a path doesn't start syncing
    // to every partial one on the way.
    let usable = path.as_ref().is_none_or(|p| p.is_dir());
    if field.changed() && usable {
        outcome = Some(Outcome::SyncFolder(path));
    }
    if !usable {
        ui.label(RichText::new("That isn't a folder yet. Make it first, or pick one your Macs share.").size(12.0).color(theme::needs_input()));
    } else if sync.no_folder {
        ui.label(RichText::new("iCloud Drive is off on this Mac, so pick a folder your Macs share.").size(12.0).color(theme::needs_input()));
    } else {
        help(ui, "Empty is a Huckit folder in iCloud Drive. Every Mac needs the same folder.");
    }

    ui.add_space(8.0);
    ui.label(RichText::new("Key").size(13.0).color(theme::text()));
    ui.horizontal(|ui| {
        if ui.button("Copy this Mac's key").clicked() {
            outcome = Some(Outcome::CopySyncKey);
        }
    });
    ui.add(egui::TextEdit::singleline(sync.paste).hint_text("Paste the key from your other Mac").desired_width(f32::INFINITY));
    ui.add_enabled_ui(!sync.paste.trim().is_empty(), |ui| {
        if ui.button("Use this key").clicked() {
            outcome = Some(Outcome::UseSyncKey(sync.paste.clone()));
        }
    });
    help(
        ui,
        "Every Mac needs the same key. Copy it here, then paste it on each of your other Macs, in a way only \
             you can see (AirDrop to yourself, or Universal Clipboard). Never put it in the shared folder.",
    );
    if sync.unreadable > 0 {
        let n = sync.unreadable;
        let text = if n == 1 { "One Mac in the folder uses another key.".to_string() } else { format!("{n} Macs in the folder use another key.") };
        ui.label(RichText::new(format!("{text} Paste its key here to see its sessions.")).size(12.0).color(theme::needs_input()));
    }
    if let Some(error) = &sync.error {
        ui.label(RichText::new(error).size(12.0).color(theme::needs_input()));
    }
    help(
        ui,
        "For more protection in iCloud Drive, turn on Advanced Data Protection: System Settings › your name › \
             iCloud › Advanced Data Protection. iCloud then encrypts the folder end to end as well.",
    );
    outcome
}

fn linear_section(ui: &mut egui::Ui, linear: LinearPrefs) -> Option<Outcome> {
    let mut outcome = None;
    match &linear.connected {
        Some((workspace, name)) => {
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("Connected to {workspace} as {name}")).size(13.0).color(theme::text()));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Disconnect").clicked() {
                        outcome = Some(Outcome::DisconnectLinear);
                    }
                });
            });
            let synced = match (&linear.synced, linear.links.is_empty()) {
                (_, true) => "No folder syncs yet. Right-click a folder in the sidebar to pick its Linear project.".to_string(),
                (Some(ago), false) => format!("Syncing {}. Last synced {ago}.", linear.links.join(", ")),
                (None, false) => format!("Syncing {}.", linear.links.join(", ")),
            };
            help(ui, &synced);
        }
        None => {
            ui.add(egui::TextEdit::singleline(linear.paste).hint_text("Paste a personal API key (lin_api_…)").password(true).desired_width(f32::INFINITY));
            ui.add_enabled_ui(!linear.paste.trim().is_empty() && !linear.connecting, |ui| {
                let label = if linear.connecting { "Connecting…" } else { "Connect" };
                if ui.button(label).clicked() {
                    outcome = Some(Outcome::ConnectLinear(linear.paste.clone()));
                }
            });
            help(
                ui,
                "Make a key in Linear under Settings › Security & access › Personal API keys. It works in the \
                     workspace it was made in, and Huckit keeps it in your keychain.",
            );
        }
    }
    if let Some(error) = &linear.error {
        // Errors are worded to follow "Couldn't sync with Linear:".
        let mut shown: String = error.chars().take(1).flat_map(char::to_uppercase).chain(error.chars().skip(1)).collect();
        shown.push('.');
        ui.label(RichText::new(shown).size(12.0).color(theme::needs_input()));
    }
    help(
        ui,
        "A folder synced with a Linear project lists the open issues assigned to you there as to-dos. Send a \
             to-do to Linear from its menu to make it an issue, assigned to you. Titles and checking off sync \
             both ways, about once a minute.",
    );
    outcome
}

fn heading(ui: &mut egui::Ui, title: &str) {
    ui.add_space(14.0);
    ui.label(RichText::new(title).size(14.5).strong().color(theme::text()));
    ui.add_space(4.0);
}
