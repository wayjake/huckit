//! Your Claude sessions on your other Macs.
//!
//! Each Huckit writes one file about itself into a folder you share between
//! your Macs (iCloud Drive, Syncthing, …): its name, a heartbeat, and a card
//! for each Claude session open in it. It reads the other Macs' files and
//! the sidebar lists their sessions. A Mac only ever writes its own file, so
//! two Macs can't overwrite each other.
//!
//! Every file is encrypted before it leaves the Mac, with XAES-256-GCM and a
//! key that never goes in the folder. Each Mac keeps the key in its
//! keychain, and you carry it from one Mac to the other as a code
//! (`Key::code`). Without the key, the folder holds only noise, so whoever
//! stores it (Apple, for iCloud Drive) can't read your prompts.
//!
//! No UI here; `sync_view` draws the list.

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use xaes_256_gcm::Xaes256Gcm;
use xaes_256_gcm::aead::{Aead, Generate, KeyInit, Payload};

/// A sealed file starts with this, then the nonce, then the ciphertext and
/// its tag. A later format (another cipher) gets another magic.
const MAGIC: &[u8; 4] = b"HKS1";
const NONCE_LEN: usize = 24;
/// The pairing code: this prefix, then the key in hex.
const CODE_PREFIX: &str = "huckit-sync-1-";
/// Each Mac's file in the shared folder is `<device id>.huckit`.
const EXTENSION: &str = "huckit";

/// How often a Mac says it's still there, when nothing else changed.
pub const BEAT_EVERY: Duration = Duration::from_secs(60);
/// A Mac not heard from in this long, after it said goodbye or not, is
/// left out of the list.
pub const OLD_AFTER: Duration = Duration::from_secs(7 * 24 * 3600);

/// The key every Mac encrypts with. 256 bits from the system's random source.
#[derive(Clone)]
pub struct Key([u8; 32]);

impl Key {
    pub fn generate() -> Key {
        let key = xaes_256_gcm::Key::<Xaes256Gcm>::generate();
        Key(key.into())
    }

    /// The key as text to type or paste on another Mac.
    pub fn code(&self) -> String {
        format!("{CODE_PREFIX}{}", hex(&self.0))
    }

    /// Reads a code made by `code`. Spaces and line breaks in it are ignored,
    /// so one that wrapped when it was copied still works.
    pub fn from_code(text: &str) -> Option<Key> {
        let text: String = text.chars().filter(|c| !c.is_whitespace()).collect();
        let hex_part = text.strip_prefix(CODE_PREFIX)?;
        let bytes = unhex(hex_part)?;
        Some(Key(bytes.try_into().ok()?))
    }

    fn cipher(&self) -> Xaes256Gcm {
        Xaes256Gcm::new(&self.0.into())
    }
}

/// The associated data: which Mac's file this is. A file copied over another
/// Mac's name doesn't open.
fn associated(device: &str) -> Vec<u8> {
    format!("huckit-sync device {device}").into_bytes()
}

/// Encrypts a Mac's record, with a fresh random 192-bit nonce. Nonces that
/// long can be picked at random for as many files as we'll ever write.
pub fn seal(key: &Key, device: &str, plain: &[u8]) -> Vec<u8> {
    let nonce = xaes_256_gcm::Nonce::generate();
    let aad = associated(device);
    let sealed = key
        .cipher()
        .encrypt(&nonce, Payload { msg: plain, aad: &aad })
        .expect("XAES-256-GCM takes any record this size");
    let mut out = Vec::with_capacity(MAGIC.len() + NONCE_LEN + sealed.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&sealed);
    out
}

/// Decrypts a file sealed for `device`. None if it isn't ours, was made
/// with another key, or was changed in any way.
pub fn open(key: &Key, device: &str, sealed: &[u8]) -> Option<Vec<u8>> {
    let rest = sealed.strip_prefix(MAGIC.as_slice())?;
    if rest.len() < NONCE_LEN {
        return None;
    }
    let (nonce, body) = rest.split_at(NONCE_LEN);
    let nonce = xaes_256_gcm::Nonce::try_from(nonce).ok()?;
    let aad = associated(device);
    key.cipher().decrypt(&nonce, Payload { msg: body, aad: &aad }).ok()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) || !text.is_ascii() {
        return None;
    }
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok()).collect()
}

/// What one Mac says about itself.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Device {
    /// Random, made once per Mac (per data folder). Also the file's name.
    pub id: String,
    /// The Mac's name, as in System Settings › General › Sharing.
    pub name: String,
    /// When it last wrote, in seconds since 1970: its heartbeat.
    pub beat: u64,
    pub presence: Presence,
    pub sessions: Vec<Card>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Presence {
    /// Huckit is running there.
    Online,
    /// The Mac said it was going to sleep. Nothing writes this yet: it
    /// waits for Huckit to hear macOS's sleep notice. Until then a sleeping
    /// Mac shows as lost. It's here so files from a Huckit that does write
    /// it can still be read.
    #[allow(dead_code)]
    Asleep,
    /// Huckit quit there.
    Quit,
}

/// One Claude session, as another Mac would need it to carry on.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Card {
    /// Claude's session ID.
    pub session: String,
    /// The tab's name in the sidebar.
    pub name: String,
    pub status: CardStatus,
    /// Since when it's been in that status, in seconds since 1970. 0 when
    /// not known.
    pub since: u64,
    /// Where it runs on that Mac, with `~` for the home folder.
    pub folder: String,
    #[serde(default)]
    pub git: Option<Place>,
    /// The first thing you asked, and the latest few (oldest first).
    #[serde(default)]
    pub first_prompt: Option<String>,
    #[serde(default)]
    pub prompts: Vec<String>,
    /// What Claude said at the end of its latest turn.
    #[serde(default)]
    pub last_message: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum CardStatus {
    Working,
    /// Finished a turn, or asking for something.
    Waiting,
    Idle,
}

/// Where a session's code is, in terms another Mac can find: the repo by its
/// remote, and the branch.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Place {
    /// `origin`'s URL, without any user name or token in it.
    pub remote: Option<String>,
    /// The folder inside the repo, `""` at its top.
    pub subdir: String,
    pub branch: Option<String>,
    pub head: String,
    /// Every commit on the branch is on its upstream. None: no upstream.
    pub pushed: Option<bool>,
    /// Changes not committed, or files git doesn't track yet.
    pub dirty: bool,
}

/// How long ago we last heard from a Mac, and how it left things.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seen {
    Online,
    /// Said it was going to sleep, at its last beat.
    Asleep,
    /// Quit at its last beat.
    Quit,
    /// Stopped beating without saying goodbye: a crash, no network, a lid
    /// closed too fast.
    Lost,
    /// Not heard from in `OLD_AFTER`: left out.
    Old,
}

impl Seen {
    pub fn of(device: &Device, now: u64, lost_after: Duration) -> Seen {
        let age = now.saturating_sub(device.beat);
        if age >= OLD_AFTER.as_secs() {
            return Seen::Old;
        }
        match device.presence {
            Presence::Asleep => Seen::Asleep,
            Presence::Quit => Seen::Quit,
            Presence::Online if age >= lost_after.as_secs() => Seen::Lost,
            Presence::Online => Seen::Online,
        }
    }

    /// Drawn at full strength, rather than dimmed.
    pub fn live(self) -> bool {
        self == Seen::Online
    }
}

pub fn now_secs() -> u64 {
    secs(SystemTime::now())
}

pub fn secs(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Shortens text for a card: whole characters, with an ellipsis.
pub fn clip(text: &str, max: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// Where the Macs leave their files. A folder now; CloudKit can go behind
/// the same calls later.
pub trait Store {
    /// Replaces this Mac's file.
    fn put(&self, device: &str, sealed: &[u8]) -> std::io::Result<()>;
    /// Every Mac's file, this one's included, by device ID. An error means
    /// the folder itself couldn't be opened; a file that can't be read is
    /// left out.
    fn list(&self) -> std::io::Result<Vec<(String, Vec<u8>)>>;
    /// How long a Mac can go unheard before it counts as lost. Generous
    /// for a folder, which some services sync every minute or two.
    fn lost_after(&self) -> Duration;
}

#[derive(Clone)]
pub struct Folder {
    pub dir: PathBuf,
}

impl Store for Folder {
    fn put(&self, device: &str, sealed: &[u8]) -> std::io::Result<()> {
        // The folder isn't made here: a mistyped one should fail, not
        // appear. `Syncer::new` makes iCloud Drive's.
        // Write beside it, then rename over it, so the other Mac never
        // syncs half a file. A leading dot keeps `list` off the temporary.
        let tmp = self.dir.join(format!(".{device}.tmp"));
        {
            let mut f = std::fs::File::create(&tmp)?;
            f.write_all(sealed)?;
            f.sync_all()?;
        }
        std::fs::rename(&tmp, self.dir.join(format!("{device}.{EXTENSION}")))
    }

    fn list(&self) -> std::io::Result<Vec<(String, Vec<u8>)>> {
        let entries = std::fs::read_dir(&self.dir)?;
        let mut out = Vec::new();
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let Some(id) = device_of(&name) else { continue };
            if let Ok(bytes) = std::fs::read(entry.path()) {
                out.push((id.to_string(), bytes));
            }
        }
        out.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(out)
    }

    fn lost_after(&self) -> Duration {
        Duration::from_secs(5 * 60)
    }
}

/// The device ID a file in the folder is for, if it's a Mac's file: not a
/// temporary, and not a copy Syncthing or iCloud made of a conflict.
fn device_of(file_name: &str) -> Option<&str> {
    if file_name.starts_with('.') || file_name.contains("sync-conflict") {
        return None;
    }
    let id = file_name.strip_suffix(&format!(".{EXTENSION}"))?;
    // iCloud names its conflict copies "<name> 2.huckit".
    (!id.is_empty() && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-')).then_some(id)
}

/// The other Macs, as far as their files can be read, and how many files
/// couldn't be: made with another key, or not Huckit's.
#[derive(Default)]
pub struct Others {
    pub devices: Vec<Device>,
    pub unreadable: usize,
    /// Why the folder itself couldn't be opened, if it couldn't. Then
    /// there's nothing to list, and the sidebar says why.
    pub blocked: Option<Blocked>,
}

/// Why the shared folder couldn't be opened.
#[derive(Clone, Debug, PartialEq)]
pub enum Blocked {
    /// macOS didn't let Huckit in. iCloud Drive is one of the places it
    /// guards, and it can keep refusing after an update re-signs the app.
    Denied,
    /// Anything else, in the system's words.
    Other(String),
}

impl From<std::io::Error> for Blocked {
    fn from(e: std::io::Error) -> Blocked {
        // EPERM, which is what macOS's privacy checks give, and EACCES.
        if e.kind() == std::io::ErrorKind::PermissionDenied { Blocked::Denied } else { Blocked::Other(e.to_string()) }
    }
}

pub fn read_others(store: &dyn Store, key: &Key, own: &str) -> Others {
    let mut devices = Vec::new();
    let mut unreadable = 0;
    let files = match store.list() {
        Ok(files) => files,
        Err(e) => return Others { blocked: Some(e.into()), ..Others::default() },
    };
    for (id, bytes) in files {
        if id == own {
            continue;
        }
        let device = open(key, &id, &bytes).and_then(|plain| serde_json::from_slice::<Device>(&plain).ok());
        match device {
            Some(d) if d.id == id => devices.push(d),
            _ => unreadable += 1,
        }
    }
    devices.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.id.cmp(&b.id)));
    Others { devices, unreadable, blocked: None }
}

pub fn write_own(store: &dyn Store, key: &Key, device: &Device) -> std::io::Result<()> {
    let plain = serde_json::to_vec(device).map_err(std::io::Error::other)?;
    store.put(&device.id, &seal(key, &device.id, &plain))
}

/// Where the key lives: the keychain, or for a test copy with its own data
/// folder, a file in that folder, so test copies don't share the real key
/// (or each other's).
pub enum KeyHome {
    /// A generic password in the login keychain, under this service name.
    Keychain(&'static str),
    File(PathBuf),
}

pub const KEYCHAIN_SERVICE: &str = "Huckit session sync";
const KEYCHAIN_ACCOUNT: &str = "key";

impl KeyHome {
    /// The key, None if there isn't one yet, or why it couldn't be read. A
    /// key that's there but can't be read (a locked keychain, a denied
    /// prompt) is an error, not "none": making a new one over it would
    /// silently unpair this Mac.
    pub fn load(&self) -> Result<Option<Key>, String> {
        let code = match self {
            KeyHome::File(path) => match std::fs::read_to_string(path) {
                Ok(code) => code,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
                Err(e) => return Err(e.to_string()),
            },
            KeyHome::Keychain(service) => match keychain_get(service)? {
                Some(code) => code,
                None => return Ok(None),
            },
        };
        Key::from_code(&code).map(Some).ok_or_else(|| "The saved key isn't a Huckit key.".to_string())
    }

    pub fn save(&self, key: &Key) -> Result<(), String> {
        match self {
            KeyHome::File(path) => write_private(path, key.code().as_bytes()).map_err(|e| e.to_string()),
            KeyHome::Keychain(service) => keychain_set(service, key),
        }
    }
}

#[cfg(target_os = "macos")]
fn keychain_get(service: &str) -> Result<Option<String>, String> {
    // errSecItemNotFound
    const NOT_FOUND: i32 = -25300;
    match security_framework::passwords::get_generic_password(service, KEYCHAIN_ACCOUNT) {
        Ok(bytes) => String::from_utf8(bytes).map(Some).map_err(|_| "The saved key isn't text.".to_string()),
        Err(e) if e.code() == NOT_FOUND => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

#[cfg(target_os = "macos")]
fn keychain_set(service: &str, key: &Key) -> Result<(), String> {
    security_framework::passwords::set_generic_password(service, KEYCHAIN_ACCOUNT, key.code().as_bytes())
        .map_err(|e| e.to_string())
}

#[cfg(not(target_os = "macos"))]
fn keychain_get(_service: &str) -> Result<Option<String>, String> {
    Err("There's no keychain here.".into())
}

#[cfg(not(target_os = "macos"))]
fn keychain_set(_service: &str, _key: &Key) -> Result<(), String> {
    Err("There's no keychain here.".into())
}

/// Creates or replaces a file only its owner can read.
fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let _ = std::fs::remove_file(path);
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path)?;
    f.write_all(bytes)
}

/// This Mac's name, as people see it: "Jake's MacBook Air".
pub fn computer_name() -> String {
    let out = Command::new("scutil").args(["--get", "ComputerName"]).output();
    if let Ok(out) = out
        && out.status.success()
    {
        let name = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !name.is_empty() {
            return name;
        }
    }
    let out = Command::new("hostname").args(["-s"]).output();
    out.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).ok().filter(|n| !n.is_empty()).unwrap_or_else(|| "Mac".into())
}

/// The iCloud Drive folder Huckit suggests, when iCloud Drive is on.
pub fn icloud_folder() -> Option<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME")?);
    let drive = home.join("Library/Mobile Documents/com~apple~CloudDocs");
    drive.is_dir().then(|| drive.join("Huckit").join("sessions"))
}

fn git(dir: &Path, args: &[&str]) -> Option<String> {
    // Without optional locks, so a read every 30 s never holds up a commit
    // the session is making.
    let out = Command::new("git").arg("--no-optional-locks").arg("-C").arg(dir).args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim_end_matches('\n').to_string())
}

/// Reads where a folder's code is. None outside a git repo. Runs git
/// several times, so call it off the UI thread.
pub fn read_place(dir: &Path) -> Option<Place> {
    let head = git(dir, &["rev-parse", "HEAD"])?;
    let subdir = git(dir, &["rev-parse", "--show-prefix"]).unwrap_or_default().trim_end_matches('/').to_string();
    let remote = git(dir, &["config", "--get", "remote.origin.url"]).map(|u| without_credentials(&u));
    let branch = git(dir, &["symbolic-ref", "--short", "-q", "HEAD"]);
    let pushed = git(dir, &["rev-list", "--count", "@{upstream}..HEAD"]).map(|n| n.trim() == "0");
    let dirty = git(dir, &["status", "--porcelain"]).is_some_and(|s| !s.trim().is_empty());
    Some(Place { remote, subdir, branch, head, pushed, dirty })
}

/// A remote URL with any `user:token@` taken out, so a token in it never
/// goes in a card.
pub fn without_credentials(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else { return url.to_string() };
    let host_end = rest.find('/').unwrap_or(rest.len());
    match rest[..host_end].rfind('@') {
        Some(at) => format!("{scheme}://{}", &rest[at + 1..]),
        None => url.to_string(),
    }
}

/// How often the other Macs' files are read again.
const READ_EVERY: Duration = Duration::from_secs(5);
/// How often each session's branch and commit are read again.
const PLACES_EVERY: Duration = Duration::from_secs(30);

/// Session sync while it's on: this Mac's record, the other Macs', and the
/// git reads that say where each session's code is.
pub struct Syncer {
    store: Folder,
    key_home: KeyHome,
    key: Option<Key>,
    me: Device,
    /// The cards last written, and when.
    written: Option<(Vec<Card>, Instant)>,
    /// A write on its thread, while it runs.
    writing: Option<Receiver<std::io::Result<()>>>,
    pub others: Others,
    last_read: Option<Instant>,
    /// A read of the other Macs' files on its thread, while it runs. The
    /// folder can be slow: iCloud Drive may first have to download a file,
    /// or macOS ask whether Huckit may use it.
    reading: Option<Receiver<Others>>,
    places: HashMap<PathBuf, Place>,
    place_scan: Option<Receiver<Vec<(PathBuf, Option<Place>)>>>,
    last_place_scan: Option<Instant>,
    /// What went wrong last, for Preferences: the key couldn't be kept, or
    /// the folder couldn't be written.
    pub error: Option<String>,
}

impl Syncer {
    /// Starts with this Mac's key, or makes one if it has none yet.
    /// `make_folder` makes the shared folder if it isn't there: for iCloud
    /// Drive's, not for one you typed, where a typo should fail.
    pub fn new(folder: PathBuf, make_folder: bool, key_home: KeyHome, id: String, name: String) -> Syncer {
        let mut error = None;
        let key = match key_home.load() {
            Ok(Some(key)) => Some(key),
            Ok(None) => {
                let key = Key::generate();
                match key_home.save(&key) {
                    Ok(()) => Some(key),
                    Err(e) => {
                        error = Some(format!("Couldn't keep a new key: {e}"));
                        None
                    }
                }
            }
            Err(e) => {
                error = Some(format!("Couldn't read this Mac's key: {e}"));
                None
            }
        };
        if make_folder && let Err(e) = std::fs::create_dir_all(&folder) {
            error = Some(format!("Couldn't make the folder: {e}"));
        }
        Syncer {
            store: Folder { dir: folder },
            key_home,
            key,
            me: Device { id, name, beat: 0, presence: Presence::Online, sessions: Vec::new() },
            written: None,
            writing: None,
            others: Others::default(),
            last_read: None,
            reading: None,
            places: HashMap::new(),
            place_scan: None,
            last_place_scan: None,
            error,
        }
    }

    pub fn folder(&self) -> &Path {
        &self.store.dir
    }

    pub fn lost_after(&self) -> Duration {
        self.store.lost_after()
    }

    pub fn key_code(&self) -> Option<String> {
        self.key.as_ref().map(Key::code)
    }

    /// Takes the key from another Mac, so this one reads its files and it
    /// reads ours.
    pub fn set_key(&mut self, key: Key) -> Result<(), String> {
        self.key_home.save(&key)?;
        self.key = Some(key);
        self.error = None;
        self.written = None;
        self.last_read = None;
        Ok(())
    }

    /// Where a session's folder is in git, as last read.
    pub fn place(&self, dir: &Path) -> Option<&Place> {
        self.places.get(dir)
    }

    /// Called every poll with this Mac's sessions and their folders. Writes
    /// our file when a card changed or a beat is due, reads the others'
    /// every few seconds, and keeps the git reads going on a thread.
    pub fn tick(&mut self, cards: Vec<Card>, dirs: Vec<PathBuf>) {
        if let Some(rx) = &self.place_scan {
            match rx.try_recv() {
                Ok(found) => {
                    self.places = found.into_iter().filter_map(|(d, p)| Some((d, p?))).collect();
                    self.place_scan = None;
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => self.place_scan = None,
            }
        }
        let new_dir = dirs.iter().any(|d| !self.places.contains_key(d));
        let due = self.last_place_scan.is_none_or(|t| t.elapsed() >= PLACES_EVERY);
        if self.place_scan.is_none() && !dirs.is_empty() && (due || new_dir) {
            self.last_place_scan = Some(Instant::now());
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(dirs.into_iter().map(|d| { let p = read_place(&d); (d, p) }).collect());
            });
            self.place_scan = Some(rx);
        }

        if let Some(rx) = &self.writing {
            match rx.try_recv() {
                Ok(result) => {
                    self.error = result.err().map(|e| format!("Couldn't write to the folder: {e}"));
                    self.writing = None;
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => self.writing = None,
            }
        }
        if let Some(rx) = &self.reading {
            match rx.try_recv() {
                Ok(others) => {
                    self.others = others;
                    self.reading = None;
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => self.reading = None,
            }
        }

        let Some(key) = &self.key else { return };
        let changed = self.written.as_ref().is_none_or(|(c, _)| *c != cards);
        let beat = self.written.as_ref().is_none_or(|(_, at)| at.elapsed() >= BEAT_EVERY);
        // One write at a time. A failed one waits for the next change or
        // beat rather than retrying every poll.
        if (changed || beat) && self.writing.is_none() {
            self.me.sessions = cards.clone();
            self.me.beat = now_secs();
            self.me.presence = Presence::Online;
            match serde_json::to_vec(&self.me) {
                Ok(plain) => {
                    let sealed = seal(key, &self.me.id, &plain);
                    let (store, id) = (self.store.clone(), self.me.id.clone());
                    let (tx, rx) = mpsc::channel();
                    std::thread::spawn(move || {
                        let _ = tx.send(store.put(&id, &sealed));
                    });
                    self.writing = Some(rx);
                }
                Err(e) => self.error = Some(e.to_string()),
            }
            self.written = Some((cards, Instant::now()));
        }
        if self.reading.is_none() && self.last_read.is_none_or(|t| t.elapsed() >= READ_EVERY) {
            self.last_read = Some(Instant::now());
            let (store, key, own) = (self.store.clone(), key.clone(), self.me.id.clone());
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(read_others(&store, &key, &own));
            });
            self.reading = Some(rx);
        }
    }

    /// Waits for the writes and reads in flight. For tests.
    #[cfg(test)]
    fn settle(&mut self) {
        if let Some(rx) = self.writing.take() {
            self.error = rx.recv().ok().and_then(|r| r.err()).map(|e| e.to_string());
        }
        if let Some(rx) = self.reading.take()
            && let Ok(others) = rx.recv()
        {
            self.others = others;
        }
    }

    /// Huckit is quitting: say so, so the other Macs dim our sessions now
    /// rather than after `lost_after`.
    pub fn goodbye(&mut self) {
        let Some(key) = &self.key else { return };
        // After any write in flight, so ours lands last.
        if let Some(rx) = self.writing.take() {
            let _ = rx.recv_timeout(Duration::from_secs(2));
        }
        self.me.beat = now_secs();
        self.me.presence = Presence::Quit;
        let _ = write_own(&self.store, key, &self.me);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(id: &str, name: &str, beat: u64, presence: Presence) -> Device {
        Device { id: id.into(), name: name.into(), beat, presence, sessions: Vec::new() }
    }

    fn card(session: &str) -> Card {
        Card {
            session: session.into(),
            name: "fix the build".into(),
            status: CardStatus::Waiting,
            since: 100,
            folder: "~/Work/huckit".into(),
            git: Some(Place {
                remote: Some("https://github.com/someone/huckit.git".into()),
                subdir: String::new(),
                branch: Some("main".into()),
                head: "abc".into(),
                pushed: Some(true),
                dirty: false,
            }),
            first_prompt: Some("why is the build red".into()),
            prompts: vec!["try again".into()],
            last_message: Some("Fixed.".into()),
        }
    }

    /// The C2SP test vectors (c2sp.org/XAES-256-GCM), through our wrapper's
    /// cipher, so a change of crate can't change the cipher unnoticed.
    #[test]
    fn xaes_known_answers() {
        let vectors: [([u8; 32], &[u8], &str); 2] = [
            ([1; 32], b"", "ce546ef63c9cc60765923609b33a9a1974e96e52daf2fcf7075e2271"),
            ([3; 32], b"c2sp.org/XAES-256-GCM", "986ec1832593df5443a179437fd083bf3fdb41abd740a21f71eb769d"),
        ];
        let nonce = xaes_256_gcm::Nonce::try_from(b"ABCDEFGHIJKLMNOPQRSTUVWX".as_slice()).unwrap();
        for (key, aad, want) in vectors {
            let out = Key(key).cipher().encrypt(&nonce, Payload { msg: b"XAES-256-GCM", aad }).unwrap();
            assert_eq!(hex(&out), want);
        }
    }

    #[test]
    fn seal_and_open() {
        let key = Key::generate();
        let sealed = seal(&key, "dev-a", b"hello");
        assert!(sealed.starts_with(MAGIC));
        assert_eq!(open(&key, "dev-a", &sealed).as_deref(), Some(b"hello".as_slice()));
        // Another Mac's name, another key, a flipped bit: none open.
        assert_eq!(open(&key, "dev-b", &sealed), None);
        assert_eq!(open(&Key::generate(), "dev-a", &sealed), None);
        let mut flipped = sealed.clone();
        *flipped.last_mut().unwrap() ^= 1;
        assert_eq!(open(&key, "dev-a", &flipped), None);
        assert_eq!(open(&key, "dev-a", b"HKS1short"), None);
        // A fresh nonce each time.
        assert_ne!(seal(&key, "dev-a", b"hello"), sealed);
    }

    #[test]
    fn key_code_round_trips() {
        let key = Key::generate();
        let code = key.code();
        assert!(code.starts_with(CODE_PREFIX));
        assert_eq!(code.len(), CODE_PREFIX.len() + 64);
        let again = Key::from_code(&format!("  {}\n{} ", &code[..30], &code[30..])).unwrap();
        assert_eq!(again.0, key.0);
        assert!(Key::from_code(&code[..code.len() - 2]).is_none());
        assert!(Key::from_code(&code.replace(CODE_PREFIX, "")).is_none());
        assert!(Key::from_code(&format!("{CODE_PREFIX}{}", "zz".repeat(32))).is_none());
    }

    #[test]
    fn seen_dims_by_presence_and_age() {
        let lost = Duration::from_secs(300);
        let at = |presence, age| Seen::of(&device("a", "A", 10_000_000 - age, presence), 10_000_000, lost);
        assert_eq!(at(Presence::Online, 30), Seen::Online);
        assert_eq!(at(Presence::Online, 299), Seen::Online);
        assert_eq!(at(Presence::Online, 300), Seen::Lost);
        assert_eq!(at(Presence::Asleep, 30), Seen::Asleep);
        assert_eq!(at(Presence::Quit, 30), Seen::Quit);
        assert_eq!(at(Presence::Quit, OLD_AFTER.as_secs()), Seen::Old);
        assert_eq!(at(Presence::Online, OLD_AFTER.as_secs() + 5), Seen::Old);
        // A clock behind ours doesn't make a Mac lost.
        assert_eq!(Seen::of(&device("a", "A", 10_000_100, Presence::Online), 10_000_000, lost), Seen::Online);
    }

    #[test]
    fn folder_store_reads_the_others() {
        let dir = std::env::temp_dir().join(format!("huckit-sync-test-{}", uuid::Uuid::new_v4()));
        let store = Folder { dir: dir.clone() };
        std::fs::create_dir_all(&dir).unwrap();
        let key = Key::generate();
        let a = "0a1b2c3d-0000-4000-8000-00000000000a";
        let b = "0a1b2c3d-0000-4000-8000-00000000000b";
        let mut mine = device(a, "Air", 1, Presence::Online);
        mine.sessions.push(card("s1"));
        write_own(&store, &key, &mine).unwrap();
        let mut theirs = device(b, "Studio", 2, Presence::Online);
        theirs.sessions.push(card("s2"));
        write_own(&store, &key, &theirs).unwrap();
        // Written again: replaced, not added.
        theirs.beat = 3;
        write_own(&store, &key, &theirs).unwrap();

        // What Syncthing and iCloud leave behind, and a stray file.
        std::fs::write(dir.join(format!("{b}.sync-conflict-20261214-131339-OY7OCJU.huckit")), b"x").unwrap();
        std::fs::write(dir.join(format!("{b} 2.huckit")), b"x").unwrap();
        std::fs::write(dir.join(format!(".{b}.tmp")), b"x").unwrap();
        std::fs::write(dir.join("notes.txt"), b"x").unwrap();

        let others = read_others(&store, &key, a);
        assert_eq!(others.devices, vec![theirs.clone()]);
        assert_eq!(others.unreadable, 0);

        // A Mac with another key: its file is counted, not shown.
        let c = "0a1b2c3d-0000-4000-8000-00000000000c";
        write_own(&store, &Key::generate(), &device(c, "Old", 4, Presence::Online)).unwrap();
        // A file renamed to pass as another Mac's doesn't open.
        let d = "0a1b2c3d-0000-4000-8000-00000000000d";
        std::fs::copy(dir.join(format!("{b}.huckit")), dir.join(format!("{d}.huckit"))).unwrap();
        let others = read_others(&store, &key, a);
        assert_eq!(others.devices.len(), 1);
        assert_eq!(others.unreadable, 2);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_folder_never_holds_plain_text() {
        let dir = std::env::temp_dir().join(format!("huckit-sync-test-{}", uuid::Uuid::new_v4()));
        let store = Folder { dir: dir.clone() };
        std::fs::create_dir_all(&dir).unwrap();
        let id = "0a1b2c3d-0000-4000-8000-00000000000a";
        let mut mine = device(id, "Air", 1, Presence::Online);
        mine.sessions.push(card("s1"));
        write_own(&store, &Key::generate(), &mine).unwrap();
        let bytes = std::fs::read(dir.join(format!("{id}.huckit"))).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        for word in ["Air", "build", "huckit", "github", "session"] {
            assert!(!text.contains(word), "{word} is readable in the file");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn key_file_is_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("huckit-sync-test-{}", uuid::Uuid::new_v4()));
        let home = KeyHome::File(dir.join("sync-key"));
        assert!(home.load().unwrap().is_none());
        let key = Key::generate();
        home.save(&key).unwrap();
        assert_eq!(home.load().unwrap().unwrap().0, key.0);
        let mode = std::fs::metadata(dir.join("sync-key")).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        // Saving another replaces it.
        let other = Key::generate();
        home.save(&other).unwrap();
        assert_eq!(home.load().unwrap().unwrap().0, other.0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Two Macs (two data folders) sharing one folder: each makes its own
    /// key, so neither can read the other until the key is carried across.
    #[test]
    fn two_macs_pair_then_see_each_other() {
        let root = std::env::temp_dir().join(format!("huckit-sync-test-{}", uuid::Uuid::new_v4()));
        let shared = root.join("shared");
        let a_id = "0a1b2c3d-0000-4000-8000-00000000000a".to_string();
        let b_id = "0a1b2c3d-0000-4000-8000-00000000000b".to_string();
        let mut a = Syncer::new(shared.clone(), true, KeyHome::File(root.join("a/sync-key")), a_id.clone(), "Air".into());
        let mut b = Syncer::new(shared.clone(), true, KeyHome::File(root.join("b/sync-key")), b_id.clone(), "Studio".into());
        assert!(a.error.is_none() && b.error.is_none());
        assert_ne!(a.key_code(), b.key_code());

        a.tick(vec![card("s1")], Vec::new());
        a.settle();
        b.tick(vec![card("s2")], Vec::new());
        b.settle();
        a.last_read = None;
        a.tick(vec![card("s1")], Vec::new());
        a.settle();
        assert!(a.others.devices.is_empty());
        assert_eq!(a.others.unreadable, 1);

        // Paste A's key on B. B rewrites its file with it right away.
        b.set_key(Key::from_code(&a.key_code().unwrap()).unwrap()).unwrap();
        b.tick(vec![card("s2")], Vec::new());
        b.settle();
        assert_eq!(b.others.devices.len(), 1);
        assert_eq!(b.others.devices[0].name, "Air");
        a.last_read = None;
        a.tick(vec![card("s1")], Vec::new());
        a.settle();
        assert_eq!(a.others.unreadable, 0);
        let studio = &a.others.devices[0];
        assert_eq!((studio.id.as_str(), studio.presence), (b_id.as_str(), Presence::Online));
        assert_eq!(studio.sessions[0].session, "s2");
        // B kept the key: a restart reads it back.
        assert_eq!(KeyHome::File(root.join("b/sync-key")).load().unwrap().unwrap().0, a.key.as_ref().unwrap().0);

        // B quits: A sees it said goodbye.
        b.goodbye();
        a.last_read = None;
        a.tick(vec![card("s1")], Vec::new());
        a.settle();
        assert_eq!(a.others.devices[0].presence, Presence::Quit);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn writes_on_change_and_on_the_beat() {
        let root = std::env::temp_dir().join(format!("huckit-sync-test-{}", uuid::Uuid::new_v4()));
        let id = "0a1b2c3d-0000-4000-8000-00000000000a".to_string();
        let mut s = Syncer::new(root.join("shared"), true, KeyHome::File(root.join("sync-key")), id.clone(), "Air".into());
        let file = root.join("shared").join(format!("{id}.huckit"));
        s.tick(vec![card("s1")], Vec::new());
        s.settle();
        let first = std::fs::read(&file).unwrap();
        // Nothing changed and no beat due: not written again.
        s.tick(vec![card("s1")], Vec::new());
        s.settle();
        assert_eq!(std::fs::read(&file).unwrap(), first);
        // A card changed: written.
        let mut changed = card("s1");
        changed.status = CardStatus::Working;
        s.tick(vec![changed.clone()], Vec::new());
        s.settle();
        let second = std::fs::read(&file).unwrap();
        assert_ne!(second, first);
        // The beat comes due: written again with nothing changed.
        s.written.as_mut().unwrap().1 -= BEAT_EVERY;
        s.tick(vec![changed], Vec::new());
        s.settle();
        assert_ne!(std::fs::read(&file).unwrap(), second);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A folder that isn't there isn't made: the write fails and says so.
    /// A corrupt key is an error, and isn't replaced with a new one.
    #[test]
    fn missing_folder_and_bad_key_are_errors() {
        let root = std::env::temp_dir().join(format!("huckit-sync-test-{}", uuid::Uuid::new_v4()));
        let id = "0a1b2c3d-0000-4000-8000-00000000000a".to_string();
        let mut s = Syncer::new(root.join("typo"), false, KeyHome::File(root.join("sync-key")), id.clone(), "Air".into());
        s.tick(vec![card("s1")], Vec::new());
        s.settle();
        assert!(s.error.is_some());
        assert!(!root.join("typo").exists());
        // The read fails too, and says why, rather than listing no Macs.
        assert!(matches!(s.others.blocked, Some(Blocked::Other(_))));

        std::fs::write(root.join("bad-key"), "not a key").unwrap();
        let s = Syncer::new(root.join("shared"), true, KeyHome::File(root.join("bad-key")), id, "Air".into());
        assert!(s.key.is_none());
        assert!(s.error.as_deref().is_some_and(|e| e.contains("key")));
        assert_eq!(std::fs::read_to_string(root.join("bad-key")).unwrap(), "not a key");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A folder Huckit isn't allowed into, as macOS's privacy checks leave
    /// iCloud Drive: the read says it was refused, not that it's empty.
    #[cfg(unix)]
    #[test]
    fn a_refused_folder_is_blocked_not_empty() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("huckit-sync-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o000)).unwrap();
        let others = read_others(&Folder { dir: dir.clone() }, &Key::generate(), "me");
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(others.blocked, Some(Blocked::Denied));
        assert!(others.devices.is_empty());
    }

    /// The real keychain, under a throwaway service name it deletes after.
    /// Ignored because it writes to your login keychain:
    /// `cargo test keychain_round_trip -- --ignored`.
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore]
    fn keychain_round_trip() {
        let service: &'static str = Box::leak(format!("Huckit session sync test {}", uuid::Uuid::new_v4()).into_boxed_str());
        let home = KeyHome::Keychain(service);
        assert!(home.load().unwrap().is_none());
        let key = Key::generate();
        home.save(&key).unwrap();
        assert_eq!(home.load().unwrap().unwrap().0, key.0);
        let other = Key::generate();
        home.save(&other).unwrap();
        assert_eq!(home.load().unwrap().unwrap().0, other.0);
        security_framework::passwords::delete_generic_password(service, KEYCHAIN_ACCOUNT).unwrap();
        assert!(home.load().unwrap().is_none());
    }

    #[test]
    fn remote_urls_lose_their_credentials() {
        assert_eq!(without_credentials("https://ghp_secret@github.com/a/b.git"), "https://github.com/a/b.git");
        assert_eq!(without_credentials("https://user:pw@example.com/a@b"), "https://example.com/a@b");
        assert_eq!(without_credentials("git@github.com:a/b.git"), "git@github.com:a/b.git");
        assert_eq!(without_credentials("https://github.com/a/b.git"), "https://github.com/a/b.git");
    }

    #[test]
    fn clip_keeps_whole_characters() {
        assert_eq!(clip("  short  ", 10), "short");
        assert_eq!(clip("ünïcödé text", 6), "ünïcö…");
    }
}
