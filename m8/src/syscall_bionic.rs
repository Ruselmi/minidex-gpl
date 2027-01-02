// SPDX-License-Identifier: GPL-3.0-or-later
//! AArch64 Linux/Bionic syscall dispatcher (`SVC #0`).

use crate::arm64_jit::Arm64CpuState;
use crate::memory::{GuestMemory, PROT_READ, PROT_WRITE};
use std::collections::HashMap;

pub const SYS_OPENAT: u64 = 56;
pub const SYS_CLOSE: u64 = 57;
pub const SYS_LSEEK: u64 = 62;
pub const SYS_READ: u64 = 63;
pub const SYS_WRITE: u64 = 64;
pub const SYS_FSTAT: u64 = 80;
pub const SYS_EXIT: u64 = 93;
pub const SYS_EXIT_GROUP: u64 = 94;
pub const SYS_FUTEX: u64 = 98;
pub const SYS_CLOCK_GETTIME: u64 = 113;
pub const SYS_UNAME: u64 = 160;
pub const SYS_GETPID: u64 = 172;
pub const SYS_GETTID: u64 = 178;
pub const SYS_BRK: u64 = 214;
pub const SYS_MUNMAP: u64 = 215;
pub const SYS_MMAP: u64 = 222;
pub const SYS_MPROTECT: u64 = 226;
pub const SYS_GETRANDOM: u64 = 278;

#[derive(Default)]
pub struct BionicSyscalls {
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub tpidr_el0: u64,
    pub pid: u64,
    pub tid: u64,
    pub syscall_count: u64,
    pub vfs_files: HashMap<String, Vec<u8>>,
    open_fds: HashMap<u64, (String, usize)>,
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
            syscall_count: 0,
            vfs_files: HashMap::new(),
            open_fds: HashMap::new(),
            next_fd: 10,
            rng_state: 0x9E37_79B9_7F4A_7C15,
        }
    }

    pub fn add_vfs_file(&mut self, path: impl Into<String>, data: Vec<u8>) {
        self.vfs_files.insert(path.into(), data);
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
                let count = a2 as usize;
                let Some((path, off)) = self.open_fds.get(&fd).cloned() else {
                    cpu.x[0] = (-9i64) as u64; // EBADF
                    return;
                };
                let Some(data) = self.vfs_files.get(&path) else {
                    cpu.x[0] = (-9i64) as u64;
                    return;
                };
                let avail = data.len().saturating_sub(off);
                let n = avail.min(count);
                if n > 0 && mem.write_bytes(buf_va, &data[off..off + n]).is_err() {
                    -14 // EFAULT
                } else {
                    if let Some(entry) = self.open_fds.get_mut(&fd) {
                        entry.1 = off + n;
                    }
                    n as i64
                }
            }
            SYS_LSEEK => {
                let fd = a0;
                let offset = a1 as i64;
                let whence = a2;
                let Some((path, cur)) = self.open_fds.get(&fd).cloned() else {
                    cpu.x[0] = (-9i64) as u64;
                    return;
                };
                let len = self.vfs_files.get(&path).map(|d| d.len() as i64).unwrap_or(0);
                let next = match whence {
                    0 => offset,
                    1 => (cur as i64).saturating_add(offset),
                    2 => len.saturating_add(offset),
                    _ => -22, // EINVAL
                };
                if next < 0 {
                    -22
                } else {
                    if let Some(entry) = self.open_fds.get_mut(&fd) {
                        entry.1 = next as usize;
                    }
                    next
                }
            }
            SYS_FSTAT => {
                let fd = a0;
                let stat_va = a1;
                let Some((path, _)) = self.open_fds.get(&fd) else {
                    cpu.x[0] = (-9i64) as u64;
                    return;
                };
                let size = self.vfs_files.get(path).map(|d| d.len() as u64).unwrap_or(0);
                let _ = mem.write_bytes(stat_va, &[0u8; 128]);
                let _ = mem.write_u32(stat_va + 16, 0o100644); // st_mode (S_IFREG | 0644)
                let _ = mem.write_u64(stat_va + 48, size); // st_size
                0
            }
            SYS_WRITE => {
                let fd = a0;
                let buf_va = a1;
                let len = a2 as usize;
                let mut tmp = vec![0u8; len];
                if mem.read_bytes(buf_va, &mut tmp).is_ok() {
                    if fd == 1 {
                        self.stdout.extend_from_slice(&tmp);
                    } else if fd == 2 {
                        self.stderr.extend_from_slice(&tmp);
                    }
                    len as i64
                } else {
                    -14 // EFAULT
                }
            }
            SYS_OPENAT => {
                let path = mem.read_cstr(a1, 512).unwrap_or_default();
                if self.vfs_files.contains_key(&path) {
                    let fd = self.next_fd.max(10);
                    self.next_fd = fd + 1;
                    self.open_fds.insert(fd, (path, 0));
                    fd as i64
                } else {
                    -2 // ENOENT
                }
            }
            SYS_CLOSE => {
                self.open_fds.remove(&a0);
                0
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
            SYS_FUTEX => 0,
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
