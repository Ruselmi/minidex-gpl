// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::dex::Dex;
use minidex_runtime::vm::Vm;

// Fixture source: tests/java_src/vmfix/VmFix.java
// Expected output is the stdout of the same fixture run on a JVM:
//   javac --release 8 -encoding UTF-8 -d classes tests/java_src/vmfix/VmFix.java
//   java -cp classes VmFix
const EXPECTED: &str = "\
== static-fields
init:Base
init:Sub:7
subVal=9
baseVal=7
baseSideEffect=21
init:TagHolder
tag=tag-ok
counter=42
init:Bump
bump=6
== instance-defaults
s=null
o=null
l=0
d=0.0
f=0.0
i=0
z=false
c=0
b=0
arrNull=true
== arraycopy
dst=0,1,2
overlap=1,1,2,3,4
objs=x,y
caught-aioobe-len
caught-aioobe-src
caught-aioobe-neg
caught-npe-src
caught-npe-dst
== string
equals-null-empty=false
equals-null-nonempty=false
equals-other-empty=false
equals-builder=false
equals-string=true
indexOf-b=3
indexOf-eacute=4
indexOf-missing=-1
indexOf-empty=0
indexOf-from=3
lastIndexOf-b=3
lastIndexOf-eacute=4
lastIndexOf-a=0
lastIndexOf-missing=-1
lastIndexOf-from=0
substring-after-emoji=3:98,233,33
caught-npe-indexof
== null-receivers
caught-npe-length
caught-npe-equals
caught-npe-arraylength
caught-aioobe-aget
caught-aioobe-aput
";

fn vm_output() -> String {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/vmfix.dex"
    ))
    .unwrap();
    let dexes = Dex::parse_container(&bytes).unwrap();
    let mut out: Vec<u8> = Vec::new();
    {
        let mut vm = Vm::new(dexes, &mut out);
        vm.run_main("LVmFix;").unwrap();
    }
    String::from_utf8(out).unwrap()
}

fn has_line(output: &str, line: &str) -> bool {
    output.lines().any(|l| l == line)
}

fn assert_lines(output: &str, expected: &[&str]) {
    for line in expected {
        assert!(
            has_line(output, line),
            "missing expected line {line:?}\nfull VM output:\n{output}"
        );
    }
}

#[test]
fn vmfix_matches_jvm() {
    assert_eq!(vm_output(), EXPECTED);
}

#[test]
fn static_field_access_runs_class_initializer() {
    let output = vm_output();
    assert_lines(
        &output,
        &[
            "subVal=9",
            "baseVal=7",
            "baseSideEffect=21",
            "tag=tag-ok",
            "counter=42",
            "bump=6",
        ],
    );
    assert!(
        !has_line(&output, "tag=null"),
        "uninitialized static String field read as null:\n{output}"
    );
}

#[test]
fn superclass_initializer_runs_before_subclass() {
    let output = vm_output();
    let lines: Vec<&str> = output.lines().collect();
    let base = lines.iter().position(|l| *l == "init:Base");
    let sub = lines.iter().position(|l| *l == "init:Sub:7");
    assert!(base.is_some(), "Base <clinit> never ran:\n{output}");
    assert!(sub.is_some(), "Sub <clinit> never ran:\n{output}");
    assert!(
        base.unwrap() < sub.unwrap(),
        "superclass <clinit> must run before subclass:\n{output}"
    );
}

#[test]
fn unset_instance_fields_use_type_defaults() {
    let output = vm_output();
    assert_lines(
        &output,
        &[
            "s=null",
            "o=null",
            "l=0",
            "d=0.0",
            "f=0.0",
            "i=0",
            "z=false",
            "c=0",
            "b=0",
            "arrNull=true",
        ],
    );
}

#[test]
fn arraycopy_copies_and_throws_java_exceptions() {
    let output = vm_output();
    assert_lines(
        &output,
        &[
            "dst=0,1,2",
            "overlap=1,1,2,3,4",
            "objs=x,y",
            "caught-aioobe-len",
            "caught-aioobe-src",
            "caught-aioobe-neg",
            "caught-npe-src",
            "caught-npe-dst",
        ],
    );
    for unwanted in [
        "no-throw-len",
        "no-throw-src",
        "no-throw-neg",
        "no-throw-src-null",
        "no-throw-dst-null",
    ] {
        assert!(
            !has_line(&output, unwanted),
            "unexpected {unwanted} in output:\n{output}"
        );
    }
}

#[test]
fn string_equals_and_utf16_index_operations() {
    let output = vm_output();
    assert_lines(
        &output,
        &[
            "equals-null-empty=false",
            "equals-null-nonempty=false",
            "equals-other-empty=false",
            "equals-builder=false",
            "equals-string=true",
            "indexOf-b=3",
            "indexOf-eacute=4",
            "indexOf-missing=-1",
            "indexOf-empty=0",
            "indexOf-from=3",
            "lastIndexOf-b=3",
            "lastIndexOf-eacute=4",
            "lastIndexOf-a=0",
            "lastIndexOf-missing=-1",
            "lastIndexOf-from=0",
            "substring-after-emoji=3:98,233,33",
            "caught-npe-indexof",
        ],
    );
}

#[test]
fn null_receiver_and_array_bounds_throw_catchable_exceptions() {
    let output = vm_output();
    assert_lines(
        &output,
        &[
            "caught-npe-length",
            "caught-npe-equals",
            "caught-npe-arraylength",
            "caught-aioobe-aget",
            "caught-aioobe-aput",
        ],
    );
    for unwanted in [
        "no-throw-length",
        "no-throw-equals",
        "no-throw-arraylength",
        "no-throw-aget",
        "no-throw-aput",
    ] {
        assert!(
            !has_line(&output, unwanted),
            "unexpected {unwanted} in output:\n{output}"
        );
    }
}
