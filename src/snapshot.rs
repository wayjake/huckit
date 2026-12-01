//! A way to see the app without screen-recording permission, for debugging
//! and for agents working on nu-shell.
//!
//! `touch "~/Library/Application Support/nu-shell/snapshot.request"` and, on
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
            eprintln!("nu-shell: snapshot failed: {err}");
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
