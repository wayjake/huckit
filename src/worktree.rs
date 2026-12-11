//! Git worktrees: which repo a worktree belongs to, the worktrees a repo
//! has, and removing one.
//!
//! What the sidebar asks for (`main_repo`, `list`) reads git's own files
//! instead of running git, since it asks often. A linked worktree's `.git` is a file,
//! `gitdir: <repo>/.git/worktrees/<id>`, and that folder holds `gitdir` (the
//! path back to the worktree's `.git`), `HEAD`, and `locked` while it's locked.
//!
//! Claude locks the worktrees it makes, with the reason
//! `claude session <name> (pid <pid> start …)`, and doesn't always unlock
//! them when it's stopped. Such a lock is ours to lift once that Claude is
//! gone, or is one Huckit is about to close.

use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Debug, PartialEq)]
pub struct Worktree {
    /// The worktree's own folder.
    pub path: PathBuf,
    /// The branch checked out there, or None when HEAD is detached.
    pub branch: Option<String>,
    /// Why it's locked (`git worktree lock`), if it is. Empty when no reason
    /// was given.
    pub lock: Option<String>,
}

/// Who holds a worktree's lock.
#[derive(Debug, PartialEq)]
pub enum Lock {
    None,
    /// A Claude session that has exited, or `pid` that's running.
    Claude { pid: Option<i32> },
    /// Someone else, with this reason.
    Other(String),
}

impl Worktree {
    pub fn name(&self) -> String {
        crate::state::folder_name(&self.path)
    }

    pub fn lock(&self) -> Lock {
        let Some(reason) = &self.lock else { return Lock::None };
        let Some(rest) = reason.strip_prefix("claude session ") else { return Lock::Other(reason.clone()) };
        let pid = rest.split_once("(pid ").and_then(|(_, p)| p.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok());
        Lock::Claude { pid: pid.filter(|&p| alive(p)) }
    }
}

fn alive(pid: i32) -> bool {
    // Signal 0 checks the process exists without touching it.
    pid > 0 && (unsafe { libc::kill(pid, 0) } == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM))
}

/// The main repo a linked worktree at `root` belongs to, or None if `root`
/// isn't a linked worktree (a plain repo has a `.git` folder, not a file).
pub fn main_repo(root: &Path) -> Option<PathBuf> {
    let gitdir = linked_gitdir(root)?;
    // `commondir` points from .git/worktrees/<id> to the shared .git.
    let common = match std::fs::read_to_string(gitdir.join("commondir")) {
        Ok(rel) => gitdir.join(rel.trim()),
        Err(_) => gitdir.parent()?.parent()?.to_path_buf(),
    };
    let common: PathBuf = normalize(&common);
    if common.file_name()? != ".git" {
        // A bare repo has no main folder to group under.
        return None;
    }
    common.parent().map(Path::to_path_buf)
}

/// The linked worktrees of the repo at `repo`, by name. Ones whose folder is
/// gone (git calls them prunable) are left out.
pub fn list(repo: &Path) -> Vec<Worktree> {
    let Ok(entries) = std::fs::read_dir(repo.join(".git/worktrees")) else { return Vec::new() };
    let mut out: Vec<Worktree> = entries
        .flatten()
        .filter_map(|e| {
            let admin = e.path();
            let dot_git = PathBuf::from(std::fs::read_to_string(admin.join("gitdir")).ok()?.trim());
            let path = dot_git.parent()?.to_path_buf();
            if !path.is_dir() {
                return None;
            }
            let head = std::fs::read_to_string(admin.join("HEAD")).unwrap_or_default();
            let branch = head.trim().strip_prefix("ref: refs/heads/").map(str::to_string);
            let lock = std::fs::read_to_string(admin.join("locked")).ok().map(|r| r.trim().to_string());
            Some(Worktree { path, branch, lock })
        })
        .collect();
    out.sort_by_key(|w| w.name().to_lowercase());
    out
}

/// Whether the worktree has changes git would lose on removal: edits,
/// staged changes or untracked files. An error counts as changes, to be safe.
pub fn has_changes(path: &Path) -> bool {
    match Command::new("git").arg("-C").arg(path).args(["status", "--porcelain"]).output() {
        Ok(out) if out.status.success() => !out.stdout.is_empty(),
        _ => true,
    }
}

/// How much a checkout's tracked files differ from HEAD: staged and unstaged
/// edits, not untracked files.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DiffStat {
    pub files: usize,
    pub added: usize,
    pub removed: usize,
}

/// The uncommitted changes to tracked files at `root`, or None when there are
/// none, or no commit yet to compare with. It takes no lock on the index, so
/// asking often doesn't get in the way of git commands Claude runs there.
pub fn uncommitted(root: &Path) -> Option<DiffStat> {
    let out = Command::new("git")
        .arg("--no-optional-locks")
        .arg("-C")
        .arg(root)
        .args(["diff", "--numstat", "-z", "--no-renames", "--no-ext-diff", "HEAD", "--"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let stat = parse_numstat(&String::from_utf8_lossy(&out.stdout));
    (stat.files > 0).then_some(stat)
}

/// `git diff --numstat -z --no-renames`: `<added>\t<removed>\t<path>\0` per
/// file, with `-` for both counts on a binary file.
fn parse_numstat(out: &str) -> DiffStat {
    let mut stat = DiffStat::default();
    for record in out.split('\0').filter(|r| !r.is_empty()) {
        let mut parts = record.splitn(3, '\t');
        let (Some(a), Some(r), Some(_)) = (parts.next(), parts.next(), parts.next()) else { continue };
        stat.files += 1;
        stat.added += a.parse::<usize>().unwrap_or(0);
        stat.removed += r.parse::<usize>().unwrap_or(0);
    }
    stat
}

/// `git worktree remove`, forced when `force` (to drop uncommitted changes),
/// then `git branch -d` for `branch` if given. That only deletes a branch
/// whose commits are merged somewhere, so nothing committed is lost. Returns
/// a line saying what happened. `closing_claude` says the Claude working in
/// it is about to be closed, so its lock can go.
pub fn remove(repo: &Path, wt: &Worktree, force: bool, branch: bool, closing_claude: bool) -> Result<String, String> {
    match wt.lock() {
        Lock::None => {}
        Lock::Claude { pid: Some(pid) } if !closing_claude => {
            return Err(format!("Claude is still working in it, outside Huckit (pid {pid})"));
        }
        Lock::Claude { .. } => run(Command::new("git").arg("-C").arg(repo).args(["worktree", "unlock"]).arg(&wt.path))?,
        Lock::Other(reason) if reason.is_empty() => return Err("it's locked (git worktree lock)".into()),
        Lock::Other(reason) => return Err(format!("it's locked: {reason}")),
    }
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(repo).args(["worktree", "remove"]);
    if force {
        cmd.arg("--force");
    }
    run(cmd.arg(&wt.path))?;
    let name = wt.name();
    let Some(b) = wt.branch.as_deref().filter(|_| branch) else {
        return Ok(format!("Removed worktree “{name}”"));
    };
    let mut cmd = Command::new("git");
    match run(cmd.arg("-C").arg(repo).args(["branch", "-d", b])) {
        Ok(()) => Ok(format!("Removed worktree “{name}” and branch {b}")),
        Err(_) => Ok(format!("Removed worktree “{name}”. Kept branch {b}: it has commits that aren't merged")),
    }
}

/// What a worktree's changes are measured against.
#[derive(Clone, Debug, PartialEq)]
pub struct Base {
    /// What to call it: a branch, or a short commit id when no branch fits.
    pub name: String,
    /// The commit to diff from: where HEAD and that branch last met, so work
    /// that landed on the branch since doesn't count as a change here.
    pub commit: String,
}

/// `rev`, called `name`, measured from where it and HEAD last met.
pub fn base_at(root: &Path, rev: &str, name: String) -> Option<Base> {
    let commit = git_out(root, &["merge-base", rev, "HEAD"])?;
    Some(Base { name, commit })
}

/// The branch the checkout at `root` was made from, as a revision and what
/// to call it.
///
/// A branch's first reflog entry says where it came from:
/// `branch: Created from main` (or `origin/main`), but `git worktree add -b`
/// writes `HEAD`, and Claude's worktrees a commit id. Then the base is a
/// local branch holding that commit, preferring the one the main repo has
/// checked out, then main or master; else such a remote branch; else the
/// commit itself. With no reflog, it's the main repo's branch.
pub fn guess_base(root: &Path) -> Option<(String, String)> {
    let git = |args: &[&str]| git_out(root, args);
    let own = git(&["symbolic-ref", "--quiet", "--short", "HEAD"]);
    let refs = |args: &[&str]| -> Vec<String> {
        git(&[&["for-each-ref", "--format=%(refname:short)"], args].concat())
            .map(|s| s.lines().map(str::to_string).filter(|b| Some(b) != own.as_ref()).collect())
            .unwrap_or_default()
    };
    let branches = refs(&["refs/heads"]);
    let checked_out = main_repo(root).and_then(|repo| {
        let head = std::fs::read_to_string(repo.join(".git/HEAD")).ok()?;
        head.trim().strip_prefix("ref: refs/heads/").map(str::to_string)
    });
    // The favorite among `among`, which may be remote branches (origin/main).
    let pick = |among: &[String]| -> Option<String> {
        let favored = [checked_out.as_deref(), Some("main"), Some("master")];
        let is = |b: &str, f: &str| b == f || b.split_once('/').is_some_and(|(_, rest)| rest == f);
        favored.into_iter().flatten().find_map(|f| among.iter().find(|b| is(b, f)).cloned()).or_else(|| among.first().cloned())
    };
    let named = |b: String| Some((b.clone(), b));

    let created = own.as_ref().and_then(|b| {
        let log = git(&["reflog", "show", "--format=%H %gs", &format!("refs/heads/{b}"), "--"])?;
        let (commit, msg) = log.lines().last()?.split_once(' ')?;
        Some((commit.to_string(), msg.strip_prefix("branch: Created from ").unwrap_or("").to_string()))
    });
    let Some((commit, from)) = created else { return named(pick(&branches)?) };
    if branches.contains(&from) {
        return named(from);
    }
    // origin/x is x, when there's a local x.
    if let Some((_, local)) = from.split_once('/')
        && branches.iter().any(|b| b == local)
    {
        return named(local.to_string());
    }
    if !from.is_empty() && from != "HEAD" && git(&["rev-parse", "--verify", "--quiet", &format!("refs/remotes/{from}")]).is_some() {
        return named(from);
    }
    if let Some(b) = pick(&refs(&["--contains", &commit, "refs/heads"])) {
        return named(b);
    }
    // origin/HEAD shows as plain `origin`; skip it.
    let remote: Vec<String> = refs(&["--contains", &commit, "refs/remotes"]).into_iter().filter(|b| b.contains('/')).collect();
    if let Some(b) = pick(&remote) {
        return named(b);
    }
    let short = git(&["rev-parse", "--short", &commit]).unwrap_or_else(|| commit[..commit.len().min(7)].to_string());
    Some((commit, short))
}

/// A git command's output, trimmed, if it succeeded.
fn git_out(dir: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git").arg("-C").arg(dir).args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn run(cmd: &mut Command) -> Result<(), String> {
    let out = cmd.output().map_err(|e| e.to_string())?;
    if out.status.success() {
        return Ok(());
    }
    let err = String::from_utf8_lossy(&out.stderr);
    let line = err.lines().map(|l| l.trim_start_matches("fatal: ").trim()).find(|l| !l.is_empty());
    Err(line.unwrap_or("git failed").to_string())
}

/// The `.git/worktrees/<id>` folder a linked worktree's `.git` file names.
fn linked_gitdir(root: &Path) -> Option<PathBuf> {
    let dot_git = root.join(".git");
    if !dot_git.is_file() {
        return None;
    }
    let text = std::fs::read_to_string(&dot_git).ok()?;
    let rel = text.lines().find_map(|l| l.strip_prefix("gitdir:"))?.trim();
    Some(normalize(&root.join(rel)))
}

/// Resolves `..` and `.` without touching the disk.
fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::CurDir => {}
            other => out.push(other),
        }
    }
    out
}

/// A name for `claude --worktree`: the words joined with `-`, keeping only
/// what's safe in a folder and branch name.
pub fn clean_name(name: &str) -> String {
    let joined = name.split_whitespace().collect::<Vec<_>>().join("-");
    joined.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')).collect::<String>().trim_matches('.').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn git(dir: &Path, args: &[&str]) {
        let ok = Command::new("git").arg("-C").arg(dir).args(args).output().unwrap().status.success();
        assert!(ok, "git {args:?}");
    }

    /// A repo with a worktree next to it and one inside `.claude/worktrees`.
    fn repo() -> (PathBuf, PathBuf) {
        let base = std::env::temp_dir().join(format!("huckit-wt-{}", uuid::Uuid::new_v4()));
        let repo = base.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        git(&repo, &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "--allow-empty", "-m", "init"]);
        git(&repo, &["worktree", "add", "-q", "../repo-feat", "-b", "feat"]);
        git(&repo, &["worktree", "add", "-q", ".claude/worktrees/x", "-b", "worktree-x"]);
        (base, repo)
    }

    #[test]
    fn numstat_counts_lines_and_binary_files() {
        assert_eq!(parse_numstat(""), DiffStat::default());
        let out = "3\t1\tsrc/a.rs\0-\t-\tlogo.png\00\t12\twith\ttab.txt\0";
        assert_eq!(parse_numstat(out), DiffStat { files: 3, added: 3, removed: 13 });
    }

    #[test]
    fn uncommitted_counts_tracked_edits_only() {
        let base = std::env::temp_dir().join(format!("huckit-diff-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&base).unwrap();
        git(&base, &["init", "-q", "-b", "main"]);
        // No commit yet: nothing to compare with.
        assert_eq!(uncommitted(&base), None);
        std::fs::write(base.join("a.txt"), "one\ntwo\nthree\n").unwrap();
        git(&base, &["add", "a.txt"]);
        git(&base, &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "-m", "init"]);
        assert_eq!(uncommitted(&base), None);
        // Untracked files don't count.
        std::fs::write(base.join("new.txt"), "x\n").unwrap();
        assert_eq!(uncommitted(&base), None);
        // Unstaged and staged edits both do.
        std::fs::write(base.join("a.txt"), "one\n2\nthree\nfour\n").unwrap();
        assert_eq!(uncommitted(&base), Some(DiffStat { files: 1, added: 2, removed: 1 }));
        git(&base, &["add", "new.txt"]);
        assert_eq!(uncommitted(&base), Some(DiffStat { files: 2, added: 3, removed: 1 }));
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn finds_main_repo_and_lists_worktrees() {
        let (base, repo) = repo();
        let repo = repo.canonicalize().unwrap();
        assert_eq!(main_repo(&repo), None);
        let feat = repo.parent().unwrap().join("repo-feat");
        assert_eq!(main_repo(&feat), Some(repo.clone()));
        assert_eq!(main_repo(&repo.join(".claude/worktrees/x")), Some(repo.clone()));

        let all = list(&repo);
        let names: Vec<String> = all.iter().map(Worktree::name).collect();
        assert_eq!(names, ["repo-feat", "x"]);
        assert_eq!(all[0].branch.as_deref(), Some("feat"));
        assert_eq!(all[0].lock(), Lock::None);
        assert!(!has_changes(&feat));
        std::fs::write(feat.join("new.txt"), "x").unwrap();
        assert!(has_changes(&feat));
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn removes_and_keeps_unmerged_branches() {
        let (base, repo) = repo();
        let repo = repo.canonicalize().unwrap();
        let feat = repo.parent().unwrap().join("repo-feat");
        // Dirty: plain removal refuses, forced removal works.
        std::fs::write(feat.join("new.txt"), "x").unwrap();
        let wt = list(&repo).remove(0);
        assert!(remove(&repo, &wt, false, true, false).is_err());
        assert!(remove(&repo, &wt, true, true, false).unwrap().contains("and branch feat"));
        assert!(!feat.exists());

        // A commit only on its branch keeps the branch.
        let x = repo.join(".claude/worktrees/x");
        git(&x, &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "--allow-empty", "-m", "wip"]);
        // Claude's lock, from a Claude that's gone, is lifted.
        git(&repo, &["worktree", "lock", "--reason", "claude session x (pid 999999 start Fri Dec  4 20:33:58 2026)", ".claude/worktrees/x"]);
        let wt = list(&repo).remove(0);
        assert_eq!(wt.lock(), Lock::Claude { pid: None });
        assert!(remove(&repo, &wt, false, true, false).unwrap().contains("Kept branch worktree-x"));
        assert!(list(&repo).is_empty());
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn other_locks_and_live_claudes_stop_removal() {
        let (base, repo) = repo();
        let repo = repo.canonicalize().unwrap();
        git(&repo, &["worktree", "lock", "--reason", "on a usb stick", "../repo-feat"]);
        let pid = std::process::id();
        git(&repo, &["worktree", "lock", "--reason", &format!("claude session x (pid {pid} start now)"), ".claude/worktrees/x"]);
        let all = list(&repo);
        assert_eq!(all[0].lock(), Lock::Other("on a usb stick".into()));
        assert_eq!(all[1].lock(), Lock::Claude { pid: Some(pid as i32) });
        assert!(remove(&repo, &all[0], true, false, true).unwrap_err().contains("usb stick"));
        assert!(remove(&repo, &all[1], true, false, false).unwrap_err().contains("still working"));
        // Unless that Claude is in a tab being closed.
        assert!(remove(&repo, &all[1], true, false, true).is_ok());
        let _ = std::fs::remove_dir_all(base);
    }

    /// The base of the checkout at `root`: `named`, or the one it came from.
    pub fn base(root: &Path, named: Option<&str>) -> Option<Base> {
        let (rev, name) = match named {
            Some(n) => (n.to_string(), n.to_string()),
            None => guess_base(root)?,
        };
        base_at(root, &rev, name)
    }

    fn commit(dir: &Path, msg: &str) {
        git(dir, &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "--allow-empty", "-m", msg]);
    }

    fn rev(dir: &Path, r: &str) -> String {
        git_out(dir, &["rev-parse", r]).unwrap()
    }

    #[test]
    fn finds_the_branch_a_worktree_came_from() {
        let (base_dir, repo) = repo();
        let repo = repo.canonicalize().unwrap();
        let feat = repo.parent().unwrap().join("repo-feat");
        // `worktree add -b` from HEAD: the main repo's branch holds that commit.
        let fork = rev(&repo, "HEAD");
        commit(&feat, "feat work");
        // main moving on doesn't move the base commit.
        commit(&repo, "main work");
        assert_eq!(base(&feat, None), Some(Base { name: "main".into(), commit: fork.clone() }));

        // Made from a named branch, which wins even over main.
        git(&feat, &["branch", "topic"]);
        git(&repo, &["worktree", "add", "-q", "../repo-sub", "-b", "sub", "topic"]);
        let sub = repo.parent().unwrap().join("repo-sub");
        commit(&sub, "sub work");
        assert_eq!(base(&sub, None).unwrap().name, "topic");

        // Made from a commit id, as Claude does: a branch holding it.
        let at = rev(&feat, "HEAD");
        git(&repo, &["worktree", "add", "-q", "../repo-c", "-b", "c", &format!("{at}^{{commit}}")]);
        let c = repo.parent().unwrap().join("repo-c");
        let found = base(&c, None).unwrap();
        assert!(found.name == "feat" || found.name == "topic", "{found:?}");
        assert_eq!(found.commit, at);

        // Asked for by name.
        assert_eq!(base(&sub, Some("main")), Some(Base { name: "main".into(), commit: fork.clone() }));
        assert_eq!(base(&sub, Some("no-such-branch")), None);

        // Detached: the main repo's branch.
        git(&repo, &["worktree", "add", "-q", "--detach", "../repo-d", &fork]);
        let d = repo.parent().unwrap().join("repo-d");
        assert_eq!(base(&d, None), Some(Base { name: "main".into(), commit: fork }));
        let _ = std::fs::remove_dir_all(base_dir);
    }

    #[test]
    fn names_are_cleaned() {
        assert_eq!(clean_name("  fix login  bug "), "fix-login-bug");
        assert_eq!(clean_name("a/b:c"), "abc");
        assert_eq!(clean_name("..."), "");
    }
}
