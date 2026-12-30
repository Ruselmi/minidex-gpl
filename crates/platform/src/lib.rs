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

        pub(crate) fn inner(&self) -> &super::imp::JobObject {
            &self.0
        }
    }
}

/// Windows `winmm` PCM/F32 audio output helpers (no-op on Unix).
pub mod audio {
    use std::io;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct AudioFormat {
        pub sample_rate: u32,
        pub channels: u16,
        pub float32: bool,
    }

    #[repr(C)]
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct WaveFormatEx {
        pub w_format_tag: u16,
        pub n_channels: u16,
        pub n_samples_per_sec: u32,
        pub n_avg_bytes_per_sec: u32,
        pub n_block_align: u16,
        pub w_bits_per_sample: u16,
        pub cb_size: u16,
    }

    pub fn make_wave_format(fmt: AudioFormat) -> WaveFormatEx {
        let (tag, bits) = if fmt.float32 { (3u16, 32u16) } else { (1u16, 16u16) };
        let channels = fmt.channels.max(1);
        let block_align = channels * (bits / 8);
        WaveFormatEx {
            w_format_tag: tag,
            n_channels: channels,
            n_samples_per_sec: fmt.sample_rate,
            n_avg_bytes_per_sec: fmt.sample_rate.saturating_mul(block_align as u32),
            n_block_align: block_align,
            w_bits_per_sample: bits,
            cb_size: 0,
        }
    }

    pub fn output_device_count() -> u32 {
        super::imp::audio_output_device_count()
    }

    pub struct AudioOut(super::imp::AudioOut);

    impl AudioOut {
        pub fn open(fmt: AudioFormat) -> io::Result<Self> {
            super::imp::AudioOut::open(fmt).map(Self)
        }

        pub fn write_pcm(&mut self, bytes: &[u8]) -> io::Result<()> {
            self.0.write_pcm(bytes)
        }
    }
}

/// Windows AppContainer profile lifecycle (no-op placeholder on Unix).
pub mod sandbox {
    use std::io;

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct AppContainerProfile {
        pub name: String,
        pub sid: String,
    }

    impl AppContainerProfile {
        pub fn create_or_open(
            name: &str,
            display_name: &str,
            description: &str,
        ) -> io::Result<Self> {
            super::imp::appcontainer_create_or_open(name, display_name, description)
        }

        pub fn spawn_and_wait(&self, command_line: &str) -> io::Result<u32> {
            super::imp::appcontainer_spawn_and_wait(&self.name, command_line)
        }

        pub fn spawn_in_job(
            &self,
            command_line: &str,
            job: &crate::process::JobObject,
        ) -> io::Result<u32> {
            super::imp::appcontainer_spawn_in_job(&self.name, command_line, job.inner())
        }

        pub fn delete(name: &str) -> io::Result<()> {
            super::imp::appcontainer_delete(name)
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

    #[test]
    fn wave_format_matches_pcm_and_float() {
        let s16 = audio::make_wave_format(audio::AudioFormat {
            sample_rate: 48_000,
            channels: 2,
            float32: false,
        });
        assert_eq!(s16.w_format_tag, 1);
        assert_eq!(s16.n_block_align, 4);
        assert_eq!(s16.n_avg_bytes_per_sec, 192_000);

        let f32_fmt = audio::make_wave_format(audio::AudioFormat {
            sample_rate: 44_100,
            channels: 2,
            float32: true,
        });
        assert_eq!(f32_fmt.w_format_tag, 3);
        assert_eq!(f32_fmt.n_block_align, 8);
        assert_eq!(f32_fmt.n_avg_bytes_per_sec, 352_800);
        let _ = audio::output_device_count();
    }

    #[cfg(windows)]
    #[test]
    fn appcontainer_profile_lifecycle() {
        let name = format!("droiduin.test.{}", std::process::id());
        let profile = sandbox::AppContainerProfile::create_or_open(
            &name,
            "Droiduin Test",
            "Temporary sandbox test profile",
        )
        .expect("CreateAppContainerProfile should succeed on Windows");
        assert!(profile.sid.starts_with("S-1-15-2-"), "sid={}", profile.sid);
        let code = profile
            .spawn_and_wait("cmd.exe /C exit 0")
            .expect("AppContainer spawn_and_wait should succeed");
        assert_eq!(code, 0);
        let job = process::JobObject::new().expect("JobObject::new should succeed");
        let job_code = profile
            .spawn_in_job("cmd.exe /C exit 0", &job)
            .expect("AppContainer spawn_in_job should succeed");
        assert_eq!(job_code, 0);
        sandbox::AppContainerProfile::delete(&name)
            .expect("DeleteAppContainerProfile should succeed");
    }

    #[cfg(windows)]
    #[test]
    fn winmm_audio_opens_and_writes_silence_when_device_present() {
        if audio::output_device_count() == 0 {
            return;
        }
        let mut out = audio::AudioOut::open(audio::AudioFormat {
            sample_rate: 48_000,
            channels: 2,
            float32: false,
        })
        .expect("winmm AudioOut::open should succeed");
        let silence = vec![0u8; 3840];
        out.write_pcm(&silence)
            .expect("winmm write_pcm silence should succeed");
    }
}
