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
}

fn yes() -> bool {
    true
}

/// Where state, hook files and debug snapshots live. `NU_SHELL_DATA_DIR`
/// moves it, so a test copy can run beside the one you're using.
pub fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("NU_SHELL_DATA_DIR").filter(|d| !d.is_empty()) {
        return PathBuf::from(dir);
    }
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/tmp"));
    if cfg!(target_os = "macos") {
        home.join("Library/Application Support/nu-shell")
    } else {
        home.join(".local/state/nu-shell")
    }
}

fn state_file() -> PathBuf {
    data_dir().join("state.json")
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

/// `~/Work/nu-shell` instead of `/Users/me/Work/nu-shell`.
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
    fn group_root_finds_repo() {
        let base = std::env::temp_dir().join(format!("nu-shell-group-{}", uuid::Uuid::new_v4()));
        let nested = base.join("repo/app/routes");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::create_dir_all(base.join("repo/.git")).unwrap();
        assert_eq!(group_root(&nested), base.join("repo"));
        let plain = base.join("plain");
        std::fs::create_dir_all(&plain).unwrap();
        assert_eq!(group_root(&plain), plain);
        let _ = std::fs::remove_dir_all(base);
    }
}
