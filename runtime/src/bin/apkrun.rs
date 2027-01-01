// SPDX-License-Identifier: GPL-3.0-or-later
//! `apkrun <app.apk> [--click <viewId>]... [--text <viewId>]... [--tree] [--html <outputPath>] [--snapshot <file.bmp|.png|.ppm>] [--width <px>] [--height <px>] [--list-components] [--json]`
//! — launch an APK's launcher Activity on the M2 host with the bundled stub
//! framework. App logs (Log.i) go to stdout; status/diagnostics go to stderr.

use minidex_runtime::android::AppSession;
use minidex_runtime::apk::{Apk, ComponentKind};
use minidex_runtime::render::{render_html, render_text};
use minidex_runtime::surface::{write_bmp, write_png, DEFAULT_HEIGHT, DEFAULT_WIDTH};
use std::io::{self, Write};
use std::path::Path;
use std::process::ExitCode;

const USAGE: &str = "usage: apkrun <app.apk> [--click <viewId>]... [--text <viewId>]... [--tree] [--html <outputPath>] [--snapshot <file.bmp|.png|.ppm>] [--width <px>] [--height <px>] [--list-components] [--json]";

enum Action {
    Click(i32),
    Text(i32),
}

struct Stdout;

impl Write for Stdout {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        io::stdout().write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        io::stdout().flush()
    }
}

fn kind_name(k: &ComponentKind) -> &'static str {
    match k {
        ComponentKind::Activity => "activity",
        ComponentKind::ActivityAlias => "activity-alias",
        ComponentKind::Service => "service",
        ComponentKind::Receiver => "receiver",
        ComponentKind::Provider => "provider",
    }
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

fn json_opt(s: &Option<String>) -> String {
    match s {
        Some(v) => format!("\"{}\"", json_escape(v)),
        None => "null".to_string(),
    }
}

fn html_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    out
}

fn html_page(package: &str, activity: &str, fragment: &str) -> String {
    format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<title>{} — {}</title>\n<style>\nbody {{ font-family: sans-serif; margin: 16px; background: #f5f5f5; }}\n.view {{ border: 1px solid #ccc; border-radius: 4px; padding: 6px 8px; margin: 4px 0; background: #fff; }}\n</style>\n</head>\n<body>\n{}\n</body>\n</html>\n",
        html_escape(package),
        html_escape(activity),
        fragment
    )
}

fn fail(code: u8, msg: &str) -> ExitCode {
    eprintln!("{msg}");
    if code == 2 {
        eprintln!("{USAGE}");
    }
    ExitCode::from(code)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        return fail(2, USAGE);
    }
    if args.iter().skip(1).any(|a| a == "--help" || a == "-h") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    if args[1].starts_with("--") {
        return fail(2, &format!("missing <app.apk> before {}", args[1]));
    }
    let apk_path = &args[1];
    let mut actions: Vec<Action> = Vec::new();
    let mut list_components = false;
    let mut tree = false;
    let mut html: Option<String> = None;
    let mut snapshot: Option<String> = None;
    let mut width = DEFAULT_WIDTH;
    let mut height = DEFAULT_HEIGHT;
    let mut json = false;
    let mut i = 2;
    while i < args.len() {
        match args[i].as_str() {
            "--click" | "--text" => {
                let flag = args[i].clone();
                let is_click = flag == "--click";
                if i + 1 >= args.len() {
                    return fail(2, &format!("{flag} requires a view id"));
                }
                let raw = &args[i + 1];
                match raw.parse::<i32>() {
                    Ok(id) => actions.push(if is_click { Action::Click(id) } else { Action::Text(id) }),
                    Err(_) => return fail(2, &format!("bad view id for {flag}: {raw}")),
                }
                i += 2;
            }
            "--tree" => {
                tree = true;
                i += 1;
            }
            "--html" => {
                if i + 1 >= args.len() {
                    return fail(2, "--html requires an output path");
                }
                html = Some(args[i + 1].clone());
                i += 2;
            }
            "--snapshot" => {
                if i + 1 >= args.len() {
                    return fail(2, "--snapshot requires an output path");
                }
                snapshot = Some(args[i + 1].clone());
                i += 2;
            }
            "--width" | "--height" => {
                let flag = args[i].clone();
                if i + 1 >= args.len() {
                    return fail(2, &format!("{flag} requires a pixel size"));
                }
                let raw = &args[i + 1];
                let parsed = match raw.parse::<i32>() {
                    Ok(v) if v > 0 => v,
                    _ => return fail(2, &format!("bad surface size for {flag}: {raw}")),
                };
                if flag == "--width" {
                    width = parsed;
                } else {
                    height = parsed;
                }
                i += 2;
            }
            "--list-components" => {
                list_components = true;
                i += 1;
            }
            "--json" => {
                json = true;
                i += 1;
            }
            other => return fail(2, &format!("unknown argument: {other}")),
        }
    }

    let apk = match Apk::load(Path::new(apk_path)) {
        Ok(a) => a,
        Err(e) => return fail(1, &format!("launch failed: {e}")),
    };

    if list_components {
        for c in &apk.manifest.components {
            let exported = match c.exported {
                Some(true) => "true",
                Some(false) => "false",
                None => "implicit",
            };
            println!("{} {} exported={exported}", kind_name(&c.kind), c.name);
        }
    }

    let mut clicks: Vec<i32> = Vec::new();
    let mut texts: Vec<(i32, String)> = Vec::new();
    let activity_desc = apk
        .manifest
        .main_activity
        .as_ref()
        .map(|a| format!("L{};", a.replace('.', "/")));

    if !actions.is_empty() || tree || html.is_some() || snapshot.is_some() || !list_components {
        let mut out = Stdout;
        let mut session = match AppSession::launch(Path::new(apk_path), &mut out) {
            Ok(s) => s,
            Err(e) => return fail(1, &format!("launch failed: {e}")),
        };
        eprintln!(
            "package: {} (activity {})",
            session.manifest.package, session.activity_class
        );
        for action in &actions {
            match action {
                Action::Click(id) => {
                    if let Err(e) = session.click(*id) {
                        return fail(1, &format!("click {id} failed: {e}"));
                    }
                    clicks.push(*id);
                    if let Ok(t) = session.text_of(*id) {
                        eprintln!("after click {id}: {t:?}");
                    }
                }
                Action::Text(id) => match session.text_of(*id) {
                    Ok(t) => {
                        println!("{t}");
                        texts.push((*id, t));
                    }
                    Err(e) => return fail(1, &format!("text {id} failed: {e}")),
                },
            }
        }
        if tree || html.is_some() || snapshot.is_some() {
            let root = session
                .vm
                .get_object_field(&session.activity, "contentView")
                .or_else(|| {
                    session.vm.get_object_field(
                        &session.activity,
                        "Landroid/app/Activity;->contentView:Landroid/view/View;",
                    )
                });
            let root = match root {
                Some(r) => r,
                None => return fail(1, "tree failed: activity has no contentView"),
            };
            if tree {
                match render_text(&mut session.vm, &root) {
                    Ok(t) => println!("{t}"),
                    Err(e) => return fail(1, &format!("tree failed: {e}")),
                }
            }
            if let Some(path) = &snapshot {
                let snapshot_path = Path::new(path);
                let is_png = snapshot_path
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.eq_ignore_ascii_case("png"))
                    .unwrap_or(false);
                let result = if is_png {
                    write_png(snapshot_path, &mut session.vm, &root, width, height)
                } else {
                    write_bmp(snapshot_path, &mut session.vm, &root, width, height)
                };
                match result {
                    Ok(()) => println!("{path}"),
                    Err(e) => return fail(1, &format!("snapshot failed: {e}")),
                }
            }
            if let Some(path) = &html {
                match render_html(&mut session.vm, &root) {
                    Ok(fragment) => {
                        let page = html_page(&session.manifest.package, &session.activity_class, &fragment);
                        if let Err(e) = std::fs::write(path, page) {
                            return fail(1, &format!("html failed: {e}"));
                        }
                        eprintln!("html: {path}");
                    }
                    Err(e) => return fail(1, &format!("html failed: {e}")),
                }
            }
        }
        if let Err(e) = session.pause() {
            return fail(1, &format!("pause failed: {e}"));
        }
        if let Err(e) = session.destroy() {
            return fail(1, &format!("destroy failed: {e}"));
        }
    }

    if json {
        let click_json: Vec<String> = clicks.iter().map(|c| c.to_string()).collect();
        let text_json: Vec<String> = texts
            .iter()
            .map(|(id, t)| format!("\"{id}\":\"{}\"", json_escape(t)))
            .collect();
        println!(
            "{{\"package\":\"{}\",\"activity\":{},\"components\":{},\"clicks\":[{}],\"texts\":{{{}}}}}",
            json_escape(&apk.manifest.package),
            json_opt(&activity_desc),
            apk.manifest.components.len(),
            click_json.join(","),
            text_json.join(",")
        );
    }

    ExitCode::SUCCESS
}
