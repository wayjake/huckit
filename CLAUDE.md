# CLAUDE.md

nu-shell is a Rust terminal emulator for macOS, organized around project
folders and Claude Code sessions. See README.md for features and the module map.

## Build and check

- `cargo build --release`: a cold build takes about 40 s and an incremental one about 7 s. Dependencies are optimized even in dev builds (see `Cargo.toml`), so `cargo run` is usable too.
- `cargo test`: unit tests plus headless PTY tests in `src/session.rs`. These tests spawn `/bin/zsh -f`.
- `scripts/install-app.sh`: builds and installs `/Applications/nu-shell.app`, with an ad-hoc signature. The icon is drawn by `scripts/make-icon.py` and committed as `assets/AppIcon.icns`.
- `NU_SHELL_TEST_TRANSCRIPT=<jsonl> cargo test real_transcript -- --nocapture` prints the prompts the ⌘P panel would show for a real session.
- `target/` must stay out of Syncthing. `~/Work/.stignore` has a `nu-shell/target` line for it.

## Seeing the running app

Screen capture usually isn't available to agents. The app can snapshot itself instead:

```sh
D="$HOME/Library/Application Support/nu-shell"
touch "$D/snapshot.request"   # picked up on the next poll (≤400 ms)
# then read $D/snapshot.png (the window) and $D/snapshot.txt (each tab's screen text + state)
```

This works even when the window is covered.

To drive it, write input to `$D/inject.request`, one event per line. Key names follow `egui::Key::from_name`, so digits are `1`, not `Num1`:

```sh
printf '%s\n' 'text echo hi' 'key Enter' 'key T cmd' 'key Tab ctrl shift' > "$D/inject.request"
```

Test in scratch git repos, not the user's projects. Quit with an injected `key Q cmd` rather than `pkill`. That saves state and closes Claude cleanly. A killed Claude falls back to its classic renderer on the next launch. A covered window may need one more frame (a snapshot request) to finish closing.

Don't run `/model` inside a test session. It saves the choice to the user's `~/.claude/settings.json` as their default.

## Things to know

- The app runs the user's real shell config. Their zsh loads oh-my-zsh, whose update check can stop a new tab at a `[Y/n]` prompt. Claude also asks whether to trust any folder it hasn't seen. Launch with `DISABLE_AUTO_UPDATE=true` when testing.
- Live app state is in `~/Library/Application Support/nu-shell/` (`state.json`, `hooks/`). Tests and experiments that write there should clean up afterwards.
- `App::logic` runs even while the window is hidden, and `App::ui` doesn't. Polling, saving and snapshots therefore live in `logic`.
- Claude's native binary shows up as a version number in the process name, so detect it by path (`procinfo::is_claude_exe`).
- Claude writes a fork's transcript only after its first new message, and the copied entries take the fork's `sessionId`. Inherited prompts are found by comparing with the fork time we record (`forked_at`).
- Hold the `term` lock only briefly. The PTY thread needs it to parse output.
