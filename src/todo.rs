//! To-dos: things you mean to come back to, in a project or in one Claude
//! session there.
//!
//! A to-do belongs to a sidebar folder (`folder`, a repo or plain folder).
//! It can also belong to a Claude session, by its ID, and then it's listed
//! under that session's tab. The ID survives a restart; `/clear` starts a new
//! one, and `relink` moves the session's to-dos over to it. When the tab
//! closes, the to-do stays in the folder and can resume the session.
//!
//! They live in `<data dir>/todos.json`, apart from `state.json`, so that an
//! older build sharing the data folder, which rewrites `state.json` without
//! the fields it doesn't know, can't lose them.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Todo {
    pub id: String,
    /// The sidebar folder it's listed in.
    pub folder: PathBuf,
    pub text: String,
    /// When it was added, in seconds since 1970.
    pub created: u64,
    /// When it was checked off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done: Option<u64>,
    /// The Claude session it's about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    /// Where that session was working, to resume it there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<PathBuf>,
}

impl Todo {
    pub fn is_open(&self) -> bool {
        self.done.is_none()
    }
}

#[derive(Serialize, Deserialize, Default, Debug)]
struct File {
    todos: Vec<Todo>,
}

pub struct Todos {
    pub items: Vec<Todo>,
    path: Option<PathBuf>,
}

pub fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// One line, its runs of spaces made single.
pub fn clean(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl Todos {
    /// The list in the data folder.
    pub fn load() -> Todos {
        Todos::load_from(crate::state::data_dir().join("todos.json"))
    }

    pub fn load_from(path: PathBuf) -> Todos {
        let items = std::fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str::<File>(&s).ok())
            .map(|f| f.todos)
            .unwrap_or_default();
        Todos { items, path: Some(path) }
    }

    /// A list that's never written, for tests.
    #[cfg(test)]
    pub fn in_memory() -> Todos {
        Todos { items: Vec::new(), path: None }
    }

    /// Written beside the file and renamed over it, so a crash halfway
    /// leaves the old list.
    pub fn save(&self) {
        let Some(path) = &self.path else { return };
        let Some(dir) = path.parent() else { return };
        if std::fs::create_dir_all(dir).is_err() {
            return;
        }
        let tmp = path.with_extension("json.tmp");
        let file = File { todos: self.items.clone() };
        if let Ok(json) = serde_json::to_string_pretty(&file)
            && std::fs::write(&tmp, json).is_ok()
        {
            let _ = std::fs::rename(tmp, path);
        }
    }

    pub fn get(&self, id: &str) -> Option<&Todo> {
        self.items.iter().find(|t| t.id == id)
    }

    fn get_mut(&mut self, id: &str) -> Option<&mut Todo> {
        self.items.iter_mut().find(|t| t.id == id)
    }

    /// Adds one, at the end. `session` is the Claude session it's about and
    /// where that runs. Returns its ID, or None for empty text.
    pub fn add(&mut self, folder: &Path, text: &str, session: Option<(String, PathBuf)>) -> Option<String> {
        let text = clean(text);
        if text.is_empty() {
            return None;
        }
        let id = uuid::Uuid::new_v4().to_string();
        let (session, cwd) = session.map_or((None, None), |(s, c)| (Some(s), Some(c)));
        self.items.push(Todo { id: id.clone(), folder: folder.to_path_buf(), text, created: now_secs(), done: None, session, cwd });
        Some(id)
    }

    /// New text. Empty text leaves it as it was.
    pub fn edit(&mut self, id: &str, text: &str) -> bool {
        let text = clean(text);
        match self.get_mut(id) {
            Some(t) if !text.is_empty() && t.text != text => {
                t.text = text;
                true
            }
            _ => false,
        }
    }

    pub fn set_done(&mut self, id: &str, done: bool) -> bool {
        let Some(t) = self.get_mut(id) else { return false };
        if t.is_open() == done {
            t.done = done.then(now_secs);
            return true;
        }
        false
    }

    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.items.len();
        self.items.retain(|t| t.id != id);
        self.items.len() != before
    }

    /// Ties it to a session (`Some`), or makes it the folder's (`None`).
    pub fn link(&mut self, id: &str, session: Option<(String, PathBuf)>) -> bool {
        let Some(t) = self.get_mut(id) else { return false };
        (t.session, t.cwd) = session.map_or((None, None), |(s, c)| (Some(s), Some(c)));
        true
    }

    /// A session's ID changed (`/clear`): its to-dos go with it.
    pub fn relink(&mut self, old: &str, new: &str) -> bool {
        let mut changed = false;
        for t in self.items.iter_mut().filter(|t| t.session.as_deref() == Some(old)) {
            t.session = Some(new.to_string());
            changed = true;
        }
        changed
    }

    /// Keeps a session's to-dos with its tab: in the folder the tab is in
    /// now, and where Claude is working, to resume it there later.
    pub fn follow(&mut self, session: &str, folder: &Path, cwd: &Path) -> bool {
        let mut changed = false;
        for t in self.items.iter_mut().filter(|t| t.session.as_deref() == Some(session)) {
            if t.folder != folder || t.cwd.as_deref() != Some(cwd) {
                t.folder = folder.to_path_buf();
                t.cwd = Some(cwd.to_path_buf());
                changed = true;
            }
        }
        changed
    }

    /// The open to-dos about a session, oldest first.
    pub fn for_session<'a>(&'a self, session: &'a str) -> impl Iterator<Item = &'a Todo> + 'a {
        self.items.iter().filter(move |t| t.is_open() && t.session.as_deref() == Some(session))
    }

    /// The open to-dos listed in the folder itself rather than under a tab:
    /// the folder's own, and those whose session has no tab open.
    pub fn in_folder<'a>(&'a self, folder: &'a Path, open_session: impl Fn(&str) -> bool + 'a) -> impl Iterator<Item = &'a Todo> + 'a {
        self.items
            .iter()
            .filter(move |t| t.is_open() && t.folder == folder && !t.session.as_deref().is_some_and(&open_session))
    }

    /// What was checked off in a folder, the latest first.
    pub fn done_in(&self, folder: &Path) -> Vec<&Todo> {
        let mut list: Vec<&Todo> = self.items.iter().filter(|t| !t.is_open() && t.folder == folder).collect();
        list.sort_by_key(|t| std::cmp::Reverse(t.done));
        list
    }

    pub fn clear_done(&mut self, folder: &Path) -> bool {
        let before = self.items.len();
        self.items.retain(|t| t.is_open() || t.folder != folder);
        self.items.len() != before
    }

    pub fn open_count(&self) -> usize {
        self.items.iter().filter(|t| t.is_open()).count()
    }

    /// Folders with something still to do, in the order their first open
    /// to-do was added.
    pub fn open_folders(&self) -> Vec<PathBuf> {
        let mut folders: Vec<PathBuf> = Vec::new();
        for t in self.items.iter().filter(|t| t.is_open()) {
            if !folders.contains(&t.folder) {
                folders.push(t.folder.clone());
            }
        }
        folders
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(id: &str) -> Option<(String, PathBuf)> {
        Some((id.to_string(), PathBuf::from("/r/wt")))
    }

    #[test]
    fn add_cleans_text_and_skips_empty() {
        let mut list = Todos::in_memory();
        assert_eq!(list.add(Path::new("/r"), "  \n ", None), None);
        let id = list.add(Path::new("/r"), "  test  on the\nlaptop ", None).unwrap();
        assert_eq!(list.get(&id).unwrap().text, "test on the laptop");
        assert!(!list.edit(&id, "   "));
        assert!(list.edit(&id, "test on both Macs"));
        assert_eq!(list.get(&id).unwrap().text, "test on both Macs");
    }

    #[test]
    fn session_todos_sit_under_the_tab_until_it_closes() {
        let mut list = Todos::in_memory();
        let folder = Path::new("/r");
        let own = list.add(folder, "site screenshots", None).unwrap();
        let tied = list.add(folder, "retry the detach", session("A")).unwrap();
        let open = |s: &str| s == "A";
        assert_eq!(list.for_session("A").map(|t| t.id.clone()).collect::<Vec<_>>(), [tied.clone()]);
        assert_eq!(list.in_folder(folder, open).map(|t| t.id.clone()).collect::<Vec<_>>(), [own.clone()]);
        // The tab closed: the folder lists it, to resume.
        let closed = |_: &str| false;
        assert_eq!(list.in_folder(folder, closed).count(), 2);
        assert!(list.in_folder(Path::new("/other"), closed).next().is_none());
    }

    #[test]
    fn clear_moves_todos_to_the_new_session() {
        let mut list = Todos::in_memory();
        let id = list.add(Path::new("/r"), "x", session("A")).unwrap();
        list.add(Path::new("/r"), "y", session("B")).unwrap();
        assert!(list.relink("A", "C"));
        assert!(!list.relink("A", "C"));
        assert_eq!(list.get(&id).unwrap().session.as_deref(), Some("C"));
        assert_eq!(list.for_session("B").count(), 1);
    }

    #[test]
    fn follow_tracks_the_tab() {
        let mut list = Todos::in_memory();
        let id = list.add(Path::new("/r"), "x", session("A")).unwrap();
        assert!(!list.follow("A", Path::new("/r"), Path::new("/r/wt")));
        assert!(list.follow("A", Path::new("/s"), Path::new("/s")));
        let t = list.get(&id).unwrap();
        assert_eq!((t.folder.as_path(), t.cwd.as_deref()), (Path::new("/s"), Some(Path::new("/s"))));
    }

    #[test]
    fn done_leaves_the_lists_and_comes_back() {
        let mut list = Todos::in_memory();
        let folder = Path::new("/r");
        let a = list.add(folder, "a", None).unwrap();
        let b = list.add(folder, "b", session("A")).unwrap();
        assert!(list.set_done(&a, true));
        assert!(!list.set_done(&a, true));
        assert!(list.set_done(&b, true));
        assert_eq!(list.open_count(), 0);
        assert!(list.open_folders().is_empty());
        assert_eq!(list.for_session("A").count(), 0);
        assert_eq!(list.done_in(folder).len(), 2);
        assert!(list.set_done(&a, false));
        assert_eq!(list.open_folders(), [PathBuf::from("/r")]);
        assert!(list.clear_done(folder));
        assert_eq!(list.items.len(), 1);
        assert!(list.remove(&a));
        assert!(list.items.is_empty());
    }

    #[test]
    fn link_and_unlink() {
        let mut list = Todos::in_memory();
        let id = list.add(Path::new("/r"), "x", None).unwrap();
        assert!(list.link(&id, session("A")));
        assert_eq!(list.for_session("A").count(), 1);
        assert!(list.link(&id, None));
        let t = list.get(&id).unwrap();
        assert_eq!((t.session.as_deref(), t.cwd.as_deref()), (None, None));
    }

    #[test]
    fn saves_and_loads() {
        let dir = std::env::temp_dir().join(format!("huckit-todos-{}", uuid::Uuid::new_v4()));
        let path = dir.join("todos.json");
        let mut list = Todos::load_from(path.clone());
        assert!(list.items.is_empty());
        let id = list.add(Path::new("/r"), "x", session("A")).unwrap();
        list.save();
        let again = Todos::load_from(path);
        assert_eq!(again.items, list.items);
        assert_eq!(again.get(&id).unwrap().session.as_deref(), Some("A"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
