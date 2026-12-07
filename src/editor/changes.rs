//! What changed in this checkout since the branch it came from, for
//! `huckit edit --diff`: which files, and which lines of the open one.
//!
//! git runs on a thread of its own, every few seconds and on request, since
//! Claude may be changing files underneath us and a big repo makes git slow.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

use crate::worktree::{self, Base};

const EVERY: Duration = Duration::from_secs(3);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// New, or untracked.
    Added,
    Modified,
    Deleted,
}

impl Status {
    pub fn letter(self) -> &'static str {
        match self {
            Status::Added => "A",
            Status::Modified => "M",
            Status::Deleted => "D",
        }
    }
}

/// One look at the checkout.
#[derive(Clone, Debug, PartialEq)]
pub struct Changes {
    /// The repo's top folder, which git's paths are relative to.
    pub top: PathBuf,
    pub base: Base,
    /// Changed files, by full path.
    pub files: BTreeMap<PathBuf, Status>,
    /// Every folder holding a changed file that's still there.
    pub dirs: HashSet<PathBuf>,
}

impl Changes {
    pub fn status(&self, path: &Path) -> Option<Status> {
        self.files.get(path).copied()
    }

    pub fn deleted(&self) -> usize {
        self.files.values().filter(|s| **s == Status::Deleted).count()
    }

    /// The changed files still on disk, in the file tree's order.
    pub fn present(&self) -> Vec<&PathBuf> {
        let mut out: Vec<&PathBuf> = self.files.iter().filter(|(_, s)| **s != Status::Deleted).map(|(p, _)| p).collect();
        out.sort_by(|a, b| tree_order(a, b));
        out
    }
}

/// The order the file tree lists paths in: in each folder, folders first,
/// then by name ignoring case.
pub fn tree_order(a: &Path, b: &Path) -> std::cmp::Ordering {
    let (mut x, mut y) = (a.components().peekable(), b.components().peekable());
    loop {
        match (x.next(), y.next()) {
            (Some(p), Some(q)) if p == q => continue,
            (Some(p), Some(q)) => {
                // A part with more after it is a folder.
                let (p_dir, q_dir) = (x.peek().is_some(), y.peek().is_some());
                let name = |c: std::path::Component| c.as_os_str().to_string_lossy().to_lowercase();
                return q_dir.cmp(&p_dir).then_with(|| name(p).cmp(&name(q)));
            }
            (p, q) => return p.is_some().cmp(&q.is_some()),
        }
    }
}

/// What the watcher thread says.
#[derive(Clone, Debug, PartialEq)]
pub enum Update {
    Changes(Changes),
    /// Not a git checkout, or no base could be found.
    Failed(String),
}

/// The thread that keeps looking. Dropping it ends the thread.
pub struct Watcher {
    pub rx: Receiver<Update>,
    poke: Sender<()>,
}

impl Watcher {
    pub fn start(root: PathBuf, named: Option<String>) -> Watcher {
        let (tx, rx) = mpsc::channel();
        let (poke, wake) = mpsc::channel::<()>();
        std::thread::spawn(move || {
            let Some(top) = git_out(&root, &["rev-parse", "--show-toplevel"]).map(PathBuf::from) else {
                let _ = tx.send(Update::Failed("Not a git repo, so there are no changes to show".into()));
                return;
            };
            let top = top.canonicalize().unwrap_or(top);
            let mut last: Option<Update> = None;
            let mut poked = false;
            // Which branch is worked out once. Where it meets HEAD can move.
            let mut base_rev: Option<(String, String)> = None;
            loop {
                if base_rev.is_none() {
                    base_rev = match &named {
                        Some(n) => Some((n.clone(), n.clone())),
                        None => worktree::guess_base(&top),
                    };
                }
                let base = base_rev.as_ref().and_then(|(rev, name)| worktree::base_at(&top, rev, name.clone()));
                let update = match base {
                    Some(base) => Update::Changes(scan(&top, base)),
                    None => Update::Failed(match &named {
                        Some(n) => format!("No branch {n} to compare with"),
                        None => "Couldn't tell which branch this came from".into(),
                    }),
                };
                // Only news is sent, but a poke always gets an answer.
                if poked || last.as_ref() != Some(&update) {
                    if tx.send(update.clone()).is_err() {
                        return;
                    }
                    last = Some(update);
                }
                poked = match wake.recv_timeout(EVERY) {
                    Ok(()) => {
                        while wake.try_recv().is_ok() {}
                        true
                    }
                    Err(RecvTimeoutError::Timeout) => false,
                    Err(RecvTimeoutError::Disconnected) => return,
                };
            }
        });
        Watcher { rx, poke }
    }

    /// Look again now, after a save.
    pub fn poke(&self) {
        let _ = self.poke.send(());
    }
}

/// The files that differ from `base.commit`: committed, staged, unstaged or
/// untracked.
pub fn scan(top: &Path, base: Base) -> Changes {
    let mut files = BTreeMap::new();
    let diff = git_out_raw(top, &["diff", "--name-status", "-z", "--no-renames", "--no-ext-diff", &base.commit, "--"]);
    let mut parts = diff.split('\0').filter(|p| !p.is_empty());
    while let (Some(code), Some(path)) = (parts.next(), parts.next()) {
        let status = match code.chars().next() {
            Some('A') => Status::Added,
            Some('D') => Status::Deleted,
            _ => Status::Modified,
        };
        files.insert(top.join(path), status);
    }
    let untracked = git_out_raw(top, &["ls-files", "--others", "--exclude-standard", "-z"]);
    for path in untracked.split('\0').filter(|p| !p.is_empty()) {
        files.insert(top.join(path), Status::Added);
    }
    let mut dirs = HashSet::new();
    for (path, status) in &files {
        if *status == Status::Deleted {
            continue;
        }
        let mut at = path.parent();
        while let Some(dir) = at.filter(|d| d.starts_with(top) && *d != top) {
            if !dirs.insert(dir.to_path_buf()) {
                break;
            }
            at = dir.parent();
        }
    }
    Changes { top: top.to_path_buf(), base, files, dirs }
}

/// A run of changed lines in the open file. Lines count from 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hunk {
    /// The first line now there. For a pure removal, the line after it.
    pub start: usize,
    /// Lines now there (added, or changed when `removed` isn't 0).
    pub added: usize,
    /// Lines taken out.
    pub removed: usize,
}

/// How a line of the open file differs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Added,
    Modified,
    /// Lines were removed just above this one.
    RemovedAbove,
    /// Lines were removed just below this one.
    RemovedBelow,
}

/// The mark for line `i`, given the file's hunks and line count.
pub fn mark(hunks: &[Hunk], i: usize, lines: usize) -> Option<Mark> {
    for h in hunks {
        if h.added > 0 && i >= h.start && i < h.start + h.added {
            return Some(if h.removed == 0 { Mark::Added } else { Mark::Modified });
        }
        if h.added == 0 {
            // Show a removal on the line below it, or above it at the end.
            if h.start < lines && i == h.start {
                return Some(Mark::RemovedAbove);
            }
            if h.start >= lines && i + 1 == lines {
                return Some(Mark::RemovedBelow);
            }
        }
    }
    None
}

/// The changed lines of `path` against `base`. A file git doesn't track is
/// all new.
pub fn hunks(top: &Path, commit: &str, path: &Path, status: Option<Status>, lines: usize) -> Vec<Hunk> {
    match status {
        None | Some(Status::Deleted) => Vec::new(),
        Some(Status::Added) => vec![Hunk { start: 0, added: lines, removed: 0 }],
        Some(Status::Modified) => {
            let Ok(rel) = path.strip_prefix(top) else { return Vec::new() };
            let rel = rel.to_string_lossy();
            let out = git_out_raw(top, &["diff", "-U0", "--no-color", "--no-ext-diff", commit, "--", &rel]);
            parse_hunks(&out)
        }
    }
}

/// The `@@ -a,b +c,d @@` lines of a `git diff -U0`.
pub fn parse_hunks(diff: &str) -> Vec<Hunk> {
    diff.lines()
        .filter_map(|l| l.strip_prefix("@@ -"))
        .filter_map(|l| {
            let (old, rest) = l.split_once(" +")?;
            let new = rest.split(' ').next()?;
            let range = |s: &str| -> Option<(usize, usize)> {
                match s.split_once(',') {
                    Some((a, n)) => Some((a.parse().ok()?, n.parse().ok()?)),
                    None => Some((s.parse().ok()?, 1)),
                }
            };
            let (_, removed) = range(old)?;
            let (c, added) = range(new)?;
            // git counts from 1. With nothing added, c is the line before
            // the removal (0 at the top), so the next line is index c.
            let start = if added == 0 { c } else { c.saturating_sub(1) };
            Some(Hunk { start, added, removed })
        })
        .collect()
}

/// git, kept from taking locks it can do without: Claude's own git commands
/// run in the same checkout, and a refresh of the index would hold its lock.
fn git(dir: &Path) -> Command {
    let mut cmd = Command::new("git");
    cmd.env("GIT_OPTIONAL_LOCKS", "0").arg("-C").arg(dir);
    cmd
}

fn git_out(dir: &Path, args: &[&str]) -> Option<String> {
    let out = git(dir).args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Untrimmed, and empty on failure.
fn git_out_raw(dir: &Path, args: &[&str]) -> String {
    match git(dir).args(args).output() {
        Ok(out) if out.status.success() => String::from_utf8_lossy(&out.stdout).into_owned(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hunks() {
        let diff = "diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -3 +3 @@ fn x\n-a\n+b\n@@ -10,0 +11,2 @@\n+c\n+d\n@@ -20,3 +22,0 @@\n-e\n@@ -0,0 +1 @@\n";
        assert_eq!(
            parse_hunks(diff),
            [
                Hunk { start: 2, added: 1, removed: 1 },
                Hunk { start: 10, added: 2, removed: 0 },
                Hunk { start: 22, added: 0, removed: 3 },
                Hunk { start: 0, added: 1, removed: 0 },
            ]
        );
    }

    #[test]
    fn lists_like_the_tree() {
        let mut c = Changes {
            top: "/r".into(),
            base: Base { name: "main".into(), commit: "x".into() },
            files: BTreeMap::new(),
            dirs: HashSet::new(),
        };
        for p in ["/r/README.md", "/r/src/main.rs", "/r/src/a/z.rs", "/r/b.txt", "/r/gone"] {
            c.files.insert(p.into(), if p == "/r/gone" { Status::Deleted } else { Status::Modified });
        }
        let order: Vec<&str> = c.present().iter().map(|p| p.to_str().unwrap()).collect();
        assert_eq!(order, ["/r/src/a/z.rs", "/r/src/main.rs", "/r/b.txt", "/r/README.md"]);
    }

    #[test]
    fn marks_lines() {
        let hunks = [Hunk { start: 1, added: 2, removed: 0 }, Hunk { start: 4, added: 1, removed: 1 }, Hunk { start: 6, added: 0, removed: 2 }];
        let marks: Vec<Option<Mark>> = (0..7).map(|i| mark(&hunks, i, 7)).collect();
        use Mark::*;
        assert_eq!(marks, [None, Some(Added), Some(Added), None, Some(Modified), None, Some(RemovedAbove)]);
        // Removed from the end: shown on the last line.
        let end = [Hunk { start: 7, added: 0, removed: 1 }];
        assert_eq!(mark(&end, 6, 7), Some(RemovedBelow));
    }

    #[test]
    fn scans_a_worktree() {
        let dir = std::env::temp_dir().join(format!("huckit-changes-{}", uuid::Uuid::new_v4()));
        let repo = dir.join("repo");
        std::fs::create_dir_all(repo.join("src")).unwrap();
        let git = |d: &Path, args: &[&str]| {
            let ok = Command::new("git").arg("-C").arg(d).args(args).output().unwrap().status.success();
            assert!(ok, "git {args:?}");
        };
        let commit = |d: &Path| git(d, &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qam", "x"]);
        git(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("src/a.rs"), "1\n2\n3\n4\n").unwrap();
        std::fs::write(repo.join("gone.txt"), "x\n").unwrap();
        git(&repo, &["add", "."]);
        commit(&repo);
        git(&repo, &["worktree", "add", "-q", "../wt", "-b", "feat"]);
        let wt = dir.join("wt").canonicalize().unwrap();
        // One change committed, one not, one new file, one removed.
        std::fs::write(wt.join("src/a.rs"), "1\ntwo\n3\n4\n").unwrap();
        commit(&wt);
        std::fs::write(wt.join("src/a.rs"), "1\ntwo\n3\n4\n5\n").unwrap();
        std::fs::write(wt.join("src/new.rs"), "n\n").unwrap();
        std::fs::remove_file(wt.join("gone.txt")).unwrap();
        // Work on main after the fork isn't a change here.
        std::fs::write(repo.join("main.txt"), "m\n").unwrap();
        git(&repo, &["add", "."]);
        commit(&repo);

        let (rev, name) = worktree::guess_base(&wt).unwrap();
        let base = worktree::base_at(&wt, &rev, name).unwrap();
        assert_eq!(base.name, "main");
        let c = scan(&wt, base);
        let st = |p: &str| c.status(&wt.join(p));
        assert_eq!(st("src/a.rs"), Some(Status::Modified));
        assert_eq!(st("src/new.rs"), Some(Status::Added));
        assert_eq!(st("gone.txt"), Some(Status::Deleted));
        assert_eq!(st("main.txt"), None);
        assert_eq!(c.files.len(), 3);
        assert!(c.dirs.contains(&wt.join("src")));
        assert_eq!(c.deleted(), 1);

        let h = hunks(&wt, &c.base.commit, &wt.join("src/a.rs"), st("src/a.rs"), 5);
        assert_eq!(h, [Hunk { start: 1, added: 1, removed: 1 }, Hunk { start: 4, added: 1, removed: 0 }]);
        assert_eq!(hunks(&wt, &c.base.commit, &wt.join("src/new.rs"), st("src/new.rs"), 1), [Hunk { start: 0, added: 1, removed: 0 }]);
        let _ = std::fs::remove_dir_all(dir);
    }
}
