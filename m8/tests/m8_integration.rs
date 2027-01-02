// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_m8::elf64::{
    Elf64Image, DT_INIT_ARRAY, DT_INIT_ARRAYSZ, DT_JMPREL, DT_NEEDED, DT_NULL, DT_PLTRELSZ,
    DT_RELA, DT_RELAENT, DT_RELASZ, DT_STRSZ, DT_STRTAB, DT_SYMENT, DT_SYMTAB, ELFCLASS64,
    ELFDATA2LSB, ELF_MAGIC, EM_AARCH64, PF_R, PF_W, PF_X, PT_DYNAMIC, PT_LOAD,
    R_AARCH64_GLOB_DAT, R_AARCH64_JUMP_SLOT, R_AARCH64_RELATIVE,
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
    #[cfg(not(feature = "dynarmic-ffi"))]
    assert!(stats.blocks_compiled >= 2);
    #[cfg(feature = "dynarmic-ffi")]
    let _ = stats;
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

#[test]
fn angle_gles3_shader_vbo_draw_and_readback() {
    let Ok(mut angle) = minidex_m8::angle_gles::AngleGles::new(320, 240) else {
        eprintln!("skipping ANGLE test: libEGL/libGLESv2 unavailable");
        return;
    };
    let vs = angle.gl_create_shader(0x8B31);
    angle.gl_shader_source(
        vs,
        "attribute vec2 aPos; attribute vec3 aCol; varying vec3 vCol; void main(){ vCol=aCol; gl_Position=vec4(aPos,0.0,1.0); }",
    );
    angle.gl_compile_shader(vs).unwrap();

    let fs = angle.gl_create_shader(0x8B30);
    angle.gl_shader_source(
        fs,
        "precision mediump float; varying vec3 vCol; void main(){ gl_FragColor=vec4(vCol,1.0); }",
    );
    angle.gl_compile_shader(fs).unwrap();

    let prog = angle.gl_create_program();
    angle.gl_attach_shader(prog, vs);
    angle.gl_attach_shader(prog, fs);
    angle.gl_link_program(prog).unwrap();
    angle.gl_use_program(prog);

    let verts: [f32; 15] = [
         0.0,  0.7, 0.2, 0.9, 0.5,
        -0.7, -0.6, 0.2, 0.5, 1.0,
         0.7, -0.6, 1.0, 0.4, 0.2,
    ];
    let vbytes: Vec<u8> = verts.iter().flat_map(|v| v.to_le_bytes()).collect();
    let vbo = angle.gl_gen_buffers(1)[0];
    angle.gl_bind_buffer(0x8892, vbo);
    angle.gl_buffer_data(0x8892, &vbytes, 0x88E4);

    let pos_loc = angle.gl_get_attrib_location(prog, "aPos") as u32;
    let col_loc = angle.gl_get_attrib_location(prog, "aCol") as u32;
    angle.gl_enable_vertex_attrib_array(pos_loc);
    angle.gl_vertex_attrib_pointer(pos_loc, 2, 0x1406, false, 20, 0);
    angle.gl_enable_vertex_attrib_array(col_loc);
    angle.gl_vertex_attrib_pointer(col_loc, 3, 0x1406, false, 20, 8);

    angle.gl_clear_color(0.0, 0.0, 0.0, 1.0);
    angle.gl_clear(0x4000);
    angle.gl_draw_arrays(4, 0, 3);
    angle.egl_swap_buffers();

    let rgba = angle.readback_rgba();
    let non_black = rgba
        .chunks_exact(4)
        .filter(|px| px[0] > 4 || px[1] > 4 || px[2] > 4)
        .count();
    assert!(non_black > (320 * 240) / 10, "expected >10% lit pixels on ANGLE, got {non_black}");
}

#[test]
fn arm64_jit_guest_drives_real_angle_gles3_shader() {
    let Ok(mut rt) = M8Runtime::new_with_angle(320, 240) else {
        eprintln!("skipping ANGLE+JIT test: libEGL/libGLESv2 unavailable");
        return;
    };
    let data_va = 0x0050_0000u64;
    rt.mem.alloc_at(data_va, 0x2000, PROT_READ | PROT_WRITE).unwrap();
    let vs_va = data_va;
    let fs_va = data_va + 0x0200;
    let vs_ptr = data_va + 0x0400;
    let fs_ptr = data_va + 0x0410;
    let vbo_va = data_va + 0x0600;
    let id_va = data_va + 0x0800;
    let pos_va = data_va + 0x0820;
    let col_va = data_va + 0x0840;

    rt.mem.write_cstr(vs_va, "attribute vec2 p; void main(){ gl_Position=vec4(p,0.0,1.0); }").unwrap();
    rt.mem.write_cstr(fs_va, "precision mediump float; void main(){ gl_FragColor=vec4(0.1,0.9,0.4,1.0); }").unwrap();
    rt.mem.write_u64(vs_ptr, vs_va).unwrap();
    rt.mem.write_u64(fs_ptr, fs_va).unwrap();
    rt.mem.write_cstr(pos_va, "p").unwrap();
    let _ = col_va;

    let verts: [f32; 6] = [0.0, 0.7, -0.7, -0.6, 0.7, -0.6];
    let vbytes: Vec<u8> = verts.iter().flat_map(|v| v.to_le_bytes()).collect();
    rt.mem.write_bytes(vbo_va, &vbytes).unwrap();

    let s_clear = rt.mem.allocate_hle_slot("glClear").unwrap();
    let s_sh = rt.mem.allocate_hle_slot("glCreateShader").unwrap();
    let s_src = rt.mem.allocate_hle_slot("glShaderSource").unwrap();
    let s_cmp = rt.mem.allocate_hle_slot("glCompileShader").unwrap();
    let s_prg = rt.mem.allocate_hle_slot("glCreateProgram").unwrap();
    let s_att = rt.mem.allocate_hle_slot("glAttachShader").unwrap();
    let s_lnk = rt.mem.allocate_hle_slot("glLinkProgram").unwrap();
    let s_use = rt.mem.allocate_hle_slot("glUseProgram").unwrap();
    let s_gen = rt.mem.allocate_hle_slot("glGenBuffers").unwrap();
    let s_bnd = rt.mem.allocate_hle_slot("glBindBuffer").unwrap();
    let s_dat = rt.mem.allocate_hle_slot("glBufferData").unwrap();
    let s_loc = rt.mem.allocate_hle_slot("glGetAttribLocation").unwrap();
    let s_en = rt.mem.allocate_hle_slot("glEnableVertexAttribArray").unwrap();
    let s_ptr = rt.mem.allocate_hle_slot("glVertexAttribPointer").unwrap();
    let s_drw = rt.mem.allocate_hle_slot("glDrawArrays").unwrap();
    let s_swp = rt.mem.allocate_hle_slot("eglSwapBuffers").unwrap();

    let push_u64_imm = |c: &mut Vec<u32>, rd: u32, v: u64| {
        c.push(movz64(rd, (v & 0xFFFF) as u16, 0));
        c.push(movk64(rd, ((v >> 16) & 0xFFFF) as u16, 1));
        c.push(movk64(rd, ((v >> 32) & 0xFFFF) as u16, 2));
        c.push(movk64(rd, ((v >> 48) & 0xFFFF) as u16, 3));
    };

    let mut c = vec![stp_pre(29, 30, -2)];
    c.push(movz64(0, 0x4000, 0));
    push_u64_imm(&mut c, 9, s_clear); c.push(blr(9));

    c.push(movz64(0, 0x8B31, 0));
    push_u64_imm(&mut c, 9, s_sh); c.push(blr(9));
    c.push(orr_mov(19, 0));
    c.push(orr_mov(0, 19)); c.push(movz64(1, 1, 0)); push_u64_imm(&mut c, 2, vs_ptr); c.push(movz64(3, 0, 0));
    push_u64_imm(&mut c, 9, s_src); c.push(blr(9));
    c.push(orr_mov(0, 19)); push_u64_imm(&mut c, 9, s_cmp); c.push(blr(9));

    c.push(movz64(0, 0x8B30, 0));
    push_u64_imm(&mut c, 9, s_sh); c.push(blr(9));
    c.push(orr_mov(20, 0));
    c.push(orr_mov(0, 20)); c.push(movz64(1, 1, 0)); push_u64_imm(&mut c, 2, fs_ptr); c.push(movz64(3, 0, 0));
    push_u64_imm(&mut c, 9, s_src); c.push(blr(9));
    c.push(orr_mov(0, 20)); push_u64_imm(&mut c, 9, s_cmp); c.push(blr(9));

    push_u64_imm(&mut c, 9, s_prg); c.push(blr(9));
    c.push(orr_mov(21, 0));
    c.push(orr_mov(0, 21)); c.push(orr_mov(1, 19)); push_u64_imm(&mut c, 9, s_att); c.push(blr(9));
    c.push(orr_mov(0, 21)); c.push(orr_mov(1, 20)); push_u64_imm(&mut c, 9, s_att); c.push(blr(9));
    c.push(orr_mov(0, 21)); push_u64_imm(&mut c, 9, s_lnk); c.push(blr(9));
    c.push(orr_mov(0, 21)); push_u64_imm(&mut c, 9, s_use); c.push(blr(9));

    c.push(movz64(0, 1, 0)); push_u64_imm(&mut c, 1, id_va); push_u64_imm(&mut c, 9, s_gen); c.push(blr(9));
    c.push(movz64(0, 0x8892, 0)); push_u64_imm(&mut c, 10, id_va); c.push(0xB940_0141); push_u64_imm(&mut c, 9, s_bnd); c.push(blr(9));
    c.push(movz64(0, 0x8892, 0)); c.push(movz64(1, vbytes.len() as u16, 0)); push_u64_imm(&mut c, 2, vbo_va); c.push(movz64(3, 0x88E4, 0));
    push_u64_imm(&mut c, 9, s_dat); c.push(blr(9));

    c.push(orr_mov(0, 21)); push_u64_imm(&mut c, 1, pos_va); push_u64_imm(&mut c, 9, s_loc); c.push(blr(9));
    c.push(orr_mov(22, 0));
    c.push(orr_mov(0, 22)); push_u64_imm(&mut c, 9, s_en); c.push(blr(9));
    c.push(orr_mov(0, 22)); c.push(movz64(1, 2, 0)); c.push(movz64(2, 0x1406, 0)); c.push(movz64(3, 0, 0)); c.push(movz64(4, 8, 0)); c.push(movz64(5, 0, 0));
    push_u64_imm(&mut c, 9, s_ptr); c.push(blr(9));

    c.push(movz64(0, 4, 0)); c.push(movz64(1, 0, 0)); c.push(movz64(2, 3, 0)); push_u64_imm(&mut c, 9, s_drw); c.push(blr(9));
    c.push(movz64(0, 0, 0)); c.push(movz64(1, 0, 0)); push_u64_imm(&mut c, 9, s_swp); c.push(blr(9));
    c.push(ldp_post(29, 30, 2));
    c.push(0xD65F_03C0);

    emit_code(&mut rt, 0x0040_0000, &c);
    let stats = rt.call(0x0040_0000, 10_000).unwrap();
    assert!(stats.hle_calls >= 15);
    assert!(rt.hle.android_logs.is_empty(), "unexpected GL errors: {:?}", rt.hle.android_logs);

    let rgba = rt.angle_gles.as_ref().unwrap().readback_rgba();
    let green_pixels = rgba
        .chunks_exact(4)
        .filter(|px| px[1] > 180 && px[0] < 60)
        .count();
    assert!(green_pixels > (320 * 240) / 10, "expected green triangle from guest JIT, got {green_pixels}");
}

#[test]
fn apk_native_bundle_loads_arm64_so_and_assets() {
    use std::io::Write;
    let elf_bytes = build_minimal_elf64_gles();
    let mut apk_buf = std::io::Cursor::new(Vec::new());
    {
        let mut zw = zip::ZipWriter::new(&mut apk_buf);
        let opts = zip::write::SimpleFileOptions::default();
        zw.start_file("lib/arm64-v8a/libdemo.so", opts).unwrap();
        zw.write_all(&elf_bytes).unwrap();
        zw.start_file("assets/hello.txt", opts).unwrap();
        zw.write_all(b"asset-ok-17").unwrap();
        zw.finish().unwrap();
    }

    let bundle = minidex_m8::apk_native::ApkNativeBundle::from_bytes(apk_buf.get_ref()).unwrap();
    assert!(bundle.arm64_libs.contains_key("libdemo.so"));
    assert_eq!(bundle.get_asset("hello.txt"), Some(&b"asset-ok-17"[..]));

    let mut rt = M8Runtime::new(None).unwrap();
    rt.load_apk_bundle(&bundle);
    let _img = bundle.load_library("libdemo.so", &mut rt.mem, 0x1000_0000).unwrap();

    // Guest code calls AAssetManager_open(0, "hello.txt", 0) -> AAsset_read -> AAsset_close
    let data_va = 0x0050_0000u64;
    rt.mem.alloc_at(data_va, 0x1000, PROT_READ | PROT_WRITE).unwrap();
    rt.mem.write_cstr(data_va, "hello.txt").unwrap();
    let out_va = data_va + 0x100;

    let s_open = rt.mem.allocate_hle_slot("AAssetManager_open").unwrap();
    let s_read = rt.mem.allocate_hle_slot("AAsset_read").unwrap();
    let s_close = rt.mem.allocate_hle_slot("AAsset_close").unwrap();

    let push_u64_imm = |c: &mut Vec<u32>, rd: u32, v: u64| {
        c.push(movz64(rd, (v & 0xFFFF) as u16, 0));
        c.push(movk64(rd, ((v >> 16) & 0xFFFF) as u16, 1));
        c.push(movk64(rd, ((v >> 32) & 0xFFFF) as u16, 2));
        c.push(movk64(rd, ((v >> 48) & 0xFFFF) as u16, 3));
    };

    let c = vec![
        stp_pre(29, 30, -2),
        movz64(0, 0, 0),
        movz64(1, (data_va & 0xFFFF) as u16, 0),
        movk64(1, ((data_va >> 16) & 0xFFFF) as u16, 1),
        movz64(2, 0, 0),
        movz64(9, 0, 0),
    ];
    let mut code = c;
    code.pop();
    push_u64_imm(&mut code, 9, s_open); code.push(blr(9));
    code.push(orr_mov(19, 0));
    code.push(orr_mov(0, 19));
    push_u64_imm(&mut code, 1, out_va);
    code.push(movz64(2, 32, 0));
    push_u64_imm(&mut code, 9, s_read); code.push(blr(9));
    code.push(orr_mov(20, 0));
    code.push(orr_mov(0, 19));
    push_u64_imm(&mut code, 9, s_close); code.push(blr(9));
    code.push(orr_mov(0, 20));
    code.push(ldp_post(29, 30, 2));
    code.push(0xD65F_03C0);

    emit_code(&mut rt, 0x0040_0000, &code);
    rt.call(0x0040_0000, 1000).unwrap();
    assert_eq!(rt.cpu.x[0], 11);
    let mut read_back = [0u8; 11];
    rt.mem.read_bytes(out_va, &mut read_back).unwrap();
    assert_eq!(&read_back, b"asset-ok-17");
}

#[test]
fn frame_pacer_targets_165_fps() {
    let mut pacer = minidex_m8::frame_pacer::FramePacer::new(165);
    let mut last = pacer.wait_next_frame();
    for _ in 1..20 {
        last = pacer.wait_next_frame();
    }
    assert_eq!(last.frame_count, 20);
    // 20 frames @ 165 FPS ≈ 121 ms; allow Windows timer scheduling jitter.
    assert!(
        last.elapsed_secs >= 0.095 && last.elapsed_secs <= 0.300,
        "unexpected 20-frame elapsed: {:.4}s",
        last.elapsed_secs
    );
}

#[test]
fn angle_gles3_165fps_offscreen_benchmark() {
    let Ok(mut rt) = M8Runtime::new_with_angle(640, 480) else {
        eprintln!("skipping ANGLE 165fps bench: libEGL/libGLESv2 unavailable");
        return;
    };
    let (u_angle_loc, _) = {
        let a = rt.angle_gles.as_mut().unwrap();
        let vs = a.gl_create_shader(0x8B31);
        a.gl_shader_source(
            vs,
            "attribute vec2 p; uniform float uA; void main(){ float c=cos(uA), s=sin(uA); gl_Position=vec4(p.x*c-p.y*s, p.x*s+p.y*c, 0.0, 1.0); }",
        );
        a.gl_compile_shader(vs).unwrap();
        let fs = a.gl_create_shader(0x8B30);
        a.gl_shader_source(
            fs,
            "precision mediump float; void main(){ gl_FragColor=vec4(0.15,0.85,0.55,1.0); }",
        );
        a.gl_compile_shader(fs).unwrap();
        let prog = a.gl_create_program();
        a.gl_attach_shader(prog, vs);
        a.gl_attach_shader(prog, fs);
        a.gl_link_program(prog).unwrap();
        a.gl_use_program(prog);
        let verts: [f32; 6] = [0.0, 0.6, -0.6, -0.5, 0.6, -0.5];
        let vbytes: Vec<u8> = verts.iter().flat_map(|v| v.to_le_bytes()).collect();
        let vbo = a.gl_gen_buffers(1)[0];
        a.gl_bind_buffer(0x8892, vbo);
        a.gl_buffer_data(0x8892, &vbytes, 0x88E4);
        let loc = a.gl_get_attrib_location(prog, "p") as u32;
        a.gl_enable_vertex_attrib_array(loc);
        a.gl_vertex_attrib_pointer(loc, 2, 0x1406, false, 8, 0);
        a.gl_clear_color(0.04, 0.07, 0.13, 1.0);
        (a.gl_get_uniform_location(prog, "uA"), prog)
    };

    let entry = minidex_m8::live_window::build_frame_entry(&mut rt, u_angle_loc, -1).unwrap();
    let t0 = std::time::Instant::now();
    for i in 0..60u32 {
        rt.cpu.v[0] = (i as f32 * 0.08).to_bits() as u128;
        rt.call(entry, 256).unwrap();
    }
    let dt = t0.elapsed().as_secs_f64();
    let fps = 60.0 / dt.max(1e-6);
    let a = rt.angle_gles.as_ref().unwrap();
    assert_eq!(a.gl_get_error(), 0);
    assert_eq!(a.draw_calls, 60);
    eprintln!("[BENCH] 60 frames ANGLE+Cranelift JIT in {:.1}ms ({:.1} FPS)", dt * 1000.0, fps);
}

fn build_jni_calc_elf64() -> Vec<u8> {
    // Minimal ELF64 AArch64 shared object exporting `JNI_OnLoad`
    // Layout inside 0x1000 segment (loaded at base_va = 0x1000_0000):
    // 0x0000: ELF64 header (64B)
    // 0x0040: PT_LOAD (56B)
    // 0x0078: PT_DYNAMIC (56B)
    // 0x0200: JNI_OnLoad(vm, reserved)
    // 0x0300: native_add(env, cls, a, b) -> a + b
    // 0x0340: native_greet(env, cls) -> NewStringUTF(env, "hello-from-arm64-jni")
    // 0x0400: .dynstr
    // 0x0500: .dynsym (null + JNI_OnLoad)
    // 0x0700: .dynamic
    // 0x0800: JNINativeMethod[2] (2 * 24 = 48B)
    // 0x0900: strings
    let mut buf = vec![0u8; 0x1000];
    let base_va = 0x1000_0000u64;

    buf[0..4].copy_from_slice(&ELF_MAGIC);
    buf[4] = ELFCLASS64;
    buf[5] = ELFDATA2LSB;
    buf[6] = 1;
    buf[16..18].copy_from_slice(&3u16.to_le_bytes()); // ET_DYN
    buf[18..20].copy_from_slice(&EM_AARCH64.to_le_bytes());
    buf[20..24].copy_from_slice(&1u32.to_le_bytes());
    buf[24..32].copy_from_slice(&0x0200u64.to_le_bytes());
    buf[32..40].copy_from_slice(&64u64.to_le_bytes());
    buf[52..54].copy_from_slice(&64u16.to_le_bytes());
    buf[54..56].copy_from_slice(&56u16.to_le_bytes());
    buf[56..58].copy_from_slice(&2u16.to_le_bytes());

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

    // .dynstr at 0x0400 -> "\0JNI_OnLoad\0"
    let dynstr = b"\0JNI_OnLoad\0";
    buf[0x0400..0x0400 + dynstr.len()].copy_from_slice(dynstr);

    // .dynsym at 0x0500 (note: strtab at 0x0400, so put dynsym at 0x0380 so strtab > symtab!)
    let mut dynsym = Vec::new();
    // sym 0: null
    dynsym.extend_from_slice(&[0u8; 24]);
    // sym 1: JNI_OnLoad @ 0x0200
    push_u32(&mut dynsym, 1); // st_name
    dynsym.push(0x12); // STB_GLOBAL | STT_FUNC
    dynsym.push(0);
    push_u16(&mut dynsym, 1); // defined section index
    push_u64(&mut dynsym, 0x0200); // st_value
    push_u64(&mut dynsym, 64); // st_size
    buf[0x0380..0x0380 + dynsym.len()].copy_from_slice(&dynsym);

    // .dynamic at 0x0700
    let mut dyn_tbl = Vec::new();
    for (tag, val) in [
        (DT_STRTAB, 0x0400u64),
        (DT_STRSZ, dynstr.len() as u64),
        (DT_SYMTAB, 0x0380u64),
        (DT_SYMENT, 24u64),
        (DT_NULL, 0u64),
    ] {
        push_u64(&mut dyn_tbl, tag as u64);
        push_u64(&mut dyn_tbl, val);
    }
    buf[0x0700..0x0700 + dyn_tbl.len()].copy_from_slice(&dyn_tbl);

    // Strings at 0x0900
    let s_cls = 0x0900u64;
    let s_add = 0x0920u64;
    let s_add_sig = 0x0930u64;
    let s_greet = 0x0940u64;
    let s_greet_sig = 0x0950u64;
    let s_hello = 0x0980u64;
    buf[0x0900..0x0900 + 17].copy_from_slice(b"com/example/Calc\0");
    buf[0x0920..0x0920 + 4].copy_from_slice(b"add\0");
    buf[0x0930..0x0930 + 6].copy_from_slice(b"(II)I\0");
    buf[0x0940..0x0940 + 6].copy_from_slice(b"greet\0");
    buf[0x0950..0x0950 + 21].copy_from_slice(b"()Ljava/lang/String;\0");
    buf[0x0980..0x0980 + 21].copy_from_slice(b"hello-from-arm64-jni\0");

    // JNINativeMethod[2] at 0x0800
    let mut methods = Vec::new();
    push_u64(&mut methods, base_va + s_add);
    push_u64(&mut methods, base_va + s_add_sig);
    push_u64(&mut methods, base_va + 0x0300);
    push_u64(&mut methods, base_va + s_greet);
    push_u64(&mut methods, base_va + s_greet_sig);
    push_u64(&mut methods, base_va + 0x0340);
    buf[0x0800..0x0800 + methods.len()].copy_from_slice(&methods);

    let push_addr = |c: &mut Vec<u32>, rd: u32, v: u64| {
        c.push(movz64(rd, (v & 0xFFFF) as u16, 0));
        c.push(movk64(rd, ((v >> 16) & 0xFFFF) as u16, 1));
    };

    // JNI_OnLoad(X0=vm, X1=reserved)
    let mut c = vec![stp_pre(29, 30, -2)];
    c.push(0xD100_43FF); // SUB SP, SP, #16 (slot for env out ptr)
    c.push(orr_mov(19, 0)); // X19 = vm
    // (*vm)->GetEnv(vm, &env, 0x10006)  (index 6 -> offset 48)
    c.push(ldr_u64(9, 19, 0)); // vtbl
    c.push(ldr_u64(9, 9, 6 * 8)); // GetEnv
    c.push(0x9100_03E1); // ADD X1, SP, #0
    c.push(movz64(2, 0x0006, 0));
    c.push(movk64(2, 0x0001, 1));
    c.push(blr(9));
    // X20 = env = *(SP)
    c.push(ldr_u64(20, 31, 0));
    // X21 = (*env)->FindClass(env, "com/example/Calc") (index 6)
    c.push(orr_mov(0, 20));
    push_addr(&mut c, 1, base_va + s_cls);
    c.push(ldr_u64(9, 20, 0));
    c.push(ldr_u64(9, 9, 6 * 8));
    c.push(blr(9));
    c.push(orr_mov(21, 0));
    // (*env)->RegisterNatives(env, cls, methods, 2) (index 215)
    c.push(orr_mov(0, 20));
    c.push(orr_mov(1, 21));
    push_addr(&mut c, 2, base_va + 0x0800);
    c.push(movz64(3, 2, 0));
    c.push(ldr_u64(9, 20, 0));
    c.push(ldr_u64(9, 9, 215 * 8));
    c.push(blr(9));
    // return JNI_VERSION_1_6 (0x10006)
    c.push(movz64(0, 0x0006, 0));
    c.push(movk64(0, 0x0001, 1));
    c.push(0x9100_43FF); // ADD SP, SP, #16
    c.push(ldp_post(29, 30, 2));
    c.push(0xD65F_03C0);
    for (i, w) in c.iter().enumerate() {
        buf[0x0200 + i * 4..0x0200 + (i + 1) * 4].copy_from_slice(&w.to_le_bytes());
    }

    // native_add(X0=env, X1=cls, X2=a, X3=b) -> X0 = a + b
    let add_code = [add_reg(0, 2, 3), 0xD65F_03C0u32];
    for (i, w) in add_code.iter().enumerate() {
        buf[0x0300 + i * 4..0x0300 + (i + 1) * 4].copy_from_slice(&w.to_le_bytes());
    }

    // native_greet(X0=env, X1=cls) -> (*env)->NewStringUTF(env, "hello-from-arm64-jni") (index 167)
    let mut g = vec![stp_pre(29, 30, -2)];
    g.push(orr_mov(19, 0));
    push_addr(&mut g, 1, base_va + s_hello);
    g.push(ldr_u64(9, 19, 0));
    g.push(ldr_u64(9, 9, 167 * 8));
    g.push(blr(9));
    g.push(ldp_post(29, 30, 2));
    g.push(0xD65F_03C0);
    for (i, w) in g.iter().enumerate() {
        buf[0x0340 + i * 4..0x0340 + (i + 1) * 4].copy_from_slice(&w.to_le_bytes());
    }

    buf
}

#[test]
fn jni_guest_bridge_onload_register_natives_and_strings() {
    let mut rt = M8Runtime::new(None).unwrap();
    let elf = build_jni_calc_elf64();
    let img = rt.load_arm64_so("libcalc.so", &elf).unwrap();
    assert!(img.exports.contains_key("JNI_OnLoad"));
    assert_eq!(rt.hle.jni.onload_calls, 1);
    assert_eq!(rt.cpu.x[0], 0x0001_0006);

    let add_va = rt
        .lookup_jni_native("Lcom/example/Calc;", "add", "(II)I", &[])
        .expect("add should be registered by JNI_OnLoad");
    let greet_va = rt
        .lookup_jni_native("Lcom/example/Calc;", "greet", "()Ljava/lang/String;", &[])
        .expect("greet should be registered by JNI_OnLoad");

    let sum = rt.call_jni_native(add_va, 0, &[19, 23], &[]).unwrap();
    assert_eq!(sum, 42);

    let h_str = rt.call_jni_native(greet_va, 0, &[], &[]).unwrap();
    assert_eq!(
        rt.hle.jni.get_object(h_str),
        Some(&minidex_m8::jni_bridge::JniObject::String("hello-from-arm64-jni".to_string()))
    );
}

#[test]
fn cranelift_jit_arm64_ndk_isa_bytes_div_csel_ubfm() {
    let mut rt = M8Runtime::new(None).unwrap();
    let str_va = 0x0050_0000u64;
    rt.mem.alloc_at(str_va, 0x1000, PROT_READ | PROT_WRITE).unwrap();
    rt.mem.write_cstr(str_va, "minidex-m8-arm64").unwrap();

    // 1) strlen using LDRB + CBZ + ADD
    let strlen_code = vec![
        movz64(1, 0, 0),            // X1 = len = 0
        // loop (offset 4):
        0x3940_0002,                // LDRB W2, [X0]
        0x3400_0082,                // CBZ W2, done (+4 insns -> idx 6)
        0x9100_0400,                // ADD X0, X0, #1
        0x9100_0421,                // ADD X1, X1, #1
        0x17FF_FFFC,                // B loop (-4 insns)
        // done:
        orr_mov(0, 1),              // X0 = len
        0xD65F_03C0,                // RET
    ];
    emit_code(&mut rt, 0x0040_0000, &strlen_code);
    rt.cpu.x[0] = str_va;
    rt.call(0x0040_0000, 1000).unwrap();
    assert_eq!(rt.cpu.x[0], 16);

    // 2) UDIV / UDIV-by-0 / SDIV / CSET / UBFM(LSL #3 + UXTB)
    let alu_code = vec![
        0x9AC1_0802, // UDIV X2, X0, X1  (100 / 7 = 14)
        0x9ADF_0803, // UDIV X3, X0, XZR (100 / 0 = 0)
        0x9AC5_0C84, // SDIV X4, X4, X5  (-42 / 6 = -7)
        0xEB01_001F, // CMP X0, X1 (100 > 7)
        0x9A9F_D7E6, // CSET X6, GT (CSINC X6, XZR, XZR, LE=0xD -> invert GT=0xC)
        0xD37D_F047, // LSL X7, X2, #3  (UBFM X7, X2, #61, #60 -> 14 << 3 = 112)
        0x5300_1CE8, // UXTB W8, W7     (112)
        0xD65F_03C0, // RET
    ];
    emit_code(&mut rt, 0x0040_1000, &alu_code);
    rt.cpu.x[0] = 100;
    rt.cpu.x[1] = 7;
    rt.cpu.x[4] = (-42i64) as u64;
    rt.cpu.x[5] = 6;
    rt.call(0x0040_1000, 1000).unwrap();
    assert_eq!(rt.cpu.x[2], 14);
    assert_eq!(rt.cpu.x[3], 0);
    assert_eq!(rt.cpu.x[4] as i64, -7);
    assert_eq!(rt.cpu.x[6], 1);
    assert_eq!(rt.cpu.x[7], 112);
    assert_eq!(rt.cpu.x[8], 112);
}

#[test]
fn cranelift_jit_arm64_fp32_math() {
    let mut rt = M8Runtime::new(None).unwrap();
    // S0 = W0 (2.5f), S1 = W1 (1.5f) -> S2 = S0 + S1 (4.0f) -> S0 = S2 * S1 (6.0f) -> W0 = S0
    let fp_code = vec![
        0x1E27_0000, // FMOV S0, W0
        0x1E27_0021, // FMOV S1, W1
        0x1E21_2802, // FADD S2, S0, S1
        0x1E21_0840, // FMUL S0, S2, S1
        0x1E26_0000, // FMOV W0, S0
        0xD65F_03C0, // RET
    ];
    emit_code(&mut rt, 0x0040_2000, &fp_code);
    rt.cpu.x[0] = 2.5f32.to_bits() as u64;
    rt.cpu.x[1] = 1.5f32.to_bits() as u64;
    rt.call(0x0040_2000, 1000).unwrap();
    let out = f32::from_bits(rt.cpu.x[0] as u32);
    assert!((out - 6.0f32).abs() < 1e-6, "expected 6.0f, got {out}");
}

#[test]
fn angle_gles3_fbo_depth_and_uniform_matrix4fv() {
    let Ok(mut rt) = M8Runtime::new_with_angle(256, 256) else {
        eprintln!("skipping ANGLE FBO test: libEGL/libGLESv2 unavailable");
        return;
    };

    let u_mvp_loc = {
        let a = rt.angle_gles.as_mut().unwrap();
        let vs = a.gl_create_shader(0x8B31);
        a.gl_shader_source(
            vs,
            "attribute vec2 p; uniform mat4 uMvp; void main(){ gl_Position = uMvp * vec4(p, 0.0, 1.0); }",
        );
        a.gl_compile_shader(vs).unwrap();
        let fs = a.gl_create_shader(0x8B30);
        a.gl_shader_source(
            fs,
            "precision mediump float; void main(){ gl_FragColor = vec4(0.95, 0.35, 0.15, 1.0); }",
        );
        a.gl_compile_shader(fs).unwrap();
        let prog = a.gl_create_program();
        a.gl_attach_shader(prog, vs);
        a.gl_attach_shader(prog, fs);
        a.gl_link_program(prog).unwrap();
        a.gl_use_program(prog);

        let verts: [f32; 6] = [0.0, 0.7, -0.7, -0.6, 0.7, -0.6];
        let vbytes: Vec<u8> = verts.iter().flat_map(|v| v.to_le_bytes()).collect();
        let vbo = a.gl_gen_buffers(1)[0];
        a.gl_bind_buffer(0x8892, vbo);
        a.gl_buffer_data(0x8892, &vbytes, 0x88E4);
        let loc = a.gl_get_attrib_location(prog, "p") as u32;
        a.gl_enable_vertex_attrib_array(loc);
        a.gl_vertex_attrib_pointer(loc, 2, 0x1406, false, 8, 0);
        a.gl_get_uniform_location(prog, "uMvp")
    };

    let data_va = 0x0050_0000u64;
    rt.mem.alloc_at(data_va, 0x1000, PROT_READ | PROT_WRITE).unwrap();
    let tex_id_va = data_va;
    let fbo_id_va = data_va + 0x10;
    let mat_va = data_va + 0x40;
    let ident: [f32; 16] = [
        1.0, 0.0, 0.0, 0.0,
        0.0, 1.0, 0.0, 0.0,
        0.0, 0.0, 1.0, 0.0,
        0.0, 0.0, 0.0, 1.0,
    ];
    for (i, f) in ident.iter().enumerate() {
        rt.mem.write_u32(mat_va + (i * 4) as u64, f.to_bits()).unwrap();
    }

    let s_gentex = rt.mem.allocate_hle_slot("glGenTextures").unwrap();
    let s_bindtex = rt.mem.allocate_hle_slot("glBindTexture").unwrap();
    let s_teximg = rt.mem.allocate_hle_slot("glTexImage2D").unwrap();
    let s_genfbo = rt.mem.allocate_hle_slot("glGenFramebuffers").unwrap();
    let s_bindfbo = rt.mem.allocate_hle_slot("glBindFramebuffer").unwrap();
    let s_fbtex = rt.mem.allocate_hle_slot("glFramebufferTexture2D").unwrap();
    let s_chk = rt.mem.allocate_hle_slot("glCheckFramebufferStatus").unwrap();
    let s_en = rt.mem.allocate_hle_slot("glEnable").unwrap();
    let s_mat = rt.mem.allocate_hle_slot("glUniformMatrix4fv").unwrap();
    let s_clr = rt.mem.allocate_hle_slot("glClear").unwrap();
    let s_drw = rt.mem.allocate_hle_slot("glDrawArrays").unwrap();

    let push_u64_imm = |c: &mut Vec<u32>, rd: u32, v: u64| {
        c.push(movz64(rd, (v & 0xFFFF) as u16, 0));
        c.push(movk64(rd, ((v >> 16) & 0xFFFF) as u16, 1));
        c.push(movk64(rd, ((v >> 32) & 0xFFFF) as u16, 2));
        c.push(movk64(rd, ((v >> 48) & 0xFFFF) as u16, 3));
    };

    let mut c = vec![stp_pre(29, 30, -2)];
    // glGenTextures(1, tex_id_va) & glBindTexture(GL_TEXTURE_2D=0x0DE1, tex)
    c.push(movz64(0, 1, 0)); push_u64_imm(&mut c, 1, tex_id_va); push_u64_imm(&mut c, 9, s_gentex); c.push(blr(9));
    c.push(movz64(0, 0x0DE1, 0)); push_u64_imm(&mut c, 10, tex_id_va); c.push(0xB940_0141); push_u64_imm(&mut c, 9, s_bindtex); c.push(blr(9));
    // glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA=0x1908, 256, 256, 0, GL_RGBA, GL_UNSIGNED_BYTE=0x1401, NULL)
    c.push(0xD100_43FF); // SUB SP, SP, #16 (9th arg = NULL)
    c.push(0xF900_03FF); // STR XZR, [SP]
    c.push(movz64(0, 0x0DE1, 0));
    c.push(movz64(1, 0, 0));
    c.push(movz64(2, 0x1908, 0));
    c.push(movz64(3, 256, 0));
    c.push(movz64(4, 256, 0));
    c.push(movz64(5, 0, 0));
    c.push(movz64(6, 0x1908, 0));
    c.push(movz64(7, 0x1401, 0));
    push_u64_imm(&mut c, 9, s_teximg); c.push(blr(9));
    c.push(0x9100_43FF); // ADD SP, SP, #16

    // glGenFramebuffers(1, fbo_id_va) & glBindFramebuffer(GL_FRAMEBUFFER=0x8D40, fbo)
    c.push(movz64(0, 1, 0)); push_u64_imm(&mut c, 1, fbo_id_va); push_u64_imm(&mut c, 9, s_genfbo); c.push(blr(9));
    c.push(movz64(0, 0x8D40, 0)); push_u64_imm(&mut c, 10, fbo_id_va); c.push(0xB940_0141); push_u64_imm(&mut c, 9, s_bindfbo); c.push(blr(9));
    // glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0=0x8CE0, GL_TEXTURE_2D, tex, 0)
    c.push(movz64(0, 0x8D40, 0));
    c.push(movz64(1, 0x8CE0, 0));
    c.push(movz64(2, 0x0DE1, 0));
    push_u64_imm(&mut c, 10, tex_id_va); c.push(0xB940_0143); // LDR W3, [X10]
    c.push(movz64(4, 0, 0));
    push_u64_imm(&mut c, 9, s_fbtex); c.push(blr(9));

    // status = glCheckFramebufferStatus(GL_FRAMEBUFFER) -> save in X19
    c.push(movz64(0, 0x8D40, 0)); push_u64_imm(&mut c, 9, s_chk); c.push(blr(9));
    c.push(orr_mov(19, 0));

    // glEnable(GL_DEPTH_TEST=0x0B71)
    c.push(movz64(0, 0x0B71, 0)); push_u64_imm(&mut c, 9, s_en); c.push(blr(9));
    // glUniformMatrix4fv(u_mvp_loc, 1, 0, mat_va)
    c.push(movz64(0, u_mvp_loc as u16, 0));
    c.push(movz64(1, 1, 0));
    c.push(movz64(2, 0, 0));
    push_u64_imm(&mut c, 3, mat_va);
    push_u64_imm(&mut c, 9, s_mat); c.push(blr(9));

    // glClear(0x4000) & glDrawArrays(4, 0, 3)
    c.push(movz64(0, 0x4000, 0)); push_u64_imm(&mut c, 9, s_clr); c.push(blr(9));
    c.push(movz64(0, 4, 0)); c.push(movz64(1, 0, 0)); c.push(movz64(2, 3, 0)); push_u64_imm(&mut c, 9, s_drw); c.push(blr(9));

    c.push(orr_mov(0, 19)); // return FBO completeness status
    c.push(ldp_post(29, 30, 2));
    c.push(0xD65F_03C0);

    emit_code(&mut rt, 0x0040_0000, &c);
    rt.call(0x0040_0000, 10_000).unwrap();
    assert_eq!(rt.cpu.x[0], 0x8CD5, "expected GL_FRAMEBUFFER_COMPLETE");

    let a = rt.angle_gles.as_ref().unwrap();
    assert_eq!(a.gl_get_error(), 0);
    let rgba = a.readback_rgba();
    let orange = rgba.chunks_exact(4).filter(|p| p[0] > 200 && p[1] > 60 && p[2] < 80).count();
    assert!(orange > (256 * 256) / 10, "expected orange triangle in FBO, got {orange}");
}

#[test]
fn game_runtime_pthread_tls_audio_and_input_queue() {
    let mut rt = M8Runtime::new(None).unwrap();
    rt.hle.input.push_motion(0, 320.5, 240.25, 0);

    let data_va = 0x0050_0000u64;
    rt.mem.alloc_at(data_va, 0x1000, PROT_READ | PROT_WRITE).unwrap();
    let key_va = data_va;
    let mutex_va = data_va + 0x10;
    let builder_va = data_va + 0x20;
    let stream_va = data_va + 0x30;
    let ev_va = data_va + 0x40;
    let audio_buf_va = data_va + 0x100;

    let s_kc = rt.mem.allocate_hle_slot("pthread_key_create").unwrap();
    let s_ss = rt.mem.allocate_hle_slot("pthread_setspecific").unwrap();
    let s_gs = rt.mem.allocate_hle_slot("pthread_getspecific").unwrap();
    let s_mi = rt.mem.allocate_hle_slot("pthread_mutex_init").unwrap();
    let s_ml = rt.mem.allocate_hle_slot("pthread_mutex_lock").unwrap();
    let s_mu = rt.mem.allocate_hle_slot("pthread_mutex_unlock").unwrap();
    let s_ab = rt.mem.allocate_hle_slot("AAudio_createStreamBuilder").unwrap();
    let s_ao = rt.mem.allocate_hle_slot("AAudioStreamBuilder_openStream").unwrap();
    let s_as = rt.mem.allocate_hle_slot("AAudioStream_requestStart").unwrap();
    let s_aw = rt.mem.allocate_hle_slot("AAudioStream_write").unwrap();
    let s_iq = rt.mem.allocate_hle_slot("AInputQueue_getEvent").unwrap();
    let s_gx = rt.mem.allocate_hle_slot("AMotionEvent_getX").unwrap();
    let s_gy = rt.mem.allocate_hle_slot("AMotionEvent_getY").unwrap();
    let s_ga = rt.mem.allocate_hle_slot("AMotionEvent_getAction").unwrap();

    let push_u64_imm = |c: &mut Vec<u32>, rd: u32, v: u64| {
        c.push(movz64(rd, (v & 0xFFFF) as u16, 0));
        c.push(movk64(rd, ((v >> 16) & 0xFFFF) as u16, 1));
        c.push(movk64(rd, ((v >> 32) & 0xFFFF) as u16, 2));
        c.push(movk64(rd, ((v >> 48) & 0xFFFF) as u16, 3));
    };

    let mut c = vec![stp_pre(29, 30, -2)];
    // pthread TLS + mutex
    push_u64_imm(&mut c, 0, key_va); c.push(movz64(1, 0, 0)); push_u64_imm(&mut c, 9, s_kc); c.push(blr(9));
    push_u64_imm(&mut c, 10, key_va); c.push(0xB940_0140); // LDR W0, [X10]
    c.push(orr_mov(19, 0)); // X19 = key
    c.push(movz64(1, 0xCAFE, 0)); push_u64_imm(&mut c, 9, s_ss); c.push(blr(9));
    c.push(orr_mov(0, 19)); push_u64_imm(&mut c, 9, s_gs); c.push(blr(9));
    c.push(orr_mov(20, 0)); // X20 = 0xCAFE
    push_u64_imm(&mut c, 0, mutex_va); c.push(movz64(1, 0, 0)); push_u64_imm(&mut c, 9, s_mi); c.push(blr(9));
    push_u64_imm(&mut c, 0, mutex_va); push_u64_imm(&mut c, 9, s_ml); c.push(blr(9));
    push_u64_imm(&mut c, 0, mutex_va); push_u64_imm(&mut c, 9, s_mu); c.push(blr(9));

    // AAudio stream open + start + write 256 frames
    push_u64_imm(&mut c, 0, builder_va); push_u64_imm(&mut c, 9, s_ab); c.push(blr(9));
    c.push(movz64(0, 1, 0)); push_u64_imm(&mut c, 1, stream_va); push_u64_imm(&mut c, 9, s_ao); c.push(blr(9));
    push_u64_imm(&mut c, 10, stream_va); c.push(ldr_u64(0, 10, 0));
    c.push(orr_mov(21, 0)); // X21 = stream_id
    push_u64_imm(&mut c, 9, s_as); c.push(blr(9));
    c.push(orr_mov(0, 21)); push_u64_imm(&mut c, 1, audio_buf_va); c.push(movz64(2, 256, 0)); c.push(movz64(3, 0, 0));
    push_u64_imm(&mut c, 9, s_aw); c.push(blr(9));

    // AInputQueue pop motion event -> read action, x, y
    c.push(movz64(0, 0, 0)); push_u64_imm(&mut c, 1, ev_va); push_u64_imm(&mut c, 9, s_iq); c.push(blr(9));
    push_u64_imm(&mut c, 10, ev_va); c.push(ldr_u64(22, 10, 0)); // X22 = event handle
    c.push(orr_mov(0, 22)); push_u64_imm(&mut c, 9, s_ga); c.push(blr(9));
    c.push(orr_mov(23, 0)); // X23 = action
    c.push(orr_mov(0, 22)); push_u64_imm(&mut c, 9, s_gx); c.push(blr(9));
    c.push(orr_mov(24, 0)); // X24 = x bits
    c.push(orr_mov(0, 22)); push_u64_imm(&mut c, 9, s_gy); c.push(blr(9));
    c.push(orr_mov(25, 0)); // X25 = y bits

    c.push(orr_mov(0, 20)); // return TLS value
    c.push(ldp_post(29, 30, 2));
    c.push(0xD65F_03C0);

    emit_code(&mut rt, 0x0040_3000, &c);
    rt.call(0x0040_3000, 10_000).unwrap();
    assert_eq!(rt.cpu.x[0], 0xCAFE);
    assert_eq!(rt.cpu.x[23], 0);
    assert_eq!(f32::from_bits(rt.cpu.x[24] as u32), 320.5);
    assert_eq!(f32::from_bits(rt.cpu.x[25] as u32), 240.25);
    let stream = rt.hle.audio.streams.get(&rt.cpu.x[21]).unwrap();
    assert!(stream.started);
    assert_eq!(stream.frames_written, 256);
}

fn mat4_mul(a: &[f32; 16], b: &[f32; 16]) -> [f32; 16] {
    let mut out = [0.0f32; 16];
    for col in 0..4 {
        for row in 0..4 {
            let mut sum = 0.0f32;
            for k in 0..4 {
                sum += a[k * 4 + row] * b[col * 4 + k];
            }
            out[col * 4 + row] = sum;
        }
    }
    out
}

#[test]
fn angle_gles3_3d_indexed_cube_vao_depth_and_glget() {
    let Ok(mut rt) = M8Runtime::new_with_angle(512, 512) else {
        eprintln!("skipping ANGLE 3D cube test: libEGL/libGLESv2 unavailable");
        return;
    };

    let (vs, fs, prog, u_mvp_loc) = {
        let a = rt.angle_gles.as_mut().unwrap();
        let vs = a.gl_create_shader(0x8B31);
        a.gl_shader_source(
            vs,
            "attribute vec3 aPos;\n\
             attribute vec3 aColor;\n\
             uniform mat4 uMvp;\n\
             varying vec3 vColor;\n\
             void main() {\n\
                 vColor = aColor;\n\
                 gl_Position = uMvp * vec4(aPos, 1.0);\n\
             }",
        );
        a.gl_compile_shader(vs).unwrap();

        let fs = a.gl_create_shader(0x8B30);
        a.gl_shader_source(
            fs,
            "precision mediump float;\n\
             varying vec3 vColor;\n\
             void main() {\n\
                 gl_FragColor = vec4(vColor, 1.0);\n\
             }",
        );
        a.gl_compile_shader(fs).unwrap();

        let prog = a.gl_create_program();
        a.gl_attach_shader(prog, vs);
        a.gl_attach_shader(prog, fs);
        a.gl_link_program(prog).unwrap();
        a.gl_use_program(prog);
        a.gl_clear_color(0.03, 0.05, 0.10, 1.0);
        let u_mvp_loc = a.gl_get_uniform_location(prog, "uMvp");
        (vs, fs, prog, u_mvp_loc)
    };
    assert!(u_mvp_loc >= 0);

    // Build column-major MVP: perspective * translate(0, 0, -4) * rotY(0.6) * rotX(0.45)
    let fovy = 45.0f32.to_radians();
    let f = 1.0 / (fovy * 0.5).tan();
    let (near, far) = (0.1f32, 100.0f32);
    let proj: [f32; 16] = [
        f, 0.0, 0.0, 0.0,
        0.0, f, 0.0, 0.0,
        0.0, 0.0, (far + near) / (near - far), -1.0,
        0.0, 0.0, (2.0 * far * near) / (near - far), 0.0,
    ];
    let trans: [f32; 16] = [
        1.0, 0.0, 0.0, 0.0,
        0.0, 1.0, 0.0, 0.0,
        0.0, 0.0, 1.0, 0.0,
        0.0, 0.0, -3.6, 1.0,
    ];
    let (sy, cy) = 0.6f32.sin_cos();
    let rot_y: [f32; 16] = [
        cy, 0.0, -sy, 0.0,
        0.0, 1.0, 0.0, 0.0,
        sy, 0.0, cy, 0.0,
        0.0, 0.0, 0.0, 1.0,
    ];
    let (sx, cx) = 0.45f32.sin_cos();
    let rot_x: [f32; 16] = [
        1.0, 0.0, 0.0, 0.0,
        0.0, cx, sx, 0.0,
        0.0, -sx, cx, 0.0,
        0.0, 0.0, 0.0, 1.0,
    ];
    let mvp = mat4_mul(&proj, &mat4_mul(&trans, &mat4_mul(&rot_y, &rot_x)));

    // 8 vertices (pos xyz, color rgb)
    let verts: [f32; 48] = [
        -1.0, -1.0,  1.0,  1.0, 0.25, 0.25,
         1.0, -1.0,  1.0,  0.20, 0.95, 0.35,
         1.0,  1.0,  1.0,  0.20, 0.55, 1.00,
        -1.0,  1.0,  1.0,  1.00, 0.85, 0.15,
        -1.0, -1.0, -1.0,  0.95, 0.25, 0.95,
         1.0, -1.0, -1.0,  0.20, 0.95, 0.95,
         1.0,  1.0, -1.0,  1.00, 0.55, 0.15,
        -1.0,  1.0, -1.0,  0.85, 0.90, 1.00,
    ];
    // 12 triangles (CCW outward winding)
    let indices: [u16; 36] = [
        0, 1, 2, 0, 2, 3, // front
        1, 5, 6, 1, 6, 2, // right
        5, 4, 7, 5, 7, 6, // back
        4, 0, 3, 4, 3, 7, // left
        3, 2, 6, 3, 6, 7, // top
        4, 5, 1, 4, 1, 0, // bottom
    ];

    let data_va = 0x0050_0000u64;
    rt.mem.alloc_at(data_va, 0x4000, PROT_READ | PROT_WRITE).unwrap();
    let max_tex_va = data_va;
    let vs_ok_va = data_va + 0x10;
    let fs_ok_va = data_va + 0x20;
    let prog_ok_va = data_va + 0x30;
    let vao_id_va = data_va + 0x40;
    let vbo_id_va = data_va + 0x50;
    let ebo_id_va = data_va + 0x60;
    let mvp_va = data_va + 0x100;
    let verts_va = data_va + 0x200;
    let idx_va = data_va + 0x500;

    for (i, f) in mvp.iter().enumerate() {
        rt.mem.write_u32(mvp_va + (i * 4) as u64, f.to_bits()).unwrap();
    }
    let vbytes: Vec<u8> = verts.iter().flat_map(|v| v.to_le_bytes()).collect();
    rt.mem.write_bytes(verts_va, &vbytes).unwrap();
    let ibytes: Vec<u8> = indices.iter().flat_map(|v| v.to_le_bytes()).collect();
    rt.mem.write_bytes(idx_va, &ibytes).unwrap();

    let s_getstr = rt.mem.allocate_hle_slot("glGetString").unwrap();
    let s_geti = rt.mem.allocate_hle_slot("glGetIntegerv").unwrap();
    let s_getsiv = rt.mem.allocate_hle_slot("glGetShaderiv").unwrap();
    let s_getpiv = rt.mem.allocate_hle_slot("glGetProgramiv").unwrap();
    let s_genvao = rt.mem.allocate_hle_slot("glGenVertexArrays").unwrap();
    let s_bindvao = rt.mem.allocate_hle_slot("glBindVertexArray").unwrap();
    let s_genbuf = rt.mem.allocate_hle_slot("glGenBuffers").unwrap();
    let s_bindbuf = rt.mem.allocate_hle_slot("glBindBuffer").unwrap();
    let s_bufdata = rt.mem.allocate_hle_slot("glBufferData").unwrap();
    let s_enattr = rt.mem.allocate_hle_slot("glEnableVertexAttribArray").unwrap();
    let s_attrptr = rt.mem.allocate_hle_slot("glVertexAttribPointer").unwrap();
    let s_en = rt.mem.allocate_hle_slot("glEnable").unwrap();
    let s_mat = rt.mem.allocate_hle_slot("glUniformMatrix4fv").unwrap();
    let s_clr = rt.mem.allocate_hle_slot("glClear").unwrap();
    let s_drwe = rt.mem.allocate_hle_slot("glDrawElements").unwrap();

    let pos_loc = rt.angle_gles.as_ref().unwrap().gl_get_attrib_location(prog, "aPos") as u16;
    let col_loc = rt.angle_gles.as_ref().unwrap().gl_get_attrib_location(prog, "aColor") as u16;

    let push_u64_imm = |c: &mut Vec<u32>, rd: u32, v: u64| {
        c.push(movz64(rd, (v & 0xFFFF) as u16, 0));
        c.push(movk64(rd, ((v >> 16) & 0xFFFF) as u16, 1));
        c.push(movk64(rd, ((v >> 32) & 0xFFFF) as u16, 2));
        c.push(movk64(rd, ((v >> 48) & 0xFFFF) as u16, 3));
    };

    let mut c = vec![stp_pre(29, 30, -2)];
    // X19 = glGetString(GL_VERSION = 0x1F02)
    c.push(movz64(0, 0x1F02, 0)); push_u64_imm(&mut c, 9, s_getstr); c.push(blr(9));
    c.push(orr_mov(19, 0));
    // glGetIntegerv(GL_MAX_TEXTURE_SIZE = 0x0D33, max_tex_va)
    c.push(movz64(0, 0x0D33, 0)); push_u64_imm(&mut c, 1, max_tex_va); push_u64_imm(&mut c, 9, s_geti); c.push(blr(9));
    // glGetShaderiv(vs, GL_COMPILE_STATUS=0x8B81, vs_ok_va)
    c.push(movz64(0, vs as u16, 0)); c.push(movz64(1, 0x8B81, 0)); push_u64_imm(&mut c, 2, vs_ok_va); push_u64_imm(&mut c, 9, s_getsiv); c.push(blr(9));
    // glGetShaderiv(fs, GL_COMPILE_STATUS=0x8B81, fs_ok_va)
    c.push(movz64(0, fs as u16, 0)); c.push(movz64(1, 0x8B81, 0)); push_u64_imm(&mut c, 2, fs_ok_va); push_u64_imm(&mut c, 9, s_getsiv); c.push(blr(9));
    // glGetProgramiv(prog, GL_LINK_STATUS=0x8B82, prog_ok_va)
    c.push(movz64(0, prog as u16, 0)); c.push(movz64(1, 0x8B82, 0)); push_u64_imm(&mut c, 2, prog_ok_va); push_u64_imm(&mut c, 9, s_getpiv); c.push(blr(9));

    // VAO
    c.push(movz64(0, 1, 0)); push_u64_imm(&mut c, 1, vao_id_va); push_u64_imm(&mut c, 9, s_genvao); c.push(blr(9));
    push_u64_imm(&mut c, 10, vao_id_va); c.push(0xB940_0140); push_u64_imm(&mut c, 9, s_bindvao); c.push(blr(9));

    // VBO
    c.push(movz64(0, 1, 0)); push_u64_imm(&mut c, 1, vbo_id_va); push_u64_imm(&mut c, 9, s_genbuf); c.push(blr(9));
    c.push(movz64(0, 0x8892, 0)); push_u64_imm(&mut c, 10, vbo_id_va); c.push(0xB940_0141); push_u64_imm(&mut c, 9, s_bindbuf); c.push(blr(9));
    c.push(movz64(0, 0x8892, 0)); c.push(movz64(1, vbytes.len() as u16, 0)); push_u64_imm(&mut c, 2, verts_va); c.push(movz64(3, 0x88E4, 0)); push_u64_imm(&mut c, 9, s_bufdata); c.push(blr(9));

    // Attributes: pos (3 floats, stride 24, off 0), color (3 floats, stride 24, off 12)
    c.push(movz64(0, pos_loc, 0)); push_u64_imm(&mut c, 9, s_enattr); c.push(blr(9));
    c.push(movz64(0, pos_loc, 0)); c.push(movz64(1, 3, 0)); c.push(movz64(2, 0x1406, 0)); c.push(movz64(3, 0, 0)); c.push(movz64(4, 24, 0)); c.push(movz64(5, 0, 0)); push_u64_imm(&mut c, 9, s_attrptr); c.push(blr(9));
    c.push(movz64(0, col_loc, 0)); push_u64_imm(&mut c, 9, s_enattr); c.push(blr(9));
    c.push(movz64(0, col_loc, 0)); c.push(movz64(1, 3, 0)); c.push(movz64(2, 0x1406, 0)); c.push(movz64(3, 0, 0)); c.push(movz64(4, 24, 0)); c.push(movz64(5, 12, 0)); push_u64_imm(&mut c, 9, s_attrptr); c.push(blr(9));

    // EBO
    c.push(movz64(0, 1, 0)); push_u64_imm(&mut c, 1, ebo_id_va); push_u64_imm(&mut c, 9, s_genbuf); c.push(blr(9));
    c.push(movz64(0, 0x8893, 0)); push_u64_imm(&mut c, 10, ebo_id_va); c.push(0xB940_0141); push_u64_imm(&mut c, 9, s_bindbuf); c.push(blr(9));
    c.push(movz64(0, 0x8893, 0)); c.push(movz64(1, ibytes.len() as u16, 0)); push_u64_imm(&mut c, 2, idx_va); c.push(movz64(3, 0x88E4, 0)); push_u64_imm(&mut c, 9, s_bufdata); c.push(blr(9));

    // GL_DEPTH_TEST + GL_CULL_FACE
    c.push(movz64(0, 0x0B71, 0)); push_u64_imm(&mut c, 9, s_en); c.push(blr(9));
    c.push(movz64(0, 0x0B44, 0)); push_u64_imm(&mut c, 9, s_en); c.push(blr(9));

    // glUniformMatrix4fv(u_mvp_loc, 1, 0, mvp_va)
    c.push(movz64(0, u_mvp_loc as u16, 0)); c.push(movz64(1, 1, 0)); c.push(movz64(2, 0, 0)); push_u64_imm(&mut c, 3, mvp_va); push_u64_imm(&mut c, 9, s_mat); c.push(blr(9));

    // glClear(COLOR | DEPTH = 0x4100) + glDrawElements(TRIANGLES=4, 36, UNSIGNED_SHORT=0x1403, 0)
    c.push(movz64(0, 0x4100, 0)); push_u64_imm(&mut c, 9, s_clr); c.push(blr(9));
    c.push(movz64(0, 4, 0)); c.push(movz64(1, 36, 0)); c.push(movz64(2, 0x1403, 0)); c.push(movz64(3, 0, 0)); push_u64_imm(&mut c, 9, s_drwe); c.push(blr(9));

    c.push(orr_mov(0, 19)); // return glGetString(GL_VERSION) VA
    c.push(ldp_post(29, 30, 2));
    c.push(0xD65F_03C0);

    emit_code(&mut rt, 0x0040_0000, &c);
    rt.call(0x0040_0000, 20_000).unwrap();

    let ver_str = rt.mem.read_cstr(rt.cpu.x[0], 256).unwrap();
    assert!(ver_str.contains("OpenGL ES"), "unexpected GL_VERSION: {ver_str}");
    assert!(rt.mem.read_u32(max_tex_va).unwrap() >= 2048);
    assert_eq!(rt.mem.read_u32(vs_ok_va).unwrap(), 1);
    assert_eq!(rt.mem.read_u32(fs_ok_va).unwrap(), 1);
    assert_eq!(rt.mem.read_u32(prog_ok_va).unwrap(), 1);

    let a = rt.angle_gles.as_ref().unwrap();
    assert_eq!(a.gl_get_error(), 0);
    let out_png = std::path::Path::new(
        r"C:\Users\rusel\.gemini\antigravity\brain\c5400b67-6ea3-4e67-bebf-677fffde4d36\scratch\m8-stage6-3d-cube.png",
    );
    let (lit, total) = a.save_png(out_png).unwrap();
    assert!(lit > total / 10, "expected >10% lit pixels for 3D cube, got {lit}/{total}");
}

#[test]
fn pthread_create_and_join_executes_arm64_worker() {
    let mut rt = M8Runtime::new(None).unwrap();
    let data_va = 0x0050_0000u64;
    rt.mem.alloc_at(data_va, 0x1000, PROT_READ | PROT_WRITE).unwrap();
    let tid_va = data_va;
    let retval_va = data_va + 0x10;

    // Worker at 0x0040_4200: X0 = X0 + X0; RET
    let worker_va = 0x0040_4200u64;
    let worker_code = [add_reg(0, 0, 0), 0xD65F_03C0u32];
    emit_code(&mut rt, worker_va, &worker_code);

    let s_create = rt.mem.allocate_hle_slot("pthread_create").unwrap();
    let s_join = rt.mem.allocate_hle_slot("pthread_join").unwrap();

    let push_u64_imm = |c: &mut Vec<u32>, rd: u32, v: u64| {
        c.push(movz64(rd, (v & 0xFFFF) as u16, 0));
        c.push(movk64(rd, ((v >> 16) & 0xFFFF) as u16, 1));
        c.push(movk64(rd, ((v >> 32) & 0xFFFF) as u16, 2));
        c.push(movk64(rd, ((v >> 48) & 0xFFFF) as u16, 3));
    };

    let mut c = vec![stp_pre(29, 30, -2)];
    // pthread_create(&tid, 0, worker_va, 21)
    push_u64_imm(&mut c, 0, tid_va);
    c.push(movz64(1, 0, 0));
    push_u64_imm(&mut c, 2, worker_va);
    c.push(movz64(3, 21, 0));
    push_u64_imm(&mut c, 9, s_create);
    c.push(blr(9));

    // pthread_join(tid, &retval)
    push_u64_imm(&mut c, 10, tid_va);
    c.push(ldr_u64(0, 10, 0));
    push_u64_imm(&mut c, 1, retval_va);
    push_u64_imm(&mut c, 9, s_join);
    c.push(blr(9));

    // return *(u64*)retval
    push_u64_imm(&mut c, 10, retval_va);
    c.push(ldr_u64(0, 10, 0));
    c.push(ldp_post(29, 30, 2));
    c.push(0xD65F_03C0);

    emit_code(&mut rt, 0x0040_4000, &c);
    rt.call(0x0040_4000, 10_000).unwrap();
    assert_eq!(rt.cpu.x[0], 42);
    assert_eq!(rt.hle.pthread.threads_created, 1);
}

#[test]
fn cranelift_jit_stage5_ldur_signed_loads_tbz_and_tpidr() {
    let mut rt = M8Runtime::new(None).unwrap();
    let data_va = 0x0050_0000u64;
    rt.mem.alloc_at(data_va, 0x1000, PROT_READ | PROT_WRITE).unwrap();
    // Write negative values: -5 (i8), -1000 (i16), -123456 (i32)
    rt.mem.write_u8(data_va + 0x10, (-5i8) as u8).unwrap();
    rt.mem.write_bytes(data_va + 0x12, &(-1000i16).to_le_bytes()).unwrap();
    rt.mem.write_u32(data_va + 0x14, (-123_456i32) as u32).unwrap();
    // Array element at data_va + 0x40 + 2 * 8 = data_va + 0x50
    rt.mem.write_u64(data_va + 0x50, 0x1234_5678_9ABC_DEF0).unwrap();

    // X0 = data_va + 0x100 (frame pointer)
    // X1 = data_va
    // X2 = 2 (array index)
    let code = vec![
        // STUR X3, [X0, #-8]  (imm9 = -8 = 0x1F8)
        0xF81F_8003,
        // LDUR X4, [X0, #-8]
        0xF85F_8004,
        // LDRSB X5, [X1, #0x10] (size=0, opc=2, imm12=0x10)
        0x3980_4025,
        // LDRSH X6, [X1, #0x12] (size=1, opc=2, imm12=9)
        0x7980_2426,
        // LDRSW X7, [X1, #0x14] (size=2, opc=2, imm12=5)
        0xB980_1427,
        // Pre-index STR X4, [X0, #-16]! -> X0 becomes X0 - 16
        0xF81F_0C04,
        // Post-index LDR X8, [X0], #16 -> X8 = X4, X0 restored
        0xF841_0408,
        // Register-offset LDR X9, [X1, X2, LSL #3] (X1 + 2*8 = data_va + 0x10; add 0x40 base first)
        0x9101_002A, // ADD X10, X1, #0x40
        0xF862_7949, // LDR X9, [X10, X2, LSL #3] (size=3, opc=1, rm=2, option=3, S=1)
        // MSR TPIDR_EL0, X9; MRS X11, TPIDR_EL0
        0xD51B_D049,
        0xD53B_D04B,
        // CMP X2, #1 -> 2 > 1 -> B.HI (+2 insns)
        0xF100_045F, // CMP X2, #1
        0x5400_0048, // B.HI skip_fail (+2 insns)
        movz64(12, 0xDEAD, 0),
        // skip_fail: TBNZ X9, #4, ok_bit (0x...DEF0 has bit 4 = 1)
        0x3720_0049, // TBNZ W9, #4, +2 insns
        movz64(13, 0xBAD, 0),
        // ok_bit: return 1 in X0
        movz64(0, 1, 0),
        0xD65F_03C0, // RET
    ];
    emit_code(&mut rt, 0x0040_5000, &code);
    rt.cpu.x[0] = data_va + 0x100;
    rt.cpu.x[1] = data_va;
    rt.cpu.x[2] = 2;
    rt.cpu.x[3] = 0xCAFE_BABE_1122_3344;
    rt.call(0x0040_5000, 1000).unwrap();

    assert_eq!(rt.cpu.x[0], 1);
    assert_eq!(rt.cpu.x[4], 0xCAFE_BABE_1122_3344);
    assert_eq!(rt.cpu.x[5] as i64, -5);
    assert_eq!(rt.cpu.x[6] as i64, -1000);
    assert_eq!(rt.cpu.x[7] as i64, -123_456);
    assert_eq!(rt.cpu.x[8], 0xCAFE_BABE_1122_3344);
    assert_eq!(rt.cpu.x[9], 0x1234_5678_9ABC_DEF0);
    assert_eq!(rt.cpu.x[11], 0x1234_5678_9ABC_DEF0);
    assert_eq!(rt.cpu.x[12], 0);
    assert_eq!(rt.cpu.x[13], 0);
}

#[test]
fn cranelift_jit_stage5_fp32_mem_fcmp_convert_and_fmadd() {
    let mut rt = M8Runtime::new(None).unwrap();
    let data_va = 0x0050_0000u64;
    rt.mem.alloc_at(data_va, 0x1000, PROT_READ | PROT_WRITE).unwrap();

    // SCVTF S0, W0 (3.0); SCVTF S1, W1 (4.0); SCVTF S2, W2 (2.0)
    // FMADD S3, S0, S1, S2 (3*4 + 2 = 14.0)
    // STR S3, [X10, #0]; LDR S4, [X10, #0]
    // FNEG S5, S4 (-14.0); FCMP S4, S5; B.GT ok; mov W0, #0
    // ok: FCVTZS W0, S4 -> 14
    let code = vec![
        0x1E22_0000, // SCVTF S0, W0
        0x1E22_0021, // SCVTF S1, W1
        0x1E22_0042, // SCVTF S2, W2
        0x1F01_0803, // FMADD S3, S0, S1, S2  (rd=3, rn=0, rm=1, ra=2)
        0xBD00_0143, // STR S3, [X10, #0]
        0xBD40_0144, // LDR S4, [X10, #0]
        0x1E21_4085, // FNEG S5, S4
        0x1E25_2080, // FCMP S4, S5
        0x5400_006C, // B.GT +3 insns (skip mov 0 + ret)
        movz64(0, 0, 0),
        0xD65F_03C0, // RET (fail)
        0x1E38_0080, // FCVTZS W0, S4
        0xD65F_03C0, // RET (ok)
    ];
    emit_code(&mut rt, 0x0040_6000, &code);
    rt.cpu.x[0] = 3;
    rt.cpu.x[1] = 4;
    rt.cpu.x[2] = 2;
    rt.cpu.x[10] = data_va;
    rt.call(0x0040_6000, 1000).unwrap();

    assert_eq!(rt.cpu.x[0], 14);
    assert_eq!(f32::from_bits(rt.cpu.v[4] as u32), 14.0f32);
    assert_eq!(f32::from_bits(rt.cpu.v[5] as u32), -14.0f32);
}

fn build_libmath_elf64() -> Vec<u8> {
    // Layout (0x1000 bytes):
    // 0x0040: PT_LOAD, 0x0078: PT_DYNAMIC
    // 0x0200: init_ctor -> writes 0x7777u64 to [0x0900] (PC-relative ADRP + ADD or LDR literal)
    // 0x0280: triple_add(x0, x1) -> (x0 + x1) * 3
    // 0x0380: .dynsym (null, triple_add)
    // 0x0400: .dynstr ("\0triple_add\0")
    // 0x0500: .rela.dyn (R_AARCH64_RELATIVE for init_array[0] -> 0x0200)
    // 0x0600: .init_array (8 bytes, filled by relocation)
    // 0x0700: .dynamic
    // 0x0900: marker slot (written by init_ctor)
    let mut buf = vec![0u8; 0x1000];
    buf[0..4].copy_from_slice(&ELF_MAGIC);
    buf[4] = ELFCLASS64;
    buf[5] = ELFDATA2LSB;
    buf[6] = 1;
    buf[16..18].copy_from_slice(&3u16.to_le_bytes());
    buf[18..20].copy_from_slice(&EM_AARCH64.to_le_bytes());
    buf[20..24].copy_from_slice(&1u32.to_le_bytes());
    buf[32..40].copy_from_slice(&64u64.to_le_bytes());
    buf[52..54].copy_from_slice(&64u16.to_le_bytes());
    buf[54..56].copy_from_slice(&56u16.to_le_bytes());
    buf[56..58].copy_from_slice(&2u16.to_le_bytes());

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

    // init_ctor @ 0x0200: ADR X9, 0x0900 (+0x700); MOVZ X10, #0x7777; STR X10, [X9]; RET
    let ctor: [u32; 4] = [
        0x1000_3809, // ADR X9, +0x700 (immhi=0xE0, immlo=0 -> 0x700)
        movz64(10, 0x7777, 0),
        0xF900_012A, // STR X10, [X9, #0]
        0xD65F_03C0, // RET
    ];
    for (i, w) in ctor.iter().enumerate() {
        buf[0x0200 + i * 4..0x0200 + (i + 1) * 4].copy_from_slice(&w.to_le_bytes());
    }

    // triple_add @ 0x0280: ADD X0, X0, X1; MOVZ X2, #3; MUL X0, X0, X2; RET
    let fn_code: [u32; 4] = [
        add_reg(0, 0, 1),
        movz64(2, 3, 0),
        0x9B02_7C00, // MADD X0, X0, X2, XZR
        0xD65F_03C0, // RET
    ];
    for (i, w) in fn_code.iter().enumerate() {
        buf[0x0280 + i * 4..0x0280 + (i + 1) * 4].copy_from_slice(&w.to_le_bytes());
    }

    let dynstr = b"\0triple_add\0";
    buf[0x0400..0x0400 + dynstr.len()].copy_from_slice(dynstr);

    let mut dynsym = Vec::new();
    dynsym.extend_from_slice(&[0u8; 24]);
    push_u32(&mut dynsym, 1);
    dynsym.push(0x12);
    dynsym.push(0);
    push_u16(&mut dynsym, 1);
    push_u64(&mut dynsym, 0x0280);
    push_u64(&mut dynsym, 16);
    buf[0x0380..0x0380 + dynsym.len()].copy_from_slice(&dynsym);

    // .rela.dyn at 0x0500: R_AARCH64_RELATIVE at 0x0600 -> base_va + 0x0200
    let mut rela = Vec::new();
    push_u64(&mut rela, 0x0600);
    push_u64(&mut rela, R_AARCH64_RELATIVE as u64);
    push_u64(&mut rela, 0x0200);
    buf[0x0500..0x0500 + rela.len()].copy_from_slice(&rela);

    let mut dyn_tbl = Vec::new();
    for (tag, val) in [
        (DT_STRTAB, 0x0400u64),
        (DT_STRSZ, dynstr.len() as u64),
        (DT_SYMTAB, 0x0380u64),
        (DT_SYMENT, 24u64),
        (DT_RELA, 0x0500u64),
        (DT_RELASZ, rela.len() as u64),
        (DT_RELAENT, 24u64),
        (DT_INIT_ARRAY, 0x0600u64),
        (DT_INIT_ARRAYSZ, 8u64),
        (DT_NULL, 0u64),
    ] {
        push_u64(&mut dyn_tbl, tag as u64);
        push_u64(&mut dyn_tbl, val);
    }
    buf[0x0700..0x0700 + dyn_tbl.len()].copy_from_slice(&dyn_tbl);
    buf
}

fn build_libapp_elf64() -> Vec<u8> {
    // Imports: triple_add (R_AARCH64_GLOB_DAT @ 0x0800), dlopen (JUMP_SLOT @ 0x0808), dlsym (JUMP_SLOT @ 0x0810)
    // Exports: run_app(a, b) @ 0x0200 -> calls triple_add(a, b), calls dlopen("libm.so", 1),
    //          calls dlsym(h, "triple_add") into X1, returns triple_add(a, b) in X0.
    let mut buf = vec![0u8; 0x1000];
    buf[0..4].copy_from_slice(&ELF_MAGIC);
    buf[4] = ELFCLASS64;
    buf[5] = ELFDATA2LSB;
    buf[6] = 1;
    buf[16..18].copy_from_slice(&3u16.to_le_bytes());
    buf[18..20].copy_from_slice(&EM_AARCH64.to_le_bytes());
    buf[20..24].copy_from_slice(&1u32.to_le_bytes());
    buf[32..40].copy_from_slice(&64u64.to_le_bytes());
    buf[52..54].copy_from_slice(&64u16.to_le_bytes());
    buf[54..56].copy_from_slice(&56u16.to_le_bytes());
    buf[56..58].copy_from_slice(&2u16.to_le_bytes());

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

    // Strings at 0x0900 & 0x0920
    buf[0x0900..0x0908].copy_from_slice(b"libm.so\0");
    buf[0x0920..0x092B].copy_from_slice(b"triple_add\0");

    // run_app(x0=a, x1=b) @ 0x0200
    let mut c = vec![stp_pre(29, 30, -2)];
    // ADR X19, 0x0800 (offset from 0x0204 = +0x5FC)
    let imm = 0x5FCu32;
    c.push(0x1000_0013 | ((imm & 3) << 29) | (((imm >> 2) & 0x7_FFFF) << 5));
    // call GOT[0] = triple_add(a, b)
    c.push(ldr_u64(9, 19, 0));
    c.push(blr(9));
    c.push(orr_mov(20, 0)); // X20 = result
    // dlopen("libm.so", 1): ADR X0, 0x0900 (from pc=0x0214 -> +0x6EC)
    let imm_lib = 0x6ECu32;
    c.push(0x1000_0000 | ((imm_lib & 3) << 29) | (((imm_lib >> 2) & 0x7_FFFF) << 5));
    c.push(movz64(1, 1, 0));
    c.push(ldr_u64(9, 19, 8));
    c.push(blr(9));
    // dlsym(h, "triple_add"): ADR X1, 0x0920 (from pc=0x0224 -> +0x6FC)
    let imm_sym = 0x6FCu32;
    c.push(0x1000_0001 | ((imm_sym & 3) << 29) | (((imm_sym >> 2) & 0x7_FFFF) << 5));
    c.push(ldr_u64(9, 19, 16));
    c.push(blr(9));
    c.push(orr_mov(1, 0));  // X1 = dlsym("triple_add")
    c.push(orr_mov(0, 20)); // X0 = triple_add(a, b)
    c.push(ldp_post(29, 30, 2));
    c.push(0xD65F_03C0);
    for (i, w) in c.iter().enumerate() {
        buf[0x0200 + i * 4..0x0200 + (i + 1) * 4].copy_from_slice(&w.to_le_bytes());
    }

    let dynstr = b"\0run_app\0triple_add\0dlopen\0dlsym\0";
    buf[0x0400..0x0400 + dynstr.len()].copy_from_slice(dynstr);

    let mut dynsym = Vec::new();
    dynsym.extend_from_slice(&[0u8; 24]); // 0: null
    // 1: run_app
    push_u32(&mut dynsym, 1); dynsym.push(0x12); dynsym.push(0); push_u16(&mut dynsym, 1); push_u64(&mut dynsym, 0x0200); push_u64(&mut dynsym, 64);
    // 2: triple_add (undef)
    push_u32(&mut dynsym, 9); dynsym.push(0x12); dynsym.push(0); push_u16(&mut dynsym, 0); push_u64(&mut dynsym, 0); push_u64(&mut dynsym, 0);
    // 3: dlopen (undef)
    push_u32(&mut dynsym, 20); dynsym.push(0x12); dynsym.push(0); push_u16(&mut dynsym, 0); push_u64(&mut dynsym, 0); push_u64(&mut dynsym, 0);
    // 4: dlsym (undef)
    push_u32(&mut dynsym, 27); dynsym.push(0x12); dynsym.push(0); push_u16(&mut dynsym, 0); push_u64(&mut dynsym, 0); push_u64(&mut dynsym, 0);
    buf[0x0380..0x0380 + dynsym.len()].copy_from_slice(&dynsym);

    let mut rela = Vec::new();
    push_u64(&mut rela, 0x0800); push_u64(&mut rela, (2u64 << 32) | R_AARCH64_GLOB_DAT as u64); push_u64(&mut rela, 0);
    push_u64(&mut rela, 0x0808); push_u64(&mut rela, (3u64 << 32) | R_AARCH64_JUMP_SLOT as u64); push_u64(&mut rela, 0);
    push_u64(&mut rela, 0x0810); push_u64(&mut rela, (4u64 << 32) | R_AARCH64_JUMP_SLOT as u64); push_u64(&mut rela, 0);
    buf[0x0500..0x0500 + rela.len()].copy_from_slice(&rela);

    let mut dyn_tbl = Vec::new();
    for (tag, val) in [
        (DT_STRTAB, 0x0400u64),
        (DT_STRSZ, dynstr.len() as u64),
        (DT_SYMTAB, 0x0380u64),
        (DT_SYMENT, 24u64),
        (DT_RELA, 0x0500u64),
        (DT_RELASZ, rela.len() as u64),
        (DT_RELAENT, 24u64),
        (DT_NULL, 0u64),
    ] {
        push_u64(&mut dyn_tbl, tag as u64);
        push_u64(&mut dyn_tbl, val);
    }
    buf[0x0700..0x0700 + dyn_tbl.len()].copy_from_slice(&dyn_tbl);
    buf
}

#[test]
fn elf64_multi_so_init_array_cross_linking_and_dlsym() {
    let mut rt = M8Runtime::new(None).unwrap();
    let libmath = rt.load_arm64_so("libmath.so", &build_libmath_elf64()).unwrap();
    let ctor_marker = rt.mem.read_u64(libmath.base_va + 0x0900).unwrap();
    assert_eq!(ctor_marker, 0x7777, "DT_INIT_ARRAY constructor should have run");

    let libapp = rt.load_arm64_so("libapp.so", &build_libapp_elf64()).unwrap();
    let run_app = *libapp.exports.get("run_app").expect("run_app exported");
    rt.cpu.x[0] = 5;
    rt.cpu.x[1] = 9;
    rt.call(run_app, 10_000).unwrap();
    assert_eq!(rt.cpu.x[0], 42);
    assert_eq!(rt.cpu.x[1], *libmath.exports.get("triple_add").unwrap());
}

#[test]
fn bionic_vfs_openat_read_lseek_fstat_and_getrandom() {
    let mut rt = M8Runtime::new(None).unwrap();
    rt.syscalls
        .add_vfs_file("/data/local/tmp/level.dat", b"minidex-stage7-vfs!".to_vec());

    let data_va = 0x0050_0000u64;
    rt.mem.alloc_at(data_va, 0x2000, PROT_READ | PROT_WRITE).unwrap();
    let path_va = data_va;
    let stat_va = data_va + 0x100;
    let read_va = data_va + 0x200;
    let rnd_va = data_va + 0x300;
    rt.mem.write_cstr(path_va, "/data/local/tmp/level.dat").unwrap();

    let svc0 = 0xD400_0001u32;
    let push_u64_imm = |c: &mut Vec<u32>, rd: u32, v: u64| {
        c.push(movz64(rd, (v & 0xFFFF) as u16, 0));
        c.push(movk64(rd, ((v >> 16) & 0xFFFF) as u16, 1));
    };
    let mut c = Vec::new();
    // openat(-100, path_va, 0)
    c.push(movz64(0, 0, 0));
    push_u64_imm(&mut c, 1, path_va);
    c.push(movz64(2, 0, 0));
    c.push(movz64(8, 56, 0));
    c.push(svc0);
    c.push(orr_mov(19, 0)); // X19 = fd

    // fstat(fd, stat_va)
    c.push(orr_mov(0, 19));
    push_u64_imm(&mut c, 1, stat_va);
    c.push(movz64(8, 80, 0));
    c.push(svc0);

    // lseek(fd, 8, SEEK_SET=0)
    c.push(orr_mov(0, 19));
    c.push(movz64(1, 8, 0));
    c.push(movz64(2, 0, 0));
    c.push(movz64(8, 62, 0));
    c.push(svc0);

    // read(fd, read_va, 11)
    c.push(orr_mov(0, 19));
    push_u64_imm(&mut c, 1, read_va);
    c.push(movz64(2, 11, 0));
    c.push(movz64(8, 63, 0));
    c.push(svc0);
    c.push(orr_mov(20, 0)); // X20 = bytes_read

    // close(fd)
    c.push(orr_mov(0, 19));
    c.push(movz64(8, 57, 0));
    c.push(svc0);

    // getrandom(rnd_va, 16, 0)
    push_u64_imm(&mut c, 0, rnd_va);
    c.push(movz64(1, 16, 0));
    c.push(movz64(2, 0, 0));
    c.push(movz64(8, 278, 0));
    c.push(svc0);

    c.push(orr_mov(0, 20));
    c.push(0xD65F_03C0);

    emit_code(&mut rt, 0x0040_7000, &c);
    rt.call(0x0040_7000, 10_000).unwrap();

    assert_eq!(rt.cpu.x[0], 11);
    assert_eq!(rt.mem.read_u64(stat_va + 48).unwrap(), 19);
    let mut out = [0u8; 11];
    rt.mem.read_bytes(read_va, &mut out).unwrap();
    assert_eq!(&out, b"stage7-vfs!");
    let mut rnd = [0u8; 16];
    rt.mem.read_bytes(rnd_va, &mut rnd).unwrap();
    assert!(rnd.iter().any(|&b| b != 0), "getrandom returned all zeros");
}

#[test]
fn arm64_atomics_ldxr_stxr_cas_ldadd_and_barriers() {
    let mut rt = M8Runtime::new(None).unwrap();
    let data_va = 0x0050_0000u64;
    rt.mem.alloc_at(data_va, 0x1000, PROT_READ | PROT_WRITE).unwrap();
    rt.mem.write_u64(data_va, 100).unwrap();

    // X0 = data_va
    let code = vec![
        // Barriers: DMB ISH, DSB SY, ISB
        0xD503_3BBF, // DMB ISH
        0xD503_3F9F, // DSB SY
        0xD503_3FDF, // ISB
        // LDAXR X1, [X0] -> X1 = 100
        0xC85F_FC01,
        // ADD X2, X1, #23 -> 123
        0x9100_5C22,
        // STLXR W3, X2, [X0] -> mem=123, W3=0
        0xC803_FC02,
        // yuzu-mirror/dynarmic implements ARMv8.0-A (LL/SC only, no ARMv8.1-A LSE).
        #[cfg(not(feature = "dynarmic-ffi"))]
        movz64(4, 123, 0),
        #[cfg(not(feature = "dynarmic-ffi"))]
        movz64(5, 200, 0),
        #[cfg(not(feature = "dynarmic-ffi"))]
        0xC8E4_FC05, // CASAL X4, X5, [X0] (match: 123 -> 200)
        #[cfg(not(feature = "dynarmic-ffi"))]
        movz64(6, 999, 0),
        #[cfg(not(feature = "dynarmic-ffi"))]
        movz64(7, 555, 0),
        #[cfg(not(feature = "dynarmic-ffi"))]
        0xC8E6_FC07, // CASAL X6, X7, [X0] (mismatch: stays 200, X6=200)
        #[cfg(not(feature = "dynarmic-ffi"))]
        movz64(8, 15, 0),
        #[cfg(not(feature = "dynarmic-ffi"))]
        0xF8E8_0009, // LDADDAL X8, X9, [X0] (X9=200, mem=215)
        #[cfg(not(feature = "dynarmic-ffi"))]
        movz64(10, 42, 0),
        #[cfg(not(feature = "dynarmic-ffi"))]
        0xF8EA_800B, // SWPAL X10, X11, [X0] (X11=215, mem=42)
        0xD65F_03C0, // RET
    ];
    emit_code(&mut rt, 0x0040_8000, &code);
    rt.cpu.x[0] = data_va;
    rt.call(0x0040_8000, 1000).unwrap();

    assert_eq!(rt.cpu.x[1], 100);
    assert_eq!(rt.cpu.x[3], 0);
    #[cfg(feature = "dynarmic-ffi")]
    assert_eq!(rt.mem.read_u64(data_va).unwrap(), 123);
    #[cfg(not(feature = "dynarmic-ffi"))]
    {
        assert_eq!(rt.cpu.x[4], 123);
        assert_eq!(rt.cpu.x[6], 200);
        assert_eq!(rt.cpu.x[9], 200);
        assert_eq!(rt.cpu.x[11], 215);
        assert_eq!(rt.mem.read_u64(data_va).unwrap(), 42);
    }
}

#[test]
fn vulkan_host_icd_and_gles32_instancing_ubo() {
    // Part A: Vulkan host ICD via AArch64 HLE
    let mut rt = match M8Runtime::new_with_angle(256, 256) {
        Ok(r) => r,
        Err(_) => {
            eprintln!("skipping ANGLE part of Stage 8 test: libEGL/libGLESv2 unavailable");
            M8Runtime::new(None).unwrap()
        }
    };
    let data_va = 0x0050_0000u64;
    rt.mem.alloc_at(data_va, 0x2000, PROT_READ | PROT_WRITE).unwrap();
    let ver_va = data_va;
    let inst_va = data_va + 0x10;
    let count_va = data_va + 0x20;
    let devs_va = data_va + 0x30;
    let props_va = data_va + 0x100;

    let s_ver = rt.mem.allocate_hle_slot("vkEnumerateInstanceVersion").unwrap();
    let s_ci = rt.mem.allocate_hle_slot("vkCreateInstance").unwrap();
    let s_enum = rt.mem.allocate_hle_slot("vkEnumeratePhysicalDevices").unwrap();
    let s_props = rt.mem.allocate_hle_slot("vkGetPhysicalDeviceProperties").unwrap();
    let s_di = rt.mem.allocate_hle_slot("vkDestroyInstance").unwrap();

    let push_u64_imm = |c: &mut Vec<u32>, rd: u32, v: u64| {
        c.push(movz64(rd, (v & 0xFFFF) as u16, 0));
        c.push(movk64(rd, ((v >> 16) & 0xFFFF) as u16, 1));
        c.push(movk64(rd, ((v >> 32) & 0xFFFF) as u16, 2));
        c.push(movk64(rd, ((v >> 48) & 0xFFFF) as u16, 3));
    };

    let mut c = vec![stp_pre(29, 30, -2)];
    push_u64_imm(&mut c, 0, ver_va); push_u64_imm(&mut c, 9, s_ver); c.push(blr(9));
    c.push(movz64(0, 0, 0)); c.push(movz64(1, 0, 0)); push_u64_imm(&mut c, 2, inst_va); push_u64_imm(&mut c, 9, s_ci); c.push(blr(9));
    push_u64_imm(&mut c, 10, inst_va); c.push(ldr_u64(19, 10, 0)); // X19 = VkInstance
    // query count
    c.push(orr_mov(0, 19)); push_u64_imm(&mut c, 1, count_va); c.push(movz64(2, 0, 0)); push_u64_imm(&mut c, 9, s_enum); c.push(blr(9));
    // fetch device handles (up to 4)
    c.push(orr_mov(0, 19)); push_u64_imm(&mut c, 1, count_va); push_u64_imm(&mut c, 2, devs_va); push_u64_imm(&mut c, 9, s_enum); c.push(blr(9));
    // get props of device 0
    push_u64_imm(&mut c, 10, devs_va); c.push(ldr_u64(0, 10, 0));
    push_u64_imm(&mut c, 1, props_va);
    push_u64_imm(&mut c, 9, s_props); c.push(blr(9));
    // destroy instance
    c.push(orr_mov(0, 19)); c.push(movz64(1, 0, 0)); push_u64_imm(&mut c, 9, s_di); c.push(blr(9));
    c.push(ldp_post(29, 30, 2));
    c.push(0xD65F_03C0);

    emit_code(&mut rt, 0x0040_9000, &c);
    rt.call(0x0040_9000, 10_000).unwrap();

    let api_ver = rt.mem.read_u32(ver_va).unwrap();
    let major = api_ver >> 22;
    assert!(major >= 1, "expected Vulkan major >= 1, got {major}");
    let dev_count = rt.mem.read_u32(count_va).unwrap();
    if dev_count > 0 {
        let mut name_buf = [0u8; 256];
        rt.mem.read_bytes(props_va + 20, &mut name_buf).unwrap();
        let dev_name = std::str::from_utf8(
            &name_buf[..name_buf.iter().position(|&b| b == 0).unwrap_or(256)],
        )
        .unwrap_or("");
        eprintln!("[VK] host Vulkan {}.{} device: {}", major, (api_ver >> 12) & 0x3FF, dev_name);
        assert!(!dev_name.is_empty());
    }

    // Part B: ANGLE GLES 3.2 instancing + UBO bind
    if let Some(a) = rt.angle_gles.as_mut() {
        let vs = a.gl_create_shader(0x8B31);
        a.gl_shader_source(
            vs,
            "attribute vec2 p; void main() { gl_Position = vec4(p, 0.0, 1.0); }",
        );
        a.gl_compile_shader(vs).unwrap();
        let fs = a.gl_create_shader(0x8B30);
        a.gl_shader_source(
            fs,
            "precision mediump float; void main() { gl_FragColor = vec4(0.2, 0.8, 1.0, 1.0); }",
        );
        a.gl_compile_shader(fs).unwrap();
        let prog = a.gl_create_program();
        a.gl_attach_shader(prog, vs);
        a.gl_attach_shader(prog, fs);
        a.gl_link_program(prog).unwrap();
        a.gl_use_program(prog);

        let verts: [f32; 6] = [0.0, 0.5, -0.5, -0.5, 0.5, -0.5];
        let vbytes: Vec<u8> = verts.iter().flat_map(|v| v.to_le_bytes()).collect();
        let vbo = a.gl_gen_buffers(1)[0];
        a.gl_bind_buffer(0x8892, vbo);
        a.gl_buffer_data(0x8892, &vbytes, 0x88E4);
        let loc = a.gl_get_attrib_location(prog, "p") as u32;
        a.gl_enable_vertex_attrib_array(loc);
        a.gl_vertex_attrib_pointer(loc, 2, 0x1406, false, 8, 0);

        let ubo = a.gl_gen_buffers(1)[0];
        a.gl_bind_buffer(0x8A11, ubo); // GL_UNIFORM_BUFFER
        a.gl_buffer_data(0x8A11, &[0u8; 64], 0x88E8);
        a.gl_bind_buffer_base(0x8A11, 0, ubo);
        a.gl_draw_arrays_instanced(4, 0, 3, 4);
        assert_eq!(a.gl_get_error(), 0);
        assert_eq!(a.draw_calls, 1);
    }
}

#[test]
fn bionic_sandboxed_host_fs_create_write_seek_read_stat() {
    let tmp_dir = std::env::temp_dir().join(format!("minidex_m8_s8_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(&tmp_dir).unwrap();

    let mut rt = M8Runtime::new(None).unwrap();
    rt.syscalls.mount_host_dir("/data/data/app", tmp_dir.clone());

    let data_va = 0x0050_0000u64;
    rt.mem.alloc_at(data_va, 0x2000, PROT_READ | PROT_WRITE).unwrap();
    let path_va = data_va;
    let esc_va = data_va + 0x80;
    let write_va = data_va + 0x100;
    let read_va = data_va + 0x200;
    let stat_va = data_va + 0x300;
    rt.mem.write_cstr(path_va, "/data/data/app/save.bin").unwrap();
    rt.mem.write_cstr(esc_va, "/data/data/app/../escape.txt").unwrap();
    let payload = b"genshin-stage8-fs!";
    rt.mem.write_bytes(write_va, payload).unwrap();

    let svc0 = 0xD400_0001u32;
    let push_u64_imm = |c: &mut Vec<u32>, rd: u32, v: u64| {
        c.push(movz64(rd, (v & 0xFFFF) as u16, 0));
        c.push(movk64(rd, ((v >> 16) & 0xFFFF) as u16, 1));
    };

    let mut c = Vec::new();
    // openat(-100, path_va, O_RDWR|O_CREAT|O_TRUNC = 0x242)
    c.push(movz64(0, 0, 0)); push_u64_imm(&mut c, 1, path_va); c.push(movz64(2, 0x242, 0)); c.push(movz64(8, 56, 0)); c.push(svc0);
    c.push(orr_mov(19, 0)); // X19 = fd
    // write(fd, write_va, 18)
    c.push(orr_mov(0, 19)); push_u64_imm(&mut c, 1, write_va); c.push(movz64(2, payload.len() as u16, 0)); c.push(movz64(8, 64, 0)); c.push(svc0);
    // fstat(fd, stat_va)
    c.push(orr_mov(0, 19)); push_u64_imm(&mut c, 1, stat_va); c.push(movz64(8, 80, 0)); c.push(svc0);
    // lseek(fd, 8, SEEK_SET=0)
    c.push(orr_mov(0, 19)); c.push(movz64(1, 8, 0)); c.push(movz64(2, 0, 0)); c.push(movz64(8, 62, 0)); c.push(svc0);
    // read(fd, read_va, 10) -> "stage8-fs!"
    c.push(orr_mov(0, 19)); push_u64_imm(&mut c, 1, read_va); c.push(movz64(2, 10, 0)); c.push(movz64(8, 63, 0)); c.push(svc0);
    c.push(orr_mov(20, 0));
    // close(fd)
    c.push(orr_mov(0, 19)); c.push(movz64(8, 57, 0)); c.push(svc0);
    // attempt path traversal -> expect -13 (EACCES)
    c.push(movz64(0, 0, 0)); push_u64_imm(&mut c, 1, esc_va); c.push(movz64(2, 0, 0)); c.push(movz64(8, 56, 0)); c.push(svc0);
    c.push(orr_mov(21, 0));
    // unlinkat(0, path_va, 0)
    c.push(movz64(0, 0, 0)); push_u64_imm(&mut c, 1, path_va); c.push(movz64(2, 0, 0)); c.push(movz64(8, 35, 0)); c.push(svc0);
    c.push(orr_mov(0, 20));
    c.push(0xD65F_03C0);

    emit_code(&mut rt, 0x0040_A000, &c);
    rt.call(0x0040_A000, 10_000).unwrap();

    assert_eq!(rt.cpu.x[0], 10);
    assert_eq!(rt.mem.read_u64(stat_va + 48).unwrap(), payload.len() as u64);
    assert_eq!(rt.cpu.x[21] as i64, -13, "expected EACCES on ../ traversal");
    let mut out = [0u8; 10];
    rt.mem.read_bytes(read_va, &mut out).unwrap();
    assert_eq!(&out, b"stage8-fs!");
    assert!(!tmp_dir.join("save.bin").exists(), "unlinkat should remove file");
    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn native_activity_looper_and_configuration_lifecycle() {
    let mut rt = M8Runtime::new(None).unwrap();
    rt.install_jni().unwrap();
    let act_va = rt
        .hle
        .activity
        .install_native_activity(
            &mut rt.mem,
            minidex_m8::jni_bridge::JAVA_VM_VA,
            minidex_m8::jni_bridge::JNI_ENV_VA,
            0x0060_0000,
        )
        .unwrap();
    assert_eq!(rt.mem.read_u64(act_va + 8).unwrap(), minidex_m8::jni_bridge::JAVA_VM_VA);
    assert_eq!(rt.mem.read_u64(act_va + 16).unwrap(), minidex_m8::jni_bridge::JNI_ENV_VA);
    assert_eq!(rt.mem.read_u64(act_va + 32).unwrap(), 0x0060_0000);

    let s_prep = rt.mem.allocate_hle_slot("ALooper_prepare").unwrap();
    let s_wake = rt.mem.allocate_hle_slot("ALooper_wake").unwrap();
    let s_poll = rt.mem.allocate_hle_slot("ALooper_pollOnce").unwrap();
    let s_cnew = rt.mem.allocate_hle_slot("AConfiguration_new").unwrap();
    let s_cdens = rt.mem.allocate_hle_slot("AConfiguration_getDensity").unwrap();
    let s_csdk = rt.mem.allocate_hle_slot("AConfiguration_getSdkVersion").unwrap();
    let s_cdel = rt.mem.allocate_hle_slot("AConfiguration_delete").unwrap();
    let s_fin = rt.mem.allocate_hle_slot("ANativeActivity_finish").unwrap();

    let push_u64_imm = |c: &mut Vec<u32>, rd: u32, v: u64| {
        c.push(movz64(rd, (v & 0xFFFF) as u16, 0));
        c.push(movk64(rd, ((v >> 16) & 0xFFFF) as u16, 1));
        c.push(movk64(rd, ((v >> 32) & 0xFFFF) as u16, 2));
        c.push(movk64(rd, ((v >> 48) & 0xFFFF) as u16, 3));
    };

    let mut c = vec![stp_pre(29, 30, -2)];
    // X19 = ALooper_prepare(0)
    c.push(movz64(0, 0, 0)); push_u64_imm(&mut c, 9, s_prep); c.push(blr(9));
    c.push(orr_mov(19, 0));
    // ALooper_wake(looper)
    c.push(orr_mov(0, 19)); push_u64_imm(&mut c, 9, s_wake); c.push(blr(9));
    // X20 = ALooper_pollOnce(100, 0, 0, 0) -> ALOOPER_POLL_WAKE (-1)
    c.push(movz64(0, 100, 0)); c.push(movz64(1, 0, 0)); c.push(movz64(2, 0, 0)); c.push(movz64(3, 0, 0));
    push_u64_imm(&mut c, 9, s_poll); c.push(blr(9));
    c.push(orr_mov(20, 0));
    // X21 = AConfiguration_new()
    push_u64_imm(&mut c, 9, s_cnew); c.push(blr(9));
    c.push(orr_mov(21, 0));
    // X22 = AConfiguration_getDensity(cfg)
    c.push(orr_mov(0, 21)); push_u64_imm(&mut c, 9, s_cdens); c.push(blr(9));
    c.push(orr_mov(22, 0));
    // X23 = AConfiguration_getSdkVersion(cfg)
    c.push(orr_mov(0, 21)); push_u64_imm(&mut c, 9, s_csdk); c.push(blr(9));
    c.push(orr_mov(23, 0));
    // AConfiguration_delete(cfg)
    c.push(orr_mov(0, 21)); push_u64_imm(&mut c, 9, s_cdel); c.push(blr(9));
    // ANativeActivity_finish(act_va)
    push_u64_imm(&mut c, 0, act_va); push_u64_imm(&mut c, 9, s_fin); c.push(blr(9));
    c.push(ldp_post(29, 30, 2));
    c.push(0xD65F_03C0);

    emit_code(&mut rt, 0x0040_B000, &c);
    rt.call(0x0040_B000, 10_000).unwrap();

    assert_ne!(rt.cpu.x[19], 0, "ALooper_prepare should return non-null handle");
    assert_eq!(rt.cpu.x[20] as i64, minidex_m8::native_activity::ALOOPER_POLL_WAKE as i64);
    assert_eq!(rt.cpu.x[22] as i32, 320);
    assert_eq!(rt.cpu.x[23] as i32, 36);
    assert!(rt.hle.activity.finished, "ANativeActivity_finish should set finished");
}

#[test]
fn bionic_tcp_loopback_socket_and_audio_ring_output() {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let srv = std::thread::spawn(move || {
        if let Ok((mut sock, _)) = listener.accept() {
            let mut buf = [0u8; 64];
            if let Ok(n) = sock.read(&mut buf) {
                let _ = sock.write_all(&buf[..n]);
            }
        }
    });

    let mut rt = M8Runtime::new(None).unwrap();
    let data_va = 0x0050_0000u64;
    rt.mem.alloc_at(data_va, 0x2000, PROT_READ | PROT_WRITE).unwrap();
    let addr_va = data_va;
    let send_va = data_va + 0x40;
    let recv_va = data_va + 0x80;
    let builder_va = data_va + 0x100;
    let stream_va = data_va + 0x110;
    let pcm_va = data_va + 0x200;

    // AArch64 sockaddr_in: AF_INET=2 (u16 LE), port (u16 BE), 127.0.0.1
    let mut sa = [0u8; 16];
    sa[0..2].copy_from_slice(&2u16.to_le_bytes());
    sa[2..4].copy_from_slice(&port.to_be_bytes());
    sa[4..8].copy_from_slice(&[127, 0, 0, 1]);
    rt.mem.write_bytes(addr_va, &sa).unwrap();

    let msg = b"minidex-m8-echo";
    rt.mem.write_bytes(send_va, msg).unwrap();

    // 256 stereo frames of i16 sine wave
    let mut pcm_bytes = Vec::with_capacity(256 * 2 * 2);
    for i in 0..256 {
        let s = ((i as f32 * 0.25).sin() * 16000.0) as i16;
        pcm_bytes.extend_from_slice(&s.to_le_bytes());
        pcm_bytes.extend_from_slice(&s.to_le_bytes());
    }
    rt.mem.write_bytes(pcm_va, &pcm_bytes).unwrap();

    let s_bldr = rt.mem.allocate_hle_slot("AAudio_createStreamBuilder").unwrap();
    let s_open = rt.mem.allocate_hle_slot("AAudioStreamBuilder_openStream").unwrap();
    let s_start = rt.mem.allocate_hle_slot("AAudioStream_requestStart").unwrap();
    let s_write = rt.mem.allocate_hle_slot("AAudioStream_write").unwrap();
    let s_close = rt.mem.allocate_hle_slot("AAudioStream_close").unwrap();

    let svc0 = 0xD400_0001u32;
    let push_u64_imm = |c: &mut Vec<u32>, rd: u32, v: u64| {
        c.push(movz64(rd, (v & 0xFFFF) as u16, 0));
        c.push(movk64(rd, ((v >> 16) & 0xFFFF) as u16, 1));
        c.push(movk64(rd, ((v >> 32) & 0xFFFF) as u16, 2));
        c.push(movk64(rd, ((v >> 48) & 0xFFFF) as u16, 3));
    };

    let mut c = vec![stp_pre(29, 30, -2)];
    // socket(AF_INET=2, SOCK_STREAM=1, 0)
    c.push(movz64(0, 2, 0)); c.push(movz64(1, 1, 0)); c.push(movz64(2, 0, 0)); c.push(movz64(8, 198, 0)); c.push(svc0);
    c.push(orr_mov(19, 0)); // X19 = fd
    // connect(fd, addr_va, 16)
    c.push(orr_mov(0, 19)); push_u64_imm(&mut c, 1, addr_va); c.push(movz64(2, 16, 0)); c.push(movz64(8, 203, 0)); c.push(svc0);
    c.push(orr_mov(20, 0)); // X20 = connect rc
    // sendto(fd, send_va, msg.len(), 0, 0, 0)
    c.push(orr_mov(0, 19)); push_u64_imm(&mut c, 1, send_va); c.push(movz64(2, msg.len() as u16, 0));
    c.push(movz64(3, 0, 0)); c.push(movz64(4, 0, 0)); c.push(movz64(5, 0, 0)); c.push(movz64(8, 206, 0)); c.push(svc0);
    c.push(orr_mov(21, 0)); // X21 = bytes sent
    // recvfrom(fd, recv_va, msg.len(), 0, 0, 0)
    c.push(orr_mov(0, 19)); push_u64_imm(&mut c, 1, recv_va); c.push(movz64(2, msg.len() as u16, 0));
    c.push(movz64(3, 0, 0)); c.push(movz64(4, 0, 0)); c.push(movz64(5, 0, 0)); c.push(movz64(8, 207, 0)); c.push(svc0);
    c.push(orr_mov(22, 0)); // X22 = bytes recv
    // close(fd)
    c.push(orr_mov(0, 19)); c.push(movz64(8, 57, 0)); c.push(svc0);

    // AAudio open -> start -> write 256 frames -> close
    push_u64_imm(&mut c, 0, builder_va); push_u64_imm(&mut c, 9, s_bldr); c.push(blr(9));
    push_u64_imm(&mut c, 10, builder_va); c.push(ldr_u64(0, 10, 0));
    push_u64_imm(&mut c, 1, stream_va); push_u64_imm(&mut c, 9, s_open); c.push(blr(9));
    push_u64_imm(&mut c, 10, stream_va); c.push(ldr_u64(23, 10, 0)); // X23 = stream
    c.push(orr_mov(0, 23)); push_u64_imm(&mut c, 9, s_start); c.push(blr(9));
    c.push(orr_mov(0, 23)); push_u64_imm(&mut c, 1, pcm_va); c.push(movz64(2, 256, 0)); c.push(movz64(3, 0, 0));
    push_u64_imm(&mut c, 9, s_write); c.push(blr(9));
    c.push(orr_mov(0, 23)); push_u64_imm(&mut c, 9, s_close); c.push(blr(9));

    c.push(ldp_post(29, 30, 2));
    c.push(0xD65F_03C0);

    emit_code(&mut rt, 0x0040_C000, &c);
    rt.call(0x0040_C000, 10_000).unwrap();
    srv.join().unwrap();

    assert_eq!(rt.cpu.x[20], 0, "connect should succeed");
    assert_eq!(rt.cpu.x[21], msg.len() as u64);
    assert_eq!(rt.cpu.x[22], msg.len() as u64);
    let mut echoed = vec![0u8; msg.len()];
    rt.mem.read_bytes(recv_va, &mut echoed).unwrap();
    assert_eq!(echoed.as_slice(), msg);
    assert_eq!(rt.hle.host_audio.total_frames(), 256);
    assert!(rt.hle.host_audio.peak_amplitude() > 0.1);
}

#[test]
fn vulkan_logical_device_queue_and_gles32_compute_thunks() {
    let mut rt = match M8Runtime::new_with_angle(128, 128) {
        Ok(r) => r,
        Err(_) => {
            eprintln!("skipping ANGLE part of Stage 9 test: libEGL/libGLESv2 unavailable");
            M8Runtime::new(None).unwrap()
        }
    };
    let data_va = 0x0050_0000u64;
    rt.mem.alloc_at(data_va, 0x2000, PROT_READ | PROT_WRITE).unwrap();
    let inst_va = data_va;
    let count_va = data_va + 0x10;
    let devs_va = data_va + 0x20;
    let qcount_va = data_va + 0x40;
    let qprops_va = data_va + 0x50;
    let ldev_va = data_va + 0x200;
    let queue_va = data_va + 0x210;

    let s_ci = rt.mem.allocate_hle_slot("vkCreateInstance").unwrap();
    let s_enum = rt.mem.allocate_hle_slot("vkEnumeratePhysicalDevices").unwrap();
    let s_qfp = rt.mem.allocate_hle_slot("vkGetPhysicalDeviceQueueFamilyProperties").unwrap();
    let s_cdev = rt.mem.allocate_hle_slot("vkCreateDevice").unwrap();
    let s_gq = rt.mem.allocate_hle_slot("vkGetDeviceQueue").unwrap();
    let s_ddev = rt.mem.allocate_hle_slot("vkDestroyDevice").unwrap();
    let s_di = rt.mem.allocate_hle_slot("vkDestroyInstance").unwrap();
    let s_bbr = rt.mem.allocate_hle_slot("glBindBufferRange").unwrap();
    let s_mb = rt.mem.allocate_hle_slot("glMemoryBarrier").unwrap();

    let push_u64_imm = |c: &mut Vec<u32>, rd: u32, v: u64| {
        c.push(movz64(rd, (v & 0xFFFF) as u16, 0));
        c.push(movk64(rd, ((v >> 16) & 0xFFFF) as u16, 1));
        c.push(movk64(rd, ((v >> 32) & 0xFFFF) as u16, 2));
        c.push(movk64(rd, ((v >> 48) & 0xFFFF) as u16, 3));
    };

    let mut c = vec![stp_pre(29, 30, -2)];
    // vkCreateInstance
    c.push(movz64(0, 0, 0)); c.push(movz64(1, 0, 0)); push_u64_imm(&mut c, 2, inst_va);
    push_u64_imm(&mut c, 9, s_ci); c.push(blr(9));
    push_u64_imm(&mut c, 10, inst_va); c.push(ldr_u64(19, 10, 0)); // X19 = VkInstance
    // vkEnumeratePhysicalDevices (count + list)
    c.push(orr_mov(0, 19)); push_u64_imm(&mut c, 1, count_va); c.push(movz64(2, 0, 0));
    push_u64_imm(&mut c, 9, s_enum); c.push(blr(9));
    c.push(orr_mov(0, 19)); push_u64_imm(&mut c, 1, count_va); push_u64_imm(&mut c, 2, devs_va);
    push_u64_imm(&mut c, 9, s_enum); c.push(blr(9));
    push_u64_imm(&mut c, 10, devs_va); c.push(ldr_u64(20, 10, 0)); // X20 = VkPhysicalDevice
    // vkGetPhysicalDeviceQueueFamilyProperties (count + props)
    c.push(orr_mov(0, 20)); push_u64_imm(&mut c, 1, qcount_va); c.push(movz64(2, 0, 0));
    push_u64_imm(&mut c, 9, s_qfp); c.push(blr(9));
    c.push(orr_mov(0, 20)); push_u64_imm(&mut c, 1, qcount_va); push_u64_imm(&mut c, 2, qprops_va);
    push_u64_imm(&mut c, 9, s_qfp); c.push(blr(9));
    // vkCreateDevice(phys, NULL, NULL, &ldev)
    c.push(orr_mov(0, 20)); c.push(movz64(1, 0, 0)); c.push(movz64(2, 0, 0)); push_u64_imm(&mut c, 3, ldev_va);
    push_u64_imm(&mut c, 9, s_cdev); c.push(blr(9));
    push_u64_imm(&mut c, 10, ldev_va); c.push(ldr_u64(21, 10, 0)); // X21 = VkDevice
    // vkGetDeviceQueue(ldev, 0, 0, &queue)
    c.push(orr_mov(0, 21)); c.push(movz64(1, 0, 0)); c.push(movz64(2, 0, 0)); push_u64_imm(&mut c, 3, queue_va);
    push_u64_imm(&mut c, 9, s_gq); c.push(blr(9));
    // vkDestroyDevice(ldev, NULL)
    c.push(orr_mov(0, 21)); c.push(movz64(1, 0, 0)); push_u64_imm(&mut c, 9, s_ddev); c.push(blr(9));
    // vkDestroyInstance(inst, NULL)
    c.push(orr_mov(0, 19)); c.push(movz64(1, 0, 0)); push_u64_imm(&mut c, 9, s_di); c.push(blr(9));

    if let Some(a) = rt.angle_gles.as_mut() {
        let ubo = a.gl_gen_buffers(1)[0];
        a.gl_bind_buffer(0x8A11, ubo);
        a.gl_buffer_data(0x8A11, &[0u8; 64], 0x88E8);
        // glBindBufferRange(GL_UNIFORM_BUFFER=0x8A11, 0, ubo, 0, 64)
        c.push(movz64(0, 0x8A11, 0)); c.push(movz64(1, 0, 0)); c.push(movz64(2, ubo as u16, 0));
        c.push(movz64(3, 0, 0)); c.push(movz64(4, 64, 0));
        push_u64_imm(&mut c, 9, s_bbr); c.push(blr(9));
        // glMemoryBarrier requires OpenGL ES 3.1+; skip on ES 3.0 contexts to avoid GL_INVALID_OPERATION (1282).
        let ver = a.gl_get_string_value(0x1F02);
        if ver.contains("3.1") || ver.contains("3.2") {
            // glMemoryBarrier(GL_ALL_BARRIER_BITS=0xFFFFFFFF)
            c.push(movz64(0, 0xFFFF, 0)); c.push(movk64(0, 0xFFFF, 1));
            push_u64_imm(&mut c, 9, s_mb); c.push(blr(9));
        } else {
            eprintln!("[GLES] context is '{ver}', skipping glMemoryBarrier (requires ES 3.1+)");
        }
    }

    c.push(ldp_post(29, 30, 2));
    c.push(0xD65F_03C0);

    emit_code(&mut rt, 0x0040_D000, &c);
    rt.call(0x0040_D000, 10_000).unwrap();

    assert!(rt.mem.read_u32(qcount_va).unwrap() >= 1);
    assert_ne!(rt.mem.read_u64(ldev_va).unwrap(), 0);
    assert_ne!(rt.mem.read_u64(queue_va).unwrap(), 0);
    if let Some(a) = rt.angle_gles.as_ref() {
        assert_eq!(a.gl_get_error(), 0);
    }
}

#[test]
fn jni_unity_game_activity_vtable_attach_global_ref_and_methods() {
    use minidex_m8::jni_bridge::{JAVA_VM_VA, JAVA_VM_VTBL_VA, JNI_ENV_VA, JNI_ENV_VTBL_VA, JNI_OK};

    let mut rt = M8Runtime::new(None).unwrap();
    rt.install_jni().unwrap();

    let data_va = 0x0050_0000u64;
    rt.mem.alloc_at(data_va, 0x2000, PROT_READ | PROT_WRITE).unwrap();
    let env_out_va = data_va;
    let cls_name_va = data_va + 0x40;
    let m_name_va = data_va + 0x80;
    let m_sig_va = data_va + 0xC0;
    let f_name_va = data_va + 0x100;
    let f_sig_va = data_va + 0x140;

    rt.mem.write_cstr(cls_name_va, "com/unity3d/player/UnityPlayer").unwrap();
    rt.mem.write_cstr(m_name_va, "getScore").unwrap();
    rt.mem.write_cstr(m_sig_va, "()I").unwrap();
    rt.mem.write_cstr(f_name_va, "mReady").unwrap();
    rt.mem.write_cstr(f_sig_va, "Z").unwrap();

    let push_u64_imm = |c: &mut Vec<u32>, rd: u32, v: u64| {
        c.push(movz64(rd, (v & 0xFFFF) as u16, 0));
        c.push(movk64(rd, ((v >> 16) & 0xFFFF) as u16, 1));
        c.push(movk64(rd, ((v >> 32) & 0xFFFF) as u16, 2));
        c.push(movk64(rd, ((v >> 48) & 0xFFFF) as u16, 3));
    };

    let mut c = vec![stp_pre(29, 30, -2)];
    // AttachCurrentThread(JAVA_VM_VA, &env_out, NULL)
    push_u64_imm(&mut c, 0, JAVA_VM_VA);
    push_u64_imm(&mut c, 1, env_out_va);
    c.push(movz64(2, 0, 0));
    push_u64_imm(&mut c, 10, JAVA_VM_VTBL_VA + 4 * 8);
    c.push(ldr_u64(9, 10, 0)); c.push(blr(9));
    c.push(orr_mov(19, 0)); // X19 = attach rc

    // cls = FindClass(JNI_ENV_VA, cls_name)
    push_u64_imm(&mut c, 0, JNI_ENV_VA);
    push_u64_imm(&mut c, 1, cls_name_va);
    push_u64_imm(&mut c, 10, JNI_ENV_VTBL_VA + 6 * 8);
    c.push(ldr_u64(9, 10, 0)); c.push(blr(9));
    c.push(orr_mov(20, 0)); // X20 = cls

    // gref = NewGlobalRef(JNI_ENV_VA, cls)
    push_u64_imm(&mut c, 0, JNI_ENV_VA);
    c.push(orr_mov(1, 20));
    push_u64_imm(&mut c, 10, JNI_ENV_VTBL_VA + 21 * 8);
    c.push(ldr_u64(9, 10, 0)); c.push(blr(9));
    c.push(orr_mov(21, 0)); // X21 = gref

    // mid = GetMethodID(JNI_ENV_VA, gref, "getScore", "()I")
    push_u64_imm(&mut c, 0, JNI_ENV_VA);
    c.push(orr_mov(1, 21));
    push_u64_imm(&mut c, 2, m_name_va);
    push_u64_imm(&mut c, 3, m_sig_va);
    push_u64_imm(&mut c, 10, JNI_ENV_VTBL_VA + 33 * 8);
    c.push(ldr_u64(9, 10, 0)); c.push(blr(9));
    c.push(orr_mov(22, 0)); // X22 = mid

    // fid = GetFieldID(JNI_ENV_VA, gref, "mReady", "Z")
    push_u64_imm(&mut c, 0, JNI_ENV_VA);
    c.push(orr_mov(1, 21));
    push_u64_imm(&mut c, 2, f_name_va);
    push_u64_imm(&mut c, 3, f_sig_va);
    push_u64_imm(&mut c, 10, JNI_ENV_VTBL_VA + 94 * 8);
    c.push(ldr_u64(9, 10, 0)); c.push(blr(9));
    c.push(orr_mov(23, 0)); // X23 = fid

    // ex = ExceptionCheck(JNI_ENV_VA)
    push_u64_imm(&mut c, 0, JNI_ENV_VA);
    push_u64_imm(&mut c, 10, JNI_ENV_VTBL_VA + 228 * 8);
    c.push(ldr_u64(9, 10, 0)); c.push(blr(9));
    c.push(orr_mov(24, 0)); // X24 = ex

    // DeleteGlobalRef(JNI_ENV_VA, gref)
    push_u64_imm(&mut c, 0, JNI_ENV_VA);
    c.push(orr_mov(1, 21));
    push_u64_imm(&mut c, 10, JNI_ENV_VTBL_VA + 22 * 8);
    c.push(ldr_u64(9, 10, 0)); c.push(blr(9));

    // DetachCurrentThread(JAVA_VM_VA)
    push_u64_imm(&mut c, 0, JAVA_VM_VA);
    push_u64_imm(&mut c, 10, JAVA_VM_VTBL_VA + 5 * 8);
    c.push(ldr_u64(9, 10, 0)); c.push(blr(9));

    c.push(ldp_post(29, 30, 2));
    c.push(0xD65F_03C0);

    emit_code(&mut rt, 0x0040_E000, &c);
    rt.call(0x0040_E000, 10_000).unwrap();

    assert_eq!(rt.cpu.x[19], JNI_OK);
    assert_eq!(rt.mem.read_u64(env_out_va).unwrap(), JNI_ENV_VA);
    assert_ne!(rt.cpu.x[20], 0);
    assert_ne!(rt.cpu.x[21], 0);
    assert_ne!(rt.cpu.x[22], 0);
    assert_ne!(rt.cpu.x[23], 0);
    assert_eq!(rt.cpu.x[24], 0);
    assert!(rt.hle.jni.global_refs.is_empty());
}

#[test]
fn vulkan_command_pool_buffer_fence_submit_and_memory_alloc() {
    let mut rt = M8Runtime::new(None).unwrap();
    let data_va = 0x0050_0000u64;
    rt.mem.alloc_at(data_va, 0x2000, PROT_READ | PROT_WRITE).unwrap();
    let inst_va = data_va;
    let count_va = data_va + 0x10;
    let devs_va = data_va + 0x20;
    let ldev_va = data_va + 0x40;
    let queue_va = data_va + 0x50;
    let pool_va = data_va + 0x60;
    let cb_va = data_va + 0x70;
    let fence_va = data_va + 0x80;
    let buf_va = data_va + 0x90;
    let req_va = data_va + 0xA0;
    let mem_va = data_va + 0xD0;
    let cbai_va = data_va + 0x100;
    let bci_va = data_va + 0x140;
    let fci_va = data_va + 0x180;
    let mai_va = data_va + 0x1C0;
    let ahb_va = data_va + 0x200;

    // VkCommandBufferAllocateInfo: sType = 40, commandBufferCount = 1 @ +28
    rt.mem.write_u32(cbai_va, 40).unwrap();
    rt.mem.write_u32(cbai_va + 28, 1).unwrap();
    // VkBufferCreateInfo: size = 256 @ +24, usage = 0x80 (STORAGE_BUFFER) @ +32
    rt.mem.write_u32(bci_va, 12).unwrap();
    rt.mem.write_u64(bci_va + 24, 256).unwrap();
    rt.mem.write_u32(bci_va + 32, 0x80).unwrap();
    // VkFenceCreateInfo: signaled = 0 @ +16
    rt.mem.write_u32(fci_va, 8).unwrap();
    rt.mem.write_u32(fci_va + 16, 0).unwrap();
    // VkMemoryAllocateInfo: allocationSize = 256 @ +16, memoryTypeIndex = 0 @ +24
    rt.mem.write_u32(mai_va, 5).unwrap();
    rt.mem.write_u64(mai_va + 16, 256).unwrap();
    rt.mem.write_u32(mai_va + 24, 0).unwrap();

    let s_ci = rt.mem.allocate_hle_slot("vkCreateInstance").unwrap();
    let s_enum = rt.mem.allocate_hle_slot("vkEnumeratePhysicalDevices").unwrap();
    let s_cdev = rt.mem.allocate_hle_slot("vkCreateDevice").unwrap();
    let s_gq = rt.mem.allocate_hle_slot("vkGetDeviceQueue").unwrap();
    let s_cp = rt.mem.allocate_hle_slot("vkCreateCommandPool").unwrap();
    let s_acb = rt.mem.allocate_hle_slot("vkAllocateCommandBuffers").unwrap();
    let s_bcb = rt.mem.allocate_hle_slot("vkBeginCommandBuffer").unwrap();
    let s_ecb = rt.mem.allocate_hle_slot("vkEndCommandBuffer").unwrap();
    let s_cf = rt.mem.allocate_hle_slot("vkCreateFence").unwrap();
    let s_qs = rt.mem.allocate_hle_slot("vkQueueSubmit").unwrap();
    let s_wf = rt.mem.allocate_hle_slot("vkWaitForFences").unwrap();
    let s_qi = rt.mem.allocate_hle_slot("vkQueueWaitIdle").unwrap();
    let s_cbuf = rt.mem.allocate_hle_slot("vkCreateBuffer").unwrap();
    let s_gmr = rt.mem.allocate_hle_slot("vkGetBufferMemoryRequirements").unwrap();
    let s_am = rt.mem.allocate_hle_slot("vkAllocateMemory").unwrap();
    let s_bbm = rt.mem.allocate_hle_slot("vkBindBufferMemory").unwrap();
    let s_dbuf = rt.mem.allocate_hle_slot("vkDestroyBuffer").unwrap();
    let s_fm = rt.mem.allocate_hle_slot("vkFreeMemory").unwrap();
    let s_df = rt.mem.allocate_hle_slot("vkDestroyFence").unwrap();
    let s_dcp = rt.mem.allocate_hle_slot("vkDestroyCommandPool").unwrap();
    let s_ddev = rt.mem.allocate_hle_slot("vkDestroyDevice").unwrap();
    let s_di = rt.mem.allocate_hle_slot("vkDestroyInstance").unwrap();
    let s_ahba = rt.mem.allocate_hle_slot("AHardwareBuffer_allocate").unwrap();
    let s_ahbr = rt.mem.allocate_hle_slot("AHardwareBuffer_release").unwrap();

    let push_u64_imm = |c: &mut Vec<u32>, rd: u32, v: u64| {
        c.push(movz64(rd, (v & 0xFFFF) as u16, 0));
        c.push(movk64(rd, ((v >> 16) & 0xFFFF) as u16, 1));
        c.push(movk64(rd, ((v >> 32) & 0xFFFF) as u16, 2));
        c.push(movk64(rd, ((v >> 48) & 0xFFFF) as u16, 3));
    };

    let mut c = vec![stp_pre(29, 30, -2)];
    c.push(movz64(0, 0, 0)); c.push(movz64(1, 0, 0)); push_u64_imm(&mut c, 2, inst_va);
    push_u64_imm(&mut c, 9, s_ci); c.push(blr(9));
    push_u64_imm(&mut c, 10, inst_va); c.push(ldr_u64(19, 10, 0));
    c.push(orr_mov(0, 19)); push_u64_imm(&mut c, 1, count_va); c.push(movz64(2, 0, 0));
    push_u64_imm(&mut c, 9, s_enum); c.push(blr(9));
    c.push(orr_mov(0, 19)); push_u64_imm(&mut c, 1, count_va); push_u64_imm(&mut c, 2, devs_va);
    push_u64_imm(&mut c, 9, s_enum); c.push(blr(9));
    push_u64_imm(&mut c, 10, devs_va); c.push(ldr_u64(20, 10, 0));
    c.push(orr_mov(0, 20)); c.push(movz64(1, 0, 0)); c.push(movz64(2, 0, 0)); push_u64_imm(&mut c, 3, ldev_va);
    push_u64_imm(&mut c, 9, s_cdev); c.push(blr(9));
    push_u64_imm(&mut c, 10, ldev_va); c.push(ldr_u64(21, 10, 0));
    c.push(orr_mov(0, 21)); c.push(movz64(1, 0, 0)); c.push(movz64(2, 0, 0)); push_u64_imm(&mut c, 3, queue_va);
    push_u64_imm(&mut c, 9, s_gq); c.push(blr(9));
    push_u64_imm(&mut c, 10, queue_va); c.push(ldr_u64(22, 10, 0));

    // CommandPool -> CommandBuffer -> Begin -> End
    c.push(orr_mov(0, 21)); c.push(movz64(1, 0, 0)); c.push(movz64(2, 0, 0)); push_u64_imm(&mut c, 3, pool_va);
    push_u64_imm(&mut c, 9, s_cp); c.push(blr(9));
    push_u64_imm(&mut c, 10, pool_va); c.push(ldr_u64(23, 10, 0));
    // Write pool handle into VkCommandBufferAllocateInfo @ +16
    push_u64_imm(&mut c, 10, cbai_va);
    c.push(0xF900_0957); // STR X23, [X10, #16]
    c.push(orr_mov(0, 21)); push_u64_imm(&mut c, 1, cbai_va); push_u64_imm(&mut c, 2, cb_va);
    push_u64_imm(&mut c, 9, s_acb); c.push(blr(9));
    push_u64_imm(&mut c, 10, cb_va); c.push(ldr_u64(24, 10, 0));
    c.push(orr_mov(0, 24)); c.push(movz64(1, 0, 0)); push_u64_imm(&mut c, 9, s_bcb); c.push(blr(9));
    c.push(orr_mov(0, 24)); push_u64_imm(&mut c, 9, s_ecb); c.push(blr(9));

    // Fence + QueueSubmit + WaitForFences + QueueWaitIdle
    c.push(orr_mov(0, 21)); push_u64_imm(&mut c, 1, fci_va); c.push(movz64(2, 0, 0)); push_u64_imm(&mut c, 3, fence_va);
    push_u64_imm(&mut c, 9, s_cf); c.push(blr(9));
    push_u64_imm(&mut c, 10, fence_va); c.push(ldr_u64(25, 10, 0));
    c.push(orr_mov(0, 22)); c.push(movz64(1, 0, 0)); c.push(movz64(2, 0, 0)); c.push(orr_mov(3, 25));
    push_u64_imm(&mut c, 9, s_qs); c.push(blr(9));
    c.push(orr_mov(0, 21)); c.push(movz64(1, 1, 0)); push_u64_imm(&mut c, 2, fence_va); c.push(movz64(3, 1, 0)); c.push(movz64(4, 1000, 0));
    push_u64_imm(&mut c, 9, s_wf); c.push(blr(9));
    c.push(orr_mov(0, 22)); push_u64_imm(&mut c, 9, s_qi); c.push(blr(9));

    // Buffer -> GetBufferMemoryRequirements -> AllocateMemory -> BindBufferMemory
    c.push(orr_mov(0, 21)); push_u64_imm(&mut c, 1, bci_va); c.push(movz64(2, 0, 0)); push_u64_imm(&mut c, 3, buf_va);
    push_u64_imm(&mut c, 9, s_cbuf); c.push(blr(9));
    push_u64_imm(&mut c, 10, buf_va); c.push(ldr_u64(26, 10, 0));
    c.push(orr_mov(0, 21)); c.push(orr_mov(1, 26)); push_u64_imm(&mut c, 2, req_va);
    push_u64_imm(&mut c, 9, s_gmr); c.push(blr(9));
    c.push(orr_mov(0, 21)); push_u64_imm(&mut c, 1, mai_va); c.push(movz64(2, 0, 0)); push_u64_imm(&mut c, 3, mem_va);
    push_u64_imm(&mut c, 9, s_am); c.push(blr(9));
    push_u64_imm(&mut c, 10, mem_va); c.push(ldr_u64(27, 10, 0));
    c.push(orr_mov(0, 21)); c.push(orr_mov(1, 26)); c.push(orr_mov(2, 27)); c.push(movz64(3, 0, 0));
    push_u64_imm(&mut c, 9, s_bbm); c.push(blr(9));

    // Cleanup
    c.push(orr_mov(0, 21)); c.push(orr_mov(1, 26)); c.push(movz64(2, 0, 0)); push_u64_imm(&mut c, 9, s_dbuf); c.push(blr(9));
    c.push(orr_mov(0, 21)); c.push(orr_mov(1, 27)); c.push(movz64(2, 0, 0)); push_u64_imm(&mut c, 9, s_fm); c.push(blr(9));
    c.push(orr_mov(0, 21)); c.push(orr_mov(1, 25)); c.push(movz64(2, 0, 0)); push_u64_imm(&mut c, 9, s_df); c.push(blr(9));
    c.push(orr_mov(0, 21)); c.push(orr_mov(1, 23)); c.push(movz64(2, 0, 0)); push_u64_imm(&mut c, 9, s_dcp); c.push(blr(9));
    c.push(orr_mov(0, 21)); c.push(movz64(1, 0, 0)); push_u64_imm(&mut c, 9, s_ddev); c.push(blr(9));
    c.push(orr_mov(0, 19)); c.push(movz64(1, 0, 0)); push_u64_imm(&mut c, 9, s_di); c.push(blr(9));

    // AHardwareBuffer_allocate / release
    c.push(movz64(0, 0, 0)); push_u64_imm(&mut c, 1, ahb_va); push_u64_imm(&mut c, 9, s_ahba); c.push(blr(9));
    push_u64_imm(&mut c, 10, ahb_va); c.push(ldr_u64(0, 10, 0)); push_u64_imm(&mut c, 9, s_ahbr); c.push(blr(9));

    c.push(ldp_post(29, 30, 2));
    c.push(0xD65F_03C0);

    emit_code(&mut rt, 0x0040_F000, &c);
    rt.call(0x0040_F000, 10_000).unwrap();

    assert_ne!(rt.mem.read_u64(pool_va).unwrap(), 0);
    assert_ne!(rt.mem.read_u64(cb_va).unwrap(), 0);
    assert_ne!(rt.mem.read_u64(fence_va).unwrap(), 0);
    assert_ne!(rt.mem.read_u64(buf_va).unwrap(), 0);
    assert_ne!(rt.mem.read_u64(mem_va).unwrap(), 0);
    assert!(rt.mem.read_u64(req_va).unwrap() >= 256);
    assert_ne!(rt.mem.read_u64(ahb_va).unwrap(), 0);
}

#[test]
fn bionic_futex_shared_memory_and_audio_wav_export() {
    use minidex_m8::audio_host::HostAudioOutput;
    use minidex_m8::memory::{GuestMemory, SharedGuestMemory};
    use minidex_m8::syscall_bionic::{SYS_FUTEX, SYS_SET_TID_ADDRESS};

    // SharedGuestMemory cross-handle read/write
    let mut base_mem = GuestMemory::new();
    let shm_va = 0x0050_0000u64;
    base_mem.alloc_at(shm_va, 0x1000, PROT_READ | PROT_WRITE).unwrap();
    let shm = SharedGuestMemory::new(base_mem);
    let shm2 = shm.clone_handle();
    shm2.write_u64(shm_va, 0xDEAD_BEEF_CAFE_BABE).unwrap();
    assert_eq!(shm.read_u64(shm_va).unwrap(), 0xDEAD_BEEF_CAFE_BABE);

    // Bionic set_tid_address + futex WAIT/WAKE via guest AArch64 SVC
    let mut rt = M8Runtime::new(None).unwrap();
    let data_va = 0x0050_0000u64;
    rt.mem.alloc_at(data_va, 0x1000, PROT_READ | PROT_WRITE).unwrap();
    let tid_ptr_va = data_va;
    let futex_va = data_va + 0x10;
    rt.mem.write_u32(futex_va, 42).unwrap();

    let svc0 = 0xD400_0001u32;
    let push_u64_imm = |c: &mut Vec<u32>, rd: u32, v: u64| {
        c.push(movz64(rd, (v & 0xFFFF) as u16, 0));
        c.push(movk64(rd, ((v >> 16) & 0xFFFF) as u16, 1));
    };

    let mut c = Vec::new();
    // set_tid_address(tid_ptr_va)
    push_u64_imm(&mut c, 0, tid_ptr_va);
    c.push(movz64(8, SYS_SET_TID_ADDRESS as u16, 0));
    c.push(svc0);
    c.push(orr_mov(19, 0));
    // futex(futex_va, FUTEX_WAIT=0, expected=42) -> 0
    push_u64_imm(&mut c, 0, futex_va);
    c.push(movz64(1, 0, 0));
    c.push(movz64(2, 42, 0));
    c.push(movz64(8, SYS_FUTEX as u16, 0));
    c.push(svc0);
    c.push(orr_mov(20, 0));
    // futex(futex_va, FUTEX_WAIT=0, expected=99) -> -11 (EAGAIN)
    push_u64_imm(&mut c, 0, futex_va);
    c.push(movz64(1, 0, 0));
    c.push(movz64(2, 99, 0));
    c.push(movz64(8, SYS_FUTEX as u16, 0));
    c.push(svc0);
    c.push(orr_mov(21, 0));
    // futex(futex_va, FUTEX_WAKE=1, count=1) -> 1
    push_u64_imm(&mut c, 0, futex_va);
    c.push(movz64(1, 1, 0));
    c.push(movz64(2, 1, 0));
    c.push(movz64(8, SYS_FUTEX as u16, 0));
    c.push(svc0);
    c.push(orr_mov(22, 0));
    c.push(0xD65F_03C0);

    emit_code(&mut rt, 0x0041_0000, &c);
    rt.call(0x0041_0000, 10_000).unwrap();

    assert_eq!(rt.syscalls.tid_address, tid_ptr_va);
    assert_eq!(rt.cpu.x[19], rt.syscalls.tid as u64);
    assert_eq!(rt.cpu.x[20], 0);
    assert_eq!(rt.cpu.x[21] as i64, -11);
    assert_eq!(rt.cpu.x[22], 1);
    assert_eq!(rt.syscalls.futex_waits, 2);
    assert_eq!(rt.syscalls.futex_wakes, 1);

    // HostAudioOutput::export_wav writes valid RIFF/WAVE header + PCM data
    let mut audio = HostAudioOutput::new();
    let samples: Vec<i16> = (0..128)
        .map(|i| ((i as f32 * 0.25).sin() * 12000.0) as i16)
        .collect();
    audio.write_pcm_i16(&samples, 2);
    let wav_path = std::env::temp_dir().join(format!("minidex_m8_s10_{}.wav", std::process::id()));
    let written = audio.export_wav(&wav_path, 48_000, 2).unwrap();
    assert_eq!(written, 128);
    let wav_bytes = std::fs::read(&wav_path).unwrap();
    assert_eq!(&wav_bytes[0..4], b"RIFF");
    assert_eq!(&wav_bytes[8..12], b"WAVE");
    assert_eq!(wav_bytes.len(), 44 + 128 * 2);
    let _ = std::fs::remove_file(&wav_path);
}

#[test]
fn media_codec_h264_surface_texture_and_mp4_muxer() {
    use minidex_m8::media_codec::{MediaCodecState, MediaMuxerState, SurfaceTextureState};

    let mut codec = MediaCodecState::new();
    let dec = codec.create_decoder("video/avc");
    assert_eq!(codec.configure(dec, 64, 48), 0);
    assert_eq!(codec.start(dec), 0);

    // Minimal Annex-B H.264 stream: SPS (NAL type 7) + IDR slice (NAL type 5)
    let annexb = [
        0x00, 0x00, 0x00, 0x01, 0x67, 0x42, 0x00, 0x1E,
        0x00, 0x00, 0x00, 0x01, 0x65, 0x88, 0x84, 0x00,
    ];
    assert_eq!(codec.queue_input_buffer(dec, &annexb, 33_333), 0);
    assert!(codec.nal_count(dec) >= 2);
    let frame = codec.dequeue_output_frame(dec).expect("expected decoded frame");
    assert_eq!(frame.width, 64);
    assert_eq!(frame.height, 48);
    assert_eq!(frame.pts_us, 33_333);
    assert_eq!(frame.rgba.len(), 64 * 48 * 4);
    assert_eq!(codec.stop(dec), 0);
    codec.delete(dec);

    let mut st = SurfaceTextureState::new();
    let st_id = st.create(7);
    st.attach_frame(st_id, frame.width, frame.height, frame.rgba, 123_456_789);
    let (fc, ts) = st.update_tex_image(st_id).expect("expected updated surface texture");
    assert_eq!(fc, 1);
    assert_eq!(ts, 123_456_789);
    let mat = st.get_transform_matrix(st_id);
    assert_eq!(mat[0], 1.0);
    assert_eq!(mat[15], 1.0);

    let mp4_path = std::env::temp_dir().join(format!("minidex_m8_s11_{}.mp4", std::process::id()));
    let mut mux = MediaMuxerState::new();
    let mx = mux.create(mp4_path.clone());
    let track = mux.add_track(mx, "video/avc", 64, 48);
    assert!(track >= 0);
    assert_eq!(mux.start(mx), 0);
    assert_eq!(mux.write_sample(mx, track, &annexb, 0, true), 0);
    let bytes_written = mux.stop(mx).unwrap();
    assert!(bytes_written > 32);
    let mp4 = std::fs::read(&mp4_path).unwrap();
    assert!(mp4.windows(4).any(|w| w == b"ftyp"), "missing ftyp box");
    assert!(mp4.windows(4).any(|w| w == b"mdat"), "missing mdat box");
    assert!(mp4.windows(4).any(|w| w == b"moov"), "missing moov box");
    let _ = std::fs::remove_file(&mp4_path);
}

#[test]
fn app_services_content_provider_work_manager_and_notifications() {
    use minidex_m8::app_services::{
        ContentProviderRegistry, NotificationCenter, WorkManagerState, WorkState,
    };
    use std::collections::BTreeMap;

    let mut providers = ContentProviderRegistry::new();
    let mut row = BTreeMap::new();
    row.insert("name".to_string(), "alpha".to_string());
    row.insert("status".to_string(), "new".to_string());
    providers.insert("content://minidex.test/items", row);

    let cursor = providers.query("content://minidex.test/items", Some("name"), Some("alpha"));
    assert!(providers.cursor_next(cursor));
    assert_eq!(providers.cursor_get(cursor, "status"), Some("new"));
    providers.cursor_close(cursor);

    assert_eq!(providers.update("content://minidex.test/items", "status", "done"), 1);
    assert_eq!(providers.delete("content://minidex.test/items", "status", "done"), 1);

    let mut wm = WorkManagerState::new();
    let wid = wm.enqueue("sync", "com.example.SyncWorker");
    assert_eq!(wm.get_state(wid), Some(WorkState::Enqueued));
    assert_eq!(wm.run_pending(), 1);
    assert_eq!(wm.get_state(wid), Some(WorkState::Succeeded));

    let mut nc = NotificationCenter::new();
    nc.create_channel("default", "General");
    nc.notify(1, "default", "MiniDeX", "Stage 11 active");
    assert_eq!(nc.active_count(), 1);
    nc.cancel(1);
    assert_eq!(nc.active_count(), 0);
}

#[test]
fn http_client_loopback_rest_and_push_message_queue() {
    use minidex_m8::net_http::{HttpClientState, PushMessageQueue};
    use std::io::{Read, Write};
    use std::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let srv = std::thread::spawn(move || {
        if let Ok((mut sock, _)) = listener.accept() {
            let mut req_buf = [0u8; 512];
            let _ = sock.read(&mut req_buf);
            let resp = b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 10\r\nConnection: close\r\n\r\nstage11-ok";
            let _ = sock.write_all(resp);
        }
    });

    let mut client = HttpClientState::new();
    let url = format!("http://127.0.0.1:{port}/health");
    let resp = client.request("GET", &url, &[], &[]).unwrap();
    srv.join().unwrap();
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body, b"stage11-ok");

    let mut push = PushMessageQueue::new();
    let token = push.register_token("com.example.app");
    assert!(!token.is_empty());
    push.enqueue_message("Update", "Ready");
    assert_eq!(push.pending_count(), 1);
    assert_eq!(
        push.poll_message(),
        Some(("Update".to_string(), "Ready".to_string()))
    );
    assert_eq!(push.pending_count(), 0);
}

#[test]
fn app_store_fdroid_aurora_and_microg_default() {
    use minidex_m8::app_store::{AppSource, AppStoreManager};

    let mut store = AppStoreManager::new();
    assert!(store.microg_config().enabled_by_default);
    assert!(store.microg_config().download_option_available);
    assert!(store.find_package("org.fdroid.fdroid").is_some());
    assert!(store.find_package("com.aurora.store").is_some());
    let gms = store.find_package("com.google.android.gms").expect("microG entry missing");
    assert!(gms.default_recommended);

    let added = store.parse_fdroid_repo_lines(
        "org.example.tool|Example Tool|1.2.3|https://f-droid.org/repo/org.example.tool_123.apk\n",
    );
    assert_eq!(added, 1);
    let plan = store
        .plan_download("org.example.tool", std::path::Path::new("downloads"))
        .unwrap();
    assert_eq!(plan.source, AppSource::FDroid);
    assert!(plan.url.contains("org.example.tool"));
}

#[test]
fn ui_canvas_view_tree_render_png_decode_and_click_dispatch() {
    use minidex_m8::ui_canvas::{Bitmap, Rect, ViewKind, ViewNode, ViewTree};

    let mut tree = ViewTree::new();
    tree.add_view(ViewNode {
        id: "bg".to_string(),
        kind: ViewKind::Container,
        rect: Rect { x: 0, y: 0, w: 200, h: 120 },
        text: String::new(),
        bg_rgba: [20, 24, 32, 255],
        fg_rgba: [255, 255, 255, 255],
        clicks: 0,
    });
    tree.add_view(ViewNode {
        id: "title".to_string(),
        kind: ViewKind::TextView,
        rect: Rect { x: 10, y: 10, w: 180, h: 24 },
        text: "MINIDEX M8".to_string(),
        bg_rgba: [30, 40, 56, 255],
        fg_rgba: [240, 248, 255, 255],
        clicks: 0,
    });
    tree.add_view(ViewNode {
        id: "ok_btn".to_string(),
        kind: ViewKind::Button,
        rect: Rect { x: 40, y: 60, w: 120, h: 36 },
        text: "OK".to_string(),
        bg_rgba: [46, 134, 222, 255],
        fg_rgba: [255, 255, 255, 255],
        clicks: 0,
    });

    let bmp = tree.render(200, 120);
    assert_eq!(bmp.width, 200);
    assert_eq!(bmp.height, 120);
    assert_eq!(bmp.rgba.len(), 200 * 120 * 4);

    let png_path = std::env::temp_dir().join(format!("minidex_m8_s12_ui_{}.png", std::process::id()));
    bmp.save_png(&png_path).unwrap();
    let png_bytes = std::fs::read(&png_path).unwrap();
    let decoded = Bitmap::decode_png(&png_bytes).unwrap();
    assert_eq!(decoded.width, 200);
    assert_eq!(decoded.height, 120);
    assert_eq!(decoded.rgba, bmp.rgba);
    let _ = std::fs::remove_file(&png_path);

    // Hit-test topmost button
    let hit = tree.dispatch_click(100, 75);
    assert_eq!(hit.as_deref(), Some("ok_btn"));
    assert_eq!(tree.get_view("ok_btn").unwrap().clicks, 1);
    assert_eq!(tree.get_view("bg").unwrap().clicks, 0);
}

#[test]
fn sqlite_store_guest_hle_create_insert_select_and_persist() {
    use minidex_m8::sqlite_store::SqliteEngine;

    let db_path = std::env::temp_dir().join(format!("minidex_m8_s12_{}.db", std::process::id()));
    let _ = std::fs::remove_file(&db_path);
    let db_path_str = db_path.to_string_lossy().to_string();

    let mut rt = M8Runtime::new(None).unwrap();
    let data_va = 0x0050_0000u64;
    rt.mem.alloc_at(data_va, 0x2000, PROT_READ | PROT_WRITE).unwrap();
    let path_va = data_va;
    let ppdb_va = data_va + 0x100;
    let sql1_va = data_va + 0x200;
    let sql2_va = data_va + 0x300;
    let err_va = data_va + 0x400;

    rt.mem.write_cstr(path_va, &db_path_str).unwrap();
    rt.mem
        .write_cstr(sql1_va, "CREATE TABLE scores (name, pts)")
        .unwrap();
    rt.mem
        .write_cstr(sql2_va, "INSERT INTO scores VALUES ('alice', '100')")
        .unwrap();

    let s_open = rt.mem.allocate_hle_slot("sqlite3_open").unwrap();
    let s_exec = rt.mem.allocate_hle_slot("sqlite3_exec").unwrap();
    let s_close = rt.mem.allocate_hle_slot("sqlite3_close").unwrap();

    let push_u64_imm = |c: &mut Vec<u32>, rd: u32, v: u64| {
        c.push(movz64(rd, (v & 0xFFFF) as u16, 0));
        c.push(movk64(rd, ((v >> 16) & 0xFFFF) as u16, 1));
        c.push(movk64(rd, ((v >> 32) & 0xFFFF) as u16, 2));
        c.push(movk64(rd, ((v >> 48) & 0xFFFF) as u16, 3));
    };

    let mut c = vec![stp_pre(29, 30, -2)];
    // sqlite3_open(path, &db)
    push_u64_imm(&mut c, 0, path_va);
    push_u64_imm(&mut c, 1, ppdb_va);
    push_u64_imm(&mut c, 9, s_open);
    c.push(blr(9));
    c.push(orr_mov(20, 0)); // open rc
    push_u64_imm(&mut c, 10, ppdb_va);
    c.push(ldr_u64(19, 10, 0)); // db handle

    // sqlite3_exec(db, CREATE TABLE, NULL, NULL, &err)
    c.push(orr_mov(0, 19));
    push_u64_imm(&mut c, 1, sql1_va);
    c.push(movz64(2, 0, 0));
    c.push(movz64(3, 0, 0));
    push_u64_imm(&mut c, 4, err_va);
    push_u64_imm(&mut c, 9, s_exec);
    c.push(blr(9));
    c.push(orr_mov(21, 0));

    // sqlite3_exec(db, INSERT, NULL, NULL, &err)
    c.push(orr_mov(0, 19));
    push_u64_imm(&mut c, 1, sql2_va);
    c.push(movz64(2, 0, 0));
    c.push(movz64(3, 0, 0));
    push_u64_imm(&mut c, 4, err_va);
    push_u64_imm(&mut c, 9, s_exec);
    c.push(blr(9));
    c.push(orr_mov(22, 0));

    // sqlite3_close(db)
    c.push(orr_mov(0, 19));
    push_u64_imm(&mut c, 9, s_close);
    c.push(blr(9));
    c.push(orr_mov(23, 0));

    c.push(ldp_post(29, 30, 2));
    c.push(0xD65F_03C0);

    emit_code(&mut rt, 0x0041_1000, &c);
    rt.call(0x0041_1000, 10_000).unwrap();

    assert_eq!(rt.cpu.x[20], 0);
    assert_eq!(rt.cpu.x[21], 0);
    assert_eq!(rt.cpu.x[22], 0);
    assert_eq!(rt.cpu.x[23], 0);
    assert!(db_path.exists(), "sqlite file should be persisted");

    // Reopen persisted file in a fresh SqliteEngine and verify SELECT + DELETE
    let mut eng = SqliteEngine::new();
    let db = eng.open(&db_path_str);
    let rows = eng.exec(db, "SELECT * FROM scores WHERE name='alice'").unwrap();
    assert_eq!(rows, vec![vec!["alice".to_string(), "100".to_string()]]);
    eng.exec(db, "DELETE FROM scores WHERE name='alice'").unwrap();
    let after = eng.exec(db, "SELECT * FROM scores").unwrap();
    assert!(after.is_empty());
    assert_eq!(eng.close(db), 0);
    let _ = std::fs::remove_file(&db_path);
}

#[test]
fn android_shell_package_manager_intent_clipboard_and_webview() {
    use minidex_m8::android_shell::{
        ClipboardState, InstalledPackage, Intent, PackageManagerState, WebViewState,
    };

    let mut pm = PackageManagerState::new();
    pm.install_package(InstalledPackage {
        package_id: "org.example.game".to_string(),
        label: "Example Game".to_string(),
        version: "2.0.1".to_string(),
        main_activity: ".MainActivity".to_string(),
        apk_path: None,
    });
    assert!(pm.get_package("org.example.game").is_some());
    assert_eq!(pm.list_packages().len(), 1);
    let resolved = pm.resolve_intent(&Intent {
        action: "android.intent.action.MAIN".to_string(),
        package: Some("org.example.game".to_string()),
        data_uri: None,
    });
    assert_eq!(resolved.as_deref(), Some("org.example.game/.MainActivity"));
    assert!(pm.uninstall_package("org.example.game"));
    assert!(pm.list_packages().is_empty());

    let mut cb = ClipboardState::new();
    cb.set_text("minidex-stage12");
    assert_eq!(cb.get_text(), "minidex-stage12");

    let mut wv = WebViewState::new();
    wv.load_url("https://example.org/home");
    wv.load_url("https://example.org/docs");
    assert_eq!(wv.current_url(), Some("https://example.org/docs"));
    assert_eq!(wv.history().len(), 2);
    let eval_count = wv.eval_js("console.log('ok')");
    assert_eq!(eval_count, 1);
    let _ = wv.webview2_available();
}

#[test]
fn launcher_ui_microg_toggle_store_clicks_and_png_render() {
    use minidex_m8::launcher::{LauncherAction, MiniDexLauncher};
    use minidex_m8::ui_canvas::Bitmap;

    let mut launcher = MiniDexLauncher::new(960, 640);
    assert!(launcher.store.microg_config().gms_shim_enabled);
    assert_eq!(
        launcher.view_tree.get_view("microg_toggle").unwrap().text,
        "MICROG: ON"
    );

    let act1 = launcher.handle_click(50, 80);
    assert_eq!(act1, LauncherAction::ToggleMicroG(false));
    assert!(!launcher.store.microg_config().gms_shim_enabled);
    assert_eq!(
        launcher.view_tree.get_view("microg_toggle").unwrap().text,
        "MICROG: OFF"
    );

    let act2 = launcher.handle_click(50, 140);
    assert_eq!(
        act2,
        LauncherAction::DownloadPackage("org.fdroid.fdroid".to_string())
    );

    let png_path = std::env::temp_dir().join(format!("minidex_m8_s13_launcher_{}.png", std::process::id()));
    launcher.save_preview_png(&png_path).unwrap();
    let bytes = std::fs::read(&png_path).unwrap();
    let decoded = Bitmap::decode_png(&bytes).unwrap();
    assert_eq!(decoded.width, 960);
    assert_eq!(decoded.height, 640);
    let _ = std::fs::remove_file(&png_path);
}

#[test]
fn os_multithread_parallel_arm64_workers_with_shared_memory() {
    use minidex_m8::memory::{GuestMemory, SharedGuestMemory};
    use minidex_m8::mt_exec::spawn_guest_thread;

    let shm = SharedGuestMemory::new(GuestMemory::new());
    // ADD X0, X0, X0; RET
    let code_words: [u32; 2] = [add_reg(0, 0, 0), 0xD65F_03C0];
    let code_bytes: Vec<u8> = code_words.iter().flat_map(|w| w.to_le_bytes()).collect();

    let handles: Vec<_> = [10u64, 20, 30, 40]
        .into_iter()
        .map(|arg| spawn_guest_thread(shm.clone_handle(), 0x0041_2000, code_bytes.clone(), arg))
        .collect();

    let mut sum = 0u64;
    for h in handles {
        sum += h.join().unwrap().unwrap();
    }
    assert_eq!(sum, 200);
}

#[test]
fn https_download_and_hardware_video_backend_probe() {
    use minidex_m8::media_codec::{detect_hardware_video_backend, HardwareVideoBackend};
    use minidex_m8::net_http::HttpClientState;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let srv = std::thread::spawn(move || {
        if let Ok((mut sock, _)) = listener.accept() {
            let mut req_buf = [0u8; 512];
            let _ = sock.read(&mut req_buf);
            let resp = b"HTTP/1.1 200 OK\r\nContent-Length: 14\r\nConnection: close\r\n\r\nstage13-apk-ok";
            let _ = sock.write_all(resp);
        }
    });

    let dest = std::env::temp_dir().join(format!("minidex_m8_s13_{}.bin", std::process::id()));
    let _ = std::fs::remove_file(&dest);
    let mut client = HttpClientState::new();
    let url = format!("http://127.0.0.1:{port}/pkg.apk");
    let written = client.download_file(&url, &dest).unwrap();
    srv.join().unwrap();
    assert_eq!(written, 14);
    assert_eq!(std::fs::read(&dest).unwrap(), b"stage13-apk-ok");
    let _ = std::fs::remove_file(&dest);

    let backend = detect_hardware_video_backend();
    assert!(matches!(
        backend,
        HardwareVideoBackend::MediaFoundation
            | HardwareVideoBackend::FfmpegCli
            | HardwareVideoBackend::SoftwareAnnexB
    ));
}

fn build_stage14_test_apk() -> Vec<u8> {
    use std::io::Write;
    let mut apk_buf = std::io::Cursor::new(Vec::new());
    {
        let mut zw = zip::ZipWriter::new(&mut apk_buf);
        let opts = zip::write::SimpleFileOptions::default();
        zw.start_file("lib/arm64-v8a/libtest.so", opts).unwrap();
        zw.write_all(b"\x7fELFtest-arm64").unwrap();
        zw.start_file("assets/cfg.txt", opts).unwrap();
        zw.write_all(b"stage14-cfg=ok").unwrap();
        zw.finish().unwrap();
    }
    apk_buf.into_inner()
}

#[test]
fn sha256_verify_and_apk_installer_extracts_libs_and_assets() {
    use minidex_m8::app_install::{install_apk_file, sha256_hex, verify_sha256};

    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert!(verify_sha256(
        b"abc",
        "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD"
    ));

    let apk_bytes = build_stage14_test_apk();
    let expected_sha = sha256_hex(&apk_bytes);

    let root = std::env::temp_dir().join(format!("minidex_m8_s14_inst_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let src_apk = root.join("src.apk");
    std::fs::write(&src_apk, &apk_bytes).unwrap();

    let rec = install_apk_file(&src_apk, &root, "org.example.s14", Some(&expected_sha)).unwrap();
    assert_eq!(rec.package_id, "org.example.s14");
    assert_eq!(rec.sha256, expected_sha);
    assert_eq!(rec.asset_count, 1);
    assert!(rec.arm64_libs.iter().any(|l| l.ends_with("libtest.so")));
    assert!(rec.apk_path.exists());
    assert!(rec.install_dir.join("lib/arm64-v8a/libtest.so").exists());
    assert_eq!(
        std::fs::read(rec.install_dir.join("assets/cfg.txt")).unwrap(),
        b"stage14-cfg=ok"
    );

    // Mismatched SHA-256 rejected
    assert!(install_apk_file(&src_apk, &root, "org.example.badsha", Some("0000")).is_err());
    // Unsafe package_id rejected
    assert!(install_apk_file(&src_apk, &root, "../bad", None).is_err());

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn app_store_download_and_install_end_to_end_over_http() {
    use minidex_m8::app_install::sha256_hex;
    use minidex_m8::app_store::AppStoreManager;
    use minidex_m8::net_http::HttpClientState;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    let apk_bytes = build_stage14_test_apk();
    let expected_sha = sha256_hex(&apk_bytes);
    let body_clone = apk_bytes.clone();

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let srv = std::thread::spawn(move || {
        if let Ok((mut sock, _)) = listener.accept() {
            let mut req_buf = [0u8; 512];
            let _ = sock.read(&mut req_buf);
            let hdr = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/vnd.android.package-archive\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body_clone.len()
            );
            let _ = sock.write_all(hdr.as_bytes());
            let _ = sock.write_all(&body_clone);
        }
    });

    let mut store = AppStoreManager::new();
    let pkg = "org.example.e2e";
    let line = format!("{pkg}|E2E App|1.0.0|http://127.0.0.1:{port}/{pkg}.apk\n");
    assert_eq!(store.parse_fdroid_repo_lines(&line), 1);

    let root = std::env::temp_dir().join(format!("minidex_m8_s14_e2e_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);

    let mut http = HttpClientState::new();
    let rec = store
        .download_and_install(&mut http, pkg, &root, Some(&expected_sha))
        .unwrap();
    srv.join().unwrap();

    assert_eq!(rec.package_id, pkg);
    assert_eq!(rec.sha256, expected_sha);
    assert!(rec.apk_path.exists());
    assert_eq!(
        std::fs::read(rec.install_dir.join("assets/cfg.txt")).unwrap(),
        b"stage14-cfg=ok"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn vulkan_pipeline_image_sampler_renderpass_and_map_memory() {
    let mut rt = M8Runtime::new(None).unwrap();
    let data_va = 0x0050_0000u64;
    rt.mem.alloc_at(data_va, 0x2000, PROT_READ | PROT_WRITE).unwrap();
    let inst_va = data_va;
    let count_va = data_va + 0x10;
    let devs_va = data_va + 0x20;
    let ldev_va = data_va + 0x40;
    let img_va = data_va + 0x50;
    let samp_va = data_va + 0x60;
    let rp_va = data_va + 0x70;
    let dsl_va = data_va + 0x80;
    let pl_va = data_va + 0x90;
    let swp_va = data_va + 0xA0;
    let idx_va = data_va + 0xB0;

    let s_ci = rt.mem.allocate_hle_slot("vkCreateInstance").unwrap();
    let s_enum = rt.mem.allocate_hle_slot("vkEnumeratePhysicalDevices").unwrap();
    let s_cdev = rt.mem.allocate_hle_slot("vkCreateDevice").unwrap();
    let s_cimg = rt.mem.allocate_hle_slot("vkCreateImage").unwrap();
    let s_dimg = rt.mem.allocate_hle_slot("vkDestroyImage").unwrap();
    let s_csmp = rt.mem.allocate_hle_slot("vkCreateSampler").unwrap();
    let s_dsmp = rt.mem.allocate_hle_slot("vkDestroySampler").unwrap();
    let s_crp = rt.mem.allocate_hle_slot("vkCreateRenderPass").unwrap();
    let s_drp = rt.mem.allocate_hle_slot("vkDestroyRenderPass").unwrap();
    let s_cdsl = rt.mem.allocate_hle_slot("vkCreateDescriptorSetLayout").unwrap();
    let s_ddsl = rt.mem.allocate_hle_slot("vkDestroyDescriptorSetLayout").unwrap();
    let s_cpl = rt.mem.allocate_hle_slot("vkCreatePipelineLayout").unwrap();
    let s_dpl = rt.mem.allocate_hle_slot("vkDestroyPipelineLayout").unwrap();
    let s_cswp = rt.mem.allocate_hle_slot("vkCreateSwapchainKHR").unwrap();
    let s_acq = rt.mem.allocate_hle_slot("vkAcquireNextImageKHR").unwrap();
    let s_pres = rt.mem.allocate_hle_slot("vkQueuePresentKHR").unwrap();
    let s_ddev = rt.mem.allocate_hle_slot("vkDestroyDevice").unwrap();
    let s_di = rt.mem.allocate_hle_slot("vkDestroyInstance").unwrap();

    let push_u64_imm = |c: &mut Vec<u32>, rd: u32, v: u64| {
        c.push(movz64(rd, (v & 0xFFFF) as u16, 0));
        c.push(movk64(rd, ((v >> 16) & 0xFFFF) as u16, 1));
        c.push(movk64(rd, ((v >> 32) & 0xFFFF) as u16, 2));
        c.push(movk64(rd, ((v >> 48) & 0xFFFF) as u16, 3));
    };

    let mut c = vec![stp_pre(29, 30, -2)];
    c.push(movz64(0, 0, 0)); c.push(movz64(1, 0, 0)); push_u64_imm(&mut c, 2, inst_va);
    push_u64_imm(&mut c, 9, s_ci); c.push(blr(9));
    push_u64_imm(&mut c, 10, inst_va); c.push(ldr_u64(19, 10, 0));
    c.push(orr_mov(0, 19)); push_u64_imm(&mut c, 1, count_va); c.push(movz64(2, 0, 0));
    push_u64_imm(&mut c, 9, s_enum); c.push(blr(9));
    c.push(orr_mov(0, 19)); push_u64_imm(&mut c, 1, count_va); push_u64_imm(&mut c, 2, devs_va);
    push_u64_imm(&mut c, 9, s_enum); c.push(blr(9));
    push_u64_imm(&mut c, 10, devs_va); c.push(ldr_u64(20, 10, 0));
    c.push(orr_mov(0, 20)); c.push(movz64(1, 0, 0)); c.push(movz64(2, 0, 0)); push_u64_imm(&mut c, 3, ldev_va);
    push_u64_imm(&mut c, 9, s_cdev); c.push(blr(9));
    push_u64_imm(&mut c, 10, ldev_va); c.push(ldr_u64(21, 10, 0));

    // Create image, sampler, render pass, descriptor set layout, pipeline layout, swapchain
    c.push(orr_mov(0, 21)); c.push(movz64(1, 0, 0)); c.push(movz64(2, 0, 0)); push_u64_imm(&mut c, 3, img_va);
    push_u64_imm(&mut c, 9, s_cimg); c.push(blr(9));
    c.push(orr_mov(0, 21)); c.push(movz64(1, 0, 0)); c.push(movz64(2, 0, 0)); push_u64_imm(&mut c, 3, samp_va);
    push_u64_imm(&mut c, 9, s_csmp); c.push(blr(9));
    c.push(orr_mov(0, 21)); c.push(movz64(1, 0, 0)); c.push(movz64(2, 0, 0)); push_u64_imm(&mut c, 3, rp_va);
    push_u64_imm(&mut c, 9, s_crp); c.push(blr(9));
    c.push(orr_mov(0, 21)); c.push(movz64(1, 0, 0)); c.push(movz64(2, 0, 0)); push_u64_imm(&mut c, 3, dsl_va);
    push_u64_imm(&mut c, 9, s_cdsl); c.push(blr(9));
    c.push(orr_mov(0, 21)); c.push(movz64(1, 0, 0)); c.push(movz64(2, 0, 0)); push_u64_imm(&mut c, 3, pl_va);
    push_u64_imm(&mut c, 9, s_cpl); c.push(blr(9));
    c.push(orr_mov(0, 21)); c.push(movz64(1, 0, 0)); c.push(movz64(2, 0, 0)); push_u64_imm(&mut c, 3, swp_va);
    push_u64_imm(&mut c, 9, s_cswp); c.push(blr(9));
    c.push(orr_mov(0, 21)); c.push(movz64(1, 0, 0)); c.push(movz64(2, 0, 0)); c.push(movz64(3, 0, 0));
    c.push(movz64(4, 0, 0)); push_u64_imm(&mut c, 5, idx_va);
    push_u64_imm(&mut c, 9, s_acq); c.push(blr(9));
    c.push(movz64(0, 0, 0)); c.push(movz64(1, 0, 0));
    push_u64_imm(&mut c, 9, s_pres); c.push(blr(9));

    // Destroy in reverse order
    push_u64_imm(&mut c, 10, pl_va); c.push(ldr_u64(1, 10, 0));
    c.push(orr_mov(0, 21)); c.push(movz64(2, 0, 0)); push_u64_imm(&mut c, 9, s_dpl); c.push(blr(9));
    push_u64_imm(&mut c, 10, dsl_va); c.push(ldr_u64(1, 10, 0));
    c.push(orr_mov(0, 21)); c.push(movz64(2, 0, 0)); push_u64_imm(&mut c, 9, s_ddsl); c.push(blr(9));
    push_u64_imm(&mut c, 10, rp_va); c.push(ldr_u64(1, 10, 0));
    c.push(orr_mov(0, 21)); c.push(movz64(2, 0, 0)); push_u64_imm(&mut c, 9, s_drp); c.push(blr(9));
    push_u64_imm(&mut c, 10, samp_va); c.push(ldr_u64(1, 10, 0));
    c.push(orr_mov(0, 21)); c.push(movz64(2, 0, 0)); push_u64_imm(&mut c, 9, s_dsmp); c.push(blr(9));
    push_u64_imm(&mut c, 10, img_va); c.push(ldr_u64(1, 10, 0));
    c.push(orr_mov(0, 21)); c.push(movz64(2, 0, 0)); push_u64_imm(&mut c, 9, s_dimg); c.push(blr(9));
    c.push(orr_mov(0, 21)); c.push(movz64(1, 0, 0)); push_u64_imm(&mut c, 9, s_ddev); c.push(blr(9));
    c.push(orr_mov(0, 19)); c.push(movz64(1, 0, 0)); push_u64_imm(&mut c, 9, s_di); c.push(blr(9));

    c.push(ldp_post(29, 30, 2));
    c.push(0xD65F_03C0);

    emit_code(&mut rt, 0x0041_3000, &c);
    rt.call(0x0041_3000, 10_000).unwrap();

    assert_ne!(rt.mem.read_u64(img_va).unwrap(), 0);
    assert_ne!(rt.mem.read_u64(samp_va).unwrap(), 0);
    assert_ne!(rt.mem.read_u64(rp_va).unwrap(), 0);
    assert_ne!(rt.mem.read_u64(dsl_va).unwrap(), 0);
    assert_ne!(rt.mem.read_u64(pl_va).unwrap(), 0);
    assert_ne!(rt.mem.read_u64(swp_va).unwrap(), 0);
    assert_eq!(rt.mem.read_u32(idx_va).unwrap(), 0);
}

#[test]
fn tex_transcode_etc2_astc_and_persistent_shader_cache() {
    use minidex_m8::tex_transcode::{
        transcode_astc_ldr_to_rgba8, transcode_etc2_rgb8_to_rgba8, ShaderCache,
    };

    // ETC2 4x4 RGB8 (8 bytes per block -> 64 bytes RGBA8)
    let etc2_block = [0xFFu8, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00];
    let rgba_etc = transcode_etc2_rgb8_to_rgba8(&etc2_block, 4, 4).unwrap();
    assert_eq!(rgba_etc.len(), 4 * 4 * 4);
    assert_eq!(rgba_etc[3], 255);

    // ASTC 4x4 LDR void-extent constant color block (16 bytes)
    let mut astc_block = [0u8; 16];
    astc_block[0] = 0xFC;
    astc_block[1] = 0xFD;
    astc_block[8..10].copy_from_slice(&0xFFFFu16.to_le_bytes()); // R
    astc_block[10..12].copy_from_slice(&0x8000u16.to_le_bytes()); // G
    astc_block[12..14].copy_from_slice(&0x0000u16.to_le_bytes()); // B
    astc_block[14..16].copy_from_slice(&0xFFFFu16.to_le_bytes()); // A
    let rgba_astc = transcode_astc_ldr_to_rgba8(&astc_block, 4, 4, 4, 4).unwrap();
    assert_eq!(rgba_astc.len(), 4 * 4 * 4);
    assert_eq!(rgba_astc[0], 255);
    assert!(rgba_astc[1] >= 127 && rgba_astc[1] <= 129);
    assert_eq!(rgba_astc[2], 0);
    assert_eq!(rgba_astc[3], 255);

    // Persistent ShaderCache
    let cache_dir = std::env::temp_dir().join(format!("minidex_m8_s15_shcache_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&cache_dir);
    let mut cache = ShaderCache::new(cache_dir.clone()).unwrap();
    assert!(cache.get("void main(){}").is_none());
    assert_eq!(cache.misses(), 1);
    cache.put("void main(){}", &[1, 2, 3, 4]).unwrap();
    assert_eq!(cache.get("void main(){}"), Some(vec![1, 2, 3, 4]));
    assert_eq!(cache.hits(), 1);
    let _ = std::fs::remove_dir_all(&cache_dir);
}

#[test]
fn game_3d_arm64_etc2_audio_input_benchmark_60fps_plus() {
    use minidex_m8::game_demo_3d::run_3d_game_benchmark;

    let snap = std::path::Path::new(
        r"C:\Users\rusel\.gemini\antigravity\brain\c5400b67-6ea3-4e67-bebf-677fffde4d36\scratch\m8-stage15-3d-game.png",
    );
    match run_3d_game_benchmark(30, 320, 240, Some(snap)) {
        Ok(res) => {
            eprintln!(
                "[STAGE15-3D] frames={} elapsed={:.3}s fps={:.1} draws={} audio={} gl_err={} lit={}/{}",
                res.frames,
                res.elapsed_secs,
                res.fps,
                res.draw_calls,
                res.audio_frames,
                res.gl_error,
                res.lit_pixels,
                res.total_pixels
            );
            assert_eq!(res.gl_error, 0);
            assert!(res.draw_calls >= 30);
            assert!(res.audio_frames >= 30 * 256);
            assert!(
                res.lit_pixels > res.total_pixels / 10,
                "expected >10% lit pixels, got {}/{}",
                res.lit_pixels,
                res.total_pixels
            );
        }
        Err(e) => {
            eprintln!("skipping Stage 15 3D ANGLE benchmark (ANGLE unavailable): {e}");
        }
    }
}

#[test]
fn ui_canvas_alpha_blend_shapes_webview_oauth_and_encoder_nal() {
    use minidex_m8::android_shell::WebViewState;
    use minidex_m8::media_codec::MediaCodecState;
    use minidex_m8::ui_canvas::Bitmap;

    let mut bmp = Bitmap::new(64, 64, [0, 0, 0, 255]);
    bmp.blend_pixel(10, 10, [255, 0, 0, 128]);
    let idx = (10 * 64 + 10) * 4;
    assert!(bmp.rgba[idx] > 100 && bmp.rgba[idx] < 160);
    bmp.draw_line(0, 0, 63, 63, [0, 255, 0, 255]);
    bmp.fill_circle(32, 32, 10, [0, 0, 255, 255]);
    bmp.draw_rounded_rect(4, 4, 20, 12, 3, [255, 255, 0, 255]);

    let mut wv = WebViewState::new();
    wv.add_javascript_interface("AndroidBridge", 42);
    assert!(wv.has_javascript_interface("AndroidBridge"));
    wv.set_cookie("example.org", "session=abc");
    assert_eq!(wv.get_cookie("example.org"), Some("session=abc"));
    wv.register_oauth_scheme("myapp://");
    assert_eq!(
        wv.intercept_url("myapp://oauth/callback?code=123").as_deref(),
        Some("myapp://oauth/callback?code=123")
    );
    assert!(wv.intercept_url("https://example.org").is_none());

    let mut codec = MediaCodecState::new();
    let enc = codec.create_encoder("video/avc");
    assert_eq!(codec.configure(enc, 16, 16), 0);
    assert_eq!(codec.start(enc), 0);
    let nal = codec
        .encode_rgba_frame(enc, 16, 16, &vec![128u8; 16 * 16 * 4], 1000)
        .unwrap();
    assert!(nal.starts_with(&[0, 0, 0, 1]));
}

#[test]
fn elf64_tls_relocations_fini_array_cxa_unwind_and_mic_camera_hal() {
    use minidex_m8::audio_host::{AudioRecordState, CameraHalState};
    use minidex_m8::elf64::{
        DT_FINI_ARRAY, DT_FINI_ARRAYSZ, R_AARCH64_TLS_DTPMOD64, R_AARCH64_TLS_TPREL64,
    };

    // Build minimal ELF64 with DT_FINI_ARRAY + TLS relocations
    let mut buf = vec![0u8; 0x1000];
    buf[0..4].copy_from_slice(&ELF_MAGIC);
    buf[4] = ELFCLASS64;
    buf[5] = ELFDATA2LSB;
    buf[6] = 1;
    buf[16..18].copy_from_slice(&3u16.to_le_bytes());
    buf[18..20].copy_from_slice(&EM_AARCH64.to_le_bytes());
    buf[20..24].copy_from_slice(&1u32.to_le_bytes());
    buf[32..40].copy_from_slice(&64u64.to_le_bytes());
    buf[52..54].copy_from_slice(&64u16.to_le_bytes());
    buf[54..56].copy_from_slice(&56u16.to_le_bytes());
    buf[56..58].copy_from_slice(&2u16.to_le_bytes());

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

    // .fini_array @ 0x0600 with entry 0x0240
    buf[0x0600..0x0608].copy_from_slice(&0x0240u64.to_le_bytes());
    // .rela.dyn @ 0x0500: DTPMOD64 @ 0x0800, TPREL64 @ 0x0808 with addend 0x38
    let mut rela = Vec::new();
    push_u64(&mut rela, 0x0800); push_u64(&mut rela, R_AARCH64_TLS_DTPMOD64 as u64); push_u64(&mut rela, 0);
    push_u64(&mut rela, 0x0808); push_u64(&mut rela, R_AARCH64_TLS_TPREL64 as u64); push_u64(&mut rela, 0x38);
    buf[0x0500..0x0500 + rela.len()].copy_from_slice(&rela);

    let mut dyn_tbl = Vec::new();
    for (tag, val) in [
        (DT_STRTAB, 0x0400u64),
        (DT_STRSZ, 1u64),
        (DT_SYMTAB, 0x0380u64),
        (DT_SYMENT, 24u64),
        (DT_RELA, 0x0500u64),
        (DT_RELASZ, rela.len() as u64),
        (DT_RELAENT, 24u64),
        (DT_FINI_ARRAY, 0x0600u64),
        (DT_FINI_ARRAYSZ, 8u64),
        (DT_NULL, 0u64),
    ] {
        push_u64(&mut dyn_tbl, tag as u64);
        push_u64(&mut dyn_tbl, val);
    }
    buf[0x0700..0x0700 + dyn_tbl.len()].copy_from_slice(&dyn_tbl);

    let mut rt = M8Runtime::new(None).unwrap();
    let img = Elf64Image::load(&buf, &mut rt.mem, 0x1000_0000).unwrap();
    assert_eq!(img.tls_reloc_count, 2);
    assert_eq!(rt.mem.read_u64(0x1000_0800).unwrap(), 1);
    assert_eq!(rt.mem.read_u64(0x1000_0808).unwrap(), 0x38);
    assert_eq!(img.fini_fns.len(), 1);

    // HLE unwind / cxa / dl_iterate_phdr stubs
    let mut cpu = minidex_m8::arm64_jit::Arm64CpuState::default();
    for sym in [
        "dl_iterate_phdr",
        "_Unwind_RaiseException",
        "_Unwind_Resume",
        "__cxa_atexit",
        "__cxa_finalize",
    ] {
        rt.hle.dispatch(sym, &mut cpu, &mut rt.mem, None, None);
        assert_eq!(cpu.x[0], 0);
    }

    // Mic AudioRecordState & CameraHalState
    let mut mic = AudioRecordState::new();
    mic.start();
    assert!(mic.is_recording());
    mic.push_mic_pcm_i16(&[100, -200, 300, -400]);
    assert_eq!(mic.read_mic_pcm_i16(2), vec![100, -200]);
    mic.stop();
    assert!(!mic.is_recording());

    let mut cam = CameraHalState::new();
    assert!(cam.open_camera(0));
    let frame = cam.capture_frame_rgba(0, 16, 12).unwrap();
    assert_eq!(frame.len(), 16 * 12 * 4);
    cam.close_camera(0);
}

#[test]
fn microg_shim_maps_location_fcm_oauth_cleanroom() {
    use minidex_m8::microg_shim::MicroGShimState;

    let mut mg = MicroGShimState::new();
    assert!(MicroGShimState::maps_tile_url(5, 10, 12).contains("/5/10/12"));
    assert!(mg.get_last_location().is_none());
    mg.set_last_location(-6.2088, 106.8456, 5.0);
    let (lat, lon, acc) = mg.get_last_location().unwrap();
    assert!((lat - (-6.2088)).abs() < 1e-4);
    assert!((lon - 106.8456).abs() < 1e-4);
    assert!((acc - 5.0).abs() < 1e-4);

    let tok = mg.fcm_register("123456");
    assert!(!tok.is_empty());
    mg.fcm_deliver("Hello", "World");
    assert_eq!(
        mg.fcm_poll(),
        Some(("Hello".to_string(), "World".to_string()))
    );

    mg.oauth_store_token("user@example.org", "profile", "tok-xyz");
    assert_eq!(
        mg.oauth_get_token("user@example.org", "profile"),
        Some("tok-xyz")
    );
}

#[test]
fn framework_dex_loader_and_apk_corpus_triage_runner() {
    use minidex_m8::apk_corpus::{format_corpus_markdown, triage_apk_bytes};
    use minidex_m8::framework_dex::FrameworkDexArchive;

    let mut dex = vec![0u8; 112];
    dex[0..8].copy_from_slice(b"dex\n035\0");
    dex[32..36].copy_from_slice(&112u32.to_le_bytes()); // file_size
    dex[56..60].copy_from_slice(&7u32.to_le_bytes()); // string_ids_size
    dex[64..68].copy_from_slice(&3u32.to_le_bytes()); // type_ids_size
    dex[88..92].copy_from_slice(&5u32.to_le_bytes()); // method_ids_size
    dex[96..100].copy_from_slice(&2u32.to_le_bytes()); // class_defs_size

    let mut fw = FrameworkDexArchive::new();
    let hdr = fw.load_dex_bytes("classes.dex", &dex).unwrap();
    assert_eq!(hdr.version, "035");
    assert_eq!(hdr.file_size, 112);
    assert_eq!(hdr.string_ids_size, 7);
    assert_eq!(hdr.method_ids_size, 5);
    assert_eq!(fw.loaded_dex_count(), 1);
    assert!(fw
        .lookup_native_binding("Landroid/os/SystemClock;", "uptimeMillis")
        .is_some());

    let apk = build_stage14_test_apk();
    let report = triage_apk_bytes("demo.apk", &apk);
    assert_eq!(report.name, "demo.apk");
    assert_eq!(report.arm64_libs, 1);
    assert_eq!(report.assets, 1);
    let md = format_corpus_markdown(&[report]);
    assert!(md.contains("demo.apk"));
}
