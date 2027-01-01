// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::dex::{ClassInfo, Dex};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Instant;

const PLATFORM_DEX_REL: [&str; 2] = [
    "../../out/image17/system/framework/classes.dex",
    "../out/image17/system/framework/classes.dex",
];

const CLASSES: [&str; 5] = [
    "Landroid/app/Activity;",
    "Landroid/os/Handler;",
    "Landroid/content/Context;",
    "Landroid/view/View;",
    "Landroid/util/Log;",
];

const METHODS: [(&str, &str, &str); 4] = [
    ("Landroid/app/Activity;", "onCreate", "(Landroid/os/Bundle;)V"),
    ("Landroid/view/View;", "findViewById", "(I)Landroid/view/View;"),
    ("Landroid/util/Log;", "i", "(Ljava/lang/String;Ljava/lang/String;)I"),
    ("Landroid/content/Context;", "getPackageName", "()Ljava/lang/String;"),
];

fn platform_dex_path() -> Option<PathBuf> {
    PLATFORM_DEX_REL
        .iter()
        .map(|rel| {
            let mut p = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
            p.push(rel);
            p
        })
        .find(|p| p.exists())
}

fn container_entry_offsets(container: &[u8]) -> Vec<usize> {
    let u32_at = |o: usize| u32::from_le_bytes(container[o..o + 4].try_into().unwrap()) as usize;
    let container_size = u32_at(0x70);
    let mut offsets = Vec::new();
    let mut off = 0usize;
    while off < container_size {
        offsets.push(off);
        off += u32_at(off + 0x20);
    }
    offsets
}

/// D8 v041 containers address all tables (shared string ids/data included) in
/// container coordinates. `Dex::parse_container` slices each logical entry but
/// keeps those container-absolute offsets, so rebase over a full-container
/// buffer carrying the entry's own header before walking it with `Dex`.
fn dex_view(container: &[u8], entry: &Dex) -> Dex {
    let mut data = container.to_vec();
    data[..0x78].copy_from_slice(&entry.data[..0x78]);
    Dex {
        data,
        version: entry.version,
    }
}

struct PlatformIndex {
    class_locs: HashMap<String, (usize, u32)>,
}

impl PlatformIndex {
    fn build(container: &[u8], dexes: &[Dex]) -> PlatformIndex {
        let mut class_locs = HashMap::new();
        for (i, entry) in dexes.iter().enumerate() {
            let view = dex_view(container, entry);
            for ci in 0..view.class_def_count() {
                let name = view.class_at(ci).descriptor;
                class_locs.entry(name).or_insert((i, ci));
            }
        }
        PlatformIndex { class_locs }
    }

    fn class<'a>(
        &self,
        container: &[u8],
        dexes: &'a [Dex],
        descriptor: &str,
    ) -> Option<(Dex, &'a Dex, ClassInfo)> {
        let &(i, ci) = self.class_locs.get(descriptor)?;
        let view = dex_view(container, &dexes[i]);
        let info = view.class_at(ci);
        Some((view, &dexes[i], info))
    }

    fn method_key(
        &self,
        container: &[u8],
        dexes: &[Dex],
        class: &str,
        name: &str,
        proto: &str,
    ) -> Option<String> {
        let (view, _, info) = self.class(container, dexes, class)?;
        let m = view.find_method_in(&info, name, proto)?;
        Some(view.method_key(m.method_idx))
    }
}

#[test]
fn platform_dex_container_smoke() {
    let Some(path) = platform_dex_path() else {
        eprintln!("skipping platform DEX smoke test: platform classes.dex not found");
        return;
    };
    eprintln!("platform dex: {}", path.display());

    let t_read = Instant::now();
    let bytes = std::fs::read(&path).unwrap();
    let read_time = t_read.elapsed();

    let t_parse = Instant::now();
    let dexes = Dex::parse_container(&bytes).unwrap();
    let parse_time = t_parse.elapsed();
    let total_bytes: usize = dexes.iter().map(|d| d.data.len()).sum();
    eprintln!(
        "read {} bytes in {:?}; parsed {} logical DEX ({} bytes) in {:?}",
        bytes.len(),
        read_time,
        dexes.len(),
        total_bytes,
        parse_time
    );

    assert_eq!(dexes.len(), 9, "expected 9 logical DEX files");
    for (i, dex) in dexes.iter().enumerate() {
        assert_eq!(dex.version, 41, "logical DEX {i} has version {}", dex.version);
        eprintln!(
            "dex[{i}]: bytes={} strings={} types={} protos={} fields={} methods={} classes={}",
            dex.data.len(),
            dex.string_count(),
            dex.type_count(),
            dex.proto_count(),
            dex.field_count(),
            dex.method_count(),
            dex.class_def_count()
        );
    }

    let offsets = container_entry_offsets(&bytes);
    assert_eq!(offsets.len(), 9, "expected 9 container entry headers");

    let t_index = Instant::now();
    let index = PlatformIndex::build(&bytes, &dexes);
    let index_time = t_index.elapsed();
    eprintln!(
        "indexed {} classes ({} unique descriptors) in {:?}",
        index.class_locs.len(),
        index.class_locs.len(),
        index_time
    );
    assert_eq!(index.class_locs.len(), 66776, "expected 66776 total classes");

    for class in CLASSES {
        let (_view, _entry, info) = index
            .class(&bytes, &dexes, class)
            .unwrap_or_else(|| panic!("missing platform class {class}"));
        eprintln!(
            "{class}: found with {} methods, superclass {:?}",
            info.methods().count(),
            info.superclass
        );
    }

    for (class, name, proto) in METHODS {
        let key = index
            .method_key(&bytes, &dexes, class, name, proto)
            .unwrap_or_else(|| panic!("missing method {class}->{name}{proto}"));
        eprintln!("method {key}");
        assert_eq!(key, format!("{class}->{name}{proto}"));
    }
}
