//! Doctor's checks of the machine and session: the platform, the Wayland session and the JDK
//! (required); the GPU and its drivers, FFmpeg, FDK AAC, PipeWire, user namespaces, the app
//! sandbox, the display's security context, the desktop keyring and the location service
//! (optional).

use std::{env, fs, io, path::PathBuf};

use dbus_lite::{Arg, Connection, Value};
use gpu_driver::Gpu;

use super::{Check, Context, Group, Status, list};
use crate::{ffmpeg, jvm, keystore_key};

pub(super) fn required() -> Vec<Check> {
    vec![platform(), wayland(), java()]
}

pub(super) fn optional(ctx: &Context) -> Vec<Check> {
    vec![
        gpu(
            &render_nodes(),
            &gpu_driver::installed(),
            gpu_driver::user_choice(),
        ),
        ffmpeg(),
        fdk_aac(),
        pipewire(),
        libpulse(has_libpulse()),
        user_namespaces(
            crate::sandbox::no_userns(),
            crate::sandbox::probe_namespaces(),
        ),
        sandbox(ctx),
        security_context(ctx),
        keyring(),
        location(system::location_source::available()),
    ]
}

fn platform() -> Check {
    let (arch, os) = (env::consts::ARCH, env::consts::OS);
    let kernel = fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default();
    let title = "Platform";
    match (arch, os) {
        ("x86_64", "linux") if kernel_older_than(&kernel, (5, 12)) => Check::new(
            "platform",
            Group::Required,
            title,
            Status::Error,
            format!(
                "x86_64 Linux {}: Droiduin needs Linux 5.12 or newer (apps don't install or \
                 start on older kernels)",
                kernel.trim()
            ),
        ),
        ("x86_64", "linux") => Check::new(
            "platform",
            Group::Required,
            title,
            Status::Ok,
            format!("x86_64 Linux {}", kernel.trim()),
        ),
        _ => Check::new(
            "platform",
            Group::Required,
            title,
            Status::Error,
            format!("{arch} {os}: Droiduin runs on x86_64 Linux only"),
        ),
    }
}

/// Whether kernel release `release` ("6.8.0-47-generic") is older than `min` (major, minor);
/// false for a release that doesn't parse.
fn kernel_older_than(release: &str, min: (u32, u32)) -> bool {
    let mut parts = release.split(|c: char| !c.is_ascii_digit());
    let mut next = || parts.next().and_then(|p| p.parse::<u32>().ok());
    matches!((next(), next()), (Some(major), Some(minor)) if (major, minor) < min)
}

fn wayland() -> Check {
    let new =
        |status, detail: String| Check::new("wayland", Group::Required, "Wayland", status, detail);
    match system::client::wayland_socket(&system::client::display_env()) {
        Some(socket) if socket.exists() => {
            new(Status::Ok, format!("session at {}", socket.display()))
        }
        Some(socket) => new(
            Status::Warn,
            format!(
                "{} not found: apps can't open windows from here",
                socket.display()
            ),
        )
        .hint("Run Droiduin from your Wayland desktop session"),
        None => new(
            Status::Warn,
            "no Wayland session here (WAYLAND_DISPLAY is not set): apps can't open windows from \
             here"
                .to_owned(),
        )
        .hint("Run Droiduin from a Wayland desktop session, not a TTY or SSH"),
    }
}

/// The Java runtime `run` uses (`jvm::java_home`).
fn java() -> Check {
    let new = |status, detail: String| Check::new("java", Group::Required, "Java", status, detail);
    let hint = match prefix::system_install() {
        // The bundled runtime is part of the package: a reinstall restores it.
        Some(_) => format!(
            "Reinstall the Droiduin package, or set {} to a JDK {} (or newer) home",
            jvm::JAVA_HOME_ENV,
            jvm::MIN_JDK
        ),
        None => format!(
            "Install JDK {} or newer and set JAVA_HOME to it (or put its java on PATH)",
            jvm::MIN_JDK
        ),
    };
    let (home, source) = match jvm::java_home() {
        Ok(found) => found,
        Err(e) => return new(Status::Error, e.to_string()).hint(hint),
    };
    let source = source.describe();
    if let Err(e) = jvm::find_libjvm() {
        return new(Status::Error, format!("{e} ({source})")).hint(hint);
    }
    if let Err(e) = jvm::check_version(&home) {
        return new(Status::Error, e.to_string()).hint(hint);
    }
    let version = jvm::release_version(&home).unwrap_or_else(|| "of unknown version".into());
    new(
        Status::Ok,
        format!("Java {version} at {} ({source})", home.display()),
    )
}

/// The DRM render nodes, and whether this user may open each.
fn render_nodes() -> Vec<(PathBuf, bool)> {
    use rustix::fs::{Access, access};
    let mut nodes: Vec<PathBuf> = fs::read_dir("/dev/dri")
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("renderD"))
        .map(|e| e.path())
        .collect();
    nodes.sort();
    nodes
        .into_iter()
        .map(|n| {
            let open = access(&n, Access::READ_OK | Access::WRITE_OK).is_ok();
            (n, open)
        })
        .collect()
}

/// The render `nodes` and the drivers installed for the `gpus`; `steered`: the variable with
/// which the user picks drivers themselves, which can name ones not found here.
fn gpu(nodes: &[(PathBuf, bool)], gpus: &[Gpu], steered: Option<&str>) -> Check {
    let new = |status, detail: String| Check::new("gpu", Group::Optional, "GPU", status, detail);
    if nodes.is_empty() {
        return new(
            Status::Warn,
            "no GPU render node in /dev/dri: apps can't draw with the GPU".into(),
        )
        .hint("Install your GPU's kernel driver (in a container, pass /dev/dri in)");
    }
    let refused: Vec<String> = nodes
        .iter()
        .filter(|(_, open)| !open)
        .map(|(n, _)| n.display().to_string())
        .collect();
    if !refused.is_empty() {
        return new(
            Status::Warn,
            format!(
                "no access to {}: apps can't draw with that GPU",
                list(&refused)
            ),
        )
        .hint("Log in to a desktop session, or add your user to the group that owns it (render)");
    }
    let mut missing = false;
    let found: Vec<String> = gpus
        .iter()
        .map(|g| match &g.installed {
            None => format!(
                "{} (its drivers are not known to Droiduin)",
                g.kernel_driver
            ),
            Some(i) => {
                missing |= i.vulkan.is_empty() || !i.egl;
                let vulkan = match i.vulkan.is_empty() {
                    true => "no Vulkan driver found".to_owned(),
                    false => format!("Vulkan {}", i.vulkan.join(", ")),
                };
                let egl = if i.egl { "EGL" } else { "no EGL driver found" };
                format!("{} ({vulkan}; {egl})", g.kernel_driver)
            }
        })
        .collect();
    let mut detail = match found.is_empty() {
        true => "render node found, its kernel driver is not known".to_owned(),
        false => found.join(", "),
    };
    if let Some(var) = steered {
        detail = format!("{detail}; {var} picks the drivers");
    }
    match (missing, steered) {
        (true, None) => new(Status::Warn, detail).hint(
            "Install your GPU's Vulkan and OpenGL drivers from your distribution (Mesa's, or \
             NVIDIA's)",
        ),
        (true, Some(_)) => new(Status::Info, detail),
        _ if found.is_empty() => new(Status::Info, detail),
        _ => new(Status::Ok, detail),
    }
}

fn ffmpeg() -> Check {
    let title = "FFmpeg";
    match ffmpeg::api::release() {
        Ok(major) => Check::new(
            "ffmpeg",
            Group::Optional,
            title,
            Status::Ok,
            format!("FFmpeg {} (libavcodec {major})", ffmpeg_release(major)),
        ),
        Err(e) => Check::new(
            "ffmpeg",
            Group::Optional,
            title,
            Status::Warn,
            format!(
                "{e}: apps get no video codecs and only the MP3, Vorbis, FLAC and WAV audio \
                 decoders"
            ),
        )
        .hint("Install FFmpeg 6.1 or newer (libavcodec 60, 61, 62 or 63) from your distribution"),
    }
}

/// The FFmpeg release of libavcodec `major`: 60 is FFmpeg 6.1 (6.0 isn't supported), 61 is
/// FFmpeg 7, each major release since one more.
fn ffmpeg_release(major: u32) -> String {
    match major {
        60 => "6.1".to_owned(),
        _ => (major - 54).to_string(),
    }
}

fn fdk_aac() -> Check {
    let new =
        |status, detail: &str| Check::new("fdk-aac", Group::Optional, "FDK AAC", status, detail);
    match ffmpeg::fdk::available() {
        true => new(Status::Ok, "libfdk-aac.so.2 (xHE-AAC audio)"),
        false => new(
            Status::Warn,
            "libfdk-aac.so.2 not found: xHE-AAC audio (some streaming apps) plays partly or not \
             at all",
        )
        .hint("Install libfdk-aac (fdk-aac) from your distribution"),
    }
}

/// Whether libpulse loads: the WebView helper's Chromium plays and records through it.
fn has_libpulse() -> bool {
    // SAFETY: libpulse's initializers only set up its own state.
    unsafe { libloading::Library::new("libpulse.so.0") }.is_ok()
}

fn libpulse(found: bool) -> Check {
    let new =
        |status, detail: &str| Check::new("libpulse", Group::Optional, "libpulse", status, detail);
    match found {
        true => new(Status::Ok, "libpulse.so.0 (sound of web pages inside apps)"),
        false => new(
            Status::Warn,
            "libpulse.so.0 not found: web pages inside apps will be silent",
        )
        .hint(
            "Install libpulse (Arch: libpulse; Fedora: pulseaudio-libs; Debian and Ubuntu: \
             libpulse0)",
        ),
    }
}

/// PipeWire's socket, as libpipewire finds it; a socket that systemd activates counts.
/// Never connected to: a connection could start the daemon.
fn pipewire() -> Check {
    let new = |status, detail: String| {
        Check::new("pipewire", Group::Optional, "PipeWire", status, detail)
    };
    match crate::sandbox::pipewire_socket() {
        Some(socket) if socket.exists() => {
            new(Status::Ok, format!("socket at {}", socket.display()))
        }
        socket => new(
            Status::Warn,
            format!(
                "{}: apps play no sound and see no camera or microphone",
                socket.map_or("XDG_RUNTIME_DIR is not set".into(), |s| format!(
                    "{} not found",
                    s.display()
                ))
            ),
        )
        .hint("Install PipeWire and run it in your session"),
    }
}

/// Whether the sandbox's namespaces can be made here, now (`tried`), or are `off` by
/// environment. A warning, not an error: apps with
/// Full access still start, and doctor also runs in containers that refuse them.
fn user_namespaces(off: bool, tried: io::Result<()>) -> Check {
    let new = |status, detail: String| {
        Check::new(
            "user-namespaces",
            Group::Optional,
            "User namespaces",
            status,
            detail,
        )
    };
    if off {
        return new(
            Status::Warn,
            "turned off (DROIDUIN_NO_USERNS=1): every app runs unsandboxed, with your full access"
                .into(),
        )
        .hint("Unset DROIDUIN_NO_USERNS");
    }
    match tried {
        Ok(()) => new(Status::Ok, "available for the app sandbox".into()),
        Err(e) => new(
            Status::Warn,
            format!("not available ({e}): only apps with Full access start"),
        )
        .hint(NAMESPACES_HINT),
    }
}

const NAMESPACES_HINT: &str = "Allow unprivileged user namespaces on this system (a sysctl or \
                               AppArmor setting, depending on the distribution)";

/// What the last launch found (`data/system/sandbox_status`, written by `crate::sandbox`).
fn sandbox(ctx: &Context) -> Check {
    let new =
        |status, detail: String| Check::new("sandbox", Group::Optional, "Sandbox", status, detail);
    match fs::read_to_string(ctx.prefix.sandbox_status()) {
        Ok(s) if s.trim() == "ok" => new(Status::Ok, "apps run sandboxed".into()),
        Ok(s) => {
            let why = s.trim();
            let why = why.strip_prefix("unavailable: ").unwrap_or(why);
            new(
                Status::Warn,
                format!(
                    "the app sandbox can't be set up ({why}): only apps with Full access \
                     start, with your full access"
                ),
            )
            .hint(NAMESPACES_HINT)
        }
        Err(_) => new(
            Status::Info,
            "not known yet: the first app launch finds out".into(),
        ),
    }
}

/// What the last sandboxed launch with a display found (`data/system/display_status`).
fn security_context(ctx: &Context) -> Check {
    let new = |status, detail: &str| {
        Check::new(
            "security-context",
            Group::Optional,
            "Display sandbox",
            status,
            detail,
        )
    };
    match fs::read_to_string(ctx.prefix.display_status())
        .as_deref()
        .map(str::trim)
    {
        Ok("restricted") => new(
            Status::Ok,
            "the compositor gives apps a Wayland security context",
        ),
        Ok("unrestricted") => new(
            Status::Warn,
            "the compositor has no Wayland security contexts: apps' native code could capture \
             the screen, read the clipboard or type into other windows where the desktop offers \
             that",
        )
        .hint("Use a compositor with wp_security_context_v1 (KDE Plasma 6, Sway, Hyprland, ...)"),
        _ => new(
            Status::Info,
            "not known yet: the first sandboxed app launch finds out",
        ),
    }
}

/// The Secret Service the account manager keeps secrets in (`system`'s keyring): asked on
/// the bus it would use whether the name has an owner or is activatable, which activates
/// nothing. Never the desktop's bus under `DROIDUIN_HOST=none`.
fn keyring() -> Check {
    let new =
        |status, detail: String| Check::new("keyring", Group::Optional, "Keyring", status, detail);
    let fallback = "account secrets are kept in a private file in the prefix instead";
    if env::var("DROIDUIN_KEYRING").is_ok_and(|k| k == "file") {
        return new(Status::Info, format!("DROIDUIN_KEYRING=file: {fallback}"));
    }
    let hint = "Install a keyring with the Secret Service API (GNOME Keyring, KeePassXC, KDE \
                Wallet)";
    if keystore_key::disabled() {
        return new(Status::Info, "not checked (DROIDUIN_HOST=none)".into());
    }
    let found = keystore_key::bus().and_then(|mut bus| service(&mut bus, keystore_key::SERVICE));
    match found {
        Ok(Service::Running | Service::Activatable) => new(
            Status::Ok,
            "Secret Service available: account secrets go to the desktop keyring".into(),
        ),
        Ok(Service::Absent) => new(
            Status::Warn,
            format!("no Secret Service on the session bus: {fallback}"),
        )
        .hint(hint),
        Err(e) => new(Status::Warn, format!("no session bus ({e}): {fallback}")).hint(hint),
    }
}

/// The location service (`system::location_source`): asked whether it is there, which
/// activates nothing.
fn location(found: std::io::Result<bool>) -> Check {
    let new = |status, detail: String| {
        Check::new("location", Group::Optional, "Location", status, detail)
    };
    let without = "apps allowed your real location get none; apps allowed privately get your \
                   custom location";
    match found {
        Ok(true) => new(
            Status::Ok,
            "location service available: apps allowed your real location get it".into(),
        ),
        Ok(false) => new(Status::Info, format!("no location service: {without}")).hint(
            "For apps that need a location, choose Allow privately in Droiduin Hub's Privacy page",
        ),
        Err(e) => new(
            Status::Info,
            format!("the location service can't be asked ({e}): {without}"),
        ),
    }
}

/// Whether a D-Bus service is there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Service {
    Running,
    /// Not running; the bus starts it when it is called.
    Activatable,
    Absent,
}

/// Asks `bus` itself about the service `name`, which starts nothing.
pub(super) fn service(bus: &mut Connection, name: &str) -> io::Result<Service> {
    let (dbus, path) = ("org.freedesktop.DBus", "/org/freedesktop/DBus");
    let owned = bus.call(dbus, path, dbus, "NameHasOwner", &[Arg::Str(name)])?;
    if owned.first() == Some(&Value::Bool(true)) {
        return Ok(Service::Running);
    }
    let names = bus.call(dbus, path, dbus, "ListActivatableNames", &[])?;
    let activatable = matches!(names.first(), Some(Value::Array(names))
        if names.iter().any(|n| matches!(n, Value::Str(s) if s == name)));
    Ok(match activatable {
        true => Service::Activatable,
        false => Service::Absent,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kernels_older_than_the_floor() {
        assert!(kernel_older_than("5.4.0-216-generic\n", (5, 12)));
        assert!(kernel_older_than("4.19.1", (5, 12)));
        assert!(!kernel_older_than("5.12.0", (5, 12)));
        assert!(!kernel_older_than("7.3.5-2-cachyos", (5, 12)));
        assert!(!kernel_older_than("", (5, 12)));
    }

    #[test]
    fn gpu_needs_a_node_access_and_drivers() {
        let node = |open| [(PathBuf::from("/dev/dri/renderD128"), open)];
        let amd = |vulkan: &[&str]| {
            [Gpu {
                kernel_driver: "amdgpu".into(),
                installed: Some(gpu_driver::Installed {
                    vulkan: vulkan.iter().map(|v| v.to_string()).collect(),
                    egl: true,
                }),
            }]
        };
        let icd = ["radeon_icd.json"];
        assert_eq!(gpu(&node(true), &amd(&icd), None).status, Status::Ok);
        assert_eq!(gpu(&[], &amd(&icd), None).status, Status::Warn);
        let refused = gpu(&node(false), &amd(&icd), None);
        assert_eq!(refused.status, Status::Warn);
        assert!(refused.detail.contains("renderD128"));
        let without = gpu(&node(true), &amd(&[]), None);
        assert_eq!(without.status, Status::Warn);
        assert!(without.detail.contains("no Vulkan driver"));
        let steered = gpu(&node(true), &amd(&[]), Some("VK_DRIVER_FILES"));
        assert_eq!(steered.status, Status::Info);
    }

    #[test]
    fn blocked_user_namespaces_only_warn() {
        assert_eq!(user_namespaces(false, Ok(())).status, Status::Ok);
        let c = user_namespaces(false, Err(io::Error::other("refused")));
        assert_eq!(c.status, Status::Warn);
        assert!(c.detail.contains("refused"));
        let off = user_namespaces(true, Ok(()));
        assert_eq!(off.status, Status::Warn);
        assert!(off.detail.contains("every app runs unsandboxed"));
    }

    #[test]
    fn no_location_service_points_to_allow_privately() {
        let c = location(Ok(false));
        assert_eq!(c.status, Status::Info);
        assert!(c.detail.contains("no location service"));
        assert!(c.hint.unwrap().contains("Allow privately"));
        assert_eq!(location(Ok(true)).status, Status::Ok);
    }

    #[test]
    fn missing_libpulse_says_web_pages_are_silent() {
        let c = libpulse(false);
        assert_eq!(c.status, Status::Warn);
        assert!(c.detail.contains("web pages inside apps will be silent"));
        assert!(c.hint.unwrap().contains("pulseaudio-libs"));
        assert_eq!(libpulse(true).status, Status::Ok);
    }
}
