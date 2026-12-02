mod app;
mod claude;
mod input;
mod intro;
mod links;
mod procinfo;
mod prompts;
mod render;
mod seek;
mod session;
mod snapshot;
mod state;
mod theme;
mod update;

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

pub const BACKGROUND_ENV: &str = "NU_SHELL_BACKGROUND";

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

    // NU_SHELL_BACKGROUND=1 opens the window without bringing nu-shell to the
    // front, so a test copy doesn't take over the screen or the keyboard.
    let background = std::env::var(BACKGROUND_ENV).is_ok_and(|v| !v.is_empty() && v != "0");
    let event_loop_builder: Option<eframe::EventLoopBuilderHook> = background.then(|| {
        Box::new(|builder: &mut winit::event_loop::EventLoopBuilder<eframe::UserEvent>| {
            use winit::platform::macos::EventLoopBuilderExtMacOS;
            builder.with_activate_ignoring_other_apps(false);
        }) as eframe::EventLoopBuilderHook
    });

    let options = eframe::NativeOptions {
        event_loop_builder,
        viewport: eframe::egui::ViewportBuilder::default()
            .with_active(!background)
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
