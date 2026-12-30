//! Caps on what one app's run may take of the machine: its memory and its number of tasks
//! (processes and threads), so an app that leaks or forks without end is throttled, then
//! killed, before it freezes the user's desktop.
//!
//! The caps are the cgroup's, set by the user's systemd over the session bus:
//! - a run in its caller's cgroup (from a terminal, or where `app_scope` got no scope) moves
//!   into a transient scope of its own, `droiduin-app-<package>-<pid>.scope`
//!   (`StartTransientUnit`), made with them;
//! - a run already in a unit of the app's own (the one `app_scope` or the desktop made) stays
//!   there, and that unit gets them (`SetUnitProperties`, for this boot only): the hub's
//!   monitor and the desktop's know the app by that unit's name.
//!
//! Defaults:
//! - `MemoryHigh`, 75% of the machine's memory and at least [`MIN_HIGH`]: above it the kernel
//!   reclaims the app's memory and slows it down;
//! - `MemoryMax`, 85% (never below `MemoryHigh`): above it the kernel's OOM killer picks among
//!   the app's processes, not the desktop's;
//! - `TasksMax`, [`TASKS`].
//!
//! `DROIDUIN_MEMORY_LIMIT=<MiB>` sets `MemoryMax` (with `MemoryHigh` in the same proportion
//! below it, and no minimum), `DROIDUIN_TASKS_LIMIT=<n>` sets `TasksMax`; `0` or `none` is no
//! cap. `DROIDUIN_SYSTEMD_BUS=<address>` names another bus to find systemd on (tests);
//! `DROIDUIN_HOST=none` without it leaves systemd alone.
//!
//! Best effort: without the user's systemd, or when it refuses or doesn't answer within
//! [`CALL_TIMEOUT`], the app runs without caps (full logs say so).
//!
//! [`apply`] runs before the run's first process starts and before the sandbox's namespaces:
//! children inherit the cgroup, and the app's cgroup namespace is rooted at the cgroup this
//! process is in when it is made (`cgroup_namespaces(7)`), so at the app's own unit.
//!
//! Not `RLIMIT_NPROC`: the kernel counts it against every process and thread of the user, not
//! of the app. A limit low enough to stop a fork bomb would be reached by the user's other
//! programs alone and the app could then start no thread; and an app that reached it would
//! still have used up the user's count. `TasksMax` (`pids.max`) counts the app's cgroup only.
//!
//! Spec: `org.freedesktop.systemd1(5)`, `systemd.resource-control(5)`, `systemd.scope(5)`.

use std::{
    env,
    fmt::Write as _,
    fs, io,
    os::unix::net::UnixStream,
    time::{Duration, Instant},
};

use dbus_lite::{Arg, Connection};

/// How long systemd may take to answer.
const CALL_TIMEOUT: Duration = Duration::from_secs(2);
/// How long the launch waits for systemd to move this process once it accepted the scope (5
/// to 25 ms on a busy desktop).
const MOVE_TIMEOUT: Duration = Duration::from_millis(500);
/// Enough for Chromium or a game beside the VM's threads; a fork bomb ends here.
const TASKS: u64 = 4096;
const MIB: u64 = 1 << 20;
/// The least `MemoryHigh` by default: an app with a WebView needs about that much, also on a
/// small machine.
const MIN_HIGH: u64 = 2048 * MIB;
/// `MemoryHigh` and `MemoryMax`, in percent of the machine's memory.
const HIGH_PERCENT: u64 = 75;
const MAX_PERCENT: u64 = 85;
/// The longest package name part of a unit name (systemd takes 255 bytes in all).
const MAX_NAME: usize = 200;

const MEMORY_ENV: &str = "DROIDUIN_MEMORY_LIMIT";
const TASKS_ENV: &str = "DROIDUIN_TASKS_LIMIT";
const BUS_ENV: &str = "DROIDUIN_SYSTEMD_BUS";

/// Caps this run of `package` (see the module docs). Called before the run starts its first
/// process; the caller goes on whatever happens here.
pub(crate) fn apply(package: &str) {
    let var = |name| env::var(name).ok();
    let meminfo = fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let caps = Caps::new(
        mem_total(&meminfo),
        &Limit::from_env(MEMORY_ENV, var(MEMORY_ENV).as_deref()),
        &Limit::from_env(TASKS_ENV, var(TASKS_ENV).as_deref()),
    );
    if caps == Caps::default() {
        return;
    }
    let t0 = Instant::now();
    let done = connect().and_then(|mut bus| {
        let cgroup = own_cgroup().unwrap_or_default();
        let (unit, moves) = ask(&mut bus, &cgroup, package, &caps)?;
        match !moves || moved_into(&unit) {
            true => Ok(unit),
            false => Err(io::Error::other(format!("not moved into {unit} in time"))),
        }
    });
    if crate::run::verbose() {
        match done {
            Ok(unit) => eprintln!("I/droiduin: {unit}: {caps:?} ({:?})", t0.elapsed()),
            Err(e) => eprintln!("I/droiduin: no memory and task caps: {e}"),
        }
    }
}

/// What an environment variable says of a cap.
#[derive(Debug, PartialEq)]
enum Limit {
    Default,
    Off,
    Of(u64),
}

impl Limit {
    fn from_env(name: &str, value: Option<&str>) -> Limit {
        match value.map(str::trim) {
            None | Some("") => Limit::Default,
            Some("0" | "none") => Limit::Off,
            Some(v) => v.parse().map_or_else(
                |_| {
                    eprintln!("W/droiduin: {name}={v}: not a number or none, ignored");
                    Limit::Default
                },
                Limit::Of,
            ),
        }
    }
}

/// The caps of a run; `None` is no cap.
#[derive(Debug, Default, PartialEq)]
struct Caps {
    /// Bytes.
    memory_high: Option<u64>,
    /// Bytes.
    memory_max: Option<u64>,
    tasks: Option<u64>,
}

impl Caps {
    /// The caps on a machine with `total` bytes of memory (without it, no default ones).
    fn new(total: Option<u64>, memory: &Limit, tasks: &Limit) -> Caps {
        let (memory_high, memory_max) = match (memory, total) {
            (Limit::Of(mib), _) => {
                let max = mib.saturating_mul(MIB);
                (Some(max / MAX_PERCENT * HIGH_PERCENT), Some(max))
            }
            (Limit::Default, Some(total)) => {
                let high = (total / 100 * HIGH_PERCENT).max(MIN_HIGH);
                (Some(high), Some((total / 100 * MAX_PERCENT).max(high)))
            }
            (Limit::Off, _) | (Limit::Default, None) => (None, None),
        };
        Caps {
            memory_high,
            memory_max,
            tasks: match tasks {
                Limit::Default => Some(TASKS),
                Limit::Off => None,
                Limit::Of(n) => Some(*n),
            },
        }
    }

    /// As unit properties.
    fn properties(&self) -> Vec<Arg<'static>> {
        [
            ("MemoryHigh", self.memory_high),
            ("MemoryMax", self.memory_max),
            ("TasksMax", self.tasks),
        ]
        .into_iter()
        .filter_map(|(name, cap)| Some(property(name, Arg::U64(cap?))))
        .collect()
    }
}

/// The machine's memory in bytes, of `/proc/meminfo`'s text.
fn mem_total(meminfo: &str) -> Option<u64> {
    let line = meminfo.lines().find_map(|l| l.strip_prefix("MemTotal:"))?;
    let kib: u64 = line.trim().strip_suffix("kB")?.trim().parse().ok()?;
    kib.checked_mul(1024)
}

/// The bus systemd is on.
fn connect() -> io::Result<Connection> {
    let bus = match env::var(BUS_ENV).ok().filter(|a| !a.is_empty()) {
        Some(address) => Connection::open(&address)?,
        None if env::var_os("DROIDUIN_HOST").is_some_and(|v| v == "none") => {
            let why = format!("DROIDUIN_HOST=none and no {BUS_ENV}");
            return Err(io::Error::other(why));
        }
        None => Connection::session()?,
    };
    answer_within(&bus, CALL_TIMEOUT)?;
    Ok(bus)
}

/// Has calls on `bus` fail once an answer takes longer than `timeout`.
fn answer_within(bus: &Connection, timeout: Duration) -> io::Result<()> {
    // The timeout is the socket's, which the duplicate shares.
    let socket = UnixStream::from(bus.fd().try_clone_to_owned()?);
    socket.set_read_timeout(Some(timeout))?;
    socket.set_write_timeout(Some(timeout))
}

/// Asks systemd for `caps` on this process, in `cgroup`: on the app's unit when it runs in
/// one, else on a new scope. Returns the unit, and whether this process moves into it.
fn ask(
    bus: &mut Connection,
    cgroup: &str,
    package: &str,
    caps: &Caps,
) -> io::Result<(String, bool)> {
    let mut call = |member: &str, args: &[Arg]| {
        bus.call(
            "org.freedesktop.systemd1",
            "/org/freedesktop/systemd1",
            "org.freedesktop.systemd1.Manager",
            member,
            args,
        )
    };
    let mut properties = caps.properties();
    if let Some(unit) = app_unit(cgroup, package) {
        let args = [
            Arg::Str(unit),
            // Until the next boot, never in the user's configuration.
            Arg::Bool(true),
            Arg::Array("(sv)", properties),
        ];
        call("SetUnitProperties", &args)?;
        return Ok((unit.to_owned(), false));
    }
    let unit = scope_name(package, std::process::id());
    let description = format!("Android app {package}");
    properties.extend([
        property("Description", Arg::Str(&description)),
        // 0: the caller, as the bus sees it. Its own number for itself is another process's to
        // systemd when it runs in a PID namespace (a container such as distrobox).
        property("PIDs", Arg::Array("u", vec![Arg::U32(0)])),
        // Gone once its processes are, even when the app crashed.
        property("CollectMode", Arg::Str("inactive-or-failed")),
    ]);
    // The caller's own limits still hold.
    if let Some(slice) = slice(cgroup) {
        properties.push(property("Slice", Arg::Str(slice)));
    }
    let args = [
        Arg::Str(&unit),
        Arg::Str("fail"),
        Arg::Array("(sv)", properties),
        Arg::Array("(sa(sv))", Vec::new()),
    ];
    call("StartTransientUnit", &args)?;
    Ok((unit, true))
}

/// A `(sv)` unit property.
fn property<'a>(name: &'a str, value: Arg<'a>) -> Arg<'a> {
    Arg::Struct(vec![Arg::Str(name), Arg::Variant(Box::new(value))])
}

/// Waits until systemd, which moves processes after it answered, has moved this one into
/// `unit`; false when it hasn't within [`MOVE_TIMEOUT`].
fn moved_into(unit: &str) -> bool {
    let deadline = Instant::now() + MOVE_TIMEOUT;
    loop {
        if own_cgroup().is_some_and(|c| c.rsplit('/').next() == Some(unit)) {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_micros(200));
    }
}

/// This process's cgroup v2 path.
fn own_cgroup() -> Option<String> {
    let text = fs::read_to_string("/proc/self/cgroup").ok()?;
    text.lines()
        .find_map(|l| l.strip_prefix("0::"))
        .map(str::to_owned)
}

/// The unit of the cgroup `path` when it is `package`'s own, made by `app_scope` or the
/// desktop: `app[-<launcher>]-<app id>[-<random>].scope` or
/// `app[-<launcher>]-<app id>[@<random>].service`. An escaped app id has no `-` or `@`.
fn app_unit<'a>(path: &'a str, package: &str) -> Option<&'a str> {
    let unit = path.rsplit('/').next()?;
    let name = unit
        .strip_suffix(".scope")
        .or_else(|| unit.strip_suffix(".service"))?;
    let id = escape(&crate::desktop::app_id(package));
    name.strip_prefix("app-")?
        .split(['-', '@'])
        .any(|field| field == id)
        .then_some(unit)
}

/// The slice of the user's systemd that the cgroup `path` is in; `None` outside the user's
/// systemd.
fn slice(path: &str) -> Option<&str> {
    let mut parts = path.split('/');
    parts.find(|c| c.starts_with("user@") && c.ends_with(".service"))?;
    parts.rfind(|c| c.ends_with(".slice"))
}

/// The name of the scope of process `pid`, running `package`.
fn scope_name(package: &str, pid: u32) -> String {
    format!("droiduin-app-{}-{pid}.scope", escape(package))
}

/// `s` as part of a unit name: ASCII letters, digits, `.`, `:` and `_` stay, every other byte
/// is `\xNN` as `systemd-escape` writes it (`-` too, which separates the parts); cut at
/// [`MAX_NAME`] bytes.
fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        let plain = b.is_ascii_alphanumeric() || b".:_".contains(&b);
        if out.len() + if plain { 1 } else { 4 } > MAX_NAME {
            break;
        }
        match plain {
            true => out.push(b as char),
            false => _ = write!(out, "\\x{b:02x}"),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use std::{io::BufRead as _, path::PathBuf, process, thread};

    use dbus_lite::{MethodCall, Value};

    use super::*;

    const GIB: u64 = 1 << 30;

    fn defaults(total: u64) -> Caps {
        Caps::new(Some(total), &Limit::Default, &Limit::Default)
    }

    #[test]
    fn scope_names_are_valid_unit_names() {
        assert_eq!(
            scope_name("com.example.app_1", 42),
            "droiduin-app-com.example.app_1-42.scope"
        );
        assert_eq!(
            scope_name("a-b/c d@e\n", 7),
            "droiduin-app-a\\x2db\\x2fc\\x20d\\x40e\\x0a-7.scope"
        );
        let nasty = ["", "..", "é漢", "%n$x", "../../etc", "\\"];
        let long = ["a".repeat(500), "-".repeat(500)];
        for package in nasty.into_iter().chain(long.iter().map(String::as_str)) {
            let name = scope_name(package, u32::MAX);
            assert!(name.len() <= 255, "{name}");
            assert!(
                name.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.:\\".contains(&b)),
                "{name}"
            );
            assert!(name.ends_with("-4294967295.scope"), "{name}");
        }
        // Never cut inside an escape.
        assert_eq!(escape(&format!("a{}", "-".repeat(500))).len(), 1 + 49 * 4);
    }

    #[test]
    fn reads_the_machines_memory() {
        let text = "MemTotal:       16303428 kB\nMemFree:          812344 kB\n";
        assert_eq!(mem_total(text), Some(16_303_428 * 1024));
        for bad in ["", "MemFree: 1 kB\n", "MemTotal: x kB\n", "MemTotal: 5\n"] {
            assert_eq!(mem_total(bad), None, "{bad:?}");
        }
        assert!(mem_total(&fs::read_to_string("/proc/meminfo").unwrap()).is_some());
    }

    #[test]
    fn caps_follow_the_machines_memory() {
        for gib in [16, 32] {
            let total = gib * GIB;
            let caps = defaults(total);
            assert_eq!(caps.memory_high, Some(total / 100 * 75));
            assert_eq!(caps.memory_max, Some(total / 100 * 85));
            assert_eq!(caps.tasks, Some(4096));
        }
        // Small machines: at least 2 GiB, and never a maximum below the throttling.
        let caps = defaults(5 * GIB / 2);
        assert_eq!(caps.memory_high, Some(2 * GIB));
        assert_eq!(caps.memory_max, Some(5 * GIB / 2 / 100 * 85));
        let caps = defaults(GIB);
        assert_eq!(caps.memory_high, Some(2 * GIB));
        assert_eq!(caps.memory_max, Some(2 * GIB));
        // Unknown memory: tasks only.
        let caps = Caps::new(None, &Limit::Default, &Limit::Default);
        assert_eq!((caps.memory_high, caps.memory_max), (None, None));
        assert_eq!(caps.tasks, Some(4096));
    }

    #[test]
    fn the_environment_overrides_the_caps() {
        let limit = |v| Limit::from_env("TEST", v);
        assert_eq!(limit(None), Limit::Default);
        assert_eq!(limit(Some("")), Limit::Default);
        assert_eq!(limit(Some("lots")), Limit::Default);
        assert_eq!(limit(Some("-1")), Limit::Default);
        assert_eq!(limit(Some("0")), Limit::Off);
        assert_eq!(limit(Some("none")), Limit::Off);
        assert_eq!(limit(Some("850")), Limit::Of(850));

        let caps = Caps::new(Some(16 * GIB), &Limit::Of(850), &Limit::Of(100));
        assert_eq!(caps.memory_max, Some(850 * MIB));
        assert_eq!(caps.memory_high, Some(850 * MIB / 85 * 75));
        assert_eq!(caps.tasks, Some(100));
        let huge = Caps::new(None, &Limit::Of(u64::MAX), &Limit::Default);
        assert_eq!(huge.memory_max, Some(u64::MAX));

        let caps = Caps::new(Some(16 * GIB), &Limit::Off, &Limit::Default);
        assert_eq!((caps.memory_high, caps.memory_max), (None, None));
        assert_eq!(caps.properties().len(), 1);
        let caps = Caps::new(Some(16 * GIB), &Limit::Default, &Limit::Off);
        assert_eq!(caps.tasks, None);
        assert_eq!(caps.properties().len(), 2);
        let off = Caps::new(Some(16 * GIB), &Limit::Off, &Limit::Off);
        assert_eq!(off, Caps::default());
    }

    #[test]
    fn finds_the_apps_own_unit() {
        let base = "/user.slice/user-1000.slice/user@1000.service/app.slice";
        for unit in [
            "app-droiduin\\x2dcom.a-1234.scope",
            "app-gnome-droiduin\\x2dcom.a-1234.scope",
            "app-droiduin\\x2dcom.a@0f3c.service",
        ] {
            assert_eq!(app_unit(&format!("{base}/{unit}"), "com.a"), Some(unit));
        }
        for unit in [
            "app-droiduin\\x2dcom.b-1234.scope",
            "app-droiduin\\x2dhub@f6c0.service",
            "app-droiduin\\x2dcom.a-1.slice",
            "session-2.scope",
        ] {
            assert_eq!(app_unit(&format!("{base}/{unit}"), "com.a"), None);
        }
        assert_eq!(app_unit("/", "com.a"), None);
        assert_eq!(slice(&format!("{base}/x.scope")), Some("app.slice"));
        assert_eq!(slice("/user.slice/user-1000.slice/session-2.scope"), None);
    }

    /// A private bus (no service directories, so nothing is ever started on it).
    struct Bus {
        daemon: process::Child,
        address: String,
        dir: PathBuf,
    }

    impl Bus {
        fn start(name: &str) -> Option<Bus> {
            let dir = env::temp_dir().join(format!("droiduin-limits-{name}-{}", process::id()));
            fs::create_dir_all(&dir).unwrap();
            let conf = dir.join("bus.conf");
            let text = format!(
                "<busconfig><type>session</type><listen>unix:dir={}</listen>\
                 <auth>EXTERNAL</auth><policy context=\"default\">\
                 <allow send_destination=\"*\" eavesdrop=\"true\"/><allow eavesdrop=\"true\"/>\
                 <allow own=\"*\"/></policy></busconfig>",
                dir.display()
            );
            fs::write(&conf, text).unwrap();
            let Ok(mut daemon) = process::Command::new("dbus-daemon")
                .arg(format!("--config-file={}", conf.display()))
                .args(["--nofork", "--print-address=1"])
                .stdout(process::Stdio::piped())
                .spawn()
            else {
                eprintln!("skip: no dbus-daemon");
                let _ = fs::remove_dir_all(&dir);
                return None;
            };
            let stdout = daemon.stdout.take().unwrap();
            let mut bus = Bus {
                daemon,
                address: String::new(),
                dir,
            };
            io::BufReader::new(stdout)
                .read_line(&mut bus.address)
                .unwrap();
            bus.address.truncate(bus.address.trim_end().len());
            Some(bus)
        }

        fn open(&self) -> Connection {
            Connection::open(&self.address).unwrap()
        }

        /// A stand-in for systemd that takes one call and handles it with `answer`.
        fn systemd(
            &self,
            answer: impl FnOnce(&mut Connection, &MethodCall) + Send + 'static,
        ) -> thread::JoinHandle<MethodCall> {
            let mut manager = self.open();
            manager.request_name("org.freedesktop.systemd1").unwrap();
            thread::spawn(move || {
                let call = manager.next_call().unwrap();
                answer(&mut manager, &call);
                call
            })
        }
    }

    impl Drop for Bus {
        fn drop(&mut self) {
            let _ = self.daemon.kill();
            let _ = self.daemon.wait();
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    /// The value of the property `name` in the `a(sv)` `properties`.
    fn value<'a>(properties: &'a Value, name: &str) -> Option<&'a Value> {
        let Value::Array(properties) = properties else {
            panic!("{properties:?}")
        };
        properties.iter().find_map(|p| match p {
            Value::Struct(f) => match &f[..] {
                [Value::Str(k), v] if k == name => Some(v.inner()),
                _ => None,
            },
            _ => panic!("{p:?}"),
        })
    }

    fn assert_caps(properties: &Value, caps: &Caps) {
        for (name, cap) in [
            ("MemoryHigh", caps.memory_high),
            ("MemoryMax", caps.memory_max),
            ("TasksMax", caps.tasks),
        ] {
            let got = value(properties, name);
            assert!(
                matches!((got, cap), (Some(Value::Uint(a)), Some(b)) if *a == b),
                "{name}: {got:?}"
            );
        }
    }

    #[test]
    fn asks_systemd_for_a_capped_scope() {
        let Some(bus) = Bus::start("scope") else {
            return;
        };
        let systemd = bus.systemd(|manager, call| {
            let job = Arg::ObjectPath("/org/freedesktop/systemd1/job/1");
            manager.reply(call, &[job]).unwrap();
        });
        let caps = defaults(16 * GIB);
        let cgroup = "/user.slice/user-1000.slice/user@1000.service/app.slice/kitty-1.scope";
        let (unit, moves) = ask(&mut bus.open(), cgroup, "com.a", &caps).unwrap();
        let call = systemd.join().unwrap();
        assert!(moves);
        assert_eq!(unit, format!("droiduin-app-com.a-{}.scope", process::id()));
        assert_eq!(
            call.interface.as_deref(),
            Some("org.freedesktop.systemd1.Manager")
        );
        assert_eq!(call.member, "StartTransientUnit");
        let [
            Value::Str(name),
            Value::Str(mode),
            properties,
            Value::Array(aux),
        ] = &call.body[..]
        else {
            panic!("{:?}", call.body)
        };
        assert_eq!((name, mode.as_str()), (&unit, "fail"));
        assert!(aux.is_empty());
        assert_caps(properties, &caps);
        let text = |name| match value(properties, name) {
            Some(Value::Str(v)) => v.as_str(),
            other => panic!("{name}: {other:?}"),
        };
        assert_eq!(text("CollectMode"), "inactive-or-failed");
        assert_eq!(text("Slice"), "app.slice");
        assert_eq!(text("Description"), "Android app com.a");
        let pids = value(properties, "PIDs");
        assert!(
            matches!(pids, Some(Value::Array(p)) if matches!(&p[..], [Value::Uint(0)])),
            "{pids:?}"
        );
    }

    #[test]
    fn caps_the_unit_the_app_already_has() {
        let Some(bus) = Bus::start("unit") else {
            return;
        };
        let systemd = bus.systemd(|manager, call| manager.reply(call, &[]).unwrap());
        let caps = defaults(16 * GIB);
        let own = "app-droiduin\\x2dcom.a-12.scope";
        let cgroup = format!("/user.slice/user@1000.service/app.slice/{own}");
        let asked = ask(&mut bus.open(), &cgroup, "com.a", &caps).unwrap();
        let call = systemd.join().unwrap();
        assert_eq!(asked, (own.to_owned(), false));
        assert_eq!(call.member, "SetUnitProperties");
        let [Value::Str(name), Value::Bool(true), properties] = &call.body[..] else {
            panic!("{:?}", call.body)
        };
        assert_eq!(name, own);
        assert_caps(properties, &caps);
        assert!(value(properties, "PIDs").is_none());
    }

    #[test]
    fn a_missing_failing_or_silent_systemd_is_an_error_in_time() {
        let Some(bus) = Bus::start("fails") else {
            return;
        };
        let caps = defaults(16 * GIB);
        let missing = ask(&mut bus.open(), "/", "com.a", &caps).unwrap_err();
        assert!(missing.to_string().contains("ServiceUnknown"), "{missing}");

        let systemd = bus.systemd(|manager, call| {
            let name = "org.freedesktop.DBus.Error.AccessDenied";
            manager.reply_error(call, name, "no").unwrap();
        });
        let refused = ask(&mut bus.open(), "/", "com.a", &caps).unwrap_err();
        assert!(refused.to_string().contains("AccessDenied"), "{refused}");
        systemd.join().unwrap();

        let (done, wait) = std::sync::mpsc::channel::<()>();
        let systemd = bus.systemd(move |_, _| _ = wait.recv());
        let mut client = bus.open();
        answer_within(&client, Duration::from_millis(100)).unwrap();
        let t0 = Instant::now();
        assert!(ask(&mut client, "/", "com.a", &caps).is_err());
        assert!(t0.elapsed() < Duration::from_secs(2), "{:?}", t0.elapsed());
        drop(done);
        systemd.join().unwrap();
    }
}
