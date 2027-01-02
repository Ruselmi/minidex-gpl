// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_m8::elf64::{
    Elf64Image, DT_JMPREL, DT_NEEDED, DT_NULL, DT_PLTRELSZ, DT_STRSZ, DT_STRTAB, DT_SYMENT,
    DT_SYMTAB, ELFCLASS64, ELFDATA2LSB, ELF_MAGIC, EM_AARCH64, PF_R, PF_W, PF_X, PT_DYNAMIC,
    PT_LOAD, R_AARCH64_JUMP_SLOT,
};
use minidex_m8::memory::{PROT_EXEC, PROT_READ, PROT_WRITE};
use minidex_m8::M8Runtime;

fn movz64(rd: u32, imm16: u16, hw: u32) -> u32 {
    0xD280_0000 | (hw << 21) | ((imm16 as u32) << 5) | rd
}
fn movk64(rd: u32, imm16: u16, hw: u32) -> u32 {
    0xF280_0000 | (hw << 21) | ((imm16 as u32) << 5) | rd
}
fn add_reg(rd: u32, rn: u32, rm: u32) -> u32 {
    0x8B00_0000 | (rm << 16) | (rn << 5) | rd
}
fn orr_mov(rd: u32, rm: u32) -> u32 {
    0xAA00_03E0 | (rm << 16) | rd
}
fn subs_imm(rd: u32, rn: u32, imm: u32) -> u32 {
    0xF100_0000 | (imm << 10) | (rn << 5) | rd
}
fn stp_pre(rt1: u32, rt2: u32, imm7: i32) -> u32 {
    0xA980_0000 | (((imm7 as u32) & 0x7F) << 15) | (rt2 << 10) | (31 << 5) | rt1
}
fn ldp_post(rt1: u32, rt2: u32, imm7: i32) -> u32 {
    0xA8C0_0000 | (((imm7 as u32) & 0x7F) << 15) | (rt2 << 10) | (31 << 5) | rt1
}
fn ldr_u64(rt: u32, rn: u32, off_bytes: u32) -> u32 {
    0xF940_0000 | ((off_bytes / 8) << 10) | (rn << 5) | rt
}
fn blr(rn: u32) -> u32 {
    0xD63F_0000 | (rn << 5)
}
fn emit_code(rt: &mut M8Runtime, va: u64, insns: &[u32]) {
    let mut bytes = Vec::with_capacity(insns.len() * 4);
    for &w in insns {
        bytes.extend_from_slice(&w.to_le_bytes());
    }
    rt.mem
        .alloc_at(va, bytes.len() as u64, PROT_READ | PROT_EXEC)
        .unwrap();
    rt.mem.write_bytes(va, &bytes).unwrap();
}

#[test]
fn cranelift_jit_arm64_fibonacci_and_stack() {
    let mut rt = M8Runtime::new(None).unwrap();
    let code_va = 0x0040_0000;
    let mut code = vec![
        stp_pre(29, 30, -2),
        movz64(19, 0, 0),
        movz64(20, 1, 0),
        movz64(21, 20, 0),
    ];
    let loop_idx = code.len();
    code.push(add_reg(22, 19, 20));
    code.push(orr_mov(19, 20));
    code.push(orr_mov(20, 22));
    code.push(subs_imm(21, 21, 1));
    let rel = (loop_idx as i32) - (code.len() as i32);
    code.push(0x5400_0001 | (((rel as u32) & 0x7_FFFF) << 5)); // B.NE
    code.push(orr_mov(0, 19));
    code.push(ldp_post(29, 30, 2));
    code.push(0xD65F_03C0); // RET

    emit_code(&mut rt, code_va, &code);
    let stats = rt.call(code_va, 10_000).unwrap();
    assert_eq!(rt.cpu.x[0], 6765);
    assert!(stats.blocks_compiled >= 2);
}

#[test]
fn arm64_svc_linux_bionic_syscalls() {
    let mut rt = M8Runtime::new(None).unwrap();
    let msg_va = 0x0050_0000u64;
    let msg = b"hello from aarch64 svc!\n";
    rt.mem
        .alloc_at(msg_va, 0x1000, PROT_READ | PROT_WRITE)
        .unwrap();
    rt.mem.write_bytes(msg_va, msg).unwrap();

    let code_va = 0x0040_0000;
    let code = vec![
        // write(1, msg_va, msg.len())
        movz64(8, 64, 0),
        movz64(0, 1, 0),
        movz64(1, (msg_va & 0xFFFF) as u16, 0),
        movk64(1, ((msg_va >> 16) & 0xFFFF) as u16, 1),
        movz64(2, msg.len() as u16, 0),
        0xD400_0001, // SVC #0
        // getpid()
        movz64(8, 172, 0),
        0xD400_0001, // SVC #0
        0xD65F_03C0, // RET
    ];
    emit_code(&mut rt, code_va, &code);
    let stats = rt.call(code_va, 1000).unwrap();
    assert_eq!(stats.syscalls, 2);
    assert_eq!(rt.syscalls.stdout_str(), "hello from aarch64 svc!\n");
    assert_eq!(rt.cpu.x[0], rt.syscalls.pid);
}

fn push_u64(v: &mut Vec<u8>, x: u64) {
    v.extend_from_slice(&x.to_le_bytes());
}
fn push_u32(v: &mut Vec<u8>, x: u32) {
    v.extend_from_slice(&x.to_le_bytes());
}
fn push_u16(v: &mut Vec<u8>, x: u16) {
    v.extend_from_slice(&x.to_le_bytes());
}

fn build_minimal_elf64_gles() -> Vec<u8> {
    // Layout inside a single 0x1000 RWX segment mapped at offset 0x0000 (vaddr 0x0000):
    // 0x0000: ELF header (64B)
    // 0x0040: Program header 0 (PT_LOAD, 56B)
    // 0x0078: Program header 1 (PT_DYNAMIC, 56B)
    // 0x0200: .text (entry)
    // 0x0400: .dynstr
    // 0x0500: .dynsym (6 entries * 24B)
    // 0x0600: .rela.plt (5 entries * 24B)
    // 0x0700: .dynamic
    // 0x0800: .got.plt (5 * 8B)
    // 0x0900: strings ("M8", "GLES ready")
    let mut buf = vec![0u8; 0x1000];

    // ELF64 header
    buf[0..4].copy_from_slice(&ELF_MAGIC);
    buf[4] = ELFCLASS64;
    buf[5] = ELFDATA2LSB;
    buf[6] = 1; // EV_CURRENT
    buf[16..18].copy_from_slice(&3u16.to_le_bytes()); // ET_DYN
    buf[18..20].copy_from_slice(&EM_AARCH64.to_le_bytes());
    buf[20..24].copy_from_slice(&1u32.to_le_bytes());
    buf[24..32].copy_from_slice(&0x0200u64.to_le_bytes()); // e_entry
    buf[32..40].copy_from_slice(&64u64.to_le_bytes()); // e_phoff
    buf[52..54].copy_from_slice(&64u16.to_le_bytes()); // e_ehsize
    buf[54..56].copy_from_slice(&56u16.to_le_bytes()); // e_phentsize
    buf[56..58].copy_from_slice(&2u16.to_le_bytes()); // e_phnum

    let write_ph = |b: &mut [u8], off: usize, p_type: u32, p_flags: u32, p_off: u64, p_va: u64, p_sz: u64| {
        b[off..off + 4].copy_from_slice(&p_type.to_le_bytes());
        b[off + 4..off + 8].copy_from_slice(&p_flags.to_le_bytes());
        b[off + 8..off + 16].copy_from_slice(&p_off.to_le_bytes());
        b[off + 16..off + 24].copy_from_slice(&p_va.to_le_bytes());
        b[off + 24..off + 32].copy_from_slice(&p_va.to_le_bytes());
        b[off + 32..off + 40].copy_from_slice(&p_sz.to_le_bytes());
        b[off + 40..off + 48].copy_from_slice(&p_sz.to_le_bytes());
        b[off + 48..off + 56].copy_from_slice(&0x1000u64.to_le_bytes());
    };
    write_ph(&mut buf, 0x40, PT_LOAD, PF_R | PF_W | PF_X, 0, 0, 0x1000);
    write_ph(&mut buf, 0x78, PT_DYNAMIC, PF_R | PF_W, 0x0700, 0x0700, 0x0100);

    // .dynstr
    let mut dynstr = vec![0u8];
    let mut add_str = |s: &str| -> u32 {
        let off = dynstr.len() as u32;
        dynstr.extend_from_slice(s.as_bytes());
        dynstr.push(0);
        off
    };
    let s_needed = add_str("libGLESv3.so");
    let s_log = add_str("__android_log_write");
    let s_clear_color = add_str("glClearColor");
    let s_clear = add_str("glClear");
    let s_draw = add_str("glDrawArrays");
    let s_swap = add_str("eglSwapBuffers");
    buf[0x0400..0x0400 + dynstr.len()].copy_from_slice(&dynstr);

    // .dynsym
    let mut dynsym = Vec::new();
    let push_sym = |v: &mut Vec<u8>, name_off: u32| {
        push_u32(v, name_off);
        v.push(0x12); // STB_GLOBAL | STT_FUNC
        v.push(0);
        push_u16(v, 0); // SHN_UNDEF
        push_u64(v, 0);
        push_u64(v, 0);
    };
    push_sym(&mut dynsym, 0);
    for off in [s_log, s_clear_color, s_clear, s_draw, s_swap] {
        push_sym(&mut dynsym, off);
    }
    buf[0x0500..0x0500 + dynsym.len()].copy_from_slice(&dynsym);

    // .rela.plt -> GOT slots at 0x0800..0x0828
    let mut rela = Vec::new();
    for idx in 1u64..=5 {
        push_u64(&mut rela, 0x0800 + (idx - 1) * 8); // r_offset
        push_u64(&mut rela, (idx << 32) | R_AARCH64_JUMP_SLOT as u64); // r_info
        push_u64(&mut rela, 0); // r_addend
    }
    buf[0x0600..0x0600 + rela.len()].copy_from_slice(&rela);

    // .dynamic
    let mut dyn_tbl = Vec::new();
    for (tag, val) in [
        (DT_NEEDED, s_needed as u64),
        (DT_STRTAB, 0x0400u64),
        (DT_STRSZ, dynstr.len() as u64),
        (DT_SYMTAB, 0x0500u64),
        (DT_SYMENT, 24u64),
        (DT_JMPREL, 0x0600u64),
        (DT_PLTRELSZ, rela.len() as u64),
        (DT_NULL, 0u64),
    ] {
        push_u64(&mut dyn_tbl, tag as u64);
        push_u64(&mut dyn_tbl, val);
    }
    buf[0x0700..0x0700 + dyn_tbl.len()].copy_from_slice(&dyn_tbl);

    // strings at 0x0900 / 0x0910
    buf[0x0900..0x0903].copy_from_slice(b"M8\0");
    buf[0x0910..0x091B].copy_from_slice(b"GLES ready\0");

    // .text at 0x0200 (mapped at base_va = 0x1000_0000 -> GOT at 0x1000_0800)
    let base_va = 0x1000_0000u64;
    let got_va = base_va + 0x0800;
    let tag_va = base_va + 0x0900;
    let msg_va = base_va + 0x0910;
    let mut code = vec![stp_pre(29, 30, -2)];
    // X19 = got_va
    code.push(movz64(19, (got_va & 0xFFFF) as u16, 0));
    code.push(movk64(19, ((got_va >> 16) & 0xFFFF) as u16, 1));
    // __android_log_write(4, tag_va, msg_va)
    code.push(movz64(0, 4, 0));
    code.push(movz64(1, (tag_va & 0xFFFF) as u16, 0));
    code.push(movk64(1, ((tag_va >> 16) & 0xFFFF) as u16, 1));
    code.push(movz64(2, (msg_va & 0xFFFF) as u16, 0));
    code.push(movk64(2, ((msg_va >> 16) & 0xFFFF) as u16, 1));
    code.push(ldr_u64(9, 19, 0));
    code.push(blr(9));
    // glClear(0x4000)
    code.push(movz64(0, 0x4000, 0));
    code.push(ldr_u64(9, 19, 16));
    code.push(blr(9));
    // glDrawArrays(4, 0, 3)
    code.push(movz64(0, 4, 0));
    code.push(movz64(1, 0, 0));
    code.push(movz64(2, 3, 0));
    code.push(ldr_u64(9, 19, 24));
    code.push(blr(9));
    // eglSwapBuffers(0, 0)
    code.push(movz64(0, 0, 0));
    code.push(movz64(1, 0, 0));
    code.push(ldr_u64(9, 19, 32));
    code.push(blr(9));
    code.push(movz64(0, 42, 0));
    code.push(ldp_post(29, 30, 2));
    code.push(0xD65F_03C0);

    for (i, w) in code.iter().enumerate() {
        buf[0x0200 + i * 4..0x0200 + (i + 1) * 4].copy_from_slice(&w.to_le_bytes());
    }
    buf
}

#[test]
fn elf64_loader_and_hle_gles_thunk() {
    let mut rt = M8Runtime::new(Some((320, 240))).unwrap();
    let elf_bytes = build_minimal_elf64_gles();
    let img = Elf64Image::load(&elf_bytes, &mut rt.mem, 0x1000_0000).unwrap();
    assert_eq!(img.needed, vec!["libGLESv3.so"]);
    assert_eq!(img.reloc_count, 5);
    assert_eq!(img.imports.len(), 5);

    let stats = rt.call(img.entry_va, 1000).unwrap();
    assert_eq!(rt.cpu.x[0], 42);
    assert_eq!(stats.hle_calls, 4);
    assert_eq!(
        rt.hle.android_logs,
        vec![(4, "M8".to_string(), "GLES ready".to_string())]
    );

    let gpu = rt.gpu.as_ref().unwrap();
    assert_eq!(gpu.draw_calls, 1);
    assert_eq!(gpu.swaps, 1);
    let rgba = gpu.readback_rgba().unwrap();
    let non_black = rgba
        .chunks_exact(4)
        .filter(|px| px[0] > 4 || px[1] > 4 || px[2] > 4)
        .count();
    assert!(non_black > (320 * 240) / 10, "expected >10% lit pixels, got {non_black}");
}

#[test]
fn hardware_gpu_wgpu_renders_triangle_png() {
    let mut rt = M8Runtime::new(Some((320, 240))).unwrap();
    let gpu = rt.gpu.as_mut().unwrap();
    gpu.gl_clear_color(0.05, 0.08, 0.14, 1.0);
    gpu.gl_clear();
    gpu.gl_draw_arrays(3);
    gpu.egl_swap_buffers();

    let out = std::env::temp_dir().join("minidex_m8_test_triangle.png");
    let (non_black, total) = gpu.save_png(&out).unwrap();
    assert!(non_black > total / 10);
    let data = std::fs::read(&out).unwrap();
    assert_eq!(&data[0..8], b"\x89PNG\r\n\x1a\n");
    let _ = std::fs::remove_file(&out);
}
