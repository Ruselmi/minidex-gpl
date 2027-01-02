// SPDX-License-Identifier: GPL-3.0-or-later
#![cfg(feature = "m8-native")]
//! Stage 4 end-to-end integration tests: real DEX bytecode executed by
//! `minidex-runtime::vm::Vm` invokes ARM64 ELF64 `.so` native methods through
//! `minidex-m8` (Cranelift JIT + guest JavaVM/JNIEnv + ANGLE GLES 3.0).

use minidex_runtime::android::STUB_DEX;
use minidex_runtime::apk::Apk;
use minidex_runtime::dex::Dex;
use minidex_runtime::vm::Vm;
use std::io::Write;
use std::path::PathBuf;

const DT_NULL: u64 = 0;
const DT_STRTAB: u64 = 5;
const DT_SYMTAB: u64 = 6;
const DT_STRSZ: u64 = 10;
const DT_SYMENT: u64 = 11;
const DT_JMPREL: u64 = 23;
const DT_PLTRELSZ: u64 = 2;
const R_AARCH64_JUMP_SLOT: u64 = 1026;

fn movz64(rd: u32, imm16: u16, hw: u32) -> u32 {
    0xD280_0000 | (hw << 21) | ((imm16 as u32) << 5) | rd
}
fn movk64(rd: u32, imm16: u16, hw: u32) -> u32 {
    0xF280_0000 | (hw << 21) | ((imm16 as u32) << 5) | rd
}
fn add_reg(rd: u32, rn: u32, rm: u32) -> u32 {
    0x8B00_0000 | (rm << 16) | (rn << 5) | rd
}
fn sub_reg(rd: u32, rn: u32, rm: u32) -> u32 {
    0xCB00_0000 | (rm << 16) | (rn << 5) | rd
}
fn orr_mov(rd: u32, rm: u32) -> u32 {
    0xAA00_03E0 | (rm << 16) | rd
}
fn ldr_u64(rt: u32, rn: u32, off_bytes: u32) -> u32 {
    0xF940_0000 | ((off_bytes / 8) << 10) | (rn << 5) | rt
}
fn stp_pre(rt1: u32, rt2: u32, imm7: i32) -> u32 {
    0xA980_0000 | (((imm7 as u32) & 0x7F) << 15) | (rt2 << 10) | (31 << 5) | rt1
}
fn ldp_post(rt1: u32, rt2: u32, imm7: i32) -> u32 {
    0xA8C0_0000 | (((imm7 as u32) & 0x7F) << 15) | (rt2 << 10) | (31 << 5) | rt1
}
fn blr(rn: u32) -> u32 {
    0xD63F_0000 | (rn << 5)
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

/// Build an AArch64 ELF64 `libm6jni.so` matching `com.example.m6.JniProbe`!
/// - `JNI_OnLoad`: registers `add(II)I`
/// - `Java_com_example_m6_JniProbe_registerNatives`: registers `sub(II)I`
/// - `Java_com_example_m6_JniProbe_greet`: returns `NewStringUTF("hi-m8")`
fn build_libm6jni_so() -> Vec<u8> {
    let base_va = 0x1000_0000u64;
    let mut buf = vec![0u8; 0x1000];
    buf[0..4].copy_from_slice(b"\x7fELF");
    buf[4] = 2; // ELFCLASS64
    buf[5] = 1; // ELFDATA2LSB
    buf[6] = 1;
    buf[16..18].copy_from_slice(&3u16.to_le_bytes()); // ET_DYN
    buf[18..20].copy_from_slice(&183u16.to_le_bytes()); // EM_AARCH64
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
    write_ph(&mut buf, 0x40, 1, 7, 0, 0, 0x1000);
    write_ph(&mut buf, 0x78, 2, 6, 0x0700, 0x0700, 0x0100);

    // .dynstr at 0x0500
    let mut dynstr = vec![0u8];
    let mut add_str = |s: &str| -> u32 {
        let off = dynstr.len() as u32;
        dynstr.extend_from_slice(s.as_bytes());
        dynstr.push(0);
        off
    };
    let s_onload = add_str("JNI_OnLoad");
    let s_reg = add_str("Java_com_example_m6_JniProbe_registerNatives");
    let s_greet_exp = add_str("Java_com_example_m6_JniProbe_greet");
    let s_clear = add_str("glClear");
    let s_draw = add_str("glDrawArrays");
    let s_swap = add_str("eglSwapBuffers");
    buf[0x0500..0x0500 + dynstr.len()].copy_from_slice(&dynstr);

    // .dynsym at 0x0400 (strtab > symtab!)
    let mut dynsym = Vec::new();
    dynsym.extend_from_slice(&[0u8; 24]);
    let mut push_sym = |name: u32, shndx: u16, val: u64| {
        push_u32(&mut dynsym, name);
        dynsym.push(0x12);
        dynsym.push(0);
        push_u16(&mut dynsym, shndx);
        push_u64(&mut dynsym, val);
        push_u64(&mut dynsym, 0);
    };
    push_sym(s_onload, 1, 0x0200);
    push_sym(s_reg, 1, 0x0280);
    push_sym(s_greet_exp, 1, 0x0320);
    push_sym(s_clear, 0, 0);
    push_sym(s_draw, 0, 0);
    push_sym(s_swap, 0, 0);
    buf[0x0400..0x0400 + dynsym.len()].copy_from_slice(&dynsym);

    // .rela.plt at 0x0600 -> GOT at 0x0880
    let mut rela = Vec::new();
    for (i, sym_idx) in [4u64, 5, 6].iter().enumerate() {
        push_u64(&mut rela, 0x0880 + (i as u64) * 8);
        push_u64(&mut rela, (sym_idx << 32) | R_AARCH64_JUMP_SLOT);
        push_u64(&mut rela, 0);
    }
    buf[0x0600..0x0600 + rela.len()].copy_from_slice(&rela);

    // .dynamic at 0x0700
    let mut dyn_tbl = Vec::new();
    for (tag, val) in [
        (DT_STRTAB, 0x0500u64),
        (DT_STRSZ, dynstr.len() as u64),
        (DT_SYMTAB, 0x0400u64),
        (DT_SYMENT, 24u64),
        (DT_JMPREL, 0x0600u64),
        (DT_PLTRELSZ, rela.len() as u64),
        (DT_NULL, 0u64),
    ] {
        push_u64(&mut dyn_tbl, tag);
        push_u64(&mut dyn_tbl, val);
    }
    buf[0x0700..0x0700 + dyn_tbl.len()].copy_from_slice(&dyn_tbl);

    // Strings at 0x0900
    let s_cls = 0x0900u64;
    let s_add = 0x0920u64;
    let s_sub = 0x0928u64;
    let s_sig = 0x0930u64;
    let s_hi = 0x0940u64;
    buf[0x0900..0x0900 + 24].copy_from_slice(b"com/example/m6/JniProbe\0");
    buf[0x0920..0x0920 + 4].copy_from_slice(b"add\0");
    buf[0x0928..0x0928 + 4].copy_from_slice(b"sub\0");
    buf[0x0930..0x0930 + 6].copy_from_slice(b"(II)I\0");
    buf[0x0940..0x0940 + 6].copy_from_slice(b"hi-m8\0");

    // JNINativeMethod[1] for add @ 0x0800
    let mut m_add = Vec::new();
    push_u64(&mut m_add, base_va + s_add);
    push_u64(&mut m_add, base_va + s_sig);
    push_u64(&mut m_add, base_va + 0x0300);
    buf[0x0800..0x0800 + m_add.len()].copy_from_slice(&m_add);

    // JNINativeMethod[1] for sub @ 0x0820
    let mut m_sub = Vec::new();
    push_u64(&mut m_sub, base_va + s_sub);
    push_u64(&mut m_sub, base_va + s_sig);
    push_u64(&mut m_sub, base_va + 0x0310);
    buf[0x0820..0x0820 + m_sub.len()].copy_from_slice(&m_sub);

    let push_addr = |c: &mut Vec<u32>, rd: u32, v: u64| {
        c.push(movz64(rd, (v & 0xFFFF) as u16, 0));
        c.push(movk64(rd, ((v >> 16) & 0xFFFF) as u16, 1));
    };

    // JNI_OnLoad @ 0x0200: GetEnv -> FindClass -> RegisterNatives(add)
    let mut c = vec![stp_pre(29, 30, -2), 0xD100_43FF, orr_mov(19, 0)];
    c.push(ldr_u64(9, 19, 0));
    c.push(ldr_u64(9, 9, 6 * 8));
    c.push(0x9100_03E1);
    c.push(movz64(2, 0x0006, 0));
    c.push(movk64(2, 0x0001, 1));
    c.push(blr(9));
    c.push(ldr_u64(20, 31, 0));
    c.push(orr_mov(0, 20));
    push_addr(&mut c, 1, base_va + s_cls);
    c.push(ldr_u64(9, 20, 0));
    c.push(ldr_u64(9, 9, 6 * 8));
    c.push(blr(9));
    c.push(orr_mov(21, 0));
    c.push(orr_mov(0, 20));
    c.push(orr_mov(1, 21));
    push_addr(&mut c, 2, base_va + 0x0800);
    c.push(movz64(3, 1, 0));
    c.push(ldr_u64(9, 20, 0));
    c.push(ldr_u64(9, 9, 215 * 8));
    c.push(blr(9));
    c.push(movz64(0, 0x0006, 0));
    c.push(movk64(0, 0x0001, 1));
    c.push(0x9100_43FF);
    c.push(ldp_post(29, 30, 2));
    c.push(0xD65F_03C0);
    for (i, w) in c.iter().enumerate() {
        buf[0x0200 + i * 4..0x0200 + (i + 1) * 4].copy_from_slice(&w.to_le_bytes());
    }

    // registerNatives(env, cls) @ 0x0280 -> registers sub(II)I
    let mut r = vec![stp_pre(29, 30, -2), orr_mov(19, 0), orr_mov(20, 1)];
    r.push(orr_mov(0, 19));
    r.push(orr_mov(1, 20));
    push_addr(&mut r, 2, base_va + 0x0820);
    r.push(movz64(3, 1, 0));
    r.push(ldr_u64(9, 19, 0));
    r.push(ldr_u64(9, 9, 215 * 8));
    r.push(blr(9));
    r.push(ldp_post(29, 30, 2));
    r.push(0xD65F_03C0);
    for (i, w) in r.iter().enumerate() {
        buf[0x0280 + i * 4..0x0280 + (i + 1) * 4].copy_from_slice(&w.to_le_bytes());
    }

    // add @ 0x0300: W0 = W2 + W3
    for (i, w) in [add_reg(0, 2, 3), 0xD65F_03C0u32].iter().enumerate() {
        buf[0x0300 + i * 4..0x0300 + (i + 1) * 4].copy_from_slice(&w.to_le_bytes());
    }
    // sub @ 0x0310: W0 = W2 - W3
    for (i, w) in [sub_reg(0, 2, 3), 0xD65F_03C0u32].iter().enumerate() {
        buf[0x0310 + i * 4..0x0310 + (i + 1) * 4].copy_from_slice(&w.to_le_bytes());
    }
    // greet @ 0x0320: NewStringUTF(env, "hi-m8") + triggers glClear/glDrawArrays/eglSwapBuffers!
    let mut g = vec![stp_pre(29, 30, -2), orr_mov(19, 0)];
    push_addr(&mut g, 20, base_va + 0x0880); // GOT
    // glClear(0x4000)
    g.push(movz64(0, 0x4000, 0));
    g.push(ldr_u64(9, 20, 0));
    g.push(blr(9));
    // glDrawArrays(4, 0, 3)
    g.push(movz64(0, 4, 0));
    g.push(movz64(1, 0, 0));
    g.push(movz64(2, 3, 0));
    g.push(ldr_u64(9, 20, 8));
    g.push(blr(9));
    // eglSwapBuffers(0, 0)
    g.push(movz64(0, 0, 0));
    g.push(movz64(1, 0, 0));
    g.push(ldr_u64(9, 20, 16));
    g.push(blr(9));
    // NewStringUTF(env, "hi-m8")
    g.push(orr_mov(0, 19));
    push_addr(&mut g, 1, base_va + s_hi);
    g.push(ldr_u64(9, 19, 0));
    g.push(ldr_u64(9, 9, 167 * 8));
    g.push(blr(9));
    g.push(ldp_post(29, 30, 2));
    g.push(0xD65F_03C0);
    for (i, w) in g.iter().enumerate() {
        buf[0x0320 + i * 4..0x0320 + (i + 1) * 4].copy_from_slice(&w.to_le_bytes());
    }

    buf
}

fn write_temp_apk(dex_bytes: &[u8], so_bytes: &[u8]) -> PathBuf {
    // Reuse a real binary AndroidManifest.xml from fixtures/jni_demo.apk.
    let demo_bytes = include_bytes!("fixtures/jni_demo.apk");
    let mut demo_zip = zip::ZipArchive::new(std::io::Cursor::new(&demo_bytes[..])).unwrap();
    let mut manifest_bytes = Vec::new();
    std::io::Read::read_to_end(&mut demo_zip.by_name("AndroidManifest.xml").unwrap(), &mut manifest_bytes).unwrap();

    let path = std::env::temp_dir().join(format!("minidex_m8_stage4_{}.apk", std::process::id()));
    let file = std::fs::File::create(&path).unwrap();
    let mut zw = zip::ZipWriter::new(file);
    let opts = zip::write::SimpleFileOptions::default();
    zw.start_file("AndroidManifest.xml", opts).unwrap();
    zw.write_all(&manifest_bytes).unwrap();
    zw.start_file("classes.dex", opts).unwrap();
    zw.write_all(dex_bytes).unwrap();
    zw.start_file("lib/arm64-v8a/libm6jni.so", opts).unwrap();
    zw.write_all(so_bytes).unwrap();
    zw.finish().unwrap();
    path
}

#[test]
fn dex_vm_calls_arm64_so_and_angle_via_m8_bridge() {
    let m6_dex_bytes = include_bytes!("fixtures/m6_jni.dex");
    let so_bytes = build_libm6jni_so();
    let apk_path = write_temp_apk(m6_dex_bytes, &so_bytes);

    let apk = Apk::load(&apk_path).unwrap();
    let mut dexs = Dex::parse_container(STUB_DEX).unwrap();
    dexs.extend(Dex::parse_container(m6_dex_bytes).unwrap());

    let mut out = Vec::<u8>::new();
    let mut vm = Vm::new(dexs, &mut out);
    vm.attach_apk(apk);
    vm.attach_m8_bridge(true).unwrap();

    vm.run_main("Lcom/example/m6/JniProbe;")
        .expect("JniProbe.main should run cleanly via M8 ARM64 bridge");

    {
        let bridge = vm.m8_bridge().expect("M8 bridge should be attached");
        assert_eq!(bridge.loaded_lib_count(), 1);
        assert_eq!(bridge.rt.hle.jni.onload_calls, 1);
        assert!(bridge.rt.hle.jni.native_calls >= 4);
        if bridge.rt.angle_gles.is_some() {
            assert!(bridge.angle_draw_calls() >= 1, "expected ANGLE draw call from ARM64 JNI");
        }
    }
    drop(vm);

    let text = String::from_utf8_lossy(&out).to_string();
    assert!(text.contains("add=5"), "expected add=5 in stdout, got: {text:?}");
    assert!(text.contains("sub=5"), "expected sub=5 in stdout, got: {text:?}");
    assert!(text.contains("greet=hi-m8"), "expected greet=hi-m8 in stdout, got: {text:?}");

    let _ = std::fs::remove_file(&apk_path);
}
