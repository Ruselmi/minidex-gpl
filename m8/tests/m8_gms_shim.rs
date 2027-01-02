// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests for the clean-room microG / GMS compatibility shim.

use minidex_m8::gms_shim::*;
use minidex_m8::native_services::{
    ComponentKind, Intent, IntentFilter, PackageManagerState, PackageRecord, ACTION_MAIN,
    CATEGORY_DEFAULT, CATEGORY_LAUNCHER,
};

const MICROG_SIGNER: &str = "microg-cleanroom-signer-sha256";
const OFFICIAL_SIGNER: &str = "official-google-signer-sha256";
const UNKNOWN_SIGNER: &str = "unknown-signer-sha256";

fn microg_shim() -> GmsShim {
    GmsShim::new(
        GmsPackageConfig::microg()
            .with_microg_signer(MICROG_SIGNER)
            .with_official_signer(OFFICIAL_SIGNER),
    )
}

#[test]
fn integrity_apis_are_never_available() {
    assert!(!PLAY_INTEGRITY_AVAILABLE);
    assert!(!SAFETY_NET_AVAILABLE);
    assert!(!ATTESTATION_SPOOF_SUPPORTED);

    let mut shim = microg_shim();
    assert!(shim.api_available(GmsApi::Location));
    assert!(shim.api_available(GmsApi::Maps));
    assert!(shim.api_available(GmsApi::Auth));
    assert!(shim.api_available(GmsApi::Gcm));
    assert!(!shim.api_available(GmsApi::SafetyNet));
    assert!(!shim.api_available(GmsApi::PlayIntegrity));

    // Attempting to enable either integrity API fails and leaves them off.
    assert_eq!(
        shim.set_api_available(GmsApi::SafetyNet, true),
        Err(CapabilityError::IntegrityApiCannotBeEnabled(GmsApi::SafetyNet))
    );
    assert_eq!(
        shim.set_api_available(GmsApi::PlayIntegrity, true),
        Err(CapabilityError::IntegrityApiCannotBeEnabled(
            GmsApi::PlayIntegrity
        ))
    );
    assert!(!shim.api_available(GmsApi::SafetyNet));
    assert!(!shim.api_available(GmsApi::PlayIntegrity));

    // Explicit disable is accepted as a no-op, and the rest can be toggled.
    assert!(shim.set_api_available(GmsApi::PlayIntegrity, false).is_ok());
    assert!(shim.set_api_available(GmsApi::Location, false).is_ok());
    assert!(!shim.api_available(GmsApi::Location));
    assert!(shim.set_api_available(GmsApi::Location, true).is_ok());
    assert!(shim.api_available(GmsApi::Location));

    // Capabilities are independent of the shim enable switch, but the shim
    // itself never reports integrity APIs as available.
    let mut caps = GmsCapabilities::shim_defaults();
    assert_eq!(
        caps.available_apis(),
        vec![
            GmsApi::Location,
            GmsApi::Maps,
            GmsApi::Auth,
            GmsApi::Gcm
        ]
    );
    assert!(caps.set(GmsApi::PlayIntegrity, true).is_err());
    assert!(!caps.is_available(GmsApi::PlayIntegrity));
    assert!(!caps.is_available(GmsApi::SafetyNet));
}

#[test]
fn signature_compat_only_applies_to_microg_config() {
    let microg = GmsPackageConfig::microg()
        .with_microg_signer(MICROG_SIGNER)
        .with_official_signer(OFFICIAL_SIGNER);
    assert!(microg.signature_compat_enabled());

    // Both the canonical alias and the provider package accept microG's signer.
    assert_eq!(
        microg.check_signer(GMS_PACKAGE, MICROG_SIGNER),
        SignerDecision::AcceptedMicroGCompat
    );
    assert_eq!(
        microg.check_signer(MICROG_PACKAGE, MICROG_SIGNER),
        SignerDecision::AcceptedMicroGCompat
    );
    assert_eq!(
        microg.check_signer(GMS_PACKAGE, OFFICIAL_SIGNER),
        SignerDecision::AcceptedOfficial
    );
    assert_eq!(
        microg.check_signer(GMS_PACKAGE, UNKNOWN_SIGNER),
        SignerDecision::RejectedUnknownSigner
    );
    assert_eq!(
        microg.check_signer("com.example.other", MICROG_SIGNER),
        SignerDecision::RejectedNotGmsPackage
    );

    // Disabling the flag rejects the microG signer.
    let mut disabled = microg.clone();
    assert!(disabled.set_signature_compat(false));
    assert!(!disabled.signature_compat_enabled());
    assert_eq!(
        disabled.check_signer(GMS_PACKAGE, MICROG_SIGNER),
        SignerDecision::RejectedCompatDisabled
    );
    assert!(!disabled
        .check_signer(GMS_PACKAGE, MICROG_SIGNER)
        .is_accepted());

    // Official Google config can never enable signature compatibility, even
    // when the same microG signer is registered.
    let mut google = GmsPackageConfig::google().with_microg_signer(MICROG_SIGNER);
    assert!(!google.signature_compat_enabled());
    assert!(!google.set_signature_compat(true));
    assert!(!google.signature_compat_enabled());
    assert_eq!(
        google.check_signer(GMS_PACKAGE, MICROG_SIGNER),
        SignerDecision::RejectedCompatDisabled
    );
    assert!(!google
        .check_signer(GMS_PACKAGE, MICROG_SIGNER)
        .is_accepted());

    // Disabled shim rejects every signer.
    let mut shim = microg_shim();
    assert_eq!(
        shim.verify_signer(GMS_PACKAGE, MICROG_SIGNER),
        SignerDecision::AcceptedMicroGCompat
    );
    shim.set_enabled(false);
    assert_eq!(
        shim.verify_signer(GMS_PACKAGE, MICROG_SIGNER),
        SignerDecision::RejectedShimDisabled
    );
}

#[test]
fn package_alias_maps_canonical_gms_to_provider() {
    let microg = GmsPackageConfig::microg().with_provider_package("org.microg.gms");
    assert!(microg.is_gms_package(GMS_PACKAGE));
    assert!(microg.is_gms_package(MICROG_PACKAGE));
    assert!(!microg.is_gms_package("com.google.android.gsf"));
    assert_eq!(microg.alias_of(GMS_PACKAGE), Some(MICROG_PACKAGE));
    assert_eq!(microg.alias_of(MICROG_PACKAGE), Some(MICROG_PACKAGE));
    assert_eq!(microg.alias_of("com.example.app"), None);
    assert_eq!(microg.canonical_of(MICROG_PACKAGE), Some(GMS_PACKAGE));

    let google = GmsPackageConfig::google();
    assert_eq!(google.alias_of(GMS_PACKAGE), Some(GMS_PACKAGE));
    assert_eq!(google.alias_of(MICROG_PACKAGE), None);

    let shim = microg_shim();
    let intent = Intent::new()
        .with_package(GMS_PACKAGE)
        .with_component(GMS_PACKAGE, ".common.api.GoogleApiActivity");
    let rewritten = shim.rewrite_intent(&intent);
    assert_eq!(rewritten.package.as_deref(), Some(MICROG_PACKAGE));
    let component = rewritten.component.unwrap();
    assert_eq!(component.package, MICROG_PACKAGE);
    assert_eq!(
        component.class,
        "com.google.android.gms.common.api.GoogleApiActivity"
    );

    // Unrelated intents are untouched.
    let other = Intent::new().with_package("com.example.app");
    assert_eq!(shim.rewrite_intent(&other), other);
}

#[test]
fn account_manager_sign_in_sign_out_and_token_cache() {
    let mut accounts = AccountManagerState::new();
    assert!(!accounts.is_signed_in());
    assert_eq!(accounts.sign_in_state(), &SignInState::SignedOut);
    assert!(!accounts.sign_in("nobody@example.com"));
    assert!(!accounts.is_signed_in());

    assert!(accounts.add_account("alice@example.com"));
    assert!(!accounts.add_account("alice@example.com"));
    assert!(accounts.add_account("bob@example.com"));
    assert_eq!(accounts.account_count(), 2);
    assert_eq!(
        accounts
            .account("alice@example.com")
            .unwrap()
            .account_type,
        GMS_ACCOUNT_TYPE
    );

    assert!(accounts.sign_in("alice@example.com"));
    assert!(accounts.is_signed_in());
    assert_eq!(
        accounts.current_account_email(),
        Some("alice@example.com")
    );
    assert_eq!(accounts.current_account().unwrap().email, "alice@example.com");
    assert_eq!(
        accounts.sign_in_state(),
        &SignInState::SignedIn {
            account: "alice@example.com".to_string()
        }
    );

    // Token cache: store, read, expiry and invalidation.
    assert!(!accounts.store_token("ghost@example.com", "oauth2", "tok", None));
    assert!(accounts.store_token("alice@example.com", "oauth2", "tok-1", Some(2_000)));
    assert!(accounts.store_token(
        "alice@example.com",
        "oauth2:email",
        "tok-2",
        None
    ));
    assert_eq!(accounts.token_count(), 2);
    assert_eq!(
        accounts.cached_token("alice@example.com", "oauth2").unwrap().token,
        "tok-1"
    );
    assert!(accounts
        .valid_token("alice@example.com", "oauth2", 1_999)
        .is_some());
    assert!(accounts
        .valid_token("alice@example.com", "oauth2", 2_000)
        .is_none());
    assert!(accounts
        .valid_token("alice@example.com", "oauth2:email", u64::MAX)
        .is_some());
    assert!(accounts.invalidate_token("alice@example.com", "oauth2"));
    assert!(!accounts.invalidate_token("alice@example.com", "oauth2"));
    assert_eq!(accounts.token_count(), 1);

    // Sign-out clears the signed-in account's tokens and state.
    assert!(accounts.store_token("alice@example.com", "oauth2", "tok-3", None));
    assert!(accounts.sign_out());
    assert!(!accounts.is_signed_in());
    assert_eq!(accounts.token_count(), 0);
    assert!(!accounts.sign_out());

    // Removing the signed-in account also signs out.
    assert!(accounts.sign_in("alice@example.com"));
    assert!(accounts.sign_out());
    assert!(accounts.remove_account("bob@example.com"));
    assert!(!accounts.remove_account("bob@example.com"));
    assert_eq!(accounts.account_count(), 1);
}

#[test]
fn binder_endpoint_helpers_and_bind_gating() {
    let mut shim = microg_shim();

    let endpoint = endpoint_for(GmsApi::Location);
    assert_eq!(endpoint.api, GmsApi::Location);
    assert!(endpoint.interface.contains("IGoogleLocationManagerService"));
    assert!(endpoint.action.ends_with(".START"));
    assert_eq!(
        endpoint.component(MICROG_PACKAGE),
        format!("{}/{}", MICROG_PACKAGE, endpoint.component_class)
    );

    let handle = shim.bind_service(GmsApi::Location).unwrap();
    assert_eq!(handle, FIRST_BINDER_HANDLE);
    let bound = shim.bound_service(handle).unwrap();
    assert_eq!(bound.api, GmsApi::Location);
    assert_eq!(bound.component, endpoint.component(MICROG_PACKAGE));
    assert_eq!(shim.services.count(), 1);
    assert!(shim.unbind_service(handle));
    assert!(!shim.unbind_service(handle));
    assert!(shim.bound_service(handle).is_none());

    // Deterministic handles increment per binding.
    let a = shim.bind_service(GmsApi::Maps).unwrap();
    let b = shim.bind_service(GmsApi::Auth).unwrap();
    assert_eq!(a, FIRST_BINDER_HANDLE + 1);
    assert_eq!(b, FIRST_BINDER_HANDLE + 2);

    // Integrity endpoints can never be bound, even though a descriptor exists.
    let integrity = endpoint_for(GmsApi::PlayIntegrity);
    assert!(integrity.interface.contains("IPlayIntegrityService"));
    assert!(shim.bind_service(GmsApi::SafetyNet).is_none());
    assert!(shim.bind_service(GmsApi::PlayIntegrity).is_none());

    // Authenticated binding requires a signed-in account.
    shim.accounts.add_account("alice@example.com");
    assert!(shim.bind_authenticated_service(GmsApi::Auth).is_none());
    assert!(shim.accounts.sign_in("alice@example.com"));
    assert!(shim.bind_authenticated_service(GmsApi::Auth).is_some());
    assert!(shim
        .bind_authenticated_service(GmsApi::PlayIntegrity)
        .is_none());

    // Disabling the shim refuses every endpoint.
    let mut disabled = microg_shim();
    disabled.set_enabled(false);
    assert!(disabled.bind_service(GmsApi::Location).is_none());
}

#[test]
fn permissions_and_api_authorization() {
    let mut shim = microg_shim();
    let app = "com.example.app";

    // The provider itself gets signature-level GMS permissions; apps do not.
    assert!(shim.check_permission(MICROG_PACKAGE, PERMISSION_C2DM_RECEIVE));
    assert!(shim.check_permission(MICROG_PACKAGE, PERMISSION_READ_GSERVICES));
    assert!(!shim.check_permission(app, PERMISSION_C2DM_RECEIVE));
    assert!(!shim.check_permission(app, PERMISSION_ACCESS_FINE_LOCATION));

    // API authorization needs both capability and a matching permission.
    assert!(!shim.api_authorized(app, GmsApi::Location));
    shim.grant_permission(app, PERMISSION_ACCESS_COARSE_LOCATION);
    assert!(shim.check_api_permission(app, GmsApi::Location));
    assert!(shim.api_authorized(app, GmsApi::Location));
    assert!(shim.revoke_permission(app, PERMISSION_ACCESS_COARSE_LOCATION));
    assert!(!shim.api_authorized(app, GmsApi::Location));

    shim.grant_permission(app, PERMISSION_ACCESS_FINE_LOCATION);
    assert!(shim.api_authorized(app, GmsApi::Location));
    // Disabling the capability overrides the grant.
    shim.set_api_available(GmsApi::Location, false).unwrap();
    assert!(!shim.api_authorized(app, GmsApi::Location));

    // Maps requires INTERNET; GCM requires RECEIVE; Auth requires GET_ACCOUNTS.
    shim.grant_permission(app, PERMISSION_INTERNET);
    assert!(shim.api_authorized(app, GmsApi::Maps));
    assert!(!shim.api_authorized(app, GmsApi::Gcm));
    shim.grant_permission(app, PERMISSION_C2DM_RECEIVE);
    assert!(shim.api_authorized(app, GmsApi::Gcm));
    assert!(!shim.api_authorized(app, GmsApi::Auth));
    shim.grant_permission(app, "android.permission.GET_ACCOUNTS");
    assert!(shim.api_authorized(app, GmsApi::Auth));

    // Even with all permissions, integrity APIs stay unauthorized/unavailable.
    assert!(!shim.api_authorized(MICROG_PACKAGE, GmsApi::PlayIntegrity));
    assert!(!shim.api_authorized(app, GmsApi::SafetyNet));
}

#[test]
fn version_codes_and_alias_queries() {
    let shim = microg_shim();
    assert!(GMS_VERSION_CODE >= 12_451_000);
    assert!(!GMS_VERSION_NAME.is_empty());

    let gms = shim.version_for(GMS_PACKAGE).unwrap();
    assert_eq!(gms.package, GMS_PACKAGE);
    assert_eq!(gms.version_code, GMS_VERSION_CODE);
    assert_eq!(gms.version_name, GMS_VERSION_NAME);
    let via_provider = shim.version_for(MICROG_PACKAGE).unwrap();
    assert_eq!(via_provider, gms);

    let gsf = shim.version_for(GSF_PACKAGE).unwrap();
    assert_eq!(gsf.package, GSF_PACKAGE);
    assert_eq!(gsf.version_code, GSF_VERSION_CODE);
    assert_eq!(gsf.version_name, GSF_VERSION_NAME);

    assert!(shim.version_for("com.example.app").is_none());

    let mut disabled = shim.clone();
    disabled.set_enabled(false);
    assert!(disabled.version_for(GMS_PACKAGE).is_none());
}

#[test]
fn package_manager_resolve_uses_provider_alias() {
    let pm = {
        let mut pm = PackageManagerState::new();
        // Only the microG provider package is installed, under its own name.
        pm.install(
            PackageRecord::new(MICROG_PACKAGE, GMS_VERSION_CODE, GMS_VERSION_NAME)
                .with_label("microG Services")
                .with_system(true)
                .with_activity(
                    "com.google.android.gms.common.api.GoogleApiActivity",
                    true,
                    vec![IntentFilter::new()
                        .add_action(ACTION_MAIN)
                        .add_category(CATEGORY_LAUNCHER)
                        .add_category(CATEGORY_DEFAULT)],
                ),
        );
        pm
    };

    let shim = microg_shim();
    let intent = Intent::new()
        .with_action(ACTION_MAIN)
        .with_package(GMS_PACKAGE)
        .with_category(CATEGORY_LAUNCHER)
        .with_category(CATEGORY_DEFAULT);

    // Plain PackageManager cannot resolve the canonical GMS package...
    assert!(pm.resolve_activity(&intent).is_none());
    // ...but the shim rewrites the alias to the installed provider.
    let resolved = shim.resolve_activity(&pm, &intent).unwrap();
    assert_eq!(resolved.package, MICROG_PACKAGE);
    assert_eq!(
        resolved.class,
        "com.google.android.gms.common.api.GoogleApiActivity"
    );
    assert_eq!(resolved.component_name().flatten(), format!(
        "{}/com.google.android.gms.common.api.GoogleApiActivity",
        MICROG_PACKAGE
    ));

    // Explicit component targeted at the canonical GMS package is rewritten too.
    let explicit = Intent::new()
        .with_component(GMS_PACKAGE, "com.google.android.gms.common.api.GoogleApiActivity");
    let resolved = shim
        .resolve_component(&pm, &explicit, ComponentKind::Activity)
        .unwrap();
    assert_eq!(resolved.package, MICROG_PACKAGE);

    // Disabled shim leaves the intent untouched, so resolution fails here.
    let mut disabled = shim.clone();
    disabled.set_enabled(false);
    assert!(disabled.resolve_activity(&pm, &intent).is_none());

    // Official Google config resolves the canonical package directly.
    let mut official_pm = PackageManagerState::new();
    official_pm.install(
        PackageRecord::new(GMS_PACKAGE, GMS_VERSION_CODE, GMS_VERSION_NAME).with_activity(
            "com.google.android.gms.common.api.GoogleApiActivity",
            true,
            vec![IntentFilter::new()
                .add_action(ACTION_MAIN)
                .add_category(CATEGORY_LAUNCHER)
                .add_category(CATEGORY_DEFAULT)],
        ),
    );
    let official = GmsShim::google();
    let resolved = official
        .resolve_activity(&official_pm, &intent)
        .expect("official GMS resolution");
    assert_eq!(resolved.package, GMS_PACKAGE);

    // When the provider is absent but the canonical package exists, the shim
    // falls back to the original intent.
    let shim_microg = microg_shim();
    let resolved = shim_microg
        .resolve_activity(&official_pm, &intent)
        .expect("fallback resolution");
    assert_eq!(resolved.package, GMS_PACKAGE);
}
