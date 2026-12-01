mod app;
mod claude;
mod input;
mod intro;
mod procinfo;
mod prompts;
mod render;
mod seek;
mod session;
mod snapshot;
mod state;
mod theme;

use std::path::PathBuf;

/// Variables a parent terminal or Claude Code session sets that would confuse
/// programs started inside nu-shell. Launched from inside Claude Code, a child
/// `claude` would otherwise think it's nested, or stop saving its transcript.
const INHERITED_ENV: &[&str] = &[
    "CLAUDECODE",
    "CLAUDE_PID",
    "CLAUDE_EFFORT",
    "CLAUDE_CODE_ENTRYPOINT",
    "CLAUDE_CODE_EXECPATH",
    "CLAUDE_CODE_SSE_PORT",
    "TERM_SESSION_ID",
    "ITERM_SESSION_ID",
    "ITERM_PROFILE",
    "GHOSTTY_RESOURCES_DIR",
    "GHOSTTY_BIN_DIR",
    "GHOSTTY_SHELL_FEATURES",
    "KITTY_WINDOW_ID",
    "WEZTERM_PANE",
    "ALACRITTY_SOCKET",
    "VSCODE_INJECTION",
    "OLDPWD",
];

/// Prefixes of per-session markers Claude Code sets for its children.
const INHERITED_ENV_PREFIXES: &[&str] =
    &["CLAUDE_CODE_SESSION", "CLAUDE_CODE_CHILD", "CLAUDE_CODE_MESSAGING"];

fn main() -> eframe::Result {
    // Safe: nothing else is running yet.
    unsafe {
        for key in INHERITED_ENV {
            std::env::remove_var(key);
        }
        let prefixed: Vec<String> = std::env::vars_os()
            .filter_map(|(k, _)| k.into_string().ok())
            .filter(|k| INHERITED_ENV_PREFIXES.iter().any(|p| k.starts_with(p)))
            .collect();
        for key in prefixed {
            std::env::remove_var(key);
        }
    }

    // nu-shell [--claude] [dir]
    let mut start_claude = false;
    let mut start_dir = None;
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "--claude" | "-c" => start_claude = true,
            "--help" | "-h" => {
                println!("usage: nu-shell [--claude] [dir]\n\nOpens a tab in dir (a Claude session with --claude).");
                return Ok(());
            }
            _ => start_dir = PathBuf::from(arg).canonicalize().ok().filter(|p| p.is_dir()),
        }
    }
    let start = app::Start { dir: start_dir, claude: start_claude };

    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("nu-shell")
            .with_inner_size([1280.0, 820.0])
            .with_min_inner_size([520.0, 320.0])
            .with_fullsize_content_view(true)
            .with_titlebar_shown(false)
            .with_title_shown(false),
        ..Default::default()
    };
    eframe::run_native(
        "nu-shell",
        options,
        Box::new(move |cc| Ok(Box::new(app::App::new(cc, start)))),
    )
}
