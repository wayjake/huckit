//! Help: how Huckit works and every key, in four pages. The ? at the top right
//! of the window opens it, and so does ⌘/.

use eframe::egui::{self, Key, Modifiers, RichText, Stroke, Vec2};

use crate::dialog;
use crate::intro::{self, keycap};
use crate::state::Keymap;
use crate::theme;

const WIDTH: f32 = 660.0;
const KEY_COLUMN: f32 = 104.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Basics,
    Claude,
    Editor,
    Keys,
}

const PAGES: [(Page, &str); 4] =
    [(Page::Basics, "Basics"), (Page::Claude, "Claude"), (Page::Editor, "Editor"), (Page::Keys, "All keys")];

/// The open Help window: its page, and which keymap the Editor page shows.
#[derive(Clone, Copy, Debug)]
pub struct Help {
    pub page: Page,
    pub keys: Keymap,
}

impl Help {
    pub fn new(keys: Keymap) -> Help {
        Help { page: Page::Basics, keys }
    }
}

pub enum Outcome {
    Open,
    Close,
    Intro,
    Prefs,
    WhatsNew,
}

pub fn show(ctx: &egui::Context, help: &mut Help, keymap: Keymap) -> Outcome {
    let (escape, left, right, page_up, page_down) = ctx.input_mut(|i| {
        (
            i.consume_key(Modifiers::NONE, Key::Escape),
            i.consume_key(Modifiers::NONE, Key::ArrowLeft),
            i.consume_key(Modifiers::NONE, Key::ArrowRight),
            i.consume_key(Modifiers::NONE, Key::PageUp) || i.consume_key(Modifiers::NONE, Key::ArrowUp),
            i.consume_key(Modifiers::NONE, Key::PageDown) || i.consume_key(Modifiers::NONE, Key::ArrowDown),
        )
    });
    let at = PAGES.iter().position(|(p, _)| *p == help.page).unwrap_or(0);
    if left {
        help.page = PAGES[(at + PAGES.len() - 1) % PAGES.len()].0;
    } else if right {
        help.page = PAGES[(at + 1) % PAGES.len()].0;
    }

    let screen = ctx.content_rect();
    let ((close, outcome), outside) = dialog::modal(ctx, WIDTH, |ui| {
        let mut outcome = Outcome::Open;
        let mut close = false;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Help").size(19.0).strong().color(theme::text()));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(egui::Button::new(RichText::new("Done").strong())).clicked() {
                    close = true;
                }
            });
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for (page, name) in PAGES {
                let on = help.page == page;
                let text = RichText::new(name).size(13.5).color(if on { theme::text() } else { theme::muted() });
                if ui.add(egui::Button::new(text).selected(on).min_size(Vec2::new(64.0, 24.0))).clicked() {
                    help.page = page;
                }
            }
        });
        ui.add_space(6.0);
        ui.separator();
        // Room for the title, tabs and footer, in a window as short as 320.
        let height = (screen.height() * 0.62).min(560.0).min(screen.height() - 250.0).max(60.0);
        egui::ScrollArea::vertical().max_height(height).auto_shrink([false, true]).show(ui, |ui| {
            if page_up || page_down {
                let step = height * 0.8;
                ui.scroll_with_delta(Vec2::new(0.0, if page_up { step } else { -step }));
            }
            ui.add_space(4.0);
            match help.page {
                Page::Basics => basics(ui),
                Page::Claude => claude(ui),
                Page::Editor => editor(ui, help, keymap),
                Page::Keys => all_keys(ui),
            }
            ui.add_space(6.0);
        });
        ui.separator();
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if ui.button("Show the intro again").clicked() {
                outcome = Outcome::Intro;
            }
            if ui.button("Preferences…  ⌘,").clicked() {
                outcome = Outcome::Prefs;
            }
            if ui.button("What's new").clicked() {
                outcome = Outcome::WhatsNew;
            }
        });
        ui.add_space(4.0);
        // The keys on the left, the version on the right, on a line of their
        // own: at a readable size they don't fit beside the buttons.
        ui.horizontal(|ui| {
            ui.label(RichText::new("← → to change page · ↑ ↓ to scroll · Esc to close").small().color(theme::muted()));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("{} · github.com/wayjake/huckit/issues", intro::version_label()))
                        .small()
                        .color(theme::muted()),
                );
            });
        });
        (close, outcome)
    });
    if close || outside || escape {
        return Outcome::Close;
    }
    outcome
}

// ---- pages -----------------------------------------------------------------

fn basics(ui: &mut egui::Ui) {
    para(
        ui,
        "Huckit runs shells and Claude Code sessions in tabs, and sorts the tabs by the project they're in, \
         so you can keep many sessions going and still see which one needs you.",
    );
    section(ui, "Tabs live in folders");
    para(
        ui,
        "A tab belongs to the git repo it's in, or to its folder outside a repo. cd into another project and \
         the tab moves with you in the sidebar.",
    );
    keys(
        ui,
        &[
            ("⌘T", "A new shell in this tab's folder."),
            ("⌘⇧T", "A new shell in your start folder, wherever you are. Set it in Preferences (⌘,); it's your home folder until you do."),
            ("⌘N", "A new tab in a folder you pick. Recent folders come first; type to search, or type a path like Desktop/site. Tab looks inside the selected folder. ⌘Enter starts Claude there."),
            ("⌘1 … ⌘9", "Jump to a folder. ⌘9 is always the last one."),
            ("⌃Tab", "The switcher: hold ⌃ and tap Tab to step through every pane, the last used first, then let go. A quick ⌃Tab flips between the last two."),
            ("⌘L", "The launchpad: every pane as a live square. Click one to go to it, or drag it to a new place. In an editor tab ⌘L is the editor's; the nine dots at the top right open it there."),
            ("⌃⌥Tab", "The next folder. ⌃⌥⇧Tab goes back."),
            ("⌘⇧]  ⌘⇧[", "The next or previous tab in this folder."),
            ("⌘W", "Close the tab."),
        ],
    );
    para(
        ui,
        "Right-click a tab to rename it. Drag the sidebar's right edge to make it wider. ⌘= and ⌘- with the \
         pointer over the sidebar make its text bigger or smaller, apart from the terminal's.",
    );
    section(ui, "Worktrees");
    para(
        ui,
        "A git worktree shows under the repo it belongs to, with the tabs working in it under it, Claude's \
         included. Click a worktree to see what changed in it since its base branch, in the editor: changed \
         files are colored in the file tree, changed lines get a bar in the gutter, and ⌘J goes to the next \
         change. The tree lists only changed files until you click changed above it or press ⌘L. Right-click a worktree to open a tab there or to remove it. Removing asks first, and keeps \
         a branch whose commits aren't merged.",
    );
    para(
        ui,
        "When a repo has edits that aren't committed yet, its row shows how many lines they add and remove \
         (+12 −3). Click that to see them in the editor, the same way. Untracked files aren't counted.",
    );
    section(ui, "What the sidebar icons mean");
    let spinner = "⠋";
    keys(
        ui,
        &[
            (spinner, "Claude is working. The tag beside the name says on what: bash, agent, edit…"),
            ("⠋ dim", "Its turn is over, but work it started is still running: background shells, subagents, monitors, or a loop. The tag says which; hover for details."),
            ("◆", "Claude is waiting on you: a permission prompt, or a question."),
            ("✓", "Claude finished while you were in another tab."),
            ("✻", "Claude is idle."),
            ("$", "A plain shell."),
            ("✎", "The editor."),
        ],
    );
    section(ui, "The fleet panel");
    para(
        ui,
        "At the bottom of the sidebar: every Claude session that needs you (it finished or is asking, the \
        longest wait first) or is running (the longest-running first), with how long. Click one to go to \
        it; opening a finished session takes it off the list, and one asking for a permission stays until \
        you answer. Click the header to fold the panel down to its counts.",
    );
    para(
        ui,
        "A Claude you start by typing claude can't report its status until Huckit's hooks are in Claude's \
        own settings. The panel offers to add them when it sees one, and Preferences (⌘,) can add or remove \
        them. They do nothing outside Huckit, and a Claude reads them when it starts.",
    );
    section(ui, "Session news");
    para(
        ui,
        "When several Claudes work in one repo, Huckit tells each what the others did: commits, branch \
        switches, merges on the remote, and how a turn ended in a shared checkout. Claude gets the news \
        with its next prompt or tool call. A session waiting on you whose branch was switched or rewritten \
        is told right away, unless you've typed there, and says what it means for its work. Turn it off in \
        Preferences (⌘,).",
    );
    section(ui, "Your other Macs");
    para(
        ui,
        "Turn on Your other Macs in Preferences (⌘,) and the sidebar lists the Claude sessions open on \
        your other Macs: hover one for its branch, what you asked and what Claude said last. The Macs share \
        a folder, iCloud Drive's unless you pick another, and each one writes its own file there, encrypted \
        with a key you copy from one Mac to the others. A Mac that quit or went quiet is dimmed. If macOS \
        won't let Huckit into iCloud Drive, the sidebar says so: turn Huckit on under Privacy & Security → \
        Full Disk Access in System Settings, then quit and reopen it.",
    );
    section(ui, "Links");
    para(
        ui,
        "Hold ⌘ over a link to see it underlined and where it goes, and ⌘-click to open it. Web, file and \
         mailto: links open; others are ignored.",
    );
    section(ui, "Updates");
    para(
        ui,
        "Huckit checks for a new release every hour, downloads it in the background, and installs it when you \
         quit, so the next launch is the new version. The sidebar's footer says when one is waiting, with \
         Restart now if you'd rather not wait. While Claude is working it asks first, and When idle restarts \
         as soon as Claude's turns and subagents are done. It never restarts on its own otherwise. Turn this \
         off in Preferences, and new releases are offered instead.",
    );
}

fn claude(ui: &mut egui::Ui) {
    para(ui, "Claude Code needs to be installed, with the claude command on your PATH.");
    keys(
        ui,
        &[
            ("⌘E", "Start Claude in this tab's folder."),
            ("⌘R", "Resume a past session of this folder, from Claude's list. ⌃A there shows every folder's."),
            ("⌘⇧E", "Start Claude in a new git worktree of this repo, after naming it."),
            ("⌘D", "Fork this session into a new tab, after naming it. The new tab has the whole conversation; the original carries on untouched."),
            ("⌘P", "Show or hide the panel of everything you've asked this session, with times."),
            ("⌘J", "Add a to-do for this session. ⌘Enter in the box adds it to the folder instead."),
            ("⇧Enter", "A new line in your prompt, without sending it."),
        ],
    );
    section(ui, "To-dos");
    para(
        ui,
        "A to-do is something you mean to come back to. One for a session is listed under its tab, even \
         while its prompts are folded, and stays after the tab closes: click it then to resume the session. \
         One for a folder (right-click the folder, or ⌘J in a shell tab) is listed under the folder; its \
         menu can start a Claude session on it. Check the box when it's done. Done to-dos fold into one \
         row, where you can bring one back. A folder with to-dos left stays in the sidebar after its last \
         tab closes.",
    );
    section(ui, "Linear");
    para(
        ui,
        "Paste a personal Linear API key in Preferences, then right-click a folder and pick the Linear \
         project its to-dos sync with. Open issues assigned to you there are listed as to-dos, with their \
         ID, and Send to Linear in a to-do's menu makes it an issue, assigned to you. Titles and checking \
         off sync both ways, about once a minute. Deleting a to-do here leaves its issue in Linear.",
    );
    section(ui, "Finding what you asked");
    para(
        ui,
        "Each Claude tab lists your prompts under it in the sidebar. Click one there or in the ⌘P panel to \
         scroll back to where you asked it; right-click to copy it. The arrow beside a tab folds its list.",
    );
    section(ui, "Model and effort");
    para(ui, "Under the open Claude tab, two badges show the model and effort level of Claude's latest reply.");
    section(ui, "Coming back");
    para(
        ui,
        "Quit, restart or update, and your tabs come back, with their Claude sessions resumed where they \
         were. Editor tabs come back too. A Claude that was mid-turn is told to carry on from its last \
         finished step, and what it had running in the background (shells, subagents, loops) is listed for \
         it to start again. Whatever it was in the middle of writing or thinking is lost.",
    );
}

fn editor(ui: &mut egui::Ui, help: &mut Help, keymap: Keymap) {
    para(
        ui,
        "⌘O opens a text editor in a new tab, for the folder you're in. It starts on a listing of the \
         folder: click a file, or use the arrows and Return. Type the start of a name to jump to it. \
         Hidden files are shown, dimmed; ⌘⇧. hides them, as in Finder. When Claude changes the open file, it reloads.",
    );
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new("Your editor keys:").size(13.5).color(theme::muted()));
        ui.label(RichText::new(keymap.label()).size(13.5).strong().color(theme::text()));
        ui.label(RichText::new("(change them in Preferences)").size(13.5).color(theme::muted()));
    });
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new("Show:").size(13.0).color(theme::muted()));
        for k in [Keymap::Standard, Keymap::Vim] {
            if ui.selectable_label(help.keys == k, format!("{} keys", k.label())).clicked() {
                help.keys = k;
            }
        }
    });
    match help.keys {
        Keymap::Standard => standard_keys(ui),
        Keymap::Vim => vim_keys(ui),
    }
    section(ui, "Everywhere in the editor");
    keys(
        ui,
        &[
            ("⌘B", "Show or hide the file tree. Drag its edge to resize it."),
            ("⌃O", "Back to the folder listing; Esc there returns to the file."),
            ("Caps Lock", "Esc, while an editor tab is in front. Turn it off in Preferences."),
            ("⌘J  ⌘⇧J", "Next or previous change, when it's showing a worktree's changes."),
            ("⌘L", "List only the changed files in the tree, or all of them, when it's showing a worktree's changes."),
            ("⌘W  ⌃Q", "Quit the editor, which closes its tab. Unsaved edits get a Save / Don't save prompt."),
        ],
    );
    para(
        ui,
        "Close a tab with unsaved edits and they're kept: the editor reopens that file with them next \
         time it starts in that folder.",
    );
}

fn standard_keys(ui: &mut egui::Ui) {
    section(ui, "Standard keys");
    keys(
        ui,
        &[
            ("⌘S", "Save."),
            ("⌘Z  ⌘⇧Z", "Undo, redo."),
            ("⌘C ⌘X ⌘V", "Copy, cut, paste."),
            ("⌘A", "Select all."),
            ("⌘F", "Find. Return for the next match, ⇧Return for the previous one, Esc to close."),
            ("⌃W", "Close the file."),
            ("⌃R", "Reload the file from disk."),
            ("⌥← ⌥→", "By word. ⌘← ⌘→ to the line's start or end, ⌘↑ ⌘↓ to the top or bottom."),
            ("⇧ + move", "Select while moving."),
            ("⌥⌫  ⌘⌫", "Delete a word, delete to the line's start."),
            ("Tab  ⇧Tab", "Indent, or indent and outdent the selected lines."),
        ],
    );
    para(ui, "In other terminals, ⌘ keys don't reach the editor; use ⌃S, ⌃Z, ⌃F and so on instead.");
}

fn vim_keys(ui: &mut egui::Ui) {
    para(
        ui,
        "The editor starts in Normal mode, where keys move and edit. The status line shows the mode. \
         Counts work: 3dd, 2w.",
    );
    section(ui, "Modes");
    keys(
        ui,
        &[
            ("i  a  I  A", "Type before or after the cursor, or at the line's start or end."),
            ("o  O", "Open a line below or above, and type there."),
            ("v  V", "Select characters or whole lines (Visual mode)."),
            ("Esc", "Back to Normal mode."),
        ],
    );
    section(ui, "Moving");
    keys(
        ui,
        &[
            ("h j k l", "Left, down, up, right. The arrows work too."),
            ("w  b  e", "Next word, back a word, end of word. W B E for words with punctuation."),
            ("0  ^  $", "Line start, first non-blank, line end."),
            ("gg  G", "Top, bottom. 12G goes to line 12, and so does :12."),
            ("f t F T", "To (or just before) a character on the line. ; and , repeat."),
            ("%", "The matching bracket."),
            ("{  }", "Previous or next blank line."),
            ("H  M  L", "Top, middle and bottom of the screen."),
            ("⌃D ⌃U ⌃F ⌃B", "Half a page down or up, a page down or up."),
        ],
    );
    section(ui, "Editing");
    keys(
        ui,
        &[
            ("d  c  y", "Delete, change, copy (yank), with a motion: dw, c$, y}. Doubled for lines: dd cc yy."),
            ("iw aw i\" i(", "Text objects: ciw changes a word, di( empties brackets, ya\" copies a string."),
            ("x  X", "Delete the character under or before the cursor."),
            ("s  S", "Change a character, change the line."),
            ("D  C  Y", "Delete or change to the line's end, copy the line."),
            ("p  P", "Paste after or before. Line copies paste as lines."),
            ("r  ~  J", "Replace a character, toggle case, join lines."),
            (">>  <<", "Indent, outdent."),
            ("u  ⌃R", "Undo, redo."),
            (".", "Repeat the last change."),
        ],
    );
    section(ui, "Files and search");
    keys(
        ui,
        &[
            (":w", "Save. :wq or :x saves and quits, :q quits, :q! quits without saving."),
            (":e!", "Reload the file from disk, dropping your edits."),
            ("/  ?", "Search forward or back. Return goes there, Esc goes back."),
            ("n  N", "The next or previous match. * and # search for the word under the cursor."),
        ],
    );
    para(
        ui,
        "⌘ shortcuts still work in every mode: ⌘S, ⌘Z, ⌘F, ⌘C and ⌘V. Yanks also go to the system \
         clipboard, and p pastes from it when you've copied something newer elsewhere.",
    );
    para(
        ui,
        "Not there yet: named registers, marks, macros, visual block mode, :s and other ex commands, \
         and counts on inserts.",
    );
}

fn all_keys(ui: &mut egui::Ui) {
    section(ui, "Tabs and folders");
    keys(
        ui,
        &[
            ("⌘T", "New shell in this tab's folder."),
            ("⌘⇧T", "New shell in your start folder (Preferences)."),
            ("⌘N", "New tab in a folder you pick. ⌘Enter starts Claude there."),
            ("⌘E", "New Claude session in this tab's folder."),
            ("⌘R", "Resume a past Claude session of this folder."),
            ("⌘⇧E", "New Claude session in a new git worktree, after naming it."),
            ("⌘O", "Edit files in this tab's folder."),
            ("⌘D", "Fork the Claude session into a new tab."),
            ("⌘P", "Show or hide what you asked this Claude session."),
            ("⌘J", "Add a to-do for this session, or for the folder in a shell tab. Not in an editor tab, which keeps its own ⌘J."),
            ("⌘W", "Close the tab."),
            ("⌘1 … ⌘9", "Jump to a folder (⌘9 is the last one)."),
            ("⌃Tab  ⌃⇧Tab", "The switcher: hold ⌃ and tap Tab through every pane, the last used first. Let go of ⌃ to go there."),
            ("⌘L", "The launchpad: every pane as a live square, to click into or drag to a new place. Not in an editor tab, which keeps its own ⌘L; use the nine dots at the top right."),
            ("⌘\\", "Desk mode: hide the sidebar and show the pane as a window, with every pane in the top bar."),
            ("⌃⌘F", "Full screen."),
            ("⌃⌥Tab  ⌃⌥⇧Tab", "Next or previous folder."),
            ("⌘⇧]  ⌘⇧[", "Next or previous tab in this folder. ⌘⌥↓ and ⌘⌥↑ too."),
        ],
    );
    section(ui, "In the terminal");
    keys(
        ui,
        &[
            ("⌘C  ⌘V", "Copy the selection, paste."),
            ("⌘K", "Clear the scrollback."),
            ("⌘-click", "Open the link under the pointer."),
            ("⌘=  ⌘-  ⌘0", "Bigger, smaller, normal size, for the pane under the pointer: the terminal, the sidebar or the ⌘P panel."),
            ("⇧Enter", "A newline in Claude's prompt, without sending."),
        ],
    );
    section(ui, "The app");
    keys(
        ui,
        &[
            ("⌘B", "Overview: what's waiting on you (longest first), what's working, recent sessions, and each project. It also opens after 10 minutes away; change that in Preferences."),
            ("⌘,", "Preferences: the editor's keys, update checks, the overview, session news, and your other Macs."),
            ("⌘/", "This help."),
            ("⌘Q", "Quit. Your tabs come back next time."),
        ],
    );
}

// ---- pieces ----------------------------------------------------------------

fn section(ui: &mut egui::Ui, title: &str) {
    ui.add_space(10.0);
    ui.label(RichText::new(title).size(14.5).strong().color(theme::text()));
    ui.add_space(4.0);
}

fn para(ui: &mut egui::Ui, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).size(13.5).color(theme::muted())).wrap());
    ui.add_space(4.0);
}

fn keys(ui: &mut egui::Ui, rows: &[(&str, &str)]) {
    for (key, text) in rows {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            ui.allocate_ui(Vec2::new(KEY_COLUMN, 18.0), |ui| {
                ui.set_min_width(KEY_COLUMN);
                keycap(ui, key);
            });
            ui.add(egui::Label::new(RichText::new(*text).size(13.5).color(theme::text())).wrap());
        });
        ui.add_space(3.0);
    }
}

/// The ? button: a circle with a question mark, drawn rather than taken from
/// a font.
pub fn draw_help_icon(painter: &egui::Painter, center: egui::Pos2, color: egui::Color32) {
    painter.circle_stroke(center, 7.0, Stroke::new(1.3, color));
    painter.text(center + Vec2::new(0.0, 0.5), egui::Align2::CENTER_CENTER, "?", egui::FontId::proportional(11.0), color);
}

/// The Preferences button: three sliders.
pub fn draw_prefs_icon(painter: &egui::Painter, center: egui::Pos2, color: egui::Color32) {
    let stroke = Stroke::new(1.3, color);
    for (dy, knob) in [(-4.5, 3.0), (0.0, -3.0), (4.5, 1.0)] {
        let y = center.y + dy;
        painter.line_segment([egui::pos2(center.x - 6.5, y), egui::pos2(center.x + 6.5, y)], stroke);
        painter.circle_filled(egui::pos2(center.x + knob, y), 1.9, theme::rgb(theme::bg()));
        painter.circle_stroke(egui::pos2(center.x + knob, y), 1.9, stroke);
    }
}
