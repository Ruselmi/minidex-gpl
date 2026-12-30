use std::env;
use std::io;
use std::path::PathBuf;

const SIGKILL: i32 = 9;

unsafe extern "C" {
    fn kill(pid: i32, sig: i32) -> i32;
}

pub fn default_data_dir() -> io::Result<PathBuf> {
    let home = env::var_os("HOME").ok_or_else(|| {
        io::Error::new(io::ErrorKind::NotFound, "HOME environment variable is not set")
    })?;
    Ok(PathBuf::from(home).join(".droiduin"))
}

pub fn is_pid_alive(pid: u32) -> bool {
    let Ok(pid) = i32::try_from(pid) else {
        return false;
    };
    if pid <= 0 {
        return false;
    }
    let rc = unsafe { kill(pid, 0) };
    if rc == 0 {
        return true;
    }
    // EPERM (1 on Linux/macOS) means the process exists but belongs to another user.
    io::Error::last_os_error().raw_os_error() == Some(1)
}

pub fn terminate_pid(pid: u32) -> io::Result<()> {
    let pid = i32::try_from(pid)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "pid out of range"))?;
    if pid <= 0 {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid pid"));
    }
    if unsafe { kill(pid, SIGKILL) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[derive(Debug)]
pub struct JobObject;

impl JobObject {
    pub fn new() -> io::Result<Self> {
        Ok(Self)
    }

    pub fn assign_pid(&self, _pid: u32) -> io::Result<()> {
        Ok(())
    }
}

pub fn audio_output_device_count() -> u32 {
    0
}

pub struct AudioOut;

impl AudioOut {
    pub fn open(_fmt: crate::audio::AudioFormat) -> io::Result<Self> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "winmm audio is Windows-only",
        ))
    }

    pub fn write_pcm(&mut self, _bytes: &[u8]) -> io::Result<()> {
        Ok(())
    }
}

pub fn appcontainer_create_or_open(
    _name: &str,
    _display_name: &str,
    _description: &str,
) -> io::Result<crate::sandbox::AppContainerProfile> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "AppContainer is Windows-only",
    ))
}

pub fn appcontainer_spawn_and_wait(_profile_name: &str, _command_line: &str) -> io::Result<u32> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "AppContainer is Windows-only",
    ))
}

pub fn appcontainer_spawn_in_job(
    _profile_name: &str,
    _command_line: &str,
    _job: &JobObject,
) -> io::Result<u32> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "AppContainer is Windows-only",
    ))
}

pub fn appcontainer_delete(_name: &str) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "AppContainer is Windows-only",
    ))
}
