//! A way to see the app without screen-recording permission, for debugging
//! and for agents working on Huckit.
//!
//! `touch "~/Library/Application Support/Huckit/snapshot.request"` and, on
//! its next poll, the app writes `snapshot.png` (the window) and
//! `snapshot.txt` (every tab's screen as text) next to it.

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{ColorImage, Context, ScreenshotCallback, ViewportCommand};

fn dir() -> PathBuf {
    crate::state::data_dir()
}

/// Consumes the request file if there is one.
pub fn take_request() -> bool {
    std::fs::remove_file(dir().join("snapshot.request")).is_ok()
}

pub fn write_text(text: &str) {
    let _ = std::fs::write(dir().join("snapshot.txt"), text);
}

pub fn request_screenshot(ctx: &Context) {
    ctx.send_viewport_cmd(ViewportCommand::Screenshot(ScreenshotCallback::new(|image| {
        if let Err(err) = write_png(&image) {
            eprintln!("huckit: snapshot failed: {err}");
        }
    })));
    // The window may be covered or minimized, in which case eframe skips
    // painting. Screenshots need a painted frame.
    ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
    ctx.request_repaint();
}

pub fn write_png(image: &Arc<ColorImage>) -> std::io::Result<()> {
    let file = std::fs::File::create(dir().join("snapshot.png"))?;
    let [w, h] = image.resolution();
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), w as u32, h as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(std::io::Error::other)?;
    let bytes: Vec<u8> = image.pixels().iter().flat_map(|c| c.to_array()).collect();
    writer.write_image_data(&bytes).map_err(std::io::Error::other)?;
    Ok(())
}

/// Scripted input, for driving the app without a keyboard. Write lines to
/// `inject.request`; each one becomes input events on the next frame:
///
/// ```text
/// text echo hi          typed text (the rest of the line, verbatim)
/// key Enter             a key press; names as in egui::Key::from_name
/// key T cmd             with modifiers: cmd, shift, ctrl, alt
/// paste some text       a paste
/// click 120 340         a left click at that point (logical pixels)
/// wheel 300 400 -5      a mouse wheel of N lines at that point (negative scrolls down)
/// press 236 300        the left button down there; `move` and `release` follow it.
///                       Send each in its own request, so a drag spans frames.
/// mods cmd              hold modifiers for every frame after, until `mods none`.
///                       Clicks and presses carry them too.
/// ```
pub fn inject_pending() -> bool {
    dir().join("inject.request").exists()
}

/// Modifiers a `mods` line holds down. egui keeps them as held from the
/// event; injected clicks carry them too.
static HELD: std::sync::Mutex<Option<eframe::egui::Modifiers>> = std::sync::Mutex::new(None);

pub fn held_modifiers() -> Option<eframe::egui::Modifiers> {
    *HELD.lock().unwrap()
}

fn parse_modifiers<'a>(names: impl Iterator<Item = &'a str>) -> eframe::egui::Modifiers {
    let mut modifiers = eframe::egui::Modifiers::NONE;
    for m in names {
        match m {
            "cmd" => {
                modifiers.mac_cmd = true;
                modifiers.command = true;
            }
            "shift" => modifiers.shift = true,
            "ctrl" => modifiers.ctrl = true,
            "alt" => modifiers.alt = true,
            _ => {}
        }
    }
    modifiers
}

pub fn take_injected() -> Vec<eframe::egui::Event> {
    use eframe::egui::{Event, Key, Modifiers};
    let path = dir().join("inject.request");
    let Ok(script) = std::fs::read_to_string(&path) else { return Vec::new() };
    let _ = std::fs::remove_file(&path);
    let mut events = Vec::new();
    for line in script.lines() {
        let (cmd, rest) = line.split_once(' ').unwrap_or((line, ""));
        match cmd {
            "text" => events.push(Event::Text(rest.to_string())),
            "mods" => {
                let modifiers = parse_modifiers(rest.split_whitespace());
                *HELD.lock().unwrap() = (modifiers != Modifiers::NONE).then_some(modifiers);
                events.push(Event::ModifiersChanged(modifiers));
            }
            "paste" => events.push(Event::Paste(rest.to_string())),
            "key" => {
                let mut parts = rest.split_whitespace();
                let Some(key) = parts.next().and_then(Key::from_name) else {
                    eprintln!("huckit: inject: unknown key in {line:?}");
                    continue;
                };
                let modifiers = parse_modifiers(parts);
                for pressed in [true, false] {
                    events.push(Event::Key { key, physical_key: None, pressed, repeat: false, modifiers });
                }
            }
            "press" | "move" | "release" => {
                let nums: Vec<f32> = rest.split_whitespace().filter_map(|n| n.parse().ok()).collect();
                let (Some(&x), Some(&y)) = (nums.first(), nums.get(1)) else { continue };
                let pos = eframe::egui::pos2(x, y);
                events.push(Event::PointerMoved(pos));
                if cmd != "move" {
                    events.push(Event::PointerButton {
                        pos,
                        button: eframe::egui::PointerButton::Primary,
                        pressed: cmd == "press",
                        modifiers: held_modifiers().unwrap_or_default(),
                    });
                }
            }
            "click" | "rclick" | "wheel" => {
                let nums: Vec<f32> = rest.split_whitespace().filter_map(|n| n.parse().ok()).collect();
                let (Some(&x), Some(&y)) = (nums.first(), nums.get(1)) else { continue };
                let pos = eframe::egui::pos2(x, y);
                events.push(Event::PointerMoved(pos));
                if cmd == "wheel" {
                    events.push(Event::MouseWheel {
                        unit: eframe::egui::MouseWheelUnit::Line,
                        delta: eframe::egui::vec2(0.0, nums.get(2).copied().unwrap_or(1.0)),
                        phase: eframe::egui::TouchPhase::Move,
                        source: eframe::egui::MouseWheelSource::Wheel,
                        modifiers: Modifiers::NONE,
                    });
                } else {
                    let button = if cmd == "rclick" { eframe::egui::PointerButton::Secondary } else { eframe::egui::PointerButton::Primary };
                    for pressed in [true, false] {
                        events.push(Event::PointerButton {
                            pos,
                            button,
                            pressed,
                            modifiers: held_modifiers().unwrap_or_default(),
                        });
                    }
                }
            }
            _ => {}
        }
    }
    events
}
