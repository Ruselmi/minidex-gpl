// SPDX-License-Identifier: GPL-3.0-or-later
//! Clean-room microG / Google Mobile Services compatibility shim.
//!
//! Scope and safety boundary:
//! - Package alias and signature compatibility for a locally installed microG
//!   provider (`com.google.android.gms` queries resolve to the provider package
//!   and its signer is accepted only when the provider is microG and signature
//!   compatibility is explicitly enabled).
//! - Google account manager state: account records, sign-in/sign-out state and
//!   an in-memory token cache.
//! - GMS API capability map: location, maps, auth and GCM can be available;
//!   SafetyNet and Play Integrity are always unavailable and can never be
//!   enabled. No attestation is generated or spoofed anywhere in this module.
//! - Service binder endpoint descriptors with deterministic handles, plus
//!   permission checks and GMS/GSF version codes.
//! - PackageManager intent resolution helper that rewrites GMS package aliases
//!   to the configured provider package before resolving.
//!
//! The module only models host-side state; it does not perform attestation,
//! anti-cheat bypass or any form of Play Integrity/SafetyNet emulation.

use crate::native_services::{
    ComponentKind, ComponentName, Intent, PackageManagerState, ResolvedComponent,
};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// Canonical GMS package name applications query.
pub const GMS_PACKAGE: &str = "com.google.android.gms";
/// Canonical Google Services Framework package.
pub const GSF_PACKAGE: &str = "com.google.android.gsf";
/// Default package id of the microG GmsCore provider in this clean-room model.
pub const MICROG_PACKAGE: &str = "org.microg.gms";
/// Android account type used by Google accounts.
pub const GMS_ACCOUNT_TYPE: &str = "com.google";

/// Simulated GMS version code (well above the `12451000` minimum most apps check).
pub const GMS_VERSION_CODE: u64 = 24_481_203;
/// Simulated GMS version name.
pub const GMS_VERSION_NAME: &str = "24.48.12";
/// Simulated GSF version code.
pub const GSF_VERSION_CODE: u64 = 10;
/// Simulated GSF version name.
pub const GSF_VERSION_NAME: &str = "10";

/// First deterministic binder handle handed out for a bound GMS endpoint.
pub const FIRST_BINDER_HANDLE: u64 = 0x7200_0001;

/// Play Integrity is never available in the compatibility shim.
pub const PLAY_INTEGRITY_AVAILABLE: bool = false;
/// SafetyNet is never available in the compatibility shim.
pub const SAFETY_NET_AVAILABLE: bool = false;
/// No form of attestation spoofing is implemented.
pub const ATTESTATION_SPOOF_SUPPORTED: bool = false;

pub const PERMISSION_INTERNET: &str = "android.permission.INTERNET";
pub const PERMISSION_ACCESS_FINE_LOCATION: &str = "android.permission.ACCESS_FINE_LOCATION";
pub const PERMISSION_ACCESS_COARSE_LOCATION: &str = "android.permission.ACCESS_COARSE_LOCATION";
pub const PERMISSION_GET_ACCOUNTS: &str = "android.permission.GET_ACCOUNTS";
pub const PERMISSION_C2DM_RECEIVE: &str = "com.google.android.c2dm.permission.RECEIVE";
pub const PERMISSION_READ_GSERVICES: &str =
    "com.google.android.providers.gsf.permission.READ_GSERVICES";

/// Signature-level GMS permissions granted to the configured provider package.
pub const GMS_SIGNATURE_PERMISSIONS: &[&str] =
    &[PERMISSION_C2DM_RECEIVE, PERMISSION_READ_GSERVICES];

// ---------------------------------------------------------------------------
// Package alias / signature compatibility
// ---------------------------------------------------------------------------

/// Which provider backs the `com.google.android.gms` package alias.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GmsProvider {
    /// Official Google Play services; no signature compatibility.
    Google,
    /// Clean-room microG provider which may be signed with a different key.
    MicroG,
}

/// Result of checking a package signer against the compatibility policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignerDecision {
    /// Signer is in the official signer list.
    AcceptedOfficial,
    /// Signer is a configured microG signer and signature compatibility applies.
    AcceptedMicroGCompat,
    /// Package is not a GMS package or alias.
    RejectedNotGmsPackage,
    /// Signer is not configured for this package.
    RejectedUnknownSigner,
    /// Signer is a microG signer but signature compatibility is disabled.
    RejectedCompatDisabled,
    /// The shim itself is disabled.
    RejectedShimDisabled,
}

impl SignerDecision {
    pub fn is_accepted(self) -> bool {
        matches!(
            self,
            SignerDecision::AcceptedOfficial | SignerDecision::AcceptedMicroGCompat
        )
    }
}

/// Package alias and signature compatibility configuration.
///
/// Signature compatibility is only effective when the provider is
/// [`GmsProvider::MicroG`] *and* `signature_compat` is set. An official
/// (Google) configuration can never enable it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GmsPackageConfig {
    pub provider: GmsProvider,
    pub canonical_package: String,
    pub provider_package: String,
    pub signature_compat: bool,
    pub aliases: Vec<String>,
    pub official_signers: Vec<String>,
    pub microg_signers: Vec<String>,
}

impl GmsPackageConfig {
    /// Default microG configuration: `com.google.android.gms` aliases to
    /// `org.microg.gms` with signature compatibility enabled.
    pub fn microg() -> Self {
        Self {
            provider: GmsProvider::MicroG,
            canonical_package: GMS_PACKAGE.to_string(),
            provider_package: MICROG_PACKAGE.to_string(),
            signature_compat: true,
            aliases: vec![GMS_PACKAGE.to_string()],
            official_signers: Vec::new(),
            microg_signers: Vec::new(),
        }
    }

    /// Official Google configuration: identity alias and no signature compat.
    pub fn google() -> Self {
        Self {
            provider: GmsProvider::Google,
            canonical_package: GMS_PACKAGE.to_string(),
            provider_package: GMS_PACKAGE.to_string(),
            signature_compat: false,
            aliases: vec![GMS_PACKAGE.to_string()],
            official_signers: Vec::new(),
            microg_signers: Vec::new(),
        }
    }

    pub fn with_provider_package(mut self, package: &str) -> Self {
        self.provider_package = package.to_string();
        self
    }

    pub fn with_alias(mut self, alias: &str) -> Self {
        if !self.aliases.iter().any(|a| a == alias) {
            self.aliases.push(alias.to_string());
        }
        self
    }

    pub fn with_official_signer(mut self, signer_sha256: &str) -> Self {
        if !self.official_signers.iter().any(|s| s == signer_sha256) {
            self.official_signers.push(signer_sha256.to_string());
        }
        self
    }

    pub fn with_microg_signer(mut self, signer_sha256: &str) -> Self {
        if !self.microg_signers.iter().any(|s| s == signer_sha256) {
            self.microg_signers.push(signer_sha256.to_string());
        }
        self
    }

    /// True only for the microG provider with the compat flag enabled.
    pub fn signature_compat_enabled(&self) -> bool {
        self.provider == GmsProvider::MicroG && self.signature_compat
    }

    /// Toggle signature compatibility. Returns `false` and leaves the flag off
    /// for non-microG providers.
    pub fn set_signature_compat(&mut self, enabled: bool) -> bool {
        if self.provider == GmsProvider::MicroG {
            self.signature_compat = enabled;
            true
        } else {
            self.signature_compat = false;
            false
        }
    }

    /// True when `package` is the canonical GMS package, the provider package
    /// or one of the configured aliases.
    pub fn is_gms_package(&self, package: &str) -> bool {
        package == self.canonical_package
            || package == self.provider_package
            || self.aliases.iter().any(|a| a == package)
    }

    /// Alias mapping for intent resolution / PackageManager lookups. Returns the
    /// concrete provider package for any GMS alias.
    pub fn alias_of(&self, package: &str) -> Option<&str> {
        if self.is_gms_package(package) {
            Some(&self.provider_package)
        } else {
            None
        }
    }

    /// Reverse mapping: provider package or alias to the canonical GMS name.
    pub fn canonical_of(&self, package: &str) -> Option<&str> {
        if self.is_gms_package(package) {
            Some(&self.canonical_package)
        } else {
            None
        }
    }

    /// Check a package signer (hex SHA-256 digest) against the policy.
    pub fn check_signer(&self, package: &str, signer_sha256: &str) -> SignerDecision {
        if !self.is_gms_package(package) {
            return SignerDecision::RejectedNotGmsPackage;
        }
        if self.official_signers.iter().any(|s| s == signer_sha256) {
            return SignerDecision::AcceptedOfficial;
        }
        let is_microg_signer = self.microg_signers.iter().any(|s| s == signer_sha256);
        if !is_microg_signer {
            return SignerDecision::RejectedUnknownSigner;
        }
        if self.signature_compat_enabled() {
            SignerDecision::AcceptedMicroGCompat
        } else {
            SignerDecision::RejectedCompatDisabled
        }
    }
}

// ---------------------------------------------------------------------------
// GMS API capabilities
// ---------------------------------------------------------------------------

/// GMS API surfaces tracked by the capability map.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum GmsApi {
    Location,
    Maps,
    Auth,
    Gcm,
    SafetyNet,
    PlayIntegrity,
}

impl GmsApi {
    pub const ALL: [GmsApi; 6] = [
        GmsApi::Location,
        GmsApi::Maps,
        GmsApi::Auth,
        GmsApi::Gcm,
        GmsApi::SafetyNet,
        GmsApi::PlayIntegrity,
    ];

    pub fn name(self) -> &'static str {
        match self {
            GmsApi::Location => "location",
            GmsApi::Maps => "maps",
            GmsApi::Auth => "auth",
            GmsApi::Gcm => "gcm",
            GmsApi::SafetyNet => "safety_net",
            GmsApi::PlayIntegrity => "play_integrity",
        }
    }

    /// Integrity/attestation APIs are always unavailable.
    pub fn is_integrity(self) -> bool {
        matches!(self, GmsApi::SafetyNet | GmsApi::PlayIntegrity)
    }

    /// Default availability under the compatibility shim.
    pub fn default_available(self) -> bool {
        !self.is_integrity()
    }
}

/// Permissions an app must hold to use an API (any one of the listed ones).
pub const fn required_permissions(api: GmsApi) -> &'static [&'static str] {
    match api {
        GmsApi::Location => &[
            PERMISSION_ACCESS_FINE_LOCATION,
            PERMISSION_ACCESS_COARSE_LOCATION,
        ],
        GmsApi::Maps => &[PERMISSION_INTERNET],
        GmsApi::Auth => &[PERMISSION_GET_ACCOUNTS],
        GmsApi::Gcm => &[PERMISSION_C2DM_RECEIVE],
        GmsApi::SafetyNet | GmsApi::PlayIntegrity => &[],
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CapabilityError {
    /// SafetyNet / Play Integrity can never be enabled.
    IntegrityApiCannotBeEnabled(GmsApi),
}

impl fmt::Display for CapabilityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CapabilityError::IntegrityApiCannotBeEnabled(api) => {
                write!(f, "{} is unavailable in the clean-room GMS shim", api.name())
            }
        }
    }
}

impl std::error::Error for CapabilityError {}

/// Availability map for GMS APIs. Integrity APIs are always reported false.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GmsCapabilities {
    enabled: BTreeSet<GmsApi>,
}

impl Default for GmsCapabilities {
    fn default() -> Self {
        Self::shim_defaults()
    }
}

impl GmsCapabilities {
    /// Location, maps, auth and GCM available; SafetyNet and Play Integrity off.
    pub fn shim_defaults() -> Self {
        let mut enabled = BTreeSet::new();
        for api in GmsApi::ALL {
            if api.default_available() {
                enabled.insert(api);
            }
        }
        Self { enabled }
    }

    pub fn none() -> Self {
        Self {
            enabled: BTreeSet::new(),
        }
    }

    pub fn is_available(&self, api: GmsApi) -> bool {
        if api.is_integrity() {
            false
        } else {
            self.enabled.contains(&api)
        }
    }

    /// Enable or disable an API. Enabling SafetyNet/Play Integrity always fails.
    pub fn set(&mut self, api: GmsApi, available: bool) -> Result<(), CapabilityError> {
        if api.is_integrity() {
            self.enabled.remove(&api);
            if available {
                return Err(CapabilityError::IntegrityApiCannotBeEnabled(api));
            }
            return Ok(());
        }
        if available {
            self.enabled.insert(api);
        } else {
            self.enabled.remove(&api);
        }
        Ok(())
    }

    pub fn available_apis(&self) -> Vec<GmsApi> {
        GmsApi::ALL
            .iter()
            .copied()
            .filter(|api| self.is_available(*api))
            .collect()
    }
}

// ---------------------------------------------------------------------------
// Google account manager state
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GoogleAccount {
    pub email: String,
    pub account_type: String,
    pub display_name: Option<String>,
}

impl GoogleAccount {
    pub fn new(email: &str) -> Self {
        Self {
            email: email.to_string(),
            account_type: GMS_ACCOUNT_TYPE.to_string(),
            display_name: None,
        }
    }

    pub fn with_display_name(mut self, name: &str) -> Self {
        self.display_name = Some(name.to_string());
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CachedToken {
    pub account: String,
    pub token_type: String,
    pub token: String,
    pub expires_at_ms: Option<u64>,
}

impl CachedToken {
    pub fn is_expired(&self, now_ms: u64) -> bool {
        self.expires_at_ms.map(|expires| now_ms >= expires).unwrap_or(false)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignInState {
    SignedOut,
    SignedIn { account: String },
}

impl Default for SignInState {
    fn default() -> Self {
        SignInState::SignedOut
    }
}

/// Deterministic Google account records with an in-memory token cache.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AccountManagerState {
    accounts: BTreeMap<String, GoogleAccount>,
    tokens: BTreeMap<(String, String), CachedToken>,
    sign_in: SignInState,
}

impl AccountManagerState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register an account record. Returns `true` when the account is new.
    pub fn add_account(&mut self, email: &str) -> bool {
        if self.accounts.contains_key(email) {
            return false;
        }
        self.accounts
            .insert(email.to_string(), GoogleAccount::new(email));
        true
    }

    /// Register a pre-built account record. Returns `true` when it is new.
    pub fn add_account_record(&mut self, account: GoogleAccount) -> bool {
        if self.accounts.contains_key(&account.email) {
            return false;
        }
        self.accounts.insert(account.email.clone(), account);
        true
    }

    /// Remove an account and any tokens cached for it. Signs out when it is the
    /// currently signed-in account.
    pub fn remove_account(&mut self, email: &str) -> bool {
        let removed = self.accounts.remove(email).is_some();
        if removed {
            self.clear_tokens(email);
            let signed_in_removed =
                matches!(&self.sign_in, SignInState::SignedIn { account } if account == email);
            if signed_in_removed {
                self.sign_in = SignInState::SignedOut;
            }
        }
        removed
    }

    pub fn account(&self, email: &str) -> Option<&GoogleAccount> {
        self.accounts.get(email)
    }

    /// Accounts in stable email order.
    pub fn accounts(&self) -> impl Iterator<Item = &GoogleAccount> {
        self.accounts.values()
    }

    pub fn account_count(&self) -> usize {
        self.accounts.len()
    }

    /// Sign in to a known account. Returns `false` for unknown accounts.
    pub fn sign_in(&mut self, email: &str) -> bool {
        if !self.accounts.contains_key(email) {
            return false;
        }
        self.sign_in = SignInState::SignedIn {
            account: email.to_string(),
        };
        true
    }

    /// Sign out and invalidate the signed-in account's cached tokens. Returns
    /// `true` when a signed-in account was active.
    pub fn sign_out(&mut self) -> bool {
        match std::mem::replace(&mut self.sign_in, SignInState::SignedOut) {
            SignInState::SignedIn { account } => {
                self.clear_tokens(&account);
                true
            }
            SignInState::SignedOut => false,
        }
    }

    pub fn sign_in_state(&self) -> &SignInState {
        &self.sign_in
    }

    pub fn is_signed_in(&self) -> bool {
        matches!(self.sign_in, SignInState::SignedIn { .. })
    }

    pub fn current_account(&self) -> Option<&GoogleAccount> {
        match &self.sign_in {
            SignInState::SignedIn { account } => self.accounts.get(account),
            SignInState::SignedOut => None,
        }
    }

    pub fn current_account_email(&self) -> Option<&str> {
        match &self.sign_in {
            SignInState::SignedIn { account } => Some(account.as_str()),
            SignInState::SignedOut => None,
        }
    }

    /// Cache a token for a known account. Returns `false` for unknown accounts.
    pub fn store_token(
        &mut self,
        account: &str,
        token_type: &str,
        token: &str,
        expires_at_ms: Option<u64>,
    ) -> bool {
        if !self.accounts.contains_key(account) {
            return false;
        }
        self.tokens.insert(
            (account.to_string(), token_type.to_string()),
            CachedToken {
                account: account.to_string(),
                token_type: token_type.to_string(),
                token: token.to_string(),
                expires_at_ms,
            },
        );
        true
    }

    /// Return a cached token whether or not it has expired.
    pub fn cached_token(&self, account: &str, token_type: &str) -> Option<&CachedToken> {
        self.tokens
            .get(&(account.to_string(), token_type.to_string()))
    }

    /// Return a cached token only when it has not expired at `now_ms`.
    pub fn valid_token(&self, account: &str, token_type: &str, now_ms: u64) -> Option<&CachedToken> {
        self.cached_token(account, token_type)
            .filter(|token| !token.is_expired(now_ms))
    }

    pub fn invalidate_token(&mut self, account: &str, token_type: &str) -> bool {
        self.tokens
            .remove(&(account.to_string(), token_type.to_string()))
            .is_some()
    }

    /// Remove every cached token for an account; returns how many were removed.
    pub fn clear_tokens(&mut self, account: &str) -> usize {
        let before = self.tokens.len();
        self.tokens.retain(|(owner, _), _| owner != account);
        before - self.tokens.len()
    }

    pub fn token_count(&self) -> usize {
        self.tokens.len()
    }
}

// ---------------------------------------------------------------------------
// Service binder endpoints
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GmsEndpoint {
    pub api: GmsApi,
    pub interface: &'static str,
    pub action: &'static str,
    pub component_class: &'static str,
}

impl GmsEndpoint {
    /// Flattened component for the configured provider package.
    pub fn component(&self, provider_package: &str) -> String {
        format!("{}/{}", provider_package, self.component_class)
    }
}

/// Binder endpoint descriptor for an API surface.
pub const fn endpoint_for(api: GmsApi) -> GmsEndpoint {
    match api {
        GmsApi::Location => GmsEndpoint {
            api,
            interface: "com.google.android.gms.location.internal.IGoogleLocationManagerService",
            action: "com.google.android.gms.location.internal.IGoogleLocationManagerService.START",
            component_class:
                "com.google.android.gms.location.internal.GoogleLocationManagerService",
        },
        GmsApi::Maps => GmsEndpoint {
            api,
            interface: "com.google.android.gms.maps.internal.ICreator",
            action: "com.google.android.gms.maps.internal.ICreator.START",
            component_class: "com.google.android.gms.maps.internal.MapsService",
        },
        GmsApi::Auth => GmsEndpoint {
            api,
            interface: "com.google.android.gms.auth.internal.IGoogleAuthService",
            action: "com.google.android.gms.auth.service.START",
            component_class: "com.google.android.gms.auth.service.GoogleAuthService",
        },
        GmsApi::Gcm => GmsEndpoint {
            api,
            interface: "com.google.android.gms.gcm.IGcmService",
            action: "com.google.android.gms.gcm.service.START",
            component_class: "com.google.android.gms.gcm.GcmService",
        },
        GmsApi::SafetyNet => GmsEndpoint {
            api,
            interface: "com.google.android.gms.safetynet.internal.ISafetyNetService",
            action: "com.google.android.gms.safetynet.internal.ISafetyNetService.START",
            component_class: "com.google.android.gms.safetynet.internal.SafetyNetService",
        },
        GmsApi::PlayIntegrity => GmsEndpoint {
            api,
            interface: "com.google.android.gms.playintegrity.internal.IPlayIntegrityService",
            action: "com.google.android.gms.playintegrity.internal.IPlayIntegrityService.START",
            component_class: "com.google.android.gms.playintegrity.internal.PlayIntegrityService",
        },
    }
}

/// One bound GMS service endpoint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoundService {
    pub handle: u64,
    pub api: GmsApi,
    pub endpoint: GmsEndpoint,
    pub component: String,
}

/// Deterministic binder handle table for bound GMS endpoints.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GmsServiceRegistry {
    next_handle: u64,
    bound: BTreeMap<u64, BoundService>,
}

impl Default for GmsServiceRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl GmsServiceRegistry {
    pub fn new() -> Self {
        Self {
            next_handle: FIRST_BINDER_HANDLE,
            bound: BTreeMap::new(),
        }
    }

    pub fn bind(&mut self, endpoint: GmsEndpoint, provider_package: &str) -> u64 {
        let handle = self.next_handle;
        self.next_handle += 1;
        let service = BoundService {
            handle,
            api: endpoint.api,
            endpoint,
            component: endpoint.component(provider_package),
        };
        self.bound.insert(handle, service);
        handle
    }

    pub fn unbind(&mut self, handle: u64) -> bool {
        self.bound.remove(&handle).is_some()
    }

    pub fn get(&self, handle: u64) -> Option<&BoundService> {
        self.bound.get(&handle)
    }

    pub fn bound_services(&self) -> impl Iterator<Item = &BoundService> {
        self.bound.values()
    }

    pub fn count(&self) -> usize {
        self.bound.len()
    }
}

// ---------------------------------------------------------------------------
// Permissions
// ---------------------------------------------------------------------------

/// Per-caller granted GMS permissions.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GmsPermissionState {
    grants: BTreeMap<String, BTreeSet<String>>,
}

impl GmsPermissionState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn grant(&mut self, caller: &str, permission: &str) {
        self.grants
            .entry(caller.to_string())
            .or_default()
            .insert(permission.to_string());
    }

    pub fn revoke(&mut self, caller: &str, permission: &str) -> bool {
        self.grants
            .get_mut(caller)
            .map(|set| set.remove(permission))
            .unwrap_or(false)
    }

    pub fn check(&self, caller: &str, permission: &str) -> bool {
        self.grants
            .get(caller)
            .map(|set| set.contains(permission))
            .unwrap_or(false)
    }

    pub fn granted(&self, caller: &str) -> Vec<&str> {
        self.grants
            .get(caller)
            .map(|set| set.iter().map(String::as_str).collect())
            .unwrap_or_default()
    }
}

// ---------------------------------------------------------------------------
// Version info
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GmsVersion {
    pub package: String,
    pub version_code: u64,
    pub version_name: String,
}

// ---------------------------------------------------------------------------
// Combined shim state
// ---------------------------------------------------------------------------

/// Complete microG/GMS compatibility shim state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GmsShim {
    pub enabled: bool,
    pub packages: GmsPackageConfig,
    pub accounts: AccountManagerState,
    pub capabilities: GmsCapabilities,
    pub services: GmsServiceRegistry,
    pub permissions: GmsPermissionState,
}

impl GmsShim {
    pub fn new(packages: GmsPackageConfig) -> Self {
        let mut permissions = GmsPermissionState::new();
        for permission in GMS_SIGNATURE_PERMISSIONS {
            permissions.grant(&packages.provider_package, permission);
        }
        Self {
            enabled: true,
            packages,
            accounts: AccountManagerState::new(),
            capabilities: GmsCapabilities::shim_defaults(),
            services: GmsServiceRegistry::new(),
            permissions,
        }
    }

    /// Local microG provider with signature compatibility enabled.
    pub fn microg() -> Self {
        Self::new(GmsPackageConfig::microg())
    }

    /// Official Google configuration (no signature compatibility).
    pub fn google() -> Self {
        Self::new(GmsPackageConfig::google())
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    pub fn provider_package(&self) -> &str {
        &self.packages.provider_package
    }

    /// Check a package signer against the shim's policy. A disabled shim
    /// rejects every signer.
    pub fn verify_signer(&self, package: &str, signer_sha256: &str) -> SignerDecision {
        if !self.enabled {
            return SignerDecision::RejectedShimDisabled;
        }
        self.packages.check_signer(package, signer_sha256)
    }

    /// Version record for a GMS alias/provider package or GSF. Returns `None`
    /// when the shim is disabled or the package is unrelated.
    pub fn version_for(&self, package: &str) -> Option<GmsVersion> {
        if !self.enabled {
            return None;
        }
        if self.packages.is_gms_package(package) {
            Some(GmsVersion {
                package: self.packages.canonical_package.clone(),
                version_code: GMS_VERSION_CODE,
                version_name: GMS_VERSION_NAME.to_string(),
            })
        } else if package == GSF_PACKAGE {
            Some(GmsVersion {
                package: GSF_PACKAGE.to_string(),
                version_code: GSF_VERSION_CODE,
                version_name: GSF_VERSION_NAME.to_string(),
            })
        } else {
            None
        }
    }

    pub fn api_available(&self, api: GmsApi) -> bool {
        self.enabled && self.capabilities.is_available(api)
    }

    pub fn set_api_available(&mut self, api: GmsApi, available: bool) -> Result<(), CapabilityError> {
        self.capabilities.set(api, available)
    }

    /// Check that the caller holds at least one required permission for the API.
    pub fn check_api_permission(&self, caller: &str, api: GmsApi) -> bool {
        required_permissions(api)
            .iter()
            .any(|permission| self.permissions.check(caller, permission))
    }

    /// API is available and the caller holds a required permission (when the
    /// API declares any). Integrity APIs always return `false`.
    pub fn api_authorized(&self, caller: &str, api: GmsApi) -> bool {
        self.api_available(api) && self.check_api_permission(caller, api)
    }

    pub fn check_permission(&self, caller: &str, permission: &str) -> bool {
        self.permissions.check(caller, permission)
    }

    pub fn grant_permission(&mut self, caller: &str, permission: &str) {
        self.permissions.grant(caller, permission);
    }

    pub fn revoke_permission(&mut self, caller: &str, permission: &str) -> bool {
        self.permissions.revoke(caller, permission)
    }

    /// Bind an endpoint for an available API. Returns `None` when the shim is
    /// disabled or the API capability is unavailable (always the case for
    /// SafetyNet / Play Integrity).
    pub fn bind_service(&mut self, api: GmsApi) -> Option<u64> {
        if !self.api_available(api) {
            return None;
        }
        let endpoint = endpoint_for(api);
        Some(self.services.bind(endpoint, &self.packages.provider_package))
    }

    /// Bind an endpoint that requires a signed-in Google account.
    pub fn bind_authenticated_service(&mut self, api: GmsApi) -> Option<u64> {
        if !self.accounts.is_signed_in() {
            return None;
        }
        self.bind_service(api)
    }

    pub fn unbind_service(&mut self, handle: u64) -> bool {
        self.services.unbind(handle)
    }

    pub fn bound_service(&self, handle: u64) -> Option<&BoundService> {
        self.services.get(handle)
    }

    /// Rewrite a GMS package/component alias in `intent` to the configured
    /// provider package. Non-GMS intents and a disabled shim are unchanged.
    pub fn rewrite_intent(&self, intent: &Intent) -> Intent {
        let mut rewritten = intent.clone();
        if !self.enabled {
            return rewritten;
        }
        if let Some(package) = intent.package.as_deref() {
            if let Some(provider) = self.packages.alias_of(package) {
                rewritten.package = Some(provider.to_string());
            }
        }
        if let Some(component) = intent.component.as_ref() {
            if let Some(provider) = self.packages.alias_of(&component.package) {
                rewritten.component = Some(ComponentName {
                    package: provider.to_string(),
                    class: component.class.clone(),
                });
            }
        }
        rewritten
    }

    /// Resolve an intent through `PackageManagerState`, rewriting GMS aliases
    /// to the provider package. Falls back to the unmodified intent when the
    /// provider has no matching component (for example, official GMS installed).
    pub fn resolve_component(
        &self,
        pm: &PackageManagerState,
        intent: &Intent,
        kind: ComponentKind,
    ) -> Option<ResolvedComponent> {
        let rewritten = self.rewrite_intent(intent);
        if rewritten != *intent {
            if let Some(found) = pm.resolve(&rewritten, kind) {
                return Some(found);
            }
        }
        pm.resolve(intent, kind)
    }

    pub fn resolve_activity(
        &self,
        pm: &PackageManagerState,
        intent: &Intent,
    ) -> Option<ResolvedComponent> {
        self.resolve_component(pm, intent, ComponentKind::Activity)
    }

    pub fn resolve_service(
        &self,
        pm: &PackageManagerState,
        intent: &Intent,
    ) -> Option<ResolvedComponent> {
        self.resolve_component(pm, intent, ComponentKind::Service)
    }
}
