//! The first-run intro: three short cards with the basics and a note that
//! this is a beta, then a choice of keys for the editor. It opens on first
//! launch, and again from the footer and from Help. Someone who saw the intro
//! before the keymap choice existed gets just that card, once.

use eframe::egui::{self, Align2, Color32, FontId, Key, Margin, Order, RichText, Sense, Stroke, Vec2};

use crate::state::Keymap;
use crate::theme;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// "alpha" or "beta", from the version's pre-release part; empty for a release.
pub fn stage() -> &'static str {
    let pre = VERSION.split_once('-').map_or("", |(_, pre)| pre);
    ["alpha", "beta"].into_iter().find(|s| pre.starts_with(s)).unwrap_or("")
}

/// The version as the footers show it: "beta 0.1.0-beta.1".
pub fn version_label() -> String {
    format!("{} {VERSION}", stage()).trim_start().to_string()
}
pub const STEPS: usize = 4;
/// The card that asks which keys the editor should use.
pub const KEYMAP_STEP: usize = 3;
const FEEDBACK: &str = "github.com/wayjake/huckit/issues";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Choice {
    Next,
    Back,
    Close,
    Pick(Keymap),
}

/// The keys that move through the intro. While it is open, every other key
/// belongs to it, so none of them reach the shell. On the keymap card, ↑ and
/// ↓ (or 1 and 2) pick, since ← and → move between cards.
pub fn key_choice(key: Key, step: usize) -> Option<Choice> {
    match key {
        Key::ArrowRight | Key::Enter => Some(Choice::Next),
        Key::ArrowLeft => Some(Choice::Back),
        Key::Escape => Some(Choice::Close),
        Key::ArrowUp | Key::Num1 if step == KEYMAP_STEP => Some(Choice::Pick(Keymap::Standard)),
        Key::ArrowDown | Key::Num2 if step == KEYMAP_STEP => Some(Choice::Pick(Keymap::Vim)),
        _ => None,
    }
}

/// One line of a card: a keycap and what it does, or plain text when `key`
/// is empty.
struct Line {
    key: &'static str,
    text: &'static str,
}

const fn key(key: &'static str, text: &'static str) -> Line {
    Line { key, text }
}

const fn plain(text: &'static str) -> Line {
    Line { key: "", text }
}

struct Card {
    title: &'static str,
    /// The beta notice, shown above the lines on the first card.
    notice: bool,
    lines: &'static [Line],
}

const CARDS: [Card; STEPS - 1] = [
    Card {
        title: "Welcome to Huckit",
        notice: true,
        lines: &[plain(
            "A terminal for running many Claude Code sessions, grouped by the project folder they're in.",
        )],
    },
    Card {
        title: "Tabs live in folders",
        notice: false,
        lines: &[
            key("⌘T", "A new shell in this folder."),
            key("⌘N", "A new shell in another folder. Recent ones come first, or type to search."),
            key("⌘1–9", "Jump to a folder. Tabs group under the project they're in."),
            key("⌃Tab", "Next Claude session. ⌃⌥Tab is the next folder, and ⌘⇧] ⌘⇧[ move between tabs in one."),
            plain("cd into another project and the tab moves with you in the sidebar."),
        ],
    },
    Card {
        title: "Working with Claude",
        notice: false,
        lines: &[
            key("⌘E", "Start Claude Code in this folder. It needs the claude command on your PATH."),
            key("⌘R", "Pick a past Claude session of this folder to resume."),
            key("⌘D", "Fork the current session into a new tab, and name it. The conversation carries over."),
            key("⌘P", "List every prompt you've sent this session, to find where you asked something."),
            plain("Shift+Enter starts a new line in Claude without sending."),
        ],
    },
];

/// Draws the intro for `step`, with `keymap` picked on the keymap card, and
/// reports a click on one of its buttons.
pub fn show(ctx: &egui::Context, step: usize, keymap: Keymap) -> Option<Choice> {
    let screen = ctx.content_rect();
    let mut choice = None;

    // A dimmed layer over the window. It takes the clicks, so the terminal
    // behind it doesn't see them.
    egui::Area::new(egui::Id::unique("intro-backdrop"))
        .order(Order::Foreground)
        .anchor(Align2::LEFT_TOP, Vec2::ZERO)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(screen.size(), Sense::CLICK | Sense::DRAG);
            ui.painter().rect_filled(rect, 0.0, theme::backdrop());
            // Tab and clicks stay in the dialog: what's behind it can't take
            // focus.
            ui.memory_mut(|m| m.set_modal_layer(ui.layer_id()));
        });

    egui::Area::new(egui::Id::unique("intro-card"))
        .order(Order::Tooltip)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ctx, |ui| {
            ui.set_max_width(460.0);
            egui::Frame::new()
                .fill(theme::sidebar_bg())
                .stroke(Stroke::new(1.0, theme::sidebar_active()))
                .corner_radius(12)
                .inner_margin(Margin::same(24))
                .show(ui, |ui| {
                    choice = if step == KEYMAP_STEP { keymap_card(ui, keymap) } else { card(ui, step) };
                });
        });

    choice
}

fn card(ui: &mut egui::Ui, step: usize) -> Option<Choice> {
    let mut choice = None;
    let card = &CARDS[step.min(CARDS.len() - 1)];

    ui.horizontal(|ui| {
        ui.label(RichText::new(card.title).font(FontId::proportional(20.0)).strong().color(theme::text()));
        if step == 0 && !stage().is_empty() {
            egui::Frame::new()
                .fill(theme::claude())
                .corner_radius(4)
                .inner_margin(Margin::symmetric(6, 1))
                .show(ui, |ui| {
                    ui.label(RichText::new(stage().to_uppercase()).small().strong().color(theme::sidebar_bg()));
                });
        }
    });
    ui.add_space(12.0);

    for line in card.lines {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            if !line.key.is_empty() {
                ui.allocate_ui(Vec2::new(64.0, 20.0), |ui| {
                    egui::Frame::new()
                        .fill(theme::sidebar_active())
                        .corner_radius(4)
                        .inner_margin(Margin::symmetric(6, 2))
                        .show(ui, |ui| {
                            ui.label(RichText::new(line.key).monospace().size(13.0).color(theme::text()));
                        });
                });
            }
            let text = RichText::new(line.text).size(14.0).color(if line.key.is_empty() { theme::muted() } else { theme::text() });
            ui.add(egui::Label::new(text).wrap());
        });
        ui.add_space(8.0);
    }

    if card.notice {
        stage_notice(ui);
        ui.add_space(4.0);
        ui.label(RichText::new(format!("Version {VERSION}. Bug reports and ideas: {FEEDBACK}")).small().color(theme::muted()));
    }

    ui.add_space(18.0);
    if let Some(c) = buttons(ui, step, "← → to move · Esc to skip") {
        choice = Some(c);
    }
    choice
}

/// Skip, Back and Next (Start on the last card), and the step dots.
fn buttons(ui: &mut egui::Ui, step: usize, hint: &str) -> Option<Choice> {
    let mut choice = None;
    let last = step + 1 == STEPS;
    ui.horizontal(|ui| {
        if !last && ui.add(egui::Button::new(RichText::new("Skip").color(theme::muted())).frame(false)).clicked() {
            choice = Some(Choice::Close);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let label = if last { "Start" } else { "Next" };
            if ui.add(egui::Button::new(RichText::new(label).strong())).clicked() {
                choice = Some(Choice::Next);
            }
            if step > 0 && ui.button("Back").clicked() {
                choice = Some(Choice::Back);
            }
        });
    });
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        dots(ui, step);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new(hint).small().color(theme::muted()));
        });
    });
    choice
}

/// The last card: which keys the editor uses.
fn keymap_card(ui: &mut egui::Ui, keymap: Keymap) -> Option<Choice> {
    let mut choice = None;
    ui.label(RichText::new("Pick your editor keys").font(FontId::proportional(20.0)).strong().color(theme::text()));
    ui.add_space(8.0);
    ui.add(
        egui::Label::new(
            RichText::new("⌘O opens a text editor in a new tab, for checking Claude's work. Which keys should it use?")
                .size(14.0)
                .color(theme::text()),
        )
        .wrap(),
    );
    ui.add_space(12.0);
    for option in [Keymap::Standard, Keymap::Vim] {
        if keymap_option(ui, option, keymap == option).clicked() {
            choice = Some(Choice::Pick(option));
        }
        ui.add_space(8.0);
    }
    ui.label(RichText::new("You can change this any time in Preferences (⌘,).").small().color(theme::muted()));
    ui.add_space(18.0);
    if let Some(c) = buttons(ui, KEYMAP_STEP, "↑ ↓ to pick · Enter to start") {
        choice = Some(c);
    }
    choice
}

/// What each keymap is, in a line, and a few of its keys.
pub fn keymap_blurb(keymap: Keymap) -> (&'static str, &'static [(&'static str, &'static str)]) {
    match keymap {
        Keymap::Standard => (
            "Like most Mac editors. Type anywhere, and use the shortcuts you know.",
            &[("⌘S", "save"), ("⌘F", "find"), ("⌘Z", "undo"), ("⇧ arrows", "select")],
        ),
        Keymap::Vim => (
            "Modal editing. Normal mode moves and edits; i switches to typing.",
            &[("hjkl", "move"), ("ciw", "change word"), (":w", "save"), (":q", "quit")],
        ),
    }
}

/// One keymap as a card to click. Shared with Preferences.
pub fn keymap_option(ui: &mut egui::Ui, keymap: Keymap, selected: bool) -> egui::Response {
    let (blurb, keys) = keymap_blurb(keymap);
    let stroke = if selected { Stroke::new(1.5, theme::claude()) } else { Stroke::new(1.0, theme::border()) };
    let inner = egui::Frame::new()
        .stroke(stroke)
        .fill(if selected { theme::sidebar_hover() } else { Color32::TRANSPARENT })
        .corner_radius(8)
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                radio(ui, selected);
                ui.label(RichText::new(keymap.label()).size(15.0).strong().color(theme::text()));
            });
            ui.add_space(2.0);
            ui.add(egui::Label::new(RichText::new(blurb).size(13.0).color(theme::muted())).wrap());
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for (key, what) in keys {
                    keycap(ui, key);
                    ui.label(RichText::new(*what).size(12.5).color(theme::muted()));
                    ui.add_space(6.0);
                }
            });
        });
    let response = ui
        .interact(inner.response.rect, ui.scope_id().with(("keymap", keymap.label())), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    // VoiceOver reads the card as a radio button with its name and blurb.
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::RadioButton, true, selected, format!("{}. {blurb}", keymap.label()))
    });
    if response.has_focus() {
        ui.painter().rect_stroke(
            inner.response.rect.expand(3.0),
            10,
            Stroke::new(2.0, theme::text()),
            egui::StrokeKind::Outside,
        );
    }
    response
}

fn radio(ui: &mut egui::Ui, on: bool) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
    let c = rect.center();
    ui.painter().circle_stroke(c, 6.0, Stroke::new(1.5, if on { theme::claude() } else { theme::muted() }));
    if on {
        ui.painter().circle_filled(c, 3.0, theme::claude());
    }
}

/// A key drawn as a keycap.
pub fn keycap(ui: &mut egui::Ui, key: &str) {
    egui::Frame::new()
        .fill(theme::sidebar_active())
        .corner_radius(4)
        .inner_margin(Margin::symmetric(6, 1))
        .show(ui, |ui| {
            // Monospace keeps letters like `f t F T` apart; Menlo draws ⌘ and
            // ⇧ too small, so keys with those use the proportional font.
            let text = RichText::new(key).size(12.5).color(theme::text());
            ui.label(if key.is_ascii() { text.monospace() } else { text });
        });
}

/// A notice that this is a beta: what to expect, and where to report it.
fn stage_notice(ui: &mut egui::Ui) {
    egui::Frame::new()
        .stroke(Stroke::new(1.0, theme::claude()))
        .corner_radius(8)
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.label(
                RichText::new(
                    "This is a beta. Expect some rough edges, and settings that may change between builds. \
                     Use it, and tell us what goes wrong.",
                )
                .size(13.5)
                .color(theme::text()),
            );
        });
    ui.add_space(8.0);
}

fn dots(ui: &mut egui::Ui, step: usize) {
    ui.spacing_mut().item_spacing.x = 6.0;
    for i in 0..STEPS {
        let color = if i == step { theme::claude() } else { theme::sidebar_active() };
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(7.0), Sense::hover());
        ui.painter().circle_filled(rect.center(), 3.5, color);
    }
}
