//! Doctor's checks of what keeps apps' secrets and the user apart from them: the host services
//! behind apps' authentication prompts (`crate::host_auth`), how apps' Android Keystores are
//! kept (`crate::keystore_key`), and the apps with Full access, which run unsandboxed.
//!
//! Polkit and fprintd are never called, only asked about on their bus, so neither is started;
//! under `DROIDUIN_HOST=none` not even that. No key is read and no keyring prompt shown.

use std::{env, fs, io, path::Path};

use dbus_lite::Connection;
use settings::Permissions;

use super::{
    Check, Context, Group, Status,
    host::{Service, service},
    list,
};
use crate::{
    keystore_key::{self, AtRest},
    tpm::Tpm,
};

/// Where the packages put `packaging/com.droiduin.policy`.
const POLICY: &str = "/usr/share/polkit-1/actions/com.droiduin.policy";

pub(super) fn optional(ctx: &Context) -> Vec<Check> {
    vec![
        host_auth(auth_services(), Path::new(POLICY).is_file()),
        keystore(ctx),
    ]
}

/// Polkit and fprintd on the bus `crate::host_auth` uses.
fn auth_services() -> io::Result<(Service, Service)> {
    let var = |name| env::var(name).ok().filter(|v| !v.is_empty());
    let address = match var("DROIDUIN_AUTH_BUS") {
        Some(address) => address,
        None if env::var_os("DROIDUIN_HOST").is_some_and(|v| v == "none") => {
            return Err(io::Error::other("DROIDUIN_HOST=none"));
        }
        None => var("DBUS_SYSTEM_BUS_ADDRESS")
            .unwrap_or_else(|| "unix:path=/var/run/dbus/system_bus_socket".into()),
    };
    let mut bus = Connection::open(&address)?;
    Ok((
        service(&mut bus, "org.freedesktop.PolicyKit1")?,
        service(&mut bus, "net.reactivated.Fprint")?,
    ))
}

/// `policy`: whether Droiduin's Polkit policy is installed.
fn host_auth(services: io::Result<(Service, Service)>, policy: bool) -> Check {
    let new =
        |status, detail: String| Check::new("host-auth", Group::Optional, "Polkit", status, detail);
    let installed = match policy {
        true => "Droiduin's policy is installed",
        false => "Droiduin's policy is not installed",
    };
    let (polkit, fprintd) = match services {
        Ok(found) => found,
        Err(e) => return new(Status::Info, format!("not checked ({e}); {installed}")),
    };
    let state = |s| match s {
        Service::Running => "running",
        Service::Activatable => "not running (starts when needed)",
        Service::Absent => "not running",
    };
    let detail = format!(
        "Polkit {}; {installed}; fingerprint service (fprintd) {}",
        state(polkit),
        state(fprintd)
    );
    match (polkit, policy) {
        (Service::Absent, _) => new(
            Status::Info,
            format!("{detail}: apps can't ask for your password"),
        )
        .hint("Install Polkit and an authentication agent for your desktop"),
        (_, false) => new(
            Status::Info,
            format!("{detail}: apps' password prompts use Polkit's general action instead"),
        )
        .hint("Droiduin's packages install the policy"),
        (Service::Running, true) => new(Status::Ok, detail),
        (Service::Activatable, true) => new(Status::Info, detail),
    }
}

/// The apps' Keystore files by how they are kept, and whether the sealed ones' keys are there.
fn keystore(ctx: &Context) -> Check {
    let (mut plain, mut keyring, mut tpm) = (0, Vec::new(), Vec::new());
    // Every data dir: `uninstall --keep-data` leaves Keystores of apps no longer listed.
    let dirs = fs::read_dir(ctx.prefix.root.join("data/data"));
    for entry in dirs.into_iter().flatten().flatten() {
        let Ok(package) = entry.file_name().into_string() else {
            continue;
        };
        match keystore_key::at_rest(&ctx.prefix, &package) {
            Some(AtRest::Plain) => plain += 1,
            Some(AtRest::Keyring) => keyring.push(package),
            Some(AtRest::Tpm) => tpm.push(package),
            None => {}
        }
    }
    keyring.sort();
    tpm.sort();
    let device = match keystore_key::may_use_tpm() {
        true => Tpm::open().map(drop).map_err(|e| e.to_string()),
        false => Err("TPM turned off by DROIDUIN_KEYRING=file or DROIDUIN_HOST=none".into()),
    };
    let keys = keyring_keys(ctx, &keyring);
    keystores(plain, &keyring, &tpm, device, keys)
}

/// What the keyring says of the Keystores whose keys it should have.
#[derive(Debug, PartialEq)]
enum KeyringKeys {
    /// It has no key for these.
    Missing(Vec<String>),
    /// There is no keyring, for this reason.
    NoKeyring(String),
    /// Finding out would start it, or failed.
    Unknown(String),
}

fn keyring_keys(ctx: &Context, packages: &[String]) -> KeyringKeys {
    if packages.is_empty() {
        return KeyringKeys::Missing(Vec::new());
    }
    let mut bus = match keystore_key::bus() {
        Ok(bus) => bus,
        Err(e) => return KeyringKeys::NoKeyring(e.to_string()),
    };
    match service(&mut bus, keystore_key::SERVICE) {
        Ok(Service::Running) => match keystore_key::without_key(bus, &ctx.prefix, packages) {
            Ok(missing) => KeyringKeys::Missing(missing),
            Err(e) => KeyringKeys::Unknown(e.to_string()),
        },
        Ok(Service::Activatable) => KeyringKeys::Unknown("the keyring is not running".into()),
        Ok(Service::Absent) => KeyringKeys::NoKeyring("no Secret Service".into()),
        Err(e) => KeyringKeys::Unknown(e.to_string()),
    }
}

/// `plain` Keystores, and the packages whose key is in the keyring and in the TPM; `device`:
/// whether the TPM can be used.
fn keystores(
    plain: usize,
    keyring: &[String],
    tpm: &[String],
    device: Result<(), String>,
    keys: KeyringKeys,
) -> Check {
    let new = |status, detail: String| {
        Check::new("keystore", Group::Optional, "App keystores", status, detail)
    };
    let usable = match &device {
        Ok(()) => "TPM 2.0 usable".to_owned(),
        Err(why) => why.clone(),
    };
    if plain + keyring.len() + tpm.len() == 0 {
        return new(Status::Info, format!("none yet; {usable}"));
    }
    let mut detail = format!(
        "{} encrypted with a key in the keyring, {} with a key in the TPM, {plain} not \
         encrypted; {usable}",
        keyring.len(),
        tpm.len()
    );
    let mut unreadable = Vec::new();
    if let (Err(_), false) = (&device, tpm.is_empty()) {
        unreadable.push(format!("{} (the TPM can't be used)", list(tpm)));
    }
    match keys {
        KeyringKeys::Missing(missing) if !missing.is_empty() => unreadable.push(format!(
            "{} (the keyring has no key for this prefix)",
            list(&missing)
        )),
        KeyringKeys::NoKeyring(why) if !keyring.is_empty() => {
            unreadable.push(format!("{} ({why})", list(keyring)));
        }
        KeyringKeys::Unknown(why) => {
            detail.push_str(&format!("; keys in the keyring not checked ({why})"));
        }
        _ => {}
    }
    if !unreadable.is_empty() {
        return new(
            Status::Warn,
            format!("{detail}; can't be opened: {}", unreadable.join(", ")),
        )
        .hint(
            "Keys stay with the prefix's folder path (keyring) and this computer (TPM): move the \
             prefix back or bring the keyring or TPM back; else clear the apps' data",
        );
    }
    if plain > 0 {
        return new(Status::Info, detail).hint(
            "Keystores are encrypted once a keyring is unlocked, or a TPM usable, when the app runs",
        );
    }
    new(Status::Ok, detail)
}

/// The installed apps with Full access: the user's choice, so never a warning.
pub(super) fn full_access(ctx: &Context) -> Check {
    let new = |status, detail: String| {
        Check::new("full-access", Group::Apps, "Full access", status, detail)
    };
    let path = settings::permissions_path(&ctx.prefix.root);
    let apps = prefix::packages::read(&ctx.prefix.packages_list())
        .and_then(|installed| Ok((installed, Permissions::load(&path)?)));
    let (installed, permissions) = match apps {
        Ok(found) => found,
        Err(e) => return new(Status::Warn, format!("can't be read: {e}")),
    };
    let full: Vec<String> = installed
        .into_iter()
        .map(|p| p.name)
        .filter(|name| permissions.full_access(name))
        .collect();
    match full.len() {
        0 => new(Status::Ok, "no app runs unsandboxed".into()),
        n => new(
            Status::Info,
            format!("{n} unsandboxed, with your full access: {}", list(&full)),
        )
        .hint("Turn Full access off on the app's page in the Hub if it doesn't need it"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn polkit_is_ok_only_running_with_the_policy() {
        use Service::{Absent, Activatable, Running};
        let status = |polkit, policy| host_auth(Ok((polkit, Absent)), policy).status;
        assert_eq!(status(Running, true), Status::Ok);
        for (polkit, policy) in [(Running, false), (Activatable, true), (Absent, true)] {
            assert_eq!(status(polkit, policy), Status::Info, "{polkit:?} {policy}");
        }
        let c = host_auth(Err(io::Error::other("no bus")), true);
        assert_eq!(c.status, Status::Info);
        assert!(c.detail.contains("no bus") && c.detail.contains("policy is installed"));
    }

    #[test]
    fn full_access_names_installed_apps_only() {
        // Under target/, never /tmp.
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
            "../../target/doctor-tests/full-access-{}",
            std::process::id()
        ));
        fs::create_dir_all(root.join("data/system")).unwrap();
        let ctx = Context {
            prefix: prefix::Prefix { root: root.clone() },
            data_home: None,
            own_prefix: false,
        };
        assert_eq!(full_access(&ctx).status, Status::Ok);
        let package = |name: &str| prefix::packages::Package {
            name: name.into(),
            version_code: 1,
            version_name: "1".into(),
            label: name.into(),
            apk: String::new(),
            install_time_ms: 0,
            installer: None,
            uid: None,
        };
        let list = prefix::packages::format(&[package("a.b"), package("a.c")]);
        fs::write(ctx.prefix.packages_list(), list).unwrap();
        let apps = "[app.\"a.b\"]\nfull_access = \"true\"\n\n\
                    [app.\"gone\"]\nfull_access = \"true\"\n";
        fs::write(settings::permissions_path(&root), apps).unwrap();
        let c = full_access(&ctx);
        assert_eq!(c.status, Status::Info);
        assert_eq!(c.detail, "1 unsandboxed, with your full access: a.b");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn keystores_warn_only_when_a_key_is_gone() {
        let apps = ["a.b".to_owned()];
        let none = || KeyringKeys::Missing(Vec::new());
        let no_tpm = || Err("no usable TPM 2.0".to_owned());
        let check = |plain, keyring: &[String], tpm: &[String], device, keys| {
            keystores(plain, keyring, tpm, device, keys)
        };
        assert_eq!(check(0, &[], &[], no_tpm(), none()).status, Status::Info);
        assert_eq!(check(0, &apps, &[], no_tpm(), none()).status, Status::Ok);
        assert_eq!(check(0, &[], &apps, Ok(()), none()).status, Status::Ok);
        assert_eq!(check(1, &apps, &[], Ok(()), none()).status, Status::Info);
        let unknown = KeyringKeys::Unknown("not running".into());
        assert_eq!(check(0, &apps, &[], Ok(()), unknown).status, Status::Ok);

        let moved = check(0, &apps, &[], Ok(()), KeyringKeys::Missing(apps.to_vec()));
        assert_eq!(moved.status, Status::Warn);
        assert!(moved.detail.contains("a.b (the keyring has no key"));
        assert!(moved.hint.unwrap().contains("move the prefix back"));
        let gone = KeyringKeys::NoKeyring("no Secret Service".into());
        assert_eq!(check(0, &apps, &[], Ok(()), gone).status, Status::Warn);
        assert_eq!(check(0, &[], &apps, no_tpm(), none()).status, Status::Warn);
    }
}
