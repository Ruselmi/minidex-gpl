# microG / GMS compatibility shim — integration notes

Owned files:
- `m8/src/gms_shim.rs` (`pub mod gms_shim;` registered in `lib.rs`)
- `m8/tests/m8_gms_shim.rs`
- `m8/notes/gms-shim.md` (this file)

## Safety boundary

This is a clean-room compatibility shim only:

- Signature compatibility exists solely so a locally installed microG provider
  signed with a different key can satisfy `com.google.android.gms` package
  queries. It only applies when the provider is `GmsProvider::MicroG` **and**
  `signature_compat` is enabled; an official Google configuration can never
  enable it.
- Play Integrity and SafetyNet (attestation / anti-cheat) are **never**
  available. `GmsApi::PlayIntegrity` / `GmsApi::SafetyNet` always report
  unavailable, `GmsCapabilities::set(..., true)` refuses them with
  `CapabilityError::IntegrityApiCannotBeEnabled`, and binding their endpoints
  returns `None`. There is no attestation generation or spoofing anywhere.
- `PLAY_INTEGRITY_AVAILABLE`, `SAFETY_NET_AVAILABLE` and
  `ATTESTATION_SPOOF_SUPPORTED` are all `false` constants.

## State overview (`GmsShim`)

| Field | Type | What it models |
|---|---|---|
| `enabled` | `bool` | master switch; disabled shim rejects signers, hides versions and refuses bindings |
| `packages` | `GmsPackageConfig` | provider choice, alias map, signature compatibility policy |
| `accounts` | `AccountManagerState` | Google account records, sign-in/sign-out state, token cache |
| `capabilities` | `GmsCapabilities` | API availability map |
| `services` | `GmsServiceRegistry` | bound binder endpoints with deterministic handles |
| `permissions` | `GmsPermissionState` | per-caller granted GMS permissions |

Constructors: `GmsShim::microg()` (canonical `com.google.android.gms` aliases
to `org.microg.gms`, signature compat on), `GmsShim::google()` (identity alias,
no signature compat), or `GmsShim::new(GmsPackageConfig)`.

## Package alias / signature compatibility

- Constants: `GMS_PACKAGE` (`com.google.android.gms`), `GSF_PACKAGE`,
  `MICROG_PACKAGE` (`org.microg.gms`).
- `GmsPackageConfig::microg()` / `::google()`; builders `with_provider_package`,
  `with_alias`, `with_official_signer`, `with_microg_signer`.
- `signature_compat_enabled()` is true only for `GmsProvider::MicroG` with the
  flag set; `set_signature_compat(enabled)` returns `false` and keeps the flag
  off for non-microG providers.
- `is_gms_package`, `alias_of` (canonical/aliases -> provider package),
  `canonical_of` (reverse).
- `check_signer(package, signer_sha256) -> SignerDecision`:
  - official signers -> `AcceptedOfficial` (always)
  - configured microG signers with compat enabled -> `AcceptedMicroGCompat`
  - configured microG signers with compat disabled -> `RejectedCompatDisabled`
  - unknown signer -> `RejectedUnknownSigner`
  - non-GMS package -> `RejectedNotGmsPackage`
  - `GmsShim::verify_signer` additionally returns `RejectedShimDisabled` when
    the shim is off.

## Google account manager (`AccountManagerState`)

- `add_account(email)` / `add_account_record(GoogleAccount)` /
  `remove_account(email)` (removes tokens and signs out if current).
- `sign_in(email) -> bool` (false for unknown account), `sign_out() -> bool`
  (clears the signed-in account's cached tokens), `sign_in_state()`,
  `is_signed_in()`, `current_account()`, `current_account_email()`, `accounts()`.
- Token cache keyed by `(account, token_type)`: `store_token(account,
  token_type, token, Option<expires_at_ms>)`, `cached_token`, `valid_token(account,
  token_type, now_ms)` (expiry-aware), `invalidate_token`, `clear_tokens(account)`,
  `token_count`.
- Account type constant `GMS_ACCOUNT_TYPE = "com.google"`.

## Capability map (`GmsApi`, `GmsCapabilities`)

| API | Shim default | Required permission (any of) |
|---|---|---|
| `Location` | available | `ACCESS_FINE_LOCATION` or `ACCESS_COARSE_LOCATION` |
| `Maps` | available | `INTERNET` |
| `Auth` | available | `GET_ACCOUNTS` |
| `Gcm` | available | `com.google.android.c2dm.permission.RECEIVE` |
| `SafetyNet` | **always unavailable** | — |
| `PlayIntegrity` | **always unavailable** | — |

`is_available(api)`, `set(api, available) -> Result<(), CapabilityError>`,
`available_apis()`. `GmsShim::api_available` also checks `enabled`;
`check_api_permission(caller, api)` requires any listed permission;
`api_authorized(caller, api)` combines availability + permission.

## Binder endpoint helpers

- `endpoint_for(api) -> GmsEndpoint { api, interface, action, component_class }`
  and `GmsEndpoint::component(provider_package)` -> `pkg/class` flattened.
- `GmsServiceRegistry` assigns deterministic handles starting at
  `FIRST_BINDER_HANDLE = 0x7200_0001`; `bind`, `unbind`, `get`, `count`.
- `GmsShim::bind_service(api) -> Option<u64>` requires `api_available`;
  `bind_authenticated_service(api)` additionally requires a signed-in account.
  Integrity APIs always return `None`.

## Permissions

- Constants for `INTERNET`, `ACCESS_FINE_LOCATION`,
  `ACCESS_COARSE_LOCATION`, `GET_ACCOUNTS`, `C2DM_RECEIVE`,
  `READ_GSERVICES`; `GMS_SIGNATURE_PERMISSIONS` lists the signature-level pair.
- The configured provider package is pre-granted `GMS_SIGNATURE_PERMISSIONS`
  in `GmsShim::new`; other callers start with no grants. `check_permission`,
  `grant_permission`, `revoke_permission`.

## Version codes

- `GMS_VERSION_CODE = 24_481_203`, `GMS_VERSION_NAME = "24.48.12"`,
  `GSF_VERSION_CODE = 10`, `GSF_VERSION_NAME = "10"`.
- `GmsShim::version_for(package) -> Option<GmsVersion>`: canonical/provider and
  aliases map to the GMS version (with canonical package name), `com.google.android.gsf`
  maps to the GSF version, unknown packages and a disabled shim return `None`.

## PackageManager resolve integration

`GmsShim::rewrite_intent(&Intent) -> Intent` rewrites a `package` or
`component.package` that names the canonical GMS package (or configured alias)
to the provider package, leaving everything else intact. A disabled shim
returns the intent unchanged.

`GmsShim::resolve_component(&PackageManagerState, &Intent, ComponentKind)` (plus
`resolve_activity` / `resolve_service` convenience wrappers):

1. rewrite the intent as above;
2. if it changed, try `PackageManagerState::resolve` with the rewritten intent;
3. on no match, fall back to resolving the original intent.

This means an installed `org.microg.gms` provider answers
`com.google.android.gms` intent queries, while an official `com.google.android.gms`
install still resolves when no provider is installed. Callers that own
`native_services.rs` can route GMS intents through `resolve_component` without
any change to `PackageManagerState` internals.

## Tests

`m8/tests/m8_gms_shim.rs` covers: integrity APIs permanently unavailable and
un-enableable, signature compat only for microG configuration, alias mapping,
account sign-in/sign-out + token expiry, binder handles and integrity bind
refusal, permission/authorization checks, version codes, and PackageManager
resolution through the alias.
