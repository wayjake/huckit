//! Launching Claude Code sessions, and hearing back from them.
//!
//! Every Claude that Huckit starts gets a session ID we pick, so forking is
//! just `claude --resume <parent> --fork-session --session-id <child>`.
//!
//! We also pass a `--settings` layer with hooks. Each hook writes its JSON
//! payload to `<hooks dir>/<tab uuid>.<Event>.json`, with the tab found through
//! the `HUCKIT_TAB_ID` env var that every tab's shell inherits. That tells us
//! the live session ID (it changes on `/clear`) and whether Claude is working,
//! finished, or waiting on the user. PreToolUse says what it's doing right
//! now, and Stop lists the background work (subagents, shells, monitors,
//! loops) still going after its turn ends.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde_json::{Value, json};

pub const TAB_ENV: &str = "HUCKIT_TAB_ID";
pub const HOOKS_ENV: &str = "HUCKIT_HOOKS";

/// Hook events we listen to, and what each one means for the tab.
const EVENTS: [(&str, AgentStatus); 7] = [
    ("SessionStart", AgentStatus::Idle),
    ("UserPromptSubmit", AgentStatus::Busy),
    ("PreToolUse", AgentStatus::Busy),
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
    /// Claude is asking you something it can't go on without, such as a
    /// permission prompt. Not its reminder that it's idle (`idle_prompt`).
    pub asking: bool,
    /// Claude's own working folder. It differs from the shell's after
    /// `claude --worktree`, which moves Claude into the new worktree.
    pub cwd: Option<PathBuf>,
    /// The tool Claude is running, while it runs one.
    pub activity: Option<Activity>,
    /// What's still running in the background since the turn ended.
    pub background: Vec<Activity>,
    pub changed_at: SystemTime,
}

/// Something Claude is doing: a short `kind` for the sidebar ("bash",
/// "agent", "loop") and what exactly, for its tooltip.
#[derive(Clone, Debug, PartialEq)]
pub struct Activity {
    pub kind: String,
    pub detail: Option<String>,
}

impl Activity {
    /// From a PreToolUse payload.
    fn tool(payload: &Value) -> Option<Activity> {
        let name = payload.get("tool_name")?.as_str()?;
        let input = payload.get("tool_input").unwrap_or(&Value::Null);
        let field = |key: &str| input.get(key).and_then(Value::as_str).map(first_line).filter(|s| !s.is_empty());
        let file = || field("file_path").or_else(|| field("notebook_path")).map(|p| crate::state::folder_name(Path::new(&p)));
        let (kind, detail) = match name {
            "Bash" => ("bash", field("description").or_else(|| field("command"))),
            "Agent" | "Task" => {
                let what = field("description");
                let who = field("subagent_type");
                ("agent", match (who, what) {
                    (Some(who), Some(what)) => Some(format!("{who}: {what}")),
                    (who, what) => who.or(what),
                })
            }
            "Monitor" => ("monitor", field("description").or_else(|| field("command"))),
            "Workflow" => ("workflow", field("description").or_else(|| field("name"))),
            "Edit" | "MultiEdit" | "Write" | "NotebookEdit" => ("edit", file()),
            "Read" => ("read", file()),
            "Grep" | "Glob" => ("search", field("pattern")),
            "WebFetch" => ("web", field("url")),
            "WebSearch" => ("web", field("query")),
            n if n.starts_with("mcp__") => ("mcp", Some(n.trim_start_matches("mcp__").replace("__", " · "))),
            n => return Some(Activity { kind: n.to_lowercase(), detail: None }),
        };
        Some(Activity { kind: kind.into(), detail })
    }

    /// The running `background_tasks` and the `session_crons` of a Stop
    /// payload.
    fn background(payload: &Value) -> Vec<Activity> {
        let list = |key: &str| payload.get(key).and_then(Value::as_array).cloned().unwrap_or_default();
        let text = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).map(first_line).filter(|s| !s.is_empty());
        let tasks = list("background_tasks").into_iter().filter(|t| matches!(text(t, "status").as_deref(), None | Some("running" | "pending"))).map(|t| {
            let kind = match text(&t, "type").as_deref() {
                Some("shell") => "bash".to_string(),
                Some("subagent") => "agent".to_string(),
                Some(other) => other.to_string(),
                None => "task".to_string(),
            };
            let what = text(&t, "description").or_else(|| text(&t, "command")).or_else(|| text(&t, "name"));
            let detail = match (text(&t, "agent_type"), what) {
                (Some(who), Some(what)) => Some(format!("{who}: {what}")),
                (who, what) => what.or(who),
            };
            Activity { kind, detail }
        });
        let crons = list("session_crons").into_iter().map(|c| {
            let recurring = c.get("recurring").and_then(Value::as_bool).unwrap_or(false);
            let detail = match (text(&c, "prompt"), text(&c, "schedule")) {
                (Some(prompt), Some(when)) => Some(format!("{prompt} ({when})")),
                (prompt, when) => prompt.or(when),
            };
            Activity { kind: if recurring { "loop" } else { "wakeup" }.into(), detail }
        });
        tasks.chain(crons).collect()
    }
}

fn first_line(s: &str) -> String {
    let line = s.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim();
    if line.chars().count() > 80 { format!("{}…", line.chars().take(79).collect::<String>()) } else { line.to_string() }
}

/// The latest hook event a tab's Claude reported, if any.
pub fn read_hook_state(dir: &Path, tab: &str) -> Option<HookState> {
    let events: Vec<(&str, PathBuf, AgentStatus, SystemTime)> = EVENTS
        .iter()
        .filter_map(|(event, status)| {
            let path = dir.join(format!("{tab}.{event}.json"));
            let modified = std::fs::metadata(&path).ok()?.modified().ok()?;
            Some((*event, path, *status, modified))
        })
        .collect();
    let (event, path, status, changed_at) = events.iter().max_by_key(|(_, _, _, modified)| *modified)?.clone();
    let read = |path: &Path| -> Value {
        std::fs::read_to_string(path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(Value::Null)
    };
    let payload = read(&path);
    let text = |key: &str| payload.get(key).and_then(Value::as_str).map(str::to_string);

    let activity = if event == "PreToolUse" { Activity::tool(&payload) } else { None };
    let asking = event == "Notification" && is_asking(&payload);
    // The last turn's Stop, unless a turn has started since. A Notification
    // that Claude is idle can come after it, so it needn't be the latest.
    let stop = events.iter().find(|(e, ..)| *e == "Stop");
    let turn_over = stop.is_some_and(|(_, _, _, at)| {
        events.iter().all(|(_, _, s, other)| *s != AgentStatus::Busy || other <= at)
    });
    let background = match stop {
        Some((_, stop_path, ..)) if turn_over && status != AgentStatus::Ended => Activity::background(&read(stop_path)),
        _ => Vec::new(),
    };

    Some(HookState {
        status,
        session_id: text("session_id"),
        transcript: text("transcript_path").map(PathBuf::from),
        message: text("message"),
        asking,
        cwd: text("cwd").map(PathBuf::from),
        activity,
        background,
        changed_at,
    })
}

/// A Notification that needs an answer, as opposed to the one Claude sends
/// after a minute at its prompt. Builds without `notification_type` are told
/// apart by the message.
fn is_asking(payload: &Value) -> bool {
    match payload.get("notification_type").and_then(Value::as_str) {
        Some(kind) => kind != "idle_prompt",
        None => !payload.get("message").and_then(Value::as_str).is_some_and(|m| m.contains("waiting for your input")),
    }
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
    fn asking_is_not_the_idle_reminder() {
        assert!(is_asking(&json!({"notification_type": "permission_prompt", "message": "Claude needs your permission"})));
        assert!(!is_asking(&json!({"notification_type": "idle_prompt", "message": "Claude is waiting for your input"})));
        // Builds without the type.
        assert!(is_asking(&json!({"message": "Claude needs your permission to use Bash"})));
        assert!(!is_asking(&json!({"message": "Claude is waiting for your input"})));
    }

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
    fn activity_and_background() {
        let dir = std::env::temp_dir().join(format!("huckit-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let wait = || std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(dir.join("t.UserPromptSubmit.json"), "{}").unwrap();
        wait();
        std::fs::write(
            dir.join("t.PreToolUse.json"),
            r#"{"tool_name":"Bash","tool_input":{"command":"cargo test\n--release","description":"Run the tests"}}"#,
        )
        .unwrap();
        let state = read_hook_state(&dir, "t").unwrap();
        assert_eq!(state.status, AgentStatus::Busy);
        assert_eq!(state.activity, Some(Activity { kind: "bash".into(), detail: Some("Run the tests".into()) }));
        assert!(state.background.is_empty());

        wait();
        std::fs::write(
            dir.join("t.Stop.json"),
            r#"{"background_tasks":[
                {"id":"a","type":"subagent","status":"running","description":"Check hooks","agent_type":"claude-code-guide"},
                {"id":"b","type":"shell","status":"completed","command":"sleep 1"},
                {"id":"c","type":"monitor","status":"running","description":"Watch CI"}],
               "session_crons":[{"id":"d","schedule":"*/5 * * * *","recurring":true,"prompt":"/babysit"}]}"#,
        )
        .unwrap();
        let state = read_hook_state(&dir, "t").unwrap();
        assert_eq!(state.status, AgentStatus::Done);
        assert_eq!(state.activity, None);
        let kinds: Vec<&str> = state.background.iter().map(|a| a.kind.as_str()).collect();
        assert_eq!(kinds, ["agent", "monitor", "loop"]);
        assert_eq!(state.background[0].detail.as_deref(), Some("claude-code-guide: Check hooks"));
        assert_eq!(state.background[2].detail.as_deref(), Some("/babysit (*/5 * * * *)"));

        // Still listed when Claude later says it's idle...
        wait();
        std::fs::write(dir.join("t.Notification.json"), r#"{"message":"Claude is waiting for your input"}"#).unwrap();
        assert_eq!(read_hook_state(&dir, "t").unwrap().background.len(), 3);
        // ...but not once a new turn starts.
        wait();
        std::fs::write(dir.join("t.UserPromptSubmit.json"), "{}").unwrap();
        assert!(read_hook_state(&dir, "t").unwrap().background.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn transcript_path_encoding() {
        let p = transcript_path(Path::new("/Users/me/Work/huckit"), "id").unwrap();
        assert!(p.ends_with(".claude/projects/-Users-me-Work-huckit/id.jsonl"));
    }
}
