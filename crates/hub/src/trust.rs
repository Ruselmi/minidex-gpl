//! The Security section of an app's page: who signed the app (the SHA-256 of its signer
//! certificates, from the `data/app/<pkg>/signatures` file its install wrote) and how its
//! Android Keystore is protected at rest. Both are read from files alone: nothing here asks
//! the keyring, the TPM or D-Bus, so opening a page never prompts.

use std::{
    fs,
    io::{self, Read as _},
    os::unix::fs::OpenOptionsExt as _,
    path::Path,
};

use gpui::{App, ParentElement as _, SharedString, Styled as _, div};
use gpui_component::{Sizable as _, clipboard::Clipboard, h_flex, tag::Tag, v_flex};
use prefix::Prefix;
use sha2::{Digest as _, Sha256};

use crate::ui::{self, Card, Row};

/// What the section shows of one app, as its files say.
#[derive(Debug, Clone, PartialEq)]
pub struct Trust {
    signers: Signers,
    keystore: Keystore,
}

/// Who signed the installed APK.
#[derive(Debug, Clone, PartialEq)]
enum Signers {
    /// The SHA-256 fingerprint of each signer's certificate (`AA:BB:…`).
    Signed(Vec<String>),
    /// No certificate: an unsigned APK, or one installed as unsigned.
    Unsigned,
    Unreadable,
}

/// How the app's Android Keystore file is kept (`droiduin.security.Keystore`'s formats).
#[derive(Debug, Clone, Copy, PartialEq)]
enum Keystore {
    /// Encrypted, with its key sealed to the TPM.
    SealedTpm,
    /// Encrypted, with its key in the desktop's keyring.
    SealedKeyring,
    Unencrypted,
    /// The app stored no key yet.
    Missing,
    Unreadable,
}

impl Trust {
    pub fn read(prefix: &Prefix, package: &str) -> Trust {
        let tpm = (prefix.root)
            .join("data/system/keystore-tpm")
            .join(format!("{package}.tpm"));
        Trust {
            signers: Signers::read(&prefix.app_dir(package).join("signatures")),
            keystore: Keystore::classify(
                magic(&prefix.data_dir(package).join(".droiduin_keystore")),
                fs::symlink_metadata(tpm).is_ok(),
            ),
        }
    }

    pub fn section(&self, package: &str, cx: &App) -> gpui::Div {
        ui::section(
            "Security",
            "Who signed the app, and how its keys are kept.",
            cx,
        )
        .child(
            Card::new()
                .child(self.signers.row(package, cx))
                .child(self.keystore.row(package)),
        )
    }
}

impl Signers {
    fn read(path: &Path) -> Signers {
        match fs::read_to_string(path) {
            Ok(text) => Signers::parse(&text),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Signers::Unsigned,
            Err(_) => Signers::Unreadable,
        }
    }

    /// Reads the file's `signer <hex DER>` lines. Its `history` lines are certificates the
    /// signer rotated away from, not signers.
    fn parse(text: &str) -> Signers {
        let signers: Option<Vec<String>> = text
            .lines()
            .filter_map(|l| l.strip_prefix("signer "))
            .map(|hex| der(hex).map(|der| fingerprint(&der)))
            .collect();
        match signers {
            Some(s) if s.is_empty() => Signers::Unsigned,
            Some(s) => Signers::Signed(s),
            None => Signers::Unreadable,
        }
    }

    fn row(&self, package: &str, cx: &App) -> Row {
        let row = Row::new("Signing certificate");
        match self {
            Signers::Signed(prints) => row
                .description(
                    "SHA-256 fingerprint. Compare it with the one the developer publishes to \
                     check where the app comes from.",
                )
                .below(
                    v_flex()
                        .gap_2()
                        .children(prints.iter().enumerate().map(|(i, print)| {
                            h_flex()
                                .min_w_0()
                                .gap_1()
                                .child({
                                    // 16 bytes a line: wrapped by width, a line could end
                                    // inside a byte.
                                    let (first, second) = print.split_at(print.len() / 2 + 1);
                                    v_flex()
                                        .min_w_0()
                                        .child(ui::muted(first.to_owned(), cx))
                                        .child(ui::muted(second.to_owned(), cx))
                                })
                                .child(
                                    div().flex_shrink_0().child(
                                        Clipboard::new(SharedString::from(format!(
                                            "copy-signer-{i}-{package}"
                                        )))
                                        .value(print.clone())
                                        .tooltip("Copy fingerprint")
                                        .accessibility_label("Copy fingerprint"),
                                    ),
                                )
                        })),
                ),
            Signers::Unsigned => row
                .description("Installed without a certificate, so nothing says who made it.")
                .control(Tag::warning().small().outline().child("Unsigned")),
            Signers::Unreadable => row
                .description("The certificate its install recorded can't be read.")
                .control(Tag::secondary().small().child("Unknown")),
        }
    }
}

/// The bytes of a certificate in hexadecimal; `None` for anything else.
fn der(hex: &str) -> Option<Vec<u8>> {
    let digit = |b: u8| char::from(b).to_digit(16);
    let (pairs, rest) = hex.as_bytes().as_chunks::<2>();
    if pairs.is_empty() || !rest.is_empty() {
        return None;
    }
    pairs
        .iter()
        .map(|&[hi, lo]| u8::try_from(digit(hi)? << 4 | digit(lo)?).ok())
        .collect()
}

/// SHA-256 of `der` as certificate tools print it: `AA:BB:CC:…`.
fn fingerprint(der: &[u8]) -> String {
    let bytes: Vec<String> = Sha256::digest(der)
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect();
    bytes.join(":")
}

impl Keystore {
    /// From the Keystore file's first bytes, and whether the app has a TPM-sealed key.
    fn classify(magic: io::Result<[u8; 4]>, tpm: bool) -> Keystore {
        match magic {
            Ok(m) if &m == b"DKS2" && tpm => Keystore::SealedTpm,
            Ok(m) if &m == b"DKS2" => Keystore::SealedKeyring,
            Ok(m) if &m == b"DKS1" => Keystore::Unencrypted,
            Err(e) if e.kind() == io::ErrorKind::NotFound => Keystore::Missing,
            _ => Keystore::Unreadable,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Keystore::SealedTpm => "Sealed (TPM 2.0)",
            Keystore::SealedKeyring => "Sealed (Desktop keyring)",
            Keystore::Unencrypted => "Unencrypted",
            Keystore::Missing => "No keystore yet",
            Keystore::Unreadable => "Unknown",
        }
    }

    fn row(self, package: &str) -> Row {
        let tag = match self {
            Keystore::SealedTpm | Keystore::SealedKeyring => Tag::success(),
            Keystore::Unencrypted => Tag::warning().outline(),
            Keystore::Missing | Keystore::Unreadable => Tag::secondary(),
        };
        let help = (self == Keystore::Unencrypted).then(|| {
            ui::help(
                SharedString::from(format!("keystore-help-{package}")),
                "About the unencrypted keystore",
                "Only file permissions and the sandbox protect these keys on disk. They are \
                 sealed automatically the next time the app saves a key while a desktop \
                 keyring or TPM 2.0 is available.",
            )
        });
        Row::new("Keystore protection")
            .description(match self {
                Keystore::SealedTpm => {
                    "The app's keys are encrypted on disk, with a key only this computer's TPM \
                     opens."
                }
                Keystore::SealedKeyring => {
                    "The app's keys are encrypted on disk, with a key in your desktop's keyring."
                }
                Keystore::Unencrypted => "The app's keys are on disk without encryption.",
                Keystore::Missing => "The app hasn't stored any keys in the Android Keystore.",
                Keystore::Unreadable => "The app's keystore file can't be read.",
            })
            .control(
                h_flex()
                    .gap_1()
                    .children(help)
                    .child(tag.small().child(self.label())),
            )
    }
}

/// The first bytes of the file at `path`. The app writes that directory: no symlink is
/// followed and no FIFO waited for.
fn magic(path: &Path) -> io::Result<[u8; 4]> {
    let mut magic = [0; 4];
    fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?
        .read_exact(&mut magic)?;
    Ok(magic)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// SHA-256 of "abc" (hex 616263).
    const ABC: &str = "BA:78:16:BF:8F:01:CF:EA:41:41:40:DE:5D:AE:22:23:\
                       B0:03:61:A3:96:17:7A:9C:B4:10:FF:61:F2:00:15:AD";

    #[test]
    fn fingerprints_each_signer_but_not_its_history() {
        assert_eq!(
            Signers::parse("scheme 3\nsigner 616263\nhistory 00\nhistory 616263\n"),
            Signers::Signed(vec![ABC.into()])
        );
        let Signers::Signed(two) = Signers::parse("scheme 2\nsigner 00\nsigner 616263\n") else {
            panic!("not signed");
        };
        assert_eq!(two.len(), 2);
        assert_eq!(two[1], ABC);
        assert_eq!(Signers::parse(""), Signers::Unsigned);
        for bad in ["signer ", "signer 6", "signer +1", "signer zz", "signer é"] {
            assert_eq!(Signers::parse(bad), Signers::Unreadable, "{bad}");
        }
    }

    #[test]
    fn classifies_the_keystore_by_its_magic_and_tpm_key() {
        let missing = || Err(io::ErrorKind::NotFound.into());
        for (magic, tpm, want) in [
            (Ok(*b"DKS2"), true, "Sealed (TPM 2.0)"),
            (Ok(*b"DKS2"), false, "Sealed (Desktop keyring)"),
            (Ok(*b"DKS1"), false, "Unencrypted"),
            // The key was made, but the file not written since.
            (Ok(*b"DKS1"), true, "Unencrypted"),
            (missing(), false, "No keystore yet"),
            (missing(), true, "No keystore yet"),
            (Ok(*b"JUNK"), false, "Unknown"),
            (Err(io::ErrorKind::UnexpectedEof.into()), true, "Unknown"),
        ] {
            assert_eq!(Keystore::classify(magic, tpm).label(), want);
        }
    }

    #[test]
    fn reads_an_apps_files_without_following_its_links() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
            "../../target/hub-tests/trust-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        let prefix = Prefix { root: root.clone() };
        let (app, data) = (prefix.app_dir("a.b"), prefix.data_dir("a.b"));
        let tpm = root.join("data/system/keystore-tpm");
        for dir in [&app, &data, &tpm] {
            fs::create_dir_all(dir).unwrap();
        }
        let read = || Trust::read(&prefix, "a.b");
        assert_eq!(read().signers, Signers::Unsigned);
        assert_eq!(read().keystore, Keystore::Missing);
        fs::write(app.join("signatures"), "scheme 2\nsigner 616263\n").unwrap();
        fs::write(data.join(".droiduin_keystore"), "DKS2....").unwrap();
        assert_eq!(read().signers, Signers::Signed(vec![ABC.into()]));
        assert_eq!(read().keystore, Keystore::SealedKeyring);
        fs::write(tpm.join("a.b.tpm"), "blob").unwrap();
        assert_eq!(read().keystore, Keystore::SealedTpm);
        fs::rename(data.join(".droiduin_keystore"), data.join("other")).unwrap();
        std::os::unix::fs::symlink("other", data.join(".droiduin_keystore")).unwrap();
        assert_eq!(read().keystore, Keystore::Unreadable);
        fs::remove_dir_all(&root).unwrap();
    }
}
