// SPDX-License-Identifier: GPL-3.0-or-later
//! `m8run --probe [--out <path.png>]` — verifies real host GPU (wgpu DX12/Vulkan),
//! probes optional ANGLE DLLs, compiles & executes an AArch64 program via
//! Cranelift JIT, drives GLES HLE thunks to render a hardware triangle PNG.

use anyhow::Result;
use minidex_m8::memory::{PROT_EXEC, PROT_READ};
use minidex_m8::M8Runtime;
use std::path::PathBuf;
use std::time::Instant;

/// Encode a tiny AArch64 program:
/// 1) Computes fib(20) in X0 (6765)
/// 2) Calls HLE `glClear`, `glDrawArrays(TRIANGLES, 0, 3)`, `eglSwapBuffers`
/// 3) Returns X0 = 6765
fn build_probe_arm64_code(
    slot_clear: u64,
    slot_draw: u64,
    slot_swap: u64,
) -> Vec<u32> {
    let movz64 = |rd: u32, imm16: u16, hw: u32| -> u32 {
        0xD280_0000 | (hw << 21) | ((imm16 as u32) << 5) | rd
    };
    let movk64 = |rd: u32, imm16: u16, hw: u32| -> u32 {
        0xF280_0000 | (hw << 21) | ((imm16 as u32) << 5) | rd
    };
    let push_addr = |code: &mut Vec<u32>, rd: u32, va: u64| {
        code.push(movz64(rd, (va & 0xFFFF) as u16, 0));
        code.push(movk64(rd, ((va >> 16) & 0xFFFF) as u16, 1));
        code.push(movk64(rd, ((va >> 32) & 0xFFFF) as u16, 2));
        code.push(movk64(rd, ((va >> 48) & 0xFFFF) as u16, 3));
    };
    let add_reg = |rd: u32, rn: u32, rm: u32| -> u32 {
        0x8B00_0000 | (rm << 16) | (rn << 5) | rd
    };
    let orr_mov = |rd: u32, rm: u32| -> u32 {
        0xAA00_03E0 | (rm << 16) | rd
    };
    let subs_imm = |rd: u32, rn: u32, imm: u32| -> u32 {
        0xF100_0000 | (imm << 10) | (rn << 5) | rd
    };
    let blr = |rn: u32| -> u32 { 0xD63F_0000 | (rn << 5) };
    let stp_pre = |rt1: u32, rt2: u32, imm7: i32| -> u32 {
        0xA980_0000 | (((imm7 as u32) & 0x7F) << 15) | (rt2 << 10) | (31 << 5) | rt1
    };
    let ldp_post = |rt1: u32, rt2: u32, imm7: i32| -> u32 {
        0xA8C0_0000 | (((imm7 as u32) & 0x7F) << 15) | (rt2 << 10) | (31 << 5) | rt1
    };

    let mut code = Vec::new();
    // Save X29/X30 on stack.
    code.push(stp_pre(29, 30, -2)); // STP X29, X30, [SP, #-16]!
    // fib(20): x19=a=0, x20=b=1, x21=count=20
    code.push(movz64(19, 0, 0));
    code.push(movz64(20, 1, 0));
    code.push(movz64(21, 20, 0));
    // loop:
    let loop_idx = code.len();
    code.push(add_reg(22, 19, 20)); // x22 = a + b
    code.push(orr_mov(19, 20));     // a = b
    code.push(orr_mov(20, 22));     // b = x22
    code.push(subs_imm(21, 21, 1)); // count -= 1
    let rel = (loop_idx as i32) - (code.len() as i32);
    let imm19 = (rel as u32) & 0x7_FFFF;
    code.push(0x5400_0001 | (imm19 << 5)); // B.NE loop

    // Call glClear(0x4000)
    code.push(movz64(0, 0x4000, 0));
    push_addr(&mut code, 9, slot_clear);
    code.push(blr(9));

    // Call glDrawArrays(GL_TRIANGLES=4, 0, 3)
    code.push(movz64(0, 4, 0));
    code.push(movz64(1, 0, 0));
    code.push(movz64(2, 3, 0));
    push_addr(&mut code, 9, slot_draw);
    code.push(blr(9));

    // Call eglSwapBuffers(0, 0)
    code.push(movz64(0, 0, 0));
    code.push(movz64(1, 0, 0));
    push_addr(&mut code, 9, slot_swap);
    code.push(blr(9));

    // Return fib(20) in X0
    code.push(orr_mov(0, 19));
    code.push(ldp_post(29, 30, 2)); // LDP X29, X30, [SP], #16
    code.push(0xD65F_03C0);         // RET
    code
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let mut out_path = PathBuf::from("m8_probe.png");
    let mut i = 1;
    while i < args.len() {
        if args[i] == "--out" && i + 1 < args.len() {
            out_path = PathBuf::from(&args[i + 1]);
            i += 2;
        } else {
            i += 1;
        }
    }

    let t0 = Instant::now();
    let mut rt = M8Runtime::new(Some((640, 480)))?;
    let init_ms = t0.elapsed().as_secs_f64() * 1000.0;

    if let Some(ref gpu) = rt.gpu {
        println!(
            "[GPU] {} | backend={} | type={} | {}x{}",
            gpu.adapter_name, gpu.backend_name, gpu.device_type, gpu.width, gpu.height
        );
        println!("[GPU] init={init_ms:.1}ms");
    }
    println!(
        "[ANGLE] available={} | {}",
        rt.angle.available, rt.angle.note
    );

    let slot_clear = rt.mem.allocate_hle_slot("glClear")?;
    let slot_draw = rt.mem.allocate_hle_slot("glDrawArrays")?;
    let slot_swap = rt.mem.allocate_hle_slot("eglSwapBuffers")?;

    let code_va = 0x0040_0000u64;
    let insns = build_probe_arm64_code(slot_clear, slot_draw, slot_swap);
    let mut bytes = Vec::with_capacity(insns.len() * 4);
    for w in insns {
        bytes.extend_from_slice(&w.to_le_bytes());
    }
    rt.mem.alloc_at(code_va, bytes.len() as u64, PROT_READ | PROT_EXEC)?;
    rt.mem.write_bytes(code_va, &bytes)?;

    let t1 = Instant::now();
    let stats = rt.call(code_va, 10_000)?;
    let run_ms = t1.elapsed().as_secs_f64() * 1000.0;

    println!(
        "[JIT] fib(20)={} | blocks={} (compiled={}) | hle_calls={} | run={run_ms:.2}ms",
        rt.cpu.x[0], stats.blocks_executed, stats.blocks_compiled, stats.hle_calls
    );

    if let Some(ref gpu) = rt.gpu {
        let (non_black, total) = gpu.save_png(&out_path)?;
        let pct = (non_black as f64 * 100.0) / (total.max(1) as f64);
        println!(
            "[PNG] saved={} | non_black={non_black}/{total} ({pct:.1}%) | draws={} swaps={}",
            out_path.display(),
            gpu.draw_calls,
            gpu.swaps
        );
    }

    Ok(())
}
