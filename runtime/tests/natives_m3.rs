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

// Expected output is the JVM output of tests/java_src/natives_m3/NativesM3.java.
const EXPECTED: &str = "\
load:done
propMissing:true
propDefault:fallback
propDefaultUnused:true
propOs:true
propArch:true
propVersion:true
propVendor:true
propHome:true
propDir:true
propPath:true
propSep:true
lineMatch:true
lineHasNL:true
envFound:true
envMissing:true
idStable:true
idNull:true
rtNonNull:true
rtSame:true
cpuPositive:true
mem:true
rtGc:done
clNonNull:true
clSame:true
resNull:true
loadedClass:NativesM3
cnf:ok
classLoaderStable:true
threadIdPositive:true
threadIdStable:true
threadNamed:true
";

#[test]
fn java_lang_bootstrap_natives_match_jvm() {
    assert_eq!(run("natives_m3.dex", "NativesM3"), EXPECTED);
}
