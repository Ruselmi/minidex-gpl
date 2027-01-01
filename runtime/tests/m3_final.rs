// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::android::STUB_DEX;
use minidex_runtime::apk::Apk;
use minidex_runtime::dex::Dex;
use minidex_runtime::vm::Vm;
use std::path::Path;

// Fixture source: tests/java_src/m3_final/M3Final.java
// Build:
//   javac --release 8 -encoding UTF-8 -cp framework/android_stubs.jar \
//     -d build/m3_final_classes tests/java_src/m3_final/M3Final.java
//   java -cp "build/m3_final_classes;framework/android_stubs.jar" M3Final
//   (cd build/m3_final_classes && jar cf ../m3_final.jar .)
//   java -Dcom.android.tools.r8.dexContainerExperiment=true \
//     -cp "C:\Users\rusel\.capy\work\build-tools\android-37.0\lib\d8.jar" \
//     com.android.tools.r8.D8 --min-api 37 --output build/m3_final_dex build/m3_final.jar
//   cp build/m3_final_dex/classes.dex tests/fixtures/m3_final.dex
fn run_fixture(with_apk: bool) -> String {
    let mut dexes = Dex::parse_container(STUB_DEX).expect("parse stub dex");
    let fixture = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/m3_final.dex"
    ))
    .expect("read fixture dex");
    dexes.extend(Dex::parse_container(&fixture).expect("parse fixture dex"));
    let apk = if with_apk {
        let path = Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/layout_demo.apk"
        ));
        Some(Apk::load(path).expect("load layout_demo.apk"))
    } else {
        None
    };
    let resources = apk
        .as_ref()
        .and_then(|a| a.read("resources.arsc").ok())
        .and_then(|bytes| minidex_runtime::res::parse_arsc(&bytes).ok());
    let mut out: Vec<u8> = Vec::new();
    {
        let mut vm = Vm::new(dexes, &mut out);
        if let Some(apk) = apk {
            vm.attach_apk(apk);
        }
        if let Some(resources) = resources {
            vm.attach_resources(resources);
        }
        vm.run_main("LM3Final;").expect("run M3Final");
    }
    String::from_utf8(out).unwrap().replace("\r\n", "\n")
}

#[test]
fn m3_final_matches_jvm() {
    let expected = "res=[]\n\
inflate=false child=0\n\
view=none/none\n\
regex=true:abc:123\n\
col=[a, b, c]:7:[y, x]\n\
refl=hi vm\n\
svc=1:2:true\n\
cl=true:true:true\n";
    assert_eq!(run_fixture(false), expected);
}

#[test]
fn m3_final_inflates_apk_layout_and_reads_resources() {
    let expected = "res=[Layout Hello]\n\
inflate=true child=0\n\
view=Layout Hello/Press\n\
regex=true:abc:123\n\
col=[a, b, c]:7:[y, x]\n\
refl=hi vm\n\
svc=1:2:true\n\
cl=true:true:true\n";
    assert_eq!(run_fixture(true), expected);
}
