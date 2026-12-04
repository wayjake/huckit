//! Choosing a folder for a new tab. With nothing typed, the list shows recent
//! folders, then your home folder and what's in it. Typing filters by name.
//! A query that starts with `/` or `~`, or has a `/` in it, is a path
//! instead, and lists the folders inside the one it names, the way a shell
//! completes. `Desktop/site` is read from home, and `huckit/src` from a
//! folder called huckit that the list already knows, if home has none.
//!
//! Only folders you've worked in, their siblings, and `~` itself are read on
//! open. Reading anything else (`~/Documents`, `~/Desktop`) waits until you
//! type a path into it, since macOS may ask for permission first.

use std::path::{Path, PathBuf};

/// Most entries listed at once.
const MAX_ENTRIES: usize = 200;

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub path: PathBuf,
    /// One of the recent folders, as opposed to a folder found on disk.
    pub recent: bool,
}

pub struct Picker {
    pub query: String,
    /// What the list shows for `query`.
    pub entries: Vec<Entry>,
    pub selected: usize,
    /// The query `entries` were listed for.
    listed_for: Option<String>,
    recent: Vec<PathBuf>,
    /// Folders found by name: what's in `~`, and next to recent folders.
    pool: Vec<PathBuf>,
    home: PathBuf,
}

impl Picker {
    /// `recent` is most recent first.
    pub fn new(recent: Vec<PathBuf>, home: PathBuf) -> Picker {
        let recent: Vec<PathBuf> = recent.into_iter().filter(|p| p.is_dir() && *p != home).collect();
        let mut parents = vec![home.clone()];
        for dir in &recent {
            if let Some(parent) = dir.parent()
                && parent.starts_with(&home)
                && !parents.iter().any(|p| p == parent)
            {
                parents.push(parent.to_path_buf());
            }
        }
        let mut pool = Vec::new();
        for parent in parents {
            for dir in list_dirs(&parent, false) {
                if !recent.contains(&dir) && !pool.contains(&dir) {
                    pool.push(dir);
                }
            }
        }
        let mut picker = Picker { query: String::new(), entries: Vec::new(), selected: 0, listed_for: None, recent, pool, home };
        picker.refresh();
        picker
    }

    /// Lists entries again if the query changed since last time.
    pub fn refresh(&mut self) {
        if self.listed_for.as_deref() == Some(self.query.as_str()) {
            return;
        }
        self.entries = self.list(&self.query);
        self.entries.truncate(MAX_ENTRIES);
        self.selected = 0;
        self.listed_for = Some(self.query.clone());
    }

    pub fn select(&mut self, delta: isize) {
        if !self.entries.is_empty() {
            self.selected = (self.selected as isize + delta).clamp(0, self.entries.len() as isize - 1) as usize;
        }
    }

    /// Tab: put the selected folder in the query as a path, ready to list
    /// what's inside it. Returns false if there was nothing to complete.
    pub fn complete(&mut self) -> bool {
        let Some(entry) = self.entries.get(self.selected) else { return false };
        let mut path = self.display(&entry.path);
        if !path.ends_with('/') {
            path.push('/');
        }
        if path == self.query {
            return false;
        }
        self.query = path;
        self.refresh();
        true
    }

    /// The folder Enter opens: the selected entry, or else the folder the
    /// query names, if there is one.
    pub fn chosen(&self) -> Option<PathBuf> {
        if let Some(entry) = self.entries.get(self.selected) {
            return Some(entry.path.clone());
        }
        self.as_path(&self.query).filter(|p| p.is_dir())
    }

    /// The first entry that isn't a recent folder, for the "~/" heading.
    pub fn first_found(&self) -> Option<usize> {
        self.entries.iter().position(|e| !e.recent)
    }

    /// `~/Work/x` for a folder under home, the full path otherwise.
    pub fn display(&self, path: &Path) -> String {
        match path.strip_prefix(&self.home) {
            Ok(rest) if rest.as_os_str().is_empty() => "~".into(),
            Ok(rest) => format!("~/{}", rest.display()),
            Err(_) => path.display().to_string(),
        }
    }

    /// A query typed as a path, with `~` expanded and no trailing `/`.
    fn as_path(&self, query: &str) -> Option<PathBuf> {
        let path = if query == "~" {
            self.home.clone()
        } else if let Some(rest) = query.strip_prefix("~/") {
            self.home.join(rest)
        } else if query.starts_with('/') {
            PathBuf::from(query)
        } else if let Some((first, rest)) = query.split_once('/') {
            // `Desktop/site`: from home, or else from a known folder named
            // `first` (`huckit/src`).
            let known = || {
                self.recent.iter().chain(&self.pool).find(|p| {
                    p.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(first))
                })
            };
            let base = match self.home.join(first) {
                dir if dir.is_dir() => dir,
                dir => known().cloned().unwrap_or(dir),
            };
            base.join(rest)
        } else {
            return None;
        };
        Some(true_case(&path.components().collect::<PathBuf>()))
    }

    fn list(&self, query: &str) -> Vec<Entry> {
        let query = query.trim();
        let found = |path: PathBuf| Entry { path, recent: false };
        if query.is_empty() {
            let mut entries: Vec<Entry> = self.recent.iter().map(|p| Entry { path: p.clone(), recent: true }).collect();
            entries.push(found(self.home.clone()));
            entries.extend(list_dirs(&self.home, false).into_iter().filter(|p| !self.recent.contains(p)).map(found));
            return entries;
        }

        if let Some(path) = self.as_path(query) {
            // "~/Work/" lists ~/Work; "~/Work/nu" lists what in ~/Work starts with "nu".
            let (dir, partial) = if query.ends_with('/') || query == "~" {
                (path, String::new())
            } else {
                let partial = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                (path.parent().map(Path::to_path_buf).unwrap_or(path), partial)
            };
            let partial = partial.to_lowercase();
            let mut entries: Vec<(u8, PathBuf)> = list_dirs(&dir, partial.starts_with('.'))
                .into_iter()
                .filter_map(|p| {
                    let name = p.file_name()?.to_string_lossy().to_lowercase();
                    let rank = if name.starts_with(&partial) { 0 } else if name.contains(&partial) { 1 } else { return None };
                    Some((rank, p))
                })
                .collect();
            entries.sort_by_key(|(rank, _)| *rank);
            // "~/Work/" offers ~/Work itself first, so Tab then Enter opens
            // the folder just completed rather than the first one inside it.
            let this = (partial.is_empty() && dir.is_dir()).then(|| found(dir));
            return this.into_iter().chain(entries.into_iter().map(|(_, p)| found(p))).collect();
        }

        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        let candidates = self
            .recent
            .iter()
            .map(|p| (p, true))
            .chain(std::iter::once((&self.home, false)))
            .chain(self.pool.iter().map(|p| (p, false)));
        let mut scored: Vec<(i32, usize, Entry)> = candidates
            .enumerate()
            .filter_map(|(order, (path, recent))| {
                let shown = self.display(path).to_lowercase();
                let name = path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_else(|| shown.clone());
                let score = words.iter().map(|w| score(w, &name, &shown)).sum::<Option<i32>>()?;
                // Recent folders win ties, in the order they were used.
                Some((score + if recent { 5 } else { 0 }, order, Entry { path: path.clone(), recent }))
            })
            .collect();
        scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        scored.into_iter().map(|(_, _, e)| e).collect()
    }
}

/// How well one typed word matches a folder: by its name first, then
/// anywhere in its path, then as letters in order ("hkt" for huckit).
fn score(word: &str, name: &str, path: &str) -> Option<i32> {
    if name == word {
        Some(100)
    } else if name.starts_with(word) {
        Some(80)
    } else if name.contains(word) {
        Some(60)
    } else if path.contains(word) {
        Some(40)
    } else if is_subsequence(word, name) {
        Some(20)
    } else if is_subsequence(word, path) {
        Some(10)
    } else {
        None
    }
}

fn is_subsequence(needle: &str, hay: &str) -> bool {
    let mut hay = hay.chars();
    needle.chars().all(|c| hay.any(|h| h == c))
}

/// The folders directly inside `dir`, sorted by name. Hidden ones only when
/// asked for.
fn list_dirs(dir: &Path, hidden: bool) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut dirs: Vec<PathBuf> = entries
        .flatten()
        .filter(|e| hidden || !e.file_name().to_string_lossy().starts_with('.'))
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    dirs.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
    dirs
}

/// `path` with each folder spelled the way it is on disk, so `~/desktop`
/// shows as `~/Desktop` (the Mac's disk ignores case, so both open). Parts
/// that don't exist, or a folder that can't be read, are left as typed.
fn true_case(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        let typed = part.as_os_str();
        let on_disk = match part {
            std::path::Component::Normal(_) if !out.join(typed).exists() || out.as_os_str().is_empty() => None,
            std::path::Component::Normal(_) => std::fs::read_dir(&out).ok().and_then(|entries| {
                let typed = typed.to_string_lossy();
                let names: Vec<_> = entries.flatten().map(|e| e.file_name()).collect();
                if names.iter().any(|n| *n == *typed) {
                    return None;
                }
                names.into_iter().find(|n| n.to_string_lossy().eq_ignore_ascii_case(&typed))
            }),
            _ => None,
        };
        out.push(on_disk.as_deref().unwrap_or(typed));
    }
    out
}

/// Puts `dir` at the front of a most-recent-first list, keeping `max`.
pub fn remember(recent: &mut Vec<PathBuf>, dir: &Path, max: usize) {
    recent.retain(|p| p != dir);
    recent.insert(0, dir.to_path_buf());
    recent.truncate(max);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fake home: ~/Work/{alpha,beta-shell,gamma}, ~/Notes, ~/.hidden.
    fn home() -> PathBuf {
        let home = std::env::temp_dir().join(format!("picker-home-{}", uuid::Uuid::new_v4()));
        for dir in ["Work/alpha", "Work/beta-shell", "Work/gamma", "Notes", ".hidden"] {
            std::fs::create_dir_all(home.join(dir)).unwrap();
        }
        home
    }

    fn shown(p: &Picker) -> Vec<String> {
        p.entries.iter().map(|e| p.display(&e.path)).collect()
    }

    #[test]
    fn empty_query_lists_recent_then_home() {
        let home = home();
        let p = Picker::new(vec![home.join("Work/gamma"), home.join("gone")], home.clone());
        assert_eq!(shown(&p), ["~/Work/gamma", "~", "~/Notes", "~/Work"]);
        assert_eq!(p.first_found(), Some(1));
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn names_match_siblings_of_recent_folders() {
        let home = home();
        let mut p = Picker::new(vec![home.join("Work/gamma")], home.clone());
        p.query = "shell".into();
        p.refresh();
        assert_eq!(shown(&p), ["~/Work/beta-shell"]);
        // A name starting with it beats a recent folder only containing it.
        p.query = "a".into();
        p.refresh();
        assert_eq!(&shown(&p)[..2], ["~/Work/alpha", "~/Work/gamma"]);
        // Letters in order still match.
        p.query = "bsh".into();
        p.refresh();
        assert_eq!(shown(&p), ["~/Work/beta-shell"]);
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn paths_list_and_complete() {
        let home = home();
        let mut p = Picker::new(Vec::new(), home.clone());
        p.query = "~/Wo".into();
        p.refresh();
        assert!(p.complete());
        assert_eq!(p.query, "~/Work/");
        // The folder just completed comes first, then what's inside it.
        assert_eq!(shown(&p), ["~/Work", "~/Work/alpha", "~/Work/beta-shell", "~/Work/gamma"]);
        assert_eq!(p.chosen(), Some(home.join("Work")));
        // Tab on it again has nothing more to add; down and Tab goes inside.
        assert!(!p.complete());
        p.select(3);
        assert!(p.complete());
        assert_eq!(p.query, "~/Work/gamma/");
        assert_eq!(shown(&p), ["~/Work/gamma"]);
        assert_eq!(p.chosen(), Some(home.join("Work/gamma")));
        assert!(!p.chosen().unwrap().to_string_lossy().ends_with('/'));
        p.query = "~/Work/nope".into();
        p.refresh();
        assert!(p.entries.is_empty());
        assert_eq!(p.chosen(), None);
        p.query = "~/.h".into();
        p.refresh();
        assert_eq!(shown(&p), ["~/.hidden"]);
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn paths_without_tilde_start_at_home() {
        let home = home();
        std::fs::create_dir_all(home.join("Work/gamma/src")).unwrap();
        let mut p = Picker::new(vec![home.join("Work/gamma")], home.clone());
        // No Tab needed: a path typed in full resolves.
        p.query = "Work/alpha".into();
        p.refresh();
        assert_eq!(shown(&p), ["~/Work/alpha"]);
        assert_eq!(p.chosen(), Some(home.join("Work/alpha")));
        // Shown the way it's spelled on disk.
        p.query = "work/".into();
        p.refresh();
        assert_eq!(shown(&p)[0], "~/Work");
        // A folder home doesn't have, but the list knows by name.
        p.query = "gamma/s".into();
        p.refresh();
        assert_eq!(shown(&p), ["~/Work/gamma/src"]);
        p.query = "Work/nope/deeper".into();
        p.refresh();
        assert!(p.entries.is_empty());
        assert_eq!(p.chosen(), None);
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn remember_moves_to_front() {
        let mut recent = vec![PathBuf::from("/a"), PathBuf::from("/b"), PathBuf::from("/c")];
        remember(&mut recent, Path::new("/c"), 3);
        remember(&mut recent, Path::new("/d"), 3);
        assert_eq!(recent, [PathBuf::from("/d"), PathBuf::from("/c"), PathBuf::from("/a")]);
    }
}
