// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::dex::Dex;
use minidex_runtime::vm::{Value, Vm};

fn read_fixture(name: &str) -> Vec<u8> {
    std::fs::read(format!(
        "{}/tests/fixtures/{name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
}

fn vmfix_output() -> (String, minidex_runtime::vm::CacheStats) {
    let dexes = Dex::parse_container(&read_fixture("vmfix.dex")).unwrap();
    let mut out: Vec<u8> = Vec::new();
    let stats;
    {
        let mut vm = Vm::new(dexes, &mut out);
        vm.run_main("LVmFix;").unwrap();
        stats = vm.cache_stats();
    }
    (String::from_utf8(out).unwrap(), stats)
}

#[test]
fn repeated_calls_hit_resolution_caches() {
    let dexes = Dex::parse_container(&read_fixture("vmfix.dex")).unwrap();
    let mut out: Vec<u8> = Vec::new();
    {
        let mut vm = Vm::new(dexes, &mut out);
        let first = vm
            .call_method("LVmFix;", "nullString", "()Ljava/lang/String;", &[])
            .unwrap();
        let first_repr = format!("{first:?}");
        for _ in 1..3000 {
            let r = vm
                .call_method("LVmFix;", "nullString", "()Ljava/lang/String;", &[])
                .unwrap();
            assert_eq!(format!("{r:?}"), first_repr);
        }
        let stats = vm.cache_stats();
        assert_eq!(stats.method_misses, 1, "{stats:?}");
        assert_eq!(stats.method_hits, 2999, "{stats:?}");
        assert_eq!(stats.class_misses, 1, "{stats:?}");
        assert!(stats.class_hits >= 1, "{stats:?}");
    }
    assert!(out.is_empty());
}

#[test]
fn repeated_calls_with_many_methods_reuse_class_cache() {
    let dexes = Dex::parse_container(&read_fixture("vmfix.dex")).unwrap();
    let mut out: Vec<u8> = Vec::new();
    {
        let mut vm = Vm::new(dexes, &mut out);
        vm.call_method(
            "LVmFix;",
            "note",
            "(Ljava/lang/String;I)I",
            &[Value::Null, Value::Int(1)],
        )
        .unwrap();
        for i in 0..500 {
            let r = vm
                .call_method(
                    "LVmFix;",
                    "note",
                    "(Ljava/lang/String;I)I",
                    &[Value::Null, Value::Int(i)],
                )
                .unwrap();
            assert!(matches!(r, Some(Value::Int(v)) if v == i));
        }
        let stats = vm.cache_stats();
        assert!(stats.method_hits >= 500, "{stats:?}");
        assert!(stats.class_hits >= 1, "{stats:?}");
        assert!(stats.class_misses <= stats.class_hits, "{stats:?}");
    }
}

#[test]
fn main_run_populates_field_and_method_caches_repeatably() {
    let (out1, stats1) = vmfix_output();
    let (out2, stats2) = vmfix_output();
    assert_eq!(out1, out2);
    assert!(out1.contains("subVal=9"));
    assert!(stats1.method_hits > 0, "{stats1:?}");
    assert!(stats1.field_hits > 0, "{stats1:?}");
    assert!(stats1.class_hits > 0, "{stats1:?}");
    assert_eq!(stats1, stats2);
}

#[test]
fn multidex_resolution_repeatable_with_cache() {
    let mut dexes = Dex::parse_container(&read_fixture("multidex_main.dex")).unwrap();
    dexes.extend(Dex::parse_container(&read_fixture("multidex_helper.dex")).unwrap());
    assert_eq!(dexes.len(), 2);
    let mut out: Vec<u8> = Vec::new();
    {
        let mut vm = Vm::new(dexes, &mut out);
        vm.run_main("LMain;").unwrap();
        let stats = vm.cache_stats();
        assert!(stats.class_hits > 0, "{stats:?}");
        assert!(stats.method_misses > 0, "{stats:?}");
    }
    assert_eq!(String::from_utf8(out).unwrap(), "helper=42\n");
}
