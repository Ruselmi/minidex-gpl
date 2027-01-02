// SPDX-License-Identifier: GPL-3.0-or-later
//! M7.3 deterministic robustness/fuzz tests for the runtime parsers:
//! AXML manifest (`apk::parse_manifest`), resource tables (`res::parse_arsc`),
//! DEX containers (`dex::Dex::parse_container`), ELF headers
//! (`apk::parse_elf_header`) and full APK loading (`apk::Apk::load`).
//!
//! Every mutant is generated from the existing fixtures with a fixed LCG
//! PRNG so runs are reproducible. Malformed input must either return `Err`
//! or be handled leniently; it must never panic.

use minidex_runtime::apk::{parse_elf_header, parse_manifest, Apk};
use minidex_runtime::dex::Dex;
use minidex_runtime::res::parse_arsc;
use std::any::Any;
use std::io::Read;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};

struct Lcg(u64);

impl Lcg {
    fn new(seed: u64) -> Lcg {
        Lcg(seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407))
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0
    }

    fn next_u32(&mut self) -> u32 {
        (self.next_u64() >> 32) as u32
    }

    fn byte(&mut self) -> u8 {
        (self.next_u64() >> 24) as u8
    }

    fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next_u64() % n as u64) as usize
        }
    }
}

fn fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn read_fixture(name: &str) -> Vec<u8> {
    let path = fixtures_dir().join(name);
    std::fs::read(&path).unwrap_or_else(|e| panic!("read fixture {}: {e}", path.display()))
}

fn apk_entry(apk: &str, entry: &str) -> Option<Vec<u8>> {
    let bytes = read_fixture(apk);
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).ok()?;
    let mut f = zip.by_name(entry).ok()?;
    let mut out = Vec::new();
    f.read_to_end(&mut out).ok()?;
    Some(out)
}

fn apk_dex_entries(apk: &str) -> Vec<(String, Vec<u8>)> {
    let bytes = read_fixture(apk);
    let mut zip = match zip::ZipArchive::new(std::io::Cursor::new(bytes)) {
        Ok(z) => z,
        Err(_) => return Vec::new(),
    };
    let mut names: Vec<String> = (0..zip.len())
        .filter_map(|i| zip.by_index(i).ok().map(|f| f.name().to_string()))
        .filter(|n| n.ends_with(".dex") && !n.contains('/'))
        .collect();
    names.sort();
    let mut out = Vec::new();
    for name in names {
        if let Ok(mut f) = zip.by_name(&name) {
            let mut data = Vec::new();
            if f.read_to_end(&mut data).is_ok() {
                out.push((name, data));
            }
        }
    }
    out
}

fn panic_message(payload: Box<dyn Any + Send>) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "non-string panic payload".to_string()
    }
}

/// Apply one deterministic random mutation to `base`.
fn mutate(base: &[u8], rng: &mut Lcg) -> Vec<u8> {
    let mut out = base.to_vec();
    if out.is_empty() {
        let n = 1 + rng.below(16);
        return (0..n).map(|_| rng.byte()).collect();
    }
    match rng.below(9) {
        0 => {
            let cut = rng.below(out.len() + 1);
            out.truncate(cut);
        }
        1 => {
            let n = 1 + rng.below(8);
            for _ in 0..n {
                let p = rng.below(out.len());
                out[p] ^= 1u8 << rng.below(8);
            }
        }
        2 => {
            if out.len() >= 4 {
                let p = rng.below(out.len() - 3);
                const BIG: [u32; 7] = [
                    0,
                    1,
                    0x7fff_ffff,
                    0x8000_0000,
                    0xffff_fffe,
                    0xffff_ffff,
                    0x0000_ffff,
                ];
                let v = if rng.below(2) == 0 {
                    BIG[rng.below(BIG.len())]
                } else {
                    rng.next_u32()
                };
                out[p..p + 4].copy_from_slice(&v.to_le_bytes());
            }
        }
        3 => {
            let p = rng.below(out.len());
            let n = 1 + rng.below((out.len() - p).min(32));
            for b in &mut out[p..p + n] {
                *b = rng.byte();
            }
        }
        4 => {
            let p = rng.below(out.len());
            let n = 1 + rng.below((out.len() - p).min(64));
            let chunk = out[p..p + n].to_vec();
            out.extend_from_slice(&chunk);
            if out.len() > 8192 {
                out.truncate(8192);
            }
        }
        5 => {
            let p = rng.below(out.len() + 1);
            let n = 1 + rng.below(16);
            let junk: Vec<u8> = (0..n).map(|_| rng.byte()).collect();
            out.splice(p..p, junk);
            if out.len() > 8192 {
                out.truncate(8192);
            }
        }
        6 => {
            let p = rng.below(out.len());
            let n = 1 + rng.below((out.len() - p).min(64));
            for b in &mut out[p..p + n] {
                *b = 0;
            }
        }
        7 => {
            let n = 1 + rng.below(64);
            out.extend((0..n).map(|_| rng.byte()));
            if out.len() > 8192 {
                out.truncate(8192);
            }
        }
        _ => {
            let keep = 4.min(out.len());
            let n = rng.below(2048);
            out.truncate(keep);
            out.extend((0..n).map(|_| rng.byte()));
        }
    }
    out
}

/// Feeds edge cases (empty, truncated, bad magic) plus LCG mutants of `base`
/// to `check`. `check` receives a label and the bytes.
fn each_mutant(label: &str, base: &[u8], seeds: &[u64], rounds: usize, check: &mut impl FnMut(&str, &[u8])) {
    check(&format!("{label}:empty"), &[]);
    for cut in [1usize, 2, 3, 4, 7, 8, 11, 12, 16, 20, 28, 0x24, 0x70, 0x78] {
        if cut < base.len() {
            check(&format!("{label}:trunc{cut}"), &base[..cut]);
        }
    }
    // Bad magic variants: keep the length, clobber the first bytes.
    let mut bad_magic = base.to_vec();
    if !bad_magic.is_empty() {
        bad_magic[0] ^= 0xff;
        check(&format!("{label}:badmagic1"), &bad_magic);
    }
    if bad_magic.len() >= 4 {
        for b in &mut bad_magic[..4] {
            *b = 0;
        }
        check(&format!("{label}:badmagic4"), &bad_magic);
    }
    for (si, &seed) in seeds.iter().enumerate() {
        let mut rng = Lcg::new(seed);
        for r in 0..rounds {
            let m = mutate(base, &mut rng);
            check(&format!("{label}:s{si}:r{r}"), &m);
        }
    }
    // Pure random garbage, including boundary lengths.
    let mut rng = Lcg::new(0x5eed_0000 ^ label.len() as u64);
    for size in [0usize, 1, 2, 4, 8, 12, 16, 32, 64, 256, 1024, 2048] {
        let data: Vec<u8> = (0..size).map(|_| rng.byte()).collect();
        check(&format!("{label}:rand{size}"), &data);
    }
}

fn run_and_collect(failures: &mut Vec<String>, label: &str, body: impl FnOnce()) {
    if let Err(payload) = catch_unwind(AssertUnwindSafe(body)) {
        failures.push(format!("{label}: {}", panic_message(payload)));
    }
}

fn assert_no_panics(what: &str, failures: &[String], checked: usize) {
    assert!(
        failures.is_empty(),
        "{what}: {checked} inputs checked, {} panicked (first 10):\n{}",
        failures.len(),
        failures
            .iter()
            .take(10)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

#[test]
fn all_parsers_handle_empty_bad_magic_and_tiny_inputs() {
    let mut failures = Vec::new();
    let inputs: [Vec<u8>; 8] = [
        vec![],
        vec![0],
        vec![0xff; 64],
        vec![0x00; 64],
        b"not a real format at all".to_vec(),
        vec![0x7f, b'E', b'L', b'F'],
        vec![b'd', b'e', b'x', b'\n', b'0', b'0', b'3', 0],
        vec![b'P', b'K', 3, 4, 0, 0, 0, 0],
    ];
    for (i, data) in inputs.iter().enumerate() {
        run_and_collect(&mut failures, &format!("manifest[{i}]"), || {
            let _ = parse_manifest(data);
        });
        run_and_collect(&mut failures, &format!("arsc[{i}]"), || {
            let _ = parse_arsc(data);
        });
        run_and_collect(&mut failures, &format!("dex[{i}]"), || {
            let _ = Dex::parse_container(data);
        });
        run_and_collect(&mut failures, &format!("elf[{i}]"), || {
            let _ = parse_elf_header(data);
        });
    }

    assert!(parse_manifest(&[]).is_err());
    assert!(parse_manifest(&[0u8; 64]).is_err());
    assert!(parse_arsc(&[]).is_err());
    assert!(parse_arsc(&[0u8; 64]).is_err());
    assert!(Dex::parse_container(&[]).is_err());
    assert!(Dex::parse_container(&[0u8; 64]).is_err());
    assert!(parse_elf_header(&[]).is_err());
    assert!(parse_elf_header(&[0u8; 20]).is_err());
    assert_no_panics("tiny/bad-magic parser inputs", &failures, inputs.len() * 4);
}

#[test]
fn manifest_fuzz_from_apk_fixtures() {
    let mut failures = Vec::new();
    let mut checked = 0usize;
    let seeds = [0x1111_2222u64, 0x3333_4444u64];
    for apk in ["demo.apk", "m3.apk", "m5.apk", "m6_theme.apk"] {
        let Some(manifest) = apk_entry(apk, "AndroidManifest.xml") else {
            continue;
        };
        // Sanity: the unmutated fixture parses.
        assert!(parse_manifest(&manifest).is_ok(), "{apk} manifest must parse");
        each_mutant(apk, &manifest, &seeds, 60, &mut |label, data| {
            checked += 1;
            run_and_collect(&mut failures, label, || {
                if let Ok(m) = parse_manifest(data) {
                    let _ = format!(
                        "{:?}|{:?}|{:?}|{}|{}",
                        m.package,
                        m.main_activity,
                        m.application_label,
                        m.components.len(),
                        m.components
                            .iter()
                            .map(|c| format!("{:?}:{}:{:?}", c.kind, c.name, c.exported))
                            .collect::<Vec<_>>()
                            .join(",")
                    );
                }
            });
        });
    }
    assert!(checked > 0, "no manifest fixtures found");
    assert_no_panics("parse_manifest fuzz", &failures, checked);
}

#[test]
fn arsc_fuzz_from_apk_fixtures() {
    let mut failures = Vec::new();
    let mut checked = 0usize;
    let seeds = [0x5555_6666u64, 0x7777_8888u64];
    for apk in ["demo.apk", "m3.apk", "m5.apk", "m6_theme.apk"] {
        let Some(arsc) = apk_entry(apk, "resources.arsc") else {
            continue;
        };
        assert!(parse_arsc(&arsc).is_ok(), "{apk} resources.arsc must parse");
        each_mutant(apk, &arsc, &seeds, 25, &mut |label, data| {
            checked += 1;
            run_and_collect(&mut failures, label, || {
                if let Ok(r) = parse_arsc(data) {
                    let ids = r.ids();
                    let _ = ids.len();
                    for id in ids.iter().take(64) {
                        let _ = r.name(*id);
                        let _ = r.type_name(*id);
                        let _ = r.value(*id);
                        let _ = r.string(*id);
                        let _ = r.layout_path(*id);
                        let _ = r.array(*id);
                    }
                    for id in r.bag_ids().iter().take(32) {
                        let _ = r.style_entries(*id);
                        let _ = r.style_attr(*id, 0x0101_0000);
                    }
                }
            });
        });
    }
    assert!(checked > 0, "no resources.arsc fixtures found");
    assert_no_panics("parse_arsc fuzz", &failures, checked);
}

/// Header accessors plus structural walkers (`classes`, `class_data`,
/// `static_values`, `proto_descriptor`, `code`, `method_handle`, `call_site`).
/// All internal count-driven allocations are bounded by the input slice and
/// all reads are bounds-checked, so arbitrary mutants must not panic or abort.
fn dex_header_walk(dexes: &[Dex]) {
    for d in dexes.iter().take(4) {
        let _ = (
            d.string_count(),
            d.type_count(),
            d.proto_count(),
            d.field_count(),
            d.method_count(),
            d.class_def_count(),
        );
        for i in 0..d.string_count().min(64) {
            let _ = d.string(i);
        }
        for i in 0..d.type_count().min(64) {
            let _ = d.type_name(i);
        }
        for i in 0..d.method_count().min(32) {
            let _ = d.method_name(i);
        }
        for i in 0..d.proto_count().min(8) {
            let _ = d.proto_descriptor(i);
        }
        for i in 0..8 {
            let _ = d.method_handle(i);
            let _ = d.call_site(i);
        }
        for c in d.classes().iter().take(8) {
            let _ = d.static_values(c);
            for m in c.methods().take(8) {
                let _ = d.code(m.code_off);
            }
        }
    }
}

fn dex_bases() -> Vec<(String, Vec<u8>)> {
    let mut out = vec![("m6_jni.dex".to_string(), read_fixture("m6_jni.dex"))];
    for apk in ["demo.apk", "m3.apk", "m5.apk"] {
        for (name, data) in apk_dex_entries(apk) {
            out.push((format!("{apk}:{name}"), data));
        }
    }
    out
}

#[test]
fn dex_parse_container_fuzz_from_fixtures() {
    let mut failures = Vec::new();
    let mut checked = 0usize;
    let seeds = [0x9999_aaaa_u64, 0xbbbb_cccc_u64];
    for (label, base) in dex_bases() {
        assert!(Dex::parse_container(&base).is_ok(), "{label} must parse");
        each_mutant(&label, &base, &seeds, 40, &mut |label, data| {
            checked += 1;
            run_and_collect(&mut failures, label, || {
                let _ = Dex::parse_container(data);
            });
        });
    }
    assert_no_panics("Dex::parse_container fuzz", &failures, checked);
}

#[test]
fn dex_header_accessors_fuzz_from_fixtures() {
    let mut failures = Vec::new();
    let mut checked = 0usize;
    let seeds = [0xdddd_eeee_u64];
    for (label, base) in dex_bases() {
        each_mutant(&label, &base, &seeds, 30, &mut |label, data| {
            checked += 1;
            run_and_collect(&mut failures, label, || {
                if let Ok(dexes) = Dex::parse_container(data) {
                    dex_header_walk(&dexes);
                }
            });
        });
    }
    assert_no_panics("Dex header accessor fuzz", &failures, checked);
}

#[test]
fn dex_v41_container_header_edge_cases_rejected() {
    // Craft v41 container headers at the minimum accepted sizes: the parser
    // must reject truncated container headers instead of reading past them.
    let base = read_fixture("m6_jni.dex");
    let mut failures = Vec::new();
    let mut checked = 0usize;
    let mut rejected = Vec::new();
    for len in [0x70usize, 0x71, 0x72, 0x73, 0x74, 0x77, 0x78] {
        let mut data = base[..base.len().min(len)].to_vec();
        if data.len() < len {
            data.resize(len, 0);
        }
        if data.len() >= 8 {
            data[4..8].copy_from_slice(b"041\0");
        }
        if data.len() >= 0x28 {
            data[0x24..0x28].copy_from_slice(&0x78u32.to_le_bytes());
        }
        if data.len() >= 0x24 {
            data[0x20..0x24].copy_from_slice(&(len as u32).to_le_bytes());
        }
        let mut is_err = false;
        checked += 1;
        run_and_collect(&mut failures, &format!("v41-len-{len:#x}"), || {
            is_err = Dex::parse_container(&data).is_err();
        });
        if len < 0x78 {
            rejected.push((len, is_err));
        }
    }
    assert_no_panics("Dex v41 header edge cases", &failures, checked);
    for (len, is_err) in rejected {
        assert!(
            is_err,
            "truncated v41 container header len {len:#x} must return Err"
        );
    }
}

/// Minimal v41 container whose map list count is `0xffff_ffff`: the map
/// count must be bounded by the remaining bytes of the entry span, so this
/// must return `Err` instead of attempting a multi-GB allocation.
fn v41_bad_map_count_input() -> Vec<u8> {
    let mut data = vec![0u8; 0x100];
    data[0..8].copy_from_slice(b"dex\n041\0");
    data[0x20..0x24].copy_from_slice(&0x100u32.to_le_bytes()); // file_size
    data[0x24..0x28].copy_from_slice(&0x78u32.to_le_bytes()); // header_size
    data[0x34..0x38].copy_from_slice(&0x78u32.to_le_bytes()); // map_off
    data[0x70..0x74].copy_from_slice(&0x100u32.to_le_bytes()); // container_size
    data[0x74..0x78].copy_from_slice(&0u32.to_le_bytes()); // header_offset
    data[0x78..0x7c].copy_from_slice(&0xffff_ffffu32.to_le_bytes()); // map_n
    data
}

#[test]
fn dex_v41_map_count_oom_rejected() {
    let data = v41_bad_map_count_input();
    let mut failures = Vec::new();
    let mut is_err = false;
    run_and_collect(&mut failures, "v41-map-count", || {
        is_err = Dex::parse_container(&data).is_err();
    });
    assert_no_panics("Dex v41 map count bound", &failures, 1);
    assert!(is_err, "map count 0xffff_ffff must return Err");
}

#[test]
fn elf_header_fuzz() {
    let mut failures = Vec::new();
    let mut checked = 0usize;
    let seeds = [0x0102_0304u64];
    let base: Vec<u8> = {
        let mut v = vec![0u8; 64];
        v[0..4].copy_from_slice(b"\x7fELF");
        v[4] = 2;
        v[5] = 1;
        v[18] = 62;
        v
    };
    assert!(parse_elf_header(&base).is_ok());
    each_mutant("elf", &base, &seeds, 30, &mut |label, data| {
        checked += 1;
        run_and_collect(&mut failures, label, || {
            let _ = parse_elf_header(data);
        });
    });
    assert_no_panics("parse_elf_header fuzz", &failures, checked);
}

#[test]
fn apk_load_fuzz_mutated_archives() {
    let mut failures = Vec::new();
    let mut checked = 0usize;
    let seeds = [0x0f0f_0f0fu64];
    let mut rng = Lcg::new(0xfeed_beef);
    let tmp = std::env::temp_dir().join(format!("minidex-m7-fuzz-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("create temp dir");

    for apk in ["demo.apk", "m3.apk", "m5.apk", "m6_theme.apk"] {
        let base = read_fixture(apk);
        let mut inputs: Vec<Vec<u8>> = vec![
            vec![],
            b"PK\x03\x04".to_vec(),
            b"not a zip archive".to_vec(),
            base[..base.len() / 2].to_vec(),
        ];
        for &seed in &seeds {
            let mut r = Lcg::new(seed);
            for _ in 0..10 {
                inputs.push(mutate(&base, &mut r));
            }
        }
        for i in 0..6 {
            let n = 1 + rng.below(512);
            inputs.push((0..n).map(|_| rng.byte()).collect());
            let _ = i;
        }
        for (i, bytes) in inputs.iter().enumerate() {
            let path = tmp.join(format!("{apk}-{i}.apk"));
            std::fs::write(&path, bytes).expect("write mutant apk");
            checked += 1;
            run_and_collect(&mut failures, &format!("{apk}:{i}"), || {
                if let Ok(a) = Apk::load(&path) {
                    let _ = a.assets();
                    let _ = a.native_libs();
                    let _ = a.has_entry("AndroidManifest.xml");
                }
            });
            let _ = std::fs::remove_file(&path);
        }
    }
    let _ = std::fs::remove_dir_all(&tmp);
    assert_no_panics("Apk::load fuzz", &failures, checked);
}
