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
//!
//! Two more hooks, on a prompt and after each tool call, hand Claude the
//! notes `relay` keeps for it: what the other sessions in its repo did.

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
    /// Resume a session. A prompt, if given, is sent as Claude starts: how
    /// a turn that Huckit's quitting cut off gets going again.
    Resume { session: String, prompt: Option<String> },
    /// A new session in a new git worktree (`--worktree`), which Claude
    /// makes under `.claude/worktrees/`. With no name, Claude picks one.
    Worktree { name: Option<String> },
    /// Claude's own list of past sessions (`--resume` with no ID). ⌃A there
    /// shows every folder's. The tab learns which one was picked from the
    /// SessionStart hook.
    Pick,
    /// A new session that starts on `prompt`, such as a to-do's text.
    Start { prompt: String },
}

impl ClaudeLaunch {
    /// The arguments to pass to `claude`, with our hooks. `session` is the ID
    /// the new process will run under.
    #[cfg(test)]
    pub fn args(&self, session: &str) -> Vec<String> {
        self.args_with(session, true)
    }

    /// The same, with our status hooks in `--settings` or not. They're left
    /// out while they're in the user's own settings, which every Claude
    /// reads. The inbox hooks always go in.
    pub fn args_with(&self, session: &str, hooks: bool) -> Vec<String> {
        let mut args: Vec<String> = match self {
            ClaudeLaunch::New | ClaudeLaunch::Worktree { .. } | ClaudeLaunch::Start { .. } => {
                vec!["--session-id".into(), session.into()]
            }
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
            ClaudeLaunch::Resume { session, .. } => vec!["--resume".into(), session.clone()],
            ClaudeLaunch::Pick => vec!["--resume".into()],
        };
        if let ClaudeLaunch::Fork { name: Some(name), .. } = self {
            args.push("--name".into());
            args.push(name.clone());
        }
        args.push("--settings".into());
        args.push(hook_settings(hooks));
        // Last, since its name is optional and would take the next argument.
        if let ClaudeLaunch::Worktree { name } = self {
            args.push("--worktree".into());
            args.extend(name.clone());
        }
        // The prompt is the one positional argument.
        if let ClaudeLaunch::Resume { prompt: Some(prompt), .. } | ClaudeLaunch::Start { prompt } = self {
            args.push(prompt.clone());
        }
        args
    }

    #[cfg(test)]
    pub fn command_line(&self, session: &str) -> String {
        self.command_line_with(session, true)
    }

    /// A shell command line that runs Claude and then leaves the user at a
    /// shell in the same folder, so quitting Claude doesn't close the tab.
    pub fn command_line_with(&self, session: &str, hooks: bool) -> String {
        let args: Vec<String> = self.args_with(session, hooks).iter().map(|a| sh_quote(a)).collect();
        format!("claude {}; exec \"$SHELL\" -l", args.join(" "))
    }
}

/// What to tell a resumed Claude that Huckit's quitting stopped: the turn
/// it was in (`mid_turn`, and the tool it was `running`), and the
/// background work that died with it (`stopped`). None if it was idle with
/// nothing running, which needs no word.
pub fn resume_prompt(mid_turn: bool, running: Option<&str>, stopped: &[String]) -> Option<String> {
    let mut text = if mid_turn {
        let mut t = "Huckit restarted while you were working, which stopped your turn.".to_string();
        if let Some(running) = running {
            t.push_str(&format!(" You were running {running} when it stopped."));
        }
        t.push_str(" Carry on from where you left off.");
        t
    } else if !stopped.is_empty() {
        "Huckit restarted, which stopped what you had running in the background.".to_string()
    } else {
        return None;
    };
    if !stopped.is_empty() {
        text.push_str(if mid_turn { "\n\nThis was running in the background and stopped too:" } else { "\n\nIt was:" });
        for s in stopped {
            text.push_str(&format!("\n- {s}"));
        }
        text.push_str("\n\nStart again whatever you still need.");
    }
    Some(text)
}

pub fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// The hook command for one event. It writes the payload where we read it,
/// but only for a Claude in one of our tabs (`HUCKIT_TAB_ID` is set), and not
/// for a `claude -p` or SDK session that one starts as a tool. That inherits
/// the tab's variables too, and would take the tab over: its status, and the
/// session a fork or a restart picks up. Claude sets `CLAUDE_CODE_ENTRYPOINT`
/// to `cli` for an interactive session and `sdk-…` for those.
fn hook_command(event: &str) -> String {
    format!(
        r#"[ -n "${TAB_ENV}" ] && case "$CLAUDE_CODE_ENTRYPOINT" in sdk*) false;; esac && cat > "${HOOKS_ENV}/${TAB_ENV}.{event}.json" || cat > /dev/null"#
    )
}

/// The events that deliver a tab's inbox (`relay`): a prompt, or a tool
/// call finishing mid-turn.
const INBOX_EVENTS: [&str; 2] = ["UserPromptSubmit", "PostToolUse"];

/// The hook command that hands Claude its inbox. It takes the file with `mv`,
/// so two Claudes, or two runs, can't both have it, and prints it as
/// `additionalContext`; Huckit wrote it as a JSON string. A subagent's tool
/// calls fire PostToolUse too, with an `agent_id`, and don't take it: the
/// news is for the session itself. It always exits 0, so a missing inbox
/// is no error.
fn inbox_command(event: &str) -> String {
    concat!(
        r#"p=$(cat); [ -n "$HUCKIT_TAB_ID" ] && case "$CLAUDE_CODE_ENTRYPOINT" in sdk*) false;; esac"#,
        r#" && case "$p" in *'"agent_id"'*) false;; esac"#,
        r#" && f="$HUCKIT_HOOKS/$HUCKIT_TAB_ID.inbox.json" && mv "$f" "$f.$$" 2>/dev/null"#,
        r#" && { printf '{"hookSpecificOutput":{"hookEventName":"EVENT","additionalContext":'; cat "$f.$$"; printf '}}'; rm -f "$f.$$"; }"#,
        "; exit 0",
    )
    .replace("EVENT", event)
}

/// The `--settings` JSON for a Claude Huckit starts: the inbox hooks, and
/// with `status` our status hooks too. Those are left out while they're in
/// the user's own settings, which every Claude reads.
pub fn hook_settings(status: bool) -> String {
    let mut hooks = serde_json::Map::new();
    if status {
        for (event, _) in EVENTS {
            hooks.insert(event.to_string(), json!([{ "hooks": [{ "type": "command", "command": hook_command(event) }] }]));
        }
    }
    for event in INBOX_EVENTS {
        let group = json!({ "hooks": [{ "type": "command", "command": inbox_command(event) }] });
        match hooks.get_mut(event).and_then(Value::as_array_mut) {
            Some(groups) => groups.push(group),
            None => {
                hooks.insert(event.to_string(), json!([group]));
            }
        }
    }
    json!({ "hooks": hooks }).to_string()
}

// ---- hooks in the user's own settings ----------------------------------
//
// A `claude` typed at a shell prompt doesn't get `--settings`, so it can't
// report its status. With the user's go-ahead we add the same hooks to their
// `~/.claude/settings.json`, which every Claude reads. The command does
// nothing outside our tabs, so other terminals are unaffected.

/// Claude's user settings: `$CLAUDE_CONFIG_DIR/settings.json`, or
/// `~/.claude/settings.json`.
pub fn user_settings_path() -> Option<PathBuf> {
    let dir = match std::env::var_os("CLAUDE_CONFIG_DIR").filter(|d| !d.is_empty()) {
        Some(dir) => PathBuf::from(dir),
        None => PathBuf::from(std::env::var_os("HOME")?).join(".claude"),
    };
    Some(dir.join("settings.json"))
}

/// A hook group we put there, by any version: its command writes to our hooks
/// folder.
fn is_ours(group: &Value) -> bool {
    let marker = format!("${HOOKS_ENV}/");
    group
        .get("hooks")
        .and_then(Value::as_array)
        .is_some_and(|hooks| hooks.iter().any(|h| h.get("command").and_then(Value::as_str).is_some_and(|c| c.contains(&marker))))
}

/// The settings have this version's hooks for every event we listen to.
pub fn has_user_hooks(settings: &Value) -> bool {
    EVENTS.iter().all(|(event, _)| {
        let command = hook_command(event);
        settings
            .get("hooks")
            .and_then(|h| h.get(*event))
            .and_then(Value::as_array)
            .is_some_and(|groups| {
                groups.iter().any(|g| {
                    g.get("hooks")
                        .and_then(Value::as_array)
                        .is_some_and(|hs| hs.iter().any(|h| h.get("command").and_then(Value::as_str) == Some(&command)))
                })
            })
    })
}

/// Add our hooks to the settings (`on`), or take them out. Hooks of our own
/// from an older version are replaced; anything else is left as it is. An
/// event, or the `hooks` object, that ends up empty is removed.
pub fn set_hooks_in(settings: &mut Value, on: bool) -> Result<(), String> {
    let Some(root) = settings.as_object_mut() else { return Err("it isn't a JSON object".into()) };
    let hooks = root.entry("hooks").or_insert_with(|| json!({}));
    let Some(hooks) = hooks.as_object_mut() else { return Err("its \"hooks\" isn't an object".into()) };
    for (event, _) in EVENTS {
        let groups = hooks.entry(event.to_string()).or_insert_with(|| json!([]));
        let Some(groups) = groups.as_array_mut() else { return Err(format!("its \"{event}\" hooks aren't a list")) };
        groups.retain(|g| !is_ours(g));
        if on {
            groups.push(json!({ "hooks": [{ "type": "command", "command": hook_command(event) }] }));
        }
    }
    hooks.retain(|_, groups| groups.as_array().is_none_or(|g| !g.is_empty()));
    if hooks.is_empty() {
        root.remove("hooks");
    }
    Ok(())
}

/// Our hooks are in the user's settings now.
pub fn user_hooks_installed() -> bool {
    let Some(path) = user_settings_path() else { return false };
    std::fs::read_to_string(path).ok().and_then(|s| serde_json::from_str::<Value>(&s).ok()).is_some_and(|v| has_user_hooks(&v))
}

/// Add our hooks to the user's settings, or take them out. The file is
/// rewritten in place (through a symlink, if it is one) with its keys in the
/// same order, after the first change is backed up to `backup`. A file that
/// isn't valid JSON is left alone.
pub fn set_user_hooks(on: bool, backup: &Path) -> Result<(), String> {
    let path = user_settings_path().ok_or("no home folder")?;
    let shown = crate::state::tildify(&path);
    let path = std::fs::canonicalize(&path).unwrap_or(path);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("couldn't read {shown}: {e}")),
    };
    let mut settings: Value = if text.trim().is_empty() {
        json!({})
    } else {
        serde_json::from_str(&text).map_err(|e| format!("{shown} isn't valid JSON ({e}), so it was left alone"))?
    };
    set_hooks_in(&mut settings, on).map_err(|e| format!("{shown} was left alone: {e}"))?;
    if !text.is_empty() && !backup.exists() {
        std::fs::write(backup, &text).map_err(|e| format!("couldn't back up {shown}: {e}"))?;
    }
    let out = serde_json::to_string_pretty(&settings).map_err(|e| e.to_string())? + "\n";
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("couldn't create {}: {e}", dir.display()))?;
    }
    // Write beside it, then rename, so Claude never reads half a file.
    let tmp = path.with_extension("json.huckit-tmp");
    std::fs::write(&tmp, out).map_err(|e| format!("couldn't write {shown}: {e}"))?;
    std::fs::rename(&tmp, &path).map_err(|e| format!("couldn't write {shown}: {e}"))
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
    /// What's still running in the background since the last turn ended.
    /// A new turn doesn't end it, so it stays listed while one runs.
    pub background: Vec<Activity>,
    /// When that turn ended: the Stop the background list came from.
    pub stopped_at: Option<SystemTime>,
    /// What Claude said last in that turn.
    pub last_message: Option<String>,
    pub changed_at: SystemTime,
}

/// Something Claude is doing: a short `kind` for the sidebar ("bash",
/// "agent", "loop") and what exactly, for its tooltip.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Activity {
    pub kind: String,
    pub detail: Option<String>,
    /// A background task's id, which its end notification names.
    pub task_id: Option<String>,
    /// The URL a background task is about, such as the artifact a monitor
    /// watches. That watch's end notification names the URL, not the id.
    pub url: Option<String>,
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
            n => return Some(Activity { kind: n.to_lowercase(), ..Default::default() }),
        };
        Some(Activity { kind: kind.into(), detail, ..Default::default() })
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
            let task_id = t.get("id").and_then(Value::as_str).map(str::to_string);
            let url = t.get("description").and_then(Value::as_str).and_then(crate::prompts::first_url);
            Activity { kind, detail, task_id, url }
        });
        let crons = list("session_crons").into_iter().map(|c| {
            let recurring = c.get("recurring").and_then(Value::as_bool).unwrap_or(false);
            let detail = match (text(&c, "prompt"), text(&c, "schedule")) {
                (Some(prompt), Some(when)) => Some(format!("{prompt} ({when})")),
                (prompt, when) => prompt.or(when),
            };
            Activity { kind: if recurring { "loop" } else { "wakeup" }.into(), detail, ..Default::default() }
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
    // The last turn's Stop. A Notification that Claude is idle can come
    // after it, and a new turn can be running, so it needn't be the latest.
    let stop = events.iter().find(|(e, ..)| *e == "Stop");
    // A Claude started since that Stop (resumed, or /clear) didn't inherit
    // its tasks; they ended with the old process. Compacting keeps them.
    let restarted = stop.is_some_and(|(_, _, _, stop_at)| {
        events.iter().any(|(e, path, _, at)| {
            *e == "SessionStart" && at > stop_at && read(path).get("source").and_then(Value::as_str) != Some("compact")
        })
    });
    let background = match stop {
        Some((_, stop_path, ..)) if !restarted && status != AgentStatus::Ended => {
            Activity::background(&read(stop_path))
        }
        _ => Vec::new(),
    };
    let stopped_at = stop.map(|(.., at)| *at);
    let last_message = stop.and_then(|(_, path, ..)| read(path).get("last_assistant_message").and_then(Value::as_str).map(str::to_string));

    Some(HookState {
        status,
        session_id: text("session_id"),
        transcript: text("transcript_path").map(PathBuf::from),
        message: text("message"),
        asking,
        cwd: text("cwd").map(PathBuf::from),
        activity,
        background,
        stopped_at,
        last_message,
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
    let _ = std::fs::remove_file(crate::relay::inbox_path(dir, tab));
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
    fn only_the_inbox_hooks_while_the_status_hooks_are_in_claudes_own() {
        let with = ClaudeLaunch::New.args_with("S", true);
        assert_eq!(with[..3], ["--session-id", "S", "--settings"]);
        let v: Value = serde_json::from_str(&with[3]).unwrap();
        assert_eq!(v["hooks"]["Stop"][0]["hooks"][0]["command"], hook_command("Stop"));
        assert_eq!(v["hooks"]["PostToolUse"][1]["hooks"][0]["command"], inbox_command("PostToolUse"));
        let without = ClaudeLaunch::New.args_with("S", false);
        assert_eq!(without[..3], ["--session-id", "S", "--settings"]);
        let v: Value = serde_json::from_str(&without[3]).unwrap();
        let events: Vec<&String> = v["hooks"].as_object().unwrap().keys().collect();
        assert_eq!(events, ["UserPromptSubmit", "PostToolUse"]);
        assert_eq!(v["hooks"]["UserPromptSubmit"].as_array().unwrap().len(), 1);
        assert_eq!(v["hooks"]["UserPromptSubmit"][0]["hooks"][0]["command"], inbox_command("UserPromptSubmit"));
    }

    /// The inbox command in a shell: it hands over the inbox once, as
    /// additionalContext, and not to a subagent, a `claude -p`, or a
    /// Claude outside a tab.
    #[test]
    fn inbox_command_hands_over_the_inbox_once() {
        let dir = std::env::temp_dir().join(format!("huckit-inbox-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let inbox = crate::relay::inbox_path(&dir, "a");
        let run = |tab: Option<&str>, entry: &str, payload: &str| -> String {
            let mut cmd = std::process::Command::new("/bin/sh");
            cmd.arg("-c").arg(inbox_command("PostToolUse")).env_remove(TAB_ENV).env("CLAUDE_CODE_ENTRYPOINT", entry);
            cmd.env(HOOKS_ENV, &dir).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped());
            if let Some(tab) = tab {
                cmd.env(TAB_ENV, tab);
            }
            let mut child = cmd.spawn().unwrap();
            std::io::Write::write_all(child.stdin.as_mut().unwrap(), payload.as_bytes()).unwrap();
            let out = child.wait_with_output().unwrap();
            assert!(out.status.success());
            String::from_utf8(out.stdout).unwrap()
        };
        let text = "News: “quotes” and \\ and\nnewlines, 'single' too";
        std::fs::write(&inbox, serde_json::to_string(text).unwrap()).unwrap();
        // Not for a subagent, a `claude -p`, or another tab's Claude.
        assert_eq!(run(Some("a"), "cli", r#"{"agent_id":"x","tool_name":"Read"}"#), "");
        assert_eq!(run(Some("a"), "sdk-cli", "{}"), "");
        assert_eq!(run(Some("b"), "cli", "{}"), "");
        assert_eq!(run(None, "cli", "{}"), "");
        assert!(inbox.exists());
        // A tool's output that mentions agent_id inside a string still takes it.
        let out = run(Some("a"), "cli", r#"{"tool_response":"say \"agent_id\" here"}"#);
        let v: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v["hookSpecificOutput"]["hookEventName"], "PostToolUse");
        assert_eq!(v["hookSpecificOutput"]["additionalContext"], text);
        assert!(!inbox.exists());
        // Once only.
        assert_eq!(run(Some("a"), "cli", "{}"), "");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn user_hooks_merge_and_come_out_cleanly() {
        let theirs = json!({
            "model": "opus",
            "hooks": {
                "Stop": [{ "hooks": [{ "type": "command", "command": "say done" }] }],
                "PreToolUse": [{ "matcher": "Bash", "hooks": [{ "type": "command", "command": "audit" }] }]
            },
            "permissions": { "allow": ["Bash(ls:*)"] }
        });
        let mut s = theirs.clone();
        assert!(!has_user_hooks(&s));
        set_hooks_in(&mut s, true).unwrap();
        assert!(has_user_hooks(&s));
        // Their keys keep their order, and their hooks stay first.
        let keys: Vec<&String> = s.as_object().unwrap().keys().collect();
        assert_eq!(keys, ["model", "hooks", "permissions"]);
        assert_eq!(s["hooks"]["Stop"][0]["hooks"][0]["command"], "say done");
        assert_eq!(s["hooks"]["Stop"].as_array().unwrap().len(), 2);
        // Twice is the same as once.
        let once = s.clone();
        set_hooks_in(&mut s, true).unwrap();
        assert_eq!(s, once);
        // Out again: exactly what they had.
        set_hooks_in(&mut s, false).unwrap();
        assert_eq!(s, theirs);

        // An older version's command is replaced, not added to.
        let old = r#"[ -n "$HUCKIT_TAB_ID" ] && cat > "$HUCKIT_HOOKS/$HUCKIT_TAB_ID.Stop.json" || cat > /dev/null"#;
        let mut s = json!({ "hooks": { "Stop": [{ "hooks": [{ "type": "command", "command": old }] }] } });
        set_hooks_in(&mut s, true).unwrap();
        assert_eq!(s["hooks"]["Stop"].as_array().unwrap().len(), 1);
        assert!(has_user_hooks(&s));
        // Nothing of theirs: the hooks object goes too.
        set_hooks_in(&mut s, false).unwrap();
        assert_eq!(s, json!({}));

        assert!(set_hooks_in(&mut json!([]), true).is_err());
        assert!(set_hooks_in(&mut json!({ "hooks": [] }), true).is_err());
    }

    /// The command itself, in a shell: it writes for a Claude in a tab, and
    /// not for one outside a tab or a `claude -p` started inside one.
    #[test]
    fn hook_command_writes_only_for_a_tabs_own_claude() {
        let dir = std::env::temp_dir().join(format!("huckit-hookcmd-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let run = |tab: Option<&str>, entry: Option<&str>| {
            let mut cmd = std::process::Command::new("/bin/sh");
            cmd.arg("-c").arg(hook_command("Stop")).env_remove(TAB_ENV).env_remove("CLAUDE_CODE_ENTRYPOINT");
            cmd.env(HOOKS_ENV, &dir).stdin(std::process::Stdio::piped());
            if let Some(tab) = tab {
                cmd.env(TAB_ENV, tab);
            }
            if let Some(entry) = entry {
                cmd.env("CLAUDE_CODE_ENTRYPOINT", entry);
            }
            let mut child = cmd.spawn().unwrap();
            std::io::Write::write_all(child.stdin.as_mut().unwrap(), b"{\"x\":1}").unwrap();
            assert!(child.wait().unwrap().success());
        };
        run(Some("a"), Some("cli"));
        run(Some("b"), None);
        run(Some("c"), Some("sdk-cli"));
        run(None, Some("cli"));
        let mut written: Vec<String> =
            std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        written.sort();
        assert_eq!(written, ["a.Stop.json", "b.Stop.json"]);
        assert_eq!(std::fs::read_to_string(dir.join("a.Stop.json")).unwrap(), "{\"x\":1}");
        let _ = std::fs::remove_dir_all(dir);
    }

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
    fn resume_sends_its_prompt_last() {
        let resume = ClaudeLaunch::Resume { session: "A".into(), prompt: Some("Carry on".into()) };
        let args = resume.args("A");
        assert_eq!(args[..2], ["--resume", "A"]);
        assert_eq!(args.last().map(String::as_str), Some("Carry on"));
        let plain = ClaudeLaunch::Resume { session: "A".into(), prompt: None };
        assert_eq!(plain.args("A").last().map(String::as_str), Some(hook_settings(true).as_str()));
    }

    #[test]
    fn resume_prompt_says_what_stopped() {
        assert_eq!(resume_prompt(false, None, &[]), None);
        let turn = resume_prompt(true, Some("bash · npm test"), &[]).unwrap();
        assert!(turn.contains("stopped your turn") && turn.contains("bash · npm test") && turn.contains("Carry on"));
        assert!(!turn.contains("background"));
        let stopped = ["loop · /babysit (*/5 * * * *)".to_string(), "agent · Explore: find hooks".to_string()];
        let idle = resume_prompt(false, None, &stopped).unwrap();
        assert!(!idle.contains("Carry on"));
        assert!(idle.contains("\n- loop · /babysit (*/5 * * * *)\n- agent · Explore: find hooks"));
        assert!(resume_prompt(true, None, &stopped).unwrap().contains("stopped too"));
    }

    #[test]
    fn start_sends_its_prompt_last() {
        let args = ClaudeLaunch::Start { prompt: "site: new screenshots".into() }.args("B");
        assert_eq!(args[..2], ["--session-id", "B"]);
        assert_eq!(args.last().map(String::as_str), Some("site: new screenshots"));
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
        let v: Value = serde_json::from_str(&hook_settings(true)).unwrap();
        for (event, _) in EVENTS {
            let cmd = v["hooks"][event][0]["hooks"][0]["command"].as_str().unwrap();
            assert!(cmd.contains(&format!("$HUCKIT_TAB_ID.{event}.json")), "{cmd}");
        }
        for event in INBOX_EVENTS {
            let cmd = v["hooks"][event][1]["hooks"][0]["command"].as_str().unwrap();
            assert_eq!(cmd, inbox_command(event));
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
        assert_eq!(state.activity, Some(Activity { kind: "bash".into(), detail: Some("Run the tests".into()), ..Default::default() }));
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
        assert_eq!(state.background[0].task_id.as_deref(), Some("a"));

        // Still listed when Claude later says it's idle...
        wait();
        std::fs::write(dir.join("t.Notification.json"), r#"{"message":"Claude is waiting for your input"}"#).unwrap();
        assert_eq!(read_hook_state(&dir, "t").unwrap().background.len(), 3);
        // ...or after compacting...
        wait();
        std::fs::write(dir.join("t.SessionStart.json"), r#"{"source":"compact"}"#).unwrap();
        assert_eq!(read_hook_state(&dir, "t").unwrap().background.len(), 3);
        // ...or while a new turn runs, since the tasks keep going...
        wait();
        std::fs::write(dir.join("t.UserPromptSubmit.json"), "{}").unwrap();
        assert_eq!(read_hook_state(&dir, "t").unwrap().background.len(), 3);
        // ...but not in a Claude resumed since, whose tasks died with the old one.
        wait();
        std::fs::write(dir.join("t.SessionStart.json"), r#"{"source":"resume"}"#).unwrap();
        assert!(read_hook_state(&dir, "t").unwrap().background.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn transcript_path_encoding() {
        let p = transcript_path(Path::new("/Users/me/Work/huckit"), "id").unwrap();
        assert!(p.ends_with(".claude/projects/-Users-me-Work-huckit/id.jsonl"));
    }
}
