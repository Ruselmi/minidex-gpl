// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::android::STUB_DEX;
use minidex_runtime::dex::Dex;
use minidex_runtime::vm::Vm;

// Fixture source: tests/java_src/m4_parcel/M4Parcel.java
// Expected output captured from the JVM:
//   javac --release 8 -encoding UTF-8 -cp framework/android_stubs.jar \
//     -d build/m4_classes tests/java_src/m4_parcel/M4Parcel.java
//   java -cp "build/m4_classes;framework/android_stubs.jar" M4Parcel
// Build:
//   jar cf build/m4_fixture.jar -C build/m4_classes .
//   java -Dcom.android.tools.r8.dexContainerExperiment=true \
//     -cp "C:\Users\rusel\.capy\work\build-tools\android-37.0\lib\d8.jar" \
//     com.android.tools.r8.D8 --min-api 37 --output build/m4_fixture_dex build/m4_fixture.jar
//   cp build/m4_fixture_dex/classes.dex tests/fixtures/m4_parcel.dex
fn run_demo() -> String {
    let mut dexes = Dex::parse_container(STUB_DEX).expect("parse stub dex");
    let fixture = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/m4_parcel.dex"
    ))
    .unwrap();
    dexes.extend(Dex::parse_container(&fixture).expect("parse fixture dex"));
    let mut out: Vec<u8> = Vec::new();
    {
        let mut vm = Vm::new(dexes, &mut out);
        vm.run_main("LM4Parcel;").expect("run M4Parcel");
    }
    String::from_utf8(out).unwrap()
}

#[test]
fn m4_parcel_matches_jvm() {
    let expected = r###"size:212
pos:212
int:-123456789,2147483647
long:9876543210123,-1
str:hello parcel
nullstr:null
utf:7:233:10003
empty:0
bool:true,false
float:3.5,-0.25
double:2.718281828459045
byte:-2
bytes:4:1:4
nullbytes:null
ints:3:10:-20:30
longs:1099511627776:-5
floats:1.5:-2.25
doubles:0.5:1.25
bools:true:false:true
strs:3:a:null:bc
avail:0
marshalled:32
unmarshalled:32:42:marshalled:true
append:28:marshalled
pool:true:0:0
parcelable:7:widget
nullparcelable:null
parr:2:one:2
strlist:3:x:null:yz
bundle:v:5
iface:true:true:m4.IEcho
echo:16
desc:echo-binder:7
rawtransact:true:31
unknown:false
binder:true:true:true
alive:true:true
"###;
    assert_eq!(run_demo(), expected);
}
