//! Asking the OS about the processes running inside a tab.
//!
//! Stock zsh on macOS doesn't report its directory with OSC 7, so the live cwd
//! comes from the kernel instead.

use std::path::PathBuf;

#[cfg(target_os = "macos")]
pub fn cwd_of(pid: i32) -> Option<PathBuf> {
    use std::ffi::CStr;
    unsafe {
        let mut info: libc::proc_vnodepathinfo = std::mem::zeroed();
        let size = std::mem::size_of::<libc::proc_vnodepathinfo>() as i32;
        let n = libc::proc_pidinfo(
            pid,
            libc::PROC_PIDVNODEPATHINFO,
            0,
            &mut info as *mut _ as *mut libc::c_void,
            size,
        );
        if n != size {
            return None;
        }
        let path = CStr::from_ptr(info.pvi_cdir.vip_path.as_ptr() as *const libc::c_char);
        let path = path.to_string_lossy();
        (!path.is_empty()).then(|| PathBuf::from(path.into_owned()))
    }
}

#[cfg(not(target_os = "macos"))]
pub fn cwd_of(pid: i32) -> Option<PathBuf> {
    std::fs::read_link(format!("/proc/{pid}/cwd")).ok()
}

#[cfg(target_os = "macos")]
pub fn exe_path(pid: i32) -> Option<String> {
    let mut buf = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    let n = unsafe { libc::proc_pidpath(pid, buf.as_mut_ptr() as *mut _, buf.len() as u32) };
    (n > 0).then(|| String::from_utf8_lossy(&buf[..n as usize]).into_owned())
}

#[cfg(not(target_os = "macos"))]
pub fn exe_path(pid: i32) -> Option<String> {
    std::fs::read_link(format!("/proc/{pid}/exe")).ok().map(|p| p.to_string_lossy().into_owned())
}

/// The process group in the foreground of the terminal, which is whatever the
/// user is currently running (or the shell itself when it's at a prompt).
pub fn foreground_pgid(master_fd: i32) -> Option<i32> {
    let pgid = unsafe { libc::tcgetpgrp(master_fd) };
    (pgid > 0).then_some(pgid)
}

/// The native Claude Code install is a versioned binary under
/// `~/.local/share/claude/versions/`, so its process name is a version
/// number. Match on the path instead.
pub fn is_claude_exe(path: &str) -> bool {
    path.contains("/claude/versions/") || path.rsplit('/').next() == Some("claude")
}

pub fn short_name(path: &str) -> String {
    if is_claude_exe(path) {
        return "claude".into();
    }
    path.rsplit('/').next().unwrap_or(path).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cwd_of_self() {
        let me = std::process::id() as i32;
        assert_eq!(cwd_of(me).unwrap(), std::env::current_dir().unwrap());
    }

    #[test]
    fn claude_detection() {
        assert!(is_claude_exe("/Users/x/.local/share/claude/versions/2.1.333"));
        assert!(is_claude_exe("/opt/homebrew/bin/claude"));
        assert!(!is_claude_exe("/bin/zsh"));
        assert_eq!(short_name("/bin/zsh"), "zsh");
    }
}
