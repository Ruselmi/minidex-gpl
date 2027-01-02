// SPDX-License-Identifier: GPL-3.0-or-later
//! AArch64 Linux/Bionic syscall dispatcher (`SVC #0`).

use crate::arm64_jit::Arm64CpuState;
use crate::memory::{GuestMemory, PROT_READ, PROT_WRITE};
use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddrV4, TcpStream};
use std::path::{Component, Path, PathBuf};

pub const SYS_UNLINKAT: u64 = 35;
pub const SYS_OPENAT: u64 = 56;
pub const SYS_CLOSE: u64 = 57;
pub const SYS_LSEEK: u64 = 62;
pub const SYS_READ: u64 = 63;
pub const SYS_WRITE: u64 = 64;
pub const SYS_FSTAT: u64 = 80;
pub const SYS_EXIT: u64 = 93;
pub const SYS_EXIT_GROUP: u64 = 94;
pub const SYS_SET_TID_ADDRESS: u64 = 96;
pub const SYS_FUTEX: u64 = 98;
pub const SYS_CLOCK_GETTIME: u64 = 113;
pub const SYS_UNAME: u64 = 160;
pub const SYS_GETPID: u64 = 172;
pub const SYS_GETTID: u64 = 178;
pub const SYS_SOCKET: u64 = 198;
pub const SYS_CONNECT: u64 = 203;
pub const SYS_SENDTO: u64 = 206;
pub const SYS_RECVFROM: u64 = 207;
pub const SYS_SETSOCKOPT: u64 = 208;
pub const SYS_SHUTDOWN: u64 = 210;
pub const SYS_BRK: u64 = 214;
pub const SYS_MUNMAP: u64 = 215;
pub const SYS_MMAP: u64 = 222;
pub const SYS_MPROTECT: u64 = 226;
pub const SYS_GETRANDOM: u64 = 278;

const AF_INET: u64 = 2;
const SOCK_STREAM: u64 = 1;

enum OpenFd {
    Memory(String, usize),
    HostFile(File),
    TcpSocket(Option<TcpStream>),
}

#[derive(Default)]
pub struct BionicSyscalls {
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub tpidr_el0: u64,
    pub pid: u64,
    pub tid: u64,
    pub tid_address: u64,
    pub futex_wakes: u64,
    pub futex_waits: u64,
    pub syscall_count: u64,
    pub vfs_files: HashMap<String, Vec<u8>>,
    host_mounts: Vec<(String, PathBuf)>,
    open_fds: HashMap<u64, OpenFd>,
    next_fd: u64,
    rng_state: u64,
}

impl BionicSyscalls {
    pub fn new() -> Self {
        Self {
            stdout: Vec::new(),
            stderr: Vec::new(),
            tpidr_el0: 0,
            pid: 1700,
            tid: 1701,
            tid_address: 0,
            futex_wakes: 0,
            futex_waits: 0,
            syscall_count: 0,
            vfs_files: HashMap::new(),
            host_mounts: Vec::new(),
            open_fds: HashMap::new(),
            next_fd: 10,
            rng_state: 0x9E37_79B9_7F4A_7C15,
        }
    }

    pub fn add_vfs_file(&mut self, path: impl Into<String>, data: Vec<u8>) {
        self.vfs_files.insert(path.into(), data);
    }

    /// Mount a real host directory under a guest path prefix (e.g. `"/data/data/app"`).
    /// Path traversal (`..`) is rejected with `EACCES` (-13).
    pub fn mount_host_dir(&mut self, guest_prefix: impl Into<String>, host_dir: PathBuf) {
        let prefix = guest_prefix.into().trim_end_matches('/').to_string();
        self.host_mounts.push((prefix, host_dir));
    }

    fn resolve_host_path(&self, guest_path: &str) -> Result<Option<PathBuf>, i64> {
        let norm = guest_path.replace('\\', "/");
        for comp in Path::new(&norm).components() {
            if matches!(comp, Component::ParentDir) {
                return Err(-13); // EACCES: block directory traversal outside sandbox
            }
        }
        for (prefix, host_root) in &self.host_mounts {
            if let Some(rel) = norm.strip_prefix(prefix.as_str()) {
                let rel_clean = rel.trim_start_matches('/');
                if rel_clean.is_empty() {
                    return Ok(Some(host_root.clone()));
                }
                return Ok(Some(host_root.join(rel_clean)));
            }
        }
        Ok(None)
    }

    fn next_rand_byte(&mut self) -> u8 {
        let mut x = self.rng_state;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.rng_state = x;
        ((x.wrapping_mul(0x2545_F491_4F6C_DD1D)) >> 56) as u8
    }

    pub fn stdout_str(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }

    pub fn handle(&mut self, cpu: &mut Arm64CpuState, mem: &mut GuestMemory) {
        self.syscall_count += 1;
        let nr = cpu.x[8];
        let a0 = cpu.x[0];
        let a1 = cpu.x[1];
        let a2 = cpu.x[2];

        let ret: i64 = match nr {
            SYS_READ => {
                let fd = a0;
                let buf_va = a1;
                let count = (a2 as usize).min(64 * 1024 * 1024);
                match self.open_fds.get_mut(&fd) {
                    Some(OpenFd::Memory(path, off)) => {
                        let Some(data) = self.vfs_files.get(path.as_str()) else {
                            cpu.x[0] = (-9i64) as u64;
                            return;
                        };
                        let avail = data.len().saturating_sub(*off);
                        let n = avail.min(count);
                        if n > 0 && mem.write_bytes(buf_va, &data[*off..*off + n]).is_err() {
                            -14 // EFAULT
                        } else {
                            *off += n;
                            n as i64
                        }
                    }
                    Some(OpenFd::HostFile(file)) => {
                        let mut tmp = vec![0u8; count];
                        match file.read(&mut tmp) {
                            Ok(n) => {
                                if n > 0 && mem.write_bytes(buf_va, &tmp[..n]).is_err() {
                                    -14
                                } else {
                                    n as i64
                                }
                            }
                            Err(_) => -5, // EIO
                        }
                    }
                    Some(OpenFd::TcpSocket(Some(stream))) => {
                        let mut tmp = vec![0u8; count];
                        match stream.read(&mut tmp) {
                            Ok(n) => {
                                if n > 0 && mem.write_bytes(buf_va, &tmp[..n]).is_err() {
                                    -14
                                } else {
                                    n as i64
                                }
                            }
                            Err(_) => -5, // EIO
                        }
                    }
                    Some(OpenFd::TcpSocket(None)) => -107, // ENOTCONN
                    None => -9, // EBADF
                }
            }
            SYS_LSEEK => {
                let fd = a0;
                let offset = a1 as i64;
                let whence = a2;
                match self.open_fds.get_mut(&fd) {
                    Some(OpenFd::Memory(path, cur)) => {
                        let len = self.vfs_files.get(path.as_str()).map(|d| d.len() as i64).unwrap_or(0);
                        let next = match whence {
                            0 => offset,
                            1 => (*cur as i64).saturating_add(offset),
                            2 => len.saturating_add(offset),
                            _ => -22,
                        };
                        if next < 0 {
                            -22
                        } else {
                            *cur = next as usize;
                            next
                        }
                    }
                    Some(OpenFd::HostFile(file)) => {
                        let pos = match whence {
                            0 if offset >= 0 => SeekFrom::Start(offset as u64),
                            1 => SeekFrom::Current(offset),
                            2 => SeekFrom::End(offset),
                            _ => {
                                cpu.x[0] = (-22i64) as u64;
                                return;
                            }
                        };
                        match file.seek(pos) {
                            Ok(new_pos) => new_pos as i64,
                            Err(_) => -22,
                        }
                    }
                    Some(OpenFd::TcpSocket(_)) => -29, // ESPIPE
                    None => -9,
                }
            }
            SYS_FSTAT => {
                let fd = a0;
                let stat_va = a1;
                let size = match self.open_fds.get(&fd) {
                    Some(OpenFd::Memory(path, _)) => {
                        self.vfs_files.get(path.as_str()).map(|d| d.len() as u64).unwrap_or(0)
                    }
                    Some(OpenFd::HostFile(file)) => {
                        file.metadata().map(|m| m.len()).unwrap_or(0)
                    }
                    Some(OpenFd::TcpSocket(_)) => 0,
                    None => {
                        cpu.x[0] = (-9i64) as u64;
                        return;
                    }
                };
                let _ = mem.write_bytes(stat_va, &[0u8; 128]);
                let _ = mem.write_u32(stat_va + 16, 0o100644); // st_mode (S_IFREG | 0644)
                let _ = mem.write_u64(stat_va + 48, size); // st_size
                0
            }
            SYS_WRITE => {
                let fd = a0;
                let buf_va = a1;
                let len = (a2 as usize).min(64 * 1024 * 1024);
                let mut tmp = vec![0u8; len];
                if mem.read_bytes(buf_va, &mut tmp).is_err() {
                    -14 // EFAULT
                } else if fd == 1 {
                    self.stdout.extend_from_slice(&tmp);
                    len as i64
                } else if fd == 2 {
                    self.stderr.extend_from_slice(&tmp);
                    len as i64
                } else if let Some(OpenFd::HostFile(file)) = self.open_fds.get_mut(&fd) {
                    match file.write_all(&tmp) {
                        Ok(()) => len as i64,
                        Err(_) => -5,
                    }
                } else if let Some(OpenFd::TcpSocket(sock)) = self.open_fds.get_mut(&fd) {
                    match sock {
                        Some(stream) => match stream.write(&tmp) {
                            Ok(n) => n as i64,
                            Err(_) => -32, // EPIPE
                        },
                        None => -107, // ENOTCONN
                    }
                } else {
                    -9
                }
            }
            SYS_OPENAT => {
                let path = mem.read_cstr(a1, 512).unwrap_or_default();
                let flags = a2 as u32;
                match self.resolve_host_path(&path) {
                    Err(errno) => errno,
                    Ok(Some(host_path)) => {
                        let write_mode = (flags & 0x3) != 0; // O_WRONLY or O_RDWR
                        let rdwr = (flags & 0x3) == 2;
                        let create = (flags & 0x40) != 0;
                        let trunc = (flags & 0x200) != 0;
                        if create {
                            if let Some(parent) = host_path.parent() {
                                let _ = std::fs::create_dir_all(parent);
                            }
                        }
                        let mut opts = OpenOptions::new();
                        if rdwr {
                            opts.read(true).write(true);
                        } else if write_mode {
                            opts.write(true);
                        } else {
                            opts.read(true);
                        }
                        opts.create(create).truncate(trunc);
                        match opts.open(&host_path) {
                            Ok(file) => {
                                let fd = self.next_fd.max(10);
                                self.next_fd = fd + 1;
                                self.open_fds.insert(fd, OpenFd::HostFile(file));
                                fd as i64
                            }
                            Err(_) => -2,
                        }
                    }
                    Ok(None) => {
                        if self.vfs_files.contains_key(&path) {
                            let fd = self.next_fd.max(10);
                            self.next_fd = fd + 1;
                            self.open_fds.insert(fd, OpenFd::Memory(path, 0));
                            fd as i64
                        } else {
                            -2 // ENOENT
                        }
                    }
                }
            }
            SYS_UNLINKAT => {
                let path = mem.read_cstr(a1, 512).unwrap_or_default();
                match self.resolve_host_path(&path) {
                    Err(errno) => errno,
                    Ok(Some(host_path)) => match std::fs::remove_file(&host_path) {
                        Ok(()) => 0,
                        Err(_) => -2,
                    },
                    Ok(None) => {
                        if self.vfs_files.remove(&path).is_some() {
                            0
                        } else {
                            -2
                        }
                    }
                }
            }
            SYS_CLOSE => {
                self.open_fds.remove(&a0);
                0
            }
            SYS_SOCKET => {
                let domain = a0;
                let sock_type = a1 & 0xf;
                if domain == AF_INET && sock_type == SOCK_STREAM {
                    let fd = self.next_fd.max(10);
                    self.next_fd = fd + 1;
                    self.open_fds.insert(fd, OpenFd::TcpSocket(None));
                    fd as i64
                } else if domain != AF_INET {
                    -97 // EAFNOSUPPORT
                } else {
                    -94 // ESOCKTNOSUPPORT
                }
            }
            SYS_CONNECT => {
                let fd = a0;
                let addr_va = a1;
                let addr_len = a2 as usize;
                if !matches!(self.open_fds.get(&fd), Some(OpenFd::TcpSocket(_))) {
                    cpu.x[0] = (if self.open_fds.contains_key(&fd) {
                        -88i64 // ENOTSOCK
                    } else {
                        -9i64 // EBADF
                    }) as u64;
                    return;
                }
                if addr_len < 16 {
                    cpu.x[0] = (-22i64) as u64; // EINVAL
                    return;
                }
                let mut sa = [0u8; 16];
                if mem.read_bytes(addr_va, &mut sa).is_err() {
                    cpu.x[0] = (-14i64) as u64; // EFAULT
                    return;
                }
                let sin_family = u16::from_le_bytes([sa[0], sa[1]]);
                if sin_family != AF_INET as u16 {
                    cpu.x[0] = (-97i64) as u64; // EAFNOSUPPORT
                    return;
                }
                let sin_port = u16::from_be_bytes([sa[2], sa[3]]);
                let sin_addr = [sa[4], sa[5], sa[6], sa[7]];
                let addr = SocketAddrV4::new(Ipv4Addr::from(sin_addr), sin_port);
                match TcpStream::connect(addr) {
                    Ok(stream) => {
                        if let Some(OpenFd::TcpSocket(slot)) = self.open_fds.get_mut(&fd) {
                            *slot = Some(stream);
                        }
                        0
                    }
                    Err(_) => -111, // ECONNREFUSED
                }
            }
            SYS_SENDTO => {
                let fd = a0;
                let buf_va = a1;
                let len = (a2 as usize).min(64 * 1024 * 1024);
                let mut tmp = vec![0u8; len];
                if mem.read_bytes(buf_va, &mut tmp).is_err() {
                    -14 // EFAULT
                } else {
                    match self.open_fds.get_mut(&fd) {
                        Some(OpenFd::TcpSocket(Some(stream))) => match stream.write(&tmp) {
                            Ok(n) => n as i64,
                            Err(_) => -32, // EPIPE
                        },
                        Some(OpenFd::TcpSocket(None)) => -107, // ENOTCONN
                        Some(_) => -88,                        // ENOTSOCK
                        None => -9,                            // EBADF
                    }
                }
            }
            SYS_RECVFROM => {
                let fd = a0;
                let buf_va = a1;
                let len = (a2 as usize).min(64 * 1024 * 1024);
                match self.open_fds.get_mut(&fd) {
                    Some(OpenFd::TcpSocket(Some(stream))) => {
                        let mut tmp = vec![0u8; len];
                        match stream.read(&mut tmp) {
                            Ok(n) => {
                                if n > 0 && mem.write_bytes(buf_va, &tmp[..n]).is_err() {
                                    -14 // EFAULT
                                } else {
                                    n as i64
                                }
                            }
                            Err(_) => -5, // EIO
                        }
                    }
                    Some(OpenFd::TcpSocket(None)) => -107, // ENOTCONN
                    Some(_) => -88,                        // ENOTSOCK
                    None => -9,                            // EBADF
                }
            }
            SYS_SETSOCKOPT => 0,
            SYS_SHUTDOWN => {
                let fd = a0;
                let how = match a1 {
                    0 => Shutdown::Read,
                    1 => Shutdown::Write,
                    _ => Shutdown::Both,
                };
                match self.open_fds.get_mut(&fd) {
                    Some(OpenFd::TcpSocket(Some(stream))) => {
                        let _ = stream.shutdown(how);
                        0
                    }
                    Some(OpenFd::TcpSocket(None)) => -107, // ENOTCONN
                    Some(_) => -88,                        // ENOTSOCK
                    None => -9,                            // EBADF
                }
            }
            SYS_GETRANDOM => {
                let buf_va = a0;
                let len = (a1 as usize).min(65536);
                let mut out = vec![0u8; len];
                for b in &mut out {
                    *b = self.next_rand_byte();
                }
                if len > 0 && mem.write_bytes(buf_va, &out).is_err() {
                    -14
                } else {
                    len as i64
                }
            }
            SYS_BRK => mem.brk(a0) as i64,
            SYS_MMAP => {
                let len = a1;
                let prot = if a2 == 0 { PROT_READ | PROT_WRITE } else { a2 as u32 };
                mem.mmap(a0, len, prot).map(|va| va as i64).unwrap_or(-12)
            }
            SYS_MUNMAP => mem.munmap(a0, a1),
            SYS_MPROTECT => mem.mprotect(a0, a1, a2 as u32),
            SYS_CLOCK_GETTIME => {
                let tp_va = a1;
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default();
                let _ = mem.write_u64(tp_va, now.as_secs());
                let _ = mem.write_u64(tp_va + 8, now.subsec_nanos() as u64);
                0
            }
            SYS_UNAME => {
                let buf = a0;
                let fields = [
                    "Linux",
                    "minidex-m8",
                    "6.18.0-android17",
                    "#1 SMP PREEMPT",
                    "aarch64",
                    "localdomain",
                ];
                for (idx, text) in fields.iter().enumerate() {
                    let off = buf + (idx * 65) as u64;
                    let _ = mem.write_bytes(off, &[0u8; 65]);
                    let _ = mem.write_cstr(off, text);
                }
                0
            }
            SYS_GETPID => self.pid as i64,
            SYS_GETTID => self.tid as i64,
            SYS_SET_TID_ADDRESS => {
                self.tid_address = a0;
                self.tid as i64
            }
            SYS_FUTEX => {
                let uaddr = a0;
                let op = a1 & 0x7F;
                match op {
                    0 => {
                        // FUTEX_WAIT
                        self.futex_waits = self.futex_waits.saturating_add(1);
                        let expected = a2 as u32;
                        match mem.read_u32(uaddr) {
                            Ok(cur) if cur != expected => -11, // EAGAIN
                            Ok(_) => 0,
                            Err(_) => -14, // EFAULT
                        }
                    }
                    1 => {
                        // FUTEX_WAKE
                        self.futex_wakes = self.futex_wakes.saturating_add(1);
                        a2 as i64
                    }
                    _ => 0,
                }
            }
            SYS_EXIT | SYS_EXIT_GROUP => {
                cpu.halted = 1;
                cpu.exit_code = a0 as i32;
                0
            }
            _ => -38, // ENOSYS
        };

        cpu.x[0] = ret as u64;
    }
}
