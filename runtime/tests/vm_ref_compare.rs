// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::dex::Dex;
use minidex_runtime::vm::{Value, Vm};

// Fixture source: tests/java_src/vmref/VmRef.java
// Expected output is the stdout of the same fixture run on a JVM:
//   javac --release 8 -encoding UTF-8 -d classes tests/java_src/vmref/VmRef.java
//   java -cp classes VmRef
const EXPECTED: &str = "\
== string-identity
lit==lit2:true
lit==made:false
made==made2:false
lit!=made:true
lit.equals(made):true
dyn==dyn2:false
dyn.equals(dyn2):true
== null-equality
n1==null:true
n1!=null:false
n1==n2:true
n1!=n2:false
n1==s:false
s==null:false
s!=null:true
null==null:true
== array-identity
a==b:false
a==c:true
a!=b:true
a!=c:false
oa0==a:true
oa0==b:false
oa1==b:true
ob==sa:true
== object-identity
x==y:true
x==z:false
x!=z:true
nul==null:true
x==null:false
== int-boolean
i==j:true
i==k:false
i!=k:true
i<k:true
t==f:false
t!=f:true
t==(i==j):true
f==(i==k):true
if-t
if-not-f
if-computed
== long
big==0:false
big!=0:true
zero==0:true
zero!=0:false
big==(1L<<40):true
big!=zero:true
if-big
if-zero
if-neg
";

fn load_fixture() -> Vec<u8> {
    std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/vmref.dex"
    ))
    .unwrap()
}

fn run_main() -> String {
    let dexes = Dex::parse_container(&load_fixture()).unwrap();
    let mut out: Vec<u8> = Vec::new();
    {
        let mut vm = Vm::new(dexes, &mut out);
        vm.run_main("LVmRef;").unwrap();
    }
    String::from_utf8(out).unwrap()
}

fn call_host(method: &str, args: &[Value]) -> (Result<Option<Value>, String>, String) {
    let dexes = Dex::parse_container(&load_fixture()).unwrap();
    let mut out: Vec<u8> = Vec::new();
    let res;
    {
        let mut vm = Vm::new(dexes, &mut out);
        res = vm
            .call_method("LVmRef;", method, "()V", args)
            .map_err(|e| e.to_string());
    }
    (res, String::from_utf8(out).unwrap())
}

#[test]
fn reference_comparisons_match_jvm() {
    assert_eq!(run_main(), EXPECTED);
}

#[test]
fn host_call_returns_value_and_propagates_exception() {
    let dexes = Dex::parse_container(&load_fixture()).unwrap();
    let mut out: Vec<u8> = Vec::new();
    let mut vm = Vm::new(dexes, &mut out);
    let ret = vm
        .call_method(
            "LVmRef;",
            "hostAdd",
            "(II)I",
            &[Value::Int(20), Value::Int(22)],
        )
        .unwrap();
    match ret {
        Some(Value::Int(v)) => assert_eq!(v, 42),
        other => panic!("unexpected return {other:?}"),
    }
    let err = vm
        .call_method("LVmRef;", "hostThrow", "()V", &[])
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("uncaught exception") && err.contains("RuntimeException"),
        "unexpected error: {err}"
    );
}

#[test]
fn host_call_runs_worker_after_host_method_returns() {
    let (res, out) = call_host("hostStartOnly", &[]);
    res.unwrap();
    assert!(out.contains("worker-ran"), "worker did not run: {out:?}");
    assert!(out.contains("host-after-start"), "missing host output: {out:?}");
}

#[test]
fn host_call_join_drains_worker_without_hanging() {
    let (res, out) = call_host("hostStartJoin", &[]);
    res.unwrap();
    assert_eq!(out, "worker-begin\nworker-end\nhost-joined\n");
}
