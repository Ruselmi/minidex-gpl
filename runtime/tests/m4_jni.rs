// SPDX-License-Identifier: GPL-3.0-or-later
//! JNI groundwork: ELF symbol metadata parsing, JNI symbol lookup on APK
//! native libraries, and System.loadLibrary/System.load validation against
//! the attached APK.
//!
//! Fixture: tests/fixtures/jni_demo.apk (scripts/build_jni_apk.py).

use minidex_runtime::android::AppSession;
use minidex_runtime::apk::Apk;
use minidex_runtime::dex::Dex;
use minidex_runtime::jni::{
    clear_loaded_libs, loaded_libs, native_lib_symbols, parse_elf_symbols, ElfSymbol,
};
use minidex_runtime::vm::Vm;
use std::path::{Path, PathBuf};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn apk() -> Apk {
    Apk::load(&fixture("jni_demo.apk")).unwrap()
}

const SHT_SYMTAB: u32 = 2;
const SHT_STRTAB: u32 = 3;
const SHT_DYNSYM: u32 = 11;
const STT_OBJECT: u8 = 1;
const STT_FUNC: u8 = 2;
const STB_LOCAL: u8 = 0;
const STB_GLOBAL: u8 = 1;
const SHN_UNDEF: u16 = 0;

#[derive(Clone)]
struct Sym {
    name: String,
    stype: u8,
    bind: u8,
    value: u64,
    size: u64,
    shndx: u16,
}

fn sym(name: &str, stype: u8, value: u64, size: u64) -> Sym {
    Sym {
        name: name.to_string(),
        stype,
        bind: STB_GLOBAL,
        value,
        size,
        shndx: 1,
    }
}

fn local_sym(name: &str, stype: u8, value: u64, size: u64) -> Sym {
    Sym {
        bind: STB_LOCAL,
        ..sym(name, stype, value, size)
    }
}

fn undef_sym(name: &str) -> Sym {
    Sym {
        bind: STB_GLOBAL,
        stype: STT_FUNC,
        value: 0,
        size: 0,
        shndx: SHN_UNDEF,
        name: name.to_string(),
    }
}

fn align_to(v: usize, a: usize) -> usize {
    (v + a - 1) & !(a - 1)
}

fn symbol_table(bits: u8, symbols: &[Sym]) -> (Vec<u8>, Vec<u8>) {
    let mut strtab = vec![0u8];
    let mut offsets = std::collections::HashMap::new();
    for s in symbols {
        if !offsets.contains_key(&s.name) {
            offsets.insert(s.name.clone(), strtab.len());
            strtab.extend_from_slice(s.name.as_bytes());
            strtab.push(0);
        }
    }
    let entry_size = if bits == 64 { 24 } else { 16 };
    let mut entries = vec![0u8; entry_size];
    for s in symbols {
        let info = (s.bind << 4) | s.stype;
        let name_off = offsets[&s.name] as u32;
        entries.extend_from_slice(&name_off.to_le_bytes());
        if bits == 64 {
            entries.push(info);
            entries.push(0);
            entries.extend_from_slice(&s.shndx.to_le_bytes());
            entries.extend_from_slice(&s.value.to_le_bytes());
            entries.extend_from_slice(&s.size.to_le_bytes());
        } else {
            entries.extend_from_slice(&(s.value as u32).to_le_bytes());
            entries.extend_from_slice(&(s.size as u32).to_le_bytes());
            entries.push(info);
            entries.push(0);
            entries.extend_from_slice(&s.shndx.to_le_bytes());
        }
    }
    (entries, strtab)
}

fn build_elf(bits: u8, machine: u16, dynsyms: &[Sym], syms: &[Sym]) -> Vec<u8> {
    let is64 = bits == 64;
    let ehsize: usize = if is64 { 64 } else { 52 };
    let shentsize: usize = if is64 { 64 } else { 40 };
    let entsize: usize = if is64 { 24 } else { 16 };
    let (dynsym, dynstr) = symbol_table(bits, dynsyms);
    let (symtab, strtab) = symbol_table(bits, syms);

    let names = [".dynsym", ".dynstr", ".symtab", ".strtab", ".shstrtab"];
    let mut shstr = vec![0u8];
    let mut shname = Vec::new();
    for n in names {
        shname.push(shstr.len() as u32);
        shstr.extend_from_slice(n.as_bytes());
        shstr.push(0);
    }
    let sections: Vec<(Option<u32>, u32, Vec<u8>, u32, u64)> = vec![
        (None, 0, Vec::new(), 0, 0),
        (Some(shname[0]), SHT_DYNSYM, dynsym, 2, entsize as u64),
        (Some(shname[1]), SHT_STRTAB, dynstr, 0, 0),
        (Some(shname[2]), SHT_SYMTAB, symtab, 4, entsize as u64),
        (Some(shname[3]), SHT_STRTAB, strtab, 0, 0),
        (Some(shname[4]), SHT_STRTAB, shstr, 0, 0),
    ];
    let mut body = vec![0u8; ehsize];
    let mut placed: Vec<(u32, u32, u32, u64, u32, u64)> = Vec::new();
    for (name, stype, data, link, ent) in &sections {
        let off = if name.is_none() {
            0
        } else {
            let off = align_to(body.len(), 8);
            body.resize(off, 0);
            body.extend_from_slice(data);
            off as u32
        };
        placed.push((
            name.unwrap_or(0),
            *stype,
            off,
            data.len() as u64,
            *link,
            *ent,
        ));
    }
    let shoff = align_to(body.len(), 8);
    body.resize(shoff, 0);
    for (name_off, stype, off, size, link, ent) in &placed {
        body.extend_from_slice(&name_off.to_le_bytes());
        body.extend_from_slice(&stype.to_le_bytes());
        if is64 {
            body.extend_from_slice(&0u64.to_le_bytes());
            body.extend_from_slice(&0u64.to_le_bytes());
            body.extend_from_slice(&(*off as u64).to_le_bytes());
            body.extend_from_slice(&size.to_le_bytes());
            body.extend_from_slice(&link.to_le_bytes());
            body.extend_from_slice(&0u32.to_le_bytes());
            body.extend_from_slice(&8u64.to_le_bytes());
            body.extend_from_slice(&ent.to_le_bytes());
        } else {
            body.extend_from_slice(&0u32.to_le_bytes());
            body.extend_from_slice(&0u32.to_le_bytes());
            body.extend_from_slice(&off.to_le_bytes());
            body.extend_from_slice(&(*size as u32).to_le_bytes());
            body.extend_from_slice(&link.to_le_bytes());
            body.extend_from_slice(&0u32.to_le_bytes());
            body.extend_from_slice(&4u32.to_le_bytes());
            body.extend_from_slice(&(*ent as u32).to_le_bytes());
        }
    }
    let mut ident = [0u8; 16];
    ident[0..4].copy_from_slice(b"\x7fELF");
    ident[4] = if is64 { 2 } else { 1 };
    ident[5] = 1;
    ident[6] = 1;
    let mut hdr = vec![0u8; ehsize];
    hdr[0..16].copy_from_slice(&ident);
    if is64 {
        hdr[16..18].copy_from_slice(&3u16.to_le_bytes());
        hdr[18..20].copy_from_slice(&machine.to_le_bytes());
        hdr[20..24].copy_from_slice(&1u32.to_le_bytes());
        hdr[40..48].copy_from_slice(&(shoff as u64).to_le_bytes());
        hdr[52..54].copy_from_slice(&(ehsize as u16).to_le_bytes());
        hdr[54..56].copy_from_slice(&56u16.to_le_bytes());
        hdr[58..60].copy_from_slice(&(shentsize as u16).to_le_bytes());
        hdr[60..62].copy_from_slice(&(sections.len() as u16).to_le_bytes());
        hdr[62..64].copy_from_slice(&5u16.to_le_bytes());
    } else {
        hdr[16..18].copy_from_slice(&3u16.to_le_bytes());
        hdr[18..20].copy_from_slice(&machine.to_le_bytes());
        hdr[20..24].copy_from_slice(&1u32.to_le_bytes());
        hdr[32..36].copy_from_slice(&(shoff as u32).to_le_bytes());
        hdr[40..42].copy_from_slice(&(ehsize as u16).to_le_bytes());
        hdr[42..44].copy_from_slice(&32u16.to_le_bytes());
        hdr[46..48].copy_from_slice(&(shentsize as u16).to_le_bytes());
        hdr[48..50].copy_from_slice(&(sections.len() as u16).to_le_bytes());
        hdr[50..52].copy_from_slice(&5u16.to_le_bytes());
    }
    body[..ehsize].copy_from_slice(&hdr);
    body
}

fn header_only_stub() -> Vec<u8> {
    let mut b = vec![0u8; 64];
    b[0..4].copy_from_slice(b"\x7fELF");
    b[4] = 2;
    b[5] = 1;
    b[6] = 1;
    b[16..18].copy_from_slice(&3u16.to_le_bytes());
    b[18..20].copy_from_slice(&183u16.to_le_bytes());
    b[20..24].copy_from_slice(&1u32.to_le_bytes());
    b[52..54].copy_from_slice(&64u16.to_le_bytes());
    b[58..60].copy_from_slice(&64u16.to_le_bytes());
    b
}

fn elf64(dynsyms: &[Sym], syms: &[Sym]) -> Vec<u8> {
    build_elf(64, 183, dynsyms, syms)
}

fn sample_elf64() -> Vec<u8> {
    let dynsyms = vec![
        sym("JNI_OnLoad", STT_FUNC, 0x1000, 0x40),
        sym("Java_com_example_probe_Probe_run", STT_FUNC, 0x1040, 0x30),
        sym("g_state", STT_OBJECT, 0x2000, 8),
        undef_sym("__cxa_finalize"),
    ];
    let syms = vec![
        sym("JNI_OnLoad", STT_FUNC, 0x1000, 0x40),
        sym("Java_com_example_probe_Probe_run", STT_FUNC, 0x1040, 0x30),
        sym("g_state", STT_OBJECT, 0x2000, 8),
        undef_sym("__cxa_finalize"),
        local_sym("probe_internal", STT_FUNC, 0x1080, 0x10),
    ];
    elf64(&dynsyms, &syms)
}

fn elf64_shoff(elf: &[u8]) -> usize {
    u64::from_le_bytes(elf[40..48].try_into().unwrap()) as usize
}

fn elf64_section(elf: &[u8], idx: usize) -> usize {
    elf64_shoff(elf) + idx * 64
}

#[test]
fn parse_elf64_function_symbols_sorted_and_deduplicated() {
    let elf = sample_elf64();
    let symbols = parse_elf_symbols(&elf).unwrap();
    assert_eq!(
        symbols,
        vec![
            ElfSymbol {
                name: "JNI_OnLoad".into(),
                value: 0x1000,
                size: 0x40
            },
            ElfSymbol {
                name: "Java_com_example_probe_Probe_run".into(),
                value: 0x1040,
                size: 0x30
            },
            ElfSymbol {
                name: "probe_internal".into(),
                value: 0x1080,
                size: 0x10
            },
        ]
    );
}

#[test]
fn parse_elf32_function_symbols() {
    let dynsyms = vec![
        sym("JNI_OnLoad", STT_FUNC, 0x800, 0x20),
        sym("Java_com_example_probe_Probe_run", STT_FUNC, 0x820, 0x18),
        sym("g_state", STT_OBJECT, 0x3000, 4),
    ];
    let elf = build_elf(32, 40, &dynsyms, &dynsyms);
    let symbols = parse_elf_symbols(&elf).unwrap();
    assert_eq!(
        symbols,
        vec![
            ElfSymbol {
                name: "JNI_OnLoad".into(),
                value: 0x800,
                size: 0x20
            },
            ElfSymbol {
                name: "Java_com_example_probe_Probe_run".into(),
                value: 0x820,
                size: 0x18
            },
        ]
    );
}

#[test]
fn parse_elf_without_sections_is_empty() {
    assert_eq!(parse_elf_symbols(&header_only_stub()).unwrap(), Vec::new());
}

#[test]
fn parse_elf_rejects_malformed_input() {
    let err = parse_elf_symbols(b"").unwrap_err();
    assert!(err.contains("truncated"), "unexpected error {err:?}");
    let err = parse_elf_symbols(b"\x7fELF").unwrap_err();
    assert!(err.contains("truncated"), "unexpected error {err:?}");

    let mut bad = sample_elf64();
    bad[0] = b'M';
    assert_eq!(parse_elf_symbols(&bad).unwrap_err(), "not an ELF file");

    let mut bad = sample_elf64();
    bad[4] = 3;
    assert_eq!(parse_elf_symbols(&bad).unwrap_err(), "unsupported ELF class: 3");

    let mut bad = sample_elf64();
    bad[5] = 2;
    assert_eq!(
        parse_elf_symbols(&bad).unwrap_err(),
        "unsupported ELF data encoding: 2"
    );

    let full = sample_elf64();
    let err = parse_elf_symbols(&full[..40]).unwrap_err();
    assert!(err.contains("truncated ELF header"), "unexpected error {err:?}");

    let mut bad = sample_elf64();
    bad[40..48].copy_from_slice(&0xffff_0000u64.to_le_bytes());
    let err = parse_elf_symbols(&bad).unwrap_err();
    assert!(err.contains("section header table out of range"), "{err:?}");

    let mut bad = sample_elf64();
    bad[58..60].copy_from_slice(&8u16.to_le_bytes());
    let err = parse_elf_symbols(&bad).unwrap_err();
    assert!(err.contains("invalid section header entry size"), "{err:?}");

    // .dynsym (section 1) linked to a non-string-table section.
    let mut bad = sample_elf64();
    let dynsym = elf64_section(&bad, 1);
    bad[dynsym + 40..dynsym + 44].copy_from_slice(&0u32.to_le_bytes());
    let err = parse_elf_symbols(&bad).unwrap_err();
    assert!(err.contains("non-string-table section 0"), "{err:?}");

    // .dynsym linked to a section index that does not exist.
    let mut bad = sample_elf64();
    let dynsym = elf64_section(&bad, 1);
    bad[dynsym + 40..dynsym + 44].copy_from_slice(&99u32.to_le_bytes());
    let err = parse_elf_symbols(&bad).unwrap_err();
    assert!(err.contains("invalid string table link 99"), "{err:?}");

    // .dynsym entry size too small.
    let mut bad = sample_elf64();
    let dynsym = elf64_section(&bad, 1);
    bad[dynsym + 56..dynsym + 64].copy_from_slice(&8u64.to_le_bytes());
    let err = parse_elf_symbols(&bad).unwrap_err();
    assert!(err.contains("invalid symbol entry size: 8"), "{err:?}");

    // .dynstr (section 2) placed past the end of the file.
    let mut bad = sample_elf64();
    let dynstr = elf64_section(&bad, 2);
    bad[dynstr + 24..dynstr + 32].copy_from_slice(&0xffffu64.to_le_bytes());
    let err = parse_elf_symbols(&bad).unwrap_err();
    assert!(err.contains("string table out of range"), "{err:?}");

    // First real .dynsym symbol points outside .dynstr.
    let mut bad = sample_elf64();
    let dynsym = elf64_section(&bad, 1);
    let dynsym_off = u64::from_le_bytes(bad[dynsym + 24..dynsym + 32].try_into().unwrap()) as usize;
    bad[dynsym_off + 24..dynsym_off + 28].copy_from_slice(&0xfff0u32.to_le_bytes());
    let err = parse_elf_symbols(&bad).unwrap_err();
    assert!(err.contains("symbol name offset"), "{err:?}");

    // Missing NUL terminator in the string table.
    let mut bad = sample_elf64();
    let dynstr = elf64_section(&bad, 2);
    let dynstr_off = u64::from_le_bytes(bad[dynstr + 24..dynstr + 32].try_into().unwrap()) as usize;
    let dynstr_size = u64::from_le_bytes(bad[dynstr + 32..dynstr + 40].try_into().unwrap()) as usize;
    bad[dynstr_off + dynstr_size - 1] = b'X';
    let err = parse_elf_symbols(&bad).unwrap_err();
    assert!(err.contains("unterminated symbol name"), "{err:?}");
}

#[test]
fn fixture_lists_the_demo_libraries() {
    let apk = apk();
    assert_eq!(
        apk.native_libs(),
        vec![
            (
                "arm64-v8a".to_string(),
                "lib/arm64-v8a/libjni_demo.so".to_string()
            ),
            (
                "armeabi-v7a".to_string(),
                "lib/armeabi-v7a/libjni_demo.so".to_string()
            ),
        ]
    );
}

#[test]
fn apk_native_lib_symbols_finds_jni_entry_points() {
    let apk = apk();
    let arm64 = native_lib_symbols(&apk, "arm64-v8a", "libjni_demo.so").unwrap();
    assert_eq!(
        arm64,
        vec![
            ElfSymbol {
                name: "JNI_OnLoad".into(),
                value: 0x1000,
                size: 0x40
            },
            ElfSymbol {
                name: "Java_com_example_jni_JniActivity_nativeAdd".into(),
                value: 0x1070,
                size: 0x38
            },
            ElfSymbol {
                name: "Java_com_example_jni_JniActivity_nativeHello".into(),
                value: 0x1040,
                size: 0x30
            },
            ElfSymbol {
                name: "minidex_helper_impl".into(),
                value: 0x10a0,
                size: 0x10
            },
        ]
    );
    assert!(arm64.iter().all(|s| !s.name.contains("counter")));

    let armv7 = native_lib_symbols(&apk, "armeabi-v7a", "libjni_demo.so").unwrap();
    assert_eq!(
        armv7,
        vec![
            ElfSymbol {
                name: "JNI_OnLoad".into(),
                value: 0x800,
                size: 0x20
            },
            ElfSymbol {
                name: "Java_com_example_jni_JniActivity_nativeAdd".into(),
                value: 0x820,
                size: 0x18
            },
        ]
    );

    let err = native_lib_symbols(&apk, "x86_64", "libjni_demo.so").unwrap_err();
    assert!(err.contains("native lib not found"), "{err:?}");
    let err = native_lib_symbols(&apk, "arm64-v8a", "libmissing.so").unwrap_err();
    assert!(err.contains("native lib not found"), "{err:?}");
}

#[test]
fn load_library_and_load_validate_against_the_apk() {
    clear_loaded_libs();
    let host = fixture("jni_demo.apk");
    let host_str = host.display().to_string();
    std::env::set_var("MINIDEX_JNI_HOST_LIB", &host_str);

    let mut out: Vec<u8> = Vec::new();
    {
        let session = AppSession::launch(&host, &mut out).expect("launch jni_demo apk");
        let manifest = session.vm.manifest().expect("manifest attached");
        assert_eq!(manifest.package, "com.example.jni");
        assert_eq!(
            manifest.main_activity.as_deref(),
            Some("com.example.jni.JniActivity")
        );
    }
    let log = String::from_utf8(out).expect("utf-8 log");
    for expected in [
        "loadLibrary:ok",
        "loadAgain:ok",
        "missingLoad:ok",
        "loadHost:ok",
        "loadAbsent:ok",
    ] {
        assert!(log.contains(expected), "missing `{expected}` in:\n{log}");
    }
    assert!(!log.contains("missingLoad:bad"), "unexpected log:\n{log}");
    assert!(!log.contains("loadHost:error"), "unexpected log:\n{log}");
    assert!(!log.contains("loadAbsent:bad"), "unexpected log:\n{log}");

    assert_eq!(loaded_libs(), vec!["jni_demo".to_string(), host_str]);
}

#[test]
fn load_library_without_apk_stays_a_noop() {
    clear_loaded_libs();
    let bytes = std::fs::read(fixture("natives_m3.dex")).unwrap();
    let dexes = Dex::parse_container(&bytes).unwrap();
    let mut out: Vec<u8> = Vec::new();
    {
        let mut vm = Vm::new(dexes, &mut out);
        vm.run_main("NativesM3").unwrap();
    }
    let log = String::from_utf8(out).unwrap();
    assert!(log.starts_with("load:done"), "unexpected log:\n{log}");
    assert!(loaded_libs().is_empty());
}
