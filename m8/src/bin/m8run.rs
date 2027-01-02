// SPDX-License-Identifier: GPL-3.0-or-later
//! `m8run --probe [--out <path.png>]` — verifies real host GPU (wgpu DX12/Vulkan)
//! AND real ANGLE GLES 3.0 shader/VBO execution driven by AArch64 Cranelift JIT.
//! `m8run --apk <app.apk> [--lib <name.so>]` — inspects and loads ARM64 `.so` + assets from an APK.

use anyhow::Result;
use minidex_m8::android_shell::PackageManagerState;
use minidex_m8::apk_native::ApkNativeBundle;
use minidex_m8::app_store::AppStoreManager;
use minidex_m8::launcher::{
    run_headless, FakeInstallBackend, HeadlessConfig, HeadlessEvent, InstallBackend,
    LauncherState, StoreInstallBackend,
};
use minidex_m8::live_window::{
    run_live_window, run_software_window, LiveWindowConfig, SoftwareWindowConfig,
};
use minidex_m8::memory::{PROT_EXEC, PROT_READ, PROT_WRITE};
use minidex_m8::native_lib::LoadedNativeLib;
use minidex_m8::M8Runtime;
use std::path::PathBuf;
use std::time::Instant;

fn parse_pair(s: &str) -> Option<(i32, i32)> {
    let mut it = s.split(',').map(|p| p.trim().parse::<i32>().ok());
    Some((it.next()??, it.next()??))
}

fn parse_triple(s: &str) -> Option<(i32, i32, i32)> {
    let mut it = s.split(',').map(|p| p.trim().parse::<i32>().ok());
    Some((it.next()??, it.next()??, it.next()??))
}

fn build_launcher_state(
    offline: bool,
    install_dir: PathBuf,
    local_apk: Option<PathBuf>,
    width: u32,
    height: u32,
) -> LauncherState {
    let store = AppStoreManager::new();
    let packages = PackageManagerState::new();
    let backend: Box<dyn InstallBackend> = if offline {
        Box::new(FakeInstallBackend::new())
    } else {
        Box::new(StoreInstallBackend::new())
    };
    let mut state = LauncherState::new(store, packages, backend, install_dir);
    state.set_viewport(width, height);
    state.set_local_apk(local_apk);
    state
}

const VS_SRC: &str = "attribute vec2 aPos;\n\
attribute vec3 aColor;\n\
varying vec3 vColor;\n\
void main() {\n\
  vColor = aColor;\n\
  gl_Position = vec4(aPos, 0.0, 1.0);\n\
}\n";

const FS_SRC: &str = "precision mediump float;\n\
varying vec3 vColor;\n\
void main() {\n\
  gl_FragColor = vec4(vColor, 1.0);\n\
}\n";

fn movz64(rd: u32, imm16: u16, hw: u32) -> u32 {
    0xD280_0000 | (hw << 21) | ((imm16 as u32) << 5) | rd
}
fn movk64(rd: u32, imm16: u16, hw: u32) -> u32 {
    0xF280_0000 | (hw << 21) | ((imm16 as u32) << 5) | rd
}
fn push_addr(code: &mut Vec<u32>, rd: u32, va: u64) {
    code.push(movz64(rd, (va & 0xFFFF) as u16, 0));
    code.push(movk64(rd, ((va >> 16) & 0xFFFF) as u16, 1));
    code.push(movk64(rd, ((va >> 32) & 0xFFFF) as u16, 2));
    code.push(movk64(rd, ((va >> 48) & 0xFFFF) as u16, 3));
}
fn add_reg(rd: u32, rn: u32, rm: u32) -> u32 {
    0x8B00_0000 | (rm << 16) | (rn << 5) | rd
}
fn orr_mov(rd: u32, rm: u32) -> u32 {
    0xAA00_03E0 | (rm << 16) | rd
}
fn subs_imm(rd: u32, rn: u32, imm: u32) -> u32 {
    0xF100_0000 | (imm << 10) | (rn << 5) | rd
}
fn blr(rn: u32) -> u32 {
    0xD63F_0000 | (rn << 5)
}
fn stp_pre(rt1: u32, rt2: u32, imm7: i32) -> u32 {
    0xA980_0000 | (((imm7 as u32) & 0x7F) << 15) | (rt2 << 10) | (31 << 5) | rt1
}
fn ldp_post(rt1: u32, rt2: u32, imm7: i32) -> u32 {
    0xA8C0_0000 | (((imm7 as u32) & 0x7F) << 15) | (rt2 << 10) | (31 << 5) | rt1
}

fn build_probe_arm64_code(slot_clear: u64, slot_draw: u64, slot_swap: u64) -> Vec<u32> {
    let mut code = Vec::new();
    code.push(stp_pre(29, 30, -2));
    code.push(movz64(19, 0, 0));
    code.push(movz64(20, 1, 0));
    code.push(movz64(21, 20, 0));
    let loop_idx = code.len();
    code.push(add_reg(22, 19, 20));
    code.push(orr_mov(19, 20));
    code.push(orr_mov(20, 22));
    code.push(subs_imm(21, 21, 1));
    let rel = (loop_idx as i32) - (code.len() as i32);
    code.push(0x5400_0001 | (((rel as u32) & 0x7_FFFF) << 5));

    code.push(movz64(0, 0x4000, 0));
    push_addr(&mut code, 9, slot_clear);
    code.push(blr(9));

    code.push(movz64(0, 4, 0));
    code.push(movz64(1, 0, 0));
    code.push(movz64(2, 3, 0));
    push_addr(&mut code, 9, slot_draw);
    code.push(blr(9));

    code.push(movz64(0, 0, 0));
    code.push(movz64(1, 0, 0));
    push_addr(&mut code, 9, slot_swap);
    code.push(blr(9));

    code.push(orr_mov(0, 19));
    code.push(ldp_post(29, 30, 2));
    code.push(0xD65F_03C0);
    code
}

fn run_angle_probe(out_png: &PathBuf) -> Result<()> {
    let mut rt = M8Runtime::new_with_angle(640, 480)?;
    let angle = rt.angle_gles.as_ref().unwrap();
    println!(
        "[ANGLE] EGL {}.{} | GLES {} | vendor={} | renderer={} | version={}",
        angle.egl_version.0,
        angle.egl_version.1,
        angle.gles_major,
        angle.vendor,
        angle.renderer,
        angle.version
    );

    // Stage shader sources & interleaved triangle VBO into guest memory.
    let data_va = 0x0050_0000u64;
    rt.mem.alloc_at(data_va, 0x4000, PROT_READ | PROT_WRITE)?;
    let vs_va = data_va;
    let fs_va = data_va + 0x0400;
    let vs_ptr_va = data_va + 0x0800;
    let fs_ptr_va = data_va + 0x0810;
    let vbo_va = data_va + 0x1000;
    let buf_id_va = data_va + 0x1400;
    let attr_pos_va = data_va + 0x1420;
    let attr_col_va = data_va + 0x1440;

    rt.mem.write_cstr(vs_va, VS_SRC)?;
    rt.mem.write_cstr(fs_va, FS_SRC)?;
    rt.mem.write_u64(vs_ptr_va, vs_va)?;
    rt.mem.write_u64(fs_ptr_va, fs_va)?;
    rt.mem.write_cstr(attr_pos_va, "aPos")?;
    rt.mem.write_cstr(attr_col_va, "aColor")?;

    // 3 vertices: (x, y, r, g, b)
    let verts: [f32; 15] = [
         0.0,  0.72,  0.10, 0.95, 0.55,
        -0.75, -0.62, 0.15, 0.55, 1.00,
         0.75, -0.62, 1.00, 0.35, 0.25,
    ];
    let mut vbytes = Vec::with_capacity(verts.len() * 4);
    for v in verts {
        vbytes.extend_from_slice(&v.to_le_bytes());
    }
    rt.mem.write_bytes(vbo_va, &vbytes)?;

    // Allocate HLE slots for GLES shader + VBO pipeline.
    let s_clear_col = rt.mem.allocate_hle_slot("glClearColor")?;
    let s_clear = rt.mem.allocate_hle_slot("glClear")?;
    let s_create_sh = rt.mem.allocate_hle_slot("glCreateShader")?;
    let s_sh_src = rt.mem.allocate_hle_slot("glShaderSource")?;
    let s_compile = rt.mem.allocate_hle_slot("glCompileShader")?;
    let s_create_prog = rt.mem.allocate_hle_slot("glCreateProgram")?;
    let s_attach = rt.mem.allocate_hle_slot("glAttachShader")?;
    let s_link = rt.mem.allocate_hle_slot("glLinkProgram")?;
    let s_use = rt.mem.allocate_hle_slot("glUseProgram")?;
    let s_get_attr = rt.mem.allocate_hle_slot("glGetAttribLocation")?;
    let s_gen_buf = rt.mem.allocate_hle_slot("glGenBuffers")?;
    let s_bind_buf = rt.mem.allocate_hle_slot("glBindBuffer")?;
    let s_buf_data = rt.mem.allocate_hle_slot("glBufferData")?;
    let s_en_attr = rt.mem.allocate_hle_slot("glEnableVertexAttribArray")?;
    let s_attr_ptr = rt.mem.allocate_hle_slot("glVertexAttribPointer")?;
    let s_draw = rt.mem.allocate_hle_slot("glDrawArrays")?;
    let s_swap = rt.mem.allocate_hle_slot("eglSwapBuffers")?;

    let mut code = vec![stp_pre(29, 30, -2)];
    // Clear dark navy-teal background
    code.push(movz64(0, 0x999A, 0)); // ~0.04f
    code.push(movk64(0, 0x3D23, 1));
    code.push(movz64(1, 0x28F6, 0)); // ~0.09f
    code.push(movk64(1, 0x3DB8, 1));
    code.push(movz64(2, 0x51EC, 0)); // ~0.16f
    code.push(movk64(2, 0x3E23, 1));
    code.push(movz64(3, 0x0000, 0)); // 1.0f
    code.push(movk64(3, 0x3F80, 1));
    push_addr(&mut code, 9, s_clear_col);
    code.push(blr(9));

    code.push(movz64(0, 0x4000, 0));
    push_addr(&mut code, 9, s_clear);
    code.push(blr(9));

    // vs = glCreateShader(GL_VERTEX_SHADER=0x8B31)
    code.push(movz64(0, 0x8B31, 0));
    push_addr(&mut code, 9, s_create_sh);
    code.push(blr(9));
    code.push(orr_mov(19, 0));
    // glShaderSource(vs, 1, &vs_ptr, NULL)
    code.push(orr_mov(0, 19));
    code.push(movz64(1, 1, 0));
    push_addr(&mut code, 2, vs_ptr_va);
    code.push(movz64(3, 0, 0));
    push_addr(&mut code, 9, s_sh_src);
    code.push(blr(9));
    // glCompileShader(vs)
    code.push(orr_mov(0, 19));
    push_addr(&mut code, 9, s_compile);
    code.push(blr(9));

    // fs = glCreateShader(GL_FRAGMENT_SHADER=0x8B30)
    code.push(movz64(0, 0x8B30, 0));
    push_addr(&mut code, 9, s_create_sh);
    code.push(blr(9));
    code.push(orr_mov(20, 0));
    code.push(orr_mov(0, 20));
    code.push(movz64(1, 1, 0));
    push_addr(&mut code, 2, fs_ptr_va);
    code.push(movz64(3, 0, 0));
    push_addr(&mut code, 9, s_sh_src);
    code.push(blr(9));
    code.push(orr_mov(0, 20));
    push_addr(&mut code, 9, s_compile);
    code.push(blr(9));

    // prog = glCreateProgram()
    push_addr(&mut code, 9, s_create_prog);
    code.push(blr(9));
    code.push(orr_mov(21, 0));
    code.push(orr_mov(0, 21));
    code.push(orr_mov(1, 19));
    push_addr(&mut code, 9, s_attach);
    code.push(blr(9));
    code.push(orr_mov(0, 21));
    code.push(orr_mov(1, 20));
    push_addr(&mut code, 9, s_attach);
    code.push(blr(9));
    code.push(orr_mov(0, 21));
    push_addr(&mut code, 9, s_link);
    code.push(blr(9));
    code.push(orr_mov(0, 21));
    push_addr(&mut code, 9, s_use);
    code.push(blr(9));

    // glGenBuffers(1, buf_id_va) & glBindBuffer(GL_ARRAY_BUFFER=0x8892, id)
    code.push(movz64(0, 1, 0));
    push_addr(&mut code, 1, buf_id_va);
    push_addr(&mut code, 9, s_gen_buf);
    code.push(blr(9));
    code.push(movz64(0, 0x8892, 0));
    push_addr(&mut code, 10, buf_id_va);
    code.push(0xB940_0141); // LDR W1, [X10]
    push_addr(&mut code, 9, s_bind_buf);
    code.push(blr(9));

    // glBufferData(GL_ARRAY_BUFFER, 60, vbo_va, GL_STATIC_DRAW=0x88E4)
    code.push(movz64(0, 0x8892, 0));
    code.push(movz64(1, (vbytes.len()) as u16, 0));
    push_addr(&mut code, 2, vbo_va);
    code.push(movz64(3, 0x88E4, 0));
    push_addr(&mut code, 9, s_buf_data);
    code.push(blr(9));

    // pos_loc = glGetAttribLocation(prog, "aPos")
    code.push(orr_mov(0, 21));
    push_addr(&mut code, 1, attr_pos_va);
    push_addr(&mut code, 9, s_get_attr);
    code.push(blr(9));
    code.push(orr_mov(22, 0));
    code.push(orr_mov(0, 22));
    push_addr(&mut code, 9, s_en_attr);
    code.push(blr(9));
    // glVertexAttribPointer(pos_loc, 2, GL_FLOAT=0x1406, 0, 20, 0)
    code.push(orr_mov(0, 22));
    code.push(movz64(1, 2, 0));
    code.push(movz64(2, 0x1406, 0));
    code.push(movz64(3, 0, 0));
    code.push(movz64(4, 20, 0));
    code.push(movz64(5, 0, 0));
    push_addr(&mut code, 9, s_attr_ptr);
    code.push(blr(9));

    // col_loc = glGetAttribLocation(prog, "aColor")
    code.push(orr_mov(0, 21));
    push_addr(&mut code, 1, attr_col_va);
    push_addr(&mut code, 9, s_get_attr);
    code.push(blr(9));
    code.push(orr_mov(23, 0));
    code.push(orr_mov(0, 23));
    push_addr(&mut code, 9, s_en_attr);
    code.push(blr(9));
    // glVertexAttribPointer(col_loc, 3, GL_FLOAT=0x1406, 0, 20, 8)
    code.push(orr_mov(0, 23));
    code.push(movz64(1, 3, 0));
    code.push(movz64(2, 0x1406, 0));
    code.push(movz64(3, 0, 0));
    code.push(movz64(4, 20, 0));
    code.push(movz64(5, 8, 0));
    push_addr(&mut code, 9, s_attr_ptr);
    code.push(blr(9));

    // glDrawArrays(GL_TRIANGLES=4, 0, 3) & eglSwapBuffers(0, 0)
    code.push(movz64(0, 4, 0));
    code.push(movz64(1, 0, 0));
    code.push(movz64(2, 3, 0));
    push_addr(&mut code, 9, s_draw);
    code.push(blr(9));
    code.push(movz64(0, 0, 0));
    code.push(movz64(1, 0, 0));
    push_addr(&mut code, 9, s_swap);
    code.push(blr(9));

    code.push(ldp_post(29, 30, 2));
    code.push(0xD65F_03C0);

    let code_va = 0x0040_0000u64;
    let mut bytes = Vec::with_capacity(code.len() * 4);
    for w in code {
        bytes.extend_from_slice(&w.to_le_bytes());
    }
    rt.mem.alloc_at(code_va, bytes.len() as u64, PROT_READ | PROT_EXEC)?;
    rt.mem.write_bytes(code_va, &bytes)?;

    let t1 = Instant::now();
    let stats = rt.call(code_va, 10_000)?;
    let run_ms = t1.elapsed().as_secs_f64() * 1000.0;
    let angle = rt.angle_gles.as_ref().unwrap();
    let (non_black, total) = angle.save_png(out_png)?;
    let pct = (non_black as f64 * 100.0) / (total.max(1) as f64);
    println!(
        "[ANGLE-JIT] hle_calls={} | blocks={} | draws={} swaps={} | gl_err={} | run={run_ms:.2}ms",
        stats.hle_calls,
        stats.blocks_executed,
        angle.draw_calls,
        angle.swaps,
        angle.gl_get_error()
    );
    println!(
        "[ANGLE-PNG] saved={} | non_black={non_black}/{total} ({pct:.1}%)",
        out_png.display()
    );
    for (p, tag, msg) in &rt.hle.android_logs {
        println!("[LOG/{p}] {tag}: {msg}");
    }
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let mut out_path = PathBuf::from("m8_probe.png");
    let mut apk_path: Option<PathBuf> = None;
    let mut lib_name: Option<String> = None;
    let mut window_mode = false;
    let mut target_fps = 165u32;
    let mut vsync = false;
    let mut duration_secs: Option<f64> = None;
    let mut win_w = 960u32;
    let mut win_h = 640u32;
    let mut snap_out: Option<PathBuf> = None;
    let mut out_explicit = false;
    let mut launcher_mode = false;
    let mut headless = false;
    let mut offline = false;
    let mut native_lib_check = false;
    let mut launcher_events: Vec<HeadlessEvent> = Vec::new();
    let mut install_dir = PathBuf::from("m8_launcher_downloads");
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--out" if i + 1 < args.len() => {
                out_path = PathBuf::from(&args[i + 1]);
                snap_out = Some(out_path.clone());
                out_explicit = true;
                i += 2;
            }
            "--launcher" => {
                launcher_mode = true;
                i += 1;
            }
            "--headless" => {
                headless = true;
                i += 1;
            }
            "--offline" => {
                offline = true;
                i += 1;
            }
            "--native-lib-check" => {
                native_lib_check = true;
                i += 1;
            }
            "--click" if i + 1 < args.len() => {
                if let Some((x, y)) = parse_pair(&args[i + 1]) {
                    launcher_events.push(HeadlessEvent::Click(x, y));
                }
                i += 2;
            }
            "--hover" if i + 1 < args.len() => {
                if let Some((x, y)) = parse_pair(&args[i + 1]) {
                    launcher_events.push(HeadlessEvent::Hover(x, y));
                }
                i += 2;
            }
            "--scroll" if i + 1 < args.len() => {
                if let Some((x, y, lines)) = parse_triple(&args[i + 1]) {
                    launcher_events.push(HeadlessEvent::Scroll(x, y, lines));
                }
                i += 2;
            }
            "--install-dir" if i + 1 < args.len() => {
                install_dir = PathBuf::from(&args[i + 1]);
                i += 2;
            }
            "--apk" if i + 1 < args.len() => {
                apk_path = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--lib" if i + 1 < args.len() => {
                lib_name = Some(args[i + 1].clone());
                i += 2;
            }
            "--window" => {
                window_mode = true;
                i += 1;
            }
            "--vsync" => {
                vsync = true;
                i += 1;
            }
            "--fps" if i + 1 < args.len() => {
                target_fps = args[i + 1].parse().unwrap_or(165);
                i += 2;
            }
            "--duration" if i + 1 < args.len() => {
                duration_secs = args[i + 1].parse().ok();
                i += 2;
            }
            "--width" if i + 1 < args.len() => {
                win_w = args[i + 1].parse().unwrap_or(960);
                i += 2;
            }
            "--height" if i + 1 < args.len() => {
                win_h = args[i + 1].parse().unwrap_or(640);
                i += 2;
            }
            _ => i += 1,
        }
    }

    if native_lib_check {
        let loaded = LoadedNativeLib::load()?;
        println!(
            "[NATIVE] loaded={} | origin={}",
            loaded.path().display(),
            loaded.origin().label()
        );
        return Ok(());
    }

    if launcher_mode {
        let mut state = build_launcher_state(
            offline,
            install_dir,
            apk_path.clone(),
            win_w,
            win_h,
        );
        if headless {
            let out = if out_explicit {
                out_path.clone()
            } else {
                PathBuf::from("m8_launcher.png")
            };
            let cfg = HeadlessConfig {
                width: Some(win_w),
                height: Some(win_h),
                events: launcher_events,
                out_png: Some(out),
            };
            let report = run_headless(&mut state, &cfg)?;
            for action in &report.actions {
                println!("[LAUNCHER] {}", action.describe());
            }
            let global_status = state.status().to_string();
            println!(
                "[LAUNCHER] headless | clicks={} actions={} apps={} microg={} png={} status=\"{}\"",
                report.clicks,
                report.actions.len(),
                report.installed_count,
                if report.microg_enabled { "on" } else { "off" },
                report
                    .png_path
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default(),
                global_status
            );
            return Ok(());
        }
        let stats = run_software_window(
            &mut state,
            SoftwareWindowConfig {
                width: win_w,
                height: win_h,
                vsync,
                duration_secs,
                snapshot_out: snap_out,
            },
        )?;
        println!(
            "[LAUNCHER] window | frames={} clicks={} hovers={} wheels={} elapsed={:.2}s renderer={} installs={}/{} apps={} microg={} status=\"{}\"",
            stats.frames,
            stats.clicks,
            stats.hover_events,
            stats.wheel_events,
            stats.elapsed_secs,
            stats.renderer,
            state.installs_ok(),
            state.installs_failed(),
            state.packages().list_packages().len(),
            if state.microg_enabled() { "on" } else { "off" },
            state.status()
        );
        return Ok(());
    }

    if window_mode {
        let stats = run_live_window(LiveWindowConfig {
            width: win_w,
            height: win_h,
            target_fps,
            vsync,
            duration_secs,
            snapshot_out: snap_out,
        })?;
        println!(
            "[LIVE] frames={} elapsed={:.2}s avg_fps={:.1} renderer={} gl={}",
            stats.frames, stats.elapsed_secs, stats.avg_fps, stats.renderer, stats.gl_version
        );
        return Ok(());
    }

    if let Some(apk) = apk_path {
        let bundle = ApkNativeBundle::open(&apk)?;
        println!(
            "[APK] {} | arm64_libs={:?} | other_abi={:?} | assets={}",
            apk.display(),
            bundle.arm64_libs.keys().collect::<Vec<_>>(),
            bundle.other_abi_libs,
            bundle.assets.len()
        );
        if let Some(name) = lib_name {
            let mut rt = M8Runtime::new(None)?;
            rt.load_apk_bundle(&bundle);
            let img = bundle.load_library(&name, &mut rt.mem, 0x1000_0000)?;
            println!(
                "[ELF64] loaded {name} @ {:#x} | entry={:#x} | needed={:?} | exports={} | imports={} | relocs={}",
                img.base_va,
                img.entry_va,
                img.needed,
                img.exports.len(),
                img.imports.len(),
                img.reloc_count
            );
        }
        return Ok(());
    }

    let t0 = Instant::now();
    let mut rt = M8Runtime::new(Some((640, 480)))?;
    let init_ms = t0.elapsed().as_secs_f64() * 1000.0;

    if let Some(ref gpu) = rt.gpu {
        println!(
            "[GPU] {} | backend={} | type={} | {}x{}",
            gpu.adapter_name, gpu.backend_name, gpu.device_type, gpu.width, gpu.height
        );
        println!("[GPU] init={init_ms:.1}ms");
    }

    let slot_clear = rt.mem.allocate_hle_slot("glClear")?;
    let slot_draw = rt.mem.allocate_hle_slot("glDrawArrays")?;
    let slot_swap = rt.mem.allocate_hle_slot("eglSwapBuffers")?;

    let code_va = 0x0040_0000u64;
    let insns = build_probe_arm64_code(slot_clear, slot_draw, slot_swap);
    let mut bytes = Vec::with_capacity(insns.len() * 4);
    for w in insns {
        bytes.extend_from_slice(&w.to_le_bytes());
    }
    rt.mem.alloc_at(code_va, bytes.len() as u64, PROT_READ | PROT_EXEC)?;
    rt.mem.write_bytes(code_va, &bytes)?;

    let t1 = Instant::now();
    let stats = rt.call(code_va, 10_000)?;
    let run_ms = t1.elapsed().as_secs_f64() * 1000.0;
    println!(
        "[JIT] fib(20)={} | blocks={} (compiled={}) | hle_calls={} | run={run_ms:.2}ms",
        rt.cpu.x[0], stats.blocks_executed, stats.blocks_compiled, stats.hle_calls
    );

    if let Some(ref gpu) = rt.gpu {
        let (non_black, total) = gpu.save_png(&out_path)?;
        let pct = (non_black as f64 * 100.0) / (total.max(1) as f64);
        println!(
            "[PNG] saved={} | non_black={non_black}/{total} ({pct:.1}%) | draws={} swaps={}",
            out_path.display(),
            gpu.draw_calls,
            gpu.swaps
        );
    }

    if rt.angle.available {
        let stem = out_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("m8_probe");
        let angle_png = out_path.with_file_name(format!("{stem}_angle.png"));
        run_angle_probe(&angle_png)?;
    } else {
        println!("[ANGLE] skipped: {}", rt.angle.note);
    }

    Ok(())
}
