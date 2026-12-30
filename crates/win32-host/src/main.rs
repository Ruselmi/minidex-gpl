//! Standalone smoke-test binary for `win32-host` (stage 2 library wrapper).

#[cfg(not(windows))]
fn main() {
    println!("droiduin-win32-host is the Windows presentation host.");
    println!("Cross-compile it with:");
    println!("  cargo build --release -p win32-host --target x86_64-pc-windows-gnu");
}

#[cfg(windows)]
fn main() {
    use std::thread;
    use std::time::{Duration, Instant};
    use win32_host::{HostEvent, HostWindow, WindowConfig};

    println!("Droiduin Windows host (stage 2: library API + BGRA present + input)");
    println!("Click / type / scroll in the window; events print here. Close to exit.");

    let mut window = HostWindow::create(WindowConfig::default()).expect("create Win32 window");
    let mut frame: i32 = 0;
    let mut buf: Vec<u8> = Vec::new();
    let frame_time = Duration::from_millis(16);

    loop {
        let started = Instant::now();
        let mut closing = false;
        for ev in window.poll_events() {
            match ev {
                HostEvent::Close => closing = true,
                HostEvent::MouseMove { .. } => {}
                other => println!("input: {other:?}"),
            }
        }
        if closing {
            break;
        }

        let (w, h) = window.client_size();
        let needed = (w as usize) * (h as usize) * 4;
        if buf.len() != needed {
            buf.resize(needed, 0);
        }
        let box_x = ((frame * 3) % (w as i32 + 120)) - 60;
        let mid_y = h as i32 / 2;
        for y in 0..h as i32 {
            let t = y as f32 / h.max(1) as f32;
            let r = (0x38 as f32 + (0xD0 - 0x38) as f32 * t) as u8;
            let g = (0x1E as f32 + (0xBC - 0x1E) as f32 * t) as u8;
            let b = (0x72 as f32 + (0xFF - 0x72) as f32 * t) as u8;
            let in_y = (y - mid_y).abs() < 40;
            for x in 0..w as i32 {
                let idx = ((y as u32 * w + x as u32) * 4) as usize;
                if in_y && (x - box_x).abs() < 40 {
                    buf[idx..idx + 4].copy_from_slice(&[0xFF, 0xFF, 0xFF, 0xFF]);
                } else {
                    buf[idx..idx + 4].copy_from_slice(&[b, g, r, 0xFF]);
                }
            }
        }
        let _ = window.present_bgra(&buf, w, h);
        frame = frame.wrapping_add(1);
        if let Some(wait) = frame_time.checked_sub(started.elapsed()) {
            thread::sleep(wait);
        }
    }
    println!("window closed, bye");
}
