# M8 `net_dns` — DNS resolution, Bionic `getaddrinfo`, connect helper

Files: `m8/src/net_dns.rs`, `m8/tests/m8_dns.rs` (no new dependencies; module is
registered in `m8/src/lib.rs` as `pub mod net_dns`).

## What it provides

| Area | API |
|---|---|
| Resolver | `DnsResolver` (`new`, `local`, `system`, `resolve_host`, `resolve_host_at`, `cache_ttl`, `clear_cache`, `with_*` builders), `ResolvedHost`, `AddressOrder`, `order_addresses`, `resolve_via_std`, `normalize_host`, `is_localhost_name` |
| Hosts file | `HostsFile` (`parse`, `from_path`, `load_default`, `lookup`, `entries`), `HostEntry` |
| DNS wire format | `DnsMessage` (`query`, `parse`, `to_bytes`), `DnsQuestion`, `DnsRecord`, `DnsType`, `RecordData`, `DnsError` (A/AAAA/CNAME + opaque records, RFC 1035 compression pointers) |
| UDP DNS | `UdpDnsClient` (`new`, `exchange`, `query_server`, `resolve_name`), `DnsAnswer` — A/AAAA over UDP 53, CNAME chasing (in-packet chain or follow-up query), per-query timeout, retries, server fallback |
| Bionic layout | `AddrInfo`, `AddrInfoHints` (`from_bionic_bytes`, `to_bionic_bytes`), `AddrinfoLayout`, `serialize_addrinfo_list`, `sockaddr_bytes`, `parse_sockaddr`, `sockaddr_len`, `ADDRINFO_*`/`SOCKADDR_*` offsets |
| getaddrinfo | `getaddrinfo`, `getaddrinfo_at` (clock-injectable), `parse_service`, `local_address_families` |
| Errors | `EaiError` (`code()`, `h_errno()`, `detail()`), `gai_strerror`, `EAI_*` / `H_ERRNO` constants |
| Sockets | `connect_tcp_timeout`, `connect_any_timeout`, `errno_from_io_error`, `SocketError`, Linux `E*` errno constants |

## Resolution order

`DnsResolver::resolve_host_at(host, now)`:

1. literal IPv4/IPv6 (`core::net` parser) — never cached, never networked
2. built-in `localhost` / `*.localhost` → `[::1, 127.0.0.1]` merged with any
   hosts entries (RFC 6761)
3. hosts file entries (platform path: `%SystemRoot%\System32\drivers\etc\hosts`
   or `/etc/hosts`), not cached
4. TTL cache (`HashMap<name, CacheEntry>`, `expires_at = now + min TTL`);
   expired entries are evicted lazily, bounded by `max_cache_entries` (256)
5. optional UDP DNS client (A + AAAA, CNAME chains, min TTL across used
   records clamped to `max_ttl`; TTL 0 = not cached). NXDOMAIN is authoritative
   (`Noname`, h_errno 1); SERVFAIL/REFUSED/timeouts map to `Again`/`Timeout`.
   Transport/protocol failures fall through to step 6 when `use_std_fallback`.
6. host OS resolver via `std::net::ToSocketAddrs` (`resolve_via_std`), cached
   with `default_ttl` (60 s default). Disabled for `DnsResolver::local`.

Addresses are re-ordered by `AddressOrder` (`Ipv6First` default, matching
RFC 6724/Android; `Ipv4First` available) and deduplicated across every source.

`DnsResolver::new()` = hosts + std fallback (no custom DNS).
`DnsResolver::local(hosts)` = offline, deterministic (tests / no-network boot).
`DnsResolver::system()` = `new()` + servers from `MINIDEX_DNS_SERVER`
(comma-separated `ip[:port]`) or `/etc/resolv.conf`, timeout 2 s, 1 retry.

## Bionic `getaddrinfo` semantics

`getaddrinfo(resolver, node, service, hints)` mirrors Bionic/LP64:

- families: `AF_UNSPEC`, `AF_INET`, `AF_INET6`; anything else → `EAI_FAMILY`
- `socktype`/`protocol`: 0 defaults to `(SOCK_STREAM, TCP)` then
  `(SOCK_DGRAM, UDP)`; inconsistent/unknown combos → `EAI_SOCKTYPE`
- `service`: numeric port, small name table (`http`, `https`, `domain`/`dns`,
  `ssh`, `ftp`, `smtp`, `ntp`), empty → port 0; unknown or non-numeric with
  `AI_NUMERICSERV` → `EAI_SERVICE`
- `node == None`: loopback unless `AI_PASSIVE` (then wildcard)
- `AI_NUMERICHOST`: literal only, never resolves names
- `AI_PASSIVE`, `AI_CANONNAME` (first entry only; CNAME target when known),
  `AI_V4MAPPED` (AF_INET6 with v4-only hosts → `::ffff:a.b.c.d`),
  `AI_ADDRCONFIG` (local bind probe); unknown flag bits → `EAI_BADFLAGS`

`AddrInfo` serialization (`serialize_addrinfo_list(base, list)`):

- node = 48 bytes: flags 0, family 4, socktype 8, protocol 12, addrlen 16,
  pad, addr 24, canonname 32, next 40 (all little-endian, pointers absolute
  guest VAs relative to `base`)
- `sockaddr_in` 16 bytes / `sockaddr_in6` 28 bytes: family LE, port BE,
  network-order address, zero flowinfo/scope/padding
- output is `(Vec<u8>, Vec<AddrinfoLayout>)`; write the buffer at `base` and
  keep layouts if guests inspect pointers. `freeaddrinfo` needs no host state:
  the guest's own allocator frees the block.

HLE usage sketch:

```rust
let hints = match hints_ptr {
    0 => AddrInfoHints::default(),
    p => AddrInfoHints::from_bionic_bytes(&mem.read_bytes(p, 48)?)?,
};
let list = getaddrinfo(&mut resolver, node, service, &hints)?;
let (buf, layouts) = serialize_addrinfo_list(guest_result_va, &list);
mem.write_bytes(guest_result_va, &buf)?;
// on Err(e): return e.code() as i32 and store e.h_errno() into h_errno
```

`parse_sockaddr` decodes guest `sockaddr_in`/`sockaddr_in6` for a future
`connect` thunk; `connect_tcp_timeout` / `connect_any_timeout` return
`SocketError { errno, message }` with Linux errno values (Winsock codes from
`raw_os_error` are mapped as a fallback).

DNS packet parser notes: strict on malformed input (`Truncated`,
`LabelTooLong`, `NameTooLong`, `BadName`, `BadPointer`, `BadRecord`), follows
compression pointers only backwards (loop-safe, max 32 jumps), validates RDATA
lengths, preserves unknown types as `RecordData::Other`. The builder emits
uncompressed names and validates label/name limits.

## Tests (`m8/tests/m8_dns.rs`, 28 tests)

Coverage: DNS packet query/response roundtrip, compression pointers (including
chains and self-pointer rejection), malformed packets, builder limits, hosts
parse/lookup incl. temp file, resolv.conf + service parsing, localhost
(built-in, `.localhost`, ordering, family filters), literal IPs/AI_V4MAPPED/
AI_NUMERICHOST, hosts-backed resolution, `order_addresses`, std
`ToSocketAddrs` path, mocked UDP DNS over loopback (CNAME chain + TTL cache
hit/expiry, NXDOMAIN, NODATA, SERVFAIL, timeout, CNAME follow-up query, A-only
+ v4-mapped, malformed/mismatched/truncated responses, std fallback),
Bionic sockaddr/hints/addrinfo layout, `getaddrinfo` null-node/passive/service/
validation errors, TCP connect success/refusal/errno mapping, EAI error codes
and `gai_strerror`.

Run: `cd m8 && CARGO_TARGET_DIR=D:\cargo\target cargo test --test m8_dns`

### Verification note

At the time of writing the shared target on `D:` was full (≈0.9 GB free), so
`cargo test` failed in peer crates' `cc-rs` C builds (`ring`, `libsqlite3-sys`
→ `gcc.exe` exit 1) before reaching this module. `net_dns` has no C or new
crate dependencies; it was therefore compiled and tested standalone with
`rustc --edition 2021 --test` (exact `net_dns.rs` + `m8_dns.rs`, only the crate
import line redirected) — 28/28 passed on three consecutive runs. Re-run the
`cargo test --test m8_dns` command once the shared target has free space.
