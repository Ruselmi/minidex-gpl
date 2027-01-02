// SPDX-License-Identifier: GPL-3.0-or-later
//! DNS / host resolution layer for the M8 runtime.
//!
//! This module provides everything the HLE thunks need to emulate Bionic
//! `getaddrinfo` / `freeaddrinfo` without pulling in extra dependencies:
//!
//! * [`DnsResolver`] resolves host names through literal-IP parsing, the
//!   built-in `localhost` rule, a parsed hosts file, a TTL cache, an optional
//!   UDP DNS client (A/AAAA/CNAME) and finally the host OS resolver via
//!   [`std::net::ToSocketAddrs`], with configurable IPv4/IPv6 ordering.
//! * [`DnsMessage`] is a small DNS wire-format parser/builder (RFC 1035
//!   names with compression pointers, A/AAAA/CNAME records).
//! * [`AddrInfo`] / [`serialize_addrinfo_list`] encode a Bionic
//!   `struct addrinfo` linked list (LP64, 48-byte nodes) plus `sockaddr_in`
//!   / `sockaddr_in6` blobs for guest memory, and [`AddrInfoHints`] decodes
//!   the guest-side hints struct.
//! * [`getaddrinfo`] assembles the full Bionic result list, honouring
//!   `AI_PASSIVE`, `AI_CANONNAME`, `AI_NUMERICHOST`, `AI_NUMERICSERV`,
//!   `AI_V4MAPPED`, `AI_ADDRCONFIG` and family/socktype/protocol filtering.
//! * [`connect_tcp_timeout`] / [`connect_any_timeout`] connect with a
//!   timeout and translate `std::io::Error` into Linux/Bionic `errno` values.
//!
//! `freeaddrinfo` needs no host-side state: the result list is written to
//! guest memory by the HLE layer and freed by the guest allocator.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt;
use std::io;
use std::net::{
    IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV6, TcpStream, ToSocketAddrs, UdpSocket,
};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

// ---------------------------------------------------------------------------
// Address families, socket types and getaddrinfo flags (Bionic / Linux).
// ---------------------------------------------------------------------------

pub const AF_UNSPEC: i32 = 0;
pub const AF_UNIX: i32 = 1;
pub const AF_INET: i32 = 2;
pub const AF_INET6: i32 = 10;

pub const SOCK_STREAM: i32 = 1;
pub const SOCK_DGRAM: i32 = 2;
pub const SOCK_RAW: i32 = 3;

pub const IPPROTO_IP: i32 = 0;
pub const IPPROTO_TCP: i32 = 6;
pub const IPPROTO_UDP: i32 = 17;

pub const AI_PASSIVE: i32 = 0x0001;
pub const AI_CANONNAME: i32 = 0x0002;
pub const AI_NUMERICHOST: i32 = 0x0004;
pub const AI_NUMERICSERV: i32 = 0x0008;
pub const AI_ALL: i32 = 0x0100;
pub const AI_ADDRCONFIG: i32 = 0x0400;
pub const AI_V4MAPPED: i32 = 0x0800;

/// Every `AI_*` bit understood by [`getaddrinfo`].
pub const AI_KNOWN_FLAGS: i32 =
    AI_PASSIVE | AI_CANONNAME | AI_NUMERICHOST | AI_NUMERICSERV | AI_ALL | AI_ADDRCONFIG | AI_V4MAPPED;

// ---------------------------------------------------------------------------
// EAI_* / h_errno codes.
// ---------------------------------------------------------------------------

pub const EAI_BADFLAGS: i32 = -1;
pub const EAI_NONAME: i32 = -2;
pub const EAI_AGAIN: i32 = -3;
pub const EAI_FAIL: i32 = -4;
pub const EAI_NODATA: i32 = -5;
pub const EAI_FAMILY: i32 = -6;
pub const EAI_SOCKTYPE: i32 = -7;
pub const EAI_SERVICE: i32 = -8;
pub const EAI_ADDRFAMILY: i32 = -9;
pub const EAI_MEMORY: i32 = -10;
pub const EAI_SYSTEM: i32 = -11;
pub const EAI_OVERFLOW: i32 = -12;

pub const HOST_NOT_FOUND: i32 = 1;
pub const TRY_AGAIN: i32 = 2;
pub const NO_RECOVERY: i32 = 3;
pub const NO_DATA: i32 = 4;

// ---------------------------------------------------------------------------
// Linux / Bionic errno values used by the socket helpers.
// ---------------------------------------------------------------------------

pub const ENOENT: i32 = 2;
pub const EINTR: i32 = 4;
pub const EIO: i32 = 5;
pub const EAGAIN: i32 = 11;
pub const ENOMEM: i32 = 12;
pub const EACCES: i32 = 13;
pub const EBUSY: i32 = 16;
pub const EEXIST: i32 = 17;
pub const ENODEV: i32 = 19;
pub const EINVAL: i32 = 22;
pub const EMFILE: i32 = 24;
pub const EPIPE: i32 = 32;
pub const ENOSYS: i32 = 38;
pub const ENOTSOCK: i32 = 88;
pub const EDESTADDRREQ: i32 = 89;
pub const EMSGSIZE: i32 = 90;
pub const EPROTOTYPE: i32 = 91;
pub const ENOPROTOOPT: i32 = 92;
pub const EPROTONOSUPPORT: i32 = 93;
pub const ESOCKTNOSUPPORT: i32 = 94;
pub const EOPNOTSUPP: i32 = 95;
pub const EAFNOSUPPORT: i32 = 97;
pub const EADDRINUSE: i32 = 98;
pub const EADDRNOTAVAIL: i32 = 99;
pub const ENETDOWN: i32 = 100;
pub const ENETUNREACH: i32 = 101;
pub const ENETRESET: i32 = 102;
pub const ECONNABORTED: i32 = 103;
pub const ECONNRESET: i32 = 104;
pub const ENOBUFS: i32 = 105;
pub const EISCONN: i32 = 106;
pub const ENOTCONN: i32 = 107;
pub const ETIMEDOUT: i32 = 110;
pub const ECONNREFUSED: i32 = 111;
pub const EHOSTDOWN: i32 = 112;
pub const EHOSTUNREACH: i32 = 113;
pub const EALREADY: i32 = 114;
pub const EINPROGRESS: i32 = 115;

// ---------------------------------------------------------------------------
// DNS wire-format constants.
// ---------------------------------------------------------------------------

pub const DNS_CLASS_IN: u16 = 1;

pub const DNS_TYPE_A: u16 = 1;
pub const DNS_TYPE_CNAME: u16 = 5;
pub const DNS_TYPE_AAAA: u16 = 28;

pub const DNS_FLAG_QR: u16 = 0x8000;
pub const DNS_FLAG_AA: u16 = 0x0400;
pub const DNS_FLAG_TC: u16 = 0x0200;
pub const DNS_FLAG_RD: u16 = 0x0100;
pub const DNS_FLAG_RA: u16 = 0x0080;

pub const DNS_RCODE_NOERROR: u16 = 0;
pub const DNS_RCODE_FORMERR: u16 = 1;
pub const DNS_RCODE_SERVFAIL: u16 = 2;
pub const DNS_RCODE_NXDOMAIN: u16 = 3;
pub const DNS_RCODE_NOTIMP: u16 = 4;
pub const DNS_RCODE_REFUSED: u16 = 5;

const DNS_HEADER_LEN: usize = 12;
const DNS_MAX_NAME_LEN: usize = 255;
const DNS_MAX_LABEL_LEN: usize = 63;
const DNS_MAX_POINTER_JUMPS: usize = 32;

// ---------------------------------------------------------------------------
// Errors.
// ---------------------------------------------------------------------------

/// Error returned by the resolver / `getaddrinfo` layer, carrying the
/// Bionic error code and `h_errno` value the guest expects.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EaiError {
    BadFlags,
    Noname(String),
    NoData(String),
    Again(String),
    Fail(String),
    Family,
    SockType,
    Service,
    Memory,
    System(String),
    Overflow,
    Timeout,
}

impl EaiError {
    /// `EAI_*` value returned by Bionic `getaddrinfo`.
    pub fn code(&self) -> i32 {
        match self {
            EaiError::BadFlags => EAI_BADFLAGS,
            EaiError::Noname(_) | EaiError::NoData(_) => EAI_NONAME,
            EaiError::Again(_) | EaiError::Timeout => EAI_AGAIN,
            EaiError::Fail(_) => EAI_FAIL,
            EaiError::Family => EAI_FAMILY,
            EaiError::SockType => EAI_SOCKTYPE,
            EaiError::Service => EAI_SERVICE,
            EaiError::Memory => EAI_MEMORY,
            EaiError::System(_) => EAI_SYSTEM,
            EaiError::Overflow => EAI_OVERFLOW,
        }
    }

    /// `h_errno` value for `gethostbyname`-family callers.
    pub fn h_errno(&self) -> i32 {
        match self {
            EaiError::Noname(_) => HOST_NOT_FOUND,
            EaiError::NoData(_) => NO_DATA,
            EaiError::Fail(_) => NO_RECOVERY,
            _ => TRY_AGAIN,
        }
    }

    /// Short human-readable detail (for HLE logs).
    pub fn detail(&self) -> String {
        match self {
            EaiError::BadFlags => "bad addrinfo flags".to_string(),
            EaiError::Noname(h) => format!("host not found: {h}"),
            EaiError::NoData(h) => format!("no address data for host: {h}"),
            EaiError::Again(m) => format!("temporary failure: {m}"),
            EaiError::Fail(m) => format!("name resolution failure: {m}"),
            EaiError::Family => "unsupported address family".to_string(),
            EaiError::SockType => "unsupported socket type / protocol".to_string(),
            EaiError::Service => "unsupported service".to_string(),
            EaiError::Memory => "out of memory".to_string(),
            EaiError::System(m) => format!("system error: {m}"),
            EaiError::Overflow => "result overflow".to_string(),
            EaiError::Timeout => "dns query timed out".to_string(),
        }
    }
}

impl fmt::Display for EaiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.detail())
    }
}

impl std::error::Error for EaiError {}

/// `gai_strerror`-style message for an `EAI_*` code.
pub fn gai_strerror(code: i32) -> &'static str {
    match code {
        EAI_BADFLAGS => "Bad value for ai_flags",
        EAI_NONAME => "Name or service not known",
        EAI_AGAIN => "Temporary failure in name resolution",
        EAI_FAIL => "Non-recoverable failure in name resolution",
        EAI_NODATA => "No address associated with hostname",
        EAI_FAMILY => "ai_family not supported",
        EAI_SOCKTYPE => "ai_socktype not supported",
        EAI_SERVICE => "Servname not supported for ai_socktype",
        EAI_ADDRFAMILY => "Address family for hostname not supported",
        EAI_MEMORY => "Memory allocation failure",
        EAI_SYSTEM => "System error",
        EAI_OVERFLOW => "Argument buffer overflow",
        _ => "Unknown error",
    }
}

// ---------------------------------------------------------------------------
// DNS packet model, parser and builder.
// ---------------------------------------------------------------------------

/// Error produced while parsing or serialising a DNS message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DnsError {
    Truncated,
    NameTooLong,
    LabelTooLong,
    BadName,
    BadPointer,
    BadRecord(String),
    CountOverflow,
}

impl fmt::Display for DnsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DnsError::Truncated => write!(f, "dns message truncated"),
            DnsError::NameTooLong => write!(f, "dns name longer than 255 bytes"),
            DnsError::LabelTooLong => write!(f, "dns label longer than 63 bytes"),
            DnsError::BadName => write!(f, "malformed dns name"),
            DnsError::BadPointer => write!(f, "invalid dns compression pointer"),
            DnsError::BadRecord(m) => write!(f, "malformed dns record: {m}"),
            DnsError::CountOverflow => write!(f, "dns section count overflow"),
        }
    }
}

impl std::error::Error for DnsError {}

/// DNS record type. Unknown types are kept verbatim in [`DnsType::Other`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DnsType {
    A,
    Cname,
    Aaaa,
    Other(u16),
}

impl DnsType {
    pub fn from_u16(value: u16) -> Self {
        match value {
            DNS_TYPE_A => DnsType::A,
            DNS_TYPE_CNAME => DnsType::Cname,
            DNS_TYPE_AAAA => DnsType::Aaaa,
            other => DnsType::Other(other),
        }
    }

    pub fn to_u16(self) -> u16 {
        match self {
            DnsType::A => DNS_TYPE_A,
            DnsType::Cname => DNS_TYPE_CNAME,
            DnsType::Aaaa => DNS_TYPE_AAAA,
            DnsType::Other(v) => v,
        }
    }
}

/// Parsed RDATA for the record types this resolver understands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecordData {
    A(Ipv4Addr),
    Aaaa(Ipv6Addr),
    Cname(String),
    Other(Vec<u8>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DnsQuestion {
    pub name: String,
    pub qtype: u16,
    pub qclass: u16,
}

impl DnsQuestion {
    pub fn new(name: impl Into<String>, qtype: u16) -> Self {
        Self {
            name: name.into(),
            qtype,
            qclass: DNS_CLASS_IN,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DnsRecord {
    pub name: String,
    pub rtype: DnsType,
    pub class: u16,
    pub ttl: u32,
    pub data: RecordData,
}

impl DnsRecord {
    pub fn a(name: impl Into<String>, ttl: u32, addr: Ipv4Addr) -> Self {
        Self {
            name: name.into(),
            rtype: DnsType::A,
            class: DNS_CLASS_IN,
            ttl,
            data: RecordData::A(addr),
        }
    }

    pub fn aaaa(name: impl Into<String>, ttl: u32, addr: Ipv6Addr) -> Self {
        Self {
            name: name.into(),
            rtype: DnsType::Aaaa,
            class: DNS_CLASS_IN,
            ttl,
            data: RecordData::Aaaa(addr),
        }
    }

    pub fn cname(name: impl Into<String>, ttl: u32, target: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            rtype: DnsType::Cname,
            class: DNS_CLASS_IN,
            ttl,
            data: RecordData::Cname(target.into()),
        }
    }

    pub fn other(name: impl Into<String>, rtype: u16, ttl: u32, data: Vec<u8>) -> Self {
        Self {
            name: name.into(),
            rtype: DnsType::Other(rtype),
            class: DNS_CLASS_IN,
            ttl,
            data: RecordData::Other(data),
        }
    }
}

/// Full DNS message (header + all sections).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DnsMessage {
    pub id: u16,
    pub flags: u16,
    pub questions: Vec<DnsQuestion>,
    pub answers: Vec<DnsRecord>,
    pub authorities: Vec<DnsRecord>,
    pub additionals: Vec<DnsRecord>,
}

impl DnsMessage {
    /// Build a recursive query (`RD` set, one question).
    pub fn query(id: u16, name: &str, qtype: u16) -> Self {
        Self {
            id,
            flags: DNS_FLAG_RD,
            questions: vec![DnsQuestion::new(name, qtype)],
            answers: Vec::new(),
            authorities: Vec::new(),
            additionals: Vec::new(),
        }
    }

    pub fn rcode(&self) -> u16 {
        self.flags & 0x000F
    }

    pub fn is_response(&self) -> bool {
        self.flags & DNS_FLAG_QR != 0
    }

    pub fn is_truncated(&self) -> bool {
        self.flags & DNS_FLAG_TC != 0
    }

    /// Serialise the message to wire format (no name compression).
    pub fn to_bytes(&self) -> Result<Vec<u8>, DnsError> {
        let qdcount = count_u16(self.questions.len())?;
        let ancount = count_u16(self.answers.len())?;
        let nscount = count_u16(self.authorities.len())?;
        let arcount = count_u16(self.additionals.len())?;

        let mut out = Vec::with_capacity(64);
        out.extend_from_slice(&self.id.to_be_bytes());
        out.extend_from_slice(&self.flags.to_be_bytes());
        out.extend_from_slice(&qdcount.to_be_bytes());
        out.extend_from_slice(&ancount.to_be_bytes());
        out.extend_from_slice(&nscount.to_be_bytes());
        out.extend_from_slice(&arcount.to_be_bytes());

        for q in &self.questions {
            encode_name(&q.name, &mut out)?;
            out.extend_from_slice(&q.qtype.to_be_bytes());
            out.extend_from_slice(&q.qclass.to_be_bytes());
        }
        for r in self
            .answers
            .iter()
            .chain(self.authorities.iter())
            .chain(self.additionals.iter())
        {
            encode_record(r, &mut out)?;
        }
        Ok(out)
    }

    /// Parse wire-format bytes. Compression pointers in any name position
    /// are followed; pointers must reference earlier offsets.
    pub fn parse(bytes: &[u8]) -> Result<Self, DnsError> {
        if bytes.len() < DNS_HEADER_LEN {
            return Err(DnsError::Truncated);
        }
        let id = read_u16(bytes, 0)?;
        let flags = read_u16(bytes, 2)?;
        let qdcount = read_u16(bytes, 4)? as usize;
        let ancount = read_u16(bytes, 6)? as usize;
        let nscount = read_u16(bytes, 8)? as usize;
        let arcount = read_u16(bytes, 10)? as usize;

        let mut pos = DNS_HEADER_LEN;
        let mut questions = Vec::with_capacity(qdcount.min(8));
        for _ in 0..qdcount {
            let (name, after_name) = read_name(bytes, pos)?;
            if after_name + 4 > bytes.len() {
                return Err(DnsError::Truncated);
            }
            let qtype = read_u16(bytes, after_name)?;
            let qclass = read_u16(bytes, after_name + 2)?;
            questions.push(DnsQuestion {
                name,
                qtype,
                qclass,
            });
            pos = after_name + 4;
        }
        let answers = parse_records(bytes, &mut pos, ancount)?;
        let authorities = parse_records(bytes, &mut pos, nscount)?;
        let additionals = parse_records(bytes, &mut pos, arcount)?;

        Ok(Self {
            id,
            flags,
            questions,
            answers,
            authorities,
            additionals,
        })
    }
}

fn count_u16(len: usize) -> Result<u16, DnsError> {
    u16::try_from(len).map_err(|_| DnsError::CountOverflow)
}

fn read_u16(buf: &[u8], off: usize) -> Result<u16, DnsError> {
    if off + 2 > buf.len() {
        return Err(DnsError::Truncated);
    }
    Ok(u16::from_be_bytes([buf[off], buf[off + 1]]))
}

fn read_u32(buf: &[u8], off: usize) -> Result<u32, DnsError> {
    if off + 4 > buf.len() {
        return Err(DnsError::Truncated);
    }
    Ok(u32::from_be_bytes([
        buf[off],
        buf[off + 1],
        buf[off + 2],
        buf[off + 3],
    ]))
}

fn parse_records(
    buf: &[u8],
    pos: &mut usize,
    count: usize,
) -> Result<Vec<DnsRecord>, DnsError> {
    let mut records = Vec::with_capacity(count.min(16));
    for _ in 0..count {
        records.push(parse_record(buf, pos)?);
    }
    Ok(records)
}

fn parse_record(buf: &[u8], pos: &mut usize) -> Result<DnsRecord, DnsError> {
    let (name, after_name) = read_name(buf, *pos)?;
    if after_name + 10 > buf.len() {
        return Err(DnsError::Truncated);
    }
    let rtype_raw = read_u16(buf, after_name)?;
    let class = read_u16(buf, after_name + 2)?;
    let ttl = read_u32(buf, after_name + 4)?;
    let rdlength = read_u16(buf, after_name + 8)? as usize;
    let rdata_start = after_name + 10;
    let rdata_end = rdata_start
        .checked_add(rdlength)
        .ok_or(DnsError::Truncated)?;
    if rdata_end > buf.len() {
        return Err(DnsError::Truncated);
    }
    let data = match rtype_raw {
        DNS_TYPE_A => {
            if rdlength != 4 {
                return Err(DnsError::BadRecord(format!("A rdlength {rdlength}")));
            }
            RecordData::A(Ipv4Addr::new(
                buf[rdata_start],
                buf[rdata_start + 1],
                buf[rdata_start + 2],
                buf[rdata_start + 3],
            ))
        }
        DNS_TYPE_AAAA => {
            if rdlength != 16 {
                return Err(DnsError::BadRecord(format!("AAAA rdlength {rdlength}")));
            }
            let mut octets = [0u8; 16];
            octets.copy_from_slice(&buf[rdata_start..rdata_end]);
            RecordData::Aaaa(Ipv6Addr::from(octets))
        }
        DNS_TYPE_CNAME => {
            let (target, consumed) = read_name(buf, rdata_start)?;
            if consumed != rdata_end {
                return Err(DnsError::BadRecord("CNAME rdlength mismatch".to_string()));
            }
            RecordData::Cname(target)
        }
        _ => RecordData::Other(buf[rdata_start..rdata_end].to_vec()),
    };
    *pos = rdata_end;
    Ok(DnsRecord {
        name,
        rtype: DnsType::from_u16(rtype_raw),
        class,
        ttl,
        data,
    })
}

fn read_name(buf: &[u8], start: usize) -> Result<(String, usize), DnsError> {
    let mut pos = start;
    let mut end: Option<usize> = None;
    let mut labels: Vec<&[u8]> = Vec::new();
    let mut total_len = 0usize;
    let mut jumps = 0usize;

    loop {
        if pos >= buf.len() {
            return Err(DnsError::Truncated);
        }
        let len = buf[pos];
        if len & 0xC0 == 0xC0 {
            if pos + 1 >= buf.len() {
                return Err(DnsError::Truncated);
            }
            let ptr = (((len & 0x3F) as usize) << 8) | buf[pos + 1] as usize;
            if end.is_none() {
                end = Some(pos + 2);
            }
            jumps += 1;
            if jumps > DNS_MAX_POINTER_JUMPS {
                return Err(DnsError::BadPointer);
            }
            // Compression pointers may only point backwards; this also
            // guarantees that loops cannot occur.
            if ptr >= pos || ptr >= buf.len() {
                return Err(DnsError::BadPointer);
            }
            pos = ptr;
            continue;
        }
        if len & 0xC0 != 0 {
            return Err(DnsError::BadName);
        }
        let len = len as usize;
        pos += 1;
        if len == 0 {
            break;
        }
        if len > DNS_MAX_LABEL_LEN {
            return Err(DnsError::LabelTooLong);
        }
        if pos + len > buf.len() {
            return Err(DnsError::Truncated);
        }
        total_len += len + 1;
        if total_len > DNS_MAX_NAME_LEN {
            return Err(DnsError::NameTooLong);
        }
        labels.push(&buf[pos..pos + len]);
        pos += len;
    }

    let mut name = String::new();
    for (i, label) in labels.iter().enumerate() {
        if i > 0 {
            name.push('.');
        }
        name.push_str(&String::from_utf8_lossy(label));
    }
    Ok((name, end.unwrap_or(pos)))
}

fn encode_name(name: &str, out: &mut Vec<u8>) -> Result<(), DnsError> {
    let trimmed = name.strip_suffix('.').unwrap_or(name);
    if trimmed.is_empty() {
        out.push(0);
        return Ok(());
    }
    let mut total = 0usize;
    for label in trimmed.split('.') {
        let bytes = label.as_bytes();
        if bytes.is_empty() {
            return Err(DnsError::BadName);
        }
        if bytes.len() > DNS_MAX_LABEL_LEN {
            return Err(DnsError::LabelTooLong);
        }
        total += bytes.len() + 1;
        if total > DNS_MAX_NAME_LEN {
            return Err(DnsError::NameTooLong);
        }
        out.push(bytes.len() as u8);
        out.extend_from_slice(bytes);
    }
    out.push(0);
    Ok(())
}

fn encode_record(record: &DnsRecord, out: &mut Vec<u8>) -> Result<(), DnsError> {
    encode_name(&record.name, out)?;
    let (rtype, rdata) = match &record.data {
        RecordData::A(ip) => (DNS_TYPE_A, ip.octets().to_vec()),
        RecordData::Aaaa(ip) => (DNS_TYPE_AAAA, ip.octets().to_vec()),
        RecordData::Cname(target) => {
            let mut buf = Vec::new();
            encode_name(target, &mut buf)?;
            (DNS_TYPE_CNAME, buf)
        }
        RecordData::Other(bytes) => (record.rtype.to_u16(), bytes.clone()),
    };
    let rdlength = count_u16(rdata.len())?;
    out.extend_from_slice(&rtype.to_be_bytes());
    out.extend_from_slice(&record.class.to_be_bytes());
    out.extend_from_slice(&record.ttl.to_be_bytes());
    out.extend_from_slice(&rdlength.to_be_bytes());
    out.extend_from_slice(&rdata);
    Ok(())
}

// ---------------------------------------------------------------------------
// Hostname helpers and hosts-file parsing.
// ---------------------------------------------------------------------------

/// Lowercase a host name and strip a single trailing dot.
pub fn normalize_host(host: &str) -> String {
    let trimmed = host.trim();
    let trimmed = trimmed.strip_suffix('.').unwrap_or(trimmed);
    trimmed.to_ascii_lowercase()
}

/// True for `localhost` and the reserved `.localhost` subtree (RFC 6761).
pub fn is_localhost_name(host: &str) -> bool {
    host == "localhost" || host.ends_with(".localhost")
}

/// One `/etc/hosts` line: an address and one or more aliases.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostEntry {
    pub ip: IpAddr,
    pub names: Vec<String>,
}

/// Parsed hosts file (address -> aliases), preserving file order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HostsFile {
    entries: Vec<HostEntry>,
}

impl HostsFile {
    pub fn empty() -> Self {
        Self::default()
    }

    /// Parse hosts-file text. Comments start with `#`; blank lines and
    /// malformed address lines are ignored.
    pub fn parse(text: &str) -> Self {
        let mut entries = Vec::new();
        for line in text.lines() {
            let line = line.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            let mut tokens = line.split_whitespace();
            let ip = match tokens.next().and_then(|tok| tok.parse::<IpAddr>().ok()) {
                Some(ip) => ip,
                None => continue,
            };
            let mut names = Vec::new();
            for tok in tokens {
                let name = normalize_host(tok);
                if !name.is_empty() && !names.contains(&name) {
                    names.push(name);
                }
            }
            if !names.is_empty() {
                entries.push(HostEntry { ip, names });
            }
        }
        Self { entries }
    }

    pub fn from_path(path: impl AsRef<Path>) -> io::Result<Self> {
        let text = std::fs::read_to_string(path)?;
        Ok(Self::parse(&text))
    }

    /// Platform hosts-file location.
    pub fn default_path() -> Option<PathBuf> {
        if cfg!(windows) {
            let root = std::env::var_os("SystemRoot")?;
            Some(
                PathBuf::from(root)
                    .join("System32")
                    .join("drivers")
                    .join("etc")
                    .join("hosts"),
            )
        } else {
            Some(PathBuf::from("/etc/hosts"))
        }
    }

    /// Load the platform hosts file; returns an empty table on any error.
    pub fn load_default() -> Self {
        Self::default_path()
            .and_then(|path| Self::from_path(path).ok())
            .unwrap_or_default()
    }

    pub fn entries(&self) -> &[HostEntry] {
        &self.entries
    }

    /// Addresses listed for `host` (case-insensitive, trailing dot ignored),
    /// deduplicated and in file order.
    pub fn lookup(&self, host: &str) -> Vec<IpAddr> {
        let wanted = normalize_host(host);
        let mut out = Vec::new();
        if wanted.is_empty() {
            return out;
        }
        for entry in &self.entries {
            if entry.names.iter().any(|name| name == &wanted) && !out.contains(&entry.ip) {
                out.push(entry.ip);
            }
        }
        out
    }
}

/// Parse `nameserver` lines from a resolv.conf-style file.
pub fn parse_resolv_conf(text: &str) -> Vec<IpAddr> {
    let mut servers = Vec::new();
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or("").trim();
        let mut tokens = line.split_whitespace();
        if tokens.next() != Some("nameserver") {
            continue;
        }
        let Some(tok) = tokens.next() else {
            continue;
        };
        let addr = tok.split('%').next().unwrap_or(tok);
        if let Ok(ip) = addr.parse::<IpAddr>() {
            if !servers.contains(&ip) {
                servers.push(ip);
            }
        }
    }
    servers
}

fn parse_server_spec(spec: &str) -> Option<SocketAddr> {
    let spec = spec.trim();
    if spec.is_empty() {
        return None;
    }
    if let Ok(sa) = spec.parse::<SocketAddr>() {
        return Some(sa);
    }
    if let Ok(ip) = spec.parse::<IpAddr>() {
        return Some(SocketAddr::new(ip, 53));
    }
    let (host, port) = spec.rsplit_once(':')?;
    let ip = host
        .trim_matches(|c| c == '[' || c == ']')
        .parse::<IpAddr>()
        .ok()?;
    let port = port.parse::<u16>().ok()?;
    Some(SocketAddr::new(ip, port))
}

/// DNS servers for [`DnsResolver::system`]: `MINIDEX_DNS_SERVER`
/// (comma-separated `ip[:port]`) overrides `/etc/resolv.conf`.
pub fn system_dns_servers() -> Vec<SocketAddr> {
    if let Ok(env) = std::env::var("MINIDEX_DNS_SERVER") {
        let list: Vec<SocketAddr> = env
            .split(',')
            .filter_map(parse_server_spec)
            .collect();
        if !list.is_empty() {
            return list;
        }
    }
    let text = std::fs::read_to_string("/etc/resolv.conf").unwrap_or_default();
    parse_resolv_conf(&text)
        .into_iter()
        .map(|ip| SocketAddr::new(ip, 53))
        .collect()
}

// ---------------------------------------------------------------------------
// Address ordering.
// ---------------------------------------------------------------------------

/// Preferred ordering when a host has both IPv4 and IPv6 addresses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddressOrder {
    Ipv4First,
    Ipv6First,
}

/// Deduplicate and stably order addresses by family preference.
pub fn order_addresses(addrs: &mut Vec<IpAddr>, order: AddressOrder) {
    let mut seen: Vec<IpAddr> = Vec::with_capacity(addrs.len());
    addrs.retain(|ip| {
        if seen.contains(ip) {
            false
        } else {
            seen.push(*ip);
            true
        }
    });
    match order {
        AddressOrder::Ipv4First => addrs.sort_by_key(|ip| if ip.is_ipv6() { 1 } else { 0 }),
        AddressOrder::Ipv6First => addrs.sort_by_key(|ip| if ip.is_ipv4() { 1 } else { 0 }),
    }
}

/// Which address families the local host can actually use (bind probe).
pub fn local_address_families() -> (bool, bool) {
    let v4 = UdpSocket::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0)).is_ok();
    let v6 = UdpSocket::bind(SocketAddr::new(IpAddr::V6(Ipv6Addr::UNSPECIFIED), 0)).is_ok();
    (v4, v6)
}

/// Resolve through the host OS (`std::net::ToSocketAddrs`) and re-order the
/// resulting addresses by family preference.
pub fn resolve_via_std(
    host: &str,
    port: u16,
    order: AddressOrder,
) -> Result<Vec<IpAddr>, EaiError> {
    let mut addrs = Vec::new();
    match (host, port).to_socket_addrs() {
        Ok(iter) => {
            for sa in iter {
                let ip = sa.ip();
                if !addrs.contains(&ip) {
                    addrs.push(ip);
                }
            }
        }
        Err(err) => {
            return Err(match err.kind() {
                io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => EaiError::Timeout,
                io::ErrorKind::Interrupted => EaiError::Again(err.to_string()),
                _ => EaiError::Noname(host.to_string()),
            });
        }
    }
    if addrs.is_empty() {
        return Err(EaiError::Noname(host.to_string()));
    }
    order_addresses(&mut addrs, order);
    Ok(addrs)
}

// ---------------------------------------------------------------------------
// UDP DNS client.
// ---------------------------------------------------------------------------

/// Result of resolving a name through DNS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DnsAnswer {
    pub addresses: Vec<IpAddr>,
    /// Final CNAME target, if the answer followed a CNAME chain.
    pub canonical: Option<String>,
    /// Minimum TTL across the records used to build the answer.
    pub ttl: u32,
}

/// Minimal DNS-over-UDP client (A/AAAA queries, CNAME chasing in-packet or
/// with follow-up queries, per-query timeout, server fallback and retries).
#[derive(Debug, Clone)]
pub struct UdpDnsClient {
    pub servers: Vec<SocketAddr>,
    pub timeout: Duration,
    pub retries: u8,
}

impl UdpDnsClient {
    pub fn new(server: SocketAddr, timeout: Duration) -> Self {
        Self {
            servers: vec![server],
            timeout,
            retries: 0,
        }
    }

    /// Send one datagram to `server` and wait up to `self.timeout` for a
    /// reply. Returns the raw response bytes.
    pub fn exchange(&self, server: SocketAddr, query: &[u8]) -> Result<Vec<u8>, EaiError> {
        let bind_addr = if server.is_ipv4() {
            SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0)
        } else {
            SocketAddr::new(IpAddr::V6(Ipv6Addr::UNSPECIFIED), 0)
        };
        let socket = UdpSocket::bind(bind_addr)
            .map_err(|e| EaiError::System(format!("udp bind failed: {e}")))?;
        socket
            .connect(server)
            .map_err(|e| EaiError::System(format!("udp connect failed: {e}")))?;
        let _ = socket.set_read_timeout(Some(self.timeout));
        let _ = socket.set_write_timeout(Some(self.timeout));
        socket
            .send(query)
            .map_err(|e| io_to_eai(&e, "udp send"))?;
        let mut buf = vec![0u8; 1232];
        let n = socket.recv(&mut buf).map_err(|e| io_to_eai(&e, "udp recv"))?;
        buf.truncate(n);
        Ok(buf)
    }

    /// Send `request` to one server and validate the reply envelope.
    pub fn query_server(
        &self,
        server: SocketAddr,
        request: &DnsMessage,
    ) -> Result<DnsMessage, EaiError> {
        let bytes = request
            .to_bytes()
            .map_err(|e| EaiError::Fail(format!("dns encode failed: {e}")))?;
        let raw = self.exchange(server, &bytes)?;
        let response = DnsMessage::parse(&raw)
            .map_err(|e| EaiError::Fail(format!("dns parse failed: {e}")))?;
        if !response.is_response() || response.id != request.id {
            return Err(EaiError::Again("dns response id mismatch".to_string()));
        }
        if response.is_truncated() {
            return Err(EaiError::Fail("dns truncated response".to_string()));
        }
        Ok(response)
    }

    fn request_with_retries(&self, name: &str, qtype: u16) -> Result<DnsMessage, EaiError> {
        let mut last_err = EaiError::Fail("dns: no servers configured".to_string());
        for _attempt in 0..=self.retries {
            for server in &self.servers {
                let request = DnsMessage::query(next_query_id(), name, qtype);
                match self.query_server(*server, &request) {
                    Ok(response) => match response.rcode() {
                        DNS_RCODE_NOERROR | DNS_RCODE_NXDOMAIN => return Ok(response),
                        DNS_RCODE_SERVFAIL => {
                            last_err = EaiError::Again("dns servfail".to_string())
                        }
                        DNS_RCODE_REFUSED => {
                            last_err = EaiError::Again("dns query refused".to_string())
                        }
                        other => {
                            last_err = EaiError::Fail(format!("dns response code {other}"))
                        }
                    },
                    Err(e) => last_err = e,
                }
            }
        }
        Err(last_err)
    }

    /// Resolve `name` to its A/AAAA records, following CNAME chains (which
    /// may span several records in one packet or require follow-up queries).
    pub fn resolve_name(&self, name: &str) -> Result<DnsAnswer, EaiError> {
        let qname = normalize_host(name);
        if qname.is_empty() {
            return Err(EaiError::Noname(String::from("(empty)")));
        }
        let mut queue: VecDeque<(String, u16)> = VecDeque::new();
        queue.push_back((qname.clone(), DNS_TYPE_A));
        queue.push_back((qname.clone(), DNS_TYPE_AAAA));
        let mut queried: HashSet<(String, u16)> = HashSet::new();

        let mut addresses: Vec<(IpAddr, u32)> = Vec::new();
        let mut canonical: Option<String> = None;
        let mut min_ttl: Option<u32> = None;
        let mut last_err: Option<EaiError> = None;
        let mut saw_nxdomain = false;
        let mut saw_nodata = false;
        let mut budget = 8usize;

        while let Some((host, qtype)) = queue.pop_front() {
            if budget == 0 {
                break;
            }
            if !queried.insert((host.clone(), qtype)) {
                continue;
            }
            budget -= 1;
            let response = match self.request_with_retries(&host, qtype) {
                Ok(resp) => resp,
                Err(err) => {
                    last_err = Some(err);
                    continue;
                }
            };
            if response.rcode() == DNS_RCODE_NXDOMAIN {
                saw_nxdomain = true;
                break;
            }
            let extracted = extract_from_response(&response, &host);
            if let Some(ttl) = extracted.ttl {
                min_ttl = Some(min_ttl.map_or(ttl, |m| m.min(ttl)));
            }
            if let Some(target) = extracted.canonical {
                canonical = Some(target.clone());
                if extracted.addresses.is_empty() && target != host {
                    queue.push_back((target, qtype));
                }
            }
            if extracted.addresses.is_empty() {
                if host == qname {
                    saw_nodata = true;
                }
            } else {
                for (ip, ttl) in extracted.addresses {
                    if let Some(existing) = addresses.iter_mut().find(|(i, _)| *i == ip) {
                        existing.1 = existing.1.min(ttl);
                    } else {
                        addresses.push((ip, ttl));
                    }
                }
            }
        }

        if saw_nxdomain {
            return Err(EaiError::Noname(qname));
        }
        if addresses.is_empty() {
            if saw_nodata {
                return Err(EaiError::NoData(qname));
            }
            return Err(last_err.unwrap_or_else(|| EaiError::Fail("dns: no addresses".to_string())));
        }
        Ok(DnsAnswer {
            addresses: addresses.into_iter().map(|(ip, _)| ip).collect(),
            canonical,
            ttl: min_ttl.unwrap_or(0),
        })
    }
}

fn io_to_eai(err: &io::Error, context: &str) -> EaiError {
    match err.kind() {
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut => EaiError::Timeout,
        io::ErrorKind::Interrupted => EaiError::Again(format!("{context}: interrupted")),
        io::ErrorKind::ConnectionRefused | io::ErrorKind::ConnectionReset => {
            EaiError::Again(format!("{context}: {err}"))
        }
        _ => EaiError::System(format!("{context}: {err}")),
    }
}

fn next_query_id() -> u16 {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    let mut hasher = RandomState::new().build_hasher();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    hasher.write_u64(nanos);
    hasher.write_u32(std::process::id());
    (hasher.finish() & 0xFFFF) as u16
}

struct Extracted {
    addresses: Vec<(IpAddr, u32)>,
    canonical: Option<String>,
    ttl: Option<u32>,
}

fn extract_from_response(message: &DnsMessage, query_name: &str) -> Extracted {
    let mut cnames: HashMap<String, (String, u32)> = HashMap::new();
    let mut addrs: HashMap<String, Vec<(IpAddr, u32)>> = HashMap::new();
    for record in &message.answers {
        let owner = normalize_host(&record.name);
        match &record.data {
            RecordData::Cname(target) => {
                cnames
                    .entry(owner)
                    .or_insert((normalize_host(target), record.ttl));
            }
            RecordData::A(ip) => addrs
                .entry(owner)
                .or_default()
                .push((IpAddr::V4(*ip), record.ttl)),
            RecordData::Aaaa(ip) => addrs
                .entry(owner)
                .or_default()
                .push((IpAddr::V6(*ip), record.ttl)),
            RecordData::Other(_) => {}
        }
    }

    let mut current = normalize_host(query_name);
    let mut visited: HashSet<String> = HashSet::new();
    let mut chain_ttl: Option<u32> = None;
    let mut canonical: Option<String> = None;
    let mut found: Vec<(IpAddr, u32)> = Vec::new();

    loop {
        if !visited.insert(current.clone()) || visited.len() > 16 {
            break;
        }
        if let Some(list) = addrs.get(&current) {
            found.extend(list.iter().copied());
        }
        if !found.is_empty() {
            break;
        }
        match cnames.get(&current) {
            Some((target, ttl)) => {
                chain_ttl = Some(chain_ttl.map_or(*ttl, |m| m.min(*ttl)));
                canonical = Some(target.clone());
                current = target.clone();
            }
            None => break,
        }
    }

    let mut ttl: Option<u32> = chain_ttl;
    for (_, record_ttl) in &found {
        ttl = Some(ttl.map_or(*record_ttl, |m| m.min(*record_ttl)));
    }
    Extracted {
        addresses: found,
        canonical,
        ttl,
    }
}

// ---------------------------------------------------------------------------
// Resolver with hosts file, TTL cache, DNS and std fallback.
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedHost {
    pub addresses: Vec<IpAddr>,
    /// Canonical (post-CNAME) name when the network resolver provided one.
    pub canonical: Option<String>,
}

#[derive(Debug, Clone)]
struct CacheEntry {
    addresses: Vec<IpAddr>,
    canonical: Option<String>,
    expires_at: Instant,
}

/// Host resolver used by the Bionic `getaddrinfo` HLE.
///
/// Lookup order: literal IP -> built-in `localhost` -> hosts file -> TTL
/// cache -> configured UDP DNS -> host OS resolver (`ToSocketAddrs`).
#[derive(Debug, Clone)]
pub struct DnsResolver {
    hosts: HostsFile,
    cache: HashMap<String, CacheEntry>,
    dns: Option<UdpDnsClient>,
    use_std_fallback: bool,
    order: AddressOrder,
    default_ttl: Duration,
    max_ttl: Duration,
    max_cache_entries: usize,
}

impl DnsResolver {
    /// Default resolver: platform hosts file + host OS fallback, no custom
    /// DNS client. Deterministic for literal IPs, `localhost`, hosts entries
    /// and cached names.
    pub fn new() -> Self {
        Self {
            hosts: HostsFile::load_default(),
            cache: HashMap::new(),
            dns: None,
            use_std_fallback: true,
            order: AddressOrder::Ipv6First,
            default_ttl: Duration::from_secs(60),
            max_ttl: Duration::from_secs(3600),
            max_cache_entries: 256,
        }
    }

    /// Offline resolver using only literal IPs, `localhost`, the supplied
    /// hosts table and an optional explicitly configured DNS client.
    pub fn local(hosts: HostsFile) -> Self {
        Self {
            hosts,
            cache: HashMap::new(),
            dns: None,
            use_std_fallback: false,
            order: AddressOrder::Ipv6First,
            default_ttl: Duration::from_secs(60),
            max_ttl: Duration::from_secs(3600),
            max_cache_entries: 256,
        }
    }

    /// Resolver wired to system DNS servers (see [`system_dns_servers`]).
    pub fn system() -> Self {
        let mut resolver = Self::new();
        let servers = system_dns_servers();
        if !servers.is_empty() {
            resolver.dns = Some(UdpDnsClient {
                servers,
                timeout: Duration::from_secs(2),
                retries: 1,
            });
        }
        resolver
    }

    pub fn with_hosts(mut self, hosts: HostsFile) -> Self {
        self.hosts = hosts;
        self
    }

    pub fn with_std_fallback(mut self, enabled: bool) -> Self {
        self.use_std_fallback = enabled;
        self
    }

    pub fn with_order(mut self, order: AddressOrder) -> Self {
        self.order = order;
        self
    }

    pub fn with_ttl_bounds(mut self, default_ttl: Duration, max_ttl: Duration) -> Self {
        self.default_ttl = default_ttl;
        self.max_ttl = max_ttl;
        self
    }

    pub fn with_dns_client(mut self, client: UdpDnsClient) -> Self {
        self.dns = Some(client);
        self
    }

    pub fn with_dns_server(self, server: SocketAddr, timeout: Duration) -> Self {
        let mut client = UdpDnsClient::new(server, timeout);
        client.retries = 1;
        self.with_dns_client(client)
    }

    pub fn order(&self) -> AddressOrder {
        self.order
    }

    pub fn clear_cache(&mut self) {
        self.cache.clear();
    }

    pub fn cache_len(&self) -> usize {
        self.cache.len()
    }

    /// Remaining cache lifetime for `host`, or `None` when absent/expired.
    pub fn cache_ttl(&self, host: &str, now: Instant) -> Option<Duration> {
        let name = normalize_host(host);
        let entry = self.cache.get(&name)?;
        if entry.expires_at > now {
            Some(entry.expires_at - now)
        } else {
            None
        }
    }

    fn insert_cache(
        &mut self,
        key: &str,
        addresses: &[IpAddr],
        canonical: &Option<String>,
        ttl: Duration,
        now: Instant,
    ) {
        if self.max_cache_entries == 0 || ttl.is_zero() {
            return;
        }
        if self.cache.len() >= self.max_cache_entries && !self.cache.contains_key(key) {
            self.cache.retain(|_, entry| entry.expires_at > now);
            if self.cache.len() >= self.max_cache_entries {
                if let Some(oldest) = self
                    .cache
                    .iter()
                    .min_by_key(|(_, entry)| entry.expires_at)
                    .map(|(k, _)| k.clone())
                {
                    self.cache.remove(&oldest);
                }
            }
        }
        self.cache.insert(
            key.to_string(),
            CacheEntry {
                addresses: addresses.to_vec(),
                canonical: canonical.clone(),
                expires_at: now + ttl,
            },
        );
    }

    pub fn resolve_host(&mut self, host: &str) -> Result<ResolvedHost, EaiError> {
        self.resolve_host_at(host, Instant::now())
    }

    /// Resolve `host` using `now` for cache insertion/expiry checks.
    pub fn resolve_host_at(&mut self, host: &str, now: Instant) -> Result<ResolvedHost, EaiError> {
        let host = host.trim();
        if host.is_empty() {
            return Err(EaiError::Noname(String::from("(empty)")));
        }
        if let Ok(ip) = host.parse::<IpAddr>() {
            return Ok(ResolvedHost {
                addresses: vec![ip],
                canonical: None,
            });
        }
        let name = normalize_host(host);
        if is_localhost_name(&name) {
            let mut addrs = vec![
                IpAddr::V6(Ipv6Addr::LOCALHOST),
                IpAddr::V4(Ipv4Addr::LOCALHOST),
            ];
            addrs.extend(self.hosts.lookup(&name));
            order_addresses(&mut addrs, self.order);
            return Ok(ResolvedHost {
                addresses: addrs,
                canonical: None,
            });
        }
        let hosts_hit = self.hosts.lookup(&name);
        if !hosts_hit.is_empty() {
            let mut addrs = hosts_hit;
            order_addresses(&mut addrs, self.order);
            return Ok(ResolvedHost {
                addresses: addrs,
                canonical: None,
            });
        }
        if let Some(entry) = self.cache.get(&name) {
            if now < entry.expires_at {
                return Ok(ResolvedHost {
                    addresses: entry.addresses.clone(),
                    canonical: entry.canonical.clone(),
                });
            }
        }
        self.cache.remove(&name);

        let mut dns_err: Option<EaiError> = None;
        if let Some(client) = &self.dns {
            match client.resolve_name(&name) {
                Ok(answer) if !answer.addresses.is_empty() => {
                    let mut addrs = answer.addresses;
                    order_addresses(&mut addrs, self.order);
                    let canonical = Some(answer.canonical.unwrap_or_else(|| name.clone()));
                    let ttl_secs = (answer.ttl as u64).min(self.max_ttl.as_secs());
                    if ttl_secs > 0 {
                        self.insert_cache(
                            &name,
                            &addrs,
                            &canonical,
                            Duration::from_secs(ttl_secs),
                            now,
                        );
                    }
                    return Ok(ResolvedHost {
                        addresses: addrs,
                        canonical,
                    });
                }
                Ok(_) => dns_err = Some(EaiError::NoData(name.clone())),
                Err(e) => dns_err = Some(e),
            }
        }
        if let Some(err) = &dns_err {
            let fallback_ok = matches!(
                err,
                EaiError::Timeout | EaiError::Again(_) | EaiError::Fail(_) | EaiError::System(_)
            );
            if !(self.use_std_fallback && fallback_ok) {
                return Err(err.clone());
            }
        }
        if self.use_std_fallback {
            let addrs = resolve_via_std(&name, 0, self.order)?;
            let ttl = self.default_ttl;
            if !ttl.is_zero() {
                self.insert_cache(&name, &addrs, &None, ttl, now);
            }
            return Ok(ResolvedHost {
                addresses: addrs,
                canonical: None,
            });
        }
        Err(dns_err.unwrap_or_else(|| EaiError::Noname(name.clone())))
    }
}

impl Default for DnsResolver {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// Service name parsing.
// ---------------------------------------------------------------------------

/// Parse a `getaddrinfo` service: numeric port, well-known name, or empty
/// (port 0). `protocol` selects the transport; `numeric_only` corresponds to
/// `AI_NUMERICSERV`.
pub fn parse_service(service: &str, protocol: i32, numeric_only: bool) -> Result<u16, EaiError> {
    let service = service.trim();
    if service.is_empty() {
        return Ok(0);
    }
    if let Ok(port) = service.parse::<u32>() {
        if port <= u16::MAX as u32 {
            return Ok(port as u16);
        }
        return Err(EaiError::Service);
    }
    if numeric_only {
        return Err(EaiError::Service);
    }
    let name = service.to_ascii_lowercase();
    let is_udp = protocol == IPPROTO_UDP;
    let port = match (name.as_str(), is_udp) {
        ("http", _) => 80,
        ("https", _) => 443,
        ("domain", _) | ("dns", _) => 53,
        ("ssh", _) => 22,
        ("ftp", _) => 21,
        ("smtp", _) => 25,
        ("ntp", true) => 123,
        _ => return Err(EaiError::Service),
    };
    Ok(port)
}

// ---------------------------------------------------------------------------
// Bionic struct addrinfo / sockaddr layout helpers.
// ---------------------------------------------------------------------------

/// `sizeof(struct addrinfo)` on LP64 Bionic.
pub const ADDRINFO_SIZE: usize = 48;
pub const ADDRINFO_AI_FLAGS: usize = 0;
pub const ADDRINFO_AI_FAMILY: usize = 4;
pub const ADDRINFO_AI_SOCKTYPE: usize = 8;
pub const ADDRINFO_AI_PROTOCOL: usize = 12;
pub const ADDRINFO_AI_ADDRLEN: usize = 16;
pub const ADDRINFO_AI_ADDR: usize = 24;
pub const ADDRINFO_AI_CANONNAME: usize = 32;
pub const ADDRINFO_AI_NEXT: usize = 40;

pub const SOCKADDR_IN_SIZE: usize = 16;
pub const SOCKADDR_IN6_SIZE: usize = 28;

/// Caller-supplied `struct addrinfo` hints.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AddrInfoHints {
    pub flags: i32,
    pub family: i32,
    pub socktype: i32,
    pub protocol: i32,
}

impl AddrInfoHints {
    /// Decode the first 16 bytes of a guest `struct addrinfo` passed as hints.
    pub fn from_bionic_bytes(bytes: &[u8]) -> Result<Self, EaiError> {
        if bytes.len() < 16 {
            return Err(EaiError::Fail(
                "addrinfo hints buffer shorter than 16 bytes".to_string(),
            ));
        }
        Ok(Self {
            flags: get_i32_le(bytes, ADDRINFO_AI_FLAGS),
            family: get_i32_le(bytes, ADDRINFO_AI_FAMILY),
            socktype: get_i32_le(bytes, ADDRINFO_AI_SOCKTYPE),
            protocol: get_i32_le(bytes, ADDRINFO_AI_PROTOCOL),
        })
    }

    /// Encode as a zero-padded 48-byte guest `struct addrinfo`.
    pub fn to_bionic_bytes(&self) -> [u8; ADDRINFO_SIZE] {
        let mut out = [0u8; ADDRINFO_SIZE];
        put_i32_le(&mut out, ADDRINFO_AI_FLAGS, self.flags);
        put_i32_le(&mut out, ADDRINFO_AI_FAMILY, self.family);
        put_i32_le(&mut out, ADDRINFO_AI_SOCKTYPE, self.socktype);
        put_i32_le(&mut out, ADDRINFO_AI_PROTOCOL, self.protocol);
        out
    }
}

/// One resolved `addrinfo` entry (host-side representation).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddrInfo {
    pub ai_flags: i32,
    pub ai_family: i32,
    pub ai_socktype: i32,
    pub ai_protocol: i32,
    pub ai_addr: SocketAddr,
    pub ai_canonname: Option<String>,
}

impl AddrInfo {
    pub fn addr_len(&self) -> usize {
        sockaddr_len(&self.ai_addr)
    }
}

/// Location of one serialized entry inside the guest buffer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddrinfoLayout {
    /// Guest base address the buffer was laid out at.
    pub base: u64,
    /// Offset of this entry's 48-byte `struct addrinfo`.
    pub node_offset: usize,
    /// Offset of the `sockaddr_in`/`sockaddr_in6` blob.
    pub addr_offset: usize,
    /// Size of the sockaddr blob (16 or 28).
    pub addr_len: usize,
    /// Offset of the NUL-terminated `ai_canonname` string, if any.
    pub canonname_offset: Option<usize>,
    /// Offset of the next `struct addrinfo`, if any.
    pub next_offset: Option<usize>,
}

impl AddrinfoLayout {
    pub fn node_va(&self, base: u64) -> u64 {
        base + self.node_offset as u64
    }

    pub fn addr_va(&self, base: u64) -> u64 {
        base + self.addr_offset as u64
    }

    pub fn canonname_va(&self, base: u64) -> Option<u64> {
        self.canonname_offset.map(|off| base + off as u64)
    }
}

pub fn sockaddr_len(addr: &SocketAddr) -> usize {
    match addr {
        SocketAddr::V4(_) => SOCKADDR_IN_SIZE,
        SocketAddr::V6(_) => SOCKADDR_IN6_SIZE,
    }
}

/// Encode a `SocketAddr` as Bionic `struct sockaddr_in` or `sockaddr_in6`
/// (little-endian family/flowinfo/scope, big-endian port, network-order IP).
pub fn sockaddr_bytes(addr: &SocketAddr) -> Vec<u8> {
    match addr {
        SocketAddr::V4(v4) => {
            let mut out = Vec::with_capacity(SOCKADDR_IN_SIZE);
            out.extend_from_slice(&(AF_INET as u16).to_le_bytes());
            out.extend_from_slice(&v4.port().to_be_bytes());
            out.extend_from_slice(&v4.ip().octets());
            out.resize(SOCKADDR_IN_SIZE, 0);
            out
        }
        SocketAddr::V6(v6) => {
            let mut out = Vec::with_capacity(SOCKADDR_IN6_SIZE);
            out.extend_from_slice(&(AF_INET6 as u16).to_le_bytes());
            out.extend_from_slice(&v6.port().to_be_bytes());
            out.extend_from_slice(&v6.flowinfo().to_le_bytes());
            out.extend_from_slice(&v6.ip().octets());
            out.extend_from_slice(&v6.scope_id().to_le_bytes());
            out
        }
    }
}

/// Decode a guest `sockaddr_in` / `sockaddr_in6` buffer.
pub fn parse_sockaddr(bytes: &[u8]) -> Option<SocketAddr> {
    if bytes.len() < 2 {
        return None;
    }
    let family = u16::from_le_bytes([bytes[0], bytes[1]]) as i32;
    match family {
        AF_INET => {
            if bytes.len() < SOCKADDR_IN_SIZE {
                return None;
            }
            let port = u16::from_be_bytes([bytes[2], bytes[3]]);
            let ip = Ipv4Addr::new(bytes[4], bytes[5], bytes[6], bytes[7]);
            Some(SocketAddr::new(IpAddr::V4(ip), port))
        }
        AF_INET6 => {
            if bytes.len() < SOCKADDR_IN6_SIZE {
                return None;
            }
            let port = u16::from_be_bytes([bytes[2], bytes[3]]);
            let flowinfo = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
            let mut octets = [0u8; 16];
            octets.copy_from_slice(&bytes[8..24]);
            let scope_id = u32::from_le_bytes([bytes[24], bytes[25], bytes[26], bytes[27]]);
            Some(SocketAddr::V6(SocketAddrV6::new(
                Ipv6Addr::from(octets),
                port,
                flowinfo,
                scope_id,
            )))
        }
        _ => None,
    }
}

/// Serialize an ordered `addrinfo` list into a flat buffer suitable for
/// writing at guest address `base`. `ai_next` / `ai_addr` / `ai_canonname`
/// pointers are absolute guest addresses relative to `base`.
pub fn serialize_addrinfo_list(
    base: u64,
    list: &[AddrInfo],
) -> (Vec<u8>, Vec<AddrinfoLayout>) {
    let n = list.len();
    let mut offsets: Vec<(usize, usize, Option<usize>)> = Vec::with_capacity(n);
    let mut cursor = n * ADDRINFO_SIZE;
    cursor = (cursor + 7) & !7;
    for entry in list {
        let addr_offset = cursor;
        let len = sockaddr_len(&entry.ai_addr);
        cursor += len;
        cursor = (cursor + 7) & !7;
        let canonname_offset = match &entry.ai_canonname {
            Some(name) => {
                let off = cursor;
                cursor += name.len() + 1;
                Some(off)
            }
            None => None,
        };
        offsets.push((addr_offset, len, canonname_offset));
    }

    let mut buf = vec![0u8; cursor];
    let mut layouts = Vec::with_capacity(n);
    for (i, entry) in list.iter().enumerate() {
        let node_offset = i * ADDRINFO_SIZE;
        let (addr_offset, addr_len, canonname_offset) = offsets[i];
        let addr_ptr = base + addr_offset as u64;
        let canon_ptr = canonname_offset
            .map(|off| base + off as u64)
            .unwrap_or(0);
        let next_offset = if i + 1 < n {
            Some((i + 1) * ADDRINFO_SIZE)
        } else {
            None
        };
        let next_ptr = next_offset.map(|off| base + off as u64).unwrap_or(0);

        put_i32_le(&mut buf, node_offset + ADDRINFO_AI_FLAGS, entry.ai_flags);
        put_i32_le(&mut buf, node_offset + ADDRINFO_AI_FAMILY, entry.ai_family);
        put_i32_le(&mut buf, node_offset + ADDRINFO_AI_SOCKTYPE, entry.ai_socktype);
        put_i32_le(&mut buf, node_offset + ADDRINFO_AI_PROTOCOL, entry.ai_protocol);
        put_u32_le(
            &mut buf,
            node_offset + ADDRINFO_AI_ADDRLEN,
            addr_len as u32,
        );
        put_u64_le(&mut buf, node_offset + ADDRINFO_AI_ADDR, addr_ptr);
        put_u64_le(&mut buf, node_offset + ADDRINFO_AI_CANONNAME, canon_ptr);
        put_u64_le(&mut buf, node_offset + ADDRINFO_AI_NEXT, next_ptr);

        let sockaddr = sockaddr_bytes(&entry.ai_addr);
        buf[addr_offset..addr_offset + addr_len].copy_from_slice(&sockaddr);
        if let (Some(name), Some(off)) = (&entry.ai_canonname, canonname_offset) {
            buf[off..off + name.len()].copy_from_slice(name.as_bytes());
            buf[off + name.len()] = 0;
        }

        layouts.push(AddrinfoLayout {
            base,
            node_offset,
            addr_offset,
            addr_len,
            canonname_offset,
            next_offset,
        });
    }
    (buf, layouts)
}

fn put_i32_le(buf: &mut [u8], off: usize, value: i32) {
    buf[off..off + 4].copy_from_slice(&value.to_le_bytes());
}

fn put_u32_le(buf: &mut [u8], off: usize, value: u32) {
    buf[off..off + 4].copy_from_slice(&value.to_le_bytes());
}

fn put_u64_le(buf: &mut [u8], off: usize, value: u64) {
    buf[off..off + 8].copy_from_slice(&value.to_le_bytes());
}

/// Read a little-endian `i32` field (exported for HLE header parsing).
pub fn get_i32_le(buf: &[u8], off: usize) -> i32 {
    i32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
}

/// Read a little-endian `u32` field (exported for HLE header parsing).
pub fn get_u32_le(buf: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
}

/// Read a little-endian `u64` field (exported for HLE pointer parsing).
pub fn get_u64_le(buf: &[u8], off: usize) -> u64 {
    u64::from_le_bytes([
        buf[off],
        buf[off + 1],
        buf[off + 2],
        buf[off + 3],
        buf[off + 4],
        buf[off + 5],
        buf[off + 6],
        buf[off + 7],
    ])
}

// ---------------------------------------------------------------------------
// High-level getaddrinfo.
// ---------------------------------------------------------------------------

/// Bionic `getaddrinfo`. Returns the ordered result list; the HLE layer
/// serializes it with [`serialize_addrinfo_list`] and writes it at a guest
/// allocation. `freeaddrinfo` needs no host-side bookkeeping.
pub fn getaddrinfo(
    resolver: &mut DnsResolver,
    node: Option<&str>,
    service: Option<&str>,
    hints: &AddrInfoHints,
) -> Result<Vec<AddrInfo>, EaiError> {
    getaddrinfo_at(resolver, node, service, hints, Instant::now())
}

/// [`getaddrinfo`] with an explicit clock for cache expiry checks.
pub fn getaddrinfo_at(
    resolver: &mut DnsResolver,
    node: Option<&str>,
    service: Option<&str>,
    hints: &AddrInfoHints,
    now: Instant,
) -> Result<Vec<AddrInfo>, EaiError> {
    if hints.flags & !AI_KNOWN_FLAGS != 0 {
        return Err(EaiError::BadFlags);
    }
    let family = hints.family;
    if family != AF_UNSPEC && family != AF_INET && family != AF_INET6 {
        return Err(EaiError::Family);
    }
    let pairs: Vec<(i32, i32)> = match (hints.socktype, hints.protocol) {
        (0, 0) => vec![
            (SOCK_STREAM, IPPROTO_TCP),
            (SOCK_DGRAM, IPPROTO_UDP),
        ],
        (0, IPPROTO_TCP) => vec![(SOCK_STREAM, IPPROTO_TCP)],
        (0, IPPROTO_UDP) => vec![(SOCK_DGRAM, IPPROTO_UDP)],
        (SOCK_STREAM, 0) | (SOCK_STREAM, IPPROTO_TCP) => vec![(SOCK_STREAM, IPPROTO_TCP)],
        (SOCK_DGRAM, 0) | (SOCK_DGRAM, IPPROTO_UDP) => vec![(SOCK_DGRAM, IPPROTO_UDP)],
        _ => return Err(EaiError::SockType),
    };

    let numeric_service = hints.flags & AI_NUMERICSERV != 0;
    let service_text = service.unwrap_or("").trim();
    let mut typed_ports: Vec<(i32, i32, u16)> = Vec::new();
    for (socktype, protocol) in pairs {
        if let Ok(port) = parse_service(service_text, protocol, numeric_service) {
            typed_ports.push((socktype, protocol, port));
        }
    }
    if typed_ports.is_empty() {
        return Err(EaiError::Service);
    }

    let mut ips: Vec<IpAddr> = Vec::new();
    let mut canonical_name: Option<String> = None;
    match node {
        None => {
            let passive = hints.flags & AI_PASSIVE != 0;
            let v4 = if passive {
                Ipv4Addr::UNSPECIFIED
            } else {
                Ipv4Addr::LOCALHOST
            };
            let v6 = if passive {
                Ipv6Addr::UNSPECIFIED
            } else {
                Ipv6Addr::LOCALHOST
            };
            match resolver.order {
                AddressOrder::Ipv6First => {
                    ips.push(IpAddr::V6(v6));
                    ips.push(IpAddr::V4(v4));
                }
                AddressOrder::Ipv4First => {
                    ips.push(IpAddr::V4(v4));
                    ips.push(IpAddr::V6(v6));
                }
            }
        }
        Some(raw) => {
            let raw = raw.trim();
            if raw.is_empty() {
                return Err(EaiError::Noname(String::from("(empty)")));
            }
            match raw.parse::<IpAddr>() {
                Ok(ip) => ips.push(ip),
                Err(_) => {
                    if hints.flags & AI_NUMERICHOST != 0 {
                        return Err(EaiError::Noname(raw.to_string()));
                    }
                    let resolved = resolver.resolve_host_at(raw, now)?;
                    ips = resolved.addresses;
                    canonical_name = resolved.canonical;
                }
            }
            if hints.flags & AI_CANONNAME != 0 {
                let canon = canonical_name.clone().unwrap_or_else(|| {
                    let normalized = normalize_host(raw);
                    if normalized.is_empty() {
                        raw.to_string()
                    } else {
                        normalized
                    }
                });
                canonical_name = Some(canon);
            }
        }
    }

    let (v4_configured, v6_configured) = if hints.flags & AI_ADDRCONFIG != 0 {
        local_address_families()
    } else {
        (true, true)
    };
    let mut selected: Vec<IpAddr> = Vec::new();
    match family {
        AF_UNSPEC => {
            for ip in ips {
                match ip {
                    IpAddr::V4(_) if v4_configured => selected.push(ip),
                    IpAddr::V6(_) if v6_configured => selected.push(ip),
                    _ => {}
                }
            }
        }
        AF_INET => {
            if v4_configured {
                for ip in &ips {
                    if ip.is_ipv4() {
                        selected.push(*ip);
                    }
                }
            }
        }
        AF_INET6 => {
            if v6_configured {
                for ip in &ips {
                    if ip.is_ipv6() {
                        selected.push(*ip);
                    }
                }
            }
            if selected.is_empty() && hints.flags & AI_V4MAPPED != 0 && v4_configured {
                for ip in &ips {
                    if let IpAddr::V4(v4) = ip {
                        selected.push(IpAddr::V6(v4.to_ipv6_mapped()));
                    }
                }
            }
        }
        _ => return Err(EaiError::Family),
    }
    if selected.is_empty() {
        return Err(EaiError::Noname(node.unwrap_or("(null)").to_string()));
    }
    let mut deduped: Vec<IpAddr> = Vec::new();
    for ip in selected {
        if !deduped.contains(&ip) {
            deduped.push(ip);
        }
    }

    let canon_for_first = if hints.flags & AI_CANONNAME != 0 {
        canonical_name
    } else {
        None
    };
    let mut out = Vec::with_capacity(deduped.len() * typed_ports.len());
    for ip in &deduped {
        for (socktype, protocol, port) in &typed_ports {
            out.push(AddrInfo {
                ai_flags: hints.flags,
                ai_family: if ip.is_ipv4() { AF_INET } else { AF_INET6 },
                ai_socktype: *socktype,
                ai_protocol: *protocol,
                ai_addr: SocketAddr::new(*ip, *port),
                ai_canonname: if out.is_empty() {
                    canon_for_first.clone()
                } else {
                    None
                },
            });
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Socket connect helpers with errno mapping.
// ---------------------------------------------------------------------------

/// Socket failure carrying the Linux/Bionic `errno` the guest should see.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SocketError {
    pub errno: i32,
    pub message: String,
}

impl SocketError {
    pub fn new(errno: i32, message: impl Into<String>) -> Self {
        Self {
            errno,
            message: message.into(),
        }
    }
}

impl fmt::Display for SocketError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} (errno {})", self.message, self.errno)
    }
}

impl std::error::Error for SocketError {}

fn map_winsock_code(code: i32) -> i32 {
    match code {
        10004 => EINTR,
        10013 => EACCES,
        10014 => EINVAL,
        10022 => EINVAL,
        10024 => EMFILE,
        10035 => EAGAIN,
        10047 => EAFNOSUPPORT,
        10048 => EADDRINUSE,
        10049 => EADDRNOTAVAIL,
        10050 => ENETDOWN,
        10051 => ENETUNREACH,
        10052 => ENETRESET,
        10053 => ECONNABORTED,
        10054 => ECONNRESET,
        10055 => ENOBUFS,
        10057 => ENOTCONN,
        10060 => ETIMEDOUT,
        10061 => ECONNREFUSED,
        10064 => EHOSTDOWN,
        10065 => EHOSTUNREACH,
        _ => EIO,
    }
}

/// Translate an `io::Error` into a Linux/Bionic `errno` value.
pub fn errno_from_io_error(err: &io::Error) -> i32 {
    let mapped = match err.kind() {
        io::ErrorKind::NotFound => ENOENT,
        io::ErrorKind::PermissionDenied => EACCES,
        io::ErrorKind::ConnectionRefused => ECONNREFUSED,
        io::ErrorKind::ConnectionReset => ECONNRESET,
        io::ErrorKind::ConnectionAborted => ECONNABORTED,
        io::ErrorKind::NotConnected => ENOTCONN,
        io::ErrorKind::AddrInUse => EADDRINUSE,
        io::ErrorKind::AddrNotAvailable => EADDRNOTAVAIL,
        io::ErrorKind::BrokenPipe => EPIPE,
        io::ErrorKind::AlreadyExists => EEXIST,
        io::ErrorKind::WouldBlock => EAGAIN,
        io::ErrorKind::InvalidInput => EINVAL,
        io::ErrorKind::InvalidData => EINVAL,
        io::ErrorKind::TimedOut => ETIMEDOUT,
        io::ErrorKind::Interrupted => EINTR,
        io::ErrorKind::Unsupported => EOPNOTSUPP,
        io::ErrorKind::OutOfMemory => ENOMEM,
        io::ErrorKind::WriteZero => EIO,
        _ => EIO,
    };
    if mapped != EIO {
        return mapped;
    }
    match err.raw_os_error() {
        Some(code) if (1..=133).contains(&code) => code,
        Some(code) if (10000..=10110).contains(&code) => map_winsock_code(code),
        _ => EIO,
    }
}

/// Connect a TCP stream to `addr`, waiting at most `timeout`.
pub fn connect_tcp_timeout(addr: SocketAddr, timeout: Duration) -> Result<TcpStream, SocketError> {
    TcpStream::connect_timeout(&addr, timeout).map_err(|err| SocketError {
        errno: errno_from_io_error(&err),
        message: err.to_string(),
    })
}

/// Try each address in order until one connects.
pub fn connect_any_timeout(
    addrs: &[SocketAddr],
    per_addr_timeout: Duration,
) -> Result<TcpStream, SocketError> {
    let mut last = SocketError::new(ETIMEDOUT, "no addresses to connect to");
    for addr in addrs {
        match connect_tcp_timeout(*addr, per_addr_timeout) {
            Ok(stream) => return Ok(stream),
            Err(err) => last = err,
        }
    }
    Err(last)
}
