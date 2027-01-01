// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::dex::Dex;
use minidex_runtime::vm::{live_objects, Vm};

#[test]
fn gc_stress_allocations_and_cycles_are_collected() {
    // Run in a dedicated thread so the per-thread object registry starts empty
    // even if the test harness reuses or shares its worker thread.
    let (output, live_during_run, live_after_drop) = std::thread::spawn(|| {
        let bytes = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/gcstress.dex"
        ))
        .unwrap();
        let dexes = Dex::parse_container(&bytes).unwrap();
        let mut out: Vec<u8> = Vec::new();
        let live_during_run;
        {
            let mut vm = Vm::new(dexes, &mut out);
            vm.run_main("GcStress").unwrap();
            live_during_run = live_objects();
        }
        let output = String::from_utf8(out).unwrap();
        let live_after_drop = live_objects();
        (output, live_during_run, live_after_drop)
    })
    .join()
    .unwrap();
    assert_eq!(
        output,
        "checksum=4242262\nroot=17 17 root-label\narray=31\ntext=static:31\n"
    );
    // Only the three static roots (Node, int[], String) may survive; thousands of
    // temporaries and all reference cycles must be collected by the GC.
    assert!(
        live_during_run <= 8,
        "too many live objects after GC: {live_during_run}"
    );
    assert!(
        live_after_drop <= 8,
        "objects outlived the Vm: {live_after_drop}"
    );
    println!("live_during_run={live_during_run} live_after_drop={live_after_drop}");
}
