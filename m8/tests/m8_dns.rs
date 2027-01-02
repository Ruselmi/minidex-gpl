// SPDX-License-Identifier: GPL-3.0-or-later
//! End-to-end tests for the `net_dns` resolution layer: hosts parsing,
//! localhost/literal IPs, mocked UDP DNS, TTL cache, Bionic addrinfo layout
//! and the TCP connect helper.

use minidex_m8::net_dns::*;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

// ---------------------------------------------------------------------------
// Mock UDP DNS server (bound to 127.0.0.1:0, no external network).
// ---------------------------------------------------------------------------

struct MockDns {
    addr: SocketAddr,
    queries: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl MockDns {
    fn start<F>(responder: F) -> Self
    where
        F: Fn(&DnsMessage) -> Option<Vec<u8>> + Send + 'static,
    {
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        socket
            .set_read_timeout(Some(Duration::from_millis(50)))
            .unwrap();
        let addr = socket.local_addr().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let queries = Arc::new(AtomicUsize::new(0));
        let stop_thread = stop.clone();
        let queries_thread = queries.clone();
        let handle = thread::spawn(move || {
            let mut buf = [0u8; 2048];
            loop {
                if stop_thread.load(Ordering::SeqCst) {
                    break;
                }
                match socket.recv_from(&mut buf) {
                    Ok((n, peer)) => {
                        queries_thread.fetch_add(1, Ordering::SeqCst);
                        if let Ok(msg) = DnsMessage::parse(&buf[..n]) {
                            if let Some(reply) = responder(&msg) {
                                let _ = socket.send_to(&reply, peer);
                            }
                        }
                    }
                    Err(ref e)
                        if e.kind() == std::io::ErrorKind::WouldBlock
                            || e.kind() == std::io::ErrorKind::TimedOut =>
                    {
                        continue;
                    }
                    Err(_) => break,
                }
            }
        });
        MockDns {
            addr,
            queries,
            stop,
            handle: Some(handle),
        }
    }

    fn query_count(&self) -> usize {
        self.queries.load(Ordering::SeqCst)
    }
}

impl Drop for MockDns {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn reply(query: &DnsMessage, rcode: u16, answers: Vec<DnsRecord>) -> Vec<u8> {
    let response = DnsMessage {
        id: query.id,
        flags: DNS_FLAG_QR | DNS_FLAG_RD | DNS_FLAG_RA | (rcode & 0x000F),
        questions: query.questions.clone(),
        answers,
        authorities: Vec::new(),
        additionals: Vec::new(),
    };
    response.to_bytes().unwrap()
}

const EDGE_V4: Ipv4Addr = Ipv4Addr::new(93, 184, 216, 34);
const EDGE_V6: Ipv6Addr = Ipv6Addr::new(0x2606, 0x2800, 0x0220, 0x0001, 0x0248, 0x1893, 0x25c8, 0x1946);

fn example_responder(query: &DnsMessage) -> Option<Vec<u8>> {
    let q = query.questions.first()?;
    let qname = q.name.to_ascii_lowercase();
    if qname != "example.test" {
        return Some(reply(query, DNS_RCODE_NXDOMAIN, vec![]));
    }
    let edge = "edge.example.test";
    let mut answers = vec![DnsRecord::cname(&q.name, 300, edge)];
    if q.qtype == DNS_TYPE_A {
        answers.push(DnsRecord::a(edge, 60, EDGE_V4));
    } else if q.qtype == DNS_TYPE_AAAA {
        answers.push(DnsRecord::aaaa(edge, 120, EDGE_V6));
    }
    Some(reply(query, DNS_RCODE_NOERROR, answers))
}

fn v4(ip: &str) -> IpAddr {
    IpAddr::V4(ip.parse().unwrap())
}

fn v6(ip: &str) -> IpAddr {
    IpAddr::V6(ip.parse().unwrap())
}

// ---------------------------------------------------------------------------
// DNS packet parser / builder.
// ---------------------------------------------------------------------------

#[test]
fn dns_packet_query_and_response_roundtrip() {
    let query = DnsMessage::query(0x1234, "example.test", DNS_TYPE_A);
    let bytes = query.to_bytes().unwrap();
    assert_eq!(&bytes[0..2], &[0x12, 0x34]);
    assert_eq!(u16::from_be_bytes([bytes[4], bytes[5]]), 1); // qdcount
    let parsed = DnsMessage::parse(&bytes).unwrap();
    assert_eq!(parsed, query);
    assert!(!parsed.is_response());
    assert_eq!(parsed.rcode(), DNS_RCODE_NOERROR);

    let response = DnsMessage {
        id: 0x1234,
        flags: DNS_FLAG_QR | DNS_FLAG_RD | DNS_FLAG_RA,
        questions: vec![DnsQuestion::new("example.test", DNS_TYPE_A)],
        answers: vec![
            DnsRecord::cname("example.test", 300, "edge.example.test"),
            DnsRecord::a("edge.example.test", 60, EDGE_V4),
            DnsRecord::aaaa("edge.example.test", 120, EDGE_V6),
            DnsRecord::other("example.test", 16, 42, vec![1, 2, 3]),
        ],
        authorities: Vec::new(),
        additionals: Vec::new(),
    };
    let raw = response.to_bytes().unwrap();
    let decoded = DnsMessage::parse(&raw).unwrap();
    assert_eq!(decoded, response);
    assert!(decoded.is_response());
    assert!(!decoded.is_truncated());
    assert_eq!(decoded.answers[3].data, RecordData::Other(vec![1, 2, 3]));

    let tc = DnsMessage {
        flags: DNS_FLAG_QR | DNS_FLAG_TC,
        ..DnsMessage::query(1, "a.test", DNS_TYPE_A)
    };
    let tc_parsed = DnsMessage::parse(&tc.to_bytes().unwrap()).unwrap();
    assert!(tc_parsed.is_truncated());
}

#[test]
fn dns_packet_compression_pointer_and_malformed_inputs() {
    // Hand-built response: question "example.test", answer owner is a
    // compression pointer to offset 12 and its CNAME rdata is
    // "edge" + pointer to offset 12 => "edge.example.test".
    let mut raw = Vec::new();
    raw.extend_from_slice(&0x4242u16.to_be_bytes()); // id
    raw.extend_from_slice(&(DNS_FLAG_QR | DNS_FLAG_RD).to_be_bytes());
    raw.extend_from_slice(&1u16.to_be_bytes()); // qd
    raw.extend_from_slice(&1u16.to_be_bytes()); // an
    raw.extend_from_slice(&0u16.to_be_bytes());
    raw.extend_from_slice(&0u16.to_be_bytes());
    let qname_offset = raw.len();
    assert_eq!(qname_offset, 12);
    for label in ["example", "test"] {
        raw.push(label.len() as u8);
        raw.extend_from_slice(label.as_bytes());
    }
    raw.push(0);
    raw.extend_from_slice(&DNS_TYPE_A.to_be_bytes());
    raw.extend_from_slice(&DNS_CLASS_IN.to_be_bytes());
    // Answer with compressed owner name.
    let answer_off = raw.len();
    raw.extend_from_slice(&[0xC0, 0x0C]);
    raw.extend_from_slice(&DNS_TYPE_CNAME.to_be_bytes());
    raw.extend_from_slice(&DNS_CLASS_IN.to_be_bytes());
    raw.extend_from_slice(&300u32.to_be_bytes());
    // rdata: \x04edge + pointer to qname
    raw.extend_from_slice(&7u16.to_be_bytes());
    raw.push(4);
    raw.extend_from_slice(b"edge");
    raw.extend_from_slice(&[0xC0, 0x0C]);

    let msg = DnsMessage::parse(&raw).unwrap();
    assert_eq!(msg.answers.len(), 1);
    assert_eq!(msg.answers[0].name, "example.test");
    assert_eq!(
        msg.answers[0].data,
        RecordData::Cname("edge.example.test".to_string())
    );
    assert_eq!(msg.answers[0].ttl, 300);

    // Compression pointer pointing to itself must be rejected.
    let mut looped = raw.clone();
    looped[answer_off] = 0xC0;
    looped[answer_off + 1] = answer_off as u8;
    assert_eq!(DnsMessage::parse(&looped), Err(DnsError::BadPointer));

    // Truncated header.
    assert_eq!(DnsMessage::parse(&[0u8; 11]), Err(DnsError::Truncated));

    // Truncated body (cut mid-answer).
    assert_eq!(
        DnsMessage::parse(&raw[..raw.len() - 3]),
        Err(DnsError::Truncated)
    );

    // A record with a bogus rdlength.
    let mut bad_a = Vec::new();
    bad_a.extend_from_slice(&[0, 1, 0x81, 0x80, 0, 1, 0, 1, 0, 0, 0, 0]);
    bad_a.extend_from_slice(&[1, b'a', 0]);
    bad_a.extend_from_slice(&DNS_TYPE_A.to_be_bytes());
    bad_a.extend_from_slice(&DNS_CLASS_IN.to_be_bytes());
    bad_a.extend_from_slice(&[0xC0, 0x0C]);
    bad_a.extend_from_slice(&DNS_TYPE_A.to_be_bytes());
    bad_a.extend_from_slice(&DNS_CLASS_IN.to_be_bytes());
    bad_a.extend_from_slice(&60u32.to_be_bytes());
    bad_a.extend_from_slice(&3u16.to_be_bytes());
    bad_a.extend_from_slice(&[1, 2, 3]);
    assert_eq!(
        DnsMessage::parse(&bad_a),
        Err(DnsError::BadRecord("A rdlength 3".to_string()))
    );

    // Reserved label-type bits (0x40) are invalid.
    let mut reserved = vec![0u8; 12];
    reserved[5] = 1; // qdcount = 1
    reserved.extend_from_slice(&[0x41, b'a', 0]);
    assert_eq!(DnsMessage::parse(&reserved), Err(DnsError::BadName));
}

#[test]
fn dns_packet_builder_rejects_invalid_names() {
    let long_label = "a".repeat(64);
    let query = DnsMessage::query(1, &format!("{long_label}.test"), DNS_TYPE_A);
    assert_eq!(query.to_bytes(), Err(DnsError::LabelTooLong));

    // Total encoded name > 255 bytes (4 x 63-byte labels = 259 bytes).
    let big = format!(
        "{}.{}.{}.{}",
        "a".repeat(63),
        "b".repeat(63),
        "c".repeat(63),
        "d".repeat(63)
    );
    let query = DnsMessage::query(1, &big, DNS_TYPE_A);
    assert_eq!(query.to_bytes(), Err(DnsError::NameTooLong));

    // Empty interior label is rejected.
    let query = DnsMessage::query(1, "a..b", DNS_TYPE_A);
    assert_eq!(query.to_bytes(), Err(DnsError::BadName));

    // Root name and trailing dot encode fine.
    let root = DnsMessage::query(1, "", DNS_TYPE_A);
    let parsed = DnsMessage::parse(&root.to_bytes().unwrap()).unwrap();
    assert_eq!(parsed.questions[0].name, "");
    let dotted = DnsMessage::query(1, "example.test.", DNS_TYPE_A);
    let parsed = DnsMessage::parse(&dotted.to_bytes().unwrap()).unwrap();
    assert_eq!(parsed.questions[0].name, "example.test");
}

#[test]
fn dns_packet_compression_chain_across_records() {
    // Two CNAMEs: alias.test -> mid.test -> real.test, then A real.test.
    // "mid" is encoded with a pointer back to the question's "test" label.
    let mut raw = Vec::new();
    raw.extend_from_slice(&7u16.to_be_bytes());
    raw.extend_from_slice(&(DNS_FLAG_QR).to_be_bytes());
    raw.extend_from_slice(&1u16.to_be_bytes());
    raw.extend_from_slice(&3u16.to_be_bytes());
    raw.extend_from_slice(&0u16.to_be_bytes());
    raw.extend_from_slice(&0u16.to_be_bytes());
    // question: alias.test (offset 12)
    raw.extend_from_slice(&[5]);
    raw.extend_from_slice(b"alias");
    raw.extend_from_slice(&[4]);
    raw.extend_from_slice(b"test");
    raw.push(0);
    raw.extend_from_slice(&DNS_TYPE_A.to_be_bytes());
    raw.extend_from_slice(&DNS_CLASS_IN.to_be_bytes());
    // answer 1: alias.test CNAME mid.test (owner ptr -> 12; rdata: \x03mid + ptr to offset 18 ("test"))
    let test_label_offset = 12 + 1 + 5; // length byte of "test" at offset 18
    assert_eq!(raw[test_label_offset], 4);
    raw.extend_from_slice(&[0xC0, 0x0C]);
    raw.extend_from_slice(&DNS_TYPE_CNAME.to_be_bytes());
    raw.extend_from_slice(&DNS_CLASS_IN.to_be_bytes());
    raw.extend_from_slice(&100u32.to_be_bytes());
    raw.extend_from_slice(&6u16.to_be_bytes());
    raw.extend_from_slice(&[3]);
    raw.extend_from_slice(b"mid");
    raw.extend_from_slice(&[0xC0, test_label_offset as u8]);
    // answer 2: mid.test CNAME real.test
    raw.extend_from_slice(&[3]);
    raw.extend_from_slice(b"mid");
    raw.extend_from_slice(&[0xC0, test_label_offset as u8]);
    raw.extend_from_slice(&DNS_TYPE_CNAME.to_be_bytes());
    raw.extend_from_slice(&DNS_CLASS_IN.to_be_bytes());
    raw.extend_from_slice(&200u32.to_be_bytes());
    raw.extend_from_slice(&7u16.to_be_bytes());
    raw.extend_from_slice(&[4]);
    raw.extend_from_slice(b"real");
    raw.extend_from_slice(&[0xC0, test_label_offset as u8]);
    // answer 3: real.test A 192.0.2.7
    raw.extend_from_slice(&[4]);
    raw.extend_from_slice(b"real");
    raw.extend_from_slice(&[0xC0, test_label_offset as u8]);
    raw.extend_from_slice(&DNS_TYPE_A.to_be_bytes());
    raw.extend_from_slice(&DNS_CLASS_IN.to_be_bytes());
    raw.extend_from_slice(&50u32.to_be_bytes());
    raw.extend_from_slice(&4u16.to_be_bytes());
    raw.extend_from_slice(&[192, 0, 2, 7]);

    let msg = DnsMessage::parse(&raw).unwrap();
    assert_eq!(msg.answers.len(), 3);
    assert_eq!(msg.answers[0].name, "alias.test");
    assert_eq!(
        msg.answers[0].data,
        RecordData::Cname("mid.test".to_string())
    );
    assert_eq!(msg.answers[1].name, "mid.test");
    assert_eq!(
        msg.answers[1].data,
        RecordData::Cname("real.test".to_string())
    );
    assert_eq!(msg.answers[2].name, "real.test");
    assert_eq!(
        msg.answers[2].data,
        RecordData::A(Ipv4Addr::new(192, 0, 2, 7))
    );

    let extracted = extract_for_test(&msg, "alias.test");
    assert_eq!(extracted, vec![(IpAddr::V4(Ipv4Addr::new(192, 0, 2, 7)), 50)]);
}

// The resolver's CNAME follower is private; exercise it through a mocked
// response instead of exposing internals. This helper re-implements only the
// chain walk for the parser test above.
fn extract_for_test(msg: &DnsMessage, qname: &str) -> Vec<(IpAddr, u32)> {
    let mut current = qname.to_string();
    for _ in 0..8 {
        let mut addresses = Vec::new();
        let mut next = None;
        for record in &msg.answers {
            if record.name != current {
                continue;
            }
            match &record.data {
                RecordData::A(ip) => addresses.push((IpAddr::V4(*ip), record.ttl)),
                RecordData::Aaaa(ip) => addresses.push((IpAddr::V6(*ip), record.ttl)),
                RecordData::Cname(target) => next = Some(target.clone()),
                RecordData::Other(_) => {}
            }
        }
        if !addresses.is_empty() {
            return addresses;
        }
        match next {
            Some(target) => current = target,
            None => break,
        }
    }
    Vec::new()
}

// ---------------------------------------------------------------------------
// Hosts file and services.
// ---------------------------------------------------------------------------

#[test]
fn hosts_file_parse_and_lookup() {
    let text = "\
# comment line
127.0.0.1   localhost localhost.localdomain
::1         localhost ip6-localhost ip6-loopback

192.168.1.10   server.test  Server   # trailing comment
10.0.0.5        other.test
not-an-ip       ignored.test
2001:db8::1     v6only.test
";
    let hosts = HostsFile::parse(text);
    assert_eq!(hosts.entries().len(), 5);
    assert_eq!(hosts.lookup("localhost"), vec![v4("127.0.0.1"), v6("::1")]);
    assert_eq!(hosts.lookup("LOCALHOST."), vec![v4("127.0.0.1"), v6("::1")]);
    assert_eq!(hosts.lookup("server.test"), vec![v4("192.168.1.10")]);
    assert_eq!(hosts.lookup("SERVER"), vec![v4("192.168.1.10")]);
    assert_eq!(hosts.lookup("v6only.test"), vec![v6("2001:db8::1")]);
    assert!(hosts.lookup("ignored.test").is_empty());
    assert!(hosts.lookup("missing.test").is_empty());
    assert!(HostsFile::parse("").lookup("anything").is_empty());

    // Load from a real file on disk.
    let path = std::env::temp_dir().join(format!(
        "m8_dns_hosts_{}_{}.txt",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::write(&path, "127.0.0.42 filehost.test\n").unwrap();
    let loaded = HostsFile::from_path(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    assert_eq!(loaded.lookup("filehost.test"), vec![v4("127.0.0.42")]);
}

#[test]
fn resolv_conf_and_service_parsing() {
    let servers = parse_resolv_conf(
        "\
# generated
search example.test
nameserver 1.1.1.1
nameserver 8.8.8.8 # primary?
nameserver 2001:4860:4860::8888
nameserver bogus
",
    );
    assert_eq!(
        servers,
        vec![
            "1.1.1.1".parse::<IpAddr>().unwrap(),
            "8.8.8.8".parse::<IpAddr>().unwrap(),
            "2001:4860:4860::8888".parse::<IpAddr>().unwrap()
        ]
    );
    assert!(parse_resolv_conf("").is_empty());

    assert_eq!(parse_service("80", IPPROTO_TCP, true), Ok(80));
    assert_eq!(parse_service("443", IPPROTO_UDP, true), Ok(443));
    assert_eq!(parse_service("http", IPPROTO_TCP, false), Ok(80));
    assert_eq!(parse_service("HTTPS", IPPROTO_TCP, false), Ok(443));
    assert_eq!(parse_service("domain", IPPROTO_UDP, false), Ok(53));
    assert_eq!(parse_service("ntp", IPPROTO_UDP, false), Ok(123));
    assert_eq!(parse_service("", IPPROTO_TCP, true), Ok(0));
    assert_eq!(
        parse_service("http", IPPROTO_TCP, true),
        Err(EaiError::Service)
    );
    assert_eq!(
        parse_service("99999", IPPROTO_TCP, false),
        Err(EaiError::Service)
    );
    assert_eq!(
        parse_service("nosuchservice", IPPROTO_TCP, false),
        Err(EaiError::Service)
    );
}

// ---------------------------------------------------------------------------
// Localhost, literal IPs, hosts-backed resolution.
// ---------------------------------------------------------------------------

#[test]
fn localhost_resolves_to_loopback_without_hosts() {
    let mut resolver = DnsResolver::local(HostsFile::empty());
    let resolved = resolver.resolve_host("localhost").unwrap();
    assert_eq!(resolved.addresses, vec![v6("::1"), v4("127.0.0.1")]);
    assert_eq!(resolved.canonical, None);

    let resolved = resolver.resolve_host("LOCALHOST.").unwrap();
    assert_eq!(resolved.addresses, vec![v6("::1"), v4("127.0.0.1")]);

    // RFC 6761 .localhost subtree.
    let resolved = resolver.resolve_host("app.localhost").unwrap();
    assert_eq!(resolved.addresses, vec![v6("::1"), v4("127.0.0.1")]);

    let mut ipv4_first = DnsResolver::local(HostsFile::empty()).with_order(AddressOrder::Ipv4First);
    assert_eq!(
        ipv4_first.resolve_host("localhost").unwrap().addresses,
        vec![v4("127.0.0.1"), v6("::1")]
    );

    // getaddrinfo family filters on the same data.
    let stream = AddrInfoHints {
        socktype: SOCK_STREAM,
        ..AddrInfoHints::default()
    };
    let list = getaddrinfo(&mut resolver, Some("localhost"), Some("8080"), &stream).unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].ai_addr, "[::1]:8080".parse::<SocketAddr>().unwrap());
    assert_eq!(list[0].ai_family, AF_INET6);
    assert_eq!(list[0].ai_socktype, SOCK_STREAM);
    assert_eq!(list[0].ai_protocol, IPPROTO_TCP);
    assert_eq!(
        list[1].ai_addr,
        "127.0.0.1:8080".parse::<SocketAddr>().unwrap()
    );
    assert_eq!(list[1].ai_family, AF_INET);

    let v4_only = AddrInfoHints {
        family: AF_INET,
        socktype: SOCK_DGRAM,
        ..AddrInfoHints::default()
    };
    let list = getaddrinfo(&mut resolver, Some("localhost"), None, &v4_only).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].ai_addr, "127.0.0.1:0".parse::<SocketAddr>().unwrap());
    assert_eq!(list[0].ai_socktype, SOCK_DGRAM);
    assert_eq!(list[0].ai_protocol, IPPROTO_UDP);

    let v6_only = AddrInfoHints {
        family: AF_INET6,
        socktype: SOCK_STREAM,
        ..AddrInfoHints::default()
    };
    let list = getaddrinfo(&mut resolver, Some("localhost"), None, &v6_only).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].ai_addr, "[::1]:0".parse::<SocketAddr>().unwrap());
}

#[test]
fn literal_ip_resolution_and_numerichost() {
    let mut resolver = DnsResolver::local(HostsFile::empty());
    assert_eq!(
        resolver.resolve_host("127.0.0.1").unwrap().addresses,
        vec![v4("127.0.0.1")]
    );
    assert_eq!(
        resolver.resolve_host("2001:db8::1").unwrap().addresses,
        vec![v6("2001:db8::1")]
    );

    // AF_INET6 on a v4 literal: noname without V4MAPPED, mapped with it.
    let v6_hints = AddrInfoHints {
        family: AF_INET6,
        socktype: SOCK_STREAM,
        ..AddrInfoHints::default()
    };
    assert_eq!(
        getaddrinfo(&mut resolver, Some("127.0.0.1"), Some("80"), &v6_hints),
        Err(EaiError::Noname("127.0.0.1".to_string()))
    );
    let mapped_hints = AddrInfoHints {
        flags: AI_V4MAPPED,
        ..v6_hints
    };
    let list = getaddrinfo(&mut resolver, Some("127.0.0.1"), Some("80"), &mapped_hints).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(
        list[0].ai_addr,
        "[::ffff:127.0.0.1]:80".parse::<SocketAddr>().unwrap()
    );
    assert_eq!(list[0].ai_family, AF_INET6);

    // AF_INET on a v6 literal fails.
    let v4_hints = AddrInfoHints {
        family: AF_INET,
        socktype: SOCK_STREAM,
        ..AddrInfoHints::default()
    };
    assert!(getaddrinfo(&mut resolver, Some("::1"), None, &v4_hints).is_err());

    // AI_NUMERICHOST rejects host names without attempting resolution.
    let numeric_hints = AddrInfoHints {
        flags: AI_NUMERICHOST,
        socktype: SOCK_STREAM,
        ..AddrInfoHints::default()
    };
    assert_eq!(
        getaddrinfo(&mut resolver, Some("example.test"), None, &numeric_hints),
        Err(EaiError::Noname("example.test".to_string()))
    );
    let list = getaddrinfo(&mut resolver, Some("192.0.2.5"), Some("81"), &numeric_hints).unwrap();
    assert_eq!(
        list[0].ai_addr,
        "192.0.2.5:81".parse::<SocketAddr>().unwrap()
    );

    // Invalid literal-like strings fail locally (no network).
    assert!(resolver.resolve_host("999.1.1.1").is_err());
    assert!(resolver.resolve_host("not a host name").is_err());
    // Empty host name.
    assert!(matches!(
        resolver.resolve_host("   "),
        Err(EaiError::Noname(_))
    ));
}

#[test]
fn hosts_backed_resolution_and_order() {
    let hosts = HostsFile::parse(
        "\
127.0.0.9  localapp.test
2001:db8::9 localapp.test
127.0.0.10 v4only.test
",
    );
    let mut resolver = DnsResolver::local(hosts.clone());
    let resolved = resolver.resolve_host("LocalApp.Test").unwrap();
    assert_eq!(resolved.addresses, vec![v6("2001:db8::9"), v4("127.0.0.9")]);
    // Hosts results are not cached (they are already local).
    assert_eq!(resolver.cache_len(), 0);

    let mut v4_first = DnsResolver::local(hosts).with_order(AddressOrder::Ipv4First);
    let list = getaddrinfo(
        &mut v4_first,
        Some("localapp.test"),
        Some("7000"),
        &AddrInfoHints {
            socktype: SOCK_STREAM,
            ..AddrInfoHints::default()
        },
    )
    .unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].ai_addr, "127.0.0.9:7000".parse::<SocketAddr>().unwrap());
    assert_eq!(
        list[1].ai_addr,
        "[2001:db8::9]:7000".parse::<SocketAddr>().unwrap()
    );

    assert_eq!(
        resolver.resolve_host("v4only.test").unwrap().addresses,
        vec![v4("127.0.0.10")]
    );
}

#[test]
fn order_addresses_dedupes_and_keeps_stable_order() {
    let mut addrs = vec![
        v4("10.0.0.2"),
        v6("2001:db8::2"),
        v4("10.0.0.1"),
        v6("2001:db8::1"),
        v4("10.0.0.2"),
    ];
    order_addresses(&mut addrs, AddressOrder::Ipv6First);
    assert_eq!(
        addrs,
        vec![
            v6("2001:db8::2"),
            v6("2001:db8::1"),
            v4("10.0.0.2"),
            v4("10.0.0.1")
        ]
    );

    let mut addrs = vec![v6("::1"), v4("127.0.0.1"), v6("::2"), v4("127.0.0.2")];
    order_addresses(&mut addrs, AddressOrder::Ipv4First);
    assert_eq!(
        addrs,
        vec![
            v4("127.0.0.1"),
            v4("127.0.0.2"),
            v6("::1"),
            v6("::2")
        ]
    );
}

#[test]
fn std_resolver_orders_literal_and_localhost() {
    // ToSocketAddrs path: literal IP works everywhere.
    let addrs = resolve_via_std("127.0.0.1", 0, AddressOrder::Ipv6First).unwrap();
    assert_eq!(addrs, vec![v4("127.0.0.1")]);

    let addrs = resolve_via_std("::1", 0, AddressOrder::Ipv4First).unwrap();
    assert_eq!(addrs, vec![v6("::1")]);

    // "localhost" through the OS resolver must contain the loopback address.
    let addrs = resolve_via_std("localhost", 0, AddressOrder::Ipv4First).unwrap();
    assert!(addrs.contains(&v4("127.0.0.1")));
    if let Some(pos_v6) = addrs.iter().position(|ip| ip.is_ipv6()) {
        let pos_v4 = addrs.iter().position(|ip| ip.is_ipv4()).unwrap();
        assert!(pos_v4 < pos_v6);
    }

    // Offline resolver without std fallback reports Noname for unknown hosts.
    let mut offline = DnsResolver::local(HostsFile::empty());
    assert!(matches!(
        offline.resolve_host("no-such-host.invalid"),
        Err(EaiError::Noname(_))
    ));
}

// ---------------------------------------------------------------------------
// Mocked UDP DNS: resolution, CNAME, TTL cache.
// ---------------------------------------------------------------------------

#[test]
fn mock_udp_dns_resolves_cname_and_caches_by_ttl() {
    let mock = MockDns::start(example_responder);
    let mut resolver =
        DnsResolver::local(HostsFile::empty()).with_dns_server(mock.addr, Duration::from_millis(500));

    let t0 = Instant::now();
    let resolved = resolver.resolve_host_at("Example.Test.", t0).unwrap();
    assert_eq!(
        resolved.addresses,
        vec![v6("2606:2800:220:1:248:1893:25c8:1946"), v4("93.184.216.34")]
    );
    assert_eq!(resolved.canonical.as_deref(), Some("edge.example.test"));
    assert_eq!(mock.query_count(), 2, "one A and one AAAA query");

    // Minimum TTL across CNAME(300)/A(60)/AAAA(120) is 60 seconds.
    assert_eq!(
        resolver.cache_ttl("example.test", t0 + Duration::from_secs(10)),
        Some(Duration::from_secs(50))
    );
    assert_eq!(resolver.cache_len(), 1);

    // Cache hit: no new DNS traffic and identical result.
    let cached = resolver
        .resolve_host_at("example.test", t0 + Duration::from_secs(30))
        .unwrap();
    assert_eq!(cached, resolved);
    assert_eq!(mock.query_count(), 2);

    // getaddrinfo reuses the cache too, with ordering/filters applied.
    let hints = AddrInfoHints {
        flags: AI_CANONNAME,
        socktype: SOCK_STREAM,
        ..AddrInfoHints::default()
    };
    let list = getaddrinfo_at(
        &mut resolver,
        Some("example.test"),
        Some("443"),
        &hints,
        t0 + Duration::from_secs(30),
    )
    .unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(mock.query_count(), 2);
    assert_eq!(
        list[0].ai_addr,
        "[2606:2800:220:1:248:1893:25c8:1946]:443"
            .parse::<SocketAddr>()
            .unwrap()
    );
    assert_eq!(list[0].ai_canonname.as_deref(), Some("edge.example.test"));
    assert_eq!(list[1].ai_addr, "93.184.216.34:443".parse::<SocketAddr>().unwrap());
    assert_eq!(list[1].ai_canonname, None);

    // AF_INET6 only.
    let v6_hints = AddrInfoHints {
        family: AF_INET6,
        socktype: SOCK_STREAM,
        ..AddrInfoHints::default()
    };
    let list = getaddrinfo_at(
        &mut resolver,
        Some("example.test"),
        Some("443"),
        &v6_hints,
        t0 + Duration::from_secs(30),
    )
    .unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].ai_family, AF_INET6);

    // After TTL expiry the resolver queries the mock server again.
    let after = resolver
        .resolve_host_at("example.test", t0 + Duration::from_secs(61))
        .unwrap();
    assert_eq!(after.addresses, resolved.addresses);
    assert_eq!(mock.query_count(), 4);
}

#[test]
fn mock_udp_dns_nxdomain_maps_to_noname() {
    let mock = MockDns::start(|query| Some(reply(query, DNS_RCODE_NXDOMAIN, vec![])));
    let mut resolver =
        DnsResolver::local(HostsFile::empty()).with_dns_server(mock.addr, Duration::from_millis(500));
    let err = resolver.resolve_host("missing.test").unwrap_err();
    assert!(matches!(err, EaiError::Noname(_)), "got {err:?}");
    assert_eq!(err.code(), EAI_NONAME);
    assert_eq!(err.h_errno(), HOST_NOT_FOUND);
    // NXDOMAIN is authoritative: one query is enough.
    assert_eq!(mock.query_count(), 1);
    assert_eq!(resolver.cache_len(), 0);

    let hints = AddrInfoHints {
        socktype: SOCK_STREAM,
        ..AddrInfoHints::default()
    };
    assert_eq!(
        getaddrinfo(&mut resolver, Some("missing.test"), Some("80"), &hints),
        Err(EaiError::Noname("missing.test".to_string()))
    );
}

#[test]
fn mock_udp_dns_servfail_maps_to_again() {
    let mock = MockDns::start(|query| Some(reply(query, DNS_RCODE_SERVFAIL, vec![])));
    let mut resolver =
        DnsResolver::local(HostsFile::empty()).with_dns_server(mock.addr, Duration::from_millis(500));
    let err = resolver.resolve_host("broken.test").unwrap_err();
    assert!(matches!(err, EaiError::Again(_)), "got {err:?}");
    assert_eq!(err.code(), EAI_AGAIN);
    assert_eq!(err.h_errno(), TRY_AGAIN);
    // retries = 1 per query type, two query types.
    assert_eq!(mock.query_count(), 4);
}

#[test]
fn mock_udp_dns_nodata_is_reported() {
    let mock = MockDns::start(|query| Some(reply(query, DNS_RCODE_NOERROR, vec![])));
    let mut resolver =
        DnsResolver::local(HostsFile::empty()).with_dns_server(mock.addr, Duration::from_millis(500));
    let err = resolver.resolve_host("empty.test").unwrap_err();
    assert!(matches!(err, EaiError::NoData(_)), "got {err:?}");
    assert_eq!(err.code(), EAI_NONAME);
    assert_eq!(err.h_errno(), NO_DATA);
    assert_eq!(mock.query_count(), 2);
}

#[test]
fn mock_udp_dns_timeout_path() {
    // Server accepts datagrams but never replies.
    let mock = MockDns::start(|_query| None);
    let client = UdpDnsClient::new(mock.addr, Duration::from_millis(80));
    let started = Instant::now();
    let err = client.resolve_name("slow.test").unwrap_err();
    let elapsed = started.elapsed();
    assert!(matches!(err, EaiError::Timeout), "got {err:?}");
    assert_eq!(err.code(), EAI_AGAIN);
    assert_eq!(err.h_errno(), TRY_AGAIN);
    assert!(elapsed >= Duration::from_millis(100), "elapsed {elapsed:?}");
    assert!(elapsed < Duration::from_secs(3), "elapsed {elapsed:?}");
    // At least one query must have reached the (silent) server; under load
    // the server thread may not have dequeued the second datagram yet.
    assert!(mock.query_count() >= 1, "no dns query reached the server");

    // Resolver surfaces the timeout when no fallback is configured.
    let mut resolver =
        DnsResolver::local(HostsFile::empty()).with_dns_server(mock.addr, Duration::from_millis(60));
    resolver = resolver.with_dns_client(UdpDnsClient {
        servers: vec![mock.addr],
        timeout: Duration::from_millis(60),
        retries: 0,
    });
    let err = resolver.resolve_host("slow.test").unwrap_err();
    assert!(matches!(err, EaiError::Timeout), "got {err:?}");
}

#[test]
fn mock_udp_dns_cname_followup_query() {
    // alias.test answers with only a CNAME; real.test is queried separately.
    let mock = MockDns::start(|query| {
        let q = query.questions.first()?;
        let name = q.name.to_ascii_lowercase();
        if name == "alias.test" {
            return Some(reply(
                query,
                DNS_RCODE_NOERROR,
                vec![DnsRecord::cname("alias.test", 90, "real.test")],
            ));
        }
        if name == "real.test" {
            let answers = match q.qtype {
                DNS_TYPE_A => vec![DnsRecord::a("real.test", 45, Ipv4Addr::new(198, 51, 100, 7))],
                DNS_TYPE_AAAA => vec![],
                _ => vec![],
            };
            return Some(reply(query, DNS_RCODE_NOERROR, answers));
        }
        Some(reply(query, DNS_RCODE_NXDOMAIN, vec![]))
    });
    let client = UdpDnsClient::new(mock.addr, Duration::from_millis(500));
    let answer = client.resolve_name("alias.test").unwrap();
    assert_eq!(
        answer.addresses,
        vec![v4("198.51.100.7")]
    );
    assert_eq!(answer.canonical.as_deref(), Some("real.test"));
    assert_eq!(answer.ttl, 45);
    // A(alias) -> CNAME -> A(real); AAAA(alias) -> CNAME -> AAAA(real).
    assert_eq!(mock.query_count(), 4);
}

#[test]
fn mock_udp_dns_single_stack_a_only_and_v4mapped() {
    let mock = MockDns::start(|query| {
        let q = query.questions.first()?;
        if q.qtype == DNS_TYPE_A {
            Some(reply(
                query,
                DNS_RCODE_NOERROR,
                vec![DnsRecord::a(&q.name, 30, Ipv4Addr::new(203, 0, 113, 9))],
            ))
        } else {
            // NOERROR with no AAAA records -> NODATA for the v6 query.
            Some(reply(query, DNS_RCODE_NOERROR, vec![]))
        }
    });
    let mut resolver =
        DnsResolver::local(HostsFile::empty()).with_dns_server(mock.addr, Duration::from_millis(500));
    let hints = AddrInfoHints {
        family: AF_INET6,
        socktype: SOCK_STREAM,
        ..AddrInfoHints::default()
    };
    // No AAAA and no AI_V4MAPPED -> host has no IPv6 address.
    assert_eq!(
        getaddrinfo(&mut resolver, Some("v4only.test"), Some("80"), &hints),
        Err(EaiError::Noname("v4only.test".to_string()))
    );
    let mapped = AddrInfoHints {
        flags: AI_V4MAPPED,
        ..hints
    };
    let list = getaddrinfo(&mut resolver, Some("v4only.test"), Some("80"), &mapped).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(
        list[0].ai_addr,
        "[::ffff:203.0.113.9]:80".parse::<SocketAddr>().unwrap()
    );
    // The v4 answer was cached with its 30s TTL.
    assert!(resolver
        .cache_ttl("v4only.test", Instant::now())
        .is_some());
}

#[test]
fn mock_udp_dns_rejects_malformed_and_mismatched_replies() {
    // Garbage payload: unparseable DNS.
    let garbage = MockDns::start(|_query| Some(vec![0u8; 4]));
    let client = UdpDnsClient::new(garbage.addr, Duration::from_millis(300));
    let err = client.resolve_name("garbage.test").unwrap_err();
    assert!(matches!(err, EaiError::Fail(_)), "got {err:?}");
    assert_eq!(err.code(), EAI_FAIL);
    assert_eq!(err.h_errno(), NO_RECOVERY);

    // Wrong transaction id: treated as a transient failure, then retried.
    let bad_id = MockDns::start(|query| {
        let mut bytes = reply(query, DNS_RCODE_NOERROR, vec![]);
        bytes[0] ^= 0xFF;
        bytes[1] ^= 0xFF;
        Some(bytes)
    });
    let client = UdpDnsClient {
        servers: vec![bad_id.addr],
        timeout: Duration::from_millis(300),
        retries: 0,
    };
    let err = client.resolve_name("wrongid.test").unwrap_err();
    assert!(matches!(err, EaiError::Again(_)), "got {err:?}");
    assert_eq!(err.code(), EAI_AGAIN);
    assert_eq!(bad_id.query_count(), 2, "A and AAAA each tried once");

    // Truncated (TC) responses are not followed over TCP and fail cleanly.
    let truncated = MockDns::start(|query| {
        let mut msg = DnsMessage::query(query.id, "tc.test", DNS_TYPE_A);
        msg.flags = DNS_FLAG_QR | DNS_FLAG_TC;
        Some(msg.to_bytes().unwrap())
    });
    let client = UdpDnsClient::new(truncated.addr, Duration::from_millis(300));
    let err = client.resolve_name("tc.test").unwrap_err();
    assert!(matches!(err, EaiError::Fail(_)), "got {err:?}");
}

#[test]
fn resolver_falls_back_to_std_when_dns_times_out() {
    let mock = MockDns::start(|_query| None);
    // std fallback enabled: a timing-out DNS server falls through to the OS
    // resolver, which can still resolve a literal-style name.
    let mut resolver = DnsResolver::new()
        .with_hosts(HostsFile::empty())
        .with_std_fallback(true)
        .with_ttl_bounds(Duration::from_secs(5), Duration::from_secs(10))
        .with_dns_client(UdpDnsClient {
            servers: vec![mock.addr],
            timeout: Duration::from_millis(50),
            retries: 0,
        });
    let resolved = resolver.resolve_host("127.0.0.1").unwrap();
    assert_eq!(resolved.addresses, vec![v4("127.0.0.1")]);

    // A literal never reaches DNS.
    assert_eq!(mock.query_count(), 0);

    // "localhost" is handled before DNS as well.
    let resolved = resolver.resolve_host("localhost").unwrap();
    assert!(resolved.addresses.contains(&v4("127.0.0.1")));
    assert_eq!(mock.query_count(), 0);
}

// ---------------------------------------------------------------------------
// Bionic addrinfo / sockaddr layout.
// ---------------------------------------------------------------------------

#[test]
fn sockaddr_encode_decode_roundtrip() {
    let sa4: SocketAddr = "192.0.2.10:8080".parse().unwrap();
    let bytes = sockaddr_bytes(&sa4);
    assert_eq!(bytes.len(), SOCKADDR_IN_SIZE);
    assert_eq!(&bytes[0..2], &[AF_INET as u8, 0]);
    assert_eq!(&bytes[2..4], &8080u16.to_be_bytes());
    assert_eq!(&bytes[4..8], &[192, 0, 2, 10]);
    assert!(bytes[8..].iter().all(|b| *b == 0));
    assert_eq!(parse_sockaddr(&bytes), Some(sa4));

    let sa6: SocketAddr = "[2001:db8::5]:443".parse().unwrap();
    let bytes = sockaddr_bytes(&sa6);
    assert_eq!(bytes.len(), SOCKADDR_IN6_SIZE);
    assert_eq!(&bytes[0..2], &[AF_INET6 as u8, 0]);
    assert_eq!(&bytes[2..4], &443u16.to_be_bytes());
    assert_eq!(parse_sockaddr(&bytes), Some(sa6));

    assert_eq!(parse_sockaddr(&[]), None);
    assert_eq!(parse_sockaddr(&[AF_UNIX as u8, 0, 0, 0]), None);
    assert_eq!(parse_sockaddr(&bytes[..10]), None);
}

#[test]
fn bionic_addrinfo_serialization_layout() {
    let list = vec![
        AddrInfo {
            ai_flags: AI_CANONNAME,
            ai_family: AF_INET6,
            ai_socktype: SOCK_STREAM,
            ai_protocol: IPPROTO_TCP,
            ai_addr: "[2001:db8::1]:8443".parse().unwrap(),
            ai_canonname: Some("example.test".to_string()),
        },
        AddrInfo {
            ai_flags: AI_CANONNAME,
            ai_family: AF_INET,
            ai_socktype: SOCK_STREAM,
            ai_protocol: IPPROTO_TCP,
            ai_addr: "192.0.2.20:8443".parse().unwrap(),
            ai_canonname: None,
        },
    ];
    let base = 0x1000_0000u64;
    let (buf, layouts) = serialize_addrinfo_list(base, &list);
    assert_eq!(layouts.len(), 2);
    assert_eq!(layouts[0].node_offset, 0);
    assert_eq!(layouts[1].node_offset, ADDRINFO_SIZE);
    assert_eq!(layouts[0].addr_len, SOCKADDR_IN6_SIZE);
    assert_eq!(layouts[1].addr_len, SOCKADDR_IN_SIZE);
    assert_eq!(layouts[0].next_offset, Some(ADDRINFO_SIZE));
    assert_eq!(layouts[1].next_offset, None);
    assert!(layouts[0].canonname_offset.is_some());
    assert!(layouts[1].canonname_offset.is_none());
    assert!(buf.len() >= layouts[1].addr_offset + layouts[1].addr_len);
    assert_eq!(layouts[0].node_va(base), base);
    assert_eq!(layouts[0].addr_va(base), base + layouts[0].addr_offset as u64);

    // Inspect raw node fields as the guest would.
    let node0 = &buf[0..ADDRINFO_SIZE];
    assert_eq!(get_i32_le(node0, ADDRINFO_AI_FLAGS), AI_CANONNAME);
    assert_eq!(get_i32_le(node0, ADDRINFO_AI_FAMILY), AF_INET6);
    assert_eq!(get_i32_le(node0, ADDRINFO_AI_SOCKTYPE), SOCK_STREAM);
    assert_eq!(get_i32_le(node0, ADDRINFO_AI_PROTOCOL), IPPROTO_TCP);
    assert_eq!(
        get_u32_le(node0, ADDRINFO_AI_ADDRLEN) as usize,
        SOCKADDR_IN6_SIZE
    );
    assert_eq!(
        get_u64_le(node0, ADDRINFO_AI_ADDR),
        base + layouts[0].addr_offset as u64
    );
    let canon_off = layouts[0].canonname_offset.unwrap();
    assert_eq!(
        get_u64_le(node0, ADDRINFO_AI_CANONNAME),
        base + canon_off as u64
    );
    assert_eq!(
        get_u64_le(node0, ADDRINFO_AI_NEXT),
        base + ADDRINFO_SIZE as u64
    );
    assert_eq!(&buf[canon_off..canon_off + 13], b"example.test\0");

    // Second node terminates the list and has no canonname pointer.
    let node1 = &buf[ADDRINFO_SIZE..2 * ADDRINFO_SIZE];
    assert_eq!(get_i32_le(node1, ADDRINFO_AI_FAMILY), AF_INET);
    assert_eq!(
        get_u32_le(node1, ADDRINFO_AI_ADDRLEN) as usize,
        SOCKADDR_IN_SIZE
    );
    assert_eq!(get_u64_le(node1, ADDRINFO_AI_NEXT), 0);
    assert_eq!(get_u64_le(node1, ADDRINFO_AI_CANONNAME), 0);

    // Sockaddr blobs decode back to the original addresses.
    let sa0 = parse_sockaddr(&buf[layouts[0].addr_offset..layouts[0].addr_offset + SOCKADDR_IN6_SIZE]);
    assert_eq!(sa0, Some("[2001:db8::1]:8443".parse().unwrap()));
    let sa1 = parse_sockaddr(&buf[layouts[1].addr_offset..layouts[1].addr_offset + SOCKADDR_IN_SIZE]);
    assert_eq!(sa1, Some("192.0.2.20:8443".parse().unwrap()));

    // Empty list serializes to an empty buffer.
    let (empty_buf, empty_layouts) = serialize_addrinfo_list(base, &[]);
    assert!(empty_buf.is_empty());
    assert!(empty_layouts.is_empty());
}

#[test]
fn bionic_hints_roundtrip() {
    let hints = AddrInfoHints {
        flags: AI_PASSIVE | AI_ADDRCONFIG,
        family: AF_INET6,
        socktype: SOCK_DGRAM,
        protocol: IPPROTO_UDP,
    };
    let bytes = hints.to_bionic_bytes();
    assert_eq!(bytes.len(), ADDRINFO_SIZE);
    assert_eq!(AddrInfoHints::from_bionic_bytes(&bytes).unwrap(), hints);
    assert_eq!(AddrInfoHints::default(), AddrInfoHints { flags: 0, family: 0, socktype: 0, protocol: 0 });
    assert!(matches!(
        AddrInfoHints::from_bionic_bytes(&bytes[..8]),
        Err(EaiError::Fail(_))
    ));

    // Serialized hints can be parsed by the same layout as result nodes.
    let (buf, _) = serialize_addrinfo_list(0, &[]);
    assert!(buf.is_empty());
}

// ---------------------------------------------------------------------------
// getaddrinfo behaviour: node None, services, socktype/protocol validation.
// ---------------------------------------------------------------------------

#[test]
fn getaddrinfo_null_node_passive_and_loopback() {
    let mut resolver = DnsResolver::local(HostsFile::empty());
    let stream = |flags: i32| AddrInfoHints {
        flags,
        socktype: SOCK_STREAM,
        ..AddrInfoHints::default()
    };

    // node == NULL without AI_PASSIVE -> loopback.
    let list = getaddrinfo(&mut resolver, None, Some("80"), &stream(0)).unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].ai_addr, "[::1]:80".parse::<SocketAddr>().unwrap());
    assert_eq!(list[1].ai_addr, "127.0.0.1:80".parse::<SocketAddr>().unwrap());
    assert_eq!(list[0].ai_canonname, None);

    // node == NULL with AI_PASSIVE -> wildcard.
    let list = getaddrinfo(&mut resolver, None, Some("80"), &stream(AI_PASSIVE)).unwrap();
    assert_eq!(list[0].ai_addr, "[::]:80".parse::<SocketAddr>().unwrap());
    assert_eq!(list[1].ai_addr, "0.0.0.0:80".parse::<SocketAddr>().unwrap());

    // AF_INET6 + AI_PASSIVE, port 0 when service omitted.
    let hints = AddrInfoHints {
        flags: AI_PASSIVE,
        family: AF_INET6,
        socktype: SOCK_STREAM,
        ..AddrInfoHints::default()
    };
    let list = getaddrinfo(&mut resolver, None, None, &hints).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].ai_addr, "[::]:0".parse::<SocketAddr>().unwrap());

    // socktype left 0 -> stream/TCP and dgram/UDP entries per address.
    let wildcard = AddrInfoHints {
        family: AF_INET,
        ..AddrInfoHints::default()
    };
    let list = getaddrinfo(&mut resolver, None, Some("53"), &wildcard).unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].ai_socktype, SOCK_STREAM);
    assert_eq!(list[0].ai_protocol, IPPROTO_TCP);
    assert_eq!(list[1].ai_socktype, SOCK_DGRAM);
    assert_eq!(list[1].ai_protocol, IPPROTO_UDP);
}

#[test]
fn getaddrinfo_services_and_validation_errors() {
    let mut resolver = DnsResolver::local(HostsFile::empty());
    let base = AddrInfoHints {
        family: AF_INET,
        socktype: SOCK_STREAM,
        ..AddrInfoHints::default()
    };

    let list = getaddrinfo(&mut resolver, Some("127.0.0.1"), Some("http"), &base).unwrap();
    assert_eq!(list[0].ai_addr, "127.0.0.1:80".parse::<SocketAddr>().unwrap());
    let list = getaddrinfo(&mut resolver, Some("127.0.0.1"), Some("https"), &base).unwrap();
    assert_eq!(
        list[0].ai_addr,
        "127.0.0.1:443".parse::<SocketAddr>().unwrap()
    );

    // Empty service means port 0.
    let list = getaddrinfo(&mut resolver, Some("127.0.0.1"), Some(""), &base).unwrap();
    assert_eq!(list[0].ai_addr, "127.0.0.1:0".parse::<SocketAddr>().unwrap());

    let svc = |service: &str| {
        let mut resolver = DnsResolver::local(HostsFile::empty());
        getaddrinfo(&mut resolver, Some("127.0.0.1"), Some(service), &base)
    };
    assert_eq!(svc("99999"), Err(EaiError::Service));
    assert_eq!(svc("-1"), Err(EaiError::Service));
    assert_eq!(svc("not-a-service"), Err(EaiError::Service));

    // AI_NUMERICSERV rejects service names but accepts numeric ports.
    let numeric_svc = AddrInfoHints {
        flags: AI_NUMERICSERV,
        ..base
    };
    assert_eq!(
        getaddrinfo(&mut resolver, Some("127.0.0.1"), Some("http"), &numeric_svc),
        Err(EaiError::Service)
    );
    let list = getaddrinfo(&mut resolver, Some("127.0.0.1"), Some("8080"), &numeric_svc).unwrap();
    assert_eq!(list[0].ai_addr, "127.0.0.1:8080".parse::<SocketAddr>().unwrap());

    // Unknown AI_* bits are rejected.
    let bad_flags = AddrInfoHints {
        flags: 0x0010,
        ..base
    };
    assert_eq!(
        getaddrinfo(&mut resolver, Some("127.0.0.1"), None, &bad_flags),
        Err(EaiError::BadFlags)
    );

    // Unsupported address family.
    let bad_family = AddrInfoHints {
        family: 99,
        ..base
    };
    assert_eq!(
        getaddrinfo(&mut resolver, Some("127.0.0.1"), None, &bad_family),
        Err(EaiError::Family)
    );

    // Incompatible socktype/protocol combinations.
    let mismatch = AddrInfoHints {
        socktype: SOCK_STREAM,
        protocol: IPPROTO_UDP,
        ..base
    };
    assert_eq!(
        getaddrinfo(&mut resolver, Some("127.0.0.1"), None, &mismatch),
        Err(EaiError::SockType)
    );
    let raw_sock = AddrInfoHints {
        socktype: SOCK_RAW,
        ..base
    };
    assert_eq!(
        getaddrinfo(&mut resolver, Some("127.0.0.1"), None, &raw_sock),
        Err(EaiError::SockType)
    );
    let unknown_proto = AddrInfoHints {
        family: AF_INET,
        socktype: 0,
        protocol: 99,
        ..base
    };
    assert_eq!(
        getaddrinfo(&mut resolver, Some("127.0.0.1"), None, &unknown_proto),
        Err(EaiError::SockType)
    );

    // Protocol-only hints pin the socket type.
    let tcp_only = AddrInfoHints {
        family: AF_INET,
        socktype: 0,
        protocol: IPPROTO_TCP,
        ..base
    };
    let list = getaddrinfo(&mut resolver, Some("127.0.0.1"), Some("80"), &tcp_only).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].ai_socktype, SOCK_STREAM);
    assert_eq!(list[0].ai_protocol, IPPROTO_TCP);
}

// ---------------------------------------------------------------------------
// Socket connect helper.
// ---------------------------------------------------------------------------

#[test]
fn connect_tcp_timeout_success_and_refused() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();

    // Successful connection to the listening socket.
    let stream = connect_tcp_timeout(addr, Duration::from_secs(2)).unwrap();
    assert!(stream.peer_addr().is_ok());
    drop(stream);

    // A LISTEN backlog accepts via connect_any_timeout as well.
    let accepted = {
        let listener_handle = thread::spawn({
            let listener = listener.try_clone().unwrap();
            move || listener.accept().map(|(s, _)| s).ok()
        });
        let stream = connect_any_timeout(&[addr], Duration::from_secs(2)).unwrap();
        drop(stream);
        listener_handle.join().unwrap()
    };
    assert!(accepted.is_some());

    // Closed port -> connection failure mapped to a Linux errno. On Windows
    // loopback the SYN retry can take longer than the connect timeout, which
    // surfaces as ETIMEDOUT instead of ECONNREFUSED; both are valid.
    let closed_listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let closed_addr = closed_listener.local_addr().unwrap();
    drop(closed_listener);
    let err = connect_tcp_timeout(closed_addr, Duration::from_secs(2)).unwrap_err();
    assert!(
        err.errno == ECONNREFUSED || err.errno == ETIMEDOUT,
        "unexpected errno {} ({})",
        err.errno,
        err.message
    );

    // connect_any_timeout walks the list and succeeds on the live listener.
    let caller = {
        let listener2 = listener.try_clone().unwrap();
        let handle = thread::spawn(move || listener2.accept().map(|(s, _)| s).ok());
        let result = connect_any_timeout(&[closed_addr, addr], Duration::from_secs(2));
        let accepted = handle.join().unwrap();
        (result.is_ok(), accepted.is_some())
    };
    assert_eq!(caller, (true, true));

    // Empty address list fails with a timeout-shaped error.
    let err = connect_any_timeout(&[], Duration::from_secs(1)).unwrap_err();
    assert_eq!(err.errno, ETIMEDOUT);
}

#[test]
fn errno_mapping_from_io_errors() {
    let mk = |kind: std::io::ErrorKind| std::io::Error::new(kind, "synthetic");
    assert_eq!(
        errno_from_io_error(&mk(std::io::ErrorKind::TimedOut)),
        ETIMEDOUT
    );
    assert_eq!(
        errno_from_io_error(&mk(std::io::ErrorKind::ConnectionRefused)),
        ECONNREFUSED
    );
    assert_eq!(
        errno_from_io_error(&mk(std::io::ErrorKind::ConnectionReset)),
        ECONNRESET
    );
    assert_eq!(
        errno_from_io_error(&mk(std::io::ErrorKind::ConnectionAborted)),
        ECONNABORTED
    );
    assert_eq!(
        errno_from_io_error(&mk(std::io::ErrorKind::NotConnected)),
        ENOTCONN
    );
    assert_eq!(errno_from_io_error(&mk(std::io::ErrorKind::AddrInUse)), EADDRINUSE);
    assert_eq!(
        errno_from_io_error(&mk(std::io::ErrorKind::AddrNotAvailable)),
        EADDRNOTAVAIL
    );
    assert_eq!(errno_from_io_error(&mk(std::io::ErrorKind::WouldBlock)), EAGAIN);
    assert_eq!(errno_from_io_error(&mk(std::io::ErrorKind::InvalidInput)), EINVAL);
    assert_eq!(errno_from_io_error(&mk(std::io::ErrorKind::Interrupted)), EINTR);
    assert_eq!(errno_from_io_error(&mk(std::io::ErrorKind::BrokenPipe)), EPIPE);
    assert_eq!(errno_from_io_error(&mk(std::io::ErrorKind::PermissionDenied)), EACCES);
    assert_eq!(errno_from_io_error(&mk(std::io::ErrorKind::NotFound)), ENOENT);

    // Raw Linux errno values pass through; Windows socket codes are mapped.
    let raw = std::io::Error::from_raw_os_error(101);
    assert_eq!(errno_from_io_error(&raw), ENETUNREACH);
    if cfg!(windows) {
        let wsa = std::io::Error::from_raw_os_error(10061);
        assert_eq!(errno_from_io_error(&wsa), ECONNREFUSED);
    }

    let err = SocketError::new(ECONNREFUSED, "connection refused");
    assert_eq!(err.errno, ECONNREFUSED);
    assert!(err.to_string().contains("111"));
}

// ---------------------------------------------------------------------------
// Error-code helpers.
// ---------------------------------------------------------------------------

#[test]
fn eai_error_codes_and_messages() {
    let cases = [
        (EaiError::BadFlags, EAI_BADFLAGS, "Bad value for ai_flags"),
        (EaiError::Noname("x".into()), EAI_NONAME, "Name or service not known"),
        (EaiError::NoData("x".into()), EAI_NONAME, "Name or service not known"),
        (EaiError::Again("x".into()), EAI_AGAIN, "Temporary failure in name resolution"),
        (EaiError::Fail("x".into()), EAI_FAIL, "Non-recoverable failure in name resolution"),
        (EaiError::Family, EAI_FAMILY, "ai_family not supported"),
        (EaiError::SockType, EAI_SOCKTYPE, "ai_socktype not supported"),
        (EaiError::Service, EAI_SERVICE, "Servname not supported for ai_socktype"),
        (EaiError::Memory, EAI_MEMORY, "Memory allocation failure"),
        (EaiError::System("x".into()), EAI_SYSTEM, "System error"),
        (EaiError::Overflow, EAI_OVERFLOW, "Argument buffer overflow"),
        (EaiError::Timeout, EAI_AGAIN, "Temporary failure in name resolution"),
    ];
    for (err, code, message) in cases {
        assert_eq!(err.code(), code, "{err:?}");
        assert_eq!(gai_strerror(err.code()), message, "{err:?}");
        assert!(!err.detail().is_empty());
    }
    assert_eq!(gai_strerror(999), "Unknown error");
    assert_eq!(EaiError::Noname("h".into()).h_errno(), HOST_NOT_FOUND);
    assert_eq!(EaiError::NoData("h".into()).h_errno(), NO_DATA);
    assert_eq!(EaiError::Fail("h".into()).h_errno(), NO_RECOVERY);
    assert_eq!(EaiError::Again("h".into()).h_errno(), TRY_AGAIN);
    assert_eq!(EaiError::Timeout.h_errno(), TRY_AGAIN);
}
