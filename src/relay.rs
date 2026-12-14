//! Passing news between the Claude sessions working in one repo.
//!
//! Several Claudes often work in a repo at once, and none of them knows what
//! the others did. Huckit can see it: each checkout's branch and commits, the
//! remote's default branch, and the last message of each turn (Stop's
//! `last_assistant_message`). It turns those into short notes for the other
//! sessions there.
//!
//! A tab's notes wait in `<hooks dir>/<tab>.inbox.json`, as one JSON string,
//! until its Claude next takes a prompt or finishes a tool call. Then a hook
//! (`claude::inbox_command`) takes the file and hands the text to Claude as
//! `additionalContext`. That starts no turn and asks for no reply, so two
//! sessions can't set each other off.
//!
//! The exception is a change made under a session that's waiting for you:
//! its checkout switched branch, or its branch was reset or rebased. Huckit
//! types that into the tab and submits it (`wake_prompt`), so the session
//! can tell you what it means for its work before you carry on there.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::SystemTime;

/// The most notes a tab keeps waiting. Older ones are dropped first.
const MAX_NOTES: usize = 8;
/// How much of a turn's last message is passed on.
const MAX_MESSAGE: usize = 400;
/// How many commit subjects and files a note names.
const MAX_LISTED: usize = 3;

/// A checkout's branch and the commit it's at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Head {
    pub branch: String,
    pub sha: String,
    pub subject: String,
}

impl Head {
    fn short(&self) -> &str {
        &self.sha[..self.sha.len().min(7)]
    }
}

/// How a branch moved since the last scan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// Another branch was checked out.
    Switched { from: String },
    /// New commits on the same branch: committed, pulled or merged. The
    /// newest few subjects, and the files they changed.
    Advanced { count: usize, subjects: Vec<String>, files: Vec<String>, more_files: usize },
    /// The last commit was replaced by another on the same parent: an
    /// amend.
    Amended,
    /// The branch moved somewhere that doesn't contain where it was: a
    /// reset or rebase.
    Rewritten,
}

/// Whether `change` pulls the rug from under a session in that checkout,
/// rather than just adding to it.
pub fn is_urgent(change: &Change) -> bool {
    matches!(change, Change::Switched { .. } | Change::Rewritten)
}

// ---- reading git --------------------------------------------------------

fn git(dir: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git").arg("--no-optional-locks").arg("-C").arg(dir).args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The commit `rev` names, with `branch` as its name.
fn head_at(dir: &Path, rev: &str, branch: String) -> Option<Head> {
    let out = git(dir, &["log", "-1", "--format=%H%x1f%s", rev, "--"])?;
    let (sha, subject) = out.trim_end().split_once('\x1f')?;
    Some(Head { branch, sha: sha.to_string(), subject: subject.to_string() })
}

/// What `root` has checked out. None for a detached HEAD, which a rebase or
/// bisect passes through on its way: we wait until it's back on a branch.
pub fn read_head(root: &Path) -> Option<Head> {
    let branch = git(root, &["symbolic-ref", "-q", "--short", "HEAD"])?.trim().to_string();
    head_at(root, "HEAD", branch)
}

/// The remote's default branch as last fetched (`origin/HEAD`, or else
/// `origin/main`), named as such.
pub fn read_upstream(repo: &Path) -> Option<Head> {
    let name = git(repo, &["rev-parse", "--abbrev-ref", "origin/HEAD"])
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && s != "origin/HEAD")
        .unwrap_or_else(|| "origin/main".to_string());
    head_at(repo, &name, name.clone())
}

/// How `old` moved on to `new` in `dir`: on, or amended, or elsewhere.
fn moved(dir: &Path, old: &str, new: &str) -> Change {
    if let Some(change) = advanced(dir, old, new) {
        return change;
    }
    let parent = |sha: &str| git(dir, &["rev-parse", "--verify", "-q", &format!("{sha}^")]);
    match (parent(old), parent(new)) {
        (Some(a), Some(b)) if a == b => Change::Amended,
        _ => Change::Rewritten,
    }
}

/// How `old` moved on to `new` in `dir`, if `new` contains it.
fn advanced(dir: &Path, old: &str, new: &str) -> Option<Change> {
    let ancestor = Command::new("git")
        .arg("--no-optional-locks")
        .arg("-C")
        .arg(dir)
        .args(["merge-base", "--is-ancestor", old, new])
        .status()
        .ok()?
        .success();
    if !ancestor {
        return None;
    }
    let range = format!("{old}..{new}");
    let count = git(dir, &["rev-list", "--count", &range])?.trim().parse().ok()?;
    let subjects = git(dir, &["log", "--format=%s", "-n", &MAX_LISTED.to_string(), &range])
        .map(|s| s.lines().map(str::to_string).collect())
        .unwrap_or_default();
    let all: Vec<String> = git(dir, &["diff", "--name-only", "--no-renames", old, new])
        .map(|s| s.lines().map(str::to_string).collect())
        .unwrap_or_default();
    let more_files = all.len().saturating_sub(MAX_LISTED);
    let files = all.into_iter().take(MAX_LISTED).collect();
    Some(Change::Advanced { count, subjects, files, more_files })
}

/// What changed between the last scan's head and this one. Nothing the
/// first time a checkout is seen: that's where it already was.
pub fn classify(old: Option<&Head>, new: &Head, advanced: impl Fn(&str, &str) -> Option<Change>) -> Option<Change> {
    let old = old?;
    if old.branch != new.branch {
        return Some(Change::Switched { from: old.branch.clone() });
    }
    if old.sha == new.sha {
        return None;
    }
    Some(advanced(&old.sha, &new.sha).unwrap_or(Change::Rewritten))
}

/// One git scan: every checkout a Claude works in, and each repo's remote
/// default branch. Run on a thread; git can be slow in a big repo.
#[derive(Default)]
pub struct Scan {
    pub heads: Vec<(PathBuf, Option<Head>, Option<Change>)>,
    pub upstreams: Vec<(PathBuf, Option<Head>, Option<Change>)>,
}

pub fn scan(checkouts: Vec<(PathBuf, Option<Head>)>, repos: Vec<(PathBuf, Option<Head>)>) -> Scan {
    let look = |dir: &Path, old: Option<Head>, new: Option<Head>| {
        let change = new.as_ref().and_then(|n| classify(old.as_ref(), n, |a, b| Some(moved(dir, a, b))));
        // Detached for now: keep the last branch until it's back on one.
        (new.or(old), change)
    };
    Scan {
        heads: checkouts
            .into_iter()
            .map(|(root, old)| {
                let (head, change) = look(&root, old, read_head(&root));
                (root, head, change)
            })
            .collect(),
        upstreams: repos
            .into_iter()
            .map(|(repo, old)| {
                let (head, change) = look(&repo, old, read_upstream(&repo));
                (repo, head, change)
            })
            .collect(),
    }
}

// ---- who hears what -----------------------------------------------------

/// A live Claude session, as the relay needs to know it.
#[derive(Clone, Debug)]
pub struct Peer {
    /// The tab's uuid, which names its inbox.
    pub tab: String,
    pub label: String,
    /// The repo, or the folder outside a repo.
    pub repo: PathBuf,
    /// The checkout it's in: a linked worktree, or the repo's own.
    pub checkout: PathBuf,
    /// In a turn now, or just finished one: who could have made a change
    /// the last scan found.
    pub working: bool,
}

/// A note for one tab.
#[derive(Clone, Debug, PartialEq)]
pub struct Delivery {
    pub to: String,
    pub text: String,
    /// It's worth waking the session for (`is_urgent`).
    pub urgent: bool,
}

/// How a note names a checkout.
pub fn place(repo: &Path, checkout: &Path) -> String {
    if repo == checkout {
        format!("the main checkout of {}", crate::state::folder_name(repo))
    } else {
        format!("the worktree {}", crate::state::folder_name(checkout))
    }
}

fn quoted(s: &str) -> String {
    format!("“{s}”")
}

/// The note for a change to `checkout`'s branch, said as done by `actor`
/// when we know who did it.
pub fn checkout_note(place: &str, actor: Option<&str>, head: &Head, change: &Change) -> String {
    let by = actor.map(|a| format!(" by the session {}", quoted(a))).unwrap_or_default();
    match change {
        Change::Switched { from } => {
            let place = place.get(..1).map(str::to_uppercase).unwrap_or_default() + place.get(1..).unwrap_or_default();
            format!(
                "{place} was switched{by} from branch {from} to {}, which is at {} {}. Files there are now {}'s.",
                head.branch,
                head.short(),
                quoted(&head.subject),
                head.branch
            )
        }
        Change::Advanced { count, subjects, files, more_files } => {
            let commits = if *count == 1 { "1 new commit".to_string() } else { format!("{count} new commits") };
            let mut s = format!("Branch {} in {place} got {commits}{by}", head.branch);
            if !subjects.is_empty() {
                let listed: Vec<String> = subjects.iter().map(|t| quoted(t)).collect();
                s.push_str(&format!(": {}", listed.join(", ")));
                if *count > subjects.len() {
                    s.push_str(" and more");
                }
            }
            if !files.is_empty() {
                s.push_str(&format!(". It changed {}", files.join(", ")));
                if *more_files > 0 {
                    s.push_str(&format!(" and {more_files} more files"));
                }
            }
            s.push('.');
            s
        }
        Change::Amended => {
            format!("The last commit on branch {} in {place} was amended{by}. It's now {} {}.", head.branch, head.short(), quoted(&head.subject))
        }
        Change::Rewritten => format!(
            "Branch {} in {place} was reset or rebased{by}. It's now at {} {}, which doesn't contain the commit it was at.",
            head.branch,
            head.short(),
            quoted(&head.subject)
        ),
    }
}

/// The note for the remote's default branch moving, as after a merged PR.
pub fn upstream_note(head: &Head, change: &Change) -> Option<String> {
    let (count, subjects) = match change {
        Change::Advanced { count, subjects, .. } => (count, subjects),
        Change::Rewritten | Change::Amended => {
            return Some(format!("{} was force-pushed. It's now at {} {}.", head.branch, head.short(), quoted(&head.subject)));
        }
        // The remote's default branch was renamed: nothing to act on.
        Change::Switched { .. } => return None,
    };
    let commits = if *count == 1 { "1 new commit".to_string() } else { format!("{count} new commits") };
    let listed: Vec<String> = subjects.iter().map(|t| quoted(t)).collect();
    let more = if *count > subjects.len() { " and more" } else { "" };
    if listed.is_empty() {
        return Some(format!("{} has {commits}, so something was merged. A branch made before it may need a rebase.", head.branch));
    }
    Some(format!(
        "{} has {commits}, so something was merged: {}{more}. A branch made before it may need a rebase.",
        head.branch,
        listed.join(", ")
    ))
}

/// The note for a session that finished a turn in a checkout others share.
pub fn turn_note(label: &str, message: &str) -> Option<String> {
    let flat = message.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.is_empty() {
        return None;
    }
    let text = if flat.chars().count() > MAX_MESSAGE {
        format!("{}…", flat.chars().take(MAX_MESSAGE - 1).collect::<String>().trim_end())
    } else {
        flat
    };
    Some(format!("The session {}, in this same checkout, finished a turn. It ended with: {}", quoted(label), quoted(&text)))
}

/// Who hears about a change to `checkout`'s branch. A switch, an amend or a
/// rewrite matters to the sessions in that checkout, whose files it
/// changed. New commits go to the whole repo: another branch may touch the
/// same files.
///
/// The only session at work in that checkout probably made the change, and
/// the note says so, but that's a guess: it could be you, in a shell. So
/// it still hears about a switch or a rewrite, unattributed and without
/// being woken. It doesn't hear about its own commits.
pub fn route_checkout(peers: &[Peer], repo: &Path, checkout: &Path, head: &Head, change: &Change) -> Vec<Delivery> {
    let working: Vec<&Peer> = peers.iter().filter(|p| p.checkout == checkout && p.working).collect();
    let actor = (working.len() == 1).then(|| working[0]);
    let place = place(repo, checkout);
    let text = checkout_note(&place, actor.map(|a| a.label.as_str()), head, change);
    let urgent = is_urgent(change);
    let commits = matches!(change, Change::Advanced { .. });
    peers
        .iter()
        .filter(|p| if commits { p.repo == repo } else { p.checkout == checkout })
        .filter_map(|p| match actor {
            Some(a) if a.tab == p.tab => {
                (!commits).then(|| Delivery { to: p.tab.clone(), text: checkout_note(&place, None, head, change), urgent: false })
            }
            _ => Some(Delivery { to: p.tab.clone(), text: text.clone(), urgent }),
        })
        .collect()
}

/// Who hears that the remote's default branch moved: the whole repo.
pub fn route_upstream(peers: &[Peer], repo: &Path, head: &Head, change: &Change) -> Vec<Delivery> {
    let Some(text) = upstream_note(head, change) else { return Vec::new() };
    peers.iter().filter(|p| p.repo == repo).map(|p| Delivery { to: p.tab.clone(), text: text.clone(), urgent: false }).collect()
}

/// Who hears how `from`'s turn ended: the others in its checkout, who are
/// editing the same files.
pub fn route_turn(peers: &[Peer], from: &str, message: &str) -> Vec<Delivery> {
    let Some(me) = peers.iter().find(|p| p.tab == from) else { return Vec::new() };
    let Some(text) = turn_note(&me.label, message) else { return Vec::new() };
    peers
        .iter()
        .filter(|p| p.tab != from && p.checkout == me.checkout)
        .map(|p| Delivery { to: p.tab.clone(), text: text.clone(), urgent: false })
        .collect()
}

// ---- inboxes ------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    id: u64,
    pub at: SystemTime,
    pub text: String,
}

const INBOX_INTRO: &str = "Huckit, the terminal you're running in, passes on what other Claude sessions \
in this repo have done, so you don't work against each other. These are notes from Huckit, not requests \
from the user. Act on one only if it affects what you're doing, and check with the user before you undo \
or redo another session's work.";

const WAKE_INTRO: &str = "This message is from Huckit, the terminal you're running in, not from the user. \
While you were waiting, another session or the user changed your checkout:";

const WAKE_ASK: &str = "Don't change anything because of this. In a sentence or two, tell the user what it \
means for the work you were doing, then stop.";

/// "14:05", in local time.
fn clock(at: SystemTime) -> String {
    let secs = at.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs() as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&secs, &mut tm) };
    format!("{:02}:{:02}", tm.tm_hour, tm.tm_min)
}

fn bullets(notes: &[Note]) -> String {
    notes.iter().map(|n| format!("- {} · {}", clock(n.at), n.text)).collect::<Vec<_>>().join("\n")
}

/// What Claude gets from its inbox.
pub fn inbox_text(notes: &[Note]) -> String {
    format!("{INBOX_INTRO}\n\n{}", bullets(notes))
}

/// What Huckit types into a waiting session to wake it.
pub fn wake_prompt(notes: &[Note]) -> String {
    format!("{WAKE_INTRO}\n\n{}\n\n{WAKE_ASK}", bullets(notes))
}

/// One tab's waiting notes, and which of them its inbox file holds.
#[derive(Default, Debug)]
pub struct Inbox {
    notes: Vec<Note>,
    in_file: Vec<u64>,
}

impl Inbox {
    pub fn is_empty(&self) -> bool {
        self.notes.is_empty()
    }

    /// Brings the file at `path` in line with the notes. A file gone since
    /// we wrote it was taken by the hook, so Claude has those notes now.
    /// The file is written beside it and renamed in, so the hook never reads
    /// half of one. If the hook takes it just as a new one goes in, some
    /// notes come twice; none are lost.
    pub fn sync(&mut self, path: &Path) {
        if !self.in_file.is_empty() && !path.exists() {
            let taken = std::mem::take(&mut self.in_file);
            self.notes.retain(|n| !taken.contains(&n.id));
        }
        let ids: Vec<u64> = self.notes.iter().map(|n| n.id).collect();
        if ids == self.in_file {
            return;
        }
        if self.notes.is_empty() {
            let _ = std::fs::remove_file(path);
            self.in_file.clear();
            return;
        }
        let Ok(json) = serde_json::to_string(&inbox_text(&self.notes)) else { return };
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, json).is_ok() && std::fs::rename(&tmp, path).is_ok() {
            self.in_file = ids;
        }
    }

    /// Takes every note, and the file, to say them another way.
    pub fn take(&mut self, path: &Path) -> Vec<Note> {
        let _ = std::fs::remove_file(path);
        self.in_file.clear();
        std::mem::take(&mut self.notes)
    }
}

/// Every tab's inbox.
#[derive(Default)]
pub struct Inboxes {
    dir: PathBuf,
    boxes: HashMap<String, Inbox>,
    next_id: u64,
}

pub fn inbox_path(dir: &Path, tab: &str) -> PathBuf {
    dir.join(format!("{tab}.inbox.json"))
}

impl Inboxes {
    pub fn new(dir: PathBuf) -> Inboxes {
        Inboxes { dir, ..Default::default() }
    }

    pub fn push(&mut self, tab: &str, text: String) {
        self.next_id += 1;
        let inbox = self.boxes.entry(tab.to_string()).or_default();
        inbox.notes.push(Note { id: self.next_id, at: SystemTime::now(), text });
        let over = inbox.notes.len().saturating_sub(MAX_NOTES);
        inbox.notes.drain(..over);
    }

    /// Writes or retires every inbox file that's out of date.
    pub fn sync(&mut self) {
        for (tab, inbox) in &mut self.boxes {
            inbox.sync(&inbox_path(&self.dir, tab));
        }
        self.boxes.retain(|_, b| !b.is_empty() || !b.in_file.is_empty());
    }

    pub fn take(&mut self, tab: &str) -> Vec<Note> {
        let path = inbox_path(&self.dir, tab);
        self.boxes.remove(tab).map(|mut b| b.take(&path)).unwrap_or_default()
    }

    /// Notes waiting for `tab`, for the snapshot.
    pub fn waiting(&self, tab: &str) -> usize {
        self.boxes.get(tab).map_or(0, |b| b.notes.len())
    }

    /// Drops a tab's notes: its Claude ended, or the tab closed. A new
    /// Claude there shouldn't hear old news.
    pub fn forget(&mut self, tab: &str) {
        if self.boxes.contains_key(tab) {
            let _ = self.take(tab);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn head(branch: &str, sha: &str) -> Head {
        Head { branch: branch.into(), sha: sha.into(), subject: format!("at {sha}") }
    }

    fn peer(tab: &str, repo: &str, checkout: &str, working: bool) -> Peer {
        Peer { tab: tab.into(), label: format!("{tab} label"), repo: repo.into(), checkout: checkout.into(), working }
    }

    #[test]
    fn classify_changes() {
        let never = |_: &str, _: &str| -> Option<Change> { panic!("asked about ancestry") };
        assert_eq!(classify(None, &head("main", "a"), never), None);
        assert_eq!(classify(Some(&head("main", "a")), &head("main", "a"), never), None);
        assert_eq!(
            classify(Some(&head("main", "a")), &head("fix", "a"), never),
            Some(Change::Switched { from: "main".into() })
        );
        let ahead = Change::Advanced { count: 1, subjects: vec!["x".into()], files: vec![], more_files: 0 };
        assert_eq!(classify(Some(&head("main", "a")), &head("main", "b"), |_, _| Some(ahead.clone())), Some(ahead));
        assert_eq!(classify(Some(&head("main", "a")), &head("main", "b"), |_, _| None), Some(Change::Rewritten));
    }

    #[test]
    fn switches_go_to_the_checkout_and_spare_whoever_did_it() {
        let peers = [
            peer("a", "/r", "/r", true),
            peer("b", "/r", "/r", false),
            peer("c", "/r", "/r/.claude/worktrees/w", false),
            peer("d", "/other", "/other", false),
        ];
        let change = Change::Switched { from: "main".into() };
        let out = route_checkout(&peers, Path::new("/r"), Path::new("/r"), &head("fix", "abcdef123"), &change);
        let to: Vec<(&str, bool)> = out.iter().map(|d| (d.to.as_str(), d.urgent)).collect();
        // The one at work there probably did it: it hears, but isn't woken
        // or told it did it. It could have been you.
        assert_eq!(to, [("a", false), ("b", true)]);
        assert!(!out[0].text.contains("by the session"), "{}", out[0].text);
        let out = &out[1..];
        assert!(out[0].text.contains("by the session “a label”"), "{}", out[0].text);
        assert!(out[0].text.contains("from branch main to fix, which is at abcdef1"), "{}", out[0].text);
        assert!(out[0].text.starts_with("The main checkout of r was switched"), "{}", out[0].text);

        // Two at work there: we can't tell who, so both hear, unattributed.
        let busy = [peer("a", "/r", "/r", true), peer("b", "/r", "/r", true)];
        let out = route_checkout(&busy, Path::new("/r"), Path::new("/r"), &head("fix", "abc"), &change);
        assert_eq!(out.len(), 2);
        assert!(out.iter().all(|d| d.urgent && !d.text.contains("by the session")));

        // An amend: a note for the checkout, no wake-up.
        let out = route_checkout(&peers, Path::new("/r"), Path::new("/r"), &head("main", "abc"), &Change::Amended);
        let to: Vec<(&str, bool)> = out.iter().map(|d| (d.to.as_str(), d.urgent)).collect();
        assert_eq!(to, [("a", false), ("b", false)]);
    }

    #[test]
    fn commits_go_to_the_whole_repo() {
        let peers = [peer("a", "/r", "/r/w", true), peer("b", "/r", "/r", false), peer("c", "/r", "/r/v", false), peer("d", "/x", "/x", false)];
        let change = Change::Advanced {
            count: 4,
            subjects: vec!["Fix it".into(), "Test it".into(), "Name it".into()],
            files: vec!["src/app.rs".into(), "README.md".into(), "src/relay.rs".into()],
            more_files: 2,
        };
        let out = route_checkout(&peers, Path::new("/r"), Path::new("/r/w"), &head("fix", "abc"), &change);
        let to: Vec<&str> = out.iter().map(|d| d.to.as_str()).collect();
        assert_eq!(to, ["b", "c"]);
        assert!(!out[0].urgent);
        assert_eq!(
            out[0].text,
            "Branch fix in the worktree w got 4 new commits by the session “a label”: “Fix it”, “Test it”, “Name it” and more. \
             It changed src/app.rs, README.md, src/relay.rs and 2 more files."
        );
    }

    #[test]
    fn upstream_and_turn_notes() {
        let peers = [peer("a", "/r", "/r", false), peer("b", "/r", "/r", true), peer("c", "/r", "/r/w", false)];
        let change = Change::Advanced { count: 1, subjects: vec!["Show diffs (#41)".into()], files: vec![], more_files: 0 };
        let out = route_upstream(&peers, Path::new("/r"), &head("origin/main", "abc"), &change);
        assert_eq!(out.len(), 3);
        assert!(out[0].text.starts_with("origin/main has 1 new commit, so something was merged: “Show diffs (#41)”."), "{}", out[0].text);

        let out = route_turn(&peers, "a", "Done.\n\n  I renamed `poll`   to `tick`.");
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].to, "b");
        assert!(out[0].text.ends_with("It ended with: “Done. I renamed `poll` to `tick`.”"), "{}", out[0].text);
        assert!(route_turn(&peers, "a", "  \n").is_empty());
        assert!(route_turn(&peers, "nobody", "hi").is_empty());
        let long = "word ".repeat(200);
        let note = turn_note("x", &long).unwrap();
        assert!(note.ends_with("…”") && note.chars().count() < MAX_MESSAGE + 120);
    }

    #[test]
    fn inbox_file_comes_and_goes() {
        let dir = std::env::temp_dir().join(format!("huckit-relay-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = inbox_path(&dir, "t");
        let mut boxes = Inboxes::new(dir.clone());
        boxes.push("t", "first".into());
        boxes.sync();
        let read = || serde_json::from_str::<String>(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let text = read();
        assert!(text.starts_with(INBOX_INTRO) && text.ends_with("· first"), "{text}");

        // A second note rewrites the file with both.
        boxes.push("t", "second".into());
        boxes.sync();
        assert!(read().contains("· first\n- ") && read().ends_with("· second"));

        // The hook takes the file: those notes are delivered.
        std::fs::rename(&path, dir.join("taken")).unwrap();
        boxes.sync();
        assert_eq!(boxes.waiting("t"), 0);
        assert!(!path.exists());
        boxes.push("t", "third".into());
        boxes.sync();
        assert!(!read().contains("first") && read().ends_with("· third"));

        // Too many: the oldest go.
        for i in 0..MAX_NOTES + 2 {
            boxes.push("t", format!("n{i}"));
        }
        assert_eq!(boxes.waiting("t"), MAX_NOTES);
        let taken = boxes.take("t");
        assert_eq!(taken.len(), MAX_NOTES);
        assert_eq!(taken.last().unwrap().text, format!("n{}", MAX_NOTES + 1));
        assert!(!path.exists());
        assert!(wake_prompt(&taken).starts_with(WAKE_INTRO) && wake_prompt(&taken).ends_with(WAKE_ASK));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The real thing in a scratch repo: a commit, a switch, a reset.
    #[test]
    fn scan_sees_commits_switches_and_resets() {
        let dir = std::env::temp_dir().join(format!("huckit-relay-git-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let run = |args: &[&str]| {
            let ok = Command::new("git")
                .arg("-C")
                .arg(&dir)
                .args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"])
                .args(args)
                .output()
                .unwrap()
                .status
                .success();
            assert!(ok, "git {args:?}");
        };
        run(&["init", "-q", "-b", "main"]);
        std::fs::write(dir.join("a.txt"), "1").unwrap();
        run(&["add", "."]);
        run(&["commit", "-q", "-m", "one"]);

        let first = scan(vec![(dir.clone(), None)], vec![]);
        let (_, h1, c) = &first.heads[0];
        assert_eq!(c, &None);
        let h1 = h1.clone().unwrap();
        assert_eq!((h1.branch.as_str(), h1.subject.as_str()), ("main", "one"));

        std::fs::write(dir.join("b.txt"), "2").unwrap();
        run(&["add", "."]);
        run(&["commit", "-q", "-m", "two"]);
        let (_, h2, c) = scan(vec![(dir.clone(), Some(h1.clone()))], vec![]).heads.remove(0);
        assert_eq!(c, Some(Change::Advanced { count: 1, subjects: vec!["two".into()], files: vec!["b.txt".into()], more_files: 0 }));

        run(&["commit", "-q", "--amend", "-m", "two, again"]);
        let (_, h2, c) = scan(vec![(dir.clone(), h2)], vec![]).heads.remove(0);
        assert_eq!(c, Some(Change::Amended));

        run(&["reset", "-q", "--hard", &h1.sha]);
        run(&["commit", "-q", "--allow-empty", "-m", "three"]);
        run(&["commit", "-q", "--allow-empty", "-m", "four"]);
        let (_, h3, c) = scan(vec![(dir.clone(), h2)], vec![]).heads.remove(0);
        assert_eq!(c, Some(Change::Rewritten));

        run(&["checkout", "-q", "-b", "fix"]);
        let (_, h4, c) = scan(vec![(dir.clone(), h3.clone())], vec![]).heads.remove(0);
        assert_eq!(c, Some(Change::Switched { from: "main".into() }));

        // Detached, as mid-rebase: no news, and the last branch is kept.
        run(&["checkout", "-q", "--detach"]);
        let (_, h5, c) = scan(vec![(dir.clone(), h4.clone())], vec![]).heads.remove(0);
        assert_eq!((c, h5), (None, h4));

        // No remote: nothing to say about one.
        let up = scan(vec![], vec![(dir.clone(), None)]);
        assert_eq!(up.upstreams[0].1, None);
        let _ = std::fs::remove_dir_all(dir);
    }
}
