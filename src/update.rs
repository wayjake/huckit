//! Updates from GitHub releases, downloaded in the background and installed
//! when Huckit quits.
//!
//! A background check reads the repo's tags, picks the newest version above
//! this build (pre-releases included, since every build so far is one), and
//! reads that tag's release for its disk image. GitHub's anonymous releases
//! list can lag far behind (alpha.2 was missing from it an hour after it was
//! published), while the tags and the lookup by tag are current. Installing downloads its disk image, checks it against the
//! SHA-256 GitHub reports, and copies the app next to the running one. A
//! small helper script then waits for Huckit to quit and swaps the bundles.
//!
//! With automatic updates on (the default), a release found is downloaded
//! and checked straight away, and the swap happens whenever you next quit, so
//! the next launch is the new version. "Restart now" does it at once and
//! reopens the app; so does "Update and restart" with automatic updates off.
//! Quitting saves the tabs, so they come back either way. Huckit never
//! restarts by itself, since that would stop whatever Claude is doing.
//!
//! Everything goes through tools macOS ships (`curl`, `shasum`, `hdiutil`,
//! `ditto`, `codesign`), so there is no HTTP or TLS crate to carry. `curl`
//! doesn't mark what it downloads as quarantined, so the new app opens without
//! the Gatekeeper prompt the first install needed.

use std::cmp::Ordering;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use serde_json::Value;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const RELEASES_PAGE: &str = "https://github.com/wayjake/huckit/releases";
const API: &str = "https://api.github.com/repos/wayjake/huckit";
/// Replaces the API base above, such as with a `file://` folder for tests that
/// holds `tags` and `releases/tags/<tag>`.
pub const URL_ENV: &str = "HUCKIT_UPDATE_URL";
/// Passed on to the relaunched app, so a test copy stays a test copy.
const KEEP_ENV: [&str; 4] = ["HUCKIT_DATA_DIR", URL_ENV, "DISABLE_AUTO_UPDATE", crate::BACKGROUND_ENV];

const FIRST_CHECK_AFTER: Duration = Duration::from_secs(8);
/// Each check asks GitHub twice; anonymous calls are limited to 60 an hour.
const CHECK_EVERY: Duration = Duration::from_secs(60 * 60);
/// Coming back to the window checks again if the last check is this old.
const RECHECK_ON_FOCUS: Duration = Duration::from_secs(15 * 60);

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    /// The release's page on GitHub.
    pub page: String,
    pub dmg_url: String,
    /// `sha256:<hex>`, as GitHub reports it for the asset.
    pub digest: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    Idle,
    Checking,
    Available(Release),
    Downloading(Release),
    /// Downloaded and checked, waiting next to the app for Huckit to quit.
    Ready(Release),
    Failed { release: Option<Release>, message: String },
}

/// What the app should do after a tick.
pub enum Event {
    Toast(String),
    /// The new app is staged; quit so the helper can swap it in.
    Restart,
}

enum Msg {
    Checked(Result<Option<Release>, String>),
    /// A background download finished: where the new app is staged.
    Staged(Release, Result<PathBuf, String>),
    Installed(Result<(), String>),
}

pub struct Updater {
    pub phase: Phase,
    /// "Later" on this version hides the offer until a newer one appears or
    /// the app restarts.
    pub dismissed: Option<String>,
    rx: Option<Receiver<Msg>>,
    next_check: Instant,
    last_check: Option<Instant>,
    manual: bool,
    /// The new app, downloaded and checked, waiting to be swapped in.
    staged: Option<PathBuf>,
    /// The helper that swaps it in is running; it waits for us to exit.
    swapping: bool,
}

impl Updater {
    pub fn new() -> Updater {
        // The helper leaves a note when it couldn't swap the app, and has
        // reopened the old one.
        let report = report_path();
        let phase = match std::fs::read_to_string(&report) {
            Ok(err) => {
                let _ = std::fs::remove_file(&report);
                Phase::Failed {
                    release: None,
                    // mv says "rename <from> to <to>: <reason>"; the reason is enough.
                    message: format!(
                        "The app couldn't be replaced ({}). Download the new version and drag it to Applications instead",
                        err.trim().rsplit(": ").next().unwrap_or("unknown error")
                    ),
                }
            }
            Err(_) => Phase::Idle,
        };
        Updater {
            phase,
            dismissed: None,
            rx: None,
            next_check: Instant::now() + FIRST_CHECK_AFTER,
            last_check: None,
            manual: false,
            staged: None,
            swapping: false,
        }
    }

    /// The window came back to the front: check soon, if it's been a while.
    pub fn nudge(&mut self) {
        if self.last_check.is_some_and(|t| t.elapsed() >= RECHECK_ON_FOCUS) {
            self.next_check = self.next_check.min(Instant::now());
        }
    }

    /// Automatic checks only make sense for an installed app (or a test
    /// pointed at its own releases list), not a `cargo run` build.
    pub fn auto_checks_apply() -> bool {
        bundle_path().is_some() || std::env::var_os(URL_ENV).is_some()
    }

    /// Picks up finished background work, and starts a scheduled check.
    pub fn tick(&mut self, auto: bool) -> Vec<Event> {
        let mut events = Vec::new();
        if let Some(msg) = self.rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.rx = None;
            match msg {
                // Already waiting to install this one.
                Msg::Checked(Ok(Some(release))) if matches!(&self.phase, Phase::Ready(r) if *r == release) => {}
                // Fetch it now, so it's ready to install on quit.
                Msg::Checked(Ok(Some(release))) if auto && installable_bundle().is_ok() => {
                    self.start_download(release);
                    return events;
                }
                Msg::Checked(Ok(Some(release))) => self.phase = Phase::Available(release),
                Msg::Checked(Ok(None)) => {
                    self.phase = Phase::Idle;
                    if self.manual {
                        events.push(Event::Toast(format!("Huckit {VERSION} is the latest version")));
                    }
                }
                Msg::Checked(Err(message)) => {
                    // A check that failed (offline, say) leaves an offer up.
                    if !matches!(self.phase, Phase::Available(_) | Phase::Ready(_)) {
                        self.phase = Phase::Idle;
                    }
                    if self.manual {
                        events.push(Event::Toast(format!("Couldn't check for updates: {message}")));
                    }
                }
                Msg::Staged(release, Ok(staged)) => {
                    self.staged = Some(staged);
                    self.phase = Phase::Ready(release);
                }
                // A background download that failed falls back to the offer,
                // whose button tries again. Only a check asked for says why.
                Msg::Staged(release, Err(message)) if !self.manual => {
                    eprintln!("huckit: update download failed: {message}");
                    self.phase = Phase::Available(release);
                }
                Msg::Staged(release, Err(message)) => self.phase = Phase::Failed { release: Some(release), message },
                Msg::Installed(Ok(())) => {
                    self.swapping = true;
                    events.push(Event::Restart);
                }
                Msg::Installed(Err(message)) => {
                    let release = match &self.phase {
                        Phase::Downloading(r) => Some(r.clone()),
                        _ => None,
                    };
                    self.phase = Phase::Failed { release, message };
                }
            }
            self.manual = false;
        }
        let idle = matches!(self.phase, Phase::Idle | Phase::Available(_) | Phase::Ready(_));
        if auto && idle && self.rx.is_none() && Instant::now() >= self.next_check {
            self.start_check(false);
        }
        events
    }

    pub fn check_now(&mut self) {
        if self.rx.is_none() {
            self.start_check(true);
        }
    }

    fn start_check(&mut self, manual: bool) {
        self.next_check = Instant::now() + CHECK_EVERY;
        self.last_check = Some(Instant::now());
        self.manual = manual;
        // A background check keeps showing an offer that's already up.
        if manual || !matches!(self.phase, Phase::Available(_) | Phase::Ready(_)) {
            self.phase = Phase::Checking;
        }
        let (tx, rx) = channel();
        self.rx = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Checked(check()));
        });
    }

    /// Downloads and checks `release` in the background, to install on quit.
    /// Download and stage a release without installing it: Ready once done,
    /// back to Available if that fails.
    pub fn start_download(&mut self, release: Release) {
        let Ok(bundle) = installable_bundle() else {
            self.phase = Phase::Available(release);
            return;
        };
        self.staged = None;
        self.phase = Phase::Downloading(release.clone());
        let (tx, rx) = channel();
        self.rx = Some(rx);
        std::thread::spawn(move || {
            let staged = stage(&release, &bundle);
            let _ = tx.send(Msg::Staged(release, staged));
        });
    }

    /// "Restart now": swap the downloaded app in as soon as we quit, and
    /// open it. Returns false if there's nothing to install.
    pub fn restart_now(&mut self) -> bool {
        let (Some(staged), Ok(bundle)) = (self.staged.clone(), installable_bundle()) else { return false };
        match spawn_swap(&bundle, &staged, true) {
            Ok(()) => {
                self.swapping = true;
                true
            }
            Err(message) => {
                let release = match &self.phase {
                    Phase::Ready(r) => Some(r.clone()),
                    _ => None,
                };
                self.phase = Phase::Failed { release, message };
                false
            }
        }
    }

    /// Huckit is quitting: swap in a downloaded update, without reopening.
    pub fn on_quit(&mut self) {
        if self.swapping || !matches!(self.phase, Phase::Ready(_)) {
            return;
        }
        if let (Some(staged), Ok(bundle)) = (self.staged.clone(), installable_bundle()) {
            self.swapping = spawn_swap(&bundle, &staged, false).is_ok();
        }
    }

    pub fn install(&mut self, release: Release) {
        let bundle = match installable_bundle() {
            Ok(bundle) => bundle,
            Err(message) => {
                self.phase = Phase::Failed { release: Some(release), message };
                return;
            }
        };
        self.phase = Phase::Downloading(release.clone());
        let (tx, rx) = channel();
        self.rx = Some(rx);
        std::thread::spawn(move || {
            let result = stage(&release, &bundle).and_then(|staged| {
                spawn_swap(&bundle, &staged, true).inspect_err(|_| {
                    let _ = std::fs::remove_dir_all(&staged);
                })
            });
            let _ = tx.send(Msg::Installed(result));
        });
    }

    /// The release on offer, unless the user put it off.
    pub fn offer(&self) -> Option<&Release> {
        match &self.phase {
            Phase::Available(r) if self.dismissed.as_deref() != Some(&r.version) => Some(r),
            _ => None,
        }
    }
}

// ---- checking --------------------------------------------------------------

fn check() -> Result<Option<Release>, String> {
    let base = std::env::var(URL_ENV).unwrap_or_else(|_| API.to_string());
    let current = Version::parse(VERSION).ok_or("this build's version doesn't parse")?;
    check_from(&base, &current)
}

fn check_from(base: &str, current: &Version) -> Result<Option<Release>, String> {
    let tags = fetch(&format!("{base}/tags?per_page=100"))?.ok_or("GitHub has no tags for Huckit")?;
    // A tag may have no published release yet (or only a draft); fall back
    // to the next one down.
    for tag in newer_tags(&tags, current)?.into_iter().take(3) {
        if let Some(json) = fetch(&format!("{base}/releases/tags/{tag}"))?
            && let Some(release) = parse_release(&json)
        {
            return Ok(Some(release));
        }
    }
    Ok(None)
}

/// The body at `url`, or None for a 404.
fn fetch(url: &str) -> Result<Option<String>, String> {
    // file:// ignores the query, which tests rely on.
    let url = if url.starts_with("file://") { url.split('?').next().unwrap_or(url) } else { url };
    let out = Command::new("curl")
        .args(["-sSL", "--max-time", "20", "-w", "\n%{http_code}"])
        .args(["-H", "Accept: application/vnd.github+json"])
        .args(["-H", &format!("User-Agent: huckit/{VERSION}")])
        .arg(url)
        .output()
        .map_err(|e| format!("couldn't run curl: {e}"))?;
    if !out.status.success() {
        return Err("couldn't reach GitHub".into());
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let (body, code) = text.rsplit_once('\n').unwrap_or(("", &text));
    match code.trim() {
        "404" => Ok(None),
        // 000 is what curl reports for file:// URLs.
        c if c.starts_with('2') || c == "000" => Ok(Some(body.to_string())),
        "403" | "429" => Err("GitHub is rate-limiting this network; try again later".into()),
        c => Err(format!("GitHub answered {c}")),
    }
}

/// Tags newer than `current`, newest first.
pub fn newer_tags(json: &str, current: &Version) -> Result<Vec<String>, String> {
    let list: Value = serde_json::from_str(json).map_err(|_| "GitHub's answer wasn't a list of tags")?;
    let list = list.as_array().ok_or("GitHub's answer wasn't a list of tags")?;
    let mut tags: Vec<(Version, String)> = list
        .iter()
        .filter_map(|t| t.get("name").and_then(Value::as_str))
        .filter_map(|name| Some((Version::parse(name.trim_start_matches('v'))?, name.to_string())))
        .filter(|(v, _)| v > current)
        .collect();
    tags.sort_by(|a, b| b.0.cmp(&a.0));
    Ok(tags.into_iter().map(|(_, name)| name).collect())
}

/// A published release with an arm64 disk image, from GitHub's JSON for one
/// release.
pub fn parse_release(json: &str) -> Option<Release> {
    let release: Value = serde_json::from_str(json).ok()?;
    if release.get("draft").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    let text = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).map(str::to_string);
    let version = text(&release, "tag_name")?.trim_start_matches('v').to_string();
    Version::parse(&version)?;
    let dmg = release
        .get("assets")?
        .as_array()?
        .iter()
        .find(|a| a.get("name").and_then(Value::as_str).is_some_and(|n| n.ends_with("-arm64.dmg")))?;
    Some(Release {
        version,
        page: text(&release, "html_url").unwrap_or_default(),
        dmg_url: text(dmg, "browser_download_url")?,
        digest: text(dmg, "digest"),
    })
}

/// A semver version: `0.1.0-alpha.2`. Build metadata (`+...`) is ignored.
#[derive(Debug, PartialEq, Eq)]
pub struct Version {
    core: [u64; 3],
    pre: Vec<String>,
}

impl Version {
    pub fn parse(s: &str) -> Option<Version> {
        let s = s.split('+').next()?;
        let (core, pre) = match s.split_once('-') {
            Some((core, pre)) => (core, pre.split('.').map(str::to_string).collect()),
            None => (s, Vec::new()),
        };
        let mut parts = core.split('.').map(|p| p.parse::<u64>().ok());
        let core = [parts.next()??, parts.next()??, parts.next()??];
        if parts.next().is_some() {
            return None;
        }
        Some(Version { core, pre })
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        self.core.cmp(&other.core).then_with(|| match (self.pre.is_empty(), other.pre.is_empty()) {
            // A release outranks its own pre-releases.
            (true, true) => Ordering::Equal,
            (true, false) => Ordering::Greater,
            (false, true) => Ordering::Less,
            (false, false) => {
                for (a, b) in self.pre.iter().zip(&other.pre) {
                    let ord = match (a.parse::<u64>(), b.parse::<u64>()) {
                        (Ok(a), Ok(b)) => a.cmp(&b),
                        (Ok(_), Err(_)) => Ordering::Less,
                        (Err(_), Ok(_)) => Ordering::Greater,
                        (Err(_), Err(_)) => a.cmp(b),
                    };
                    if ord != Ordering::Equal {
                        return ord;
                    }
                }
                self.pre.len().cmp(&other.pre.len())
            }
        })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

// ---- installing ------------------------------------------------------------

/// The `.app` this process runs from, if it runs from one.
pub fn bundle_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
    let bundle = exe.parent()?.parent()?.parent()?;
    (bundle.extension()? == "app" && exe.parent()?.ends_with("Contents/MacOS")).then(|| bundle.to_path_buf())
}

/// The bundle, if it can be replaced in place. Otherwise why not, in words
/// for the user.
pub fn installable_bundle() -> Result<PathBuf, String> {
    let bundle = bundle_path().ok_or("Huckit isn't running from an app bundle")?;
    let path = bundle.to_string_lossy();
    // macOS runs an app it hasn't seen moved from its download in a random
    // read-only spot, and an app on a disk image is read-only too.
    if path.contains("/AppTranslocation/") || path.starts_with("/Volumes/") {
        return Err("move Huckit to your Applications folder first".into());
    }
    let parent = bundle.parent().ok_or("the app has no folder")?;
    let c = std::ffi::CString::new(parent.as_os_str().as_encoded_bytes()).map_err(|_| "bad path")?;
    if unsafe { libc::access(c.as_ptr(), libc::W_OK) } != 0 {
        return Err(format!("you can't write to {}", parent.display()));
    }
    Ok(bundle)
}

fn run(cmd: &mut Command, what: &str) -> Result<String, String> {
    let out = cmd.stdin(Stdio::null()).output().map_err(|e| format!("{what}: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let err = err.trim();
        return Err(if err.is_empty() { what.to_string() } else { format!("{what}: {err}") });
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Downloads and checks the release, and copies its app next to `bundle`.
/// Returns where the copy is.
fn stage(release: &Release, bundle: &Path) -> Result<PathBuf, String> {
    // macOS can stop an app from changing app bundles (App Management).
    // Find out now, before quitting, rather than in the helper afterwards.
    let probe = bundle.join("Contents/.huckit-update-probe");
    std::fs::write(&probe, b"").map_err(|e| format!("this copy of Huckit can't change its own app ({e})"))?;
    let _ = std::fs::remove_file(&probe);
    let digest = release
        .digest
        .as_deref()
        .and_then(|d| d.strip_prefix("sha256:"))
        .ok_or("GitHub gave no checksum for the download")?;
    // Each try gets its own folder: an earlier one may still be detaching.
    let dir = std::env::temp_dir().join(format!("huckit-update-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).map_err(|e| format!("couldn't make a download folder: {e}"))?;
    let dmg = dir.join("huckit.dmg");
    run(
        Command::new("curl").args(["-fsSL", "--max-time", "900", "-o"]).arg(&dmg).arg(&release.dmg_url),
        "the download failed",
    )?;
    let sum = run(Command::new("shasum").args(["-a", "256"]).arg(&dmg), "couldn't checksum the download")?;
    if !sum.split_whitespace().next().is_some_and(|s| s.eq_ignore_ascii_case(digest)) {
        return Err("the download doesn't match GitHub's checksum".into());
    }

    let mount = dir.join("mount");
    run(
        Command::new("hdiutil")
            .args(["attach", "-nobrowse", "-readonly", "-noautoopen", "-mountpoint"])
            .arg(&mount)
            .arg(&dmg),
        "couldn't open the disk image",
    )?;
    let staged = bundle.with_file_name(".huckit-update.app");
    let _ = std::fs::remove_dir_all(&staged);
    let copied = run(Command::new("ditto").arg(mount.join("Huckit.app")).arg(&staged), "couldn't copy the new app");
    // Detaching can take ten seconds or so, and nothing needs to wait for it.
    let _ = Command::new("/bin/sh")
        .args(["-c", r#"hdiutil detach -quiet "$1" || hdiutil detach -quiet -force "$1"; rm -rf "$2""#, "huckit-cleanup"])
        .arg(&mount)
        .arg(&dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn();
    copied?;

    let checked = verify_staged(&staged, &release.version);
    if checked.is_err() {
        let _ = std::fs::remove_dir_all(&staged);
    }
    checked.map(|()| staged)
}

fn verify_staged(staged: &Path, version: &str) -> Result<(), String> {
    let plist = staged.join("Contents/Info.plist");
    let found = run(
        Command::new("plutil").args(["-extract", "CFBundleVersion", "raw", "-o", "-"]).arg(&plist),
        "the new app has no version",
    )?;
    if found != version {
        return Err(format!("the disk image holds {found}, not {version}"));
    }
    run(Command::new("codesign").args(["--verify", "--deep", "--strict"]).arg(staged), "the new app's signature is broken")?;
    let _ = run(Command::new("xattr").args(["-dr", "com.apple.quarantine"]).arg(staged), "xattr");
    Ok(())
}

/// Waits for this process to exit, swaps the staged app in, and opens it if
/// `reopen` is 1. Whatever fails, the old app is put back (and opened), and
/// the error is left in the report file for it to show.
const SWAP_SCRIPT: &str = r#"
pid=$1 app=$2 staged=$3 report=$4 reopen=$5; shift 5
old="$app.old-$$"
i=0
while kill -0 "$pid" 2>/dev/null; do
  sleep 0.2; i=$((i + 1))
  if [ "$i" -gt 600 ]; then rm -rf "$staged"; exit 1; fi
done
if ! err=$(mv "$app" "$old" 2>&1); then
  rm -rf "$staged"
  printf '%s\n' "$err" > "$report"
elif err=$(mv "$staged" "$app" 2>&1); then
  rm -rf "$old"
else
  mv "$old" "$app"
  rm -rf "$staged"
  printf '%s\n' "$err" > "$report"
fi
touch "$app"
[ "$reopen" = 1 ] && exec open "$@" "$app"
exit 0
"#;

fn report_path() -> PathBuf {
    crate::state::data_dir().join("update-failed.txt")
}

fn spawn_swap(bundle: &Path, staged: &Path, reopen: bool) -> Result<(), String> {
    let mut env_args = Vec::new();
    // A test copy in the background reopens there too.
    if std::env::var_os(crate::BACKGROUND_ENV).is_some() {
        env_args.push("-g".to_string());
    }
    for key in KEEP_ENV {
        if let Ok(value) = std::env::var(key) {
            env_args.push("--env".to_string());
            env_args.push(format!("{key}={value}"));
        }
    }
    Command::new("/bin/sh")
        .arg("-c")
        .arg(SWAP_SCRIPT)
        .arg("huckit-update")
        .arg(std::process::id().to_string())
        .arg(bundle)
        .arg(staged)
        .arg(report_path())
        .arg(if reopen { "1" } else { "0" })
        .args(env_args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        // Its own process group, so nothing sent to ours on quit reaches it.
        .process_group(0)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("couldn't start the installer: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    #[test]
    fn versions_order_like_semver() {
        assert!(v("0.1.0-alpha.1") < v("0.1.0-alpha.2"));
        assert!(v("0.1.0-alpha.2") < v("0.1.0-alpha.10"));
        assert!(v("0.1.0-alpha.9") < v("0.1.0-beta.1"));
        assert!(v("0.1.0-alpha") < v("0.1.0-alpha.1"));
        assert!(v("0.1.0-beta.3") < v("0.1.0"));
        assert!(v("0.1.0") < v("0.1.1-alpha.1"));
        assert!(v("0.9.0") < v("0.10.0"));
        assert_eq!(v("1.2.3+build.5"), v("1.2.3"));
        assert!(Version::parse("1.2").is_none());
        assert!(Version::parse("latest").is_none());
        assert!(Version::parse(VERSION).is_some());
    }

    fn release(tag: &str, draft: bool, asset: &str) -> String {
        serde_json::json!({
            "tag_name": tag, "draft": draft, "prerelease": true,
            "html_url": format!("https://github.com/x/releases/tag/{tag}"),
            "assets": [{
                "name": asset,
                "browser_download_url": format!("https://github.com/x/download/{tag}/{asset}"),
                "digest": "sha256:abc"
            }]
        })
        .to_string()
    }

    #[test]
    fn newer_tags_sort_newest_first() {
        let tags = serde_json::json!([
            {"name": "v0.1.0-alpha.1"}, {"name": "v0.1.0-alpha.10"}, {"name": "v0.1.0-alpha.3"},
            {"name": "nightly"}, {"name": "v0.1.0-alpha.2"}
        ])
        .to_string();
        assert_eq!(newer_tags(&tags, &v("0.1.0-alpha.2")).unwrap(), ["v0.1.0-alpha.10", "v0.1.0-alpha.3"]);
        assert!(newer_tags(&tags, &v("0.1.0-alpha.10")).unwrap().is_empty());
        assert!(newer_tags("{\"message\":\"rate limited\"}", &v("0.1.0")).is_err());
    }

    #[test]
    fn release_needs_a_dmg_and_no_draft() {
        let r = parse_release(&release("v0.1.0-alpha.3", false, "Huckit-0.1.0-alpha.3-arm64.dmg")).unwrap();
        assert_eq!(r.version, "0.1.0-alpha.3");
        assert!(r.dmg_url.ends_with("Huckit-0.1.0-alpha.3-arm64.dmg"));
        assert_eq!(r.digest.as_deref(), Some("sha256:abc"));
        assert!(parse_release(&release("v0.1.0-alpha.4", true, "Huckit-0.1.0-alpha.4-arm64.dmg")).is_none());
        assert!(parse_release(&release("v0.1.0-alpha.5", false, "Huckit-0.1.0-alpha.5.zip")).is_none());
    }

    /// `HUCKIT_TEST_UPDATE_CHECK=1 cargo test live_check -- --nocapture`
    /// asks the real GitHub what an alpha.1 build would be offered.
    #[test]
    fn live_check() {
        if std::env::var_os("HUCKIT_TEST_UPDATE_CHECK").is_none() {
            return;
        }
        let offer = check_from(API, &v("0.1.0-alpha.1")).unwrap().expect("a release newer than alpha.1");
        println!("{offer:?}");
        assert!(offer.digest.is_some_and(|d| d.starts_with("sha256:")));
    }

    #[test]
    fn current_build_is_not_a_bundle() {
        // Tests run from target/, so there's nothing to replace.
        assert!(bundle_path().is_none());
        assert!(installable_bundle().is_err());
    }
}
