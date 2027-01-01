// SPDX-License-Identifier: GPL-3.0-or-later
//! End-to-end M5 fixture: XML layout + resources.arsc (strings, string
//! array, color, dimension), Bitmap/Canvas drawing, ValueAnimator, Handler,
//! reflection, lambda, a custom View with onMeasure/onLayout, and a click
//! listener updating a TextView.
//!
//! Fixture: tests/fixtures/m5.apk (scripts/build_m5_apk.py), sources under
//! tests/java_src/m5/com/example/m5/.
use minidex_runtime::android::AppSession;
use minidex_runtime::measure::measure_nodes;
use minidex_runtime::render::render_text;
use minidex_runtime::surface::{render_rgb, render_surface};
use minidex_runtime::vm::Value;
use std::path::Path;

const ID_ROOT: i32 = 0x7f030000;
const ID_LABEL: i32 = 0x7f030001;
const ID_BUTTON: i32 = 0x7f030002;
const ID_INPUT: i32 = 0x7f030003;
const ID_GAUGE: i32 = 0x7f030004;

const INITIAL: &str = "res=Hi-5 words=3:alpha color=ff1e88e5 gap=16/16 anim=10 post=posted refl=7/Hi-5 lam=lam:3 bmp=16x12 cs=37920 px=ff1e88e5";
const FIRST_CLICK: &str = "click 1 input=seed hint=Enter name anim=10";
const SECOND_CLICK: &str = "click 2 input=seed hint=Enter name anim=10";

fn content_root(session: &mut AppSession) -> Value {
    session
        .vm
        .get_object_field(
            &session.activity,
            "Landroid/app/Activity;->contentView:Landroid/view/View;",
        )
        .expect("activity contentView")
}

#[test]
fn m5_fixture_launches_and_exercises_runtime_features() {
    let path = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/m5.apk"
    ));
    let mut out: Vec<u8> = Vec::new();
    let surface_len;
    let bmp_len;
    {
        let mut session = AppSession::launch(path, &mut out).expect("launch m5 apk");

        assert_eq!(session.manifest.package, "com.example.m5");
        assert_eq!(
            session.manifest.main_activity.as_deref(),
            Some("com.example.m5.MainActivity")
        );

        assert_eq!(session.text_of(ID_LABEL).expect("label text"), INITIAL);
        assert_eq!(session.text_of(ID_BUTTON).expect("button text"), "Go");
        assert_eq!(session.text_of(ID_INPUT).expect("input text"), "seed");

        let edit = session.find_view(ID_INPUT).expect("find input");
        let hint = session
            .vm
            .call_method(
                "Landroid/widget/EditText;",
                "getHint",
                "()Ljava/lang/CharSequence;",
                &[edit],
            )
            .expect("getHint")
            .expect("hint value");
        assert_eq!(session.vm.value_text(&hint), "Enter name");

        for id in [ID_ROOT, ID_LABEL, ID_BUTTON, ID_INPUT, ID_GAUGE] {
            let view = session.find_view(id).unwrap_or_else(|e| panic!("find {id}: {e}"));
            assert!(matches!(view, Value::Object(_)), "view {id} is an object");
        }

        // Custom GaugeView.onMeasure sets 60x24; the measure pass reports it.
        let root = content_root(&mut session);
        let result = measure_nodes(&mut session.vm, &root, 300, 400).expect("measure nodes");
        let gauge = result
            .nodes
            .iter()
            .find(|n| n.class == "GaugeView")
            .expect("GaugeView in layout result");
        assert_eq!(gauge.id, ID_GAUGE);
        assert_eq!((gauge.width, gauge.height), (60, 24));

        let root = content_root(&mut session);
        let tree = render_text(&mut session.vm, &root).expect("render text");
        let expected_tree = format!(
            "LinearLayout#2130903040\n  TextView#2130903041 \"{INITIAL}\"\n  Button#2130903042 \"Go\"\n  EditText#2130903043 hint=\"Enter name\" \"seed\"\n  GaugeView#2130903044"
        );
        assert_eq!(tree, expected_tree);

        let root = content_root(&mut session);
        let rgb = render_rgb(&mut session.vm, &root, 240, 160).expect("render rgb");
        assert_eq!((rgb.width, rgb.height), (240, 160));
        let first = rgb.pixels[..3].to_vec();
        let non_uniform = rgb.pixels.chunks_exact(3).any(|px| px != first.as_slice());
        assert!(non_uniform, "surface is a single flat color");
        surface_len = rgb.pixels.len();

        let root = content_root(&mut session);
        let bmp = render_surface(&mut session.vm, &root, 240, 160).expect("render bmp");
        assert_eq!(&bmp[..2], b"BM");
        let w = i32::from_le_bytes(bmp[18..22].try_into().unwrap());
        let h = i32::from_le_bytes(bmp[22..26].try_into().unwrap());
        assert_eq!((w, h), (240, 160));
        bmp_len = bmp.len();

        session.click(ID_BUTTON).expect("first click");
        assert_eq!(session.text_of(ID_LABEL).expect("label text"), FIRST_CLICK);
        let root = content_root(&mut session);
        let tree = render_text(&mut session.vm, &root).expect("render text");
        assert!(
            tree.contains(&format!("TextView#2130903041 \"{FIRST_CLICK}\"")),
            "unexpected render tree after first click: {tree}"
        );

        session.click(ID_BUTTON).expect("second click");
        assert_eq!(session.text_of(ID_LABEL).expect("label text"), SECOND_CLICK);
    }
    assert_eq!(surface_len, 240 * 160 * 3);
    assert!(bmp_len > 1000, "snapshot too small: {bmp_len} bytes");

    let log = String::from_utf8(out).expect("utf-8 log");
    for line in [
        format!("I/M5: {INITIAL}"),
        "I/M5: gauge-onMeasure ".to_string(),
        "I/M5: gauge-onLayout ".to_string(),
        format!("I/M5: {FIRST_CLICK}"),
        format!("I/M5: {SECOND_CLICK}"),
    ] {
        assert!(log.contains(&line), "missing `{line}` in:\n{log}");
    }
    assert!(
        log.contains("60x24"),
        "GaugeView onMeasure/onLayout size not logged:\n{log}"
    );
}
