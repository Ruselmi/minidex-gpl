//! Authenticating the desktop's user for apps (`BiometricPrompt`, `BiometricManager`,
//! `KeyguardManager.isDeviceSecure`), over the system bus:
//!
//! - the device credential is polkit's password prompt, shown by the desktop's agent: a
//!   `CheckAuthorization` of this process for [`ACTION`], or for [`FALLBACK_ACTION`] where
//!   Droiduin's policy file isn't installed. The authorization is only the proof
//!   that somebody authenticated; it is used for nothing else, and one polkit would keep is
//!   revoked. Where polkit grants the action without asking, nobody proves anything, so the
//!   device counts as not secure;
//! - biometrics are fprintd's fingerprint reader, once the user enrolled a finger.
//!
//! Polkit only takes a message for its prompt (`polkit.message`) from root or the action's
//! owner, so the prompt shows the action's own text, never the app's title.
//!
//! A sandboxed app reaches neither service: the sandbox host runs this (its `auth-available`
//! and `authenticate` requests). An authentication is a socket ([`begin`]): the answer comes
//! on it, and closing it cancels. Cancelling closes our bus connection, on which polkit takes
//! its prompt down and fprintd releases the reader.
//!
//! `DROIDUIN_AUTH_BUS=<address>` names another bus (tests); `DROIDUIN_HOST=none` without it
//! means neither service: nothing to authenticate with, as without them.
//!
//! Specs: <https://polkit.pages.freedesktop.org/polkit/eggdbus-interface-org.freedesktop.PolicyKit1.Authority.html>,
//! <https://fprint.freedesktop.org/fprintd-dev/Device.html>.

use std::{
    env, fs,
    io::{self, Read as _, Write as _},
    net::Shutdown,
    os::{
        fd::{AsFd as _, OwnedFd},
        unix::net::UnixStream,
    },
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

use dbus_lite::{Arg, Connection, Value};
use rustix::event::{PollFd, PollFlags, Timespec, poll};

const POLKIT: &str = "org.freedesktop.PolicyKit1";
const POLKIT_PATH: &str = "/org/freedesktop/PolicyKit1/Authority";
const POLKIT_IFACE: &str = "org.freedesktop.PolicyKit1.Authority";
/// Droiduin's own action, which asks for the user's password (`packaging/com.droiduin.policy`).
const ACTION: &str = "com.droiduin.authenticate";
/// An action every polkit has, which asks for an administrator's password unless the system's
/// rules say else: for a Droiduin run without its packages.
const FALLBACK_ACTION: &str = "org.freedesktop.policykit.exec";
const ALLOW_USER_INTERACTION: u32 = 1;

const FPRINT: &str = "net.reactivated.Fprint";
const FPRINT_PATH: &str = "/net/reactivated/Fprint/Manager";
const FPRINT_MANAGER: &str = "net.reactivated.Fprint.Manager";
const FPRINT_DEVICE: &str = "net.reactivated.Fprint.Device";

/// `BiometricPrompt`'s constants.
pub(crate) const RESULT_DEVICE_CREDENTIAL: i32 = 1;
const RESULT_BIOMETRIC: i32 = 2;
pub(crate) const ERROR_HW_UNAVAILABLE: i32 = 1;
const ERROR_TIMEOUT: i32 = 3;
const ERROR_LOCKOUT: i32 = 7;
const ERROR_USER_CANCELED: i32 = 10;
const ERROR_NO_DEVICE_CREDENTIAL: i32 = 14;

/// Fingers that don't match before the attempt is over, as Android's lockout.
const ATTEMPTS: u32 = 5;
/// How long the reader waits for a finger (Android's fingerprint timeout), and with the
/// password to fall back to: nothing on the screen says that the reader waits.
const FINGER_TIMEOUT: Duration = Duration::from_secs(30);
const FINGER_TIMEOUT_BEFORE_PASSWORD: Duration = Duration::from_secs(10);

/// How long an app process reuses the last [`available`].
const FRESH: Duration = Duration::from_secs(5);

/// One authentication at a time per process: another waits for its end.
static ACTIVE: Mutex<()> = Mutex::new(());

/// What the user can authenticate with.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Available {
    pub device_secure: bool,
    pub biometric: bool,
}

impl Available {
    /// The values answering `auth-available`.
    pub(crate) fn to_values(self) -> Vec<String> {
        let names = [
            (self.device_secure, "credential"),
            (self.biometric, "biometric"),
        ];
        let held = names.iter().filter(|(held, _)| *held);
        held.map(|(_, name)| (*name).to_owned()).collect()
    }

    fn from_values(values: &[String]) -> Available {
        let has = |name| values.iter().any(|v| v == name);
        Available {
            device_secure: has("credential"),
            biometric: has("biometric"),
        }
    }
}

/// How an authentication ended.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Outcome {
    /// `BiometricPrompt.AUTHENTICATION_RESULT_TYPE_*`.
    Succeeded(i32),
    /// `BiometricPrompt.BIOMETRIC_ERROR_*`.
    Failed(i32),
}

impl Outcome {
    fn to_text(self) -> String {
        match self {
            Outcome::Succeeded(kind) => format!("ok {kind}"),
            Outcome::Failed(error) => format!("error {error}"),
        }
    }

    fn parse(text: &str) -> Option<Outcome> {
        let (word, code) = text.split_once(' ')?;
        let code = code.parse().ok()?;
        match word {
            "ok" => Some(Outcome::Succeeded(code)),
            "error" => Some(Outcome::Failed(code)),
            _ => None,
        }
    }
}

/// What an app's prompt lets the user authenticate with.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Allowed {
    pub biometric: bool,
    pub credential: bool,
}

// The app's side.

/// What the app's user can authenticate with, at most [`FRESH`] old.
pub(crate) fn available() -> Available {
    static LAST: Mutex<Option<(Instant, Available)>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, available)) = *last
        && at.elapsed() < FRESH
    {
        return available;
    }
    let now = if crate::sandbox::host_socket().is_some() {
        crate::sandbox::request_values(&["auth-available"], false)
            .map(|v| Available::from_values(&v))
            .unwrap_or_default()
    } else {
        available_here()
    };
    *last = Some((Instant::now(), now));
    now
}

/// Starts authenticating the user; [`wait`] on the socket for the outcome.
pub(crate) fn begin(allowed: Allowed) -> io::Result<UnixStream> {
    if crate::sandbox::host_socket().is_none() {
        return begin_here(allowed);
    }
    let word = |allowed, name| if allowed { name } else { "" };
    crate::sandbox::request_fd(&[
        "authenticate",
        word(allowed.biometric, "biometric"),
        word(allowed.credential, "credential"),
    ])
    .map(UnixStream::from)
}

/// The outcome of the authentication on `socket`; `None` when it was cancelled or its other
/// side is gone.
pub(crate) fn wait(mut socket: &UnixStream) -> Option<Outcome> {
    let mut text = String::new();
    socket.read_to_string(&mut text).ok()?;
    Outcome::parse(&text)
}

// The host's side.

/// [`available`], asked on the bus by this process.
pub(crate) fn available_here() -> Available {
    address()
        .and_then(|a| Connection::open(&a))
        .map(|mut bus| available_on(&mut bus))
        .unwrap_or_default()
}

/// What an `authenticate` request allows.
pub(crate) fn allowed(words: &[String]) -> Allowed {
    let has = |name| words.iter().any(|w| w == name);
    Allowed {
        biometric: has("biometric"),
        credential: has("credential"),
    }
}

/// [`begin`], with this process authenticating the user.
pub(crate) fn begin_here(allowed: Allowed) -> io::Result<UnixStream> {
    begin_on(address()?, allowed)
}

fn begin_on(address: String, allowed: Allowed) -> io::Result<UnixStream> {
    let (app, mut ours) = UnixStream::pair()?;
    let cancel = Arc::new(Cancel::default());
    let (watched, on_hangup) = (ours.try_clone()?, cancel.clone());
    thread::Builder::new()
        .name("auth-cancel".into())
        .spawn(move || {
            // Until the app closes its end, or the thread below ours.
            let mut fds = [PollFd::new(&watched, PollFlags::empty())];
            while poll(&mut fds, None) == Err(rustix::io::Errno::INTR) {}
            on_hangup.cancel();
        })?;
    thread::Builder::new()
        .name("host-auth".into())
        .spawn(move || {
            if let Some(outcome) = authenticate(&address, allowed, &cancel) {
                let _ = ours.write_all(outcome.to_text().as_bytes());
            }
            let _ = ours.shutdown(Shutdown::Both);
        })?;
    Ok(app)
}

/// The bus polkit and fprintd are on.
fn address() -> io::Result<String> {
    let var = |name| env::var(name).ok().filter(|v| !v.is_empty());
    choose_address(
        var("DROIDUIN_AUTH_BUS"),
        env::var_os("DROIDUIN_HOST").is_some_and(|v| v == "none"),
        var("DBUS_SYSTEM_BUS_ADDRESS"),
    )
    .ok_or_else(|| io::Error::other("DROIDUIN_HOST=none and no DROIDUIN_AUTH_BUS"))
}

/// Never the desktop's bus under `DROIDUIN_HOST=none`.
fn choose_address(test: Option<String>, none: bool, system: Option<String>) -> Option<String> {
    test.or_else(|| {
        (!none)
            .then(|| system.unwrap_or_else(|| "unix:path=/var/run/dbus/system_bus_socket".into()))
    })
}

/// Lets another thread end an authentication: it closes the bus connection.
#[derive(Default)]
struct Cancel {
    state: Mutex<(bool, Option<OwnedFd>)>,
}

impl Cancel {
    /// `bus` is the connection to close, at once when already cancelled.
    fn attach(&self, bus: &Connection) -> io::Result<()> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let fd = bus.fd().try_clone_to_owned()?;
        if state.0 {
            rustix::net::shutdown(&fd, rustix::net::Shutdown::Both)?;
        }
        state.1 = Some(fd);
        Ok(())
    }

    fn cancel(&self) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.0 = true;
        if let Some(fd) = &state.1 {
            let _ = rustix::net::shutdown(fd, rustix::net::Shutdown::Both);
        }
    }

    fn cancelled(&self) -> bool {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).0
    }
}

fn available_on(bus: &mut Connection) -> Available {
    Available {
        device_secure: password_action(bus).is_some(),
        biometric: enrolled_reader(bus).is_ok(),
    }
}

/// Authenticates the user with what `allowed` allows: the fingerprint first, then the
/// password. `None` when cancelled.
fn authenticate(address: &str, allowed: Allowed, cancel: &Cancel) -> Option<Outcome> {
    let _one = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
    if cancel.cancelled() {
        return None;
    }
    let outcome = Connection::open(address).and_then(|mut bus| {
        cancel.attach(&bus)?;
        authenticate_on(&mut bus, allowed, cancel)
    });
    if cancel.cancelled() {
        return None;
    }
    Some(outcome.unwrap_or_else(|e| {
        eprintln!("W/droiduin: the user could not be authenticated: {e}");
        Outcome::Failed(ERROR_HW_UNAVAILABLE)
    }))
}

fn authenticate_on(bus: &mut Connection, allowed: Allowed, cancel: &Cancel) -> io::Result<Outcome> {
    let mut outcome = Err(io::Error::other("nothing to authenticate with"));
    if allowed.biometric {
        let timeout = match allowed.credential {
            true => FINGER_TIMEOUT_BEFORE_PASSWORD,
            false => FINGER_TIMEOUT,
        };
        outcome = enrolled_reader(bus).and_then(|reader| fingerprint(bus, &reader, timeout));
        if matches!(outcome, Ok(Outcome::Succeeded(_))) || cancel.cancelled() {
            return outcome;
        }
    }
    if allowed.credential {
        outcome = password(bus);
    }
    outcome
}

// Polkit.

/// What `CheckAuthorization` answers.
#[derive(Debug, PartialEq)]
struct Authorization {
    authorized: bool,
    /// Authenticating would authorize it, but nobody was asked.
    challenge: bool,
    /// The user closed the prompt.
    dismissed: bool,
    /// The authorization polkit keeps for a while.
    kept: Option<String>,
}

impl Authorization {
    /// Of a `(bba{ss})` reply.
    fn parse(reply: &[Value]) -> Option<Authorization> {
        let Some(Value::Struct(fields)) = reply.first() else {
            return None;
        };
        let [
            Value::Bool(authorized),
            Value::Bool(challenge),
            Value::Array(details),
        ] = &fields[..]
        else {
            return None;
        };
        let detail = |name: &str| {
            details.iter().find_map(|entry| match entry {
                Value::Struct(kv) => match &kv[..] {
                    [Value::Str(k), Value::Str(v)] if k == name => Some(v.clone()),
                    _ => None,
                },
                _ => None,
            })
        };
        Some(Authorization {
            authorized: *authorized,
            challenge: *challenge,
            dismissed: detail("polkit.dismissed").is_some(),
            kept: detail("polkit.temporary_authorization_id"),
        })
    }

    /// Of a check that could ask the user.
    fn outcome(&self) -> Outcome {
        if self.authorized {
            Outcome::Succeeded(RESULT_DEVICE_CREDENTIAL)
        } else if self.dismissed {
            Outcome::Failed(ERROR_USER_CANCELED)
        } else if self.challenge {
            // No agent to ask with.
            Outcome::Failed(ERROR_NO_DEVICE_CREDENTIAL)
        } else {
            // Agents take a few wrong passwords, then give up.
            Outcome::Failed(ERROR_LOCKOUT)
        }
    }
}

fn check_authorization(
    bus: &mut Connection,
    action: &str,
    flags: u32,
) -> io::Result<Authorization> {
    let stat = fs::read_to_string("/proc/self/stat")?;
    let start = start_time(&stat).ok_or_else(|| bad("/proc/self/stat"))?;
    let subject = Arg::Dict(vec![
        ("pid", Arg::U32(std::process::id())),
        ("start-time", Arg::U64(start)),
        // SAFETY: getuid(2) cannot fail.
        ("uid", Arg::I32(unsafe { libc::getuid() } as i32)),
    ]);
    let args = [
        Arg::Struct(vec![Arg::Str("unix-process"), subject]),
        Arg::Str(action),
        Arg::Array("{ss}", Vec::new()),
        Arg::U32(flags),
        Arg::Str(""),
    ];
    let reply = bus.call(
        POLKIT,
        POLKIT_PATH,
        POLKIT_IFACE,
        "CheckAuthorization",
        &args,
    )?;
    Authorization::parse(&reply).ok_or_else(|| bad("CheckAuthorization"))
}

/// Field 22 of `/proc/<pid>/stat`; the command name in field 2 may hold spaces and `)`.
fn start_time(stat: &str) -> Option<u64> {
    let (_, after_name) = stat.rsplit_once(") ")?;
    after_name.split(' ').nth(19)?.parse().ok()
}

/// The action for which polkit would ask the user to authenticate (it shows nothing for this).
/// The fallback is only for a polkit without ours: what the system's rules say of ours holds.
fn password_action(bus: &mut Connection) -> Option<&'static str> {
    let (action, checked) = match check_authorization(bus, ACTION, 0) {
        Err(e) if is_unregistered(&e) => (
            FALLBACK_ACTION,
            check_authorization(bus, FALLBACK_ACTION, 0),
        ),
        checked => (ACTION, checked),
    };
    checked
        .is_ok_and(|a| a.challenge && !a.authorized)
        .then_some(action)
}

/// Whether polkit refused a check because it doesn't know the action. Its error name is the
/// one of any failure; the message, which it doesn't translate, tells.
fn is_unregistered(error: &io::Error) -> bool {
    let text = error.to_string();
    text.starts_with("org.freedesktop.PolicyKit1.Error.Failed:")
        && text.ends_with("is not registered")
}

/// Polkit's password prompt, for as long as the user takes.
fn password(bus: &mut Connection) -> io::Result<Outcome> {
    let Some(action) = password_action(bus) else {
        return Ok(Outcome::Failed(ERROR_NO_DEVICE_CREDENTIAL));
    };
    let timeout = |bus: &Connection, t| {
        rustix::net::sockopt::set_socket_timeout(bus.fd(), rustix::net::sockopt::Timeout::Recv, t)
    };
    timeout(bus, None)?;
    let result = check_authorization(bus, action, ALLOW_USER_INTERACTION)?;
    timeout(bus, Some(Duration::from_secs(3)))?;
    if let Some(id) = &result.kept {
        let revoke = "RevokeTemporaryAuthorizationById";
        bus.call(POLKIT, POLKIT_PATH, POLKIT_IFACE, revoke, &[Arg::Str(id)])?;
    }
    Ok(result.outcome())
}

// fprintd. An empty user name is the caller's own.

/// The default fingerprint reader, when the user enrolled a finger.
fn enrolled_reader(bus: &mut Connection) -> io::Result<String> {
    let reply = bus.call(FPRINT, FPRINT_PATH, FPRINT_MANAGER, "GetDefaultDevice", &[])?;
    let Some(Value::Str(reader)) = reply.first() else {
        return Err(bad("GetDefaultDevice"));
    };
    let user = [Arg::Str("")];
    let fingers = bus.call(FPRINT, reader, FPRINT_DEVICE, "ListEnrolledFingers", &user)?;
    match fingers.first() {
        Some(Value::Array(fingers)) if !fingers.is_empty() => Ok(reader.clone()),
        _ => Err(io::Error::other("no enrolled fingers")),
    }
}

/// What a `VerifyStatus` says of the scan it is about.
#[derive(Debug, PartialEq)]
enum Scan {
    Match,
    NoMatch,
    /// Not read well; the reader still waits.
    Again,
    Broken,
}

impl Scan {
    fn of(status: &str) -> Scan {
        match status {
            "verify-match" => Scan::Match,
            "verify-no-match" => Scan::NoMatch,
            "verify-retry-scan"
            | "verify-swipe-too-short"
            | "verify-finger-not-centered"
            | "verify-remove-and-retry" => Scan::Again,
            // verify-disconnected, verify-unknown-error
            _ => Scan::Broken,
        }
    }
}

fn fingerprint(bus: &mut Connection, reader: &str, timeout: Duration) -> io::Result<Outcome> {
    bus.add_match(&format!(
        "type='signal',sender='{FPRINT}',path='{reader}',interface='{FPRINT_DEVICE}',\
         member='VerifyStatus'"
    ))?;
    bus.call(FPRINT, reader, FPRINT_DEVICE, "Claim", &[Arg::Str("")])?;
    let outcome = verify(bus, reader, Instant::now() + timeout);
    let released = bus.call(FPRINT, reader, FPRINT_DEVICE, "Release", &[]);
    let outcome = outcome?;
    released?;
    Ok(outcome)
}

/// Scans with the claimed `reader` until a finger matches.
fn verify(bus: &mut Connection, reader: &str, deadline: Instant) -> io::Result<Outcome> {
    for _ in 0..ATTEMPTS {
        let any = [Arg::Str("any")];
        bus.call(FPRINT, reader, FPRINT_DEVICE, "VerifyStart", &any)?;
        let scan = scan(bus, reader, deadline);
        bus.call(FPRINT, reader, FPRINT_DEVICE, "VerifyStop", &[])?;
        match scan? {
            Some(Scan::Match) => return Ok(Outcome::Succeeded(RESULT_BIOMETRIC)),
            Some(Scan::NoMatch | Scan::Again) => {}
            Some(Scan::Broken) => return Err(io::Error::other("the fingerprint reader failed")),
            None => return Ok(Outcome::Failed(ERROR_TIMEOUT)),
        }
    }
    Ok(Outcome::Failed(ERROR_LOCKOUT))
}

/// The result that ends the verification started on `reader`; `None` at the deadline.
fn scan(bus: &mut Connection, reader: &str, deadline: Instant) -> io::Result<Option<Scan>> {
    loop {
        for signal in bus.drain_signals()? {
            if signal.path.as_deref() != Some(reader)
                || signal.interface != FPRINT_DEVICE
                || signal.member != "VerifyStatus"
            {
                continue;
            }
            let [Value::Str(status), Value::Bool(done)] = &signal.body[..] else {
                return Err(bad("VerifyStatus"));
            };
            let scan = Scan::of(status);
            if *done || scan != Scan::Again {
                return Ok(Some(scan));
            }
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Ok(None);
        }
        let left = Timespec::try_from(left).map_err(io::Error::other)?;
        match poll(
            &mut [PollFd::from_borrowed_fd(bus.fd().as_fd(), PollFlags::IN)],
            Some(&left),
        ) {
            Ok(_) | Err(rustix::io::Errno::INTR) => {}
            Err(e) => return Err(e.into()),
        }
    }
}

fn bad(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("malformed {what}"))
}

#[cfg(test)]
mod tests {
    use std::{io::BufRead as _, path::PathBuf, process, sync::mpsc};

    use super::*;

    const BOTH: Allowed = Allowed {
        biometric: true,
        credential: true,
    };
    const FINGER: Allowed = Allowed {
        biometric: true,
        credential: false,
    };
    const PASSWORD: Allowed = Allowed {
        biometric: false,
        credential: true,
    };

    #[test]
    fn no_desktop_bus_without_a_host() {
        let s = |s: &str| Some(s.to_owned());
        assert_eq!(choose_address(None, true, s("system")), None);
        assert_eq!(choose_address(s("test"), true, s("system")), s("test"));
        assert_eq!(choose_address(None, false, s("system")), s("system"));
        assert!(choose_address(None, false, None).is_some());
    }

    #[test]
    fn answers_round_trip() {
        for (device_secure, biometric) in
            [(false, false), (true, false), (false, true), (true, true)]
        {
            let a = Available {
                device_secure,
                biometric,
            };
            assert_eq!(Available::from_values(&a.to_values()), a);
        }
        for o in [Outcome::Succeeded(2), Outcome::Failed(10)] {
            assert_eq!(Outcome::parse(&o.to_text()), Some(o));
        }
        for text in ["", "ok", "ok x", "yes 1"] {
            assert_eq!(Outcome::parse(text), None, "{text}");
        }
        let words = ["".to_owned(), "credential".to_owned()];
        assert_eq!(allowed(&words), PASSWORD);
    }

    #[test]
    fn the_start_time_is_found_past_any_command_name() {
        let rest: Vec<String> = (3..=30).map(|i| i.to_string()).collect();
        let stat = format!("12 (a) b (c) {}", rest.join(" "));
        assert_eq!(start_time(&stat), Some(22));
        assert_eq!(start_time("12 (a) S 1"), None);
    }

    /// What the fake services do.
    #[derive(Clone, Default)]
    struct Fake {
        /// Polkit doesn't know [`ACTION`], as without its policy file.
        unregistered: bool,
        /// `CheckAuthorization` without and with interaction: authorized, challenge, a detail.
        silent: (bool, bool),
        asked: Option<(bool, bool, &'static str)>,
        fingers: Vec<&'static str>,
        /// The `VerifyStatus` of each `VerifyStart`.
        scans: Vec<(&'static str, bool)>,
    }

    /// A private bus with the fake services; ends with the test.
    struct Bus {
        daemon: process::Child,
        address: String,
        dir: PathBuf,
        /// The members called, in order.
        calls: Arc<Mutex<Vec<String>>>,
        /// The action and flags of each `CheckAuthorization`, in order.
        checks: Arc<Mutex<Vec<(String, u64)>>>,
    }

    impl Bus {
        fn start(name: &str, fake: Fake) -> Option<Bus> {
            let dir = env::temp_dir().join(format!("droiduin-auth-{name}-{}", process::id()));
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
                return None;
            };
            let mut address = String::new();
            io::BufReader::new(daemon.stdout.take().unwrap())
                .read_line(&mut address)
                .unwrap();
            let bus = Bus {
                daemon,
                address: address.trim().to_owned(),
                dir,
                calls: Arc::default(),
                checks: Arc::default(),
            };
            let (ready, started) = mpsc::channel();
            let (address, calls) = (bus.address.clone(), bus.calls.clone());
            let checks = bus.checks.clone();
            thread::spawn(move || serve(&address, fake, &calls, &checks, ready));
            started.recv().unwrap();
            Some(bus)
        }

        fn available(&self) -> Available {
            available_on(&mut Connection::open(&self.address).unwrap())
        }

        fn authenticate(&self, allowed: Allowed) -> Option<Outcome> {
            wait(&begin_on(self.address.clone(), allowed).unwrap())
        }

        fn called(&self, member: &str) -> usize {
            let calls = self.calls.lock().unwrap();
            calls.iter().filter(|c| *c == member).count()
        }
    }

    impl Drop for Bus {
        fn drop(&mut self) {
            let _ = self.daemon.kill();
            let _ = self.daemon.wait();
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    fn serve(
        address: &str,
        fake: Fake,
        calls: &Mutex<Vec<String>>,
        checks: &Mutex<Vec<(String, u64)>>,
        ready: mpsc::Sender<()>,
    ) {
        let mut bus = Connection::open(address).unwrap();
        bus.request_name(POLKIT).unwrap();
        bus.request_name(FPRINT).unwrap();
        ready.send(()).unwrap();
        let mut scans = fake.scans.into_iter();
        loop {
            let call = match bus.next_call() {
                Ok(call) => call,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => continue,
                Err(_) => return,
            };
            calls.lock().unwrap().push(call.member.clone());
            if call.member == "CheckAuthorization" {
                let (Value::Str(action), Value::Uint(flags)) = (&call.body[1], &call.body[3])
                else {
                    panic!("{:?}", call.body);
                };
                checks.lock().unwrap().push((action.clone(), *flags));
                if fake.unregistered && action == ACTION {
                    let failed = "org.freedesktop.PolicyKit1.Error.Failed";
                    let message = format!("Action {action} is not registered");
                    bus.reply_error(&call, failed, &message).unwrap();
                    continue;
                }
            }
            let answer = |authorized, challenge, detail| {
                let entry = Arg::Entry(Box::new((Arg::Str(detail), Arg::Str("1"))));
                Arg::Struct(vec![
                    Arg::Bool(authorized),
                    Arg::Bool(challenge),
                    Arg::Array("{ss}", vec![entry]),
                ])
            };
            let sent = match call.member.as_str() {
                "CheckAuthorization" => match (&call.body[3], fake.asked) {
                    (Value::Uint(0), _) => {
                        bus.reply(&call, &[answer(fake.silent.0, fake.silent.1, "x")])
                    }
                    (_, Some((ok, challenge, detail))) => {
                        bus.reply(&call, &[answer(ok, challenge, detail)])
                    }
                    // The prompt stays open.
                    (_, None) => Ok(()),
                },
                "GetDefaultDevice" => bus.reply(&call, &[Arg::ObjectPath("/reader")]),
                "ListEnrolledFingers" => bus.reply(&call, &[Arg::StrArray(&fake.fingers)]),
                "VerifyStart" => bus.reply(&call, &[]).and_then(|()| {
                    let Some((status, done)) = scans.next() else {
                        return Ok(());
                    };
                    let args = [Arg::Str(status), Arg::Bool(done)];
                    bus.emit(None, "/reader", FPRINT_DEVICE, "VerifyStatus", &args)
                }),
                _ => bus.reply(&call, &[]),
            };
            sent.unwrap();
        }
    }

    #[test]
    fn only_a_password_prompt_makes_the_device_secure() {
        // Polkit's rules let the user do it without asking: nobody would authenticate.
        let fake = Fake {
            silent: (true, false),
            asked: Some((true, false, "x")),
            ..Fake::default()
        };
        let Some(bus) = Bus::start("rules", fake) else {
            return;
        };
        assert_eq!(bus.available(), Available::default());
        let none = Some(Outcome::Failed(ERROR_NO_DEVICE_CREDENTIAL));
        assert_eq!(bus.authenticate(PASSWORD), none);
        assert_eq!(bus.authenticate(BOTH), none);
        let unavailable = Some(Outcome::Failed(ERROR_HW_UNAVAILABLE));
        assert_eq!(bus.authenticate(FINGER), unavailable);
    }

    #[test]
    fn the_password_prompts_answers() {
        let cases = [
            (true, false, "x", Outcome::Succeeded(1)),
            (false, false, "polkit.dismissed", Outcome::Failed(10)),
            (false, true, "x", Outcome::Failed(14)),
            (false, false, "x", Outcome::Failed(7)),
        ];
        for (i, (ok, challenge, detail, outcome)) in cases.into_iter().enumerate() {
            let fake = Fake {
                silent: (false, true),
                asked: Some((ok, challenge, detail)),
                ..Fake::default()
            };
            let Some(bus) = Bus::start(&format!("password{i}"), fake) else {
                return;
            };
            assert!(bus.available().device_secure);
            assert_eq!(bus.authenticate(PASSWORD), Some(outcome));
        }
    }

    #[test]
    fn droiduins_action_is_asked_where_polkit_has_it() {
        for (unregistered, expected) in [
            (false, vec![(ACTION, 0), (ACTION, 1)]),
            (
                true,
                vec![
                    (ACTION, 0),
                    (FALLBACK_ACTION, 0),
                    (FALLBACK_ACTION, u64::from(ALLOW_USER_INTERACTION)),
                ],
            ),
        ] {
            let fake = Fake {
                unregistered,
                silent: (false, true),
                asked: Some((true, false, "x")),
                ..Fake::default()
            };
            let Some(bus) = Bus::start(&format!("action-{unregistered}"), fake) else {
                return;
            };
            assert_eq!(bus.authenticate(PASSWORD), Some(Outcome::Succeeded(1)));
            let checks = bus.checks.lock().unwrap().clone();
            let checks: Vec<_> = checks.iter().map(|(a, f)| (a.as_str(), *f)).collect();
            assert_eq!(checks, expected);
            assert!(bus.available().device_secure);
        }
    }

    #[test]
    fn a_rule_for_droiduins_action_is_not_circumvented() {
        // Denied without asking: the fallback action isn't tried.
        let Some(bus) = Bus::start("denied", Fake::default()) else {
            return;
        };
        assert!(!bus.available().device_secure);
        assert_eq!(*bus.checks.lock().unwrap(), [(ACTION.to_owned(), 0)]);
    }

    #[test]
    fn a_kept_authorization_is_revoked() {
        let fake = Fake {
            silent: (false, true),
            asked: Some((true, false, "polkit.temporary_authorization_id")),
            ..Fake::default()
        };
        let Some(bus) = Bus::start("kept", fake) else {
            return;
        };
        assert_eq!(bus.authenticate(PASSWORD), Some(Outcome::Succeeded(1)));
        assert_eq!(bus.called("RevokeTemporaryAuthorizationById"), 1);
    }

    #[test]
    fn fingerprints_match_after_bad_scans() {
        let fake = Fake {
            fingers: vec!["right-index-finger"],
            scans: vec![
                ("verify-no-match", true),
                ("verify-retry-scan", true),
                ("verify-match", true),
            ],
            ..Fake::default()
        };
        let Some(bus) = Bus::start("finger", fake) else {
            return;
        };
        let finger_only = Available {
            device_secure: false,
            biometric: true,
        };
        assert_eq!(bus.available(), finger_only);
        assert_eq!(bus.authenticate(FINGER), Some(Outcome::Succeeded(2)));
        assert_eq!(bus.called("VerifyStart"), 3);
        assert_eq!(bus.called("VerifyStop"), 3);
        assert_eq!(bus.called("Release"), 1);
    }

    #[test]
    fn wrong_fingers_lock_out_or_fall_back_to_the_password() {
        let fake = Fake {
            silent: (false, true),
            asked: Some((true, false, "x")),
            fingers: vec!["left-thumb"],
            scans: vec![("verify-no-match", true); 2 * ATTEMPTS as usize],
            ..Fake::default()
        };
        let Some(bus) = Bus::start("lockout", fake) else {
            return;
        };
        let lockout = Some(Outcome::Failed(ERROR_LOCKOUT));
        assert_eq!(bus.authenticate(FINGER), lockout);
        assert_eq!(bus.authenticate(BOTH), Some(Outcome::Succeeded(1)));
    }

    #[test]
    fn cancelling_ends_an_open_prompt() {
        let fake = Fake {
            silent: (false, true),
            ..Fake::default()
        };
        let Some(bus) = Bus::start("cancel", fake) else {
            return;
        };
        for _ in 0..2 {
            let before = bus.called("CheckAuthorization");
            let socket = begin_on(bus.address.clone(), PASSWORD).unwrap();
            let waiting = socket.try_clone().unwrap();
            let waiter = thread::spawn(move || wait(&waiting));
            while bus.called("CheckAuthorization") < before + 2 {
                assert!(!waiter.is_finished());
                thread::sleep(Duration::from_millis(5));
            }
            socket.shutdown(Shutdown::Both).unwrap();
            assert_eq!(waiter.join().unwrap(), None);
        }
        // The next one gets its turn: the cancelled ones ended.
        drop(ACTIVE.lock());
    }
}
