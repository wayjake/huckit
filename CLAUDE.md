# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

Huckit is a Rust terminal emulator for macOS, organized around project
folders and Claude Code sessions. See README.md for features, the module map,
and "How it works" (folders, hooks, prompts, restore, updates).

## Build and check

- `cargo build --release`: a cold build takes about 40 s and an incremental one about 7 s. Dependencies are optimized even in dev builds (see `Cargo.toml`), so `cargo run` is usable too.
- `cargo test`: unit tests plus headless PTY tests in `src/session.rs`. These tests spawn `/bin/zsh -f`. Tests are `#[cfg(test)]` modules inside each file, so filter by module path: `cargo test editor::vim`, or `cargo test claude::tests::fork_args_pick_the_child_id`. `cargo test -- --list` shows every name.
- `scripts/install-app.sh`: builds and installs `/Applications/Huckit.app`, with an ad-hoc signature. The icon is drawn by `scripts/make-icon.py` and committed as `assets/AppIcon.icns`. Both this and the release use `scripts/bundle-app.sh`.
- Every release needs a `CHANGELOG.md` entry for its version, at the top, written for users: one line on what the release is about, then its points. The app builds it in and shows it on the first launch of that version; `cargo test` fails if the newest entry isn't the version in `Cargo.toml`, or if an entry has no summary line.
- The GitHub release notes come from that entry: `gh release create v<version> ... --notes-file <(scripts/release-notes.py)`. Don't add install steps, requirements or known limits to a release. They're the same every time, so they live in the README and the notes' footer links there.
- `scripts/make-dmg.sh`: the arm64 release image, `target/release-dist/Huckit-<version>-arm64.dmg`. The window art comes from `scripts/make-dmg-background.swift` (committed as `assets/dmg-background.tiff`) and the Finder layout from `scripts/dmg-settings.py` (dmgbuild, no Finder needed). By default the image is ad-hoc signed; a release sets `DEVELOPER_ID` (the Developer ID Application identity) and `NOTARY_PROFILE=huckit` (a notarytool keychain profile) to sign and notarize it. Keep the version in `Cargo.toml` in step with the GitHub release tag.
- Releasing: the in-app updater (`src/update.rs`) finds a release by its tag `v<version>`, then needs a published, non-draft release on that tag with a `*-arm64.dmg` asset. GitHub's `digest` for that asset is checked before installing, and the app's `CFBundleVersion` must equal the tag's version. It reads the tags list and the lookup by tag, not the releases list: anonymous `GET /releases` was still missing alpha.2 an hour after it was published. Once the release is published, bump `VERSION` in `site/app/release.ts` so the site's Download buttons offer it (see below).
- `HUCKIT_TEST_UPDATE_CHECK=1 cargo test live_check -- --nocapture` asks the real GitHub what an alpha.1 build would be offered.
- `HUCKIT_TEST_TRANSCRIPT=<jsonl> cargo test real_transcript -- --nocapture` prints the prompts the ⌘P panel would show for a real session.
- `target/` must stay out of Syncthing. `~/Work/.stignore` has a `huckit/target` line for it.

## Keeping the repo clean

Several Claude sessions often work in this repo at once, sometimes in the same checkout. Leave the repo as you'd want to find it: everything on GitHub, nothing half-done locally.

- **Check before you touch git.** Run `git status` and `git branch --show-current` first. Changes you didn't make, or a branch you didn't create, belong to another session. Don't switch branches, stash, commit or reset over them. Do your work in a worktree instead.
- **One change, one branch, one PR.** `git fetch --prune`, then branch from `origin/main`. In a shared checkout, use a worktree (`git worktree add <path> -b <branch> origin/main`). Claude's own (`claude --worktree`, or ⌘⇧E in Huckit) go in `.claude/worktrees/`. A new worktree builds `target/` from cold, about 40 s.
- **Push early.** Once it builds and `cargo test` passes, push and open the PR. Work that only exists on a local branch or in a stash is easy to lose.
- **After a merge, clean up straight away.** `git checkout main && git pull --ff-only`, delete the branch locally and on GitHub (`git push origin --delete <branch>`, if GitHub didn't already), and `git worktree remove` its worktree. Rebase any open PR the merge put out of date. If two open PRs touch the top of `CHANGELOG.md`, merge one, then rebase the other.
- **Squash merges hide what's merged.** `git branch --merged` can't tell, so check the PR instead. A branch is safe to delete when its PR is merged and the branch tip is the PR's last commit (`gh pr list --state merged --head <branch> --json headRefOid`).
- **A release is done when all of these are:** the release PR is merged, the GitHub release on `v<version>` is published with the DMG and notes from `scripts/release-notes.py`, and the site offers it (`site/app/release.ts`, its own PR).
- **Before you finish,** check that nothing is left behind: `git status` is clean, `git worktree list` shows only what's still in use, `git branch -vv` shows nothing `ahead` and no branch without an open PR, and `gh pr list` has only PRs that are still being worked on.
## How the pieces connect

- One binary, two programs. `main.rs` runs the eframe/egui window (`app::App`), unless the first argument is `edit`, in which case it runs the ratatui editor (`editor::main`) in the current terminal. Before either, it strips the env vars a parent terminal or Claude Code session leaves behind (`CLAUDECODE`, `CLAUDE_CODE_SESSION*`, …), so a `claude` started inside Huckit doesn't think it's nested, even when Huckit itself was launched from Claude Code.
- `src/app.rs` holds all the UI state. Its `poll()` (from `App::logic`, every 400 ms) is the hub that ties the other modules together. It asks `procinfo` for each tab's cwd and foreground process, reads Claude's hook files through `claude::read_hook_state`, regroups tabs by repo (`state`, `worktree`), and refreshes prompts (`prompts`).
- Claude reports back through files, not sockets. Each tab's shell gets `HUCKIT_TAB_ID`, and every Claude Huckit starts gets a `--settings` layer of hooks (`claude.rs`) that write `<data dir>/hooks/<tab>.<Event>.json`. If a status, session ID or activity tag looks wrong, look there first.
- Information also flows the other way: `relay.rs` ("session news") turns git changes in a shared repo and each turn's last message into notes, which wait in `<data dir>/hooks/<tab>.inbox.json` until a `UserPromptSubmit` or `PostToolUse` hook passes them to Claude as `additionalContext`. A branch switch or rewrite under a session that's waiting for you is typed into its tab and submitted (`App::wake`).
- `state::data_dir()` is the only place that resolves the data folder and honors `HUCKIT_DATA_DIR`. State, hooks, snapshots, inject requests and editor recovery files all live under it.
- `session.rs` has no UI. The PTY runs on alacritty's event-loop thread, which shares `Term` with the UI through a lock (see the note under "Things to know").

## The site (`site/`)

The marketing page at www.huckit.dev is a separate npm project in `site/`, deployed by Vercel with `site` as the root directory. `site/README.md` has the details. In short:

- `cd site` first. `npm run typecheck` checks it, and `npm run build` writes `build/client`.
- It uses React Router v8 with `ssr: false`, prerendered to static files. There are no server loaders. A new page goes in `prerender` in `react-router.config.ts` and in `app/routes/sitemap.ts`.
- `app/release.ts` names the version the Download buttons fetch. Keep it in step with `Cargo.toml` and the release tag.
- `app/brand/geometry.ts` is the one source for the logo. Its H matches `scripts/make-icon.py`, so change both together. `npm run brand` regenerates the favicons, `og.png` and `public/brand/` with headless Chrome. Commit what it writes, because Vercel doesn't run it.

## Seeing the running app

Screen capture usually isn't available to agents. The app can snapshot itself instead:

The user usually has the installed app open, and it shares that folder. Run a
test copy with its own folder so the two don't overwrite each other's state
or pick up each other's requests:

```sh
D=/tmp/huckit-test   # use your scratchpad
HUCKIT_BACKGROUND=1 HUCKIT_DATA_DIR="$D" DISABLE_AUTO_UPDATE=true ./target/debug/huckit --claude <scratch repo> &
touch "$D/snapshot.request"   # picked up on the next poll (≤400 ms)
# then read $D/snapshot.png (the window) and $D/snapshot.txt (each tab's screen text + state)
```

A data folder whose `state.json` has no `"seen_version"` matching the build opens What's new on launch, so a test that doesn't want it should write one, such as `{"intro_seen":true,"keymap":"standard","seen_version":"<version>","idle_overview":false,"tabs":[]}`. After 10 minutes with no input, the Overview opens over everything unless `idle_overview` is false; set `HUCKIT_IDLE_SECS=<n>` to make that wait short while testing the Overview. Two Claude tabs in one repo pass session news to each other, and a branch switch can type a message into the other tab; add `"session_news":false` when a test isn't about that.

This works even when the window is covered. `HUCKIT_BACKGROUND=1` opens the window without bringing Huckit to the front, so a test copy doesn't take the user's focus or keyboard. Use it for every test launch. With `open`, pass `-g` and `--env HUCKIT_BACKGROUND=1`.

To drive it, write input to `$D/inject.request`, one event per line. Key names follow `egui::Key::from_name`, so digits are `1`, not `Num1`:

```sh
printf '%s\n' 'text echo hi' 'key Enter' 'key T cmd' 'key Tab ctrl shift' > "$D/inject.request"
printf '%s\n' 'click 120 103' 'wheel 700 400 5' > "$D/inject.request"   # logical pixels, as in snapshot.png; rclick for the right button
printf '%s\n' 'press 237 400' > "$D/inject.request"   # then 'move x y', then 'release x y', each in its own request so a drag spans frames
printf '%s\n' 'mods cmd' 'move 322 60' > "$D/inject.request"   # hold ⌘ (until 'mods none'); clicks carry it too
```

Launch with `HUCKIT_OPEN_LOG=<file>` to have ⌘-clicked links written there instead of opened in the user's browser. An injected click on a covered window is sometimes dropped; if nothing happens, send it again before suspecting the code. A background test copy never has window focus, and egui's `Response::has_focus()` is false without it, so keyboard focus outlines don't show in its snapshots even though Tab moves focus (`ctx.memory(|m| m.focused())` shows where it is).

Test in scratch git repos, not the user's projects. Quit with an injected `key Q cmd` rather than `pkill`. That saves state and closes Claude cleanly. A killed Claude falls back to its classic renderer on the next launch. A covered window may need one more frame (a snapshot request) to finish closing.

Don't run `/model` inside a test session. It saves the choice to the user's `~/.claude/settings.json` as their default.

## Things to know

- The app runs the user's real shell config. Their zsh loads oh-my-zsh, whose update check can stop a new tab at a `[Y/n]` prompt. Claude also asks whether to trust any folder it hasn't seen. Launch with `DISABLE_AUTO_UPDATE=true` when testing.
- Live app state is in `~/Library/Application Support/Huckit/` (`state.json`, `hooks/`). Tests and experiments that write there should clean up afterwards.
- `App::logic` runs even while the window is hidden, and `App::ui` doesn't. Polling, saving and snapshots therefore live in `logic`.
- Testing an update (with `HUCKIT_BACKGROUND=1`, which the relaunch keeps): run the binary inside a scratch `.app` (`scripts/bundle-app.sh <dir>/Huckit.app`); outside a bundle the updater only offers a download link. `HUCKIT_UPDATE_URL=file:///<dir>` replaces the GitHub API with a folder holding `tags` and `releases/tags/<tag>`, which can point at a local DMG. Alternatively, build the scratch bundle with a lower version in `Cargo.toml` (then restore it and `Cargo.lock`) to update from the real release. Either way the relaunched app keeps `HUCKIT_DATA_DIR`. `hdiutil detach` can take ten seconds, so the updater detaches in the background.
- Claude's native binary shows up as a version number in the process name, so detect it by path (`procinfo::is_claude_exe`).
- The editor (`src/editor/`, `huckit edit`) is the same binary. A tab knows it's running when the foreground process's path is our own executable (`editor_running`), and only then does Huckit send it ⌘ keys (`input::encode_super`). crossterm spins forever reading a hung-up tty, so the editor finds out about a hangup itself (`hung_up`) and a watchdog thread saves unsaved edits to `<data dir>/recovery/`. Test it through a test copy with ⌘O, as above.
- The editor's keymap (Standard or Vim) is `keymap` in `state.json`. The editor is a separate process, so it re-reads that file whenever its mtime changes; that's how a change in Preferences reaches open editor tabs. A build from before the keymap existed, sharing the data folder, rewrites the file without it, so give a test copy its own `HUCKIT_DATA_DIR`. Vim keys live in `src/editor/vim.rs`, which has no UI and is unit-tested.
- Light or dark: `theme.rs` holds both palettes, and `App::apply_appearance` picks one each frame from the Appearance preference (`appearance` in `state.json`) and, on System, macOS. The editor can't see macOS's setting, so the app saves what it drew as `light`, and the editor picks that up the same way it picks up the keymap. `cargo test theme` checks both palettes for WCAG AA contrast; add a color there rather than as a literal in a view.
- Huckit sends Esc to the editor as `CSI 27 u`, not a bare ESC byte, which crossterm would read as ⌥ plus the next key when they arrive together (vim's `Esc :w`).
- An injected key in the same `inject.request` as one that opens or closes a dialog can go to the wrong place, because keys are routed before the dialog is drawn. Send the key that opens or closes a dialog in its own request.
- Claude writes a fork's transcript only after its first new message, and the copied entries take the fork's `sessionId`. Inherited prompts are found by comparing with the fork time we record (`forked_at`).
- Hold the `term` lock only briefly. The PTY thread needs it to parse output.
- The user runs Claude with `"tui": "fullscreen"`: the conversation lives in the alternate screen, not our scrollback. While scrolled up, Claude pins the current prompt on row 0, and its input box (between two `─` rules) also starts with `❯`. To scroll it, PageUp/PageDown move exactly half a screen. Wheel events don't work for this: Claude accelerates a burst of them unpredictably (15 events moved about 88 lines). `--settings '{"tui":"default"}'` starts the classic renderer, for testing the scrollback path.
