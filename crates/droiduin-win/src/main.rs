//! `droiduin-win`: stage-3a Windows CLI exercising Droiduin's ported crates
//! (`apk`, `dex2class`, `platform`, `prefix`, `settings`, `win32-host`).
//!
//! Subcommands:
//! - `doctor`: check host OS, RAM, prefix dir, and Java runtime layout.
//! - `inspect <apk>`: parse `AndroidManifest.xml`, verify APK signature, list DEX & `.so` ABIs.
//! - `translate <apk> [--out <jar>]`: translate all `classes*.dex` into a JVM `.jar`.

mod bitmap_jni;
mod display_jni;
mod elf_loader;
mod graphics_jni;
mod packages_jni;
mod resources;
mod style;
mod webview_jni;
mod xml_jni;

use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::ffi::{CString, c_void};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

use apk::{Event, Typed, XmlParser, signing};
use dex2class::dex::Dex;
use dex2class::translate::{App, NoClassInfo, Translator};
use jni::objects::{JClass, JObject, JString, JValue};
use jni::sys::{JNI_OK, JNI_VERSION_1_6, JavaVMInitArgs, JavaVMOption, jint, jlong};
use jni::{JNIEnv, JavaVM, NativeMethod};
use win32_host::{HostEvent, HostWindow, WindowConfig};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

type CreateJavaVm =
    unsafe extern "system" fn(*mut *mut jni::sys::JavaVM, *mut *mut c_void, *mut c_void) -> jint;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Command {
    Doctor,
    Inspect {
        apk: PathBuf,
    },
    Translate {
        apk: PathBuf,
        out: Option<PathBuf>,
    },
    RunJvm {
        apk: PathBuf,
        lib_dir: Option<PathBuf>,
        window: bool,
        frames: Option<u32>,
    },
    DemoWindow {
        frames: Option<u32>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AbiKind {
    PureJava,
    X86_64Native,
    Arm64Bridged,
    Hybrid,
    Other,
}

impl AbiKind {
    fn label(self) -> &'static str {
        match self {
            AbiKind::PureJava => "Pure Java/Kotlin (no native .so)",
            AbiKind::X86_64Native => "x86_64 native (runs directly on PC CPU)",
            AbiKind::Arm64Bridged => "ARM-only (needs Bionic->UCRT + ARM64 bridge)",
            AbiKind::Hybrid => "Hybrid x86_64 + ARM",
            AbiKind::Other => "Other ABI",
        }
    }
}

#[derive(Debug, Default)]
struct ManifestSummary {
    package: String,
    application: Option<String>,
    app_theme: Option<i32>,
    version_code: Option<String>,
    version_name: Option<String>,
    min_sdk: Option<String>,
    target_sdk: Option<String>,
    launchers: Vec<String>,
    permissions: Vec<String>,
}

fn parse_args(args: &[String]) -> Result<Command, String> {
    match args {
        [cmd] if cmd == "doctor" => Ok(Command::Doctor),
        [cmd, apk] if cmd == "inspect" => Ok(Command::Inspect {
            apk: PathBuf::from(apk),
        }),
        [cmd, apk] if cmd == "translate" => Ok(Command::Translate {
            apk: PathBuf::from(apk),
            out: None,
        }),
        [cmd, apk, flag, out] if cmd == "translate" && flag == "--out" => Ok(Command::Translate {
            apk: PathBuf::from(apk),
            out: Some(PathBuf::from(out)),
        }),
        [cmd, apk, rest @ ..] if cmd == "run-jvm" => {
            let mut lib_dir = None;
            let mut window = false;
            let mut frames = None;
            let mut i = 0;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--lib-dir" => {
                        let Some(dir) = rest.get(i + 1) else {
                            return Err("--lib-dir requires a directory".to_owned());
                        };
                        lib_dir = Some(PathBuf::from(dir));
                        i += 2;
                    }
                    "--window" => {
                        window = true;
                        i += 1;
                    }
                    "--frames" => {
                        let Some(n) = rest.get(i + 1) else {
                            return Err("--frames requires a number".to_owned());
                        };
                        frames = Some(
                            n.parse::<u32>()
                                .map_err(|_| format!("invalid frame count: {n}"))?,
                        );
                        i += 2;
                    }
                    other => return Err(format!("unknown run-jvm flag: {other}")),
                }
            }
            Ok(Command::RunJvm {
                apk: PathBuf::from(apk),
                lib_dir,
                window,
                frames,
            })
        }
        [cmd] if cmd == "demo-window" => Ok(Command::DemoWindow { frames: None }),
        [cmd, flag, n] if cmd == "demo-window" && flag == "--frames" => {
            let frames = n
                .parse::<u32>()
                .map_err(|_| format!("invalid frame count: {n}"))?;
            Ok(Command::DemoWindow {
                frames: Some(frames),
            })
        }
        _ => Err(
            "usage: droiduin-win <doctor | inspect <apk> | translate <apk> [--out <jar>] | run-jvm <apk> [--lib-dir <dir>] [--window] [--frames N] | demo-window [--frames N]>"
                .to_owned(),
        ),
    }
}

fn classify_abis(abis: &BTreeSet<String>) -> AbiKind {
    if abis.is_empty() {
        return AbiKind::PureJava;
    }
    let has_x64 = abis.contains("x86_64");
    let has_arm = abis.contains("arm64-v8a") || abis.contains("armeabi-v7a");
    match (has_x64, has_arm) {
        (true, true) => AbiKind::Hybrid,
        (true, false) => AbiKind::X86_64Native,
        (false, true) => AbiKind::Arm64Bridged,
        (false, false) => AbiKind::Other,
    }
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let cmd = match parse_args(&args) {
        Ok(c) => c,
        Err(msg) => {
            eprintln!("{msg}");
            std::process::exit(2);
        }
    };
    let result = match cmd {
        Command::Doctor => cmd_doctor(),
        Command::Inspect { apk } => cmd_inspect(&apk),
        Command::Translate { apk, out } => cmd_translate(&apk, out.as_deref()).map(|_| ()),
        Command::RunJvm {
            apk,
            lib_dir,
            window,
            frames,
        } => cmd_run_jvm(&apk, lib_dir.as_deref(), window, frames),
        Command::DemoWindow { frames } => cmd_demo_window(frames),
    };
    if let Err(err) = result {
        eprintln!("error: {err}");
        std::process::exit(1);
    }
}

fn find_java_on_path() -> Option<PathBuf> {
    let exe = platform::java_exe_relpath()
        .strip_prefix("bin/")
        .unwrap_or("java");
    env::split_paths(&env::var_os("PATH")?)
        .map(|d| d.join(exe))
        .find(|p| p.is_file())
}

fn cmd_doctor() -> Result<(), Box<dyn std::error::Error>> {
    println!("droiduin-win doctor");
    println!("  os:             {} ({})", env::consts::OS, env::consts::ARCH);
    println!(
        "  ram_mb:         {}",
        settings::heap::ram_mb()
            .map(|m| m.to_string())
            .unwrap_or_else(|| "unknown".to_owned())
    );
    match platform::default_data_dir() {
        Ok(dir) => println!("  default_prefix: {}", dir.display()),
        Err(e) => println!("  default_prefix: unavailable ({e})"),
    }
    println!("  jvm_lib_rel:    {}", platform::jvm_library_relpath());
    println!("  java_exe_rel:   {}", platform::java_exe_relpath());
    println!(
        "  audio_devices:  {} (winmm waveOut)",
        platform::audio::output_device_count()
    );
    println!("  sandbox:        JobObject + AppContainer (Win32)");
    match webview_jni::find_edge_webview2() {
        Some(p) => println!("  webview2:       {}", p.display()),
        None => println!("  webview2:       not found"),
    }
    if let Some(home) = find_java_home() {
        let lib = home.join(platform::jvm_library_relpath());
        println!(
            "  resolved_java:  {} (jvm lib exists: {})",
            home.display(),
            lib.is_file()
        );
    } else {
        println!("  resolved_java:  not found");
    }
    if let Some(root) = prefix::system_install() {
        println!(
            "  bundled_jre:    {} (exists: {})",
            root.join("jre").display(),
            root.join("jre").join(platform::jvm_library_relpath()).is_file()
        );
        println!(
            "  bundled_fw:     {} (exists: {})",
            root.join("system/framework/framework.jar").display(),
            root.join("system/framework/framework.jar").is_file()
        );
    }
    if let Some(home) = env::var_os("JAVA_HOME").filter(|v| !v.is_empty()) {
        let home = PathBuf::from(home);
        let lib = home.join(platform::jvm_library_relpath());
        println!(
            "  JAVA_HOME:      {} (jvm lib exists: {})",
            home.display(),
            lib.is_file()
        );
    } else {
        println!("  JAVA_HOME:      not set");
    }
    match find_java_on_path() {
        Some(java) => {
            println!("  java_on_path:   {}", java.display());
            if let Some(home) = java.parent().and_then(Path::parent) {
                let rel = fs::read_to_string(home.join("release")).unwrap_or_default();
                if let Some(ver) = rel.lines().find_map(|l| l.strip_prefix("JAVA_VERSION=")) {
                    println!("  jdk_version:    {}", ver.trim_matches('"'));
                }
            }
        }
        None => println!("  java_on_path:   not found"),
    }
    Ok(())
}

fn attr_string(parser: &XmlParser<'_>, i: usize) -> Option<String> {
    let attr = parser.attribute(i)?;
    if let Ok(Some(s)) = attr.raw_value() {
        return Some(s.to_string());
    }
    match attr.value.typed() {
        Typed::String(idx) => parser.strings().get(idx).ok().map(|s| s.to_string()),
        Typed::IntDec(v) => Some(v.to_string()),
        Typed::IntHex(v) => Some(format!("0x{v:x}")),
        Typed::Boolean(b) => Some(b.to_string()),
        _ => None,
    }
}

fn parse_manifest(bytes: &[u8]) -> Result<ManifestSummary, Box<dyn std::error::Error>> {
    let mut parser = XmlParser::new(bytes)?;
    let mut out = ManifestSummary::default();
    let mut current_activity: Option<String> = None;
    let mut current_target: Option<String> = None;
    let mut has_main = false;
    let mut has_launcher = false;

    loop {
        match parser.next()? {
            Event::StartTag => {
                let tag = parser
                    .name()?
                    .map(|s| s.to_string())
                    .unwrap_or_default();
                let count = parser.attribute_count();
                match tag.as_str() {
                    "manifest" => {
                        for i in 0..count {
                            let Some(attr) = parser.attribute(i) else { continue };
                            let name = attr.name()?.to_string();
                            match name.as_str() {
                                "package" => {
                                    if let Some(v) = attr_string(&parser, i) {
                                        out.package = v;
                                    }
                                }
                                "versionCode" => out.version_code = attr_string(&parser, i),
                                "versionName" => out.version_name = attr_string(&parser, i),
                                _ => {}
                            }
                        }
                    }
                    "application" => {
                        for i in 0..count {
                            let Some(attr) = parser.attribute(i) else { continue };
                            match attr.name()?.to_string().as_str() {
                                "name" => {
                                    if let Some(v) = attr_string(&parser, i) {
                                        out.application = Some(v);
                                    }
                                }
                                "theme" => {
                                    if let Typed::Reference(id) = attr.value.typed() {
                                        out.app_theme = Some(id as i32);
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                    "uses-sdk" => {
                        for i in 0..count {
                            let Some(attr) = parser.attribute(i) else { continue };
                            let name = attr.name()?.to_string();
                            match name.as_str() {
                                "minSdkVersion" => out.min_sdk = attr_string(&parser, i),
                                "targetSdkVersion" => out.target_sdk = attr_string(&parser, i),
                                _ => {}
                            }
                        }
                    }
                    "uses-permission" => {
                        for i in 0..count {
                            let Some(attr) = parser.attribute(i) else { continue };
                            if attr.name()? == "name"
                                && let Some(v) = attr_string(&parser, i)
                            {
                                out.permissions.push(v);
                            }
                        }
                    }
                    "activity" | "activity-alias" => {
                        current_activity = None;
                        current_target = None;
                        for i in 0..count {
                            let Some(attr) = parser.attribute(i) else { continue };
                            match attr.name()?.to_string().as_str() {
                                "name" => current_activity = attr_string(&parser, i),
                                "targetActivity" => current_target = attr_string(&parser, i),
                                _ => {}
                            }
                        }
                        has_main = false;
                        has_launcher = false;
                    }
                    "action" => {
                        for i in 0..count {
                            let Some(attr) = parser.attribute(i) else { continue };
                            if attr.name()? == "name"
                                && attr_string(&parser, i).as_deref()
                                    == Some("android.intent.action.MAIN")
                            {
                                has_main = true;
                            }
                        }
                    }
                    "category" => {
                        for i in 0..count {
                            let Some(attr) = parser.attribute(i) else { continue };
                            if attr.name()? == "name"
                                && attr_string(&parser, i).as_deref()
                                    == Some("android.intent.category.LAUNCHER")
                            {
                                has_launcher = true;
                            }
                        }
                    }
                    _ => {}
                }
            }
            Event::EndTag => {
                let tag = parser
                    .name()?
                    .map(|s| s.to_string())
                    .unwrap_or_default();
                if tag == "activity" || tag == "activity-alias" {
                    if has_main && has_launcher {
                        if let Some(raw) = current_target.take().or_else(|| current_activity.take()) {
                            let resolved = expand_class_name(&out.package, &raw);
                            if !out.launchers.contains(&resolved) {
                                out.launchers.push(resolved);
                            }
                        }
                    }
                    current_activity = None;
                    current_target = None;
                    has_main = false;
                    has_launcher = false;
                }
            }
            Event::EndDocument => break,
            _ => {}
        }
    }
    if let Some(raw_app) = out.application.take() {
        out.application = Some(expand_class_name(&out.package, &raw_app));
    }
    Ok(out)
}

fn expand_class_name(package: &str, name: &str) -> String {
    if name.starts_with('.') {
        format!("{package}{name}")
    } else if !name.contains('.') && !package.is_empty() {
        format!("{package}.{name}")
    } else {
        name.to_owned()
    }
}

fn read_manifest_from_zip(
    archive: &mut ZipArchive<File>,
) -> Result<ManifestSummary, Box<dyn std::error::Error>> {
    let mut entry = archive.by_name("AndroidManifest.xml")?;
    let mut bytes = Vec::with_capacity(entry.size() as usize);
    entry.read_to_end(&mut bytes)?;
    parse_manifest(&bytes)
}

fn is_dex_entry(name: &str) -> bool {
    !name.contains('/') && name.starts_with("classes") && name.ends_with(".dex")
}

fn cmd_inspect(apk_path: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let mut file = File::open(apk_path)?;
    let size_bytes = file.metadata()?.len();
    let sign = signing::signers(&mut file);
    let mut archive = ZipArchive::new(file)?;
    let manifest = read_manifest_from_zip(&mut archive)?;

    let mut dex_files: Vec<(String, u64)> = Vec::new();
    let mut native_libs: BTreeMap<String, Vec<(String, u64)>> = BTreeMap::new();
    for i in 0..archive.len() {
        let entry = archive.by_index(i)?;
        let name = entry.name()?.into_owned();
        if is_dex_entry(&name) {
            dex_files.push((name, entry.size()));
        } else if let Some(rest) = name.strip_prefix("lib/")
            && let Some((abi, lib)) = rest.split_once('/')
            && !lib.is_empty()
        {
            native_libs
                .entry(abi.to_owned())
                .or_default()
                .push((lib.to_owned(), entry.size()));
        }
    }
    dex_files.sort();
    let abis: BTreeSet<String> = native_libs.keys().cloned().collect();
    let abi_kind = classify_abis(&abis);

    println!("APK: {}", apk_path.display());
    println!("  size:        {:.2} MB ({size_bytes} bytes)", size_bytes as f64 / 1_048_576.0);
    println!("  package:     {}", manifest.package);
    println!(
        "  version:     {} (code {})",
        manifest.version_name.as_deref().unwrap_or("?"),
        manifest.version_code.as_deref().unwrap_or("?")
    );
    println!(
        "  sdk:         min={}, target={}",
        manifest.min_sdk.as_deref().unwrap_or("?"),
        manifest.target_sdk.as_deref().unwrap_or("?")
    );
    println!("  launchers:   {}", manifest.launchers.join(", "));
    println!("  permissions: {}", manifest.permissions.len());
    match sign {
        Ok(Some(s)) => println!(
            "  signature:   OK (scheme v{}, {} signer cert(s))",
            s.scheme,
            s.certs.len()
        ),
        Ok(None) => println!("  signature:   no v2/v3 block"),
        Err(e) => println!("  signature:   INVALID ({e})"),
    }
    println!("  dex_files:   {}", dex_files.len());
    for (name, len) in &dex_files {
        println!("    - {name} ({:.1} KB)", *len as f64 / 1024.0);
    }
    println!("  abi_kind:    {}", abi_kind.label());
    for (abi, libs) in &native_libs {
        println!("    - {abi}: {} lib(s)", libs.len());
        for (lib, len) in libs {
            let entry_path = format!("lib/{abi}/{lib}");
            let mut detail = format!("dll={}", elf_loader::windows_dll_name(lib));
            if let Ok(mut entry) = archive.by_name(&entry_path) {
                let mut bytes = Vec::with_capacity(entry.size() as usize);
                if entry.read_to_end(&mut bytes).is_ok()
                    && let Ok(info) = elf_loader::parse_elf64(&bytes)
                {
                    let arm = if info.needs_arm_translation() { "ARM-bridge" } else { "native" };
                    detail = format!(
                        "elf={} ({arm}), bionic={}, app={}, dll={}",
                        info.arch_label(),
                        info.bionic_deps.len(),
                        info.app_deps.len(),
                        elf_loader::windows_dll_name(lib)
                    );
                }
            }
            println!("        * {lib} ({:.1} KB) [{detail}]", *len as f64 / 1024.0);
        }
    }
    Ok(())
}

fn cmd_translate(
    apk_path: &Path,
    out_override: Option<&Path>,
) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let started = Instant::now();
    let file = File::open(apk_path)?;
    let mut archive = ZipArchive::new(file)?;
    let manifest = read_manifest_from_zip(&mut archive)?;

    let mut dex_names: Vec<String> = Vec::new();
    for i in 0..archive.len() {
        let entry = archive.by_index(i)?;
        let name = entry.name()?.into_owned();
        if is_dex_entry(&name) {
            dex_names.push(name);
        }
    }
    dex_names.sort();
    if dex_names.is_empty() {
        return Err("APK contains no classes*.dex".into());
    }

    let mut dexes: Vec<Dex> = Vec::with_capacity(dex_names.len());
    for name in &dex_names {
        let mut entry = archive.by_name(name)?;
        let mut bytes = Vec::with_capacity(entry.size() as usize);
        entry.read_to_end(&mut bytes)?;
        let dex = Dex::parse(&bytes)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("{name}: {e}")))?;
        dexes.push(dex);
    }

    let out_path = match out_override {
        Some(p) => p.to_owned(),
        None => {
            let pfx = prefix::Prefix::from_env()?;
            let pkg = if manifest.package.is_empty() {
                "unknown"
            } else {
                &manifest.package
            };
            pfx.app_dir(pkg).join("classes.jar")
        }
    };
    if let Some(parent) = out_path.parent() {
        fs::create_dir_all(parent)?;
    }

    let app = App::new(&dexes, &NoClassInfo);
    let out_file = File::create(&out_path)?;
    let mut jar = ZipWriter::new(out_file);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    let mut total_classes = 0usize;
    let mut clean_classes = 0usize;
    let mut classes_with_fallback_methods = 0usize;
    let mut fallback_classes = 0usize;
    let mut fallback_method_count = 0usize;
    let mut unwriteable_classes = 0usize;
    let mut samples: Vec<String> = Vec::new();

    for (dex_idx, dex) in dexes.iter().enumerate() {
        let translator = Translator::new(&app, dex_idx);
        for class_idx in 0..dex.classes.len() {
            total_classes += 1;
            match translator.translate_class_lenient(class_idx) {
                Ok(tr) => {
                    if tr.fallbacks.is_empty() {
                        clean_classes += 1;
                    } else if tr.fallbacks.iter().any(|f| f.class) {
                        fallback_classes += 1;
                        if samples.len() < 5 {
                            samples.push(tr.fallbacks[0].to_string());
                        }
                    } else {
                        classes_with_fallback_methods += 1;
                        fallback_method_count += tr.fallbacks.len();
                        if samples.len() < 5 {
                            samples.push(tr.fallbacks[0].to_string());
                        }
                    }
                    let entry_name = format!("{}.class", tr.name);
                    jar.start_file(entry_name, opts)?;
                    jar.write_all(&tr.bytes)?;
                }
                Err(e) => {
                    unwriteable_classes += 1;
                    if samples.len() < 5 {
                        samples.push(format!("class#{class_idx}: {e}"));
                    }
                }
            }
        }
    }
    jar.finish()?;
    let jar_size = fs::metadata(&out_path)?.len();
    let elapsed_ms = started.elapsed().as_millis();

    println!("Translated {} ({})", apk_path.display(), manifest.package);
    println!("  dex_files:         {}", dex_names.len());
    println!("  total_classes:     {total_classes}");
    println!("  clean_classes:     {clean_classes}");
    println!("  partial_classes:   {classes_with_fallback_methods} ({fallback_method_count} fallback method(s))");
    println!("  fallback_classes:  {fallback_classes}");
    println!("  unwriteable:       {unwriteable_classes}");
    println!("  output_jar:        {}", out_path.display());
    println!("  jar_size:          {:.2} MB ({jar_size} bytes)", jar_size as f64 / 1_048_576.0);
    println!("  elapsed_ms:        {elapsed_ms}");
    if !samples.is_empty() {
        println!("  sample_fallbacks:");
        for s in samples {
            println!("    - {s}");
        }
    }
    Ok(out_path)
}

fn resolve_jdk_candidate(candidate: &Path) -> Option<PathBuf> {
    if candidate.join(platform::jvm_library_relpath()).is_file() {
        return Some(candidate.to_owned());
    }
    let entries = fs::read_dir(candidate).ok()?;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() && p.join(platform::jvm_library_relpath()).is_file() {
            return Some(p);
        }
    }
    None
}

fn find_java_home() -> Option<PathBuf> {
    if let Some(root) = prefix::system_install()
        && let Some(found) = resolve_jdk_candidate(&root.join("jre"))
    {
        return Some(found);
    }
    if let Some(home) = env::var_os("DROIDUIN_JAVA_HOME").filter(|v| !v.is_empty())
        && let Some(found) = resolve_jdk_candidate(Path::new(&home))
    {
        return Some(found);
    }
    if let Ok(pfx) = prefix::Prefix::from_env() {
        for sub in ["jdk25", "jdk21"] {
            if let Some(found) = resolve_jdk_candidate(&pfx.root.join(sub)) {
                return Some(found);
            }
        }
    }
    if let Some(home) = env::var_os("JAVA_HOME").filter(|v| !v.is_empty())
        && let Some(found) = resolve_jdk_candidate(Path::new(&home))
    {
        return Some(found);
    }
    let java = find_java_on_path()?;
    let home = java.parent()?.parent()?.to_owned();
    home.join(platform::jvm_library_relpath())
        .is_file()
        .then_some(home)
}

fn find_framework_jar(pfx: &prefix::Prefix) -> Option<PathBuf> {
    if let Some(root) = prefix::system_install() {
        let bundled = root.join("system/framework/framework.jar");
        if bundled.is_file() {
            return Some(bundled);
        }
    }
    let installed = pfx.system_framework().join("framework.jar");
    if installed.is_file() {
        return Some(installed);
    }
    let local = PathBuf::from("target/framework/framework.jar");
    local.is_file().then_some(local)
}

fn find_framework_res_apk(pfx: &prefix::Prefix) -> Option<PathBuf> {
    if let Some(root) = prefix::system_install() {
        let bundled = root.join("system/framework/framework-res.apk");
        if bundled.is_file() {
            return Some(bundled);
        }
    }
    let installed = pfx.system_framework().join("framework-res.apk");
    if installed.is_file() {
        return Some(installed);
    }
    let local = PathBuf::from("target/framework/framework-res.apk");
    local.is_file().then_some(local)
}

#[cfg(windows)]
fn prepare_jvm_dll_search_path(java_home: &Path, lib_dir: Option<&Path>) {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetDllDirectoryW(path: *const u16) -> i32;
    }
    let bin = java_home.join("bin");
    let wide: Vec<u16> = bin.to_string_lossy().encode_utf16().chain([0]).collect();
    unsafe {
        SetDllDirectoryW(wide.as_ptr());
    }
    let current = env::var_os("PATH").unwrap_or_default();
    let mut paths = Vec::new();
    if let Some(dir) = lib_dir {
        paths.push(dir.to_owned());
    }
    paths.push(bin.join("server"));
    paths.push(bin);
    paths.extend(env::split_paths(&current));
    if let Ok(joined) = env::join_paths(paths) {
        unsafe { env::set_var("PATH", joined) };
    }
}

#[cfg(not(windows))]
fn prepare_jvm_dll_search_path(_java_home: &Path, _lib_dir: Option<&Path>) {}

extern "system" fn native_loader_nload(
    mut env: JNIEnv<'_>,
    _cls: JClass<'_>,
    path: JString<'_>,
    _loader: JObject<'_>,
) -> jlong {
    let path_str: String = match env.get_string(&path) {
        Ok(s) => s.into(),
        Err(e) => {
            let _ = env.throw_new("java/lang/UnsatisfiedLinkError", format!("bad path: {e}"));
            return 0;
        }
    };
    let lib = match unsafe { libloading::Library::new(&path_str) } {
        Ok(l) => Box::leak(Box::new(l)),
        Err(e) => {
            let mut detail = format!("loading {path_str}: {e}");
            if path_str.ends_with(".so")
                && let Ok(bytes) = fs::read(&path_str)
                && let Ok(info) = elf_loader::parse_elf64(&bytes)
            {
                if info.machine == elf_loader::EM_X86_64
                    && let Ok(loaded) = elf_loader::LoadedElf::load(&bytes)
                    && loaded.unresolved().is_empty()
                {
                    let on_load = loaded.symbol_addr("JNI_OnLoad").unwrap_or(0) as jlong;
                    Box::leak(Box::new(loaded));
                    println!("[native] loaded x86_64 ELF via Bionic->UCRT shim: {path_str}");
                    return on_load;
                }
                let (shimmed, missing) = elf_loader::parse_elf64_symbols(&bytes)
                    .map(|s| elf_loader::classify_imports(&s.undefined_imports))
                    .unwrap_or_default();
                let arm = if info.needs_arm_translation() {
                    "ARM-bridge"
                } else {
                    "native"
                };
                detail = format!(
                    "loading {path_str}: ELF {} ({arm}), bionic_deps={}, shimmed_imports={}, unshimmed={}, dll_target={}",
                    info.arch_label(),
                    info.bionic_deps.len(),
                    shimmed.len(),
                    missing.len(),
                    elf_loader::windows_dll_name(&path_str)
                );
            }
            let _ = env.throw_new("java/lang/UnsatisfiedLinkError", detail);
            return 0;
        }
    };
    println!("[native] loaded DLL: {path_str}");
    match unsafe { lib.get::<*const c_void>(b"JNI_OnLoad\0") } {
        Ok(sym) => *sym as usize as jlong,
        Err(_) => 0,
    }
}

extern "system" fn native_loader_exit(_env: JNIEnv<'_>, _cls: JClass<'_>) {}

struct JarHandle {
    entries: BTreeMap<String, Box<[u8]>>,
}

extern "system" fn class_jar_open(
    mut env: JNIEnv<'_>,
    _cls: JClass<'_>,
    path: JString<'_>,
) -> jlong {
    let path_str: String = match env.get_string(&path) {
        Ok(s) => s.into(),
        Err(e) => {
            let _ = env.throw_new("java/io/IOException", format!("bad jar path: {e}"));
            return 0;
        }
    };
    let file = match File::open(&path_str) {
        Ok(f) => f,
        Err(e) => {
            let _ = env.throw_new("java/io/IOException", format!("{path_str}: {e}"));
            return 0;
        }
    };
    let mut archive = match ZipArchive::new(file) {
        Ok(a) => a,
        Err(e) => {
            let _ = env.throw_new("java/io/IOException", format!("{path_str}: {e}"));
            return 0;
        }
    };
    let mut entries = BTreeMap::new();
    for i in 0..archive.len() {
        if let Ok(mut entry) = archive.by_index(i)
            && let Ok(name) = entry.name()
        {
            let name = name.into_owned();
            if !name.ends_with('/') {
                let mut data = Vec::with_capacity(entry.size() as usize);
                if entry.read_to_end(&mut data).is_ok() {
                    entries.insert(name, data.into_boxed_slice());
                }
            }
        }
    }
    Box::into_raw(Box::new(JarHandle { entries })) as usize as jlong
}

extern "system" fn class_jar_find(
    mut env: JNIEnv<'_>,
    _cls: JClass<'_>,
    handle: jlong,
    entry: JString<'_>,
) -> jni::sys::jobject {
    if handle == 0 {
        return ptr::null_mut();
    }
    let Ok(name) = env.get_string(&entry) else {
        return ptr::null_mut();
    };
    let name: String = name.into();
    let jar = unsafe { &*(handle as usize as *const JarHandle) };
    let Some(bytes) = jar.entries.get(&name) else {
        return ptr::null_mut();
    };
    match unsafe { env.new_direct_byte_buffer(bytes.as_ptr() as *mut u8, bytes.len()) } {
        Ok(buf) => buf.into_raw(),
        Err(_) => ptr::null_mut(),
    }
}

extern "system" fn class_jar_has(
    mut env: JNIEnv<'_>,
    _cls: JClass<'_>,
    handle: jlong,
    entry: JString<'_>,
) -> jni::sys::jboolean {
    if handle == 0 {
        return 0;
    }
    let Ok(name) = env.get_string(&entry) else {
        return 0;
    };
    let name: String = name.into();
    let jar = unsafe { &*(handle as usize as *const JarHandle) };
    if name.ends_with('/') {
        jar.entries.keys().any(|k| k.starts_with(&name)) as jni::sys::jboolean
    } else {
        jar.entries.contains_key(&name) as jni::sys::jboolean
    }
}

extern "system" fn class_jar_close(_env: JNIEnv<'_>, _cls: JClass<'_>, handle: jlong) {
    if handle != 0 {
        unsafe {
            drop(Box::from_raw(handle as usize as *mut JarHandle));
        }
    }
}

extern "system" fn class_jar_framework_may_have(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _name: JString<'_>,
) -> jni::sys::jboolean {
    1
}

struct WinMessageQueue {
    woken: Mutex<bool>,
    cv: Condvar,
    polling: AtomicBool,
}

extern "system" fn mq_native_init(_env: JNIEnv<'_>, _cls: JClass<'_>) -> jlong {
    let mq = Box::new(WinMessageQueue {
        woken: Mutex::new(false),
        cv: Condvar::new(),
        polling: AtomicBool::new(false),
    });
    Box::into_raw(mq) as usize as jlong
}

extern "system" fn mq_native_destroy(_env: JNIEnv<'_>, _cls: JClass<'_>, ptr: jlong) {
    if ptr != 0 {
        unsafe {
            drop(Box::from_raw(ptr as usize as *mut WinMessageQueue));
        }
    }
}

extern "system" fn mq_native_poll_once(
    _env: JNIEnv<'_>,
    _obj: JObject<'_>,
    ptr: jlong,
    timeout_ms: jint,
) {
    if ptr == 0 || timeout_ms == 0 {
        return;
    }
    let mq = unsafe { &*(ptr as usize as *const WinMessageQueue) };
    mq.polling.store(true, Ordering::Release);
    if let Ok(mut woken) = mq.woken.lock() {
        if !*woken {
            if timeout_ms < 0 {
                drop(mq.cv.wait(woken));
            } else {
                let _ = mq
                    .cv
                    .wait_timeout(woken, Duration::from_millis(timeout_ms as u64));
            }
        } else {
            *woken = false;
        }
    }
    mq.polling.store(false, Ordering::Release);
}

extern "system" fn mq_native_wake(_env: JNIEnv<'_>, _cls: JClass<'_>, ptr: jlong) {
    if ptr == 0 {
        return;
    }
    let mq = unsafe { &*(ptr as usize as *const WinMessageQueue) };
    if let Ok(mut woken) = mq.woken.lock() {
        *woken = true;
        mq.cv.notify_all();
    }
}

extern "system" fn mq_native_is_polling(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    ptr: jlong,
) -> jni::sys::jboolean {
    if ptr == 0 {
        return 0;
    }
    let mq = unsafe { &*(ptr as usize as *const WinMessageQueue) };
    mq.polling.load(Ordering::Acquire) as jni::sys::jboolean
}

extern "system" fn binder_native_open(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _pkg: JString<'_>,
) -> jint {
    -1
}

extern "system" fn binder_native_send(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _fd: jint,
    _head: jni::objects::JByteArray<'_>,
    _head_len: jint,
    _data: jni::objects::JByteArray<'_>,
    _data_len: jint,
    _fds: jni::objects::JIntArray<'_>,
    _fd_count: jint,
) -> jint {
    -1
}

extern "system" fn binder_native_recv(
    _env: JNIEnv<'_>,
    _cls: JClass<'_>,
    _fd: jint,
    _fds_out: jni::objects::JIntArray<'_>,
) -> jni::sys::jbyteArray {
    ptr::null_mut()
}

fn register_native_loader(env: &mut JNIEnv<'_>) -> Result<(), Box<dyn std::error::Error>> {
    let cls = env.find_class("droiduin/runtime/NativeLoader")?;
    let methods = [
        NativeMethod {
            name: "nLoad".into(),
            sig: "(Ljava/lang/String;Ljava/lang/ClassLoader;)J".into(),
            fn_ptr: native_loader_nload as *mut c_void,
        },
        NativeMethod {
            name: "nRunExitHandlers".into(),
            sig: "()V".into(),
            fn_ptr: native_loader_exit as *mut c_void,
        },
    ];
    env.register_native_methods(cls, &methods)?;

    let cj = env.find_class("dalvik/system/ClassJar")?;
    let cj_methods = [
        NativeMethod {
            name: "nativeOpen".into(),
            sig: "(Ljava/lang/String;)J".into(),
            fn_ptr: class_jar_open as *mut c_void,
        },
        NativeMethod {
            name: "nativeFind".into(),
            sig: "(JLjava/lang/String;)Ljava/nio/ByteBuffer;".into(),
            fn_ptr: class_jar_find as *mut c_void,
        },
        NativeMethod {
            name: "nativeHas".into(),
            sig: "(JLjava/lang/String;)Z".into(),
            fn_ptr: class_jar_has as *mut c_void,
        },
        NativeMethod {
            name: "nativeClose".into(),
            sig: "(J)V".into(),
            fn_ptr: class_jar_close as *mut c_void,
        },
        NativeMethod {
            name: "nativeFrameworkMayHave".into(),
            sig: "(Ljava/lang/String;)Z".into(),
            fn_ptr: class_jar_framework_may_have as *mut c_void,
        },
    ];
    env.register_native_methods(cj, &cj_methods)?;

    let mq = env.find_class("android/os/MessageQueue")?;
    let mq_methods = [
        NativeMethod {
            name: "nativeInit".into(),
            sig: "()J".into(),
            fn_ptr: mq_native_init as *mut c_void,
        },
        NativeMethod {
            name: "nativeDestroy".into(),
            sig: "(J)V".into(),
            fn_ptr: mq_native_destroy as *mut c_void,
        },
        NativeMethod {
            name: "nativePollOnce".into(),
            sig: "(JI)V".into(),
            fn_ptr: mq_native_poll_once as *mut c_void,
        },
        NativeMethod {
            name: "nativeWake".into(),
            sig: "(J)V".into(),
            fn_ptr: mq_native_wake as *mut c_void,
        },
        NativeMethod {
            name: "nativeIsPolling".into(),
            sig: "(J)Z".into(),
            fn_ptr: mq_native_is_polling as *mut c_void,
        },
    ];
    env.register_native_methods(mq, &mq_methods)?;
    let bt = env.find_class("android/os/BinderTransport")?;
    let bt_methods = [
        NativeMethod {
            name: "nativeOpen".into(),
            sig: "(Ljava/lang/String;)I".into(),
            fn_ptr: binder_native_open as *mut c_void,
        },
        NativeMethod {
            name: "nativeSend".into(),
            sig: "(I[BI[BI[II)I".into(),
            fn_ptr: binder_native_send as *mut c_void,
        },
        NativeMethod {
            name: "nativeRecv".into(),
            sig: "(I[I)[B".into(),
            fn_ptr: binder_native_recv as *mut c_void,
        },
    ];
    env.register_native_methods(bt, &bt_methods)?;
    resources::register(env).map_err(|e| format!("resources::register: {e} ({})", java_exc_summary(env)))?;
    xml_jni::register(env).map_err(|e| format!("xml_jni::register: {e} ({})", java_exc_summary(env)))?;
    packages_jni::register(env).map_err(|e| format!("packages_jni::register: {e} ({})", java_exc_summary(env)))?;
    display_jni::register(env).map_err(|e| format!("display_jni::register: {e} ({})", java_exc_summary(env)))?;
    graphics_jni::register(env).map_err(|e| format!("graphics_jni::register: {e} ({})", java_exc_summary(env)))?;
    bitmap_jni::register(env).map_err(|e| format!("bitmap_jni::register: {e} ({})", java_exc_summary(env)))?;
    webview_jni::register(env).map_err(|e| format!("webview_jni::register: {e} ({})", java_exc_summary(env)))?;
    Ok(())
}

fn java_exc_summary(env: &mut JNIEnv<'_>) -> String {
    let Ok(exc) = env.exception_occurred() else {
        return "unknown error".into();
    };
    let _ = env.exception_clear();
    if exc.is_null() {
        return "unknown error".into();
    }
    let mut cur: JObject<'_> = exc.into();
    for _ in 0..4 {
        let next = env
            .call_method(&cur, "getCause", "()Ljava/lang/Throwable;", &[])
            .ok()
            .and_then(|v| v.l().ok())
            .filter(|o| !o.is_null());
        match next {
            Some(c) => cur = c,
            None => break,
        }
    }
    let msg = env
        .call_method(&cur, "toString", "()Ljava/lang/String;", &[])
        .ok()
        .and_then(|v| v.l().ok())
        .and_then(|s| env.get_string(&JString::from(s)).ok().map(String::from))
        .unwrap_or_else(|| "unknown error".into());
    if let Ok(st_arr) = env
        .call_method(&cur, "getStackTrace", "()[Ljava/lang/StackTraceElement;", &[])
        .and_then(|v| v.l())
        && !st_arr.is_null()
        && let Ok(top) = env.get_object_array_element(jni::objects::JObjectArray::from(st_arr), 0)
        && !top.is_null()
        && let Ok(top_s) = env
            .call_method(&top, "toString", "()Ljava/lang/String;", &[])
            .and_then(|v| v.l())
        && let Ok(s) = env.get_string(&JString::from(top_s))
    {
        return format!("{msg} @ {}", String::from(s));
    }
    msg
}

fn cmd_demo_window(max_frames: Option<u32>) -> Result<(), Box<dyn std::error::Error>> {
    run_win32_window("Droiduin Windows (Win32 BGRA presenter)", max_frames)
}

fn run_win32_window(title: &str, max_frames: Option<u32>) -> Result<(), Box<dyn std::error::Error>> {
    let mut window = HostWindow::create(WindowConfig {
        title: title.to_owned(),
        width: 405,
        height: 720,
    })?;
    let mut buf: Vec<u8> = Vec::new();
    let mut frame: u32 = 0;
    let frame_time = std::time::Duration::from_millis(16);
    println!("[demo-window] opened hwnd=0x{:X} dpi={:.2}x", window.hwnd(), window.dpi_scale());
    loop {
        let started = Instant::now();
        let mut closing = false;
        for ev in window.poll_events() {
            if matches!(ev, HostEvent::Close) {
                closing = true;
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
        let box_x = (((frame * 4) % (w + 120)) as i32) - 60;
        let mid_y = h as i32 / 2;
        for y in 0..h as i32 {
            let t = y as f32 / h.max(1) as f32;
            let r = (0x38 as f32 + (0xD0 - 0x38) as f32 * t) as u8;
            let g = (0x1E as f32 + (0xBC - 0x1E) as f32 * t) as u8;
            let b = (0x72 as f32 + (0xFF - 0x72) as f32 * t) as u8;
            let in_y = (y - mid_y).abs() < 48;
            for x in 0..w as i32 {
                let idx = ((y as u32 * w + x as u32) * 4) as usize;
                if in_y && (x - box_x).abs() < 48 {
                    buf[idx..idx + 4].copy_from_slice(&[0xFF, 0xFF, 0xFF, 0xFF]);
                } else {
                    buf[idx..idx + 4].copy_from_slice(&[b, g, r, 0xFF]);
                }
            }
        }
        window.present_bgra(&buf, w, h)?;
        frame += 1;
        if let Some(limit) = max_frames
            && frame >= limit
        {
            break;
        }
        if let Some(wait) = frame_time.checked_sub(started.elapsed()) {
            std::thread::sleep(wait);
        }
    }
    println!("[demo-window] presented {frame} frame(s), exiting OK");
    Ok(())
}

fn cmd_run_jvm(
    apk_path: &Path,
    lib_dir: Option<&Path>,
    show_window: bool,
    max_frames: Option<u32>,
) -> Result<(), Box<dyn std::error::Error>> {
    let java_home =
        find_java_home().ok_or("no JDK found: set JAVA_HOME or put java on PATH")?;
    let jvm_lib = java_home.join(platform::jvm_library_relpath());
    let file = File::open(apk_path)?;
    let mut archive = ZipArchive::new(file)?;
    let manifest = read_manifest_from_zip(&mut archive)?;
    drop(archive);

    let pfx = prefix::Prefix::from_env()?;
    let pkg = if manifest.package.is_empty() {
        "unknown"
    } else {
        &manifest.package
    };
    let jar_path = pfx.app_dir(pkg).join("classes.jar");
    if !jar_path.is_file() {
        println!("[run-jvm] translating APK to {} ...", jar_path.display());
        cmd_translate(apk_path, Some(&jar_path))?;
    } else {
        println!("[run-jvm] using cached {}", jar_path.display());
    }

    println!("[run-jvm] loading JVM library: {}", jvm_lib.display());
    prepare_jvm_dll_search_path(&java_home, lib_dir);
    let lib: &'static libloading::Library =
        Box::leak(Box::new(unsafe { libloading::Library::new(&jvm_lib) }?));
    let create: libloading::Symbol<CreateJavaVm> =
        unsafe { lib.get(b"JNI_CreateJavaVM\0")? };

    let fw_jar = find_framework_jar(&pfx);
    let classpath = match &fw_jar {
        Some(fw) => fw.display().to_string(),
        None => jar_path.display().to_string(),
    };
    let mut opt_strings = vec![CString::new(format!("-Djava.class.path={classpath}"))?];
    if let Some(dir) = lib_dir {
        opt_strings.push(CString::new(format!("-Djava.library.path={}", dir.display()))?);
    }
    let mut jvm_opts: Vec<JavaVMOption> = opt_strings
        .iter()
        .map(|s| JavaVMOption {
            optionString: s.as_ptr() as *mut _,
            extraInfo: ptr::null_mut(),
        })
        .collect();
    let mut vm_args = JavaVMInitArgs {
        version: JNI_VERSION_1_6,
        nOptions: jvm_opts.len() as jint,
        options: jvm_opts.as_mut_ptr(),
        ignoreUnrecognized: 1,
    };
    let mut raw_vm: *mut jni::sys::JavaVM = ptr::null_mut();
    let mut raw_env: *mut c_void = ptr::null_mut();
    let rc = unsafe {
        create(
            &mut raw_vm,
            &mut raw_env,
            (&mut vm_args as *mut JavaVMInitArgs).cast(),
        )
    };
    if rc != JNI_OK || raw_vm.is_null() {
        return Err(format!("JNI_CreateJavaVM failed with code {rc}").into());
    }

    let vm = unsafe { JavaVM::from_raw(raw_vm)? };
    let mut env = vm.attach_current_thread()?;
    let get_prop = |env: &mut jni::JNIEnv<'_>, key: &str| -> String {
        let Ok(k) = env.new_string(key) else {
            return "?".into();
        };
        let Ok(val) = env.call_static_method(
            "java/lang/System",
            "getProperty",
            "(Ljava/lang/String;)Ljava/lang/String;",
            &[JValue::Object(&JObject::from(k))],
        ) else {
            let _ = env.exception_clear();
            return "?".into();
        };
        match val.l() {
            Ok(obj) if !obj.is_null() => env
                .get_string(&JString::from(obj))
                .map(|s| s.into())
                .unwrap_or_else(|_| "?".into()),
            _ => "?".into(),
        }
    };

    println!("[run-jvm] JVM started OK!");
    println!("  java.version: {}", get_prop(&mut env, "java.version"));
    println!("  java.vm.name: {}", get_prop(&mut env, "java.vm.name"));
    println!("  package:      {}", manifest.package);
    println!(
        "  framework:    {}",
        fw_jar
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "(missing)".into())
    );
    println!("  classpath:    {classpath}");
    println!("  java.lib.path: {}", get_prop(&mut env, "java.library.path"));
    if let Some(dir) = lib_dir {
        println!("  lib_dir:      {}", dir.display());
    }

    let targets: Vec<String> = manifest.launchers.iter().take(2).cloned().collect();
    if fw_jar.is_some() {
        webview_jni::set_apk_path(apk_path.to_owned());
        register_native_loader(&mut env)?;
        println!("[run-jvm] registered Windows JNI hooks (NativeLoader, ClassJar, MessageQueue, BinderTransport, AssetManager, XmlBlock, InstalledPackages, Bridge, DisplayList, Bitmap, WebViewHost)");
        let prefix_data_dir = pfx.root.join("data");
        let _ = fs::create_dir_all(&prefix_data_dir);
        let pfx_data_j = env.new_string(prefix_data_dir.display().to_string())?;
        let pfx_data_file = env.new_object(
            "java/io/File",
            "(Ljava/lang/String;)V",
            &[JValue::Object(&JObject::from(pfx_data_j))],
        )?;
        let pfx_pkg_j = env.new_string(pkg)?;
        let _ = env.call_static_method(
            "android/os/Environment",
            "setDataDirectory",
            "(Ljava/io/File;Ljava/lang/String;)V",
            &[
                JValue::Object(&pfx_data_file),
                JValue::Object(&JObject::from(pfx_pkg_j)),
            ],
        );
        let main_looper = match env.call_static_method(
            "android/os/Looper",
            "prepareMainLooper",
            "()V",
            &[],
        ) {
            Ok(_) => {
                let looper = env
                    .call_static_method(
                        "android/os/Looper",
                        "getMainLooper",
                        "()Landroid/os/Looper;",
                        &[],
                    )
                    .ok()
                    .and_then(|v| v.l().ok())
                    .filter(|o| !o.is_null());
                println!(
                    "[run-jvm] Looper.prepareMainLooper(): OK (mainLooper={})",
                    looper.is_some()
                );
                looper
            }
            Err(_) => {
                let msg = java_exc_summary(&mut env);
                println!("[run-jvm] Looper.prepareMainLooper(): FAILED ({msg})");
                None
            }
        };
        let sys_loader = env
            .call_static_method(
                "java/lang/ClassLoader",
                "getSystemClassLoader",
                "()Ljava/lang/ClassLoader;",
                &[],
            )?
            .l()?;
        let name_str = env.new_string(&manifest.package)?;
        let jar_file_path = env.new_string(jar_path.display().to_string())?;
        let jar_file = env.new_object(
            "java/io/File",
            "(Ljava/lang/String;)V",
            &[JValue::Object(&JObject::from(jar_file_path))],
        )?;
        let apk_file_path = env.new_string(apk_path.display().to_string())?;
        let apk_file = env.new_object(
            "java/io/File",
            "(Ljava/lang/String;)V",
            &[JValue::Object(&JObject::from(apk_file_path))],
        )?;
        let lib_str = env.new_string(
            lib_dir
                .map(|d| d.display().to_string())
                .unwrap_or_default(),
        )?;
        let app_loader = match env.new_object(
            "dalvik/system/PathClassLoader",
            "(Ljava/lang/String;Ljava/io/File;Ljava/io/File;Ljava/lang/String;Ljava/lang/ClassLoader;)V",
            &[
                JValue::Object(&JObject::from(name_str)),
                JValue::Object(&jar_file),
                JValue::Object(&apk_file),
                JValue::Object(&JObject::from(lib_str)),
                JValue::Object(&sys_loader),
            ],
        ) {
            Ok(l) => l,
            Err(e) => {
                let _ = env.exception_describe();
                let _ = env.exception_clear();
                return Err(format!("PathClassLoader.<init> failed: {e}").into());
            }
        };
        // Set context classloader on the main thread (mirrors Launcher.java).
        if let Ok(cur_thread) = env
            .call_static_method(
                "java/lang/Thread",
                "currentThread",
                "()Ljava/lang/Thread;",
                &[],
            )
            .and_then(|v| v.l())
        {
            let _ = env.call_method(
                &cur_thread,
                "setContextClassLoader",
                "(Ljava/lang/ClassLoader;)V",
                &[JValue::Object(&app_loader)],
            );
        }
        let mut first_launcher: Option<String> = None;
        for dot_name in targets {
            let name_obj = env.new_string(&dot_name)?;
            match env.call_static_method(
                "java/lang/Class",
                "forName",
                "(Ljava/lang/String;ZLjava/lang/ClassLoader;)Ljava/lang/Class;",
                &[
                    JValue::Object(&JObject::from(name_obj)),
                    JValue::Bool(1),
                    JValue::Object(&app_loader),
                ],
            ) {
                Ok(cls_val) => {
                    println!("  PathClassLoader({dot_name}): LOADED & INITIALIZED");
                    if first_launcher.is_none() {
                        first_launcher = Some(dot_name.clone());
                    }
                    let Ok(cls_obj) = cls_val.l() else { continue };
                    let empty_classes = env.new_object_array(0, "java/lang/Class", JObject::null())?;
                    let empty_objs = env.new_object_array(0, "java/lang/Object", JObject::null())?;
                    let ctor = match env.call_method(
                        &cls_obj,
                        "getDeclaredConstructor",
                        "([Ljava/lang/Class;)Ljava/lang/reflect/Constructor;",
                        &[JValue::Object(&JObject::from(empty_classes))],
                    ) {
                        Ok(c) => match c.l() {
                            Ok(o) => o,
                            Err(_) => continue,
                        },
                        Err(_) => {
                            let msg = java_exc_summary(&mut env);
                            println!("  instantiate({dot_name}): FAILED ({msg})");
                            continue;
                        }
                    };
                    let instance = match env.call_method(
                        &ctor,
                        "newInstance",
                        "([Ljava/lang/Object;)Ljava/lang/Object;",
                        &[JValue::Object(&JObject::from(empty_objs))],
                    ) {
                        Ok(v) => match v.l() {
                            Ok(o) => o,
                            Err(_) => continue,
                        },
                        Err(_) => {
                            let msg = java_exc_summary(&mut env);
                            println!("  instantiate({dot_name}): FAILED ({msg})");
                            continue;
                        }
                    };
                    let desc = env
                        .call_method(&instance, "toString", "()Ljava/lang/String;", &[])
                        .ok()
                        .and_then(|v| v.l().ok())
                        .and_then(|s| env.get_string(&JString::from(s)).ok().map(String::from))
                        .unwrap_or_else(|| dot_name.clone());
                    println!("  instantiate({dot_name}): INSTANTIATED ({desc})");

                    // Attach ContextImpl + Application + Intent + ComponentName before onCreate.
                    if let Some(looper) = &main_looper {
                        let data_dir = pfx.data_dir(pkg);
                        let _ = fs::create_dir_all(&data_dir);
                        let pkg_j = env.new_string(pkg)?;
                        let apk_j = env.new_string(apk_path.display().to_string())?;
                        let fw_res_path = find_framework_res_apk(&pfx);
                        let fw_res_obj: JObject<'_> = if let Some(path) = fw_res_path {
                            env.new_string(path.display().to_string())?.into()
                        } else {
                            JObject::null()
                        };
                        let metrics = env.new_object("android/util/DisplayMetrics", "()V", &[])?;
                        let _ = env.set_field(&metrics, "widthPixels", "I", JValue::Int(405));
                        let _ = env.set_field(&metrics, "heightPixels", "I", JValue::Int(720));
                        let _ = env.set_field(&metrics, "density", "F", JValue::Float(1.25));
                        let _ = env.set_field(&metrics, "densityDpi", "I", JValue::Int(200));
                        let _ = env.set_field(&metrics, "scaledDensity", "F", JValue::Float(1.25));
                        let _ = env.set_field(&metrics, "xdpi", "F", JValue::Float(200.0));
                        let _ = env.set_field(&metrics, "ydpi", "F", JValue::Float(200.0));
                        let shared_res = env.new_object(
                            "droiduin/app/ContextImpl$SharedResources",
                            "(Ljava/lang/String;Ljava/lang/String;Landroid/util/DisplayMetrics;)V",
                            &[
                                JValue::Object(&JObject::from(apk_j)),
                                JValue::Object(&fw_res_obj),
                                JValue::Object(&metrics),
                            ],
                        )?;
                        // Populate Resources.sSystem via SharedResources.loadSystem() (mirrors Launcher.java).
                        if let Ok(sys_res) = env
                            .call_method(&shared_res, "loadSystem", "()Landroid/content/res/Resources;", &[])
                            .and_then(|v| v.l())
                            && !sys_res.is_null()
                        {
                            let res_cls = env.find_class("android/content/res/Resources")?;
                            if let Ok(fid) = env.get_static_field_id(
                                &res_cls,
                                "sSystem",
                                "Landroid/content/res/Resources;",
                            ) {
                                let _ = env.set_static_field(
                                    res_cls,
                                    fid,
                                    JValue::Object(&sys_res),
                                );
                            }
                        }
                        let apk_j2 = env.new_string(apk_path.display().to_string())?;
                        let data_j = env.new_string(data_dir.display().to_string())?;
                        let data_file = env.new_object(
                            "java/io/File",
                            "(Ljava/lang/String;)V",
                            &[JValue::Object(&JObject::from(data_j))],
                        )?;
                        let pkg_j_act = env.new_string(pkg)?;
                        let apk_j_act = env.new_string(apk_path.display().to_string())?;
                        let app_ctx_res = env.new_object(
                            "droiduin/app/ContextImpl",
                            "(Ljava/lang/String;Ljava/lang/String;Ljava/io/File;Ljava/lang/ClassLoader;Landroid/os/Looper;Ldroiduin/app/ContextImpl$SharedResources;)V",
                            &[
                                JValue::Object(&JObject::from(pkg_j)),
                                JValue::Object(&JObject::from(apk_j2)),
                                JValue::Object(&data_file),
                                JValue::Object(&app_loader),
                                JValue::Object(looper),
                                JValue::Object(&shared_res),
                            ],
                        );
                        let act_ctx_res = env.new_object(
                            "droiduin/app/ContextImpl",
                            "(Ljava/lang/String;Ljava/lang/String;Ljava/io/File;Ljava/lang/ClassLoader;Landroid/os/Looper;Ldroiduin/app/ContextImpl$SharedResources;)V",
                            &[
                                JValue::Object(&JObject::from(pkg_j_act)),
                                JValue::Object(&JObject::from(apk_j_act)),
                                JValue::Object(&data_file),
                                JValue::Object(&app_loader),
                                JValue::Object(looper),
                                JValue::Object(&shared_res),
                            ],
                        );
                        match (app_ctx_res, act_ctx_res) {
                            (Ok(app_ctx), Ok(act_ctx)) => {
                                let app = if let Some(app_cls_name) = &manifest.application {
                                    let jname = env.new_string(app_cls_name)?;
                                    let loaded = env
                                        .call_static_method(
                                            "java/lang/Class",
                                            "forName",
                                            "(Ljava/lang/String;ZLjava/lang/ClassLoader;)Ljava/lang/Class;",
                                            &[
                                                JValue::Object(&JObject::from(jname)),
                                                JValue::Bool(1),
                                                JValue::Object(&app_loader),
                                            ],
                                        )
                                        .ok()
                                        .and_then(|v| v.l().ok());
                                    if let Some(cls) = loaded {
                                        let empty_c = env.new_object_array(0, "java/lang/Class", JObject::null())?;
                                        let empty_o = env.new_object_array(0, "java/lang/Object", JObject::null())?;
                                        let inst = env
                                            .call_method(
                                                &cls,
                                                "getDeclaredConstructor",
                                                "([Ljava/lang/Class;)Ljava/lang/reflect/Constructor;",
                                                &[JValue::Object(&JObject::from(empty_c))],
                                            )
                                            .and_then(|c| c.l())
                                            .and_then(|ctor| {
                                                let _ = env.call_method(&ctor, "setAccessible", "(Z)V", &[JValue::Bool(1)]);
                                                env.call_method(
                                                    &ctor,
                                                    "newInstance",
                                                    "([Ljava/lang/Object;)Ljava/lang/Object;",
                                                    &[JValue::Object(&JObject::from(empty_o))],
                                                )
                                            })
                                            .and_then(|v| v.l());
                                        match inst {
                                            Ok(obj) => {
                                                println!("  Application({app_cls_name}): INSTANTIATED");
                                                obj
                                            }
                                            Err(_) => {
                                                let msg = java_exc_summary(&mut env);
                                                println!("  Application({app_cls_name}): fallback to android.app.Application ({msg})");
                                                env.new_object("android/app/Application", "()V", &[])?
                                            }
                                        }
                                    } else {
                                        let msg = java_exc_summary(&mut env);
                                        println!("  Application({app_cls_name}): fallback to android.app.Application ({msg})");
                                        env.new_object("android/app/Application", "()V", &[])?
                                    }
                                } else {
                                    env.new_object("android/app/Application", "()V", &[])?
                                };
                                let _ = env.call_method(
                                    &app,
                                    "attachBaseContext",
                                    "(Landroid/content/Context;)V",
                                    &[JValue::Object(&app_ctx)],
                                );
                                let _ = env.call_method(
                                    &app_ctx,
                                    "setOuterContext",
                                    "(Landroid/content/Context;)V",
                                    &[JValue::Object(&app)],
                                );
                                let _ = env.call_method(
                                    &app_ctx,
                                    "setApplication",
                                    "(Landroid/content/Context;)V",
                                    &[JValue::Object(&app)],
                                );
                                // Initialize Services & AppThread so Service/MediaController bindings work.
                                let pkg_pm = env.new_string(pkg)?;
                                if let Ok(pm) = env
                                    .call_method(
                                        &shared_res,
                                        "packageManager",
                                        "(Ljava/lang/String;Ljava/io/File;)Ldroiduin/app/ApplicationPackageManager;",
                                        &[
                                            JValue::Object(&JObject::from(pkg_pm)),
                                            JValue::Object(&data_file),
                                        ],
                                    )
                                    .and_then(|v| v.l())
                                    && !pm.is_null()
                                {
                                    if env
                                        .call_static_method(
                                            "droiduin/app/Services",
                                            "init",
                                            "(Landroid/app/Application;Ldroiduin/app/ContextImpl;Ldroiduin/app/ApplicationPackageManager;)V",
                                            &[
                                                JValue::Object(&app),
                                                JValue::Object(&app_ctx),
                                                JValue::Object(&pm),
                                            ],
                                        )
                                        .is_err()
                                    {
                                        let _ = env.exception_clear();
                                    }
                                }
                                if env
                                    .call_static_method(
                                        "droiduin/app/AppThread",
                                        "init",
                                        "(Landroid/os/Looper;)V",
                                        &[JValue::Object(looper)],
                                    )
                                    .is_err()
                                {
                                    let _ = env.exception_clear();
                                }
                                match env.call_method(&app, "onCreate", "()V", &[]) {
                                    Ok(_) => println!("  Application.onCreate(): OK"),
                                    Err(_) => {
                                        let msg = java_exc_summary(&mut env);
                                        println!("  Application.onCreate(): NEXT HOOK ({msg})");
                                    }
                                }
                                let _ = env.call_method(
                                    &act_ctx,
                                    "setApplication",
                                    "(Landroid/content/Context;)V",
                                    &[JValue::Object(&app)],
                                );
                                let _ = env.call_method(
                                    &act_ctx,
                                    "setOuterContext",
                                    "(Landroid/content/Context;)V",
                                    &[JValue::Object(&instance)],
                                );
                                let action_j = env.new_string("android.intent.action.MAIN")?;
                                let intent = env.new_object(
                                    "android/content/Intent",
                                    "(Ljava/lang/String;)V",
                                    &[JValue::Object(&JObject::from(action_j))],
                                )?;
                                let pkg_cn = env.new_string(pkg)?;
                                let cls_cn = env.new_string(&dot_name)?;
                                let component = env.new_object(
                                    "android/content/ComponentName",
                                    "(Ljava/lang/String;Ljava/lang/String;)V",
                                    &[
                                        JValue::Object(&JObject::from(pkg_cn)),
                                        JValue::Object(&JObject::from(cls_cn)),
                                    ],
                                )?;
                                match env.call_method(
                                    &instance,
                                    "attach",
                                    "(Landroid/content/Context;Landroid/app/Application;Landroid/content/Intent;Landroid/content/ComponentName;Ljava/lang/Runnable;)V",
                                    &[
                                        JValue::Object(&act_ctx),
                                        JValue::Object(&app),
                                        JValue::Object(&intent),
                                        JValue::Object(&component),
                                        JValue::Object(&JObject::null()),
                                    ],
                                ) {
                                    Ok(_) => {
                                        println!("  attach({dot_name}): ATTACHED OK");
                                        if let Some(theme_id) = manifest.app_theme {
                                            let _ = env.call_method(
                                                &instance,
                                                "setTheme",
                                                "(I)V",
                                                &[JValue::Int(theme_id)],
                                            );
                                            println!("  setTheme(0x{:08x}): OK", theme_id as u32);
                                        }
                                    }
                                    Err(_) => {
                                        let msg = java_exc_summary(&mut env);
                                        println!("  attach({dot_name}): NEXT HOOK ({msg})");
                                    }
                                }
                            }
                            _ => {
                                let msg = java_exc_summary(&mut env);
                                println!("  ContextImpl.<init>: FAILED ({msg})");
                            }
                        }
                    }

                    // Probe onCreate(android.os.Bundle) via reflection to surface the next hook.
                    let on_create_name = env.new_string("onCreate")?;
                    let bundle_cls = env.find_class("android/os/Bundle")?;
                    let param_types = env.new_object_array(1, "java/lang/Class", &bundle_cls)?;
                    match env.call_method(
                        &cls_obj,
                        "getDeclaredMethod",
                        "(Ljava/lang/String;[Ljava/lang/Class;)Ljava/lang/reflect/Method;",
                        &[
                            JValue::Object(&JObject::from(on_create_name)),
                            JValue::Object(&JObject::from(param_types)),
                        ],
                    ) {
                        Ok(m_val) => {
                            if let Ok(m_obj) = m_val.l() {
                                let _ = env.call_method(
                                    &m_obj,
                                    "setAccessible",
                                    "(Z)V",
                                    &[JValue::Bool(1)],
                                );
                                let args = env.new_object_array(
                                    1,
                                    "java/lang/Object",
                                    JObject::null(),
                                )?;
                                match env.call_method(
                                    &m_obj,
                                    "invoke",
                                    "(Ljava/lang/Object;[Ljava/lang/Object;)Ljava/lang/Object;",
                                    &[
                                        JValue::Object(&instance),
                                        JValue::Object(&JObject::from(args)),
                                    ],
                                ) {
                                    Ok(_) => println!("  onCreate(null): RETURNED OK"),
                                    Err(_) => {
                                        let msg = java_exc_summary(&mut env);
                                        println!("  onCreate(null): NEXT HOOK ({msg})");
                                    }
                                }
                            }
                        }
                        Err(_) => {
                            let msg = java_exc_summary(&mut env);
                            println!("  onCreate(null): NOT DECLARED ({msg})");
                        }
                    }
                }
                Err(_) => {
                    let msg = java_exc_summary(&mut env);
                    println!("  PathClassLoader({dot_name}): ERROR ({msg})");
                }
            }
        }
        if show_window {
            if let Some(url) = webview_jni::latest_resolved_url() {
                let profile = pfx.root.join("webview2-profile");
                match webview_jni::launch_webview2(&url, &profile) {
                    Ok(mut child) => {
                        println!("[webview] launched Edge WebView2: {url}");
                        if let Some(limit) = max_frames {
                            let ms = (limit as u64 * 16).max(500);
                            std::thread::sleep(Duration::from_millis(ms));
                            let _ = child.kill();
                            let _ = child.wait();
                            println!("[webview] smoke test completed ({ms} ms), exiting OK");
                        } else {
                            let _ = child.wait();
                        }
                    }
                    Err(e) => {
                        eprintln!("[webview] Edge WebView2 launch failed ({e}); falling back to Win32 window");
                        let label = first_launcher.unwrap_or_else(|| manifest.package.clone());
                        let title = format!("{} ({label}) — Droiduin Windows", manifest.package);
                        run_win32_window(&title, max_frames)?;
                    }
                }
            } else if display_jni::active_window_count() > 0 {
                let mut ticks = 0u32;
                let frame_time = Duration::from_millis(16);
                while display_jni::active_window_count() > 0 {
                    display_jni::poll_all();
                    ticks += 1;
                    if let Some(limit) = max_frames
                        && ticks >= limit
                    {
                        break;
                    }
                    std::thread::sleep(frame_time);
                }
            } else {
                let label = first_launcher.unwrap_or_else(|| manifest.package.clone());
                let title = format!("{} ({label}) — Droiduin Windows", manifest.package);
                run_win32_window(&title, max_frames)?;
            }
        }
    } else {
        for dot_name in targets {
            let cls = dot_name.replace('.', "/");
            match env.find_class(&cls) {
                Ok(_) => println!("  find_class({cls}): LOADED"),
                Err(_) => {
                    let msg = env
                        .exception_occurred()
                        .ok()
                        .and_then(|exc| {
                            let _ = env.exception_clear();
                            let s = env
                                .call_method(exc, "toString", "()Ljava/lang/String;", &[])
                                .ok()?
                                .l()
                                .ok()?;
                            env.get_string(&JString::from(s)).ok().map(String::from)
                        })
                        .unwrap_or_else(|| "unknown error".into());
                    println!("  find_class({cls}): NEEDS FRAMEWORK ({msg})");
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cli_commands() {
        let s = |xs: &[&str]| xs.iter().map(|x| (*x).to_owned()).collect::<Vec<_>>();
        assert_eq!(parse_args(&s(&["doctor"])).unwrap(), Command::Doctor);
        assert_eq!(
            parse_args(&s(&["inspect", "a.apk"])).unwrap(),
            Command::Inspect {
                apk: PathBuf::from("a.apk")
            }
        );
        assert_eq!(
            parse_args(&s(&["translate", "a.apk"])).unwrap(),
            Command::Translate {
                apk: PathBuf::from("a.apk"),
                out: None
            }
        );
        assert_eq!(
            parse_args(&s(&["translate", "a.apk", "--out", "out.jar"])).unwrap(),
            Command::Translate {
                apk: PathBuf::from("a.apk"),
                out: Some(PathBuf::from("out.jar"))
            }
        );
        assert_eq!(
            parse_args(&s(&["run-jvm", "a.apk"])).unwrap(),
            Command::RunJvm {
                apk: PathBuf::from("a.apk"),
                lib_dir: None,
                window: false,
                frames: None
            }
        );
        assert_eq!(
            parse_args(&s(&[
                "run-jvm",
                "a.apk",
                "--lib-dir",
                "libs",
                "--window",
                "--frames",
                "20"
            ]))
            .unwrap(),
            Command::RunJvm {
                apk: PathBuf::from("a.apk"),
                lib_dir: Some(PathBuf::from("libs")),
                window: true,
                frames: Some(20)
            }
        );
        assert_eq!(
            parse_args(&s(&["demo-window"])).unwrap(),
            Command::DemoWindow { frames: None }
        );
        assert_eq!(
            parse_args(&s(&["demo-window", "--frames", "15"])).unwrap(),
            Command::DemoWindow { frames: Some(15) }
        );
        assert!(parse_args(&s(&[])).is_err());
    }

    #[test]
    fn classifies_native_abis() {
        let set = |xs: &[&str]| xs.iter().map(|x| (*x).to_owned()).collect::<BTreeSet<_>>();
        assert_eq!(classify_abis(&set(&[])), AbiKind::PureJava);
        assert_eq!(classify_abis(&set(&["x86_64"])), AbiKind::X86_64Native);
        assert_eq!(classify_abis(&set(&["arm64-v8a"])), AbiKind::Arm64Bridged);
        assert_eq!(
            classify_abis(&set(&["x86_64", "arm64-v8a"])),
            AbiKind::Hybrid
        );
        assert_eq!(classify_abis(&set(&["mips"])), AbiKind::Other);
    }

    #[test]
    fn detects_root_dex_entries_only() {
        assert!(is_dex_entry("classes.dex"));
        assert!(is_dex_entry("classes2.dex"));
        assert!(!is_dex_entry("assets/classes.dex"));
        assert!(!is_dex_entry("AndroidManifest.xml"));
    }

    #[test]
    fn expands_relative_class_names() {
        assert_eq!(
            expand_class_name("com.rushtune.musik", ".MainActivity"),
            "com.rushtune.musik.MainActivity"
        );
        assert_eq!(
            expand_class_name("com.rushtune.musik", "MainActivity"),
            "com.rushtune.musik.MainActivity"
        );
        assert_eq!(
            expand_class_name("com.rushtune.musik", "com.aster.music.MainActivity"),
            "com.aster.music.MainActivity"
        );
    }
}
