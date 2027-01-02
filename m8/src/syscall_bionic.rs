// SPDX-License-Identifier: GPL-3.0-or-later
//! AArch64 Linux/Bionic syscall dispatcher (`SVC #0`).

use crate::arm64_jit::Arm64CpuState;
use crate::memory::{GuestMemory, PROT_READ, PROT_WRITE};

pub const SYS_OPENAT: u64 = 56;
pub const SYS_CLOSE: u64 = 57;
pub const SYS_WRITE: u64 = 64;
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

#[derive(Default)]
pub struct BionicSyscalls {
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub tpidr_el0: u64,
    pub pid: u64,
    pub tid: u64,
    pub syscall_count: u64,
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
        }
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
            SYS_OPENAT => -2, // ENOENT stub until VFS wired
            SYS_CLOSE => 0,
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
