use std::env;
use std::ffi::c_void;
use std::io;
use std::path::PathBuf;
use std::ptr::{null, null_mut};

type Handle = *mut c_void;

const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
const PROCESS_TERMINATE: u32 = 0x0001;
const PROCESS_SET_QUOTA: u32 = 0x0100;
const STILL_ACTIVE: u32 = 259;
const JOB_OBJECT_EXTENDED_LIMIT_INFORMATION: i32 = 9;
const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x2000;

#[repr(C)]
#[derive(Default)]
struct JobObjectBasicLimitInformation {
    per_process_user_time_limit: i64,
    per_job_user_time_limit: i64,
    limit_flags: u32,
    minimum_working_set_size: usize,
    maximum_working_set_size: usize,
    active_process_limit: u32,
    affinity: usize,
    priority_class: u32,
    scheduling_class: u32,
}

#[repr(C)]
#[derive(Default)]
struct IoCounters {
    read_operation_count: u64,
    write_operation_count: u64,
    other_operation_count: u64,
    read_transfer_count: u64,
    write_transfer_count: u64,
    other_transfer_count: u64,
}

#[repr(C)]
#[derive(Default)]
struct JobObjectExtendedLimitInformation {
    basic_limit_information: JobObjectBasicLimitInformation,
    io_info: IoCounters,
    process_memory_limit: usize,
    job_memory_limit: usize,
    peak_process_memory_used: usize,
    peak_job_memory_used: usize,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn OpenProcess(desired_access: u32, inherit_handle: i32, process_id: u32) -> Handle;
    fn GetExitCodeProcess(process: Handle, exit_code: *mut u32) -> i32;
    fn TerminateProcess(process: Handle, exit_code: u32) -> i32;
    fn CloseHandle(object: Handle) -> i32;
    fn CreateJobObjectW(security_attrs: *const c_void, name: *const u16) -> Handle;
    fn SetInformationJobObject(
        job: Handle,
        info_class: i32,
        info: *const c_void,
        info_len: u32,
    ) -> i32;
    fn AssignProcessToJobObject(job: Handle, process: Handle) -> i32;
}

pub fn default_data_dir() -> io::Result<PathBuf> {
    if let Some(local) = env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
        return Ok(PathBuf::from(local).join("Droiduin"));
    }
    if let Some(home) = env::var_os("USERPROFILE").filter(|v| !v.is_empty()) {
        return Ok(PathBuf::from(home).join(".droiduin"));
    }
    Err(io::Error::new(
        io::ErrorKind::NotFound,
        "neither LOCALAPPDATA nor USERPROFILE is set",
    ))
}

pub fn is_pid_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        return false;
    }
    let mut exit_code: u32 = 0;
    let ok = unsafe { GetExitCodeProcess(handle, &mut exit_code) };
    unsafe { CloseHandle(handle) };
    ok != 0 && exit_code == STILL_ACTIVE
}

pub fn terminate_pid(pid: u32) -> io::Result<()> {
    if pid == 0 {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid pid"));
    }
    let handle = unsafe { OpenProcess(PROCESS_TERMINATE, 0, pid) };
    if handle.is_null() {
        return Err(io::Error::last_os_error());
    }
    let ok = unsafe { TerminateProcess(handle, 1) };
    let err = io::Error::last_os_error();
    unsafe { CloseHandle(handle) };
    if ok != 0 { Ok(()) } else { Err(err) }
}

#[derive(Debug)]
pub struct JobObject {
    handle: Handle,
}

unsafe impl Send for JobObject {}
unsafe impl Sync for JobObject {}

impl JobObject {
    pub fn new() -> io::Result<Self> {
        let handle = unsafe { CreateJobObjectW(null(), null()) };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        let mut info = JobObjectExtendedLimitInformation::default();
        info.basic_limit_information.limit_flags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let ok = unsafe {
            SetInformationJobObject(
                handle,
                JOB_OBJECT_EXTENDED_LIMIT_INFORMATION,
                (&info as *const JobObjectExtendedLimitInformation).cast(),
                std::mem::size_of::<JobObjectExtendedLimitInformation>() as u32,
            )
        };
        if ok == 0 {
            let err = io::Error::last_os_error();
            unsafe { CloseHandle(handle) };
            return Err(err);
        }
        Ok(Self { handle })
    }

    pub fn assign_pid(&self, pid: u32) -> io::Result<()> {
        let process = unsafe { OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, 0, pid) };
        if process.is_null() {
            return Err(io::Error::last_os_error());
        }
        let res = self.assign_handle(process);
        unsafe { CloseHandle(process) };
        res
    }

    pub(crate) fn assign_handle(&self, process: Handle) -> io::Result<()> {
        let ok = unsafe { AssignProcessToJobObject(self.handle, process) };
        if ok != 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }
}

impl Drop for JobObject {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe { CloseHandle(self.handle) };
            self.handle = null_mut();
        }
    }
}

// --- WinMM audio output ---

const WAVE_MAPPER: u32 = u32::MAX;
const MMSYSERR_NOERROR: u32 = 0;

#[repr(C)]
struct WaveHdr {
    lp_data: *mut u8,
    dw_buffer_length: u32,
    dw_bytes_recorded: u32,
    dw_user: usize,
    dw_flags: u32,
    dw_loops: u32,
    lp_next: *mut WaveHdr,
    reserved: usize,
}

#[link(name = "winmm")]
unsafe extern "system" {
    fn waveOutGetNumDevs() -> u32;
    fn waveOutOpen(
        phwo: *mut Handle,
        u_device_id: u32,
        pwfx: *const crate::audio::WaveFormatEx,
        dw_callback: usize,
        dw_instance: usize,
        fdw_open: u32,
    ) -> u32;
    fn waveOutPrepareHeader(hwo: Handle, pwh: *mut WaveHdr, cbwh: u32) -> u32;
    fn waveOutUnprepareHeader(hwo: Handle, pwh: *mut WaveHdr, cbwh: u32) -> u32;
    fn waveOutWrite(hwo: Handle, pwh: *mut WaveHdr, cbwh: u32) -> u32;
    fn waveOutReset(hwo: Handle) -> u32;
    fn waveOutClose(hwo: Handle) -> u32;
}

pub fn audio_output_device_count() -> u32 {
    unsafe { waveOutGetNumDevs() }
}

pub struct AudioOut {
    handle: Handle,
}

impl AudioOut {
    pub fn open(fmt: crate::audio::AudioFormat) -> io::Result<Self> {
        let wfx = crate::audio::make_wave_format(fmt);
        let mut handle: Handle = null_mut();
        let rc = unsafe { waveOutOpen(&mut handle, WAVE_MAPPER, &wfx, 0, 0, 0) };
        if rc != MMSYSERR_NOERROR || handle.is_null() {
            return Err(io::Error::other(format!("waveOutOpen failed ({rc})")));
        }
        Ok(Self { handle })
    }

    pub fn write_pcm(&mut self, bytes: &[u8]) -> io::Result<()> {
        let mut buf = bytes.to_vec().into_boxed_slice();
        let mut hdr = Box::new(WaveHdr {
            lp_data: buf.as_mut_ptr(),
            dw_buffer_length: buf.len() as u32,
            dw_bytes_recorded: 0,
            dw_user: 0,
            dw_flags: 0,
            dw_loops: 0,
            lp_next: null_mut(),
            reserved: 0,
        });
        let prep =
            unsafe { waveOutPrepareHeader(self.handle, &mut *hdr, size_of::<WaveHdr>() as u32) };
        if prep != MMSYSERR_NOERROR {
            return Err(io::Error::other(format!(
                "waveOutPrepareHeader failed ({prep})"
            )));
        }
        let wr = unsafe { waveOutWrite(self.handle, &mut *hdr, size_of::<WaveHdr>() as u32) };
        let _ = unsafe { waveOutReset(self.handle) };
        let _ = unsafe { waveOutUnprepareHeader(self.handle, &mut *hdr, size_of::<WaveHdr>() as u32) };
        if wr == MMSYSERR_NOERROR {
            Ok(())
        } else {
            Err(io::Error::other(format!("waveOutWrite failed ({wr})")))
        }
    }
}

impl Drop for AudioOut {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                waveOutReset(self.handle);
                waveOutClose(self.handle);
            }
            self.handle = null_mut();
        }
    }
}

// --- Win32 AppContainer sandbox ---

const HRESULT_ALREADY_EXISTS: i32 = 0x8007_00B7_u32 as i32;

#[link(name = "userenv")]
unsafe extern "system" {
    fn CreateAppContainerProfile(
        psz_app_container_name: *const u16,
        psz_display_name: *const u16,
        psz_description: *const u16,
        p_capabilities: *const c_void,
        dw_capability_count: u32,
        pp_sid_app_container_sid: *mut Handle,
    ) -> i32;
    fn DeleteAppContainerProfile(psz_app_container_name: *const u16) -> i32;
    fn DeriveAppContainerSidFromAppContainerName(
        psz_app_container_name: *const u16,
        pp_sid_app_container_sid: *mut Handle,
    ) -> i32;
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn ConvertSidToStringSidW(sid: Handle, string_sid: *mut *mut u16) -> i32;
    fn FreeSid(p_sid: Handle) -> Handle;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LocalFree(h_mem: Handle) -> Handle;
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

pub fn appcontainer_create_or_open(
    name: &str,
    display_name: &str,
    description: &str,
) -> io::Result<crate::sandbox::AppContainerProfile> {
    let w_name = to_wide(name);
    let w_disp = to_wide(display_name);
    let w_desc = to_wide(description);
    let mut sid: Handle = null_mut();
    let hr = unsafe {
        CreateAppContainerProfile(
            w_name.as_ptr(),
            w_disp.as_ptr(),
            w_desc.as_ptr(),
            null(),
            0,
            &mut sid,
        )
    };
    if hr == HRESULT_ALREADY_EXISTS {
        let hr2 = unsafe { DeriveAppContainerSidFromAppContainerName(w_name.as_ptr(), &mut sid) };
        if hr2 != 0 || sid.is_null() {
            return Err(io::Error::other(format!(
                "DeriveAppContainerSidFromAppContainerName failed: 0x{:08x}",
                hr2 as u32
            )));
        }
    } else if hr != 0 || sid.is_null() {
        return Err(io::Error::other(format!(
            "CreateAppContainerProfile failed: 0x{:08x}",
            hr as u32
        )));
    }
    let mut sid_str_ptr: *mut u16 = null_mut();
    let ok = unsafe { ConvertSidToStringSidW(sid, &mut sid_str_ptr) };
    let sid_string = if ok != 0 && !sid_str_ptr.is_null() {
        let mut len = 0usize;
        while unsafe { *sid_str_ptr.add(len) } != 0 {
            len += 1;
        }
        let slice = unsafe { std::slice::from_raw_parts(sid_str_ptr, len) };
        let s = String::from_utf16_lossy(slice);
        unsafe { LocalFree(sid_str_ptr.cast()) };
        s
    } else {
        unsafe { FreeSid(sid) };
        return Err(io::Error::last_os_error());
    };
    unsafe { FreeSid(sid) };
    Ok(crate::sandbox::AppContainerProfile {
        name: name.to_owned(),
        sid: sid_string,
    })
}

pub fn appcontainer_delete(name: &str) -> io::Result<()> {
    let w_name = to_wide(name);
    let hr = unsafe { DeleteAppContainerProfile(w_name.as_ptr()) };
    if hr == 0 {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "DeleteAppContainerProfile failed: 0x{:08x}",
            hr as u32
        )))
    }
}

const CREATE_SUSPENDED: u32 = 0x0000_0004;
const EXTENDED_STARTUPINFO_PRESENT: u32 = 0x0008_0000;
const PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES: usize = 0x0002_0009;
const WAIT_TIMEOUT_MS: u32 = 10_000;

#[repr(C)]
struct SecurityCapabilities {
    app_container_sid: Handle,
    capabilities: *mut c_void,
    capability_count: u32,
    reserved: u32,
}

#[repr(C)]
struct StartupInfoW {
    cb: u32,
    lp_reserved: *mut u16,
    lp_desktop: *mut u16,
    lp_title: *mut u16,
    dw_x: u32,
    dw_y: u32,
    dw_x_size: u32,
    dw_y_size: u32,
    dw_x_count_chars: u32,
    dw_y_count_chars: u32,
    dw_fill_attribute: u32,
    dw_flags: u32,
    w_show_window: u16,
    cb_reserved2: u16,
    lp_reserved2: *mut u8,
    h_std_input: Handle,
    h_std_output: Handle,
    h_std_error: Handle,
}

#[repr(C)]
struct StartupInfoExW {
    startup_info: StartupInfoW,
    lp_attribute_list: *mut c_void,
}

#[repr(C)]
struct ProcessInformation {
    h_process: Handle,
    h_thread: Handle,
    dw_process_id: u32,
    dw_thread_id: u32,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn InitializeProcThreadAttributeList(
        lp_attribute_list: *mut c_void,
        dw_attribute_count: u32,
        dw_flags: u32,
        lp_size: *mut usize,
    ) -> i32;
    fn UpdateProcThreadAttribute(
        lp_attribute_list: *mut c_void,
        dw_flags: u32,
        attribute: usize,
        lp_value: *mut c_void,
        cb_size: usize,
        lp_previous_value: *mut c_void,
        lp_return_size: *mut usize,
    ) -> i32;
    fn DeleteProcThreadAttributeList(lp_attribute_list: *mut c_void);
    fn CreateProcessW(
        lp_application_name: *const u16,
        lp_command_line: *mut u16,
        lp_process_attributes: *const c_void,
        lp_thread_attributes: *const c_void,
        b_inherit_handles: i32,
        dw_creation_flags: u32,
        lp_environment: *const c_void,
        lp_current_directory: *const u16,
        lp_startup_info: *mut StartupInfoW,
        lp_process_information: *mut ProcessInformation,
    ) -> i32;
    fn WaitForSingleObject(h_handle: Handle, dw_milliseconds: u32) -> u32;
    fn ResumeThread(h_thread: Handle) -> u32;
}

pub fn appcontainer_spawn_and_wait(profile_name: &str, command_line: &str) -> io::Result<u32> {
    appcontainer_spawn_inner(profile_name, command_line, None)
}

pub fn appcontainer_spawn_in_job(
    profile_name: &str,
    command_line: &str,
    job: &JobObject,
) -> io::Result<u32> {
    appcontainer_spawn_inner(profile_name, command_line, Some(job))
}

fn appcontainer_spawn_inner(
    profile_name: &str,
    command_line: &str,
    job: Option<&JobObject>,
) -> io::Result<u32> {
    let w_name = to_wide(profile_name);
    let mut sid: Handle = null_mut();
    let hr = unsafe { DeriveAppContainerSidFromAppContainerName(w_name.as_ptr(), &mut sid) };
    if hr != 0 || sid.is_null() {
        return Err(io::Error::other(format!(
            "DeriveAppContainerSidFromAppContainerName failed: 0x{:08x}",
            hr as u32
        )));
    }

    let mut caps = SecurityCapabilities {
        app_container_sid: sid,
        capabilities: null_mut(),
        capability_count: 0,
        reserved: 0,
    };

    let mut attr_size: usize = 0;
    unsafe {
        InitializeProcThreadAttributeList(null_mut(), 1, 0, &mut attr_size);
    }
    let mut attr_buf = vec![0u8; attr_size.max(8)];
    let attr_list = attr_buf.as_mut_ptr().cast::<c_void>();
    if unsafe { InitializeProcThreadAttributeList(attr_list, 1, 0, &mut attr_size) } == 0 {
        let err = io::Error::last_os_error();
        unsafe { FreeSid(sid) };
        return Err(err);
    }

    if unsafe {
        UpdateProcThreadAttribute(
            attr_list,
            0,
            PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES,
            (&mut caps as *mut SecurityCapabilities).cast(),
            size_of::<SecurityCapabilities>(),
            null_mut(),
            null_mut(),
        )
    } == 0
    {
        let err = io::Error::last_os_error();
        unsafe {
            DeleteProcThreadAttributeList(attr_list);
            FreeSid(sid);
        }
        return Err(err);
    }

    let mut si: StartupInfoExW = unsafe { std::mem::zeroed() };
    si.startup_info.cb = size_of::<StartupInfoExW>() as u32;
    si.lp_attribute_list = attr_list;
    let mut pi: ProcessInformation = unsafe { std::mem::zeroed() };
    let mut cmd_w = to_wide(command_line);

    let flags = EXTENDED_STARTUPINFO_PRESENT | if job.is_some() { CREATE_SUSPENDED } else { 0 };
    let ok = unsafe {
        CreateProcessW(
            null(),
            cmd_w.as_mut_ptr(),
            null(),
            null(),
            0,
            flags,
            null(),
            null(),
            &mut si.startup_info,
            &mut pi,
        )
    };
    let create_err = io::Error::last_os_error();
    unsafe {
        DeleteProcThreadAttributeList(attr_list);
        FreeSid(sid);
    }
    if ok == 0 {
        return Err(create_err);
    }

    if let Some(j) = job {
        if let Err(e) = j.assign_handle(pi.h_process) {
            unsafe {
                TerminateProcess(pi.h_process, 1);
                CloseHandle(pi.h_thread);
                CloseHandle(pi.h_process);
            }
            return Err(e);
        }
        unsafe { ResumeThread(pi.h_thread) };
    }

    unsafe { WaitForSingleObject(pi.h_process, WAIT_TIMEOUT_MS) };
    let mut exit_code: u32 = u32::MAX;
    let got_code = unsafe { GetExitCodeProcess(pi.h_process, &mut exit_code) };
    let code_err = io::Error::last_os_error();
    unsafe {
        CloseHandle(pi.h_thread);
        CloseHandle(pi.h_process);
    }
    if got_code != 0 {
        Ok(exit_code)
    } else {
        Err(code_err)
    }
}
