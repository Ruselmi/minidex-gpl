//! Waiting for the user's graphical session at login. systemd's user instance reaches
//! `default.target`, where `droiduin-boot.service` starts, before the desktop has put its
//! environment (`WAYLAND_DISPLAY`, ...) into it. What an app starts then through D-Bus runs
//! without a display for the whole session: xdg-desktop-portal would settle on the wrong
//! backend for every program.
//!
//! `graphical-session.target` (`systemd.special(7)`) tells when the desktop is ready, but
//! compositors started without systemd integration never reach it, so the unit can't depend on
//! it: for them, a compositor that has been running for [`SETTLE`] counts.

use std::{
    env, fs, io,
    os::unix::fs::FileTypeExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const POLL: Duration = Duration::from_secs(1);
/// How long a compositor runs before its session counts as ready without the target.
const SETTLE: Duration = Duration::from_secs(30);

/// Returns once the user's graphical session is ready (at once if it is already). Without
/// one, as in a lingering systemd user instance before the login, it keeps waiting.
pub(crate) fn wait() -> io::Result<()> {
    let runtime = env::var_os("XDG_RUNTIME_DIR")
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| io::Error::other("XDG_RUNTIME_DIR is not set"))?;
    let mut since = None;
    loop {
        if compositor_socket(&runtime) {
            let since = *since.get_or_insert_with(Instant::now);
            if target_active() || since.elapsed() >= SETTLE {
                return Ok(());
            }
        } else {
            since = None;
        }
        thread::sleep(POLL);
    }
}

/// Whether a compositor's Wayland socket is in the runtime dir `runtime`.
fn compositor_socket(runtime: &Path) -> bool {
    let Ok(entries) = fs::read_dir(runtime) else {
        return false;
    };
    entries.flatten().any(|e| {
        let name = e.file_name();
        let name = name.to_string_lossy();
        (name.starts_with("wayland-") || name.starts_with("gamescope-"))
            && e.file_type().is_ok_and(|t| t.is_socket())
    })
}

fn target_active() -> bool {
    Command::new("systemctl")
        .args(["--user", "--quiet", "is-active", "graphical-session.target"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;

    #[test]
    fn only_a_compositors_socket_counts() {
        // A short path: socket addresses hold 108 bytes.
        let dir = env::temp_dir().join(format!("droiduin-login-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        assert!(!compositor_socket(&dir));
        fs::write(dir.join("wayland-0.lock"), "").unwrap();
        let _bus = UnixListener::bind(dir.join("bus")).unwrap();
        assert!(!compositor_socket(&dir));
        let _wayland = UnixListener::bind(dir.join("wayland-0")).unwrap();
        assert!(compositor_socket(&dir));
        fs::remove_dir_all(&dir).unwrap();
        assert!(!compositor_socket(&dir));
    }
}
