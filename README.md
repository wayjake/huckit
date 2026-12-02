<p align="center">
  <img src="assets/icon.png" width="112" alt="nu-shell icon">
</p>

<h1 align="center">nu-shell</h1>

<p align="center">
  A macOS terminal for running many Claude Code sessions at once.
</p>

<p align="center">
  <img src="assets/screenshot.png" alt="nu-shell: folders in the sidebar, each with its shell tabs, and a shell in the main pane" width="860">
</p>

Tabs are grouped by the project folder they're in, and Claude sessions can be
forked into a new tab with one key.

> **Alpha.** nu-shell is early software. Expect rough edges, and settings may
> change between builds. Bug reports and ideas are welcome in
> [Issues](https://github.com/wayjake/nu-shell/issues).

## Install

Requirements: an Apple silicon Mac on macOS 12 or later. Claude sessions also
need [Claude Code](https://code.claude.com/docs/en/overview) installed, with
`claude` on your PATH.

1. Download `nu-shell-<version>-arm64.dmg` from
   [Releases](https://github.com/wayjake/nu-shell/releases/latest).
2. Open the disk image and drag **nu-shell** onto **Applications**.
3. Open nu-shell. It's signed and notarized by Apple, so it opens without a
   warning.

After that, new releases arrive through the app. It checks GitHub and offers
an update in the sidebar footer.

To build from source instead, `scripts/install-app.sh` builds and installs
`/Applications/nu-shell.app`. Quit nu-shell before reinstalling. Set
`APP_DIR=~/Applications` to install somewhere else. To make the disk image,
run `scripts/make-dmg.sh`; it writes `target/release-dist/`.

## Run from source

```sh
cargo run --release                     # restores your last tabs
cargo run --release -- ~/Work/foo       # also opens a shell in ~/Work/foo
cargo run --release -- --claude .       # also opens a Claude session here
```

## Keys

| Key | Does |
|---|---|
| ⌘T | New shell in the current tab's folder |
| ⌘E | New Claude session in the current tab's folder |
| ⌘D | Fork the current Claude session into a new tab |
| ⌘P | Show or hide the panel of what you asked this Claude session |
| ⌘W | Close tab |
| ⌘1 … ⌘9 | Jump to folder (⌘9 is the last one) |
| ⌃Tab / ⌃⇧Tab | Next / previous folder |
| ⌘⇧] / ⌘⇧[ (or ⌘⌥↓ / ⌘⌥↑) | Next / previous tab in this folder |
| ⌘C / ⌘V | Copy selection / paste |
| ⌘K | Clear scrollback |
| ⌘-click | Open the link under the pointer (hold ⌘ to see it underlined) |
| ⌘= / ⌘- / ⌘0 | Font size |

Links are found two ways: links a program marks up (OSC 8, which Claude Code
uses), and plain `http://`, `https://` and `file://` URLs in the text, including
ones that wrap onto the next line. Holding ⌘ over one underlines it and shows
where it goes at the bottom of the window. Only web, file and `mailto:` links
open, since a marked-up link can point anywhere.

Option is sent as Meta. Shift+Enter sends ESC CR, the same bytes as Option+Enter, which Claude Code reads as a newline rather than submit.

## How it works

**Folders.** Every 400 ms the app asks macOS for each tab's shell cwd. A tab
belongs to the git repo containing that directory, or to the directory itself
outside a repo. `cd` into another project and the tab moves to that folder.
New tabs open in the focused tab's live cwd.

**Claude sessions.** nu-shell picks the session ID for every Claude it starts:
`claude --session-id <id>`. Forking runs
`claude --resume <parent> --fork-session --session-id <child>` in a new tab
in the same folder. The child gets the parent's whole conversation and its own
ID, and the parent's transcript is untouched. For a `claude` you typed by hand,
fork falls back to `--continue --fork-session`, which forks the most recent
conversation in that folder.

**Status.** Claude is launched with a `--settings` layer that adds hooks
(SessionStart, UserPromptSubmit, PostToolUse, Stop, Notification, SessionEnd).
Each hook writes its payload to
`~/Library/Application Support/nu-shell/hooks/<tab>.<event>.json`, with the
tab found through `NU_SHELL_TAB_ID`. The sidebar shows the result:

| Icon | Means |
|---|---|
| ⠋ (spinning) | working |
| ◆ | waiting on you (permission prompt, or idle) |
| ✓ | finished while you were elsewhere |
| ✻ | idle |
| $ | plain shell |

Hooks also report the live session ID, which changes on `/clear`, so fork
always forks what's on screen.

**What you asked.** Each Claude tab in the sidebar has your prompts listed
under it, one line each: the latest eight, with "⋯ N earlier" for the rest.
The arrow beside the tab collapses the list to a count. ⌘P opens a wider
panel with the full text and times. The prompts include messages you sent
while Claude was mid-turn. They're read from the session transcript: entries
whose `origin.kind` is `"human"`, so tool results and background-task notices
are left out. In a fork, the prompts inherited from the parent are dimmed.
After `/clear` the list starts over, because Claude starts a new session.

**Model and effort.** Under the open Claude tab, two badges show the model and
effort level, such as `Opus 5.5` and `high effort`. They come from Claude's latest
reply in the transcript, so after `/model` or `/effort` they change with the next
answer. Folding the tab's prompt list hides them.

**Sidebar width.** Drag the sidebar's right edge to resize it. The width is
saved with your tabs.

Click a prompt, in the sidebar or the panel, to scroll back to where you
asked it; the row flashes. Right-click copies it. Claude's fullscreen
renderer keeps the conversation to itself, so nu-shell pages through it with
PageUp/PageDown until the `❯ prompt` row is on screen. With the classic
renderer the conversation is in the scrollback, which is searched directly.
A prompt can't be found if `/compact` has folded it away, or if Claude
shows it differently from how it's stored (a large paste, for example).

**Restore.** Open tabs are saved to
`~/Library/Application Support/nu-shell/state.json`. Tabs that were running
Claude come back with `claude --resume <id>`.

**Updates.** A few seconds after launch, and every six hours after that, the
installed app asks GitHub whether a newer release exists. If one does, the
sidebar footer offers it. Nothing is downloaded until you click **Update and
restart**. The app then downloads the release's disk image, checks it against
the SHA-256 that GitHub publishes for it, quits, swaps in the new app, and
reopens it with your tabs. If Claude is mid-turn in any tab, it asks you to
click again first. Right-click the version label in the footer to check now,
or to turn automatic checks off. An app that isn't in a folder you can write
to (still on the disk image, or never moved out of Downloads) gets a download
link instead. Builds run with `cargo run` don't check on their own.

## Stack

Rust: [`alacritty_terminal`](https://crates.io/crates/alacritty_terminal) for
VT parsing and the PTY, and [`eframe`/egui](https://github.com/emilk/egui) on
wgpu/Metal for the window. The app's own footprint is about 75 MB, against
about 200 MB for each `claude` process it runs.

| File | Role |
|---|---|
| `src/session.rs` | One PTY and its terminal state. No UI, tested headlessly |
| `src/input.rs` | Keys, paste and mouse to escape sequences |
| `src/render.rs` | Paints the grid. Box-drawing characters are drawn as lines |
| `src/claude.rs` | Claude launch arguments, hook settings, reading hook state |
| `src/prompts.rs` | Reads your prompts from a session transcript |
| `src/seek.rs` | Finds a prompt's row on screen, for jumping back to it |
| `src/procinfo.rs` | Live cwd and foreground process via `proc_pidinfo` |
| `src/state.rs` | Saved tabs and folder grouping |
| `src/app.rs` | Sidebar, shortcuts, the terminal widget |
| `src/snapshot.rs` | Debug screenshots (see CLAUDE.md) |

`cargo test` runs the unit tests and headless PTY tests.

## Known limitations

- macOS only for now. The cwd and process lookups have Linux fallbacks, but nothing else has been tried there.
- No splits, no search, and only basic IME support (committed text only).
- The kitty keyboard protocol is off. Claude Code falls back to legacy key encoding, so Shift+Enter is sent as ESC CR.
- Forking a `claude` you started by hand forks the folder's most recent conversation, which may not be the one in that tab. Sessions started with ⌘E always fork exactly.
- New tabs run your full shell config. oh-my-zsh's update check can stop a tab at its `[Y/n]` prompt before Claude starts. Answer it, or set `DISABLE_AUTO_UPDATE=true`.
