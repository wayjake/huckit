//! The prompts you gave a Claude session, read from its transcript.
//!
//! Claude Code appends every event to `~/.claude/projects/<folder>/<id>.jsonl`.
//! Your prompts are the entries whose `origin.kind` is `"human"`: `user`
//! entries for prompts typed at the input box, and `queued_command`
//! attachments for messages sent while Claude was mid-turn. Tool results,
//! task notifications and injected context have other origins.
//!
//! Claude's own replies (`assistant` entries) carry the model that answered
//! and the effort it ran at, so the latest one says what the session uses now.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::Value;

#[derive(Clone, Debug, PartialEq)]
pub struct Prompt {
    pub text: String,
    /// ISO 8601, as Claude writes it.
    pub timestamp: Option<String>,
    /// Copied from the parent when this session was forked.
    pub inherited: bool,
}

/// One transcript, read incrementally as it grows.
pub struct PromptLog {
    pub path: PathBuf,
    session: String,
    offset: u64,
    pub prompts: Vec<Prompt>,
    /// The model of Claude's latest reply, e.g. `claude-opus-5-5`.
    pub model: Option<String>,
    /// The effort level of that reply, e.g. `high`. None for models without one.
    pub effort: Option<String>,
    /// When you last stopped Claude mid-turn with Esc (transcript timestamp
    /// format). No hook fires for that, so this is how a turn that never
    /// reached Stop is known to be over.
    pub interrupted_at: Option<String>,
    /// Background tasks Claude was told have ended. No hook fires for that
    /// until Claude's next turn, and some notifications (a lost artifact
    /// watch) wait for your next prompt, so this is how the sidebar knows.
    pub ended_tasks: Vec<TaskEnd>,
}

/// A `<task-notification>` saying a background task is over.
#[derive(Clone, Debug, PartialEq)]
pub struct TaskEnd {
    /// The task it names, when it names one.
    pub task_id: Option<String>,
    /// The artifact a watch was on, for "Stopped watching" notices, which
    /// name no task.
    pub url: Option<String>,
    /// Transcript timestamp format.
    pub at: String,
}

impl PromptLog {
    pub fn new(path: PathBuf, session: String) -> PromptLog {
        PromptLog {
            path,
            session,
            offset: 0,
            prompts: Vec::new(),
            model: None,
            effort: None,
            interrupted_at: None,
            ended_tasks: Vec::new(),
        }
    }

    /// Read whatever was appended since last time. Returns true if new
    /// prompts arrived.
    pub fn refresh(&mut self) -> bool {
        let Ok(mut file) = std::fs::File::open(&self.path) else { return false };
        let len = file.metadata().map(|m| m.len()).unwrap_or(0);
        if len < self.offset {
            // Rewritten from scratch; start over.
            self.offset = 0;
            self.prompts.clear();
            self.model = None;
            self.effort = None;
            self.interrupted_at = None;
            self.ended_tasks.clear();
        }
        if len == self.offset || file.seek(SeekFrom::Start(self.offset)).is_err() {
            return false;
        }
        let mut bytes = Vec::new();
        if file.read_to_end(&mut bytes).is_err() {
            return false;
        }
        // Only consume complete lines; Claude may be mid-write.
        let Some(end) = bytes.iter().rposition(|b| *b == b'\n') else { return false };
        self.offset += end as u64 + 1;

        let before = self.prompts.len();
        let lines = || bytes[..end].split(|b| *b == b'\n').filter_map(|l| std::str::from_utf8(l).ok());
        // Only the newest reply matters, so read back from the end.
        if let Some((model, effort)) = lines().rev().find_map(parse_reply) {
            self.model = Some(model);
            self.effort = effort;
        }
        if let Some(at) = lines().rev().find_map(parse_interrupt) {
            self.interrupted_at = Some(at);
        }
        self.ended_tasks.extend(lines().filter_map(parse_task_end));
        for line in bytes[..end].split(|b| *b == b'\n') {
            let Ok(line) = std::str::from_utf8(line) else { continue };
            if let Some(prompt) = parse_line(line, &self.session) {
                // The same message can be recorded twice (queued, then delivered).
                if self.prompts.last().is_some_and(|p| p.text == prompt.text) {
                    continue;
                }
                self.prompts.push(prompt);
            }
        }
        self.prompts.len() > before
    }
}

/// The prompt recorded on one transcript line, if it is one.
pub fn parse_line(line: &str, session: &str) -> Option<Prompt> {
    // Transcripts carry large API payloads; skip lines that can't be prompts
    // before paying for a full parse.
    if !line.contains("\"human\"") {
        return None;
    }
    let entry: Value = serde_json::from_str(line).ok()?;
    let is_human = |v: &Value| v.get("origin").and_then(|o| o.get("kind")).and_then(Value::as_str) == Some("human");

    let (content, timestamp) = match entry.get("type").and_then(Value::as_str)? {
        "user" if is_human(&entry) && entry.get("isMeta") != Some(&Value::Bool(true)) => {
            (entry.get("message")?.get("content")?, entry.get("timestamp"))
        }
        "attachment" => {
            let attachment = entry.get("attachment")?;
            if attachment.get("type").and_then(Value::as_str) != Some("queued_command") || !is_human(attachment) {
                return None;
            }
            (attachment.get("prompt")?, attachment.get("timestamp").or(entry.get("timestamp")))
        }
        _ => return None,
    };

    let text = display_text(content)?;
    let inherited = entry
        .get("sessionId")
        .or(entry.get("session_id"))
        .and_then(Value::as_str)
        .is_some_and(|id| id != session);
    Some(Prompt { text, timestamp: timestamp.and_then(Value::as_str).map(str::to_string), inherited })
}

#[derive(Deserialize)]
struct Reply {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default, rename = "isSidechain")]
    is_sidechain: bool,
    message: Option<ReplyMessage>,
    effort: Option<Value>,
}

#[derive(Deserialize)]
struct ReplyMessage {
    model: Option<String>,
}

/// The model and effort of a reply from Claude, if the line is one.
pub fn parse_reply(line: &str) -> Option<(String, Option<String>)> {
    if !line.contains("\"type\":\"assistant\"") {
        return None;
    }
    // A typed parse skips the reply's content instead of building it.
    let reply: Reply = serde_json::from_str(line).ok()?;
    if reply.kind != "assistant" || reply.is_sidechain {
        return None;
    }
    // Errors and interruptions are written as replies from "<synthetic>".
    let model = reply.message?.model.filter(|m| m.starts_with("claude"))?;
    let effort = reply.effort.and_then(|e| match e {
        Value::String(s) => Some(s),
        other => other.get("level").and_then(Value::as_str).map(str::to_string),
    });
    Some((model, effort))
}

/// The time of an interruption, if the line records one: Claude writes a
/// `user` entry saying "[Request interrupted by user]" (or "…for tool use")
/// when Esc stops a turn.
pub fn parse_interrupt(line: &str) -> Option<String> {
    if !line.contains("[Request interrupted") {
        return None;
    }
    let entry: Value = serde_json::from_str(line).ok()?;
    if entry.get("type").and_then(Value::as_str) != Some("user") || entry.get("isSidechain") == Some(&Value::Bool(true)) {
        return None;
    }
    let content = entry.get("message")?.get("content")?;
    let text = match content {
        Value::String(s) => s.as_str(),
        Value::Array(blocks) => blocks.iter().find_map(|b| b.get("text").and_then(Value::as_str))?,
        _ => return None,
    };
    if !text.trim_start().starts_with("[Request interrupted") {
        return None;
    }
    entry.get("timestamp").and_then(Value::as_str).map(str::to_string)
}

/// A background task's end, if the line records one. Claude writes each
/// `<task-notification>` when it's queued (a `queue-operation`) and again
/// when it's delivered; either will do. A notification with a `<status>`
/// other than running is a task finishing, failing or being stopped. Monitor
/// events name their task too, but carry no status. A lost artifact watch
/// names the artifact instead ("Stopped watching …").
pub fn parse_task_end(line: &str) -> Option<TaskEnd> {
    if !line.contains("<task-notification>") {
        return None;
    }
    let entry: Value = serde_json::from_str(line).ok()?;
    if entry.get("isSidechain") == Some(&Value::Bool(true)) {
        return None;
    }
    let at = entry.get("timestamp").and_then(Value::as_str)?.to_string();
    let text = find_text(&entry, "<task-notification>")?;
    let task_id = tag(text, "task-id").filter(|s| !s.is_empty());
    let over = match tag(text, "status") {
        Some(status) => !matches!(status.as_str(), "running" | "pending"),
        None => false,
    };
    if task_id.is_some() && over {
        return Some(TaskEnd { task_id, url: None, at });
    }
    let stopped_watching = tag(text, "task-type").as_deref() == Some("artifact-watch-lifecycle")
        && tag(text, "summary").is_some_and(|s| s.starts_with("Stopped watching"));
    if stopped_watching {
        let url = tag(text, "event").as_deref().and_then(first_url)?;
        return Some(TaskEnd { task_id: None, url: Some(url), at });
    }
    None
}

/// The first string in a JSON value that contains `needle`.
fn find_text<'a>(value: &'a Value, needle: &str) -> Option<&'a str> {
    match value {
        Value::String(s) => s.contains(needle).then_some(s.as_str()),
        Value::Array(items) => items.iter().find_map(|v| find_text(v, needle)),
        Value::Object(map) => map.values().find_map(|v| find_text(v, needle)),
        _ => None,
    }
}

/// The first `https://` URL in some text.
pub fn first_url(text: &str) -> Option<String> {
    let start = text.find("https://")?;
    let url: String = text[start..]
        .chars()
        .take_while(|c| !c.is_whitespace() && !matches!(c, ')' | '"' | '\'' | '<' | '>' | ','))
        .collect();
    Some(url.trim_end_matches(['.', ';', ':']).to_string())
}

/// `claude-opus-5-5` → `Opus 5.5`, `claude-3-5-sonnet-20241022` → `Sonnet 3.5`.
/// Anything else is shown as it is.
pub fn model_label(id: &str) -> String {
    let base = id.split('[').next().unwrap_or(id);
    let Some(rest) = base.strip_prefix("claude-") else { return id.to_string() };
    let mut family = None;
    let mut version = Vec::new();
    for part in rest.split('-') {
        if part.chars().all(|c| c.is_ascii_digit()) {
            // Skip a release date like 20241022.
            if part.len() <= 2 {
                version.push(part);
            }
        } else if family.is_none() {
            let mut chars = part.chars();
            family = chars.next().map(|c| c.to_uppercase().chain(chars).collect::<String>());
        } else {
            return id.to_string();
        }
    }
    let Some(family) = family else { return id.to_string() };
    let label = if version.is_empty() { family } else { format!("{family} {}", version.join(".")) };
    if id.contains("[1m]") { format!("{label} 1M") } else { label }
}

/// Prompt text for display: text blocks joined, images noted, slash
/// commands shown the way they were typed.
fn display_text(content: &Value) -> Option<String> {
    let text = match content {
        Value::String(s) => s.clone(),
        Value::Array(blocks) => {
            let mut parts = Vec::new();
            for block in blocks {
                match block.get("type").and_then(Value::as_str) {
                    Some("text") => parts.extend(block.get("text").and_then(Value::as_str).map(str::to_string)),
                    Some("image") => parts.push("[image]".into()),
                    _ => {}
                }
            }
            parts.join(" ")
        }
        _ => return None,
    };
    let text = text.trim();
    if let Some(command) = tag(text, "command-name") {
        let args = tag(text, "command-args").unwrap_or_default();
        let command = if command.starts_with('/') { command } else { format!("/{command}") };
        return Some(format!("{command} {args}").trim().to_string());
    }
    if text.is_empty() || text.starts_with('<') || text.starts_with("[Request interrupted") {
        return None;
    }
    Some(text.to_string())
}

fn tag(text: &str, name: &str) -> Option<String> {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let start = text.find(&open)? + open.len();
    let end = text[start..].find(&close)? + start;
    Some(text[start..end].trim().to_string())
}

/// The newest transcript in a folder's project directory, for a `claude`
/// that was started by hand and never reported its session.
pub fn latest_transcript(cwd: &Path) -> Option<(PathBuf, String)> {
    let dir = crate::claude::transcript_path(cwd, "x")?.parent()?.to_path_buf();
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "jsonl"))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .max_by_key(|(modified, _)| *modified)
        .map(|(_, path)| {
            let id = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            (path, id)
        })
}

/// The current time in the transcript's timestamp format, which compares
/// correctly as a string.
pub fn iso_now() -> String {
    iso(std::time::SystemTime::now())
}

/// A time in the transcript's timestamp format.
pub fn iso(at: std::time::SystemTime) -> String {
    let now = at.duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    let t = now.as_secs() as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::gmtime_r(&t, &mut tm) };
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min,
        tm.tm_sec,
        now.subsec_millis()
    )
}

/// "14:05" for today, "Nov 30 14:05" for earlier, in local time.
pub fn format_time(iso: &str) -> Option<String> {
    let num = |range: std::ops::Range<usize>| iso.get(range)?.parse::<i32>().ok();
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    tm.tm_year = num(0..4)? - 1900;
    tm.tm_mon = num(5..7)? - 1;
    tm.tm_mday = num(8..10)?;
    tm.tm_hour = num(11..13)?;
    tm.tm_min = num(14..16)?;
    tm.tm_sec = num(17..19)?;
    let t = unsafe { libc::timegm(&mut tm) };
    let local = |t: libc::time_t| {
        let mut out: libc::tm = unsafe { std::mem::zeroed() };
        unsafe { libc::localtime_r(&t, &mut out) };
        out
    };
    let when = local(t);
    let now = local(unsafe { libc::time(std::ptr::null_mut()) });
    let clock = format!("{:02}:{:02}", when.tm_hour, when.tm_min);
    if (when.tm_year, when.tm_yday) == (now.tm_year, now.tm_yday) {
        return Some(clock);
    }
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    Some(format!("{} {} {clock}", MONTHS[when.tm_mon.clamp(0, 11) as usize], when.tm_mday))
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: &str = "sess";

    fn line(v: serde_json::Value) -> String {
        v.to_string()
    }

    #[test]
    fn typed_prompt() {
        let l = line(serde_json::json!({
            "type": "user", "sessionId": S, "timestamp": "2026-12-01T19:00:00.000Z",
            "origin": {"kind": "human"}, "message": {"role": "user", "content": "fix the bug"}
        }));
        let p = parse_line(&l, S).unwrap();
        assert_eq!(p.text, "fix the bug");
        assert!(!p.inherited);
        assert_eq!(p.timestamp.as_deref(), Some("2026-12-01T19:00:00.000Z"));
    }

    #[test]
    fn mid_turn_message_counts_but_task_notification_does_not() {
        let human = line(serde_json::json!({
            "type": "attachment", "sessionId": S,
            "attachment": {"type": "queued_command", "prompt": "also do X", "origin": {"kind": "human"}}
        }));
        assert_eq!(parse_line(&human, S).unwrap().text, "also do X");
        let task = line(serde_json::json!({
            "type": "attachment", "sessionId": S,
            "attachment": {"type": "queued_command", "prompt": "<task-notification>…", "origin": {"kind": "task-notification"}}
        }));
        assert!(parse_line(&task, S).is_none());
    }

    #[test]
    fn tool_results_and_meta_are_skipped() {
        let tool = line(serde_json::json!({
            "type": "user", "sessionId": S, "toolUseResult": {},
            "message": {"content": [{"type": "tool_result", "content": "ok"}]}
        }));
        assert!(parse_line(&tool, S).is_none());
        let meta = line(serde_json::json!({
            "type": "user", "isMeta": true, "origin": {"kind": "human"}, "message": {"content": "Caveat"}
        }));
        assert!(parse_line(&meta, S).is_none());
    }

    #[test]
    fn slash_commands_images_and_forks() {
        let cmd = line(serde_json::json!({
            "type": "user", "sessionId": S, "origin": {"kind": "human"},
            "message": {"content": "<command-name>/model</command-name>\n<command-message>model</command-message>\n<command-args>haiku</command-args>"}
        }));
        assert_eq!(parse_line(&cmd, S).unwrap().text, "/model haiku");
        let image = line(serde_json::json!({
            "type": "user", "sessionId": "parent", "origin": {"kind": "human"},
            "message": {"content": [{"type": "image"}, {"type": "text", "text": "what is this"}]}
        }));
        let p = parse_line(&image, S).unwrap();
        assert_eq!(p.text, "[image] what is this");
        assert!(p.inherited);
    }

    #[test]
    fn log_reads_incrementally_and_waits_for_whole_lines() {
        let path = std::env::temp_dir().join(format!("huckit-prompts-{}.jsonl", uuid::Uuid::new_v4()));
        let entry = |text: &str| {
            line(serde_json::json!({"type": "user", "sessionId": S, "origin": {"kind": "human"}, "message": {"content": text}}))
        };
        std::fs::write(&path, format!("{}\n{}", entry("one"), &entry("two")[..10])).unwrap();
        let mut log = PromptLog::new(path.clone(), S.into());
        assert!(log.refresh());
        assert_eq!(log.prompts.len(), 1);
        std::fs::write(&path, format!("{}\n{}\n", entry("one"), entry("two"))).unwrap();
        assert!(log.refresh());
        assert_eq!(log.prompts.iter().map(|p| p.text.as_str()).collect::<Vec<_>>(), ["one", "two"]);
        assert!(!log.refresh());
        let _ = std::fs::remove_file(path);
    }

    /// `HUCKIT_TEST_TRANSCRIPT=<path> cargo test real_transcript -- --nocapture`
    /// prints what the panel would show for a real session.
    #[test]
    fn real_transcript() {
        let Ok(path) = std::env::var("HUCKIT_TEST_TRANSCRIPT") else { return };
        let path = PathBuf::from(path);
        let session = path.file_stem().unwrap().to_string_lossy().into_owned();
        let mut log = PromptLog::new(path, session);
        log.refresh();
        for (i, p) in log.prompts.iter().enumerate() {
            let when = p.timestamp.as_deref().and_then(format_time).unwrap_or_default();
            let text: String = p.text.chars().take(70).collect();
            println!("{:>2}. [{when}] {text}", i + 1);
        }
        println!("model {:?}, effort {:?}", log.model, log.effort);
    }

    #[test]
    fn reply_model_and_effort() {
        let reply = |v: serde_json::Value| parse_reply(&line(v));
        let r = reply(serde_json::json!({
            "type": "assistant", "effort": "high", "advisorModel": "claude-fable-5-2",
            "message": {"model": "claude-opus-5-5", "content": [{"type": "text", "text": "hi"}]}
        }));
        assert_eq!(r, Some(("claude-opus-5-5".into(), Some("high".into()))));
        let r = reply(serde_json::json!({"type": "assistant", "message": {"model": "claude-haiku-5-5"}}));
        assert_eq!(r, Some(("claude-haiku-5-5".into(), None)));
        assert!(reply(serde_json::json!({"type": "assistant", "message": {"model": "<synthetic>"}})).is_none());
        assert!(reply(serde_json::json!({"type": "assistant", "isSidechain": true, "message": {"model": "claude-haiku-5-5"}})).is_none());
        // A prompt that mentions the string is still a prompt.
        let quoted = line(serde_json::json!({"type": "user", "message": {"content": "\"type\":\"assistant\""}}));
        assert!(parse_reply(&quoted).is_none());
    }

    #[test]
    fn latest_reply_wins() {
        let path = std::env::temp_dir().join(format!("huckit-reply-{}.jsonl", uuid::Uuid::new_v4()));
        let reply = |model: &str, effort: &str| {
            line(serde_json::json!({"type": "assistant", "effort": effort, "message": {"model": model}})) + "\n"
        };
        std::fs::write(&path, reply("claude-opus-5-5", "high") + &reply("claude-sonnet-5-5", "low")).unwrap();
        let mut log = PromptLog::new(path.clone(), S.into());
        log.refresh();
        assert_eq!((log.model.as_deref(), log.effort.as_deref()), (Some("claude-sonnet-5-5"), Some("low")));
        // A later chunk with no reply keeps what we had.
        let mut f = std::fs::OpenOptions::new().append(true).open(&path).unwrap();
        std::io::Write::write_all(&mut f, b"{\"type\":\"user\"}\n").unwrap();
        log.refresh();
        assert_eq!(log.model.as_deref(), Some("claude-sonnet-5-5"));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn model_labels() {
        assert_eq!(model_label("claude-opus-5-5"), "Opus 5.5");
        assert_eq!(model_label("claude-fable-5-2"), "Fable 5.2");
        assert_eq!(model_label("claude-haiku-4-5-20251001"), "Haiku 4.5");
        assert_eq!(model_label("claude-3-5-sonnet-20241022"), "Sonnet 3.5");
        assert_eq!(model_label("claude-opus-5-5[1m]"), "Opus 5.5 1M");
        assert_eq!(model_label("gpt-x"), "gpt-x");
    }

    #[test]
    fn time_formatting() {
        let now = iso_now();
        assert_eq!(now.len(), "2026-12-01T19:34:50.318Z".len());
        assert!(now.as_str() > "2026-01-01T00:00:00.000Z");
        assert!(format_time("2020-01-02T03:04:05.000Z").unwrap().contains(':'));
        assert!(format_time("garbage").is_none());
        let at = std::time::UNIX_EPOCH + std::time::Duration::from_millis(1_765_000_000_123);
        assert_eq!(iso(at), "2025-12-06T05:46:40.123Z");
    }

    #[test]
    fn interruptions() {
        let entry = |v: serde_json::Value| parse_interrupt(&line(v));
        // As Claude writes it when Esc stops a turn.
        let esc = entry(serde_json::json!({
            "type": "user", "isSidechain": false, "timestamp": "2026-12-04T15:22:31.955Z",
            "message": {"role": "user", "content": [{"type": "text", "text": "[Request interrupted by user]"}]}
        }));
        assert_eq!(esc.as_deref(), Some("2026-12-04T15:22:31.955Z"));
        let tool = entry(serde_json::json!({
            "type": "user", "timestamp": "2026-12-04T15:22:32.000Z",
            "message": {"content": "[Request interrupted by user for tool use]"}
        }));
        assert!(tool.is_some());
        // A subagent's, or a prompt that only mentions it, doesn't count.
        assert!(entry(serde_json::json!({
            "type": "user", "isSidechain": true, "timestamp": "t",
            "message": {"content": "[Request interrupted by user]"}
        })).is_none());
        assert!(entry(serde_json::json!({
            "type": "user", "timestamp": "t",
            "message": {"content": "why does it say [Request interrupted by user]?"}
        })).is_none());

        let path = std::env::temp_dir().join(format!("huckit-interrupt-{}.jsonl", uuid::Uuid::new_v4()));
        let stop = |at: &str| {
            line(serde_json::json!({"type": "user", "timestamp": at, "message": {"content": "[Request interrupted by user]"}})) + "\n"
        };
        std::fs::write(&path, stop("2026-12-04T15:00:00.000Z") + &stop("2026-12-04T16:00:00.000Z")).unwrap();
        let mut log = PromptLog::new(path.clone(), S.into());
        log.refresh();
        assert_eq!(log.interrupted_at.as_deref(), Some("2026-12-04T16:00:00.000Z"));
        // Nothing new keeps the last one.
        let mut f = std::fs::OpenOptions::new().append(true).open(&path).unwrap();
        std::io::Write::write_all(&mut f, b"{\"type\":\"user\"}\n").unwrap();
        log.refresh();
        assert_eq!(log.interrupted_at.as_deref(), Some("2026-12-04T16:00:00.000Z"));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn task_ends() {
        let queued = |content: &str| {
            line(serde_json::json!({"type": "queue-operation", "operation": "enqueue", "timestamp": "2026-12-11T05:49:53.695Z", "content": content}))
        };
        let done = queued("<task-notification>\n<task-id>b1</task-id>\n<tool-use-id>toolu_1</tool-use-id>\n<status>completed</status>\n<summary>Done</summary>\n</task-notification>");
        assert_eq!(
            parse_task_end(&done),
            Some(TaskEnd { task_id: Some("b1".into()), url: None, at: "2026-12-11T05:49:53.695Z".into() })
        );
        // A monitor's events name it but don't end it.
        let event = queued("<task-notification>\n<task-id>b2</task-id>\n<summary>Monitor event: \"CI\"</summary>\n<event>passed</event>\n</task-notification>");
        assert_eq!(parse_task_end(&event), None);
        let running = queued("<task-notification><task-id>b3</task-id><status>running</status></task-notification>");
        assert_eq!(parse_task_end(&running), None);

        // A lost artifact watch names the artifact, not the task.
        let lost = queued("<task-notification>\n<task-type>artifact-watch-lifecycle</task-type>\n<summary>Stopped watching Artifact: \"Premier downgrade scenarios\" (connection lost)</summary>\n<event>Watch on https://claude.ai/artifact/7j6nTTaSPW2ZtHJyVBsGWN ended — the live connection kept failing.</event>\n</task-notification>");
        assert_eq!(parse_task_end(&lost).unwrap().url.as_deref(), Some("https://claude.ai/artifact/7j6nTTaSPW2ZtHJyVBsGWN"));
        let other = queued("<task-notification>\n<task-type>artifact-watch-lifecycle</task-type>\n<summary>Another session of this conversation is open while replies are armed on \"X\"</summary>\n<event>See https://claude.ai/artifact/abc</event>\n</task-notification>");
        assert_eq!(parse_task_end(&other), None);

        // Delivered as a user message, too.
        let delivered = line(serde_json::json!({"type": "user", "timestamp": "t", "message": {"content": [{"type": "text", "text": "<task-notification><task-id>a9</task-id><status>failed</status></task-notification>"}]}}));
        assert_eq!(parse_task_end(&delivered).unwrap().task_id.as_deref(), Some("a9"));
    }

    #[test]
    fn first_urls() {
        assert_eq!(
            first_url("live updates for artifact https://claude.ai/artifact/7j6n (auto-armed on publish)").as_deref(),
            Some("https://claude.ai/artifact/7j6n")
        );
        assert_eq!(first_url("Watch on https://x.y/a. Then").as_deref(), Some("https://x.y/a"));
        assert_eq!(first_url("no link"), None);
    }
}
