//! Launching Claude Code sessions, and hearing back from them.
//!
//! Every Claude that Huckit starts gets a session ID we pick, so forking is
//! just `claude --resume <parent> --fork-session --session-id <child>`.
//!
//! We also pass a `--settings` layer with hooks. Each hook writes its JSON
//! payload to `<hooks dir>/<tab uuid>.<Event>.json`, with the tab found through
//! the `HUCKIT_TAB_ID` env var that every tab's shell inherits. That tells us
//! the live session ID (it changes on `/clear`) and whether Claude is working,
//! finished, or waiting on the user.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde_json::{Value, json};

pub const TAB_ENV: &str = "HUCKIT_TAB_ID";
pub const HOOKS_ENV: &str = "HUCKIT_HOOKS";

/// Hook events we listen to, and what each one means for the tab.
const EVENTS: [(&str, AgentStatus); 6] = [
    ("SessionStart", AgentStatus::Idle),
    ("UserPromptSubmit", AgentStatus::Busy),
    ("PostToolUse", AgentStatus::Busy),
    ("Stop", AgentStatus::Done),
    ("Notification", AgentStatus::NeedsInput),
    ("SessionEnd", AgentStatus::Ended),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentStatus {
    /// Started, nothing asked yet.
    Idle,
    /// Working on a turn.
    Busy,
    /// Finished a turn.
    Done,
    /// Waiting for a permission answer or for the user.
    NeedsInput,
    /// Claude exited; the tab is back at a shell.
    Ended,
}

#[derive(Clone, Debug)]
pub enum ClaudeLaunch {
    New,
    /// Fork a session. With no parent ID we fall back to `--continue`, which
    /// forks the most recent conversation in the folder. That covers a
    /// `claude` the user typed by hand, which never reported its ID. A name,
    /// if given, is what Claude calls the session (`--name`).
    Fork { parent: Option<String>, name: Option<String> },
    Resume { session: String },
    /// A new session in a new git worktree (`--worktree`), which Claude
    /// makes under `.claude/worktrees/`. With no name, Claude picks one.
    Worktree { name: Option<String> },
    /// Claude's own list of past sessions (`--resume` with no ID). ⌃A there
    /// shows every folder's. The tab learns which one was picked from the
    /// SessionStart hook.
    Pick,
}

impl ClaudeLaunch {
    /// The arguments to pass to `claude`. `session` is the ID the new process
    /// will run under.
    pub fn args(&self, session: &str) -> Vec<String> {
        let mut args: Vec<String> = match self {
            ClaudeLaunch::New | ClaudeLaunch::Worktree { .. } => vec!["--session-id".into(), session.into()],
            ClaudeLaunch::Fork { parent: Some(parent), .. } => vec![
                "--resume".into(),
                parent.clone(),
                "--fork-session".into(),
                "--session-id".into(),
                session.into(),
            ],
            ClaudeLaunch::Fork { parent: None, .. } => vec![
                "--continue".into(),
                "--fork-session".into(),
                "--session-id".into(),
                session.into(),
            ],
            ClaudeLaunch::Resume { session } => vec!["--resume".into(), session.clone()],
            ClaudeLaunch::Pick => vec!["--resume".into()],
        };
        if let ClaudeLaunch::Fork { name: Some(name), .. } = self {
            args.push("--name".into());
            args.push(name.clone());
        }
        args.push("--settings".into());
        args.push(hook_settings());
        // Last, since its name is optional and would take the next argument.
        if let ClaudeLaunch::Worktree { name } = self {
            args.push("--worktree".into());
            args.extend(name.clone());
        }
        args
    }

    /// A shell command line that runs Claude and then leaves the user at a
    /// shell in the same folder, so quitting Claude doesn't close the tab.
    pub fn command_line(&self, session: &str) -> String {
        let args: Vec<String> = self.args(session).iter().map(|a| sh_quote(a)).collect();
        format!("claude {}; exec \"$SHELL\" -l", args.join(" "))
    }
}

pub fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// The `--settings` JSON that installs our status hooks.
pub fn hook_settings() -> String {
    let mut hooks = serde_json::Map::new();
    for (event, _) in EVENTS {
        let command = format!(
            r#"[ -n "${TAB_ENV}" ] && cat > "${HOOKS_ENV}/${TAB_ENV}.{event}.json" || cat > /dev/null"#
        );
        hooks.insert(
            event.to_string(),
            json!([{ "hooks": [{ "type": "command", "command": command }] }]),
        );
    }
    json!({ "hooks": hooks }).to_string()
}

pub fn hooks_dir() -> PathBuf {
    crate::state::data_dir().join("hooks")
}

#[derive(Clone, Debug)]
pub struct HookState {
    pub status: AgentStatus,
    pub session_id: Option<String>,
    pub transcript: Option<PathBuf>,
    pub message: Option<String>,
    /// Claude's own working folder. It differs from the shell's after
    /// `claude --worktree`, which moves Claude into the new worktree.
    pub cwd: Option<PathBuf>,
    pub changed_at: SystemTime,
}

/// The latest hook event a tab's Claude reported, if any.
pub fn read_hook_state(dir: &Path, tab: &str) -> Option<HookState> {
    let (path, status, changed_at) = EVENTS
        .iter()
        .filter_map(|(event, status)| {
            let path = dir.join(format!("{tab}.{event}.json"));
            let modified = std::fs::metadata(&path).ok()?.modified().ok()?;
            Some((path, *status, modified))
        })
        .max_by_key(|(_, _, modified)| *modified)?;

    let payload: Value = std::fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or(Value::Null);
    let text = |key: &str| payload.get(key).and_then(Value::as_str).map(str::to_string);

    Some(HookState {
        status,
        session_id: text("session_id"),
        transcript: text("transcript_path").map(PathBuf::from),
        message: text("message"),
        cwd: text("cwd").map(PathBuf::from),
        changed_at,
    })
}

pub fn clear_hook_state(dir: &Path, tab: &str) {
    for (event, _) in EVENTS {
        let _ = std::fs::remove_file(dir.join(format!("{tab}.{event}.json")));
    }
}

/// Where Claude Code keeps a session's transcript: the cwd with every
/// non-alphanumeric character replaced by `-`.
pub fn transcript_path(cwd: &Path, session: &str) -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    let encoded: String = cwd
        .to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    Some(PathBuf::from(home).join(".claude/projects").join(encoded).join(format!("{session}.jsonl")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fork_args_pick_the_child_id() {
        let args = ClaudeLaunch::Fork { parent: Some("A".into()), name: None }.args("B");
        assert_eq!(&args[..5], ["--resume", "A", "--fork-session", "--session-id", "B"]);
        assert_eq!(args[5], "--settings");
    }

    #[test]
    fn named_fork_passes_the_name() {
        let args = ClaudeLaunch::Fork { parent: Some("A".into()), name: Some("try it's way".into()) }.args("B");
        assert_eq!(&args[5..7], ["--name", "try it's way"]);
        let line = ClaudeLaunch::Fork { parent: Some("A".into()), name: Some("it's".into()) }.command_line("B");
        assert!(line.contains(r"'--name' 'it'\''s'"), "{line}");
    }

    #[test]
    fn worktree_flag_comes_last() {
        let args = ClaudeLaunch::Worktree { name: Some("fix-it".into()) }.args("B");
        assert_eq!(&args[..2], ["--session-id", "B"]);
        assert_eq!(args[args.len() - 2..], ["--worktree", "fix-it"]);
        let args = ClaudeLaunch::Worktree { name: None }.args("B");
        assert_eq!(args.last().unwrap(), "--worktree");
    }

    #[test]
    fn pick_resumes_without_an_id() {
        let args = ClaudeLaunch::Pick.args("ignored");
        assert_eq!(args[..2], ["--resume", "--settings"]);
    }

    #[test]
    fn fork_without_parent_continues() {
        let args = ClaudeLaunch::Fork { parent: None, name: None }.args("B");
        assert_eq!(&args[..4], ["--continue", "--fork-session", "--session-id", "B"]);
    }

    #[test]
    fn command_line_quotes_settings() {
        let line = ClaudeLaunch::New.command_line("abc");
        assert!(line.starts_with("claude '--session-id' 'abc' '--settings' '{"));
        assert!(line.ends_with("; exec \"$SHELL\" -l"));
        assert_eq!(sh_quote("it's"), r"'it'\''s'");
    }

    #[test]
    fn settings_are_valid_json_with_all_events() {
        let v: Value = serde_json::from_str(&hook_settings()).unwrap();
        for (event, _) in EVENTS {
            let cmd = v["hooks"][event][0]["hooks"][0]["command"].as_str().unwrap();
            assert!(cmd.contains(&format!("$HUCKIT_TAB_ID.{event}.json")), "{cmd}");
        }
    }

    #[test]
    fn hook_state_uses_latest_event() {
        let dir = std::env::temp_dir().join(format!("huckit-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("t.SessionStart.json"), r#"{"session_id":"s1"}"#).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(dir.join("t.Stop.json"), r#"{"session_id":"s2","transcript_path":"/x.jsonl"}"#)
            .unwrap();
        let state = read_hook_state(&dir, "t").unwrap();
        assert_eq!(state.status, AgentStatus::Done);
        assert_eq!(state.session_id.as_deref(), Some("s2"));
        assert!(read_hook_state(&dir, "other").is_none());
        clear_hook_state(&dir, "t");
        assert!(read_hook_state(&dir, "t").is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn transcript_path_encoding() {
        let p = transcript_path(Path::new("/Users/me/Work/huckit"), "id").unwrap();
        assert!(p.ends_with(".claude/projects/-Users-me-Work-huckit/id.jsonl"));
    }
}
