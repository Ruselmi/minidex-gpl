//! Seals an app's 32-byte Keystore key to this machine's TPM 2.0 (for `keystore_key`): raw
//! commands to `/dev/tpmrm0`, the kernel's resource manager, which gives each open file its
//! own transient objects and flushes them when it closes. Needs no root, only access to the
//! device (often the `tss` group).
//!
//! The parent is a primary key in the owner hierarchy, made again from the same template for
//! every use: the TPM derives the same key each time, so nothing takes a persistent handle.
//! Under it the key is a sealed data object, whose two halves [`Tpm::seal`] returns as a blob
//! that only this TPM opens, until its owner hierarchy is cleared (a firmware "clear TPM").
//! The objects have an empty authorization, so any user of the device opens the blob: it
//! protects a copied file or disk, not against this machine's own users of the TPM.
//!
//! Blob: `DTPM1`, then the object's `TPMT_PUBLIC` and its private part, each after its length
//! as a big-endian `u16`.
//!
//! Spec: TCG TPM 2.0 Library, parts 2 (structures) and 3 (commands),
//! <https://trustedcomputinggroup.org/resource/tpm-library-specification/>.

use std::{
    fmt,
    fs::{File, OpenOptions},
    io::{self, Read as _, Write as _},
    path::Path,
};

const DEVICE: &str = "/dev/tpmrm0";
const MAGIC: &[u8; 5] = b"DTPM1";

/// The kernel's `TPM_BUFSIZE`: no command or response is longer.
const MAX_MESSAGE: usize = 4096;
const HEADER: usize = 10;

const ST_NO_SESSIONS: u16 = 0x8001;
const ST_SESSIONS: u16 = 0x8002;

const CC_CREATE_PRIMARY: u32 = 0x131;
const CC_CREATE: u32 = 0x153;
const CC_LOAD: u32 = 0x157;
const CC_UNSEAL: u32 = 0x15e;
const CC_FLUSH_CONTEXT: u32 = 0x165;

const RH_OWNER: u32 = 0x4000_0001;
/// The password "session": the authorization value itself, here empty.
const RS_PW: u32 = 0x4000_0009;

const ALG_AES: u16 = 0x0006;
const ALG_KEYEDHASH: u16 = 0x0008;
const ALG_SHA256: u16 = 0x000b;
const ALG_NULL: u16 = 0x0010;
const ALG_ECC: u16 = 0x0023;
const ALG_CFB: u16 = 0x0043;
const ECC_NIST_P256: u16 = 0x0003;

const FIXED_TPM: u32 = 1 << 1;
const FIXED_PARENT: u32 = 1 << 4;
const SENSITIVE_DATA_ORIGIN: u32 = 1 << 5;
const USER_WITH_AUTH: u32 = 1 << 6;
const NO_DA: u32 = 1 << 10;
const RESTRICTED: u32 = 1 << 16;
const DECRYPT: u32 = 1 << 17;

#[derive(Debug)]
pub(crate) enum Error {
    /// The device can't be opened: no TPM 2.0, or no access to it.
    Unavailable(io::Error),
    Io(io::Error),
    /// The TPM refused a command, with this `TPM_RC`.
    Refused {
        command: &'static str,
        code: u32,
    },
    /// A response, or a blob, that isn't what it should be.
    Malformed(&'static str),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Unavailable(e) => write!(f, "no usable TPM 2.0 ({DEVICE}: {e})"),
            Error::Io(e) => write!(f, "{DEVICE}: {e}"),
            Error::Refused { command, code } => {
                write!(f, "the TPM refused {command} (TPM_RC {code:#x})")
            }
            Error::Malformed(what) => write!(f, "malformed {what}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<Error> for io::Error {
    fn from(e: Error) -> io::Error {
        io::Error::other(e)
    }
}

/// An open TPM.
pub(crate) struct Tpm(File);

impl Tpm {
    pub(crate) fn open() -> Result<Tpm, Error> {
        Tpm::open_at(Path::new(DEVICE))
    }

    fn open_at(device: &Path) -> Result<Tpm, Error> {
        let file = OpenOptions::new().read(true).write(true).open(device);
        file.map(Tpm).map_err(Error::Unavailable)
    }

    /// `key` as a blob that [`Tpm::unseal`] opens on this TPM only.
    pub(crate) fn seal(&mut self, key: &[u8; 32]) -> Result<Vec<u8>, Error> {
        let parent = self.create_primary()?;
        let created = self.create(parent, key);
        self.flush(parent);
        let (public, private) = created?;
        Ok([MAGIC, &*sized(&public), &sized(&private)].concat())
    }

    pub(crate) fn unseal(&mut self, blob: &[u8]) -> Result<[u8; 32], Error> {
        let (public, private) = parse_blob(blob).ok_or(Error::Malformed("sealed key file"))?;
        let parent = self.create_primary()?;
        let loaded = self.load(parent, public, private);
        self.flush(parent);
        let object = loaded?;
        let key = self.unseal_object(object);
        self.flush(object);
        key
    }

    /// The storage root key's handle.
    fn create_primary(&mut self) -> Result<u32, Error> {
        let what = "TPM2_CreatePrimary";
        let params = [
            &*sized(&sensitive(&[])),
            &sized(&primary_template()),
            &NO_CREATION_DATA,
        ];
        let command = authorized(CC_CREATE_PRIMARY, RH_OWNER, &params.concat());
        let response = self.transact(what, &command)?;
        Reader(&response).u32().ok_or(Error::Malformed(what))
    }

    /// Seals `key` under `parent`: the object's public and private parts.
    fn create(&mut self, parent: u32, key: &[u8; 32]) -> Result<(Vec<u8>, Vec<u8>), Error> {
        let what = "TPM2_Create";
        let params = [
            &*sized(&sensitive(key)),
            &sized(&sealed_template()),
            &NO_CREATION_DATA,
        ];
        let command = authorized(CC_CREATE, parent, &params.concat());
        let response = self.transact(what, &command)?;
        let parts = || {
            let mut r = Reader(&response);
            r.u32()?; // parameterSize
            let private = r.sized()?.to_vec();
            Some((r.sized()?.to_vec(), private))
        };
        parts().ok_or(Error::Malformed(what))
    }

    /// The loaded object's handle.
    fn load(&mut self, parent: u32, public: &[u8], private: &[u8]) -> Result<u32, Error> {
        let what = "TPM2_Load";
        let params = [sized(private), sized(public)].concat();
        let response = self.transact(what, &authorized(CC_LOAD, parent, &params))?;
        Reader(&response).u32().ok_or(Error::Malformed(what))
    }

    fn unseal_object(&mut self, object: u32) -> Result<[u8; 32], Error> {
        let what = "TPM2_Unseal";
        let response = self.transact(what, &authorized(CC_UNSEAL, object, &[]))?;
        let key = || {
            let mut r = Reader(&response);
            r.u32()?; // parameterSize
            r.sized()?.try_into().ok()
        };
        key().ok_or(Error::Malformed(what))
    }

    /// Best effort: the kernel flushes what is left when the device closes.
    fn flush(&mut self, handle: u32) {
        let command = message(ST_NO_SESSIONS, CC_FLUSH_CONTEXT, &handle.to_be_bytes());
        let _ = self.transact("TPM2_FlushContext", &command);
    }

    /// Sends one command and returns its response after the header.
    fn transact(&mut self, what: &'static str, command: &[u8]) -> Result<Vec<u8>, Error> {
        // The driver takes a command in one write and gives its response in one read.
        self.0.write_all(command).map_err(Error::Io)?;
        let mut response = vec![0; MAX_MESSAGE];
        let n = self.0.read(&mut response).map_err(Error::Io)?;
        response.truncate(n);
        let mut r = Reader(&response);
        let header = (|| Some((r.u16()?, r.u32()?, r.u32()?)))();
        match header {
            Some((_, size, code)) if size as usize == n => match code {
                0 => Ok(response.split_off(HEADER)),
                _ => Err(Error::Refused {
                    command: what,
                    code,
                }),
            },
            _ => Err(Error::Malformed(what)),
        }
    }
}

/// The end of a creation's parameters: empty `outsideInfo` (`TPM2B_DATA`), no `creationPCR`
/// (`TPML_PCR_SELECTION`).
const NO_CREATION_DATA: [u8; 6] = [0; 6];

/// A command: its header, then `body`.
fn message(tag: u16, code: u32, body: &[u8]) -> Vec<u8> {
    let size = (HEADER + body.len()) as u32;
    let mut out = tag.to_be_bytes().to_vec();
    out.extend(size.to_be_bytes());
    out.extend(code.to_be_bytes());
    out.extend(body);
    out
}

/// A command on `handle`, authorized with its empty password.
fn authorized(code: u32, handle: u32, params: &[u8]) -> Vec<u8> {
    let mut body = handle.to_be_bytes().to_vec();
    body.extend(9u32.to_be_bytes()); // authorizationSize
    body.extend(RS_PW.to_be_bytes());
    body.extend([0; 5]); // no nonce, no session attributes, an empty password
    body.extend(params);
    message(ST_SESSIONS, code, &body)
}

/// `TPM2B_*`: `bytes` after their length. They come from this module or from another `TPM2B`,
/// so they always fit.
fn sized(bytes: &[u8]) -> Vec<u8> {
    let mut out = (bytes.len() as u16).to_be_bytes().to_vec();
    out.extend(bytes);
    out
}

/// `TPMS_SENSITIVE_CREATE`: an empty authorization value, and the data to seal.
fn sensitive(data: &[u8]) -> Vec<u8> {
    [sized(&[]), sized(data)].concat()
}

/// `TPMT_PUBLIC` of the ECC P-256 storage root key (TCG TPM v2.0 Provisioning Guidance).
/// Never to change: another template is another key, which opens no existing blob.
fn primary_template() -> Vec<u8> {
    let attributes = FIXED_TPM
        | FIXED_PARENT
        | SENSITIVE_DATA_ORIGIN
        | USER_WITH_AUTH
        | NO_DA
        | RESTRICTED
        | DECRYPT;
    let mut out = public_head(ALG_ECC, attributes);
    // Children are wrapped with AES-128-CFB; then no signing scheme, the curve and no KDF.
    for v in [ALG_AES, 128, ALG_CFB, ALG_NULL, ECC_NIST_P256, ALG_NULL] {
        out.extend(v.to_be_bytes());
    }
    // The point: zeros, as the guidance has it.
    out.extend(sized(&[0; 32]));
    out.extend(sized(&[0; 32]));
    out
}

/// `TPMT_PUBLIC` of a sealed data object.
fn sealed_template() -> Vec<u8> {
    let mut out = public_head(
        ALG_KEYEDHASH,
        FIXED_TPM | FIXED_PARENT | USER_WITH_AUTH | NO_DA,
    );
    out.extend(ALG_NULL.to_be_bytes()); // no scheme: data, not an HMAC key
    out.extend(sized(&[])); // unique, which the TPM fills in
    out
}

/// What every `TPMT_PUBLIC` here starts with, up to its empty policy.
fn public_head(kind: u16, attributes: u32) -> Vec<u8> {
    let mut out = kind.to_be_bytes().to_vec();
    out.extend(ALG_SHA256.to_be_bytes());
    out.extend(attributes.to_be_bytes());
    out.extend(sized(&[]));
    out
}

/// A blob's public and private parts.
fn parse_blob(blob: &[u8]) -> Option<(&[u8], &[u8])> {
    let mut r = Reader(blob.strip_prefix(MAGIC)?);
    let parts = (r.sized()?, r.sized()?);
    r.0.is_empty().then_some(parts)
}

/// Reads big-endian fields off the front; `None` past the end.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (head, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(head)
    }

    fn u16(&mut self) -> Option<u16> {
        Some(u16::from_be_bytes(self.take(2)?.try_into().ok()?))
    }

    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_be_bytes(self.take(4)?.try_into().ok()?))
    }

    /// A `TPM2B`'s content.
    fn sized(&mut self) -> Option<&'a [u8]> {
        let n = self.u16()?;
        self.take(n.into())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::{
        os::{fd::OwnedFd, unix::net::UnixStream},
        thread,
    };

    use super::*;

    const PARENT: u32 = 0x8000_0000;
    const OBJECT: u32 = 0x8000_0001;

    /// A TPM that answers each command with what `answer` makes of it, over a socket pair.
    fn answering(mut answer: impl FnMut(&[u8]) -> Vec<u8> + Send + 'static) -> Tpm {
        let (ours, mut theirs) = UnixStream::pair().unwrap();
        thread::spawn(move || {
            let mut command = [0; MAX_MESSAGE];
            while let Ok(n @ 1..) = theirs.read(&mut command) {
                if theirs.write_all(&answer(&command[..n])).is_err() {
                    return;
                }
            }
        });
        Tpm(File::from(OwnedFd::from(ours)))
    }

    /// A fake TPM that seals with `seed` (its "private" part is the seed, then the data XORed
    /// with it), and refuses blobs of another seed, as a TPM does another one's, and handles
    /// that are not loaded.
    pub(crate) fn fake(seed: u8) -> Tpm {
        let mut parent = false;
        let mut object: Option<Vec<u8>> = None;
        answering(move |command| {
            let mut r = Reader(command);
            let tag = r.u16().unwrap();
            assert_eq!(r.u32().unwrap() as usize, command.len());
            let code = r.u32().unwrap();
            let handle = r.u32().unwrap();
            if code == CC_FLUSH_CONTEXT {
                assert_eq!(tag, ST_NO_SESSIONS);
                match handle {
                    PARENT => assert!(std::mem::take(&mut parent)),
                    _ => assert!(object.take().is_some()),
                }
                return message(ST_NO_SESSIONS, 0, &[]);
            }
            assert_eq!(tag, ST_SESSIONS);
            assert_eq!(r.take(13).unwrap(), b"\0\0\0\x09\x40\0\0\x09\0\0\0\0\0");
            let xor = |data: &[u8]| data.iter().map(|b| b ^ seed).collect::<Vec<u8>>();
            let (handles, params) = match code {
                CC_CREATE_PRIMARY => {
                    assert_eq!(handle, RH_OWNER);
                    parent = true;
                    (PARENT.to_be_bytes().to_vec(), sized(b"public"))
                }
                CC_CREATE => {
                    assert!(parent && handle == PARENT);
                    let mut sensitive = Reader(r.sized().unwrap());
                    assert_eq!(sensitive.sized().unwrap(), b"");
                    let private = [vec![seed], xor(sensitive.sized().unwrap())].concat();
                    let public = r.sized().unwrap();
                    (Vec::new(), [sized(&private), sized(public)].concat())
                }
                CC_LOAD => {
                    assert!(parent && handle == PARENT);
                    let private = r.sized().unwrap();
                    assert_eq!(r.sized().unwrap(), sealed_template());
                    if private[0] != seed {
                        return message(ST_NO_SESSIONS, 0x1df, &[]); // TPM_RC_INTEGRITY
                    }
                    object = Some(xor(&private[1..]));
                    (OBJECT.to_be_bytes().to_vec(), sized(b"name"))
                }
                CC_UNSEAL => {
                    assert_eq!(handle, OBJECT);
                    (Vec::new(), sized(object.as_ref().unwrap()))
                }
                _ => panic!("{code:#x}"),
            };
            let size = (params.len() as u32).to_be_bytes();
            let auth = [0, 0, 1, 0, 0];
            let body = [&*handles, &size, &params, &auth].concat();
            message(ST_SESSIONS, 0, &body)
        })
    }

    /// A TPM that can't be used.
    pub(crate) fn unavailable() -> Result<Tpm, Error> {
        Err(Error::Unavailable(io::ErrorKind::NotFound.into()))
    }

    #[test]
    fn commands_are_marshaled_as_the_spec_has_them() {
        let (sent, commands) = std::sync::mpsc::channel();
        let mut tpm = answering(move |command| {
            sent.send(command.to_vec()).unwrap();
            message(ST_NO_SESSIONS, 0x922, &[])
        });
        let mut hex = |call: &dyn Fn(&mut Tpm)| {
            call(&mut tpm);
            let command = commands.recv().unwrap();
            command
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>()
        };
        let auth = "00000009400000090000000000";
        let zeros = "00".repeat(32);
        assert_eq!(
            hex(&|t| assert!(t.create_primary().is_err())),
            format!(
                "80020000008300000131 40000001 {auth} 0004 0000 0000 \
                 005a 0023 000b 00030472 0000 0006 0080 0043 0010 0003 0010 \
                 0020{zeros} 0020{zeros} 0000 00000000"
            )
            .replace(' ', "")
        );
        assert_eq!(
            hex(&|t| assert!(t.create(PARENT, &[0x5a; 32]).is_err())),
            format!(
                "80020000005700000153 80000000 {auth} 0024 0000 0020{} \
                 000e 0008 000b 00000452 0000 0010 0000 0000 00000000",
                "5a".repeat(32)
            )
            .replace(' ', "")
        );
        assert_eq!(
            hex(&|t| assert!(t.load(PARENT, b"\x01", b"\x02\x03").is_err())),
            format!("80020000002200000157 80000000 {auth} 00020203 000101").replace(' ', "")
        );
        assert_eq!(
            hex(&|t| assert!(t.unseal_object(OBJECT).is_err())),
            format!("80020000001b0000015e 80000001 {auth}").replace(' ', "")
        );
        assert_eq!(hex(&|t| t.flush(OBJECT)), "80010000000e0000016580000001");
    }

    #[test]
    fn keys_round_trip_on_the_tpm_that_sealed_them() {
        let key = [7; 32];
        let mut tpm = fake(1);
        let blob = tpm.seal(&key).unwrap();
        assert!(blob.starts_with(b"DTPM1\x00\x0e"));
        // The fake checks that every object was flushed once.
        assert_eq!(tpm.unseal(&blob).unwrap(), key);
        assert_eq!(fake(1).unseal(&blob).unwrap(), key);
        assert!(matches!(
            fake(2).unseal(&blob),
            Err(Error::Refused {
                command: "TPM2_Load",
                code: 0x1df
            })
        ));
    }

    #[test]
    fn blobs_are_read_whole_or_not_at_all() {
        let blob = b"DTPM1\x00\x02ab\x00\x01c";
        assert_eq!(parse_blob(blob), Some((&b"ab"[..], &b"c"[..])));
        for n in 0..blob.len() {
            assert_eq!(parse_blob(&blob[..n]), None, "{n}");
        }
        assert_eq!(parse_blob(b"DTPM1\x00\x02ab\x00\x01cd"), None);
        assert_eq!(parse_blob(b"DTPM2\x00\x02ab\x00\x01c"), None);
        assert!(matches!(fake(1).unseal(b""), Err(Error::Malformed(_))));
    }

    #[test]
    fn bad_responses_are_errors() {
        let ok = |body: &[u8]| message(ST_SESSIONS, 0, body);
        let cut = message(ST_SESSIONS, 0, &PARENT.to_be_bytes())[..12].to_vec();
        for response in [vec![0x80], cut, ok(&[]), ok(&[0x80, 0])] {
            let mut tpm = answering(move |_| response.clone());
            assert!(matches!(tpm.create_primary(), Err(Error::Malformed(_))));
        }
        // A key of another length, and one longer than the response.
        for body in [&b"\0\0\0\x03\0\x01k"[..], b"\0\0\0\x03\0\x20k"] {
            let response = ok(body);
            let mut tpm = answering(move |_| response.clone());
            assert!(matches!(
                tpm.unseal_object(OBJECT),
                Err(Error::Malformed(_))
            ));
        }
    }

    #[test]
    fn a_device_that_does_not_open_is_unavailable() {
        use std::os::unix::fs::PermissionsExt as _;
        let missing = Tpm::open_at(Path::new("/nonexistent/tpmrm0"));
        assert!(matches!(missing, Err(Error::Unavailable(_))));
        let path = std::env::temp_dir().join(format!("droiduin-tpm-{}", std::process::id()));
        std::fs::write(&path, "").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000)).unwrap();
        let denied = Tpm::open_at(&path);
        std::fs::remove_file(&path).unwrap();
        // SAFETY: geteuid(2) has no preconditions. Root opens the file anyway.
        if unsafe { libc::geteuid() } != 0 {
            assert!(matches!(denied, Err(Error::Unavailable(_))));
        }
    }

    /// Leaves nothing in the TPM: only transient objects, flushed.
    #[test]
    #[ignore = "uses this machine's TPM"]
    fn a_real_tpm_seals_and_unseals() {
        let key = [0xa5; 32];
        let start = std::time::Instant::now();
        let blob = Tpm::open().unwrap().seal(&key).unwrap();
        eprintln!("sealed in {:?}, {} bytes", start.elapsed(), blob.len());
        let start = std::time::Instant::now();
        assert_eq!(Tpm::open().unwrap().unseal(&blob).unwrap(), key);
        eprintln!("unsealed in {:?}", start.elapsed());
        let mut damaged = blob;
        *damaged.last_mut().unwrap() ^= 1;
        assert!(matches!(
            Tpm::open().unwrap().unseal(&damaged),
            Err(Error::Refused { .. })
        ));
    }
}
