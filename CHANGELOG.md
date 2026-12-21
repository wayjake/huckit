# Changelog

What changed in each Huckit release, newest first. The app has this file
built in: the first time it opens after an install or an update, it shows the
entry for its version, and the window steps back through the older ones.

Each entry starts with `## <version> · <date>`, then one line that says what
the release is about. What's new and the GitHub release notes
(`scripts/release-notes.py`) both lead with it. Under it, `- ` starts a point
(wrapped lines are indented two spaces), `**bold**` and `` `code` `` work, and
a line on its own is a paragraph.

## 0.1.0-beta.13 · 2026-12-21

Your to-dos and your Linear issues, kept in step: connect a workspace, link a
project folder to a Linear project, and the issues assigned to you show up as
its to-dos.

- **Connect Linear.** Paste a personal API key under **Linear** in
  Preferences. Huckit keeps it in your keychain and says which workspace
  you're connected to.
- **Sync a folder.** Right-click a folder and choose **Sync to-dos with a
  Linear project…**. Open issues assigned to you there are listed as its
  to-dos, with their ID.
- **Both ways.** Titles and checking off sync in both directions, about once
  a minute. **Send to Linear** in a to-do's menu makes it an issue, assigned
  to you; nothing else is sent. **Open in Linear** opens its issue.
- Deleting a linked to-do here leaves the issue in Linear. An issue that's
  reassigned or moved to another project leaves your to-dos.

## 0.1.0-beta.12 · 2026-12-17

To-dos that stay with a Claude session, or with a project, until you check
them off, so a long run doesn't lose its thread.

- **To-dos (⌘J).** In a Claude tab, ⌘J adds a to-do for that session. It's
  listed under its tab, even with the prompts folded, comes back after a
  restart, and follows the session through `/clear`. In a shell tab, or
  with ⌘Enter in the box, it's for the project instead. Right-click a
  folder or a tab to add one there too.
- **Pick up where you left off.** When a session's tab closes, its to-dos
  stay in the folder marked **resume**: click one to open the session
  again. A project's own to-do can start a new Claude session on its text,
  from its menu. A folder with to-dos left stays in the sidebar after its
  last tab closes.
- **Check them off.** Done to-dos fold into one **N done** row, where you
  can bring one back or clear them. The panel at the bottom of the sidebar
  counts what's left.
- **Your other Macs** now says so when Huckit can't open the shared
  folder, and how to let it in, instead of showing no Macs.

## 0.1.0-beta.11 · 2026-12-15

See the Claude sessions open on your other Macs, and move between panes the
way you move between windows.

- **Your other Macs.** Turn it on in Preferences (⌘,) and the sidebar lists
  the Claude sessions open on your other Macs. Hover one for its folder,
  branch, what you asked and what Claude said last. The Macs share a folder,
  iCloud Drive's unless you pick another. Each Mac writes its own file there,
  encrypted with XAES-256-GCM and a key that stays in its keychain: copy the
  key from one Mac and paste it on the others. A Mac that quit or went quiet
  is dimmed.
- **Desk mode.** ⌘\ hides the sidebar and draws the pane as a window on a
  desk, with a dock of every pane along the top.
- **Switcher (hold ⌃, tap Tab).** Every pane as a card with a live picture,
  the most recently used first. A quick ⌃Tab flips between the last two.
  It used to step to the next Claude tab; ⌃⌥Tab still steps through folders.
- **Launchpad (⌘L, or the nine-dot icon).** Every pane as a live square.
  Click one to go to it, or drag one to reorder your tabs.

## 0.1.0-beta.10 · 2026-12-14

Claude sessions in the same repo now hear what the others did, and a
restart no longer cuts a turn short.

- **Session news.** When two or more Claudes work in one repo, each one is
  told what the others did: new commits, a merged PR, a branch switched or
  rewritten under it, and how a turn ended in the same checkout. The news
  reaches Claude with your next prompt or its next tool call, without
  interrupting anything. A switched or rewritten branch under a session
  that's waiting for you is more urgent, so Huckit types the news into that
  tab and Claude tells you what it means for its work. It doesn't do this in
  a tab you've typed in or are looking at. Turn it off in Preferences (⌘,).
- **Carry on after a restart.** Quitting or updating Huckit while Claude was
  working used to leave the resumed conversation sitting there. Now Claude
  is told its turn was cut off, and which background work stopped with it,
  and carries on from its last finished step.
- **Restart when idle.** When Claude is working, **Restart now** and
  **Update and restart** now offer **When idle**. Huckit waits until no tab
  has a turn, subagent or workflow running, then restarts.

## 0.1.0-beta.9 · 2026-12-11

A start folder you can open from anywhere, uncommitted changes in the
sidebar, hidden files in the editor, and no more spinners for background work
that already ended.

- **A start folder.** Set one in Preferences (⌘,), such as `~/Work`. ⌘⇧T,
  or ⇧-clicking **+ shell**, opens a new shell there from any tab, so you
  don't have to `cd` back out of a project. Huckit also opens there when you
  start it from the Dock. Left empty, it's your home folder, as before.
- **Uncommitted changes in the sidebar.** When a repo has edits you haven't
  committed, its row shows their size, like **+12 −3**. Click it to open the
  editor on those changes, compared with the last commit. The folder's
  right-click menu has **Show uncommitted changes** too.
- **Hidden files in the editor.** The listing and the file tree now show
  dotfiles like `.env` and `.github`, dimmed. ⌘⇧. hides or shows them, as in
  Finder. Typing `.` jumps to a dotfile instead of toggling them.
- **No more stuck spinners.** A tab stops showing background work as
  running once its last task ends, even if Claude doesn't take another turn.
  A lost artifact watch ("connection lost") used to keep a tab spinning
  until you sent it a prompt.

## 0.1.0-beta.8 · 2026-12-09

Huckit comes in light, ⌃Tab jumps between Claude sessions, and Caps Lock is
Esc in the editor.

- **Light or dark.** Pick System, Dark or Light in Preferences (⌘,). System
  follows macOS as it changes, and open editor tabs switch with the window.
  Claude Code keeps its own colors: pick a matching one with `/theme` in
  Claude.
- **⌃Tab goes to the next Claude.** ⌃Tab and ⌃⇧Tab now step through the tabs
  running Claude, across every folder, in sidebar order. Moving between
  folders, which ⌃Tab used to do, is now ⌃⌥Tab and ⌃⌥⇧Tab.
- **Caps Lock is Esc in the editor.** While an editor tab is in front, Caps
  Lock sends Esc. Huckit remaps the key for the whole Mac with `hidutil`, and
  puts it back as soon as you switch to another tab or app, or quit. If you
  already remap Caps Lock, yours is left alone. Turn it off in Preferences.
- **Review only what changed.** When you open a worktree's changes, the file
  tree lists only the changed files. Click **changed** above it, or press
  ⌘L, to see every file.
- **Choose when the Overview opens.** After 1 to 60 minutes away, in
  Preferences.
- Small text is larger and easier to read, buttons and checkboxes have
  outlines, and Tab moves between the controls in Preferences.

## 0.1.0-beta.7 · 2026-12-08

A Claude you start by typing `claude` now shows its status, and Control-click
opens menus.

- **Status for a claude you type.** A Claude you start by typing `claude` in
  a tab couldn't show its status, so it never appeared in the fleet panel.
  When the panel sees one, it offers to add Huckit's status hooks to
  Claude's settings (`~/.claude/settings.json`). Huckit backs the file up
  first and leaves the rest of it alone, and the hooks do nothing outside
  Huckit. Restart a Claude that's already open to see its status.
  Preferences (⌘,) can add or remove them any time.
- Control-click opens the menus in the sidebar and the ⌘P panel, as a
  right-click does.

## 0.1.0-beta.6 · 2026-12-08

See which sessions need you and which are still running, right in the sidebar.

- **Fleet panel.** The bottom of the sidebar lists every Claude session that
  needs you and every one that's running, with how long it's been. Click one
  to go to it. Click the panel's header to fold it down to its counts.
- **Opening a session clears it.** A session that finished while you were
  elsewhere stays under NEEDS YOU until you open it. One asking for a
  permission stays until you answer.
- The spinner stops when you press Esc to interrupt Claude. Before, it kept
  spinning until your next prompt.
- A session you've already opened isn't marked again a minute later, when
  Claude reports that it's idle.

## 0.1.0-beta.5 · 2026-12-07

One screen for every Claude session, and a way to review what a worktree changed.

- **Overview (⌘B).** One screen shows every Claude session: the ones
  waiting on you (longest wait first), the ones working, your recent
  sessions, and each project. Click a session, or use ↑ ↓ and Enter, to go
  to it. Any other key closes it. The grid icon at the top right opens it
  too.
- **It's there when you come back.** After 10 minutes with no input, the
  Overview opens by itself, so you can see what finished while you were
  away. Turn this off in Preferences (⌘,).
- **Review a worktree.** Click a worktree in the sidebar to see what changed
  in it since the branch it came from, usually main. Changed files are
  marked **A** or **M** in the file tree, changed lines get a bar in the
  gutter, and ⌘J / ⌘⇧J step through them. Right-click a worktree for
  **Show changes in the editor** too. From a terminal, `huckit edit --diff`
  does the same in any git checkout.
- The Dock shows Huckit's own icon while it runs.

## 0.1.0-beta.4 · 2026-12-04

Huckit now shows what changed after each update.

- **What's new.** After an update, Huckit opens this window to show what
  changed. ← and → step through earlier releases. Open it again any time
  from Help, or by right-clicking the version label in the sidebar.

## 0.1.0-beta.3 · 2026-12-04

Updates now download in the background and install when you quit.

- **Updates install themselves.** Huckit checks for a new release every hour,
  and when you come back to its window after a while. It downloads the
  release in the background and installs it when you quit, so the next launch
  is the new version. It never restarts by itself, so a Claude turn is never
  cut off. The sidebar footer says when an update is waiting, with
  **Restart now** if you'd rather not wait.
- Turn **Update automatically** off in Preferences (⌘,) to be asked instead.

## 0.1.0-beta.2 · 2026-12-04

Worktrees show up in the sidebar, and each session shows what Claude is doing.

- **Worktrees in the sidebar.** A git worktree is listed under the repo it
  belongs to, with the tabs working in it under it, including a Claude
  started with `claude --worktree`. Right-click a worktree to open a shell or
  Claude there, or to remove it. Removing asks first, warns about uncommitted
  changes, and keeps a branch whose commits aren't merged.
- **⌘⇧E** starts Claude in a new worktree, after asking what to call it.
- **See what Claude is doing.** A tag beside each session says which tool
  it's running (`bash`, `agent`, `edit`…). When its turn ends but it left
  work running (background shells, subagents, monitors, a `/loop`), the tab
  gets a dim spinner and a tag such as `2 agents · loop`, instead of looking
  finished. Hover for details.
- **⌘R** resumes a past session of the folder, from Claude's own list. ⌃A
  there shows every folder's.
- **Each pane zooms on its own.** ⌘= and ⌘- act on the pane under the
  pointer: the terminal, the sidebar, or the ⌘P panel. The sizes are kept
  between launches.
- **⌘N takes paths without `~`.** `Desktop/site` finds the folder without
  pressing Tab first. The selected row shows the Tab key, which looks inside
  it.
- Programs in a tab, such as Claude Code's voice mode, can use the
  microphone. macOS asks the first time.

## 0.1.0-beta.1 · 2026-12-04

The editor gets Vim keys, and Huckit gets Preferences and Help.

- **Vim keys in the editor.** Choose Standard or Vim keys. Vim keys give you
  Normal, Insert and Visual modes, counts, motions, `d` `c` `y` with text
  objects (`ciw`, `di(`, `ya"`), `.` to repeat, `/` search, and `:w` `:q`
  `:wq`. ⌘S, ⌘Z and ⌘F work in every mode.
- **Pick your keys on first launch.** The intro ends with the keymap choice.
  If you've already seen the intro, you get just that card, once.
- **Preferences (⌘,)** for editor keys and update checks, or to see the
  intro again. Open editor tabs switch keys within a second.
- **Help (⌘/ or the ? at the top right)** with the basics, Claude sessions,
  the editor's keys and every shortcut.
- A quick Esc in the editor is no longer read as ⌥ plus the next key.

## 0.1.0-alpha.5 · 2026-12-03

nu-shell is now Huckit, with a text editor and a folder picker.

- **nu-shell is now Huckit.** The app, its icon, the disk image and the repo
  ([wayjake/huckit](https://github.com/wayjake/huckit)) all have the new
  name, and old links to nu-shell redirect. nu-shell can't update itself to
  Huckit, so install this one by hand. On first launch Huckit copies
  nu-shell's saved tabs over. Then delete `nu-shell.app`.
- **Text editor.** ⌘O opens an editor tab for the current folder. It starts
  with a listing of the folder. Open a file to edit it, with a file tree on
  the right. It also runs in any terminal as
  `/Applications/Huckit.app/Contents/MacOS/huckit edit [path]`.
- **Folder picker.** ⌘N opens a new shell in a folder you pick: recent
  folders first, then `~`. Type to search, or type a path. ⌘Enter starts
  Claude there instead.
- **Named forks.** ⌘D asks what to call the fork. The name labels the tab
  and goes to Claude as `--name`. Right-click a tab to rename it.

## 0.1.0-alpha.4 · 2026-12-02

Signed by Apple, and ⌘-click opens links.

- **Signed and notarized** by Apple, so a first install opens without a
  Gatekeeper warning.
- **⌘-click links.** Links a program marks up (Claude Code does) and plain
  `http://`, `https://`, `file://` and `mailto:` URLs open with ⌘-click.
  Hold ⌘ to see them underlined, with the target at the bottom of the
  window. Only web, file and mail links open.

## 0.1.0-alpha.3 · 2026-12-02

The app can update itself, so this is the last version to install by hand.

- **Updates from inside the app.** It checks GitHub for new releases on
  launch and every few hours, and the sidebar footer offers one when it's
  out. Nothing downloads until you click **Update and restart**. The app
  checks the download against GitHub's checksum, swaps itself, and reopens
  with your tabs. Right-click the version label in the footer to check now,
  or to turn checks off.

## 0.1.0-alpha.2 · 2026-12-02

A resizable sidebar, folders that fold away, and model badges on Claude tabs.

- **Resizable sidebar.** Drag its right edge. The width is remembered.
- **Model and effort.** The open Claude tab shows its model and effort,
  such as `Opus 5.5` and `high effort`. They update with Claude's next reply
  after `/model` or `/effort`.
- **Collapsible folders.** Click a folder's name to fold its tabs away. The
  folder you're working in always stays open.
- Shell tabs use a `$` icon, which no longer looks like a dropdown arrow.
- Terminal text lines up with the cursor and cell backgrounds at every font
  size.
- Jumping to a prompt only pages the tab while Claude is still running in
  it.

## 0.1.0-alpha.1 · 2026-12-01

The first build.

- A terminal whose tabs sort themselves by project, with ⌘T for a shell, ⌘E
  for Claude, ⌘D to fork a session, and ⌘P for what you asked it.
- Tabs and Claude sessions come back after a restart.
