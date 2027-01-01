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
fn regex_pattern_matcher_matches_jvm() {
    let expected = r#"patt=a+b
matches=true
grp0=aaab s=0 e=4
m2=false
gmatches=true gc=2
g0=abc-123 g1=<abc> g2=<123>
s1=0 e1=3 s2=4 e2=7
um=true u1=<a> u2=null
us1=0 us2=-1 ue2=-1
nc=true ncg=1 nc1=c
f1 g=0 [1,3:12][4,7:345][8,9:6] done
f2 g=0 [0,3:abc][8,11:ghi] done
f3 g=0 [0,1:a] done
f4 g=0 [0,0:][1,4:aaa][4,4:][5,5:] done
f5 g=0  done
f6 g=0 [0,0:][1,1:][2,2:] done
rf1=true 11 1-3
rf2=true 22
rr1=true 11 1
rr2=true 999 2
mf=false
no-group
no-start
group-oob
pm1=true
pm2=false
pm3=true
dotall=true
ci1=true
ci2=true
ci3=true Xx
ml1=true 2
ml2=false
ml3=true 0-1
lit1=true
lit2=false
com1=true
flagmix=true
patflag=a+
quote=\Qa.b[c]\E
quote2=\Qx\E\\E\Qy\E
qmatch=true
qmatch2=false
ps1 n=3 [<a>|<b>|<c>]
ps2 n=2 [<a>|<b;c>]
ps3 n=3 [<a>|<b>|<c>]
ps4 n=3 [<b>|<>|<:and:f>]
ps5 n=5 [<b>|<>|<:and:f>|<>|<>]
ps6 n=1 [<>]
sm1=true
sm2=false
sm3=false
ra1=a#b#c#
ra2=123/abc
ra3=$5
ra4=[a][b]
ra5=--
ra6=a!b
ra7=abbc
rf1=a#b2c3
rf2=123/abc
rf3=abc
rf4=-
bad-group
bad-pattern
bad-pattern2
bad-str-pattern
null-pattern
null-quote
null-matcher
null-matches
null-replaceall
null-split
"#;
    assert_eq!(run("regex_lite.dex", "RegexLite"), expected);
}
