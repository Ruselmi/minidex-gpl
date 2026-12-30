//! Cross-platform OS primitives for Droiduin (stage 2 of the Windows port).
//!
//! Centralizes the differences between Linux and Windows that `crates/droiduin` needs across
//! prefix lookup, JVM loading, local IPC, and child-process lifecycle management.

use std::io;
use std::path::PathBuf;

#[cfg(unix)]
#[path = "unix.rs"]
mod imp;
#[cfg(windows)]
#[path = "windows.rs"]
mod imp;

/// Default user data directory (`$HOME/.droiduin` on Unix, `%LOCALAPPDATA%\Droiduin` on Windows).
pub fn default_data_dir() -> io::Result<PathBuf> {
    imp::default_data_dir()
}

/// Relative path to the JVM shared library inside a JRE root.
pub fn jvm_library_relpath() -> &'static str {
    if cfg!(windows) {
        "bin/server/jvm.dll"
    } else if cfg!(target_os = "macos") {
        "lib/server/libjvm.dylib"
    } else {
        "lib/server/libjvm.so"
    }
}

/// Relative path to the `java` executable inside a JRE root.
pub fn java_exe_relpath() -> &'static str {
    if cfg!(windows) {
        "bin/java.exe"
    } else {
        "bin/java"
    }
}

/// Unified local IPC endpoint descriptor.
pub mod ipc {
    use std::path::{Path, PathBuf};

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum IpcEndpoint {
        UnixSocket(PathBuf),
        NamedPipe(String),
    }

    /// Computes the platform-native IPC endpoint for `(dir, name)`.
    pub fn endpoint(_dir: &Path, name: &str) -> IpcEndpoint {
        #[cfg(windows)]
        {
            IpcEndpoint::NamedPipe(format!(r"\\.\pipe\droiduin-{name}"))
        }
        #[cfg(not(windows))]
        {
            IpcEndpoint::UnixSocket(_dir.join(format!("{name}.sock")))
        }
    }

    /// Formats an [`IpcEndpoint`] for logs and diagnostics.
    pub fn endpoint_display(ep: &IpcEndpoint) -> String {
        match ep {
            IpcEndpoint::UnixSocket(p) => p.display().to_string(),
            IpcEndpoint::NamedPipe(name) => name.clone(),
        }
    }
}

/// Process liveness, termination, and Windows Job Object grouping.
pub mod process {
    use std::io;

    /// Returns `true` if `pid` appears to be alive on this host.
    pub fn is_pid_alive(pid: u32) -> bool {
        super::imp::is_pid_alive(pid)
    }

    /// Forcefully terminates process `pid`.
    pub fn terminate_pid(pid: u32) -> io::Result<()> {
        super::imp::terminate_pid(pid)
    }

    /// Handle to an OS process-containment group (Win32 Job Object with
    /// `KILL_ON_JOB_CLOSE` on Windows; no-op placeholder on Unix).
    #[derive(Debug)]
    pub struct JobObject(super::imp::JobObject);

    impl JobObject {
        pub fn new() -> io::Result<Self> {
            super::imp::JobObject::new().map(Self)
        }

        pub fn assign_pid(&self, pid: u32) -> io::Result<()> {
            self.0.assign_pid(pid)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn jvm_relpaths_match_target_os() {
        if cfg!(windows) {
            assert_eq!(jvm_library_relpath(), "bin/server/jvm.dll");
            assert_eq!(java_exe_relpath(), "bin/java.exe");
        } else {
            assert!(jvm_library_relpath().ends_with(".so") || jvm_library_relpath().ends_with(".dylib"));
            assert_eq!(java_exe_relpath(), "bin/java");
        }
    }

    #[test]
    fn ipc_endpoint_uses_platform_format() {
        let ep = ipc::endpoint(Path::new("/tmp/droiduin"), "app");
        let text = ipc::endpoint_display(&ep);
        if cfg!(windows) {
            assert_eq!(ep, ipc::IpcEndpoint::NamedPipe(r"\\.\pipe\droiduin-app".into()));
            assert!(text.starts_with(r"\\.\pipe\droiduin-"));
        } else {
            assert!(matches!(ep, ipc::IpcEndpoint::UnixSocket(_)));
            assert!(text.ends_with("app.sock"));
        }
    }

    #[test]
    fn current_process_is_alive() {
        assert!(process::is_pid_alive(std::process::id()));
    }

    #[test]
    fn job_object_can_be_created() {
        let job = process::JobObject::new();
        assert!(job.is_ok(), "JobObject::new failed: {job:?}");
    }

    #[test]
    fn default_data_dir_is_non_empty() {
        if let Ok(dir) = default_data_dir() {
            assert!(!dir.as_os_str().is_empty());
        }
    }
}
