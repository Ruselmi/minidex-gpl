// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::dex::Dex;
use minidex_runtime::vm::Vm;

// Fixture source: tests/java_src/vminterfaces/VmInterfaces.java
// Expected output is the stdout of the same fixture run on a JVM:
//   javac --release 8 -encoding UTF-8 -d classes tests/java_src/vminterfaces/VmInterfaces.java
//   java -cp classes VmInterfaces
//   jar cf fixture.jar -C classes .
//   java -Dcom.android.tools.r8.dexContainerExperiment=true \
//     -cp "C:\Users\rusel\.capy\work\build-tools\android-37.0\lib\d8.jar" \
//     com.android.tools.r8.D8 --min-api 37 --output dex fixture.jar
const EXPECTED: &str = "\
circle instanceof Shape:true
circle instanceof Drawable:true
circle instanceof Named:true
circle instanceof Base:true
circle instanceof Square:false
circle instanceof Other:false
circle instanceof Object:true
circle class:Circle
circle cast ok:shape:0
square instanceof Shape:true
square instanceof Drawable:false
square instanceof Named:false
square instanceof Base:true
square instanceof Square:true
square instanceof Other:false
square instanceof Object:true
square class:Square
square cast ok:shape:4
rect instanceof Shape:true
rect instanceof Drawable:true
rect instanceof Named:true
rect instanceof Base:true
rect instanceof Square:true
rect instanceof Other:false
rect instanceof Object:true
rect class:Rect
rect cast ok:shape:4
other instanceof Shape:false
other instanceof Drawable:false
other instanceof Named:false
other instanceof Base:false
other instanceof Square:false
other instanceof Other:true
other instanceof Object:true
other class:Other
other cast caught:java.lang.ClassCastException
circle draw:draw:shape:0:circle
circle label:shape:0
rect draw:draw:shape:4:rect
rect label:shape:4
square label:shape:4
base val:7:base
isInstance Shape:true:false
isAssignableFrom:true:true:true:true:true
bad draw caught:java.lang.ClassCastException
bad other caught:java.lang.ClassCastException
";

fn load_fixture() -> Vec<u8> {
    std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/vminterfaces.dex"
    ))
    .unwrap()
}

fn run_main() -> String {
    let dexes = Dex::parse_container(&load_fixture()).unwrap();
    let mut out: Vec<u8> = Vec::new();
    {
        let mut vm = Vm::new(dexes, &mut out);
        vm.run_main("LVmInterfaces;").unwrap();
    }
    String::from_utf8(out).unwrap()
}

#[test]
fn interface_type_tests_and_default_methods_match_jvm() {
    assert_eq!(run_main(), EXPECTED);
}
