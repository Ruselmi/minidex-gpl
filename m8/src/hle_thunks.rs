// SPDX-License-Identifier: GPL-3.0-or-later
//! High-Level Emulation (HLE) thunk dispatcher for Android NDK shared libraries.
//! Intercepts guest calls routed through the HLE trampoline VA range.

use crate::arm64_jit::Arm64CpuState;
use crate::gpu_hw::HardwareGpu;
use crate::memory::GuestMemory;

#[derive(Default)]
pub struct HleRegistry {
    pub android_logs: Vec<(i32, String, String)>,
    pub call_count: u64,
    pub vk_instances: u64,
}

impl HleRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Dispatch a guest call to an imported symbol using AAPCS64 calling convention.
    /// Sets `cpu.x[0]` to the return value.
    pub fn dispatch(
        &mut self,
        symbol: &str,
        cpu: &mut Arm64CpuState,
        mem: &mut GuestMemory,
        gpu: Option<&mut HardwareGpu>,
    ) {
        self.call_count += 1;
        let ret: u64 = match symbol {
            // liblog.so
            "__android_log_write" => {
                let prio = cpu.x[0] as i32;
                let tag = mem.read_cstr(cpu.x[1], 128).unwrap_or_default();
                let msg = mem.read_cstr(cpu.x[2], 512).unwrap_or_default();
                self.android_logs.push((prio, tag, msg));
                0
            }
            "__android_log_print" => {
                let prio = cpu.x[0] as i32;
                let tag = mem.read_cstr(cpu.x[1], 128).unwrap_or_default();
                let fmt = mem.read_cstr(cpu.x[2], 512).unwrap_or_default();
                self.android_logs.push((prio, tag, fmt));
                0
            }

            // libc.so
            "malloc" => mem.malloc_simple(cpu.x[0]),
            "free" => 0,
            "memset" => {
                let dst = cpu.x[0];
                let val = (cpu.x[1] & 0xFF) as u8;
                let n = cpu.x[2] as usize;
                let buf = vec![val; n];
                let _ = mem.write_bytes(dst, &buf);
                dst
            }
            "memcpy" => {
                let dst = cpu.x[0];
                let src = cpu.x[1];
                let n = cpu.x[2] as usize;
                let mut buf = vec![0u8; n];
                if mem.read_bytes(src, &mut buf).is_ok() {
                    let _ = mem.write_bytes(dst, &buf);
                }
                dst
            }
            "strlen" => mem
                .read_cstr(cpu.x[0], 65536)
                .map(|s| s.len() as u64)
                .unwrap_or(0),
            "pthread_self" => 1,

            // libEGL.so
            "eglInitialize" => 1, // EGL_TRUE
            "eglSwapBuffers" => {
                if let Some(g) = gpu {
                    g.egl_swap_buffers();
                }
                1
            }

            // libGLESv2.so / libGLESv3.so
            "glClearColor" => {
                if let Some(g) = gpu {
                    // Float args passed in X0..X3 as IEEE-754 f32 bits in minimal trampoline ABI,
                    // OR in v[0..3] (low 32 bits of NEON/FP registers). Support v[] if non-zero.
                    let r = f32::from_bits(if cpu.v[0] != 0 { cpu.v[0] as u32 } else { cpu.x[0] as u32 });
                    let gr = f32::from_bits(if cpu.v[1] != 0 { cpu.v[1] as u32 } else { cpu.x[1] as u32 });
                    let b = f32::from_bits(if cpu.v[2] != 0 { cpu.v[2] as u32 } else { cpu.x[2] as u32 });
                    let a = f32::from_bits(if cpu.v[3] != 0 { cpu.v[3] as u32 } else { cpu.x[3] as u32 });
                    g.gl_clear_color(r, gr, b, a);
                }
                0
            }
            "glViewport" => {
                if let Some(g) = gpu {
                    g.gl_viewport(cpu.x[0] as i32, cpu.x[1] as i32, cpu.x[2] as i32, cpu.x[3] as i32);
                }
                0
            }
            "glClear" => {
                if let Some(g) = gpu {
                    g.gl_clear();
                }
                0
            }
            "glDrawArrays" => {
                if let Some(g) = gpu {
                    g.gl_draw_arrays(cpu.x[2] as u32);
                }
                0
            }

            // libvulkan.so
            "vkCreateInstance" => {
                self.vk_instances += 1;
                let out_ptr = cpu.x[2];
                if out_ptr != 0 {
                    let _ = mem.write_u64(out_ptr, 0x1000 + self.vk_instances);
                }
                0 // VK_SUCCESS
            }

            // libandroid.so
            "ANativeWindow_getWidth" => gpu.map(|g| g.width as u64).unwrap_or(1280),
            "ANativeWindow_getHeight" => gpu.map(|g| g.height as u64).unwrap_or(720),

            _ => {
                self.android_logs
                    .push((5, "minidex-hle".to_string(), format!("unhandled symbol: {symbol}")));
                0
            }
        };
        cpu.x[0] = ret;
    }
}
