<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="site/public/brand/huckit-lockup-on-dark.svg">
    <img src="site/public/brand/huckit-lockup-on-light.svg" width="440" alt="Huckit">
  </picture>
</p>

<h3 align="center">Send every Claude. Stay in control.</h3>

<p align="center">
  A macOS terminal for running many Claude Code sessions at once.<br>
  <a href="https://github.com/wayjake/huckit/releases">Download for Mac</a> · Apple silicon, macOS 12 or later
</p>

<p align="center">
  <img src="site/public/screenshots/Huckit-Multiple-Claude-Session-Management.png" alt="Huckit with three project folders in the sidebar. Each Claude tab lists the prompts asked in it, with model and effort badges, and the open session shows Claude editing code." width="860">
</p>

Running one Claude is easy. Running six across four repos means remembering
which tab is which, which one is waiting on you, and what you asked it an hour
ago. Huckit keeps track of that for you, so you can keep more sessions going
without losing the thread.

## Why "Huckit"

In off-road, to huck it is to point a truck or a dune buggy at a jump and
launch it as far as it'll go. It looks reckless, but the drivers who go
farthest are strapped into racing harnesses, running long-travel suspension,
and know where they'll land. Huckit is that gear for Claude Code. It doesn't
slow Claude down or drive for you. It shows you which session needs you, lets
you fork or isolate the risky idea, and brings everything back after a quit or
an update.

## What you get

- You see which Claude needs you. Each session in the sidebar shows whether
  it's working, waiting on you, or finished while you were in another tab, so
  you answer the one that's stuck instead of checking every tab.
- Your tabs sort themselves by project. A tab belongs to the git repo it's in
  and moves with you when you `cd` somewhere else. ⌘1 to ⌘9 jump between
  projects.
- You can try another idea without losing this one. ⌘D forks a Claude session
  into a new tab with the whole conversation, and the original carries on
  untouched.
- You remember what you asked. Each Claude tab lists your prompts under it.
  Click one to scroll back to where you asked it, or press ⌘P for the full text.
- You don't lose the thread on a long run. ⌘J adds a to-do to a session or a
  project, and it stays in the sidebar until you check it off, even after the
  tab closes. Link a project to Linear and the issues assigned to you there
  sync with it.
- Sessions in the same repo don't work against each other. When one commits,
  switches the branch, or finishes a turn in a shared checkout, Huckit tells
  the others there, and a session waiting on you whose branch changed says
  what that means for its work.
- You pick up where you left off. Quit, restart or update, and your tabs come
  back with their Claude sessions resumed.
- You can check Claude's work right there. ⌘O opens an editor in a new tab for
  the same folder, and it reloads when Claude changes the open file. Click a
  worktree in the sidebar to see what changed in it since its base branch, or
  a repo's **+12 −3** to see what isn't committed yet.
- It stays light. It's native Rust on Metal: about 75 MB for the app, against
  about 200 MB for each `claude` it runs.

> Huckit is beta software. Expect some rough edges, and settings may change
> between builds. Bug reports and ideas are welcome in
> [Issues](https://github.com/wayjake/huckit/issues).

## Install

Requirements: an Apple silicon Mac on macOS 12 or later. Claude sessions also
need [Claude Code](https://code.claude.com/docs/en/overview) installed, with
`claude` on your PATH.

1. Download `Huckit-<version>-arm64.dmg` from
   [Releases](https://github.com/wayjake/huckit/releases).
2. Open the disk image and drag **Huckit** onto **Applications**.
3. Open Huckit. It's signed and notarized by Apple, so it opens without a
   warning.

After that, new releases arrive through the app. It checks GitHub and offers
an update in the sidebar footer.

Huckit was called nu-shell up to 0.1.0-alpha.4, and those builds can't update
themselves to Huckit. Quit nu-shell first, then install Huckit as above and
delete `nu-shell.app`. On first launch Huckit copies nu-shell's saved tabs over.

To build from source instead, `scripts/install-app.sh` builds and installs
`/Applications/Huckit.app`. Quit Huckit before reinstalling. Set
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
| ⌘N | New shell in a folder you pick: recent folders first, then `~`. Type to search, or type a path such as `Desktop/site` (Tab looks inside the selected folder). ⌘Enter starts Claude there instead |
| ⌘E | New Claude session in the current tab's folder |
| ⌘⇧E | New Claude session in a new git worktree of this repo, after asking what to call it (`claude --worktree`) |
| ⌘R | Resume a past Claude session of the current tab's folder, from Claude's own list (⌃A there shows every folder's). Right-clicking a folder in the sidebar offers it too |
| ⌘O | Edit files in the current tab's folder (see [Editor](#editor)) |
| ⌘D | Fork the current Claude session into a new tab, after asking what to call it |
| ⌘P | Show or hide the panel of what you asked this Claude session |
| ⌘J | Add a to-do for this Claude session, or for the folder in a shell tab. ⌘Enter in the box adds it to the folder instead. An editor tab keeps its own ⌘J |
| ⌘W | Close tab |
| ⌘1 … ⌘9 | Jump to folder (⌘9 is the last one) |
| ⌃Tab / ⌃⇧Tab | The switcher: hold ⌃ and tap Tab (⇧Tab goes back) through every pane, the most recently used first; let go of ⌃ to go there. A quick ⌃Tab flips between the last two |
| ⌘L | The launchpad: every pane as a live square. Click one to zoom into it, drag one to a new place (the sidebar keeps that order within each folder), or use the arrows and Enter; ⌥ arrows move the selected pane. The nine-dot icon at the top right opens it too, including from an editor tab, which keeps ⌘L for itself |
| ⌘\ | Desk mode: the sidebar goes away, the pane is drawn as a window on a desk, and the top bar lists every pane |
| ⌃⌘F | Full screen |
| ⌃⌥Tab / ⌃⌥⇧Tab | Next / previous folder |
| ⌘⇧] / ⌘⇧[ (or ⌘⌥↓ / ⌘⌥↑) | Next / previous tab in this folder |
| ⌘C / ⌘V | Copy selection / paste |
| ⌘K | Clear scrollback |
| ⌘-click | Open the link under the pointer (hold ⌘ to see it underlined) |
| ⌘= / ⌘- / ⌘0 | Bigger, smaller, normal size for the pane under the pointer: the terminal's font, the sidebar, or the ⌘P panel. Each keeps its own size |
| ⌘B | Overview: which sessions are waiting on you (longest first), which are working, your recent sessions, and each project. It also opens by itself after 10 minutes with no input; change the wait or turn that off in Preferences. The grid icon at the top right opens it too |
| ⌘, | Preferences: light or dark (or as macOS is), the editor's keys, automatic updates, and the overview |
| ⌘/ | Help: how Huckit works, and every key. The **?** at the top right opens it too |

Links are found two ways: links a program marks up (OSC 8, which Claude Code
uses), and plain `http://`, `https://` and `file://` URLs in the text, including
ones that wrap onto the next line. Holding ⌘ over one underlines it and shows
where it goes at the bottom of the window. Only web, file and `mailto:` links
open, since a marked-up link can point anywhere.

Option is sent as Meta. Shift+Enter sends ESC CR, the same bytes as Option+Enter, which Claude Code reads as a newline rather than submit.

## Editor

<p align="center">
  <img src="site/public/screenshots/Huckit-Text-Editor.png" alt="The Huckit editor open on src/claude.rs, with Rust highlighting and the project's file tree on the right." width="860">
</p>

⌘O opens a text editor in a new tab, for the folder you're in. You can also
run it in any terminal as
`/Applications/Huckit.app/Contents/MacOS/huckit edit [path]` (an alias makes
that shorter). It opens on a listing of the
folder: click a file or folder to open it, or use the arrow keys and Return.
Type the start of a name to jump to it. Hidden files are shown, dimmed;
⌘⇧. hides them, as in Finder.
The path at the top is clickable, one folder at a time.

An open file has the folder's file tree on the right. Click a folder to fold
it, click a file to switch to it, and drag the divider to resize the tree.
**files ›** in the corner (or ⌃B) hides it. Click to place the cursor, drag to
select, and double- or triple-click to select a word or a line. The wheel
scrolls. Highlighting covers keywords, strings, comments, numbers and types
for the common languages (Rust, TypeScript and JavaScript, Python, Go, C,
shell, TOML, YAML, JSON, HTML, CSS, Markdown and a few more). There's nothing
beyond that: no completion and no language server.

The first launch asks which keys the editor should use: **Standard** (below,
like most Mac editors) or **Vim**. Change it any time in Preferences (⌘,);
editor tabs that are already open switch within a second.

| Key | Does |
|---|---|
| ⌘S / ⌃S | Save |
| ⌘Z / ⌃Z, ⌘⇧Z / ⌃Y | Undo, redo |
| ⌘C ⌘X ⌘V (or ⌃) | Copy, cut, paste |
| ⌘A | Select all |
| ⌘F / ⌃F | Find. Return for the next match, ⇧Return for the previous one, Esc to close |
| ⌘B / ⌃B | Show or hide the file tree |
| ⌘L / ⌃L | While showing changes, list only changed files in the tree, or all of them |
| ⌃O | Back to the folder listing (Esc there returns to the file) |
| ⌃W | Close the file |
| ⌃R | Reload the file from disk |
| ⌘W / ⌃Q | Quit the editor, which closes its tab. Unsaved edits get a Save / Don't save prompt |
| ⌥← ⌥→, ⌘← ⌘→, ⌘↑ ⌘↓ | By word, to line start or end, to the top or bottom (add ⇧ to select) |
| ⌥⌫, ⌘⌫ | Delete a word, delete to the start of the line |
| Tab / ⇧Tab | Indent, or indent and outdent the selected lines |

### Reviewing a worktree

Click a worktree in the sidebar and the editor opens in it, marking what
changed since the branch it was made from. That's usually the repo's main
branch. Huckit works it out from where the branch was created; the header
says which branch it picked (**vs main**). Changes count from where the two
branches last met, so later work on main doesn't show up. Commits,
uncommitted edits and new files all count.

Changed files are colored in the file tree and the listing, with **A** for
added and **M** for modified. A folder holding changes gets a dot. The file
tree lists only the changed files at first. Click **changed** above it (or
press ⌘L / ⌃L) to see all files, and again to go back. In an open
file, changed lines have a bar in the gutter: green for added and yellow for
changed. A red tick marks where lines were removed. ⌘J goes to the next
change and on to the next file. ⌘⇧J goes back. The marks follow Claude's
edits as it works. Clicking the worktree again goes back to this tab.

From a terminal, `huckit edit --diff` does the same in any git checkout, and
`--diff=<branch>` compares with a branch you choose (`--diff=HEAD` for what
isn't committed).

### Uncommitted changes

When a repo's own checkout (not a worktree) has edits that aren't committed,
its row in the sidebar shows their size: lines added in green and removed in
red, such as **+12 −3**. Staged and unstaged edits to tracked files count;
untracked files don't. Hover over it for the number of files. Click it and the
editor opens on those changes, the same way as for a worktree, but compared
with the last commit (**vs HEAD**), and lists new untracked files too.
Clicking it again goes back to that tab.
It goes away once everything is committed.

### Vim keys

With Vim keys the editor starts in Normal mode, and the status line shows the
mode. It covers what most edits need:

- Normal, Insert, Visual (`v`) and Visual Line (`V`) modes, with counts.
- Motions: `h j k l`, `w b e W B E`, `0 ^ $`, `gg G`, `f F t T ; ,`, `%`,
  `{ }`, `H M L`, `+ -`, and ⌃D ⌃U ⌃F ⌃B.
- `d c y > <` with a motion, a text object (`iw aw iW aW`, quotes, and
  `( ) { } [ ] < >`) or doubled (`dd cc yy >> <<`).
- `x X s S D C Y r J ~ p P u ⌃R .`, and `i a I A o O` to type.
- `/ ? n N * #` to search, and `:w :q :q! :wq :x :e! :<line>`.

⌘ shortcuts still work in every mode (⌘S, ⌘Z, ⌘F, ⌘B, ⌘C, ⌘V). Yanks and
deletes also go to the system clipboard, and `p` pastes from it when something
newer was copied elsewhere. Not covered: named registers, marks, macros,
visual block mode, `:s` and other ex commands, and counts on inserts. The
folder listing works the same with either keymap.

Terminals don't pass ⌘ keys to the programs in them, so Huckit sends ⌘ keys
it doesn't use itself to the editor as CSI-u keys with the Super modifier
(the kitty keyboard protocol's encoding), but only while the editor is in the
foreground. In other terminals, use the ⌃ keys. Esc goes to the editor as a
CSI-u key too, so `Esc` followed quickly by `:w` can't read as ⌥:.

While an editor tab is in front, Caps Lock is Esc. Huckit can't see Caps
Lock itself, and macOS ignores a quick tap of it, so Huckit remaps the key
with `hidutil` and puts it back as soon as you switch to another tab or app.
The mappings it replaced wait in `capslock.json` in the data folder, so the
next launch puts them back if Huckit quits without doing so. If you already
remap Caps Lock, it leaves yours alone. Turn it off in Preferences (⌘,).

When the open file changes on disk (Claude edited it, say) and you have no
unsaved edits, it reloads. If you do, the status line says so: ⌃R takes the
version on disk, ⌃S keeps yours. Closing the tab or quitting Huckit with
unsaved edits keeps them, and the editor reopens that file with them the next
time it starts in that folder. They stay unsaved until you save. Editor tabs
come back after a restart, like Claude tabs. Binary files, files over 32 MB and
files that aren't UTF-8 are shown read-only or not at all, so saving can never
change bytes you didn't edit. Line endings (LF or CRLF) and a missing final
newline are kept as they were.

## How it works

**Folders.** Every 400 ms the app asks macOS for each tab's shell cwd. A tab
belongs to the git repo containing that directory, or to the directory itself
outside a repo. `cd` into another project and the tab moves to that folder.
New tabs open in the focused tab's live cwd.

**Claude sessions.** Huckit picks the session ID for every Claude it starts:
`claude --session-id <id>`. Forking runs
`claude --resume <parent> --fork-session --session-id <child>` in a new tab
in the same folder. The child gets the parent's whole conversation and its own
ID, and the parent's transcript is untouched. A name given when forking goes to
Claude as `--name`, and is the tab's label in the sidebar. Right-click a tab
and choose Rename… to change it. For a `claude` you typed by hand,
fork falls back to `--continue --fork-session`, which forks the most recent
conversation in that folder.

**Status.** Claude is launched with a `--settings` layer that adds hooks
(SessionStart, UserPromptSubmit, PreToolUse, PostToolUse, Stop, Notification,
SessionEnd).
Each hook writes its payload to
`~/Library/Application Support/Huckit/hooks/<tab>.<event>.json`, with the
tab found through `HUCKIT_TAB_ID`. A hook from a `claude -p` or SDK session
started inside a tab (`CLAUDE_CODE_ENTRYPOINT=sdk-…`) is skipped, so it can't
take the tab over. The sidebar shows the result:

| Icon | Means |
|---|---|
| ⠋ (spinning) | working |
| ⠋ (dim, slower) | its turn is over, but work it started is still running in the background |
| ◆ | waiting on you (permission prompt, or idle) |
| ✓ | finished while you were elsewhere |
| ✻ | idle |
| $ | plain shell |

Beside the name, a short tag says what Claude is doing: the tool it's running
now (`bash`, `agent`, `edit`, `web`, `mcp`…), or after its turn, what it left
running: background shells, subagents, monitors and workflows, and `/loop`
loops or scheduled wakeups (`2 agents · loop`). Hover the tab for the details.
The current tool comes from PreToolUse. The background list comes from the
`background_tasks` and `session_crons` in Stop's payload, and it stays through
the next turn, since the tasks keep running. No hook fires when a background
task finishes, so the list is as of the last turn; Claude usually takes another
turn when one finishes, which refreshes it.

A `claude` typed at a shell prompt doesn't get `--settings`, so on its own it
can't report. When one is running without a status, the fleet panel offers
to add the same hooks to Claude's own settings (`~/.claude/settings.json`, or
`$CLAUDE_CONFIG_DIR/settings.json`), where every Claude finds them; so does
Preferences. Huckit backs the file up first, to
`~/Library/Application Support/Huckit/claude-settings-backup.json`, keeps
everything else in it as it was, and takes only its own hooks out again. The
hooks do nothing outside a Huckit tab, and a Claude reads them when it
starts. While they're there, the `--settings` Huckit gives the sessions it
starts leaves them out, and carries only the session news hooks.

Esc stops a turn without firing Stop, so on its own the last hook would
still say Claude is working. Claude records the interruption in the
transcript, and a turn interrupted after its latest hook counts as over.

**Fleet panel.** The bottom of the sidebar lists every Claude session that
**needs you** (its turn is over or it's asking; the longest wait first) or
is **running** a turn (the longest-running first), each with how long and
what it's running or left running in the background. Click one to go to it.
Opening a finished session takes it off the list; one asking for a
permission stays until you answer. Click the header to fold the panel down
to its counts, such as `1 NEEDS YOU · 2 RUNNING`; it stays folded across
restarts. Past eight sessions, the last line opens the overview (⌘B).

Hooks also report the live session ID, which changes on `/clear`, so fork
always forks what's on screen.

**Session news.** When two or more Claudes work in one repo, Huckit passes
on what each did to the others. It reads the branch and commit of every
checkout they're in, and the remote's default branch, every three seconds,
and keeps each turn's last message from the Stop hook. From those it writes
short notes:

- a branch got new commits (subjects and files), for every session in the repo;
- a checkout was switched to another branch, or its branch was reset,
  rebased or amended, for the sessions in that checkout;
- `origin/main` moved, as after a merged PR, for every session in the repo;
- a session finished a turn, and how it ended, for the others in its
  checkout, who are editing the same files.

A change is said to be by a session when it's the only one in that checkout
in or just out of a turn; otherwise the note doesn't say who. A checkout
whose HEAD is detached, as midway through a rebase, is left alone until it's
back on a branch.

Notes wait in `<data dir>/hooks/<tab>.inbox.json` until that tab's Claude
takes a prompt (or a background task's notice) or finishes a tool call. Then
a hook Huckit adds to every Claude it starts takes the file and gives Claude
the notes as `additionalContext`, framed as news from Huckit, not requests
from you. That starts no turn, so sessions can't set each other off. A
subagent's tool calls don't take the notes. A tab keeps its latest eight.

A switch or a rewrite under a session that's waiting for you is worth more
than a note. If you haven't typed in that tab since its turn ended, it isn't
asking you anything, and you aren't looking at it, Huckit pastes the news in
and presses Enter. The message asks Claude not to change anything, only to
tell you what the change means for its work. How that turn ends isn't
passed on, and a session is woken at most once every five minutes.
Otherwise the news waits for its next prompt. Turn this off in Preferences
under **Session news**.

**Your other Macs.** Turn on **Your other Macs** in Preferences and the
sidebar lists the Claude sessions open on your other Macs, above the fleet
panel. Hover one for its folder, its branch (and whether it's pushed or has
uncommitted changes), what you first and last asked, and what Claude said
at the end of its latest turn.

Each Mac writes one file about itself into a folder they all share, iCloud
Drive's `Huckit/sessions` unless you pick another, such as a Syncthing
folder. A Mac only writes its own file, so two can't overwrite each other.
It rewrites the file when a session changes, and at least once a minute as a
heartbeat. When Huckit quits it says so, and the other Macs dim its sessions
with "quit 3h ago". A Mac that stops without saying so (asleep, crashed, or
offline) is dimmed after five minutes with "last seen 12m ago", and one not
heard from in a week is left out.

If Huckit can't open the folder, the sidebar says so instead of showing an
empty list. For iCloud Drive that's usually macOS's privacy protection: turn
on Huckit under System Settings → Privacy & Security → Full Disk Access, then
quit and reopen Huckit. If it's already on there and still refused, the entry
may be for an earlier build signed differently: remove it and add
`/Applications/Huckit.app` again.

The files are encrypted before they leave the Mac, with XAES-256-GCM:
AES-256 in GCM mode, with a fresh random 192-bit nonce for every file. Each
file is bound to its Mac's ID, so a file copied over another Mac's doesn't
open. The key is 256 random bits, kept in the Mac's keychain (a test copy
with `HUCKIT_DATA_DIR` keeps it in that folder instead) and never written to
the shared folder. Whoever stores the folder sees noise, plus each file's
name (a random ID), size and date. Every Mac needs the same key: **Copy this
Mac's key** on the first one, then paste it on the others, somewhere only
you can see it, such as AirDrop to yourself or Universal Clipboard. A Mac
with another key is counted, not shown.

For more protection in iCloud Drive, turn on Advanced Data Protection, and
iCloud encrypts the folder end to end as well: System Settings › your name ›
iCloud › Advanced Data Protection. It asks you to set up a recovery contact
or recovery key first, because Apple can't recover your data for you with
it on. Huckit encrypts its files either way.

**To-dos.** ⌘J adds a to-do for the Claude session in this tab, or for the
folder in a shell tab; right-click a folder or a tab to add one there. A
session's to-dos are listed under its tab, even while its prompts are
folded. They're tied to the session's ID, so they come back after a restart
and follow it through `/clear`, and a fork doesn't take them. When the tab
closes, they stay in the folder marked **resume**: click one to open the
session again in a new tab. A folder's own to-dos are listed under it, and
**Start a Claude session on it** in a to-do's menu opens Claude with its
text as the first prompt; the to-do then belongs to that session. Check the
box when it's done. Done to-dos fold into one **N done** row; click it to
list them and uncheck one to bring it back, or right-click it to clear
them. A folder with to-dos left stays in the sidebar after its last tab
closes, below the others and with no ⌘ number. The fleet panel's header
counts the open ones (`3 TO-DO`). They're kept in `<data dir>/todos.json`.

**Linear.** To sync to-dos with Linear, paste a personal API key under
**Linear** in Preferences (make one in Linear under Settings › Security &
access › Personal API keys). The key works in the workspace it was made in,
and Huckit keeps it in your keychain. Then right-click a folder and choose
**Sync to-dos with a Linear project…**. From then on, open issues assigned
to you in that project are listed as the folder's to-dos, marked with their
ID (`DUB-123`), and **Send to Linear** in a to-do's menu makes it an issue
there, assigned to you. Nothing else goes to Linear. A linked to-do and its
issue keep the same title, and checking one off completes the other (in the
team's first Done state; unchecking moves it back to Todo). Each side is
compared with how both stood at the last sync, so whichever changed wins;
if both did, the later change. An issue that's reassigned or moved to
another project leaves your to-dos. One that's deleted or archived leaves
its to-do here, unlinked. Deleting a linked to-do here leaves the issue in
Linear and doesn't pull it in again. Huckit syncs about once a minute, a
couple of seconds after a change here, and when its window comes to the
front. It calls Linear's API through `curl`, with the key passed on stdin so
it isn't visible to other processes. What's linked is kept in
`<data dir>/linear.json`; **Disconnect** forgets the key and the links, and
the to-dos stay.

**What you asked.** Each Claude tab in the sidebar has your prompts listed
under it, one line each: the latest eight, with "⋯ N earlier" for the rest.
The arrow beside the tab collapses the list to a count. ⌘P opens a wider
panel with the full text and times. The prompts include messages you sent
while Claude was mid-turn. They're read from the session transcript: entries
whose `origin.kind` is `"human"`, so tool results and background-task notices
are left out. A fork lists only the prompts asked in it. The ⌘P panel still
shows the parent's, dimmed, with a "forked here" marker.
After `/clear` the list starts over, because Claude starts a new session.

**Model and effort.** Under the open Claude tab, two badges show the model and
effort level, such as `Opus 5.5` and `high effort`. They come from Claude's latest
reply in the transcript, so after `/model` or `/effort` they change with the next
answer. Folding the tab's prompt list hides them.

**Worktrees.** A git worktree is listed under the repo it belongs to, with
the tabs working in it under it. That includes a Claude started with
`claude --worktree` (or ⌘⇧E), which moves into the worktree while its shell
stays in the repo; Huckit follows the folder Claude's hooks report. Worktrees
with no tabs are listed too, dimmed. Click one to see its changes in the
editor (see [Reviewing a worktree](#reviewing-a-worktree)). Right-click one to
open a shell or Claude there, or to remove it: that runs `git worktree remove`, closes its tabs, and
deletes its branch with `git branch -d`, which keeps a branch whose commits
aren't merged. It asks first, and says if there are uncommitted changes to
lose. Claude locks the worktrees it makes and doesn't always unlock them;
Huckit lifts that lock once the Claude holding it is gone or is being closed.
A repo without worktrees looks as it always did.

**Sidebar width.** Drag the sidebar's right edge to resize it. The width is
saved with your tabs, and so are the sizes ⌘= and ⌘- set for each pane.

Click a prompt, in the sidebar or the panel, to scroll back to where you
asked it; the row flashes. Right-click copies it. Claude's fullscreen
renderer keeps the conversation to itself, so Huckit pages through it with
PageUp/PageDown until the `❯ prompt` row is on screen. With the classic
renderer the conversation is in the scrollback, which is searched directly.
A prompt can't be found if `/compact` has folded it away, or if Claude
shows it differently from how it's stored (a large paste, for example).

**What's new.** The release notes in [CHANGELOG.md](CHANGELOG.md) are built
into the app. The first time a version runs, after an update or a fresh
install (after the intro), it opens its own entry; ← and → step through the
older ones. Help and the version label's right-click menu open it again.

**Restore.** Open tabs are saved to
`~/Library/Application Support/Huckit/state.json`. Tabs that were running
Claude come back with `claude --resume <id>`.

Quitting stops Claude. Its transcript keeps every finished step (prompts, tool
calls and their results), but not a reply or thinking still being streamed,
and its background shells, subagents, monitors and `/loop` crons die with the
process. So each tab also saves whether Claude was mid-turn (working, or at a
permission prompt), the tool it was running, and its background list. If
there's anything, the resumed Claude gets a first prompt
(`claude --resume <id> "<prompt>"`) saying its turn was cut off and to carry on
from where it left off, and listing the background work that stopped for it to
start again. A tool that was running when it stopped, such as a long test run,
runs again from the start.

**Updates.** A few seconds after launch, then every hour, and when you come
back to the window after 15 minutes or more, the installed app asks GitHub
whether a newer release exists. If one does, it downloads the release's disk
image in the background, checks it against the SHA-256 that GitHub publishes
for it, and copies the new app next to the old one. When you next quit, a
helper swaps it in, so the next launch is the new version. Huckit never
restarts by itself, since that would stop whatever Claude is doing; the
sidebar footer says an update is waiting and offers **Restart now**, which
reopens the app with your tabs. If Claude is mid-turn it asks again, and
**When idle** waits instead: it downloads the update if it hasn't yet, and
restarts once no tab has a turn or a subagent or workflow running. Background
shells, monitors and loops don't hold it up, since they can run for good and
the resumed Claude starts them again; nor does a permission prompt, which
Claude asks again. Turn
**Update automatically** off in Preferences, or by right-clicking the version
label, and new releases are only offered, with **Update and restart**.
Right-click the version label to check now. An app that isn't in a folder you
can write to (still on the disk image, or never moved out of Downloads) gets a
download link instead. Builds run with `cargo run` don't check on their own.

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
| `src/relay.rs` | Session news: git changes and turn endings, who hears them, and each tab's inbox |
| `src/sync.rs` | Your other Macs: each Mac's encrypted file in the shared folder, the key, the heartbeat, and where each session's code is |
| `src/sync_view.rs` | The sidebar's list of the other Macs' sessions |
| `src/seek.rs` | Finds a prompt's row on screen, for jumping back to it |
| `src/procinfo.rs` | Live cwd and foreground process via `proc_pidinfo` |
| `src/state.rs` | Saved tabs, the editor keymap, and folder grouping |
| `src/worktree.rs` | Git worktrees: which repo one belongs to, a repo's list, removing one, and the branch one came from. Also the size of a checkout's uncommitted changes |
| `src/picker.rs` | The ⌘N folder list: recent folders, `~`, search and paths |
| `src/dialog.rs` | The ⌘N folder picker and the fork/rename name dialog |
| `src/intro.rs` | The first-run intro, ending with the choice of editor keys |
| `src/help.rs` | Help (⌘/ or the **?** at the top right) |
| `src/prefs.rs` | Preferences (⌘,) |
| `src/theme.rs` | The dark and light palettes: the window's colors and the terminal's. A test checks both for WCAG AA contrast |
| `src/app.rs` | Sidebar, shortcuts, the terminal widget |
| `src/snapshot.rs` | Debug screenshots (see CLAUDE.md) |
| `src/editor/` | `huckit edit`: the text editor (ratatui). `buffer.rs` (text, cursor, undo), `vim.rs` (vim keys) and `highlight.rs` have no UI and are unit-tested. `changes.rs` runs git for `--diff` on a thread of its own |

`cargo test` runs the unit tests and headless PTY tests.

## Known limitations

- macOS only for now. The cwd and process lookups have Linux fallbacks, but nothing else has been tried there.
- No splits, no search, and only basic IME support (committed text only).
- The kitty keyboard protocol is off. Claude Code falls back to legacy key encoding, so Shift+Enter is sent as ESC CR.
- A `claude` typed at a shell prompt reports its status with the hooks in Claude's own settings, but doesn't get session news, which comes through the `--settings` Huckit gives the sessions it starts.
- Forking a `claude` you started by hand forks the folder's most recent conversation, which may not be the one in that tab. Sessions started with ⌘E always fork exactly.
- New tabs run your full shell config. oh-my-zsh's update check can stop a tab at its `[Y/n]` prompt before Claude starts. Answer it, or set `DISABLE_AUTO_UPDATE=true`.
