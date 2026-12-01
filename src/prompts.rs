//! The prompts you gave a Claude session, read from its transcript.
//!
//! Claude Code appends every event to `~/.claude/projects/<folder>/<id>.jsonl`.
//! Your prompts are the entries whose `origin.kind` is `"human"`: `user`
//! entries for prompts typed at the input box, and `queued_command`
//! attachments for messages sent while Claude was mid-turn. Tool results,
//! task notifications and injected context have other origins.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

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
}

impl PromptLog {
    pub fn new(path: PathBuf, session: String) -> PromptLog {
        PromptLog { path, session, offset: 0, prompts: Vec::new() }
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
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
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
        let path = std::env::temp_dir().join(format!("nu-shell-prompts-{}.jsonl", uuid::Uuid::new_v4()));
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

    /// `NU_SHELL_TEST_TRANSCRIPT=<path> cargo test real_transcript -- --nocapture`
    /// prints what the panel would show for a real session.
    #[test]
    fn real_transcript() {
        let Ok(path) = std::env::var("NU_SHELL_TEST_TRANSCRIPT") else { return };
        let path = PathBuf::from(path);
        let session = path.file_stem().unwrap().to_string_lossy().into_owned();
        let mut log = PromptLog::new(path, session);
        log.refresh();
        for (i, p) in log.prompts.iter().enumerate() {
            let when = p.timestamp.as_deref().and_then(format_time).unwrap_or_default();
            let text: String = p.text.chars().take(70).collect();
            println!("{:>2}. [{when}] {text}", i + 1);
        }
    }

    #[test]
    fn time_formatting() {
        let now = iso_now();
        assert_eq!(now.len(), "2026-12-01T19:34:50.318Z".len());
        assert!(now.as_str() > "2026-01-01T00:00:00.000Z");
        assert!(format_time("2020-01-02T03:04:05.000Z").unwrap().contains(':'));
        assert!(format_time("garbage").is_none());
    }
}
