//! An open file: its buffer, how to write it back exactly as it was read, and
//! whether something else (Claude, usually) changed it on disk.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::buffer::Buffer;
use super::highlight::{self, Lang, State};

/// Bigger files are refused rather than loaded into memory line by line.
const MAX_SIZE: u64 = 32 * 1024 * 1024;

pub struct Doc {
    pub path: PathBuf,
    pub buffer: Buffer,
    pub lang: &'static Lang,
    /// Written between lines on save.
    pub eol: &'static str,
    pub final_newline: bool,
    /// Why the file can't be edited, if it can't.
    pub read_only: Option<String>,
    /// Size and time of the file as last read or written.
    disk: Option<(u64, SystemTime)>,
    /// The file changed on disk while there were unsaved edits.
    pub changed_on_disk: bool,
    pub scroll_y: usize,
    pub scroll_x: usize,
    /// Highlighter state at the start of each line, valid up to its length.
    states: Vec<State>,
}

fn disk_stamp(path: &Path) -> Option<(u64, SystemTime)> {
    let m = std::fs::metadata(path).ok()?;
    Some((m.len(), m.modified().ok()?))
}

/// The text to show for a file's bytes, and whether it can be edited.
fn decode(bytes: &[u8]) -> (String, Option<String>) {
    if bytes[..bytes.len().min(8000)].contains(&0) {
        return (String::new(), Some("Binary file. Not shown.".into()));
    }
    match String::from_utf8(bytes.to_vec()) {
        Ok(s) => (s, None),
        Err(_) => (
            String::from_utf8_lossy(bytes).into_owned(),
            Some("Not UTF-8. Shown read-only, so saving can't change its bytes.".into()),
        ),
    }
}

impl Doc {
    pub fn open(path: &Path) -> Result<Doc, String> {
        let (text, read_only) = match std::fs::metadata(path) {
            Ok(m) if m.is_dir() => return Err(format!("{} is a folder", path.display())),
            Ok(m) if m.len() > MAX_SIZE => {
                (String::new(), Some(format!("Too large to open ({}).", super::files::human_size(m.len()))))
            }
            Ok(_) => {
                let bytes = std::fs::read(path).map_err(|e| format!("Couldn't read {}: {e}", path.display()))?;
                decode(&bytes)
            }
            // A new file, created on save.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (String::new(), None),
            Err(e) => return Err(format!("Couldn't open {}: {e}", path.display())),
        };
        Ok(Doc::from_text(path, &text, read_only))
    }

    fn from_text(path: &Path, text: &str, read_only: Option<String>) -> Doc {
        // CRLF only when every line ends that way. Mixed files keep their
        // stray \r characters in the text, so they're written back unchanged.
        let crlf = text.contains("\r\n") && text.matches('\n').count() == text.matches("\r\n").count();
        let (eol, body) = if crlf { ("\r\n", text.replace("\r\n", "\n")) } else { ("\n", text.to_string()) };
        let final_newline = body.ends_with('\n');
        let body = if final_newline { &body[..body.len() - 1] } else { &body[..] };
        Doc {
            path: path.to_path_buf(),
            buffer: Buffer::new(body),
            lang: highlight::for_path(path),
            eol,
            final_newline,
            read_only,
            disk: disk_stamp(path),
            changed_on_disk: false,
            scroll_y: 0,
            scroll_x: 0,
            states: Vec::new(),
        }
    }

    pub fn name(&self) -> String {
        self.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
    }

    pub fn contents(&self) -> String {
        let mut out = self.buffer.lines.join(self.eol);
        if self.final_newline {
            out.push_str(self.eol);
        }
        out
    }

    pub fn save(&mut self) -> Result<(), String> {
        if let Some(why) = &self.read_only {
            return Err(why.clone());
        }
        // Write in place, so the file keeps its permissions and links.
        std::fs::write(&self.path, self.contents()).map_err(|e| format!("Couldn't save: {e}"))?;
        self.buffer.mark_saved();
        self.disk = disk_stamp(&self.path);
        self.changed_on_disk = false;
        Ok(())
    }

    /// Read the file again, keeping the cursor and scroll where they were.
    pub fn reload(&mut self) -> Result<(), String> {
        let mut fresh = Doc::open(&self.path)?;
        let cursor = fresh.buffer.clamp(self.buffer.cursor);
        fresh.buffer.cursor = cursor;
        fresh.scroll_y = self.scroll_y.min(fresh.buffer.lines.len().saturating_sub(1));
        fresh.scroll_x = self.scroll_x;
        *self = fresh;
        Ok(())
    }

    /// Notice changes on disk. A file with no unsaved edits is reloaded;
    /// otherwise it's flagged. Returns true when it reloaded.
    pub fn check_disk(&mut self) -> bool {
        let now = disk_stamp(&self.path);
        if now.is_none() || now == self.disk {
            return false;
        }
        if self.buffer.dirty() {
            self.changed_on_disk = true;
            self.disk = now;
            return false;
        }
        self.reload().is_ok()
    }

    /// Highlighter state at the start of `line`, filling the cache as needed.
    pub fn state_at(&mut self, line: usize) -> State {
        let from = self.buffer.changed_from;
        if from < self.states.len() {
            self.states.truncate(from + 1);
        }
        self.buffer.changed_from = usize::MAX;
        if self.states.is_empty() {
            self.states.push(State::Normal);
        }
        while self.states.len() <= line && self.states.len() <= self.buffer.lines.len() {
            let i = self.states.len() - 1;
            let (_, next) = highlight::line(self.lang, &self.buffer.lines[i], self.states[i]);
            self.states.push(next);
        }
        self.states.get(line).copied().unwrap_or_default()
    }

    // ---- recovery --------------------------------------------------------

    /// Where unsaved edits go if the tab is closed under us.
    fn recovery_file(path: &Path) -> PathBuf {
        let name: String = path.to_string_lossy().chars().map(|c| if c == '/' { '%' } else { c }).collect();
        crate::state::data_dir().join("recovery").join(name)
    }

    /// The text to keep if the tab closes now: unsaved edits, if any.
    pub fn unsaved(&self) -> Option<String> {
        (self.buffer.dirty() && self.read_only.is_none()).then(|| self.contents())
    }

    pub fn write_recovery(path: &Path, text: &str) {
        let file = Self::recovery_file(path);
        if let Some(dir) = file.parent()
            && std::fs::create_dir_all(dir).is_ok()
        {
            let _ = std::fs::write(file, text);
        }
    }

    /// Load edits a closed tab left behind for this file, if any. They're
    /// unsaved until the user saves.
    pub fn take_recovery(&mut self) -> bool {
        let file = Self::recovery_file(&self.path);
        let Ok(text) = std::fs::read_to_string(&file) else { return false };
        let _ = std::fs::remove_file(&file);
        if text == self.contents() {
            return false;
        }
        let mut restored = Doc::from_text(&self.path, &text, None);
        restored.buffer.mark_unsaved();
        restored.disk = self.disk;
        *self = restored;
        true
    }

    /// Files under `root` with recovered edits, newest first.
    pub fn recoveries_under(root: &Path) -> Vec<PathBuf> {
        let dir = crate::state::data_dir().join("recovery");
        let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
        let mut found: Vec<(SystemTime, PathBuf)> = rd
            .filter_map(Result::ok)
            .filter_map(|e| {
                let path = PathBuf::from(e.file_name().to_string_lossy().replace('%', "/"));
                let t = e.metadata().ok()?.modified().ok()?;
                path.starts_with(root).then_some((t, path))
            })
            .collect();
        found.sort_by(|a, b| b.0.cmp(&a.0));
        found.into_iter().map(|(_, p)| p).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roundtrip(text: &str) {
        let doc = Doc::from_text(Path::new("x.txt"), text, None);
        assert_eq!(doc.contents(), text, "{text:?}");
    }

    #[test]
    fn line_endings_survive() {
        roundtrip("a\nb\n");
        roundtrip("a\nb");
        roundtrip("a\r\nb\r\n");
        roundtrip("a\r\nb\nc");
        roundtrip("");
        roundtrip("\n");
        let doc = Doc::from_text(Path::new("x.txt"), "a\r\nb\r\n", None);
        assert_eq!(doc.buffer.lines, ["a", "b"]);
    }

    #[test]
    fn binary_and_latin1() {
        assert!(decode(b"ab\0cd").1.is_some());
        let (text, ro) = decode(b"caf\xe9");
        assert!(ro.is_some());
        assert!(text.starts_with("caf"));
    }
}
