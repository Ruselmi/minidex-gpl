// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::dex::Dex;
use std::path::PathBuf;

const PLATFORM_DEX_REL: [&str; 2] = [
    "../../out/image17/system/framework/classes.dex",
    "../out/image17/system/framework/classes.dex",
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

#[test]
fn platform_container_entries_are_self_contained() {
    let Some(path) = platform_dex_path() else {
        eprintln!("skipping platform container test: classes.dex not found");
        return;
    };
    let bytes = std::fs::read(&path).unwrap();
    let dexes = Dex::parse_container(&bytes).unwrap();
    assert_eq!(dexes.len(), 9);
    assert_eq!(
        dexes.iter().map(|d| d.class_def_count()).sum::<u32>(),
        66776
    );
    for (i, dex) in dexes.iter().enumerate() {
        // Every logical DEX must resolve its own class table without a full
        // container buffer overlay.
        let first = dex.class_at(0);
        assert!(!first.descriptor.is_empty(), "dex {i} class 0 has no descriptor");
        for ci in 0..dex.class_def_count() {
            let cls = dex.class_at(ci);
            assert!(
                cls.descriptor.starts_with('L') || cls.descriptor.starts_with('['),
                "dex {i} class {ci} has bad descriptor {:?}",
                cls.descriptor
            );
        }
    }
}

#[test]
fn platform_container_finds_activity_and_methods() {
    let Some(path) = platform_dex_path() else {
        eprintln!("skipping platform container test: classes.dex not found");
        return;
    };
    let bytes = std::fs::read(&path).unwrap();
    let dexes = Dex::parse_container(&bytes).unwrap();

    let mut found = None;
    for (i, dex) in dexes.iter().enumerate() {
        for ci in 0..dex.class_def_count() {
            if dex.class_at(ci).descriptor == "Landroid/app/Activity;" {
                found = Some((i, ci));
                break;
            }
        }
        if found.is_some() {
            break;
        }
    }
    let (i, ci) = found.expect("Landroid/app/Activity; missing from container");
    let dex = &dexes[i];
    let activity = dex.class_at(ci);
    assert_eq!(activity.superclass.as_deref(), Some("Landroid/view/ContextThemeWrapper;"));
    assert!(dex.find_class("Landroid/app/Activity;").is_some());
    let on_create = dex
        .find_method_in(&activity, "onCreate", "(Landroid/os/Bundle;)V")
        .expect("Activity.onCreate missing");
    assert_eq!(
        dex.method_key(on_create.method_idx),
        "Landroid/app/Activity;->onCreate(Landroid/os/Bundle;)V"
    );

    let log_i = dexes
        .iter()
        .filter_map(|d| {
            let c = d.find_class("Landroid/util/Log;")?;
            let m = d.find_method_in(&c, "i", "(Ljava/lang/String;Ljava/lang/String;)I")?;
            Some(d.method_key(m.method_idx))
        })
        .next()
        .expect("Log.i missing");
    assert_eq!(log_i, "Landroid/util/Log;->i(Ljava/lang/String;Ljava/lang/String;)I");

    // Methods in every logical DEX (including entries whose offsets needed
    // rebasing) must decode through the rebased code_off stream.
    for (i, dex) in dexes.iter().enumerate() {
        let mut decoded = 0;
        for ci in 0..dex.class_def_count() {
            let cls = dex.class_at(ci);
            for m in cls.methods() {
                if m.code_off != 0 {
                    let code = dex.code(m.code_off).unwrap_or_else(|| {
                        panic!(
                            "dex {i}: {}->{} code_off {:#x} failed to decode",
                            cls.descriptor,
                            dex.method_name(m.method_idx),
                            m.code_off
                        )
                    });
                    assert!(!code.insns.is_empty());
                    decoded += 1;
                    if decoded >= 20 {
                        break;
                    }
                }
            }
            if decoded >= 20 {
                break;
            }
        }
        assert!(decoded > 0, "dex {i} decoded no code items");
    }
}
