//! The key that seals an app's Android Keystore file at rest (`droiduin.security.Keystore`,
//! its `DKS2` format): 32 random bytes per app and prefix, kept in the desktop's keyring
//! through the freedesktop Secret Service D-Bus API, where account secrets live too
//! (`system`'s broker). Where there is no Secret Service, or with `DROIDUIN_KEYRING=tpm`, the
//! key is sealed to the machine's TPM 2.0 instead (`tpm`), in `data/system/keystore-tpm/<pkg>.tpm`
//! (outside `data/app/<pkg>` so `uninstall --keep-data` preserves it, and outside every app's
//! sandbox view).
//!
//! An app's key has one place, chosen when it is made ([`obtain`]):
//! 1. the TPM file, when there is one. While the TPM doesn't open it, no other key takes its
//!    place;
//! 2. the TPM, with `DROIDUIN_KEYRING=tpm`, unless the Keystore is sealed already: its key is
//!    then in the keyring;
//! 3. the Secret Service;
//! 4. the TPM, when no Secret Service answers and the Keystore is not sealed yet.
//!
//! The sandbox has no way to the Secret Service, so `run` asks for the key on the host, before
//! it enters the sandbox ([`fetch`]). The app's processes fork from there and inherit it in
//! memory only: never in the environment, a file or a VM option. The framework reads it
//! through `droiduin.security.Keystore$HostKey` ([`get`]). An isolated process, which has no
//! Keystore, drops its copy first ([`settle`]). It protects the file against whoever reads it
//! outside the running app (a backup, another user of the disk), not against the app itself.
//!
//! One item per app in the default collection, with the attributes
//! `application=droiduin-keystore` (the broker looks for its own with `droiduin`),
//! `droiduin-prefix=<prefix root>` and `package`, and the key in hexadecimal as its value.
//!
//! No key (the Keystore file then stays as it is: plaintext, or sealed and unreadable):
//! - without a Secret Service and a usable TPM, with `DROIDUIN_KEYRING=file`, or under
//!   `DROIDUIN_HOST=none` (tests, which never use the TPM) unless
//!   `DROIDUIN_KEYRING_BUS=<address>` names the bus to use;
//! - while the keyring is locked and the app's Keystore is not sealed yet: only an app that
//!   needs its key back is worth a password prompt when it starts;
//! - when the Keystore is sealed but the keyring has no key for it: a new one could not open
//!   the file, and would take the place of the right one should that keyring come back.
//!
//! Spec: <https://specifications.freedesktop.org/secret-service-spec/latest/>.

use std::{
    env,
    ffi::OsStr,
    fs,
    io::{self, Read as _, Write as _},
    os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _},
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant},
};

use dbus_lite::{Arg, Connection, Value};
use prefix::Prefix;

use crate::tpm::{self, Tpm};

pub(crate) const SERVICE: &str = "org.freedesktop.secrets";
const SERVICE_PATH: &str = "/org/freedesktop/secrets";
const SERVICE_IFACE: &str = "org.freedesktop.Secret.Service";
const COLLECTION_IFACE: &str = "org.freedesktop.Secret.Collection";
const ITEM_IFACE: &str = "org.freedesktop.Secret.Item";
const PROMPT_IFACE: &str = "org.freedesktop.Secret.Prompt";
/// How long a start waits for the user to unlock the keyring.
const PROMPT_TIMEOUT: Duration = Duration::from_secs(60);

/// The Keystore's file in the app's data dir, and how a sealed one starts
/// (`droiduin.security.Keystore`).
const FILE: &str = ".droiduin_keystore";
const SEALED_MAGIC: &[u8; 4] = b"DKS2";
const PLAIN_MAGIC: &[u8; 4] = b"DKS1";

/// Directory for per-app TPM-sealed Keystore keys, outside `data/app/<pkg>` (so
/// `uninstall --keep-data` preserves them) and outside every app's sandbox view.
const TPM_DIR: &str = "data/system/keystore-tpm";
/// More than any such file has.
const TPM_FILE_MAX: u64 = 4096;

fn tpm_file(prefix: &Prefix, package: &str) -> PathBuf {
    prefix.root.join(TPM_DIR).join(format!("{package}.tpm"))
}

pub(crate) type Key = [u8; 32];

static KEY: Mutex<Option<Key>> = Mutex::new(None);

/// Gets `package`'s key from the keyring (made on first use) for the processes this one
/// starts. On the host, before the sandbox.
pub(crate) fn fetch(prefix: &Prefix, package: &str) {
    let sealed = is_sealed(&prefix.data_dir(package).join(FILE));
    let key = obtain(
        &tpm_file(prefix, package),
        sealed,
        TpmUse::from_env(),
        || Keyring::open(prefix, package),
        Tpm::open,
    );
    match key {
        Ok(key) => *KEY.lock().unwrap() = Some(key),
        Err(e) if sealed => eprintln!(
            "W/droiduin: {package}'s Android Keystore is sealed and its key is not available: {e}"
        ),
        Err(e) if crate::run::verbose() => {
            eprintln!("I/droiduin: {package}'s Android Keystore is not sealed: {e}");
        }
        Err(_) => {}
    }
}

/// When a key is sealed to the TPM.
#[derive(Clone, Copy, Debug, PartialEq)]
enum TpmUse {
    Never,
    WithoutKeyring,
    Preferred,
}

impl TpmUse {
    fn from_env() -> TpmUse {
        let (keyring, host) = (
            env::var_os("DROIDUIN_KEYRING"),
            env::var_os("DROIDUIN_HOST"),
        );
        TpmUse::chosen(keyring.as_deref(), host.as_deref())
    }

    fn chosen(keyring: Option<&OsStr>, host: Option<&OsStr>) -> TpmUse {
        let is = |v: Option<&OsStr>, name: &str| v.is_some_and(|v| v == name);
        if is(keyring, "file") || is(host, "none") {
            TpmUse::Never
        } else if is(keyring, "tpm") {
            TpmUse::Preferred
        } else {
            TpmUse::WithoutKeyring
        }
    }
}

/// The app's key, from where it is kept or made in the place the module's documentation gives.
/// `file`: its TPM file; `sealed`: its Keystore needs the key it was sealed with, so none is
/// made.
fn obtain(
    file: &Path,
    sealed: bool,
    tpm_use: TpmUse,
    keyring: impl FnOnce() -> io::Result<Keyring>,
    tpm: impl Fn() -> Result<Tpm, tpm::Error>,
) -> io::Result<Key> {
    if let Some(blob) = read_tpm_file(file)? {
        if tpm_use == TpmUse::Never {
            return Err(io::Error::other(
                "it is sealed to the TPM, which DROIDUIN_KEYRING=file and DROIDUIN_HOST=none \
                 turn off",
            ));
        }
        return Ok(tpm()?.unseal(&blob)?);
    }
    if tpm_use == TpmUse::Preferred && !sealed {
        match create_in_tpm(file, &tpm) {
            Ok(key) => return Ok(key),
            // There is a file after all, which the next start goes by: no key from elsewhere.
            Err(e) if read_tpm_file(file)?.is_some() => return Err(e),
            Err(e) => eprintln!("W/droiduin: DROIDUIN_KEYRING=tpm: {e}; using the keyring"),
        }
    }
    match keyring() {
        Ok(mut keyring) => keyring.key(sealed),
        Err(e) if sealed || tpm_use != TpmUse::WithoutKeyring => Err(e),
        Err(e) => create_in_tpm(file, &tpm).map_err(|t| io::Error::other(format!("{e}; {t}"))),
    }
}

/// Makes a key and keeps it at `file`, sealed to the TPM.
fn create_in_tpm(file: &Path, tpm: impl Fn() -> Result<Tpm, tpm::Error>) -> io::Result<Key> {
    let mut tpm = tpm()?;
    let key = random()?;
    let blob = tpm.seal(&key)?;
    // Data is about to depend on it.
    if tpm.unseal(&blob)? != key {
        return Err(io::Error::other("the TPM gave another key back"));
    }
    match write_tpm_file(file, &blob) {
        Ok(()) => Ok(key),
        // Another start of the app was first: its key is the one.
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            let blob = read_tpm_file(file)?.ok_or(io::ErrorKind::NotFound)?;
            Ok(tpm.unseal(&blob)?)
        }
        Err(e) => Err(e),
    }
}

/// The TPM file's content; `None` only when there is no such file.
fn read_tpm_file(path: &Path) -> io::Result<Option<Vec<u8>>> {
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path);
    let mut blob = Vec::new();
    match file {
        Ok(f) => f.take(TPM_FILE_MAX).read_to_end(&mut blob)?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    Ok(Some(blob))
}

/// Writes the TPM file whole and to the disk, never over one that is there (`AlreadyExists`).
fn write_tpm_file(path: &Path, blob: &[u8]) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)?;
    }
    let tmp = path.with_extension(format!("tpm.{}.tmp", std::process::id()));
    let _ = fs::remove_file(&tmp);
    let written = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)
        .and_then(|mut f| {
            f.write_all(blob)?;
            f.sync_all()
        })
        .and_then(|()| {
            use rustix::fs::{CWD, RenameFlags, renameat_with};
            Ok(renameat_with(CWD, &tmp, CWD, path, RenameFlags::NOREPLACE)?)
        });
    if written.is_err() {
        let _ = fs::remove_file(&tmp);
        return written;
    }
    match path.parent() {
        Some(dir) => fs::File::open(dir)?.sync_all(),
        None => Ok(()),
    }
}

/// In an app process, before any of the app's code: an isolated process gives up the key.
pub(crate) fn settle() {
    if crate::supervisor::isolated().is_none() {
        return;
    }
    let mut key = KEY.lock().unwrap();
    if let Some(bytes) = key.as_mut() {
        bytes.fill(0);
        // Keeps the zeros from being optimized away as a write nobody reads.
        std::hint::black_box(bytes);
    }
    *key = None;
}

/// The key [`fetch`] got, if any.
pub(crate) fn get() -> Option<Key> {
    *KEY.lock().unwrap()
}

/// Deletes `package`'s key, from the TPM file and the keyring, once its Keystore file is gone.
/// Best effort, and never a prompt: a key left behind (no keyring now, or a locked one) opens
/// nothing, and serves the app again if it comes back.
pub(crate) fn forget(prefix: &Prefix, package: &str) {
    forget_tpm_file(&tpm_file(prefix, package));
    if disabled() {
        return;
    }
    if let Err(e) = Keyring::open(prefix, package).and_then(|mut k| k.delete())
        && crate::run::verbose()
    {
        eprintln!("I/droiduin: {package}'s Keystore key not deleted from the keyring: {e}");
    }
}

fn forget_tpm_file(file: &Path) {
    match fs::remove_file(file) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => {
            eprintln!("W/droiduin: {}: {e}", file.display());
        }
        _ => {}
    }
}

/// How an app's Keystore file is kept.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum AtRest {
    Plain,
    /// Its key is in the keyring.
    Keyring,
    /// Its key is in its TPM file.
    Tpm,
}

/// How `package`'s Keystore file is kept; `None` without one. Asks neither keyring nor TPM.
pub(crate) fn at_rest(prefix: &Prefix, package: &str) -> Option<AtRest> {
    let magic = magic(&prefix.data_dir(package).join(FILE))?;
    if magic == *PLAIN_MAGIC {
        return Some(AtRest::Plain);
    }
    // As `obtain`: a TPM file goes before the keyring, also one that can't be read.
    (magic == *SEALED_MAGIC).then(|| match tpm_file(prefix, package).symlink_metadata() {
        Ok(_) => AtRest::Tpm,
        Err(_) => AtRest::Keyring,
    })
}

/// Those of `packages` for which the Secret Service on `bus` has no key, locked or not. Never
/// a prompt, and no key is read.
pub(crate) fn without_key(
    bus: Connection,
    prefix: &Prefix,
    packages: &[String],
) -> io::Result<Vec<String>> {
    let root = prefix.root.canonicalize()?;
    let mut keyring = Keyring::on(bus, &root.display().to_string(), "")?;
    let mut without = Vec::new();
    for package in packages {
        keyring.package.clone_from(package);
        let (unlocked, locked) = keyring.search()?;
        if unlocked.is_empty() && locked.is_empty() {
            without.push(package.clone());
        }
    }
    Ok(without)
}

/// Whether the environment lets keys be sealed to the TPM, and opened with it.
pub(crate) fn may_use_tpm() -> bool {
    TpmUse::from_env() != TpmUse::Never
}

/// Whether the Keystore file at `path` is a sealed one.
fn is_sealed(path: &Path) -> bool {
    magic(path).is_some_and(|m| m == *SEALED_MAGIC)
}

/// How the Keystore file at `path` starts. The app writes that directory: no symlink is
/// followed and no FIFO waited for.
fn magic(path: &Path) -> Option<[u8; 4]> {
    let mut magic = [0; 4];
    fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .and_then(|mut f| f.read_exact(&mut magic))
        .ok()?;
    Some(magic)
}

/// A Secret Service session, for one app's item.
struct Keyring {
    bus: Connection,
    session: String,
    prefix: String,
    package: String,
}

impl Keyring {
    fn open(prefix: &Prefix, package: &str) -> io::Result<Keyring> {
        // One name for the prefix, however the caller reached it.
        let root = prefix.root.canonicalize()?;
        Keyring::on(bus()?, &root.display().to_string(), package)
    }

    fn on(mut bus: Connection, prefix: &str, package: &str) -> io::Result<Keyring> {
        let args = [Arg::Str("plain"), Arg::Variant(Box::new(Arg::Str("")))];
        let reply = bus.call(SERVICE, SERVICE_PATH, SERVICE_IFACE, "OpenSession", &args)?;
        Ok(Keyring {
            session: path_at(&reply, 1)?,
            bus,
            prefix: prefix.to_owned(),
            package: package.to_owned(),
        })
    }

    /// The app's key. `sealed`: its Keystore needs the key it was sealed with, which is worth
    /// an unlock prompt; otherwise a missing key is made.
    fn key(&mut self, sealed: bool) -> io::Result<Key> {
        let (unlocked, locked) = self.search()?;
        let item = match (unlocked.into_iter().next(), locked.into_iter().next()) {
            (Some(item), _) => item,
            (None, Some(item)) if sealed => {
                self.unlock(&item)?;
                item
            }
            (None, Some(_)) => return Err(io::Error::other("the keyring is locked")),
            (None, None) if sealed => {
                return Err(io::Error::other("the keyring has no key for it"));
            }
            (None, None) => return self.create(),
        };
        let reply = self.bus.call(
            SERVICE,
            &item,
            ITEM_IFACE,
            "GetSecret",
            &[Arg::ObjectPath(&self.session)],
        )?;
        let secret = match reply.first().map(Value::inner) {
            Some(Value::Struct(fields)) => fields.get(2).and_then(bytes),
            _ => None,
        };
        secret
            .and_then(|s| from_hex(&s))
            .ok_or_else(|| bad("GetSecret"))
    }

    fn delete(&mut self) -> io::Result<()> {
        let (unlocked, locked) = self.search()?;
        for item in unlocked {
            self.bus.call(SERVICE, &item, ITEM_IFACE, "Delete", &[])?;
        }
        match locked.is_empty() {
            true => Ok(()),
            false => Err(io::Error::other("the keyring is locked")),
        }
    }

    /// The app's items: the unlocked and the locked ones.
    fn search(&mut self) -> io::Result<(Vec<String>, Vec<String>)> {
        let attributes = attributes(&self.prefix, &self.package);
        let reply = self.bus.call(
            SERVICE,
            SERVICE_PATH,
            SERVICE_IFACE,
            "SearchItems",
            &[attributes],
        )?;
        Ok((paths(reply.first()), paths(reply.get(1))))
    }

    /// Makes a key and stores it, unless that takes a prompt.
    fn create(&mut self) -> io::Result<Key> {
        let reply = self.bus.call(
            SERVICE,
            SERVICE_PATH,
            SERVICE_IFACE,
            "ReadAlias",
            &[Arg::Str("default")],
        )?;
        let collection = path_at(&reply, 0)?;
        if collection == "/" {
            return Err(io::Error::other("no default keyring"));
        }
        let locked = self.bus.call(
            SERVICE,
            &collection,
            dbus_lite::PROPERTIES,
            "Get",
            &[Arg::Str(COLLECTION_IFACE), Arg::Str("Locked")],
        )?;
        if locked.first().map(Value::inner) != Some(&Value::Bool(false)) {
            return Err(io::Error::other("the keyring is locked"));
        }
        let key = random()?;
        let label = format!("Droiduin Android Keystore key ({})", self.package);
        let properties = Arg::Dict(vec![
            ("org.freedesktop.Secret.Item.Label", Arg::Str(&label)),
            (
                "org.freedesktop.Secret.Item.Attributes",
                attributes(&self.prefix, &self.package),
            ),
        ]);
        let hex = to_hex(&key);
        let secret = Arg::Struct(vec![
            Arg::ObjectPath(&self.session),
            Arg::Bytes(&[]),
            Arg::Bytes(hex.as_bytes()),
            Arg::Str("text/plain"),
        ]);
        let reply = self.bus.call(
            SERVICE,
            &collection,
            COLLECTION_IFACE,
            "CreateItem",
            &[properties, secret, Arg::Bool(true)],
        )?;
        match path_at(&reply, 0)?.as_str() {
            // A prompt would have to be answered first: nothing is stored.
            "/" => Err(io::Error::other("the keyring asks before storing a key")),
            _ => Ok(key),
        }
    }

    /// Unlocks `item`, showing the keyring's prompt and waiting for the user's answer.
    fn unlock(&mut self, item: &str) -> io::Result<()> {
        let reply = self.bus.call(
            SERVICE,
            SERVICE_PATH,
            SERVICE_IFACE,
            "Unlock",
            &[Arg::Array("o", vec![Arg::ObjectPath(item)])],
        )?;
        let prompt = path_at(&reply, 1)?;
        if prompt == "/" {
            return Ok(());
        }
        eprintln!(
            "I/droiduin: waiting for the keyring to be unlocked, for {}'s Android Keystore",
            self.package
        );
        self.bus.add_match(&format!(
            "type='signal',interface='{PROMPT_IFACE}',member='Completed',path='{prompt}'"
        ))?;
        self.bus
            .call(SERVICE, &prompt, PROMPT_IFACE, "Prompt", &[Arg::Str("")])?;
        let deadline = Instant::now() + PROMPT_TIMEOUT;
        while Instant::now() < deadline {
            for s in self.bus.drain_signals()? {
                if s.member == "Completed" && s.path.as_deref() == Some(&prompt) {
                    return match s.body.first() {
                        Some(Value::Bool(false)) => Ok(()),
                        _ => Err(io::Error::other("the keyring's prompt was dismissed")),
                    };
                }
            }
            let fd = self.bus.fd();
            let mut poll = [rustix::event::PollFd::new(
                &fd,
                rustix::event::PollFlags::IN,
            )];
            let second = rustix::event::Timespec {
                tv_sec: 1,
                tv_nsec: 0,
            };
            let _ = rustix::event::poll(&mut poll, Some(&second));
        }
        Err(io::ErrorKind::TimedOut.into())
    }
}

/// Whether the keyring is turned off by environment (`DROIDUIN_KEYRING=file`, or
/// `DROIDUIN_HOST=none` with no `DROIDUIN_KEYRING_BUS`).
pub(crate) fn disabled() -> bool {
    if env::var_os("DROIDUIN_KEYRING").is_some_and(|k| k == "file") {
        return true;
    }
    env::var("DROIDUIN_KEYRING_BUS")
        .ok()
        .is_none_or(|a| a.is_empty())
        && env::var_os("DROIDUIN_HOST").is_some_and(|v| v == "none")
}

/// The bus to look for a Secret Service on (see the module's documentation).
pub(crate) fn bus() -> io::Result<Connection> {
    if env::var_os("DROIDUIN_KEYRING").is_some_and(|k| k == "file") {
        return Err(io::Error::other("DROIDUIN_KEYRING=file"));
    }
    match env::var("DROIDUIN_KEYRING_BUS") {
        Ok(address) if !address.is_empty() => Connection::open(&address),
        _ if env::var_os("DROIDUIN_HOST").is_some_and(|v| v == "none") => Err(io::Error::other(
            "DROIDUIN_HOST=none and no DROIDUIN_KEYRING_BUS",
        )),
        _ => Connection::session(),
    }
}

fn attributes<'a>(prefix: &'a str, package: &'a str) -> Arg<'a> {
    let entry = |k, v| Arg::Entry(Box::new((Arg::Str(k), Arg::Str(v))));
    Arg::Array(
        "{ss}",
        vec![
            entry("application", "droiduin-keystore"),
            entry("droiduin-prefix", prefix),
            entry("package", package),
        ],
    )
}

fn random() -> io::Result<Key> {
    let mut key = [0; 32];
    // SAFETY: getrandom(2) into a buffer of that length; up to 256 bytes come whole.
    let n = unsafe { libc::getrandom(key.as_mut_ptr().cast(), key.len(), 0) };
    match n == key.len() as isize {
        true => Ok(key),
        false => Err(io::Error::last_os_error()),
    }
}

fn to_hex(key: &Key) -> String {
    key.iter().map(|b| format!("{b:02x}")).collect()
}

fn from_hex(text: &[u8]) -> Option<Key> {
    if text.len() != 64 {
        return None;
    }
    let digit = |b: u8| char::from(b).to_digit(16).map(|d| d as u8);
    let mut key = [0; 32];
    for (byte, pair) in key.iter_mut().zip(text.as_chunks::<2>().0) {
        *byte = digit(pair[0])? << 4 | digit(pair[1])?;
    }
    Some(key)
}

fn bad(what: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("{what}: unexpected reply"),
    )
}

/// The object path at `i` of a reply.
fn path_at(reply: &[Value], i: usize) -> io::Result<String> {
    match reply.get(i).map(Value::inner) {
        Some(Value::Str(s)) => Ok(s.clone()),
        _ => Err(bad("the Secret Service")),
    }
}

/// An `ao` value's paths.
fn paths(v: Option<&Value>) -> Vec<String> {
    let Some(Value::Array(items)) = v else {
        return Vec::new();
    };
    let path = |i: &Value| match i {
        Value::Str(s) => Some(s.clone()),
        _ => None,
    };
    items.iter().filter_map(path).collect()
}

/// An `ay` value's bytes.
fn bytes(v: &Value) -> Option<Vec<u8>> {
    let Value::Array(items) = v else {
        return None;
    };
    let byte = |b: &Value| match b {
        Value::Uint(b) => u8::try_from(*b).ok(),
        _ => None,
    };
    items.iter().map(byte).collect()
}

#[cfg(test)]
mod tests {
    use std::{io::BufRead as _, path::PathBuf, process, sync::mpsc, thread};

    use super::*;
    use crate::tpm::tests::{fake, unavailable};

    #[test]
    fn hex_round_trips() {
        let key = random().unwrap();
        assert_eq!(from_hex(to_hex(&key).as_bytes()), Some(key));
        assert_eq!(from_hex(&[b'g'; 64]), None);
        assert_eq!(from_hex(b"00"), None);
    }

    #[test]
    fn sealed_files_are_told_by_their_magic() {
        let dir = test_dir("sealed");
        let file = dir.join(FILE);
        assert!(!is_sealed(&file));
        for (content, sealed) in [("DKS1....", false), ("DKS", false), ("DKS2....", true)] {
            fs::write(&file, content).unwrap();
            assert_eq!(is_sealed(&file), sealed, "{content}");
        }
        std::os::unix::fs::symlink(&file, dir.join("link")).unwrap();
        assert!(!is_sealed(&dir.join("link")));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn at_rest_tells_where_the_key_is() {
        let root = test_dir("at-rest");
        let prefix = Prefix { root: root.clone() };
        fs::create_dir_all(prefix.data_dir("a.b")).unwrap();
        assert_eq!(at_rest(&prefix, "a.b"), None);
        let file = prefix.data_dir("a.b").join(FILE);
        fs::write(&file, "DKS1....").unwrap();
        assert_eq!(at_rest(&prefix, "a.b"), Some(AtRest::Plain));
        fs::write(&file, "DKS2....").unwrap();
        assert_eq!(at_rest(&prefix, "a.b"), Some(AtRest::Keyring));
        write_tpm_file(&tpm_file(&prefix, "a.b"), b"blob").unwrap();
        assert_eq!(at_rest(&prefix, "a.b"), Some(AtRest::Tpm));
        fs::remove_dir_all(&root).unwrap();
    }

    fn test_dir(name: &str) -> PathBuf {
        let dir = env::temp_dir().join(format!("droiduin-keystore-{name}-{}", process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A private bus (no service directories: nothing is auto-started on it); ends with the test.
    struct Bus {
        daemon: process::Child,
        address: String,
        dir: PathBuf,
    }

    impl Bus {
        fn start(name: &str) -> Option<Bus> {
            let dir = test_dir(name);
            let conf = dir.join("bus.conf");
            let listen = dir.display();
            let text = format!(
                "<busconfig><type>session</type><listen>unix:dir={listen}</listen>\
                 <auth>EXTERNAL</auth><policy context=\"default\">\
                 <allow send_destination=\"*\" eavesdrop=\"true\"/><allow eavesdrop=\"true\"/>\
                 <allow own=\"*\"/></policy></busconfig>"
            );
            fs::write(&conf, text).unwrap();
            let mut daemon = process::Command::new("dbus-daemon")
                .arg(format!("--config-file={}", conf.display()))
                .args(["--nofork", "--print-address=1"])
                .stdout(process::Stdio::piped())
                .spawn()
                .ok()?;
            let mut address = String::new();
            io::BufReader::new(daemon.stdout.take().unwrap())
                .read_line(&mut address)
                .unwrap();
            Some(Bus {
                daemon,
                address: address.trim().to_owned(),
                dir,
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

    /// The fake service's state: its items (attributes and secret; the path is the index),
    /// whether it is locked, and how many unlock prompts it showed.
    #[derive(Default)]
    struct Fake {
        items: Vec<Option<(Value, Vec<u8>)>>,
        locked: bool,
        prompts: u32,
    }

    /// Serves a minimal Secret Service until the bus ends. Unlocking takes a prompt, which is
    /// answered at once.
    fn serve(address: &str, fake: &Mutex<Fake>, ready: mpsc::Sender<()>) {
        let mut bus = Connection::open(address).unwrap();
        bus.request_name(SERVICE).unwrap();
        ready.send(()).unwrap();
        loop {
            let call = match bus.next_call() {
                Ok(call) => call,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => continue,
                Err(_) => return,
            };
            let mut f = fake.lock().unwrap();
            let path = call.path.clone().unwrap_or_default();
            let index = path.rsplit('/').next().and_then(|i| i.parse().ok());
            let none = || Arg::Array("o", Vec::new());
            let sent = match call.member.as_str() {
                "OpenSession" => {
                    let empty = Arg::Variant(Box::new(Arg::Str("")));
                    bus.reply(&call, &[empty, Arg::ObjectPath("/session")])
                }
                "ReadAlias" => bus.reply(&call, &[Arg::ObjectPath("/collection")]),
                "Get" => bus.reply(&call, &[Arg::Variant(Box::new(Arg::Bool(f.locked)))]),
                "SearchItems" => {
                    let held = f.items.iter().enumerate();
                    let found: Vec<String> = held
                        .filter(|(_, i)| i.as_ref().is_some_and(|(a, _)| *a == call.body[0]))
                        .map(|(i, _)| format!("/item/{i}"))
                        .collect();
                    let refs = found.iter().map(|p| Arg::ObjectPath(p)).collect();
                    let found = Arg::Array("o", refs);
                    match f.locked {
                        true => bus.reply(&call, &[none(), found]),
                        false => bus.reply(&call, &[found, none()]),
                    }
                }
                "Unlock" => bus.reply(&call, &[none(), Arg::ObjectPath("/prompt")]),
                "Prompt" => {
                    f.prompts += 1;
                    f.locked = false;
                    bus.reply(&call, &[]).and_then(|()| {
                        let result = Arg::Variant(Box::new(Arg::Str("")));
                        let done = [Arg::Bool(false), result];
                        bus.emit(None, "/prompt", PROMPT_IFACE, "Completed", &done)
                    })
                }
                "CreateItem" => {
                    let Value::Array(properties) = &call.body[0] else {
                        panic!("{:?}", call.body)
                    };
                    let Value::Struct(attributes) = &properties[1] else {
                        panic!("{properties:?}")
                    };
                    let Value::Struct(secret) = &call.body[1] else {
                        panic!("{:?}", call.body)
                    };
                    let item = (attributes[1].inner().clone(), bytes(&secret[2]).unwrap());
                    f.items.push(Some(item));
                    let path = format!("/item/{}", f.items.len() - 1);
                    bus.reply(&call, &[Arg::ObjectPath(&path), Arg::ObjectPath("/")])
                }
                "GetSecret" => {
                    assert!(!f.locked);
                    let item: &Option<_> = &f.items[index.unwrap_or(usize::MAX)];
                    let secret = Arg::Struct(vec![
                        Arg::ObjectPath("/session"),
                        Arg::Bytes(&[]),
                        Arg::Bytes(&item.as_ref().unwrap().1),
                        Arg::Str("text/plain"),
                    ]);
                    bus.reply(&call, &[secret])
                }
                "Delete" => {
                    f.items[index.unwrap_or(usize::MAX)] = None;
                    bus.reply(&call, &[Arg::ObjectPath("/")])
                }
                other => bus.reply_error(&call, "org.freedesktop.DBus.Error.UnknownMethod", other),
            };
            sent.unwrap();
        }
    }

    #[test]
    fn keys_live_in_the_secret_service() {
        let Some(bus) = Bus::start("bus") else {
            eprintln!("skip: no dbus-daemon");
            return;
        };
        let open =
            |prefix, package| Keyring::on(Connection::open(&bus.address).unwrap(), prefix, package);
        assert!(open("/p", "a.b").is_err(), "no Secret Service");

        let fake = std::sync::Arc::new(Mutex::new(Fake::default()));
        let (ready, started) = mpsc::channel();
        let served = (bus.address.clone(), fake.clone());
        thread::spawn(move || serve(&served.0, &served.1, ready));
        started.recv().unwrap();
        let key = |prefix, package, sealed| open(prefix, package).unwrap().key(sealed);
        let lock = |locked| fake.lock().unwrap().locked = locked;

        // Never a new key for a sealed file, nor a prompt to make the first one.
        assert!(key("/p", "a.b", true).is_err());
        lock(true);
        assert!(key("/p", "a.b", false).is_err());
        assert!(fake.lock().unwrap().items.is_empty());
        lock(false);

        // Made once, per prefix and package.
        let first = key("/p", "a.b", false).unwrap();
        assert_eq!(key("/p", "a.b", false).unwrap(), first);
        assert_eq!(key("/p", "a.b", true).unwrap(), first);
        assert_ne!(key("/p", "a.c", false).unwrap(), first);
        assert_ne!(key("/q", "a.b", false).unwrap(), first);

        // Locked: only a sealed file's key is worth a prompt.
        lock(true);
        let prefix = Prefix {
            root: bus.dir.clone(),
        };
        let packages = ["a.b".to_owned()];
        let without =
            || without_key(Connection::open(&bus.address).unwrap(), &prefix, &packages).unwrap();
        assert_eq!(without(), packages, "another prefix's key");
        lock(false);
        let root = bus.dir.canonicalize().unwrap().display().to_string();
        key(&root, "a.b", false).unwrap();
        lock(true);
        assert!(without().is_empty());
        assert!(key("/p", "a.b", false).is_err());
        assert!(open("/p", "a.b").unwrap().delete().is_err());
        assert_eq!(fake.lock().unwrap().prompts, 0);
        assert_eq!(key("/p", "a.b", true).unwrap(), first);
        assert_eq!(fake.lock().unwrap().prompts, 1);

        // Deleted with the app's data, others' kept.
        open("/p", "a.b").unwrap().delete().unwrap();
        assert!(key("/p", "a.b", true).is_err());
        assert!(key("/p", "a.c", true).is_ok());
        assert_ne!(key("/p", "a.b", false).unwrap(), first);
    }

    fn no_keyring() -> io::Result<Keyring> {
        Err(io::Error::other("no Secret Service"))
    }

    fn unasked() -> io::Result<Keyring> {
        panic!("the keyring was asked")
    }

    fn untouched() -> Result<Tpm, tpm::Error> {
        panic!("the TPM was opened")
    }

    const ALL: [TpmUse; 3] = [TpmUse::Never, TpmUse::WithoutKeyring, TpmUse::Preferred];
    const TEST_TPM_FILE: &str = "a.b.tpm";

    #[test]
    fn the_environment_chooses_the_tpm() {
        let chosen = |keyring: Option<&str>, host: Option<&str>| {
            TpmUse::chosen(keyring.map(OsStr::new), host.map(OsStr::new))
        };
        assert_eq!(chosen(None, None), TpmUse::WithoutKeyring);
        assert_eq!(chosen(Some("tpm"), None), TpmUse::Preferred);
        assert_eq!(chosen(Some("file"), None), TpmUse::Never);
        assert_eq!(chosen(None, Some("none")), TpmUse::Never);
        assert_eq!(chosen(Some("tpm"), Some("none")), TpmUse::Never);
    }

    #[test]
    fn without_a_keyring_the_tpm_seals_the_key() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = test_dir("tpm-fallback");
        let tpm_dir = dir.join("keystore-tpm");
        let file = tpm_dir.join(TEST_TPM_FILE);
        let fallback = TpmUse::WithoutKeyring;

        // Neither, or the TPM turned off: no key, and nothing written.
        assert!(obtain(&file, false, fallback, no_keyring, unavailable).is_err());
        assert!(obtain(&file, false, TpmUse::Never, no_keyring, untouched).is_err());
        // A sealed Keystore's key is in the keyring that is away: never a new one.
        for tpm_use in ALL {
            assert!(obtain(&file, true, tpm_use, no_keyring, untouched).is_err());
        }
        assert!(!tpm_dir.exists());

        let key = obtain(&file, false, fallback, no_keyring, || Ok(fake(1))).unwrap();
        let dir_mode = fs::metadata(&tpm_dir).unwrap().permissions().mode();
        assert_eq!(dir_mode & 0o777, 0o700);
        let mode = fs::metadata(&file).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        assert_eq!(
            fs::read_dir(&tpm_dir).unwrap().count(),
            1,
            "no temporary file"
        );

        // From then on it is the app's key, with or without a keyring.
        for (sealed, tpm_use) in [
            (false, fallback),
            (true, fallback),
            (true, TpmUse::Preferred),
        ] {
            let again = obtain(&file, sealed, tpm_use, unasked, || Ok(fake(1)));
            assert_eq!(again.unwrap(), key);
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_tpm_file_that_does_not_open_is_kept() {
        let dir = test_dir("tpm-closed");
        let file = dir.join(TEST_TPM_FILE);
        let key = create_in_tpm(&file, || Ok(fake(1))).unwrap();
        let blob = fs::read(&file).unwrap();
        for sealed in [false, true] {
            for tpm_use in [TpmUse::WithoutKeyring, TpmUse::Preferred] {
                assert!(obtain(&file, sealed, tpm_use, unasked, unavailable).is_err());
                // Another TPM, or this one cleared.
                assert!(obtain(&file, sealed, tpm_use, unasked, || Ok(fake(2))).is_err());
            }
            assert!(obtain(&file, sealed, TpmUse::Never, unasked, untouched).is_err());
        }
        assert_eq!(fs::read(&file).unwrap(), blob);

        // Of two starts that make a key at once, the second takes the first's.
        assert_eq!(create_in_tpm(&file, || Ok(fake(1))).unwrap(), key);
        assert_eq!(fs::read(&file).unwrap(), blob);

        // Nor does the keyring step in when that one's file does not open.
        fs::remove_file(&file).unwrap();
        let raced = || {
            fs::write(&file, &blob).unwrap();
            Ok(fake(2))
        };
        assert!(obtain(&file, false, TpmUse::Preferred, unasked, raced).is_err());
        assert_eq!(fs::read(&file).unwrap(), blob);

        // Damaged, or not a plain file: not the same as none.
        fs::write(&file, &blob[..blob.len() - 1]).unwrap();
        let fallback = TpmUse::WithoutKeyring;
        assert!(obtain(&file, false, fallback, unasked, || Ok(fake(1))).is_err());
        fs::remove_file(&file).unwrap();
        std::os::unix::fs::symlink("/nonexistent", &file).unwrap();
        assert!(obtain(&file, false, fallback, unasked, untouched).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn keyring_keys_stay_in_the_keyring() {
        let Some(bus) = Bus::start("bus-tpm") else {
            eprintln!("skip: no dbus-daemon");
            return;
        };
        let fake_service = std::sync::Arc::new(Mutex::new(Fake::default()));
        let (ready, started) = mpsc::channel();
        let served = (bus.address.clone(), fake_service.clone());
        thread::spawn(move || serve(&served.0, &served.1, ready));
        started.recv().unwrap();
        let keyring = || Keyring::on(Connection::open(&bus.address).unwrap(), "/p", "a.b");
        let dir = test_dir("tpm-keyring");
        let file = dir.join(TEST_TPM_FILE);

        // By default the keyring comes first, for new and existing apps.
        let key = obtain(&file, false, TpmUse::WithoutKeyring, keyring, untouched).unwrap();
        for tpm_use in ALL {
            // A sealed Keystore keeps its key, whatever is preferred now.
            assert_eq!(
                obtain(&file, true, tpm_use, keyring, untouched).unwrap(),
                key
            );
        }
        // A locked keyring is not a missing one.
        fake_service.lock().unwrap().locked = true;
        assert!(obtain(&file, false, TpmUse::WithoutKeyring, keyring, untouched).is_err());
        fake_service.lock().unwrap().locked = false;
        // Preferred, but there is none.
        let preferred = TpmUse::Preferred;
        assert_eq!(
            obtain(&file, false, preferred, keyring, unavailable).unwrap(),
            key
        );
        assert!(!file.exists());

        // Preferred: a new key for a Keystore not sealed yet, which stays the app's.
        let in_tpm = obtain(&file, false, preferred, unasked, || Ok(fake(1))).unwrap();
        assert_ne!(in_tpm, key);
        let default = TpmUse::WithoutKeyring;
        assert_eq!(
            obtain(&file, true, default, unasked, || Ok(fake(1))).unwrap(),
            in_tpm
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn forgetting_a_key_removes_its_tpm_file() {
        let root = test_dir("tpm-forget");
        let file = root.join(TEST_TPM_FILE);
        fs::write(&file, "DTPM1").unwrap();
        fs::write(root.join("base.apk"), "").unwrap();
        forget_tpm_file(&file);
        assert!(!file.exists() && root.join("base.apk").exists());
        forget_tpm_file(&file);
        fs::remove_dir_all(&root).unwrap();
    }
}
