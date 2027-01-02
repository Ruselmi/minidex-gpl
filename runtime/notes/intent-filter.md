# IntentFilter and deep link matching (`src/intent_filter.rs`)

Host-side, VM-independent model of Android intent routing: URI parsing,
IntentFilter matching, multi-component resolution, and exported/permission
gates. No framework stub changes were needed.

## API overview

- `Uri::parse(&str)` — scheme/host (lowercased), explicit `port`,
  `port_or_default()` (http 80, https 443, ws/wss, ftp, ftps, ssh), decoded
  `path()`, `path_segments()`, raw `query()`, raw `fragment()`, `opaque()` for
  non-hierarchical URIs (`mailto:`, `tel:`), `authority()`. Handles `user@`,
  IPv6 `[::1]:8080`, protocol-relative `//host/path`, custom schemes with or
  without `//` (`myapp://host/path`, `myapp:/path`), and percent-decoded
  paths (`+` stays `+` in paths).
- Query params: `query_pairs()`, `query_param(key)` (first value),
  `query_param_all(key)`, `has_query_param(key)`. Keys/values are
  percent-decoded and `+` becomes a space, matching `Uri.getQueryParameter`;
  duplicate keys and order are preserved.
- `DeepLink::parse(raw)` / `Uri::deep_link()` — structured deep link with
  `scheme`, `host`, `port`, `path`, `query: Vec<(String, String)>`,
  `fragment`; helpers `param`, `params`, `has_param`, `to_map`, `authority`.
- `Intent` — `action`, `data`, `mime_type`, `categories` (`BTreeSet`),
  `component`, `package`, `flags`. Builders: `with_action`, `with_data`
  (clears type), `with_type` (clears data), `with_data_and_type`,
  `with_category`/`add_category`, `with_component`, `with_package`,
  `with_flags`/`add_flags`, plus `Intent::view(uri)` and
  `Intent::browses(uri)` (`ACTION_VIEW` + `CATEGORY_BROWSABLE` +
  `CATEGORY_DEFAULT`).
- `IntentFilter` — `actions`, `categories`, `data_schemes`,
  `data_authorities: Vec<AuthorityEntry>`, `data_paths: Vec<PathMatcher>`
  (`path` = literal, `pathPrefix` = prefix, `pathPattern` = regex-lite glob),
  `data_mime_types: Vec<MimeType>`, `priority`, `auto_verify`. Builders mirror
  manifest attributes (`with_scheme`, `with_authority`,
  `with_authority_port`, `with_path`, `with_path_prefix`,
  `with_path_pattern`, `with_mime_type`, `with_priority`,
  `with_auto_verify`), deduplicating entries.
- Matching: `filter.match_intent(&intent)` →
  `Result<FilterMatch, MatchFailure>`; `filter.matches(&intent)`;
  `filter.match_intent_with_flags(&intent, flags)`;
  `match_score(&filter, &intent)` returns AOSP numeric codes
  (`NO_MATCH_ACTION`, `NO_MATCH_DATA`, ...).
- Components: `ComponentName` (`new`/`parse`/`flatten`/`matches`, expands
  relative class names), `ComponentKind`, `ComponentInfo` with
  `from_manifest(package, class, kind, exported: Option<bool>, permission,
  filters)` (exported defaults to `filters.len() > 0` when omitted).
- Resolution: `Resolver::new(&components)` provides `resolve`,
  `resolve_all`, `resolve_activity` (activity kind + `MATCH_DEFAULT_ONLY`),
  `resolve_all_activities`, `resolve_deep_link`, `resolve_all_deep_links`.
  `Caller::new(package)` + `with_permission`/`with_uid`;
  `check_component_access(&component, &caller)` returns `AccessError`.
  Results (`Resolved`) carry the component, kind, winning filter index/filter,
  priority, autoVerify, score and `MatchCategory`.

## Matching semantics (AOSP `IntentFilter.match`)

1. **Action** — if the intent has an action it must be in the filter's
   actions; with no intent action the action check is skipped.
2. **Categories** — every intent category must be declared by the filter
   (filter may declare extras). `MATCH_DEFAULT_ONLY` additionally requires
   `CATEGORY_DEFAULT` on the filter.
3. **Data** — intent data (URI or MIME type) and filter data declarations
   must both be present or both absent.
   - MIME types: exact (`type/subtype`), type wildcard (`type/*`), or `*/*`;
     case-insensitive; parameters after `;` ignored. A filter declaring a MIME
     type requires a matching intent type.
   - Scheme: case-insensitive exact or `*` wildcard. Filter without schemes
     ignores the URI scheme (e.g. MIME-only filters).
   - Authority: host exact or `*.host` wildcard (subdomains only, not the
     apex); optional port matched against the URI's explicit port or the
     scheme's default port.
   - Path: matched against the decoded URI path; multiple entries are ORed.
     `pathPattern` supports literals, `.` (any char), `*`/`+`/`?`
     quantifiers, `[abc]`/`[a-z]`/`[^...]` classes and `\` escapes; `.*`
     matches any sequence including empty; literal dots must be escaped.
   - Specificity score follows AOSP buckets: Empty < Scheme < Host < Port <
     Path < Type, plus `MATCH_ADJUSTMENT_NORMAL` (0x800).
4. **Ranking** — priority descending, then `autoVerify`, then match score,
   then flattened component name for determinism. Each component contributes
   its best filter once; `resolve_all` returns every accessible match sorted
   best-first.
5. **Explicit components** — bypass filter and `CATEGORY_DEFAULT`
   requirements; still must exist, be enabled, and pass exported/permission
   checks. The `package` field is ignored when a component is set.
6. **Exported/permission** — same-package callers bypass both. Other callers
   require `exported == true` and, when set, the component permission in
   `Caller.permissions`. Implicit resolution hides non-exported components
   and returns `MissingPermission` if the only matching components are
   permission-guarded; `resolve_all` omits them.
7. **Flags** — `MATCH_DEFAULT_ONLY` enforces `CATEGORY_DEFAULT`;
   `MATCH_DISABLED_COMPONENTS` / `MATCH_DISABLED_UNTIL_USED_COMPONENTS`
   include disabled components. Intent activity/URI flags
   (`FLAG_ACTIVITY_*`, `FLAG_GRANT_*`, receiver flags) are stored on `Intent`
   and do not change filter matching.

## Tests (`tests/intent_filter.rs` plus module unit tests)

Run: `cargo test --test intent_filter` and `cargo test --lib intent_filter`.

Coverage:

- URI parsing: hierarchical, query decoding/duplicates/`+`, IPv6, default
  ports, custom scheme with/without authority, opaque `mailto:`/`tel:`,
  percent-decoded path; `DeepLink` query map.
- Action/category matching and `MATCH_DEFAULT_ONLY`.
- Scheme (case-insensitive, `*` wildcard), host (exact, case, userinfo),
  `*.` subdomain wildcard, port with default-port fallback.
- `path`, `pathPrefix`, `pathPattern` (wildcards, classes, quantifiers,
  escapes, case sensitivity, multiple entries).
- MIME wildcards (`image/*`, `*/*`), exact/parameter/case handling, scheme +
  type combinations.
- Common patterns: OAuth custom-scheme redirects (`myapp://oauth/callback`,
  `com.example.app:/oauth2redirect`), https app links with `autoVerify` and
  wildcard subdomains, `tel:`/`mailto:` custom schemes.
- Priority ordering, multiple filters per component, best/all resolution,
  explicit component (with exported/permission/disabled checks), package
  restriction, component-kind filtering, exported defaults, builder
  deduplication, AOSP match codes.

## Integration notes

- `apk.rs` still records only actions/categories for `intent-filter`
  (owned elsewhere). To wire manifest matching, extend its AXML handler to
  also read `<data android:scheme/host/port/path/pathPrefix/pathPattern/
  mimeType>`, `<intent-filter android:priority android:autoVerify>`, and
  `<activity android:exported android:permission>`, building `IntentFilter`
  and `ComponentInfo::from_manifest` values. `Resolver::resolve_activity`
  then substitutes for the launcher-only `main_activity` shortcut and
  `resolve_deep_link` for `ACTION_VIEW` app links.
- `PackageManager.queryIntentActivities` / `resolveActivity` stubs map to
  `Resolver::resolve_all_activities` and `Resolver::resolve_activity`;
  `Resolved.component` can feed `ResolveInfo`/`ActivityInfo`.
- Permissions come from a `Caller.permissions` set so `permissions.rs`'s
  `PermissionStore` can populate it without a direct dependency.
- Runtime stays free of heap/VM dependencies; all types are plain data and
  cloneable, so results can cross into the VM layer.
