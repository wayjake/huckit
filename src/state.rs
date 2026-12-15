//! What survives a restart: the open tabs, and which Claude session each one
//! was running.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Default, Debug)]
pub struct Saved {
    pub tabs: Vec<SavedTab>,
    pub active: Option<usize>,
    #[serde(default)]
    pub show_prompts: bool,
    /// The first-run intro has been dismissed. Missing in older state files,
    /// so they count as not seen and get the intro once.
    #[serde(default)]
    pub intro_seen: bool,
    /// Folders collapsed in the sidebar, by path.
    #[serde(default)]
    pub collapsed_folders: Vec<PathBuf>,
    /// The sidebar's width in points, as last dragged.
    #[serde(default)]
    pub sidebar_width: Option<f32>,
    /// Look for new releases on GitHub. None (an older state file) means yes.
    #[serde(default)]
    pub check_updates: Option<bool>,
    /// Folders tabs were opened in or moved to, most recent first. The ⌘N
    /// picker lists them.
    #[serde(default)]
    pub recent_folders: Vec<PathBuf>,
    /// The editor's keys. None until you've been asked, in the intro.
    #[serde(default)]
    pub keymap: Option<Keymap>,
    /// The terminal's font size in points (⌘= / ⌘- over the terminal).
    #[serde(default)]
    pub font_size: Option<f32>,
    /// How much bigger the sidebar is drawn than normal, 1.0 being normal
    /// (⌘= / ⌘- over the sidebar).
    #[serde(default)]
    pub sidebar_zoom: Option<f32>,
    /// The same for the ⌘P panel.
    #[serde(default)]
    pub prompts_zoom: Option<f32>,
    /// The version whose What's new was last shown. A different one (an
    /// update, or a first install) shows it again.
    #[serde(default)]
    pub seen_version: Option<String>,
    /// Open the overview after a while with no input. None (an older state
    /// file) means yes.
    #[serde(default)]
    pub idle_overview: Option<bool>,
    /// The fleet panel at the bottom of the sidebar is folded down to its
    /// header.
    #[serde(default)]
    pub fleet_folded: bool,
    /// Desk mode (⌘\): no sidebar, and the pane drawn as a window.
    #[serde(default)]
    pub desk: bool,
    /// You said no to adding our hooks to Claude's own settings, so the fleet
    /// panel doesn't ask again. Preferences can still add them.
    #[serde(default)]
    pub user_hooks_declined: bool,
    /// Minutes with no input before the overview opens. None means
    /// `overview::IDLE_MINUTES`.
    #[serde(default)]
    pub idle_minutes: Option<u32>,
    /// Caps Lock is Esc while an editor tab has the keyboard. None (an
    /// older state file) means yes.
    #[serde(default)]
    pub caps_esc: Option<bool>,
    /// System, Dark or Light. None (an older state file) means System.
    #[serde(default)]
    pub appearance: Option<Appearance>,
    /// Where ⌘⇧T opens a shell, and the first tab when Huckit isn't started
    /// from a folder. None means your home folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_folder: Option<PathBuf>,
    /// Pass news between the Claude sessions in a repo (`relay`). None (an
    /// older state file) means yes.
    #[serde(default)]
    pub session_news: Option<bool>,
    /// Whether the window was drawn light when this was saved. The editor (a
    /// separate process) can't see macOS's setting through the terminal, so
    /// on System it goes by this.
    #[serde(default)]
    pub light: bool,
    /// List the Claude sessions on your other Macs (`sync`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sync: bool,
    /// The folder the Macs share for it. None means iCloud Drive's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sync_folder: Option<PathBuf>,
    /// This Mac's ID there, made the first time sync is turned on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sync_device: Option<String>,
}

/// Light or dark, or whichever macOS is using.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    #[default]
    System,
    Dark,
    Light,
}

impl Appearance {
    pub const ALL: [Appearance; 3] = [Appearance::System, Appearance::Dark, Appearance::Light];

    pub fn label(self) -> &'static str {
        match self {
            Appearance::System => "System",
            Appearance::Dark => "Dark",
            Appearance::Light => "Light",
        }
    }
}

/// How the editor (`huckit edit`) takes keys: like most Mac editors, or vim.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum Keymap {
    #[default]
    Standard,
    Vim,
}

impl Keymap {
    pub fn label(self) -> &'static str {
        match self {
            Keymap::Standard => "Standard",
            Keymap::Vim => "Vim",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct SavedTab {
    pub cwd: PathBuf,
    /// Set when Claude was running in the tab at save time. It is resumed on
    /// the next launch.
    #[serde(default)]
    pub claude_session: Option<String>,
    #[serde(default)]
    pub transcript: Option<PathBuf>,
    #[serde(default)]
    pub forked_from: Option<String>,
    /// When the fork was made; earlier prompts came from the parent.
    #[serde(default)]
    pub forked_at: Option<String>,
    /// Whether the sidebar lists this tab's prompts under it.
    #[serde(default = "yes")]
    pub expanded: bool,
    /// The tab was running the editor, which starts again on the next launch.
    #[serde(default)]
    pub editor: bool,
    /// That editor was showing changes (`huckit edit --diff`).
    #[serde(default)]
    pub review: bool,
    /// Those were the changes since the last commit (`--diff=HEAD`), not
    /// since the branch it came from.
    #[serde(default)]
    pub review_head: bool,
    /// A name you gave the tab, shown instead of the one it would get.
    #[serde(default)]
    pub name: Option<String>,
    /// Claude was mid-turn (working, or asking permission), so quitting
    /// stopped it. The resumed Claude is told to carry on.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mid_turn: bool,
    /// The tool it was running then, described ("bash · npm test").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub running: Option<String>,
    /// Background work that quitting stopped, described the same way.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stopped: Vec<String>,
}

fn yes() -> bool {
    true
}

const DATA_DIR_ENV: &str = "HUCKIT_DATA_DIR";

/// A test copy is running with its own data folder (`HUCKIT_DATA_DIR`).
pub fn custom_data_dir() -> bool {
    std::env::var_os(DATA_DIR_ENV).is_some_and(|d| !d.is_empty())
}

/// Where state, hook files and debug snapshots live. `HUCKIT_DATA_DIR`
/// moves it, so a test copy can run beside the one you're using.
pub fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os(DATA_DIR_ENV).filter(|d| !d.is_empty()) {
        return PathBuf::from(dir);
    }
    default_data_dir("Huckit", "huckit")
}

/// The data folder under this platform's convention: `mac_name` in
/// Application Support on macOS, `name` in `~/.local/state` elsewhere.
fn default_data_dir(mac_name: &str, name: &str) -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/tmp"));
    if cfg!(target_os = "macos") {
        home.join("Library/Application Support").join(mac_name)
    } else {
        home.join(".local/state").join(name)
    }
}

/// Huckit was called nu-shell through 0.1.0-alpha.4. On the first launch after
/// that, copy the old data folder over so the tabs come back. It's a copy,
/// not a move: the old app may still be running, with its Claude sessions'
/// hooks writing into that folder. A test copy (`HUCKIT_DATA_DIR`) never
/// migrates.
pub fn migrate_from_nu_shell() {
    if std::env::var_os(DATA_DIR_ENV).is_some_and(|d| !d.is_empty()) {
        return;
    }
    let (old, new) = (default_data_dir("nu-shell", "nu-shell"), data_dir());
    if let Err(err) = copy_data_dir(&old, &new) {
        eprintln!("huckit: couldn't copy {} to {}: {err}", old.display(), new.display());
    }
}

/// Copies `old` to `new` unless `new` already exists or `old` doesn't.
/// Returns whether it copied. The copy is built beside `new` and renamed into
/// place, so a failure halfway leaves no half-filled `new` behind.
fn copy_data_dir(old: &Path, new: &Path) -> std::io::Result<bool> {
    if new.exists() || !old.is_dir() {
        return Ok(false);
    }
    let Some(name) = new.file_name() else { return Ok(false) };
    let mut tmp_name = name.to_os_string();
    tmp_name.push(format!(".migrating-{}", std::process::id()));
    let tmp = new.with_file_name(tmp_name);
    let _ = std::fs::remove_dir_all(&tmp);
    let copied = copy_tree(old, &tmp).and_then(|()| std::fs::rename(&tmp, new));
    if copied.is_err() {
        let _ = std::fs::remove_dir_all(&tmp);
    }
    copied.map(|()| true)
}

fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let name = entry.file_name();
        // Debug requests left over for the old app, and its last update
        // failure, mean nothing to the new one.
        let skip = name.to_string_lossy().ends_with(".request") || name == "update-failed.txt";
        let kind = entry.file_type()?;
        if skip {
            continue;
        } else if kind.is_dir() {
            copy_tree(&entry.path(), &to.join(&name))?;
        } else if kind.is_file() {
            std::fs::copy(entry.path(), to.join(&name))?;
        }
    }
    Ok(())
}

fn state_file() -> PathBuf {
    data_dir().join("state.json")
}

/// The editor's keymap and whether to draw light, read on their own so the
/// editor (a separate process) doesn't need the rest of the state. Also
/// returns the file's modification time, so the editor can tell when to read
/// it again.
pub fn load_editor_prefs() -> (Keymap, bool, Option<std::time::SystemTime>) {
    #[derive(Deserialize)]
    struct Only {
        #[serde(default)]
        keymap: Option<Keymap>,
        #[serde(default)]
        light: bool,
    }
    let path = state_file();
    let modified = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
    let only = std::fs::read_to_string(&path).ok().and_then(|s| serde_json::from_str::<Only>(&s).ok());
    let keymap = only.as_ref().and_then(|o| o.keymap).unwrap_or_default();
    let light = only.is_some_and(|o| o.light);
    (keymap, light, modified)
}

pub fn state_modified() -> Option<std::time::SystemTime> {
    std::fs::metadata(state_file()).and_then(|m| m.modified()).ok()
}

pub fn load() -> Saved {
    std::fs::read_to_string(state_file())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save(saved: &Saved) {
    let path = state_file();
    let Some(dir) = path.parent() else { return };
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    let tmp = path.with_extension("json.tmp");
    if let Ok(json) = serde_json::to_string_pretty(saved)
        && std::fs::write(&tmp, json).is_ok()
    {
        let _ = std::fs::rename(tmp, path);
    }
}

/// The folder a tab belongs to: the git repo it's in, or else its cwd.
/// `cd app/routes` inside a project keeps the tab in the project's group.
pub fn group_root(cwd: &Path) -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    for dir in cwd.ancestors() {
        if Some(dir) == home.as_deref() {
            break;
        }
        if dir.join(".git").exists() {
            return dir.to_path_buf();
        }
    }
    cwd.to_path_buf()
}

/// A path as typed: `~` and `~/x` are under your home folder. Leading and
/// trailing spaces are dropped.
pub fn expand_tilde(text: &str) -> PathBuf {
    let text = text.trim();
    let home = || std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| "/".into());
    if text == "~" {
        home()
    } else if let Some(rest) = text.strip_prefix("~/") {
        home().join(rest)
    } else {
        PathBuf::from(text)
    }
}

/// `~/Work/huckit` instead of `/Users/me/Work/huckit`.
pub fn tildify(path: &Path) -> String {
    if let Some(home) = std::env::var_os("HOME")
        && let Ok(rest) = path.strip_prefix(&home)
    {
        return if rest.as_os_str().is_empty() {
            "~".into()
        } else {
            format!("~/{}", rest.display())
        };
    }
    path.display().to_string()
}

pub fn folder_name(path: &Path) -> String {
    match path.file_name() {
        Some(name) => name.to_string_lossy().into_owned(),
        None => tildify(path),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keymap_in_state_file() {
        let saved: Saved = serde_json::from_str(r#"{"tabs":[],"keymap":"vim"}"#).unwrap();
        assert_eq!(saved.keymap, Some(Keymap::Vim));
        let old: Saved = serde_json::from_str(r#"{"tabs":[],"intro_seen":true}"#).unwrap();
        assert_eq!(old.keymap, None);
        let json = serde_json::to_string(&Saved { keymap: Some(Keymap::Standard), ..Default::default() }).unwrap();
        assert!(json.contains(r#""keymap":"standard""#), "{json}");
    }

    #[test]
    fn appearance_in_state_file() {
        let saved: Saved = serde_json::from_str(r#"{"tabs":[],"appearance":"light","light":true}"#).unwrap();
        assert_eq!(saved.appearance, Some(Appearance::Light));
        assert!(saved.light);
        // An older file follows macOS, and the editor draws dark until told.
        let old: Saved = serde_json::from_str(r#"{"tabs":[]}"#).unwrap();
        assert_eq!(old.appearance.unwrap_or_default(), Appearance::System);
        assert!(!old.light);
        let json = serde_json::to_string(&Saved { appearance: Some(Appearance::Dark), ..Default::default() }).unwrap();
        assert!(json.contains(r#""appearance":"dark""#), "{json}");
    }

    #[test]
    fn group_root_finds_repo() {
        let base = std::env::temp_dir().join(format!("huckit-group-{}", uuid::Uuid::new_v4()));
        let nested = base.join("repo/app/routes");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::create_dir_all(base.join("repo/.git")).unwrap();
        assert_eq!(group_root(&nested), base.join("repo"));
        let plain = base.join("plain");
        std::fs::create_dir_all(&plain).unwrap();
        assert_eq!(group_root(&plain), plain);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn copies_old_data_dir_once() {
        let base = std::env::temp_dir().join(format!("huckit-migrate-{}", uuid::Uuid::new_v4()));
        let (old, new) = (base.join("nu-shell"), base.join("Huckit"));
        std::fs::create_dir_all(old.join("hooks")).unwrap();
        std::fs::write(old.join("state.json"), "{\"tabs\":[]}").unwrap();
        std::fs::write(old.join("hooks/tab.Stop.json"), "{}").unwrap();
        std::fs::write(old.join("snapshot.request"), "").unwrap();
        std::fs::write(old.join("update-failed.txt"), "boom").unwrap();

        assert!(copy_data_dir(&old, &new).unwrap());
        assert_eq!(std::fs::read_to_string(new.join("state.json")).unwrap(), "{\"tabs\":[]}");
        assert!(new.join("hooks/tab.Stop.json").exists());
        assert!(!new.join("snapshot.request").exists());
        assert!(!new.join("update-failed.txt").exists());
        assert!(old.join("state.json").exists(), "the old folder stays");
        let leftovers: Vec<_> = std::fs::read_dir(&base).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(leftovers.len(), 2, "{leftovers:?}");

        // Once the new folder exists, it's left alone.
        std::fs::write(old.join("state.json"), "changed").unwrap();
        assert!(!copy_data_dir(&old, &new).unwrap());
        assert_eq!(std::fs::read_to_string(new.join("state.json")).unwrap(), "{\"tabs\":[]}");

        // Nothing to copy from.
        assert!(!copy_data_dir(&base.join("missing"), &base.join("other")).unwrap());
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn start_folder_in_state_file() {
        let old: Saved = serde_json::from_str(r#"{"tabs":[]}"#).unwrap();
        assert_eq!(old.start_folder, None);
        let json = serde_json::to_string(&Saved { start_folder: Some("/Users/me/Work".into()), ..Default::default() }).unwrap();
        let back: Saved = serde_json::from_str(&json).unwrap();
        assert_eq!(back.start_folder, Some(PathBuf::from("/Users/me/Work")));
    }

    #[test]
    fn tilde_expands() {
        let home = PathBuf::from(std::env::var_os("HOME").unwrap());
        assert_eq!(expand_tilde("~"), home);
        assert_eq!(expand_tilde(" ~/Work "), home.join("Work"));
        assert_eq!(expand_tilde("/tmp"), PathBuf::from("/tmp"));
    }
}
