//! Caps Lock as Esc, while an editor tab has the keyboard.
//!
//! The window library never sees Caps Lock on macOS, and macOS itself ignores
//! a quick tap of it, so the key can't be caught in the app. Instead the key
//! is remapped below the app, with `hidutil`, while the editor is in front,
//! and put back when it isn't. That remap is system-wide, so the mappings it
//! replaced are kept in `<data dir>/capslock.json` until it's undone: if
//! Huckit dies with Caps Lock still remapped, the next launch puts them back.
//!
//! Someone who already maps Caps Lock somewhere else keeps their mapping:
//! then this does nothing.

use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc::{self, Sender};
use std::thread::JoinHandle;

use crate::state;

/// HID usages (page 7, keyboard) as hidutil writes them.
const CAPS_LOCK: u64 = 0x7_0000_0039;
const ESCAPE: u64 = 0x7_0000_0029;

/// One `UserKeyMapping` entry: source key, destination key.
type Mapping = (u64, u64);

pub struct CapsEsc {
    /// What was last asked for.
    on: bool,
    tx: Option<Sender<bool>>,
    worker: Option<JoinHandle<()>>,
}

impl CapsEsc {
    /// Start the thread that runs hidutil, after undoing a remap a crashed
    /// Huckit left behind.
    pub fn start() -> CapsEsc {
        let (tx, rx) = mpsc::channel::<bool>();
        let worker = std::thread::spawn(move || {
            let mut saved = load_saved();
            if let Some(before) = saved.take() {
                restore(&before);
            }
            // Act on the latest wish only; hidutil takes a moment.
            while let Ok(mut want) = rx.recv() {
                while let Ok(next) = rx.try_recv() {
                    want = next;
                }
                if want && saved.is_none() {
                    saved = enable();
                } else if !want && let Some(before) = saved.take() {
                    restore(&before);
                }
            }
            // The app is quitting.
            if let Some(before) = saved {
                restore(&before);
            }
        });
        CapsEsc { on: false, tx: Some(tx), worker: Some(worker) }
    }

    /// Remap Caps Lock, or put it back. Cheap when nothing changes.
    pub fn set(&mut self, on: bool) {
        if on != self.on {
            self.on = on;
            if let Some(tx) = &self.tx {
                let _ = tx.send(on);
            }
        }
    }

    /// Put Caps Lock back before quitting, and wait until it is.
    pub fn stop(&mut self) {
        self.tx = None;
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        self.on = false;
    }
}

fn saved_path() -> PathBuf {
    state::data_dir().join("capslock.json")
}

fn load_saved() -> Option<Vec<Mapping>> {
    let text = std::fs::read_to_string(saved_path()).ok()?;
    serde_json::from_str(&text).ok()
}

/// Add Caps Lock → Esc to the mappings already set. Returns what to put
/// back, or None when nothing was changed.
fn enable() -> Option<Vec<Mapping>> {
    let before = parse_mappings(&hidutil(&["property", "--get", "UserKeyMapping"])?);
    if before.iter().any(|(src, _)| *src == CAPS_LOCK) {
        return None;
    }
    // Saved first, so a crash right after can still be undone.
    std::fs::create_dir_all(state::data_dir()).ok()?;
    std::fs::write(saved_path(), serde_json::to_string(&before).ok()?).ok()?;
    let mut with = before.clone();
    with.push((CAPS_LOCK, ESCAPE));
    if hidutil(&["property", "--set", &mappings_json(&with)]).is_none() {
        let _ = std::fs::remove_file(saved_path());
        return None;
    }
    Some(before)
}

fn restore(before: &[Mapping]) {
    if hidutil(&["property", "--set", &mappings_json(before)]).is_some() {
        let _ = std::fs::remove_file(saved_path());
    }
}

fn hidutil(args: &[&str]) -> Option<String> {
    let out = Command::new("/usr/bin/hidutil").args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The argument to `hidutil property --set`.
fn mappings_json(mappings: &[Mapping]) -> String {
    let items: Vec<String> = mappings
        .iter()
        .map(|(src, dst)| format!("{{\"HIDKeyboardModifierMappingSrc\":{src},\"HIDKeyboardModifierMappingDst\":{dst}}}"))
        .collect();
    format!("{{\"UserKeyMapping\":[{}]}}", items.join(","))
}

/// The pairs in `hidutil property --get UserKeyMapping`'s output, which is
/// `(null)` or a property list like
/// `( { HIDKeyboardModifierMappingDst = 30064771113; HIDKeyboardModifierMappingSrc = 30064771129; } )`.
fn parse_mappings(text: &str) -> Vec<Mapping> {
    text.split('{')
        .skip(1)
        .filter_map(|entry| {
            let entry = entry.split('}').next()?;
            let value = |key: &str| -> Option<u64> {
                let rest = &entry[entry.find(key)? + key.len()..];
                let rest = rest.trim_start().strip_prefix('=')?.trim_start();
                let num: String = rest.chars().take_while(|c| c.is_ascii_hexdigit() || *c == 'x').collect();
                match num.strip_prefix("0x") {
                    Some(hex) => u64::from_str_radix(hex, 16).ok(),
                    None => num.parse().ok(),
                }
            };
            Some((value("HIDKeyboardModifierMappingSrc")?, value("HIDKeyboardModifierMappingDst")?))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hidutil_output() {
        assert_eq!(parse_mappings("(null)\n"), []);
        let out = "(\n        {\n        HIDKeyboardModifierMappingDst = 30064771113;\n        HIDKeyboardModifierMappingSrc = 30064771129;\n    },\n        {\n        HIDKeyboardModifierMappingSrc = 30064771300;\n        HIDKeyboardModifierMappingDst = 30064771296;\n    }\n)\n";
        assert_eq!(parse_mappings(out), [(CAPS_LOCK, ESCAPE), (0x7_0000_00e4, 0x7_0000_00e0)]);
        assert_eq!(
            mappings_json(&[(CAPS_LOCK, ESCAPE)]),
            "{\"UserKeyMapping\":[{\"HIDKeyboardModifierMappingSrc\":30064771129,\"HIDKeyboardModifierMappingDst\":30064771113}]}"
        );
    }

    /// Remaps the real keyboard for a moment, so it only runs when asked:
    /// `HUCKIT_TEST_HIDUTIL=1 cargo test capslock -- --nocapture`.
    #[test]
    fn live_remap() {
        if std::env::var_os("HUCKIT_TEST_HIDUTIL").is_none() {
            return;
        }
        let get = || parse_mappings(&hidutil(&["property", "--get", "UserKeyMapping"]).unwrap());
        let before = get();
        let saved = enable().expect("remapped");
        assert_eq!(saved, before);
        let during = get();
        println!("during: {during:?}");
        assert!(during.contains(&(CAPS_LOCK, ESCAPE)));
        restore(&saved);
        assert_eq!(get(), before);
        assert!(!saved_path().exists());
    }
}
