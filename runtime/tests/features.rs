// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::dex::Dex;
use minidex_runtime::vm::Vm;

fn run(fixture: &str, class: &str) -> String {
    let bytes = std::fs::read(format!(
        "{}/tests/fixtures/{}",
        env!("CARGO_MANIFEST_DIR"),
        fixture
    ))
    .unwrap();
    let dexes = Dex::parse_container(&bytes).unwrap();
    let mut out: Vec<u8> = Vec::new();
    {
        let mut vm = Vm::new(dexes, &mut out);
        vm.run_main(class).unwrap();
    }
    String::from_utf8(out).unwrap()
}

#[test]
fn strings_and_string_builder() {
    assert_eq!(
        run("strings.dex", "Strings"),
        "value=42!\n6\nc\nbcd\nabcdef-xyz\ntrue\ntrue\n123\nfalse\n"
    );
}

#[test]
fn exceptions_and_try_catch_handlers() {
    assert_eq!(
        run("exceptions.dex", "Exceptions"),
        "negative\n10\ndivzero\n"
    );
}

#[test]
fn virtual_dispatch_uses_receiver_class() {
    assert_eq!(run("inherit.dex", "Inherit"), "2\n2\n");
}

#[test]
fn invokedynamic_string_concat() {
    assert_eq!(run("concat.dex", "Concat"), "hello android 17 #3\n");
}

#[test]
fn gc_breaks_reference_cycles() {
    // Run in a dedicated thread so the per-thread object registry starts empty
    // even if the test harness reuses or shares its worker thread.
    let (output, live) = std::thread::spawn(|| {
        use minidex_runtime::vm::live_objects;
        let bytes = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/gc.dex"
        ))
        .unwrap();
        let dexes = Dex::parse_container(&bytes).unwrap();
        let mut out: Vec<u8> = Vec::new();
        let live = {
            let mut vm = Vm::new(dexes, &mut out);
            vm.run_main("Gc").unwrap();
            live_objects()
        };
        (String::from_utf8(out).unwrap(), live)
    })
    .join()
    .unwrap();
    assert_eq!(output, "done\n");
    // `keep` (array) + its String element must survive; the two self-cycles must not.
    assert_eq!(live, 2);
}

#[test]
fn green_threads_start_yield_join() {
    assert_eq!(
        run("threads.dex", "Threads"),
        "main 0\nmain 0\nworker 1\nworker 2\nworker 3\ndone 3\n"
    );
}

#[test]
fn synchronized_blocks_use_monitors() {
    assert_eq!(run("sync.dex", "Sync"), "100\n");
}
