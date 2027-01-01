// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::android::AppSession;
use minidex_runtime::surface::{render_rgb, render_surface};
use std::path::PathBuf;
use std::process::Command;

fn layout_apk() -> String {
    format!("{}/tests/fixtures/layout_demo.apk", env!("CARGO_MANIFEST_DIR"))
}

fn temp_snapshot(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!(
        "minidex-m4-surface-{}-{tag}-{nanos}.bmp",
        std::process::id()
    ))
}

fn bmp_dims(data: &[u8]) -> (i32, i32) {
    let w = i32::from_le_bytes(data[18..22].try_into().unwrap());
    let h = i32::from_le_bytes(data[22..26].try_into().unwrap());
    (w, h)
}

#[test]
fn apkrun_snapshot_writes_valid_bmp() {
    let path = temp_snapshot("cli");
    let out = Command::new(env!("CARGO_BIN_EXE_apkrun"))
        .args([
            &layout_apk(),
            "--snapshot",
            path.to_str().unwrap(),
            "--width",
            "240",
            "--height",
            "160",
        ])
        .output()
        .expect("spawn apkrun");
    assert!(out.status.success(), "status: {:?}", out.status);
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(
        stdout.contains(path.to_str().unwrap()),
        "snapshot path not printed: {stdout}"
    );
    let data = std::fs::read(&path).expect("snapshot file exists");
    let _ = std::fs::remove_file(&path);
    assert!(data.len() > 1000, "snapshot too small: {} bytes", data.len());
    assert_eq!(&data[..2], b"BM");
    let (w, h) = bmp_dims(&data);
    assert_eq!((w, h), (240, 160));
    let file_size = u32::from_le_bytes(data[2..6].try_into().unwrap()) as usize;
    assert_eq!(file_size, data.len());
    let data_off = u32::from_le_bytes(data[10..14].try_into().unwrap()) as usize;
    let bpp = u16::from_le_bytes(data[28..30].try_into().unwrap());
    assert!(bpp == 24 || bpp == 32, "unsupported bpp {bpp}");
    assert!(data_off >= 54 && data_off < data.len());
}

#[test]
fn apkrun_snapshot_default_size_is_480x800() {
    let path = temp_snapshot("default");
    let out = Command::new(env!("CARGO_BIN_EXE_apkrun"))
        .args([&layout_apk(), "--snapshot", path.to_str().unwrap()])
        .output()
        .expect("spawn apkrun");
    assert!(out.status.success(), "status: {:?}", out.status);
    let data = std::fs::read(&path).expect("snapshot file exists");
    let _ = std::fs::remove_file(&path);
    assert_eq!(&data[..2], b"BM");
    assert_eq!(bmp_dims(&data), (480, 800));
    assert!(data.len() > 1000);
}

#[test]
fn render_surface_paints_non_uniform_pixels() {
    let mut log: Vec<u8> = Vec::new();
    let mut session =
        AppSession::launch(std::path::Path::new(&layout_apk()), &mut log).expect("launch apk");
    let root = session
        .vm
        .get_object_field(
            &session.activity,
            "Landroid/app/Activity;->contentView:Landroid/view/View;",
        )
        .expect("activity contentView");

    let surface = render_rgb(&mut session.vm, &root, 240, 160).expect("render surface");
    assert_eq!((surface.width, surface.height), (240, 160));
    assert_eq!(surface.pixels.len(), 240 * 160 * 3);
    let first = &surface.pixels[..3];
    let mut distinct = 0usize;
    let mut colors: Vec<[u8; 3]> = Vec::new();
    let mut uniform = true;
    for px in surface.pixels.chunks_exact(3) {
        if px != first {
            uniform = false;
        }
        let c = [px[0], px[1], px[2]];
        if !colors.contains(&c) {
            colors.push(c);
            distinct += 1;
        }
    }
    assert!(!uniform, "surface is a single flat color");
    assert!(distinct >= 3, "expected several colors, got {distinct}");

    // The label rect sits at the top-left: its background differs from the window.
    let background = [0xF4u8, 0xF4, 0xF4];
    let label_px = &surface.pixels[..3];
    assert_ne!(label_px, background, "label was not painted over the window");

    let bmp = render_surface(&mut session.vm, &root, 240, 160).expect("render bmp");
    assert_eq!(&bmp[..2], b"BM");
    assert_eq!(bmp_dims(&bmp), (240, 160));
    assert!(bmp.len() > 1000);
}
