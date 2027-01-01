// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::android::STUB_DEX;
use minidex_runtime::apk::Apk;
use minidex_runtime::dex::Dex;
use minidex_runtime::vm::Vm;
use std::path::Path;

// Fixture source: tests/java_src/layout_inflater/LayoutInflaterNative.java
// Build:
//   javac --release 8 -encoding UTF-8 -cp framework/android_stubs.jar \
//     -d build/li_classes tests/java_src/layout_inflater/LayoutInflaterNative.java
//   (cd build/li_classes && jar cf ../li.jar .)
//   java -Dcom.android.tools.r8.dexContainerExperiment=true \
//     -cp "C:\Users\rusel\.capy\work\build-tools\android-37.0\lib\d8.jar" \
//     com.android.tools.r8.D8 --min-api 37 --output build/li_dex build/li.jar
//   cp build/li_dex/classes.dex tests/fixtures/layout_inflater.dex
// The layout with the button comes from tests/fixtures/layout_demo.apk
// (LinearLayout root, TextView "Layout Hello", Button "Press").
fn run_fixture() -> String {
    let apk_path = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/layout_demo.apk"
    ));
    let apk = Apk::load(apk_path).expect("load layout_demo.apk");
    let resources = apk
        .read("resources.arsc")
        .ok()
        .and_then(|bytes| minidex_runtime::res::parse_arsc(&bytes).ok());
    let mut dexes = Dex::parse_container(STUB_DEX).expect("parse stub dex");
    let fixture = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/layout_inflater.dex"
    ))
    .expect("read fixture dex");
    dexes.extend(Dex::parse_container(&fixture).expect("parse fixture dex"));
    let mut out: Vec<u8> = Vec::new();
    {
        let mut vm = Vm::new(dexes, &mut out);
        vm.attach_apk(apk);
        if let Some(resources) = resources {
            vm.attach_resources(resources);
        }
        vm.run_main("LLayoutInflaterNative;")
            .expect("run LayoutInflaterNative");
    }
    String::from_utf8(out).unwrap()
}

#[test]
fn layout_inflater_inflate_returns_inflated_view() {
    let actual = run_fixture();
    let expected = "true
false
0
true
true
true
Press
true
Layout Hello
true
1
true
true
2
true
true
true
true
";
    assert_eq!(actual, expected);
}
