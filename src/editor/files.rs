//! Reading folders: the full-screen listing and the file tree beside an open
//! file.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::changes::Changes;

#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub size: u64,
    pub modified: Option<SystemTime>,
}

/// Names never worth showing.
const ALWAYS_HIDDEN: &[&str] = &[".DS_Store"];

/// A folder's entries: folders first, then files, each by name ignoring case.
pub fn read_dir(dir: &Path, show_hidden: bool) -> Vec<Entry> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut entries: Vec<Entry> = rd
        .filter_map(Result::ok)
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            if ALWAYS_HIDDEN.contains(&name.as_str()) || (!show_hidden && name.starts_with('.')) {
                return None;
            }
            let path = e.path();
            // Follow symlinks, so a link to a folder opens like one.
            let meta = std::fs::metadata(&path).or_else(|_| e.metadata()).ok();
            Some(Entry {
                is_dir: meta.as_ref().is_some_and(|m| m.is_dir()),
                size: meta.as_ref().map(|m| m.len()).unwrap_or(0),
                modified: meta.and_then(|m| m.modified().ok()),
                name,
                path,
            })
        })
        .collect();
    entries.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    entries
}

pub fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "K", "M", "G", "T"];
    let mut v = bytes as f64;
    let mut u = 0;
    while v >= 1024.0 && u < UNITS.len() - 1 {
        v /= 1024.0;
        u += 1;
    }
    if u == 0 { format!("{bytes} B") } else if v < 10.0 { format!("{v:.1}{}", UNITS[u]) } else { format!("{v:.0}{}", UNITS[u]) }
}

/// "3m ago", "2d ago", for a modification time.
pub fn age(t: Option<SystemTime>) -> String {
    let Some(secs) = t.and_then(|t| SystemTime::now().duration_since(t).ok()).map(|d| d.as_secs()) else {
        return String::new();
    };
    match secs {
        0..60 => "just now".into(),
        60..3600 => format!("{}m ago", secs / 60),
        3600..86400 => format!("{}h ago", secs / 3600),
        86400..2_592_000 => format!("{}d ago", secs / 86400),
        2_592_000..31_536_000 => format!("{}mo ago", secs / 2_592_000),
        _ => format!("{}y ago", secs / 31_536_000),
    }
}

/// The full-screen listing of one folder.
pub struct Listing {
    pub dir: PathBuf,
    pub entries: Vec<Entry>,
    /// Index into `rows()`, which starts with ".." outside the filesystem root.
    pub selected: usize,
    pub scroll: usize,
}

impl Listing {
    pub fn new(dir: PathBuf, show_hidden: bool) -> Listing {
        let entries = read_dir(&dir, show_hidden);
        Listing { dir, entries, selected: 0, scroll: 0 }
    }

    pub fn has_parent(&self) -> bool {
        self.dir.parent().is_some()
    }

    pub fn len(&self) -> usize {
        self.entries.len() + self.has_parent() as usize
    }

    /// The entry on row `i`, or None for "..".
    pub fn entry(&self, i: usize) -> Option<&Entry> {
        let off = self.has_parent() as usize;
        if i < off { None } else { self.entries.get(i - off) }
    }

    /// Read the folder again, keeping the selection on the same name.
    pub fn refresh(&mut self, show_hidden: bool) {
        let keep = self.entry(self.selected).map(|e| e.name.clone());
        self.entries = read_dir(&self.dir, show_hidden);
        if let Some(name) = keep
            && let Some(i) = self.entries.iter().position(|e| e.name == name)
        {
            self.selected = i + self.has_parent() as usize;
        }
        self.selected = self.selected.min(self.len().saturating_sub(1));
    }

    pub fn select_name(&mut self, name: &str) {
        if let Some(i) = self.entries.iter().position(|e| e.name == name) {
            self.selected = i + self.has_parent() as usize;
        }
    }
}

#[derive(Clone, Debug)]
pub struct TreeRow {
    pub path: PathBuf,
    pub name: String,
    pub depth: usize,
    pub is_dir: bool,
    pub expanded: bool,
}

/// The collapsible file tree beside an open file, rooted where the editor
/// started.
pub struct Tree {
    pub root: PathBuf,
    pub expanded: HashSet<PathBuf>,
    /// Folders closed by hand while showing only changes, where every
    /// folder starts open.
    pub collapsed: HashSet<PathBuf>,
    /// Showing only changed files, as of the last rebuild.
    pub only_changes: bool,
    pub rows: Vec<TreeRow>,
    pub scroll: usize,
}

impl Tree {
    pub fn new(root: PathBuf) -> Tree {
        Tree { root, expanded: HashSet::new(), collapsed: HashSet::new(), only_changes: false, rows: Vec::new(), scroll: 0 }
    }

    /// Read the tree again. With `changes`, list only the changed files
    /// still on disk and the folders holding them, hidden or not.
    pub fn rebuild(&mut self, show_hidden: bool, changes: Option<&Changes>) {
        self.only_changes = changes.is_some();
        let mut rows = Vec::new();
        self.walk(&self.root.clone(), 0, show_hidden, changes, &mut rows);
        self.rows = rows;
    }

    fn walk(&self, dir: &Path, depth: usize, show_hidden: bool, changes: Option<&Changes>, rows: &mut Vec<TreeRow>) {
        for e in read_dir(dir, show_hidden || changes.is_some()) {
            let expanded = match changes {
                Some(c) if e.is_dir => {
                    if !c.dirs.contains(&e.path) {
                        continue;
                    }
                    !self.collapsed.contains(&e.path)
                }
                Some(c) => {
                    if c.status(&e.path).is_none() {
                        continue;
                    }
                    false
                }
                None => e.is_dir && self.expanded.contains(&e.path),
            };
            rows.push(TreeRow { path: e.path.clone(), name: e.name, depth, is_dir: e.is_dir, expanded });
            if expanded {
                self.walk(&e.path, depth + 1, show_hidden, changes, rows);
            }
        }
    }

    /// Open every folder between the root and `path`.
    pub fn reveal(&mut self, path: &Path) {
        if let Ok(rel) = path.strip_prefix(&self.root) {
            let mut at = self.root.clone();
            for part in rel.parent().into_iter().flat_map(|p| p.components()) {
                at.push(part);
                self.collapsed.remove(&at);
                self.expanded.insert(at.clone());
            }
        }
    }

    pub fn toggle(&mut self, path: &Path) {
        let set = if self.only_changes { &mut self.collapsed } else { &mut self.expanded };
        if !set.remove(path) {
            set.insert(path.to_path_buf());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::changes::Status;
    use super::*;

    #[test]
    fn listing_and_tree() {
        let base = std::env::temp_dir().join(format!("edit-files-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(base.join("src/inner")).unwrap();
        std::fs::write(base.join("b.txt"), "x").unwrap();
        std::fs::write(base.join("A.md"), "x").unwrap();
        std::fs::write(base.join(".hidden"), "x").unwrap();
        std::fs::write(base.join("src/inner/deep.rs"), "x").unwrap();

        let names: Vec<_> = read_dir(&base, false).into_iter().map(|e| e.name).collect();
        assert_eq!(names, ["src", "A.md", "b.txt"]);
        assert_eq!(read_dir(&base, true).len(), 4);

        let mut tree = Tree::new(base.clone());
        tree.rebuild(false, None);
        assert_eq!(tree.rows.len(), 3);
        tree.reveal(&base.join("src/inner/deep.rs"));
        tree.rebuild(false, None);
        let names: Vec<_> = tree.rows.iter().map(|r| (r.name.as_str(), r.depth)).collect();
        assert_eq!(names, [("src", 0), ("inner", 1), ("deep.rs", 2), ("A.md", 0), ("b.txt", 0)]);

        // Only changes: every folder holding one open, hidden files too,
        // and closing a folder there leaves the full tree alone.
        let mut changes = Changes {
            top: base.clone(),
            base: crate::worktree::Base { name: "main".into(), commit: "x".into() },
            files: Default::default(),
            dirs: Default::default(),
        };
        changes.files.insert(base.join("src/inner/deep.rs"), Status::Modified);
        changes.files.insert(base.join(".hidden"), Status::Added);
        changes.files.insert(base.join("gone.txt"), Status::Deleted);
        changes.dirs.extend([base.join("src"), base.join("src/inner")]);
        let mut tree = Tree::new(base.clone());
        tree.rebuild(false, Some(&changes));
        let names: Vec<_> = tree.rows.iter().map(|r| (r.name.as_str(), r.depth)).collect();
        assert_eq!(names, [("src", 0), ("inner", 1), ("deep.rs", 2), (".hidden", 0)]);
        tree.toggle(&base.join("src"));
        tree.rebuild(false, Some(&changes));
        assert_eq!(tree.rows.len(), 2);
        assert!(tree.expanded.is_empty());
        tree.reveal(&base.join("src/inner/deep.rs"));
        tree.rebuild(false, Some(&changes));
        assert_eq!(tree.rows.len(), 4);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn sizes() {
        assert_eq!(human_size(512), "512 B");
        assert_eq!(human_size(1536), "1.5K");
        assert_eq!(human_size(20 * 1024 * 1024), "20M");
    }
}
