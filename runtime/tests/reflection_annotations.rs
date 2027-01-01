// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::dex::Dex;
use minidex_runtime::vm::Vm;

// Honest no-op semantics: the runtime does not model annotations, so even
// members carrying a RUNTIME-retained annotation report none. The same fixture
// on a JVM prints present=true, ann=nonnull, decl=1, all=1 for every line.
//
// Build:
//   javac --release 8 -d classes tests/java_src/reflection/AnnotationDemo.java
//   jar cf annotations.jar -C classes .
//   java -Dcom.android.tools.r8.dexContainerExperiment=true \
//     -cp <d8.jar> com.android.tools.r8.D8 --min-api 37 --output dex annotations.jar
//   cp dex/classes.dex tests/fixtures/annotations.dex
fn run_demo() -> String {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/annotations.dex"
    ))
    .unwrap();
    let dexes = Dex::parse_container(&bytes).unwrap();
    let mut out: Vec<u8> = Vec::new();
    {
        let mut vm = Vm::new(dexes, &mut out);
        vm.run_main("LAnnotationDemo;").expect("run AnnotationDemo");
    }
    String::from_utf8(out).unwrap()
}

#[test]
fn annotation_reflection_is_noop() {
    let expected = "\
class present=false ann=null decl=0 all=0
method present=false ann=null decl=0 all=0
field present=false ann=null decl=0 all=0
ctor present=false ann=null decl=0 all=0
";
    assert_eq!(run_demo(), expected);
}
