// SPDX-License-Identifier: GPL-3.0-or-later
//! Unit tests for `minidex_runtime::intent_filter`: URI/deep-link parsing,
//! Android IntentFilter matching, and multi-component resolution.

use minidex_runtime::intent_filter::*;

fn view(uri: &str) -> Intent {
    Intent::view(Uri::parse(uri))
}

// ---------------------------------------------------------------------------
// URI and deep link parsing
// ---------------------------------------------------------------------------

#[test]
fn uri_parses_hierarchical_components_and_query() {
    let u = Uri::parse(
        "https://user:pass@Example.COM:8443/oauth/callback?code=abc%201&state=x+y&code=second#frag",
    );
    assert_eq!(u.raw(), "https://user:pass@Example.COM:8443/oauth/callback?code=abc%201&state=x+y&code=second#frag");
    assert_eq!(u.scheme(), Some("https"));
    assert_eq!(u.user_info(), Some("user:pass"));
    assert_eq!(u.host(), Some("example.com"));
    assert_eq!(u.port(), Some(8443));
    assert_eq!(u.port_or_default(), Some(8443));
    assert_eq!(u.path(), "/oauth/callback");
    assert_eq!(u.fragment(), Some("frag"));
    assert_eq!(u.query(), Some("code=abc%201&state=x+y&code=second"));
    assert_eq!(
        u.query_pairs(),
        vec![
            ("code".to_string(), "abc 1".to_string()),
            ("state".to_string(), "x y".to_string()),
            ("code".to_string(), "second".to_string()),
        ]
    );
    assert_eq!(u.query_param("code").as_deref(), Some("abc 1"));
    assert_eq!(u.query_param_all("code"), vec!["abc 1", "second"]);
    assert_eq!(u.query_param("state").as_deref(), Some("x y"));
    assert_eq!(u.query_param("missing"), None);
    assert!(!u.has_query_param("missing"));
    assert!(u.has_query_param("state"));
    assert_eq!(u.path_segments(), vec!["oauth", "callback"]);
    assert_eq!(u.deep_link().path, "/oauth/callback");
}

#[test]
fn uri_parses_custom_schemes_opaque_and_relative_forms() {
    let u = Uri::parse("myapp://oauth/callback");
    assert_eq!(u.scheme(), Some("myapp"));
    assert_eq!(u.host(), Some("oauth"));
    assert_eq!(u.path(), "/callback");

    let u = Uri::parse("myapp:/oauth2redirect");
    assert_eq!(u.scheme(), Some("myapp"));
    assert_eq!(u.host(), None);
    assert_eq!(u.path(), "/oauth2redirect");
    assert!(u.is_hierarchical());

    let u = Uri::parse("com.example.app:/oauth2redirect/example-provider?x=1");
    assert_eq!(u.scheme(), Some("com.example.app"));
    assert_eq!(u.path(), "/oauth2redirect/example-provider");
    assert_eq!(u.query_param("x").as_deref(), Some("1"));

    let u = Uri::parse("mailto:user@example.com");
    assert_eq!(u.scheme(), Some("mailto"));
    assert_eq!(u.host(), None);
    assert_eq!(u.path(), "");
    assert_eq!(u.opaque(), Some("user@example.com"));
    assert!(!u.is_hierarchical());

    let u = Uri::parse("tel:+62812");
    assert_eq!(u.scheme(), Some("tel"));
    assert_eq!(u.opaque(), Some("+62812"));

    // Protocol-relative authority without a scheme.
    let u = Uri::parse("//cdn.example.com/a.png");
    assert_eq!(u.scheme(), None);
    assert_eq!(u.host(), Some("cdn.example.com"));
    assert_eq!(u.path(), "/a.png");

    // An invalid scheme prefix is not treated as a scheme.
    let u = Uri::parse("1http://x/y");
    assert_eq!(u.scheme(), None);
}

#[test]
fn uri_handles_ipv6_ports_and_default_ports() {
    let u = Uri::parse("http://[::1]:8080/x");
    assert_eq!(u.host(), Some("::1"));
    assert_eq!(u.port(), Some(8080));
    assert_eq!(u.path(), "/x");

    let u = Uri::parse("https://example.com/");
    assert_eq!(u.port(), None);
    assert_eq!(u.port_or_default(), Some(443));
    let u = Uri::parse("http://example.com/");
    assert_eq!(u.port_or_default(), Some(80));
    let u = Uri::parse("myapp://example.com/");
    assert_eq!(u.port_or_default(), None);
}

#[test]
fn uri_percent_decodes_path_but_not_plus() {
    let u = Uri::parse("myapp://host/a%20b+c?q=a%2Fb");
    assert_eq!(u.path(), "/a b+c");
    assert_eq!(u.query_param("q").as_deref(), Some("a/b"));
}

#[test]
fn deep_link_exposes_scheme_host_path_and_query_map() {
    let dl = DeepLink::parse(
        "myapp://oauth/callback?code=abc&state=xyz&scope=a%20b&scope=second&empty=",
    );
    assert_eq!(dl.scheme.as_deref(), Some("myapp"));
    assert_eq!(dl.host.as_deref(), Some("oauth"));
    assert_eq!(dl.port, None);
    assert_eq!(dl.path, "/callback");
    assert_eq!(dl.fragment, None);
    assert_eq!(dl.authority().as_deref(), Some("oauth"));
    assert_eq!(dl.param("code"), Some("abc"));
    assert_eq!(dl.param("empty"), Some(""));
    assert_eq!(dl.param("missing"), None);
    assert_eq!(dl.params("scope"), vec!["a b", "second"]);
    assert!(dl.has_param("state"));
    let map = dl.to_map();
    assert_eq!(map["state"], vec!["xyz"]);
    assert_eq!(map["scope"], vec!["a b", "second"]);

    let dl = DeepLink::parse("https://example.com/p?x=1#top");
    assert_eq!(dl.fragment.as_deref(), Some("top"));
    assert_eq!(dl.param("x"), Some("1"));
}

// ---------------------------------------------------------------------------
// Action and category matching
// ---------------------------------------------------------------------------

#[test]
fn action_matching_requires_declared_action() {
    let filter = IntentFilter::new().with_action(ACTION_VIEW);

    let intent = Intent::new().with_action(ACTION_VIEW);
    assert!(filter.matches(&intent));

    let intent = Intent::new().with_action(ACTION_EDIT);
    assert_eq!(
        filter.match_intent(&intent),
        Err(MatchFailure::Action {
            expected: vec![ACTION_VIEW.to_string()],
            got: Some(ACTION_EDIT.to_string()),
        })
    );
}

#[test]
fn filter_without_actions_rejects_intent_with_action() {
    let filter = IntentFilter::new().with_category(CATEGORY_DEFAULT);
    let intent = Intent::new().with_action(ACTION_VIEW);
    assert!(matches!(
        filter.match_intent(&intent),
        Err(MatchFailure::Action { .. })
    ));
}

#[test]
fn intent_without_action_skips_action_check() {
    // Android's IntentFilter.match only checks the action when the intent has
    // one.
    let filter = IntentFilter::new().with_action(ACTION_VIEW);
    let intent = Intent::new();
    assert!(filter.matches(&intent));
}

#[test]
fn category_matching_is_subset_of_filter_categories() {
    let filter = IntentFilter::new()
        .with_action(ACTION_VIEW)
        .with_category(CATEGORY_DEFAULT)
        .with_category(CATEGORY_BROWSABLE)
        .with_category(CATEGORY_LAUNCHER);

    let intent = Intent::new()
        .with_action(ACTION_VIEW)
        .with_category(CATEGORY_BROWSABLE)
        .with_category(CATEGORY_DEFAULT);
    assert!(filter.matches(&intent));

    let intent = Intent::new()
        .with_action(ACTION_VIEW)
        .with_category(CATEGORY_BROWSABLE)
        .with_category(CATEGORY_HOME);
    assert_eq!(
        filter.match_intent(&intent),
        Err(MatchFailure::Category {
            missing: CATEGORY_HOME.to_string(),
        })
    );
}

#[test]
fn match_default_only_requires_default_category() {
    let filter = IntentFilter::new().with_action(ACTION_VIEW);
    let intent = Intent::new().with_action(ACTION_VIEW);
    // Without MATCH_DEFAULT_ONLY the category is not required.
    assert!(filter.match_intent_with_flags(&intent, 0).is_ok());
    assert_eq!(
        filter.match_intent_with_flags(&intent, MATCH_DEFAULT_ONLY),
        Err(MatchFailure::Category {
            missing: CATEGORY_DEFAULT.to_string(),
        })
    );

    let with_default = filter.with_category(CATEGORY_DEFAULT);
    assert!(with_default
        .match_intent_with_flags(&intent, MATCH_DEFAULT_ONLY)
        .is_ok());
}

// ---------------------------------------------------------------------------
// Data: scheme, host, port
// ---------------------------------------------------------------------------

#[test]
fn scheme_matching_is_case_insensitive_and_exact() {
    let filter = IntentFilter::new()
        .with_action(ACTION_VIEW)
        .with_scheme("https")
        .with_authority("example.com");

    assert!(filter.matches(&view("https://example.com/open")));
    assert!(filter.matches(&view("HTTPS://EXAMPLE.COM/open")));

    assert_eq!(
        filter.match_intent(&view("http://example.com/open")),
        Err(MatchFailure::Scheme {
            got: Some("http".to_string()),
            expected: vec!["https".to_string()],
        })
    );
}

#[test]
fn scheme_wildcard_matches_any_scheme() {
    let filter = IntentFilter::new()
        .with_action(ACTION_VIEW)
        .with_scheme("*")
        .with_authority("example.com");
    assert!(filter.matches(&view("https://example.com/x")));
    assert!(filter.matches(&view("myapp://example.com/x")));
    assert!(!filter.matches(&view("https://other.com/x")));
}

#[test]
fn host_matching_rejects_other_hosts_and_matches_case_insensitively() {
    let filter = IntentFilter::new()
        .with_action(ACTION_VIEW)
        .with_scheme("https")
        .with_authority("example.com");

    assert!(filter.matches(&view("https://example.com/x")));
    assert!(filter.matches(&view("https://EXAMPLE.com/x")));
    assert!(filter.matches(&view("https://user@example.com/x")));
    assert!(filter.matches(&view("https://example.com:8443/x")));

    assert_eq!(
        filter.match_intent(&view("https://evil.com/x")),
        Err(MatchFailure::Authority {
            host: Some("evil.com".to_string()),
            port: None,
        })
    );
}

#[test]
fn subdomain_wildcard_matches_subdomains_only() {
    let filter = IntentFilter::new()
        .with_action(ACTION_VIEW)
        .with_scheme("https")
        .with_authority("*.example.com");

    assert!(filter.matches(&view("https://www.example.com/x")));
    assert!(filter.matches(&view("https://a.b.example.com/x")));
    assert!(filter.matches(&view("https://WWW.Example.COM/x")));
    assert!(!filter.matches(&view("https://example.com/x")));
    assert!(!filter.matches(&view("https://badexample.com/x")));
}

#[test]
fn authority_port_matches_explicit_and_default_ports() {
    let https_filter = IntentFilter::new()
        .with_action(ACTION_VIEW)
        .with_scheme("https")
        .with_authority_port("example.com", Some(443));

    assert!(https_filter.matches(&view("https://example.com/x")));
    assert!(https_filter.matches(&view("https://example.com:443/x")));
    assert!(!https_filter.matches(&view("https://example.com:8443/x")));

    let http_filter = IntentFilter::new()
        .with_action(ACTION_VIEW)
        .with_scheme("http")
        .with_authority_port("example.com", Some(80));
    assert!(http_filter.matches(&view("http://example.com/x")));
    assert!(http_filter.matches(&view("http://example.com:80/x")));
    assert!(!http_filter.matches(&view("http://example.com:8080/x")));
}

#[test]
fn filter_without_host_matches_any_host_for_the_scheme() {
    let filter = IntentFilter::new()
        .with_action(ACTION_VIEW)
        .with_scheme("https");
    assert!(filter.matches(&view("https://any.example.org/x")));
    assert!(!filter.matches(&view("http://any.example.org/x")));
}

// ---------------------------------------------------------------------------
// Data: path, pathPrefix, pathPattern
// ---------------------------------------------------------------------------

#[test]
fn path_literal_requires_exact_path() {
    let filter = IntentFilter::new()
        .with_action(ACTION_VIEW)
        .with_scheme("https")
        .with_authority("example.com")
        .with_path("/oauth/callback");

    assert!(filter.matches(&view("https://example.com/oauth/callback?code=1")));
    assert!(!filter.matches(&view("https://example.com/oauth/callback/extra")));
    assert!(!filter.matches(&view("https://example.com/oauth/callback/")));
    assert!(!filter.matches(&view("https://example.com/oauth/other")));
    assert!(matches!(
        filter.match_intent(&view("https://example.com/oauth/other")),
        Err(MatchFailure::Path { .. })
    ));
    // Query strings are not part of the matched path.
    assert_eq!(
        Uri::parse("https://example.com/oauth/callback?code=1").path(),
        "/oauth/callback"
    );
}

#[test]
fn path_prefix_matches_prefix_and_root() {
    let filter = IntentFilter::new()
        .with_action(ACTION_VIEW)
        .with_scheme("https")
        .with_authority("example.com")
        .with_path_prefix("/products/");

    assert!(filter.matches(&view("https://example.com/products/123")));
    assert!(filter.matches(&view("https://example.com/products/")));
    assert!(filter.matches(&view("https://example.com/products/a/b/c")));
    assert!(!filter.matches(&view("https://example.com/product/123")));
    assert!(!filter.matches(&view("https://example.com/products")));
}

#[test]
fn path_pattern_supports_wildcards_and_regex_lite() {
    let html = IntentFilter::new()
        .with_action(ACTION_VIEW)
        .with_scheme("https")
        .with_authority("example.com")
        .with_path_pattern(".*\\.html");
    assert!(html.matches(&view("https://example.com/docs/page.html")));
    assert!(html.matches(&view("https://example.com/.html")));
    assert!(!html.matches(&view("https://example.com/docs/page.htm")));

    let items = IntentFilter::new()
        .with_action(ACTION_VIEW)
        .with_scheme("https")
        .with_authority("example.com")
        .with_path_pattern("/items/[0-9]+");
    assert!(items.matches(&view("https://example.com/items/42")));
    assert!(!items.matches(&view("https://example.com/items/")));
    assert!(!items.matches(&view("https://example.com/items/4a")));

    let any = IntentFilter::new()
        .with_action(ACTION_VIEW)
        .with_scheme("https")
        .with_authority("example.com")
        .with_path_pattern(".*");
    assert!(any.matches(&view("https://example.com")));
    assert!(any.matches(&view("https://example.com/anything/at/all")));

    let single = IntentFilter::new()
        .with_action(ACTION_VIEW)
        .with_scheme("https")
        .with_authority("example.com")
        .with_path_pattern("/users/./profile");
    assert!(single.matches(&view("https://example.com/users/a/profile")));
    assert!(!single.matches(&view("https://example.com/users/ab/profile")));

    let optional = IntentFilter::new()
        .with_action(ACTION_VIEW)
        .with_scheme("https")
        .with_authority("example.com")
        .with_path_pattern("/colou?r");
    assert!(optional.matches(&view("https://example.com/color")));
    assert!(optional.matches(&view("https://example.com/colour")));
    assert!(!optional.matches(&view("https://example.com/colouur")));
}

#[test]
fn path_matching_is_case_sensitive() {
    let filter = IntentFilter::new()
        .with_action(ACTION_VIEW)
        .with_scheme("https")
        .with_authority("example.com")
        .with_path_prefix("/Products/");
    assert!(filter.matches(&view("https://example.com/Products/1")));
    assert!(!filter.matches(&view("https://example.com/products/1")));
}

#[test]
fn multiple_path_entries_are_ored() {
    let filter = IntentFilter::new()
        .with_action(ACTION_VIEW)
        .with_scheme("https")
        .with_authority("example.com")
        .with_path("/a")
        .with_path_prefix("/b/")
        .with_path_pattern("/c/[0-9]+");

    assert!(filter.matches(&view("https://example.com/a")));
    assert!(filter.matches(&view("https://example.com/b/x")));
    assert!(filter.matches(&view("https://example.com/c/12")));
    assert!(!filter.matches(&view("https://example.com/d")));
}

// ---------------------------------------------------------------------------
// Data: MIME types
// ---------------------------------------------------------------------------

#[test]
fn mime_type_wildcards_match_type_and_subtype() {
    let images = IntentFilter::new()
        .with_action(ACTION_VIEW)
        .with_mime_type("image/*");

    let uri = Uri::parse("content://media/external/images/1");
    assert!(images.matches(&Intent::new().with_action(ACTION_VIEW).with_data_and_type(uri.clone(), "image/png")));
    assert!(images.matches(&Intent::new().with_action(ACTION_VIEW).with_data_and_type(uri.clone(), "IMAGE/JPEG")));
    assert!(!images.matches(&Intent::new().with_action(ACTION_VIEW).with_data_and_type(uri.clone(), "audio/mpeg")));
    // A filter that declares a MIME type does not match an untyped intent.
    assert_eq!(
        images.match_intent(&Intent::new().with_action(ACTION_VIEW).with_data(uri)),
        Err(MatchFailure::MimeType {
            intent: None,
            expected: vec!["image/*".to_string()],
        })
    );

    let any = IntentFilter::new()
        .with_action(ACTION_VIEW)
        .with_mime_type("*/*");
    assert!(any.matches(&Intent::new().with_action(ACTION_VIEW).with_type("application/json")));
    assert!(any.matches(&Intent::new().with_action(ACTION_VIEW).with_type("image/webp")));
}

#[test]
fn mime_type_exact_match_is_case_insensitive_and_ignores_parameters() {
    let pdf = IntentFilter::new()
        .with_action(ACTION_VIEW)
        .with_mime_type("application/pdf");

    assert!(pdf.matches(&Intent::new().with_action(ACTION_VIEW).with_type("application/pdf")));
    assert!(pdf.matches(&Intent::new().with_action(ACTION_VIEW).with_type("Application/PDF")));
    assert!(pdf.matches(&Intent::new().with_action(ACTION_VIEW).with_type("application/pdf; charset=binary")));
    assert!(!pdf.matches(&Intent::new().with_action(ACTION_VIEW).with_type("text/plain")));
}

#[test]
fn mime_type_combines_with_scheme_and_authority() {
    let filter = IntentFilter::new()
        .with_action(ACTION_VIEW)
        .with_scheme("content")
        .with_mime_type("image/*");

    let content_uri = Uri::parse("content://media/external/images/1");
    assert!(filter.matches(
        &Intent::new()
            .with_action(ACTION_VIEW)
            .with_data_and_type(content_uri, "image/png")
    ));

    let https_uri = Uri::parse("https://example.com/image.png");
    assert_eq!(
        filter.match_intent(
            &Intent::new()
                .with_action(ACTION_VIEW)
                .with_data_and_type(https_uri, "image/png")
        ),
        Err(MatchFailure::Scheme {
            got: Some("https".to_string()),
            expected: vec!["content".to_string()],
        })
    );
}

#[test]
fn filter_with_only_mime_type_ignores_scheme_but_requires_type() {
    let filter = IntentFilter::new()
        .with_action(ACTION_VIEW)
        .with_mime_type("text/plain");

    let uri = Uri::parse("https://example.com/note.txt");
    assert!(filter.matches(
        &Intent::new()
            .with_action(ACTION_VIEW)
            .with_data_and_type(uri.clone(), "text/plain")
    ));
    assert!(!filter.matches(&Intent::new().with_action(ACTION_VIEW).with_data(uri)));
}

// ---------------------------------------------------------------------------
// Data combinations and empty-data rules
// ---------------------------------------------------------------------------

#[test]
fn multiple_data_elements_are_ored_per_component() {
    let filter = IntentFilter::new()
        .with_action(ACTION_VIEW)
        .with_scheme("http")
        .with_scheme("https")
        .with_authority("a.example.com")
        .with_authority("b.example.com")
        .with_path("/one")
        .with_path_prefix("/two/");

    assert!(filter.matches(&view("http://a.example.com/one")));
    assert!(filter.matches(&view("https://b.example.com/two/x")));
    // Like Android, schemes, authorities and paths are independent sets.
    assert!(filter.matches(&view("https://a.example.com/two/x")));
    assert!(!filter.matches(&view("https://c.example.com/one")));
    assert!(!filter.matches(&view("https://a.example.com/three")));
}

#[test]
fn data_declarations_must_agree_between_intent_and_filter() {
    let action_only = IntentFilter::new().with_action(ACTION_VIEW);
    let with_data = IntentFilter::new()
        .with_action(ACTION_VIEW)
        .with_scheme("https");

    // Intent has data, filter declares none.
    assert_eq!(
        action_only.match_intent(&view("https://example.com/")),
        Err(MatchFailure::Data)
    );
    // Filter declares data, intent has none.
    assert_eq!(
        with_data.match_intent(&Intent::new().with_action(ACTION_VIEW)),
        Err(MatchFailure::Data)
    );
    // Both without data.
    assert!(action_only.matches(&Intent::new().with_action(ACTION_VIEW)));
}

#[test]
fn data_match_specificity_scores_follow_aosp_buckets() {
    let base = IntentFilter::new().with_action(ACTION_VIEW);

    let scheme_only = base.clone().with_scheme("https");
    let m = scheme_only.match_intent(&view("https://example.com/x")).unwrap();
    assert_eq!(m.category, MatchCategory::Scheme);

    let host = scheme_only.clone().with_authority("example.com");
    let m = host.match_intent(&view("https://example.com/x")).unwrap();
    assert_eq!(m.category, MatchCategory::Host);

    let port = scheme_only
        .clone()
        .with_authority_port("example.com", Some(443));
    let m = port.match_intent(&view("https://example.com/x")).unwrap();
    assert_eq!(m.category, MatchCategory::Port);

    let path = host.clone().with_path_prefix("/x");
    let m = path.match_intent(&view("https://example.com/x")).unwrap();
    assert_eq!(m.category, MatchCategory::Path);

    let typed = path.clone().with_mime_type("text/html");
    let m = typed
        .match_intent(
            &Intent::new()
                .with_action(ACTION_VIEW)
                .with_data_and_type(Uri::parse("https://example.com/x"), "text/html"),
        )
        .unwrap();
    assert_eq!(m.category, MatchCategory::Type);
    assert!(m.score > path.match_intent(&view("https://example.com/x")).unwrap().score);

    let empty = base.match_intent(&Intent::new().with_action(ACTION_VIEW)).unwrap();
    assert_eq!(empty.category, MatchCategory::Empty);
    assert_eq!(empty.score, MATCH_ADJUSTMENT_NORMAL);
}

// ---------------------------------------------------------------------------
// Common deep link patterns
// ---------------------------------------------------------------------------

#[test]
fn oauth_redirect_with_custom_scheme_and_query_params() {
    let filter = IntentFilter::new()
        .with_action(ACTION_VIEW)
        .with_category(CATEGORY_DEFAULT)
        .with_category(CATEGORY_BROWSABLE)
        .with_scheme("myapp")
        .with_authority("oauth")
        .with_path_prefix("/callback");

    let components = vec![ComponentInfo::from_manifest(
        "com.example.app",
        ".OAuthActivity",
        ComponentKind::Activity,
        None,
        None,
        vec![filter],
    )];
    let resolver = Resolver::new(&components);
    let caller = Caller::new("com.example.app");

    let resolved = resolver
        .resolve_deep_link(&Uri::parse("myapp://oauth/callback?code=abc123&state=xyz"), &caller)
        .unwrap();
    assert_eq!(resolved.component.class, "com.example.app.OAuthActivity");
    assert_eq!(resolved.kind, ComponentKind::Activity);
    assert_eq!(resolved.filter_index, Some(0));

    let dl = DeepLink::parse("myapp://oauth/callback?code=abc123&state=xyz");
    assert_eq!(dl.param("code"), Some("abc123"));
    assert_eq!(dl.param("state"), Some("xyz"));

    // Wrong host, path or scheme do not resolve.
    assert_eq!(
        resolver.resolve_deep_link(&Uri::parse("myapp://other/callback"), &caller),
        Err(ResolveError::NoMatch)
    );
    assert_eq!(
        resolver.resolve_deep_link(&Uri::parse("myapp://oauth/other"), &caller),
        Err(ResolveError::NoMatch)
    );
    assert_eq!(
        resolver.resolve_deep_link(&Uri::parse("other://oauth/callback"), &caller),
        Err(ResolveError::NoMatch)
    );
}

#[test]
fn oauth_redirect_without_host_uses_scheme_and_path() {
    // Native apps often register "com.example.app:/oauth2redirect".
    let filter = IntentFilter::new()
        .with_action(ACTION_VIEW)
        .with_category(CATEGORY_DEFAULT)
        .with_category(CATEGORY_BROWSABLE)
        .with_scheme("com.example.app")
        .with_path_prefix("/oauth2redirect");

    let components = vec![ComponentInfo::from_manifest(
        "com.example.app",
        ".RedirectActivity",
        ComponentKind::Activity,
        None,
        None,
        vec![filter],
    )];
    let resolver = Resolver::new(&components);
    let caller = Caller::new("com.example.app");

    let uri = Uri::parse("com.example.app:/oauth2redirect/hosted?code=xyz");
    let resolved = resolver.resolve_deep_link(&uri, &caller).unwrap();
    assert_eq!(resolved.component.class, "com.example.app.RedirectActivity");
    assert_eq!(uri.query_param("code").as_deref(), Some("xyz"));
    assert!(resolver
        .resolve_deep_link(&Uri::parse("com.example.app:/oauth2redirect"), &caller)
        .is_ok());
    assert_eq!(
        resolver.resolve_deep_link(&Uri::parse("com.example.app:/other"), &caller),
        Err(ResolveError::NoMatch)
    );
}

#[test]
fn https_app_links_with_auto_verify_and_wildcard_subdomain() {
    let filter = IntentFilter::new()
        .with_action(ACTION_VIEW)
        .with_category(CATEGORY_DEFAULT)
        .with_category(CATEGORY_BROWSABLE)
        .with_scheme("https")
        .with_authority_port("app.example.com", Some(443))
        .with_authority_port("*.example.com", Some(443))
        .with_path_prefix("/products/")
        .with_priority(10)
        .with_auto_verify(true);

    let components = vec![ComponentInfo::from_manifest(
        "com.example.shop",
        ".ProductActivity",
        ComponentKind::Activity,
        None,
        None,
        vec![filter],
    )];
    let resolver = Resolver::new(&components);
    let caller = Caller::new("com.example.other");

    let resolved = resolver
        .resolve_deep_link(
            &Uri::parse("https://app.example.com/products/123?utm_source=mail&utm_source=push"),
            &caller,
        )
        .unwrap();
    assert!(resolved.auto_verify);
    assert_eq!(resolved.priority, 10);
    assert_eq!(resolved.category, MatchCategory::Path);
    let link = DeepLink::parse("https://app.example.com/products/123?utm_source=mail&utm_source=push");
    assert_eq!(link.params("utm_source"), vec!["mail", "push"]);

    // Wildcard subdomain authority and default-port normalization.
    assert!(resolver
        .resolve_deep_link(&Uri::parse("https://www.example.com/products/9"), &caller)
        .is_ok());
    assert!(resolver
        .resolve_deep_link(&Uri::parse("https://app.example.com:443/products/9"), &caller)
        .is_ok());
    assert!(resolver
        .resolve_deep_link(&Uri::parse("https://app.example.com:8443/products/9"), &caller)
        .is_err());

    // Non-matching link shapes.
    assert_eq!(
        resolver.resolve_deep_link(&Uri::parse("https://app.example.com/cart"), &caller),
        Err(ResolveError::NoMatch)
    );
    assert_eq!(
        resolver.resolve_deep_link(&Uri::parse("http://app.example.com/products/123"), &caller),
        Err(ResolveError::NoMatch)
    );
    assert_eq!(
        resolver.resolve_deep_link(&Uri::parse("https://example.com/products/123"), &caller),
        Err(ResolveError::NoMatch)
    );
}

#[test]
fn custom_schemes_tel_and_mailto_match_by_scheme() {
    let dialer = ComponentInfo::from_manifest(
        "com.example.dialer",
        ".DialActivity",
        ComponentKind::Activity,
        None,
        None,
        vec![IntentFilter::new()
            .with_action(ACTION_VIEW)
            .with_category(CATEGORY_DEFAULT)
            .with_category(CATEGORY_BROWSABLE)
            .with_scheme("tel")],
    );
    let mailer = ComponentInfo::from_manifest(
        "com.example.mail",
        ".ComposeActivity",
        ComponentKind::Activity,
        None,
        None,
        vec![IntentFilter::new()
            .with_action(ACTION_SENDTO)
            .with_category(CATEGORY_DEFAULT)
            .with_scheme("mailto")],
    );
    let components = vec![dialer, mailer];
    let resolver = Resolver::new(&components);
    let caller = Caller::new("com.example.other");

    let resolved = resolver
        .resolve_deep_link(&Uri::parse("tel:+628123456789"), &caller)
        .unwrap();
    assert_eq!(resolved.component.class, "com.example.dialer.DialActivity");

    // SENDTO is not ACTION_VIEW, so the mail filter is not a deep link.
    assert_eq!(
        resolver.resolve_deep_link(&Uri::parse("mailto:user@example.com"), &caller),
        Err(ResolveError::NoMatch)
    );
    let send = Intent::new()
        .with_action(ACTION_SENDTO)
        .with_data(Uri::parse("mailto:user@example.com"))
        .with_category(CATEGORY_DEFAULT);
    let resolved = resolver.resolve_activity(&send, &caller).unwrap();
    assert_eq!(resolved.component.class, "com.example.mail.ComposeActivity");
}

// ---------------------------------------------------------------------------
// Multiple filters, priority, autoVerify, best/all resolution
// ---------------------------------------------------------------------------

fn https_link_components() -> Vec<ComponentInfo> {
    let link_filter = |priority: i32, auto_verify: bool| {
        IntentFilter::new()
            .with_action(ACTION_VIEW)
            .with_category(CATEGORY_DEFAULT)
            .with_category(CATEGORY_BROWSABLE)
            .with_scheme("https")
            .with_authority("example.com")
            .with_path_prefix("/link/")
            .with_priority(priority)
            .with_auto_verify(auto_verify)
    };

    vec![
        ComponentInfo::from_manifest(
            "com.example.alpha",
            ".LinkActivity",
            ComponentKind::Activity,
            None,
            None,
            vec![link_filter(0, false)],
        ),
        ComponentInfo::from_manifest(
            "com.example.beta",
            ".LinkActivity",
            ComponentKind::Activity,
            None,
            None,
            vec![link_filter(10, false)],
        ),
        ComponentInfo::from_manifest(
            "com.example.gamma",
            ".LinkActivity",
            ComponentKind::Activity,
            None,
            None,
            vec![
                IntentFilter::new()
                    .with_action(ACTION_VIEW)
                    .with_category(CATEGORY_DEFAULT)
                    .with_category(CATEGORY_BROWSABLE)
                    .with_scheme("http")
                    .with_authority("example.com")
                    .with_path_prefix("/link/")
                    .with_priority(-1),
                link_filter(5, false),
            ],
        ),
    ]
}

#[test]
fn priority_orders_best_and_all_resolutions() {
    let components = https_link_components();
    let resolver = Resolver::new(&components);
    let caller = Caller::new("com.example.other");
    let link = Uri::parse("https://example.com/link/42");

    let all = resolver.resolve_all_deep_links(&link, &caller);
    let order: Vec<&str> = all
        .iter()
        .map(|r| r.component.package.as_str())
        .collect();
    assert_eq!(
        order,
        vec!["com.example.beta", "com.example.gamma", "com.example.alpha"]
    );
    assert_eq!(all[0].priority, 10);
    assert_eq!(all[1].priority, 5);
    assert_eq!(all[1].filter_index, Some(1));
    assert_eq!(all[2].priority, 0);

    let best = resolver.resolve_deep_link(&link, &caller).unwrap();
    assert_eq!(best.component.package, "com.example.beta");
    assert_eq!(best.component.class, "com.example.beta.LinkActivity");

    // The same component handles http at a lower priority; its index 0 wins.
    let all_http = resolver.resolve_all_deep_links(&Uri::parse("http://example.com/link/42"), &caller);
    assert_eq!(all_http.len(), 1);
    assert_eq!(all_http[0].component.package, "com.example.gamma");
    assert_eq!(all_http[0].filter_index, Some(0));
    assert_eq!(all_http[0].priority, -1);
}

#[test]
fn multiple_filters_on_one_component_resolve_to_single_entry() {
    let components = vec![ComponentInfo::from_manifest(
        "com.example.app",
        ".HandleActivity",
        ComponentKind::Activity,
        None,
        None,
        vec![
            IntentFilter::new()
                .with_action(ACTION_VIEW)
                .with_category(CATEGORY_DEFAULT)
                .with_category(CATEGORY_BROWSABLE)
                .with_scheme("myapp")
                .with_authority("open"),
            IntentFilter::new()
                .with_action(ACTION_VIEW)
                .with_category(CATEGORY_DEFAULT)
                .with_category(CATEGORY_BROWSABLE)
                .with_scheme("https")
                .with_authority("example.com")
                .with_path("/x"),
        ],
    )];
    let resolver = Resolver::new(&components);
    let caller = Caller::new("com.example.other");

    let all = resolver.resolve_all_deep_links(&Uri::parse("https://example.com/x"), &caller);
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].filter_index, Some(1));

    let best = resolver.resolve_deep_link(&Uri::parse("myapp://open"), &caller).unwrap();
    assert_eq!(best.filter_index, Some(0));
}

#[test]
fn auto_verify_breaks_priority_ties() {
    let make = |pkg: &str, auto_verify: bool| {
        ComponentInfo::from_manifest(
            pkg,
            ".LinkActivity",
            ComponentKind::Activity,
            None,
            None,
            vec![IntentFilter::new()
                .with_action(ACTION_VIEW)
                .with_category(CATEGORY_DEFAULT)
                .with_category(CATEGORY_BROWSABLE)
                .with_scheme("https")
                .with_authority("example.com")
                .with_path_prefix("/open")
                .with_priority(0)
                .with_auto_verify(auto_verify)],
        )
    };
    let components = vec![make("com.example.plain", false), make("com.example.verified", true)];
    let resolver = Resolver::new(&components);
    let caller = Caller::new("com.example.other");
    let link = Uri::parse("https://example.com/open?x=1");

    let best = resolver.resolve_deep_link(&link, &caller).unwrap();
    assert_eq!(best.component.package, "com.example.verified");
    assert!(best.auto_verify);

    let all = resolver.resolve_all_deep_links(&link, &caller);
    assert_eq!(all[0].component.package, "com.example.verified");
    assert_eq!(all[1].component.package, "com.example.plain");
    assert!(!all[1].auto_verify);
}

#[test]
fn match_score_helper_maps_failures_to_aosp_codes() {
    let filter = IntentFilter::new()
        .with_action(ACTION_VIEW)
        .with_category(CATEGORY_DEFAULT)
        .with_scheme("https")
        .with_authority("example.com")
        .with_path_prefix("/a");
    assert!(match_score(&filter, &view("https://example.com/a/b")) > 0);
    assert_eq!(
        match_score(&filter, &view("http://example.com/a/b")),
        NO_MATCH_DATA
    );
    assert_eq!(
        match_score(&filter, &Intent::new().with_action(ACTION_EDIT)),
        NO_MATCH_ACTION
    );
    assert_eq!(
        match_score(
            &filter,
            &Intent::new()
                .with_action(ACTION_VIEW)
                .with_data(Uri::parse("https://example.com/a"))
                .with_category(CATEGORY_HOME)
        ),
        NO_MATCH_CATEGORY
    );
    let mime_only = IntentFilter::new().with_action(ACTION_VIEW).with_mime_type("image/*");
    assert_eq!(
        match_score(&mime_only, &Intent::new().with_action(ACTION_VIEW).with_type("text/plain")),
        NO_MATCH_TYPE
    );
}

// ---------------------------------------------------------------------------
// Explicit component, flags, exported and permission checks
// ---------------------------------------------------------------------------

#[test]
fn explicit_component_bypasses_intent_filters() {
    let components = vec![ComponentInfo::from_manifest(
        "com.example.app",
        ".MainActivity",
        ComponentKind::Activity,
        Some(true),
        None,
        vec![],
    )];
    let resolver = Resolver::new(&components);
    let caller = Caller::new("com.example.other");
    let target = ComponentName::new("com.example.app", ".MainActivity");
    assert_eq!(target.class, "com.example.app.MainActivity");
    assert_eq!(ComponentName::parse("com.example.app/.MainActivity"), target);
    assert_eq!(target.flatten(), "com.example.app/com.example.app.MainActivity");
    assert!(target.matches(&ComponentName::parse("com.example.app/.MainActivity")));
    assert!(!target.matches(&ComponentName::parse("com.example.app/.OtherActivity")));

    let intent = Intent::new()
        .with_action(ACTION_VIEW)
        .with_data(Uri::parse("https://example.com/anything"))
        .with_component(target.clone());
    let resolved = resolver.resolve_activity(&intent, &caller).unwrap();
    assert_eq!(resolved.component, target);
    assert_eq!(resolved.filter_index, None);
    assert_eq!(resolved.score, 0);

    // Explicit start does not require CATEGORY_DEFAULT.
    let intent = Intent::new().with_component(target);
    assert!(resolver.resolve_activity(&intent, &caller).is_ok());

    let missing = Intent::new().with_component(ComponentName::new("com.example.app", ".Missing"));
    assert_eq!(
        resolver.resolve_activity(&missing, &caller),
        Err(ResolveError::ComponentNotFound(ComponentName::new(
            "com.example.app",
            ".Missing"
        )))
    );
}

#[test]
fn explicit_component_ignores_package_restriction() {
    let components = vec![ComponentInfo::from_manifest(
        "com.example.app",
        ".MainActivity",
        ComponentKind::Activity,
        Some(true),
        None,
        vec![],
    )];
    let resolver = Resolver::new(&components);
    let caller = Caller::new("com.example.other");
    let intent = Intent::new()
        .with_component(ComponentName::new("com.example.app", ".MainActivity"))
        .with_package("com.example.someoneelse");
    assert!(resolver.resolve_activity(&intent, &caller).is_ok());
}

#[test]
fn explicit_component_checks_exported_and_permission() {
    let locked = ComponentInfo::from_manifest(
        "com.example.app",
        ".LockedActivity",
        ComponentKind::Activity,
        Some(false),
        None,
        vec![],
    );
    let guarded = ComponentInfo::from_manifest(
        "com.example.app",
        ".GuardedActivity",
        ComponentKind::Activity,
        Some(true),
        Some("com.example.permission.ACCESS"),
        vec![],
    );
    let components = vec![locked, guarded];
    let resolver = Resolver::new(&components);
    let foreign = Caller::new("com.example.other");
    let owner = Caller::new("com.example.app");

    let locked_intent =
        Intent::new().with_component(ComponentName::new("com.example.app", ".LockedActivity"));
    assert_eq!(
        resolver.resolve_activity(&locked_intent, &foreign),
        Err(ResolveError::NotExported(ComponentName::new(
            "com.example.app",
            ".LockedActivity"
        )))
    );
    assert!(resolver.resolve_activity(&locked_intent, &owner).is_ok());

    let guarded_intent =
        Intent::new().with_component(ComponentName::new("com.example.app", ".GuardedActivity"));
    assert_eq!(
        resolver.resolve_activity(&guarded_intent, &foreign),
        Err(ResolveError::MissingPermission {
            component: ComponentName::new("com.example.app", ".GuardedActivity"),
            permission: "com.example.permission.ACCESS".to_string(),
        })
    );
    assert!(resolver
        .resolve_activity(&guarded_intent, &foreign.clone().with_permission("com.example.permission.ACCESS"))
        .is_ok());
    // Same-package callers do not need the component permission.
    assert!(resolver.resolve_activity(&guarded_intent, &owner).is_ok());
}

#[test]
fn implicit_resolution_honors_exported_and_permission() {
    let filter = || {
        IntentFilter::new()
            .with_action(ACTION_VIEW)
            .with_category(CATEGORY_DEFAULT)
            .with_category(CATEGORY_BROWSABLE)
            .with_scheme("https")
            .with_authority("example.com")
    };
    let private = ComponentInfo::from_manifest(
        "com.example.private",
        ".PrivateActivity",
        ComponentKind::Activity,
        Some(false),
        None,
        vec![filter()],
    );
    let guarded = ComponentInfo::from_manifest(
        "com.example.guarded",
        ".GuardedActivity",
        ComponentKind::Activity,
        Some(true),
        Some("com.example.permission.ACCESS"),
        vec![filter()],
    );
    let components = vec![private, guarded];
    let resolver = Resolver::new(&components);
    let link = Uri::parse("https://example.com/open");

    // A component in the caller's own package can still be resolved even
    // when it is not exported.
    let owner = Caller::new("com.example.private");
    let own = resolver.resolve_deep_link(&link, &owner).unwrap();
    assert_eq!(own.component.package, "com.example.private");

    // Other callers cannot see the non-exported component, and get a
    // permission error for the guarded one when they lack the permission.
    let foreign = Caller::new("com.example.other");
    assert_eq!(
        resolver.resolve_deep_link(&link, &foreign),
        Err(ResolveError::MissingPermission {
            component: ComponentName::new("com.example.guarded", ".GuardedActivity"),
            permission: "com.example.permission.ACCESS".to_string(),
        })
    );
    assert!(resolver.resolve_all_deep_links(&link, &foreign).is_empty());

    let granted = foreign.with_permission("com.example.permission.ACCESS");
    let resolved = resolver.resolve_deep_link(&link, &granted).unwrap();
    assert_eq!(resolved.component.package, "com.example.guarded");
}

#[test]
fn exported_defaults_follow_android_manifest_rules() {
    let filter = IntentFilter::new()
        .with_action(ACTION_VIEW)
        .with_category(CATEGORY_DEFAULT)
        .with_scheme("https")
        .with_authority("example.com");

    let with_filters = ComponentInfo::from_manifest(
        "com.example.app",
        ".DefaultExported",
        ComponentKind::Activity,
        None,
        None,
        vec![filter.clone()],
    );
    assert!(with_filters.exported);

    let without_filters = ComponentInfo::from_manifest(
        "com.example.app",
        ".DefaultPrivate",
        ComponentKind::Activity,
        None,
        None,
        vec![],
    );
    assert!(!without_filters.exported);

    let explicitly_private = ComponentInfo::from_manifest(
        "com.example.app",
        ".ExplicitPrivate",
        ComponentKind::Activity,
        Some(false),
        None,
        vec![filter],
    );
    assert!(!explicitly_private.exported);
}

#[test]
fn disabled_components_need_the_disabled_match_flag() {
    let filter = IntentFilter::new()
        .with_action(ACTION_VIEW)
        .with_category(CATEGORY_DEFAULT)
        .with_category(CATEGORY_BROWSABLE)
        .with_scheme("https")
        .with_authority("example.com");
    let components = vec![ComponentInfo::from_manifest(
        "com.example.disabled",
        ".OffActivity",
        ComponentKind::Activity,
        Some(true),
        None,
        vec![filter],
    )
    .with_enabled(false)];
    let resolver = Resolver::new(&components);
    let caller = Caller::new("com.example.other");
    let intent = Intent::browses(Uri::parse("https://example.com/x"));

    assert_eq!(
        resolver.resolve_deep_link(&Uri::parse("https://example.com/x"), &caller),
        Err(ResolveError::NoMatch)
    );
    assert!(resolver.resolve_all_deep_links(&Uri::parse("https://example.com/x"), &caller).is_empty());
    assert!(resolver
        .resolve(&intent, &caller, MATCH_DEFAULT_ONLY | MATCH_DISABLED_COMPONENTS)
        .is_ok());

    let explicit = Intent::new()
        .with_component(ComponentName::new("com.example.disabled", ".OffActivity"));
    assert_eq!(
        resolver.resolve_activity(&explicit, &caller),
        Err(ResolveError::Disabled(ComponentName::new(
            "com.example.disabled",
            ".OffActivity"
        )))
    );
    assert!(resolver
        .resolve(&explicit, &caller, MATCH_DISABLED_COMPONENTS)
        .is_ok());
}

#[test]
fn resolve_activity_requires_default_category_but_resolve_flags_control_it() {
    let filter = IntentFilter::new()
        .with_action(ACTION_VIEW)
        .with_category(CATEGORY_BROWSABLE)
        .with_scheme("https")
        .with_authority("example.com");
    let components = vec![ComponentInfo::from_manifest(
        "com.example.app",
        ".NoDefaultActivity",
        ComponentKind::Activity,
        Some(true),
        None,
        vec![filter],
    )];
    let resolver = Resolver::new(&components);
    let caller = Caller::new("com.example.other");
    let intent = Intent::new()
        .with_action(ACTION_VIEW)
        .with_data(Uri::parse("https://example.com/x"))
        .with_category(CATEGORY_BROWSABLE);

    // Raw flag-less resolution matches (categories are a subset check).
    assert!(resolver.resolve(&intent, &caller, 0).is_ok());
    // startActivity-style resolution requires CATEGORY_DEFAULT.
    assert_eq!(
        resolver.resolve_activity(&intent, &caller),
        Err(ResolveError::NoMatch)
    );
    assert!(resolver
        .resolve_activity(&intent.clone().with_category(CATEGORY_DEFAULT), &caller)
        .is_err());
    // Adding DEFAULT to the intent does not help unless the filter declares it.
    assert!(resolver
        .resolve(&intent, &caller, MATCH_DEFAULT_ONLY)
        .is_err());
}

#[test]
fn package_restriction_narrows_implicit_resolution() {
    let make = |pkg: &str, priority: i32| {
        ComponentInfo::from_manifest(
            pkg,
            ".LinkActivity",
            ComponentKind::Activity,
            Some(true),
            None,
            vec![IntentFilter::new()
                .with_action(ACTION_VIEW)
                .with_category(CATEGORY_DEFAULT)
                .with_category(CATEGORY_BROWSABLE)
                .with_scheme("https")
                .with_authority("example.com")
                .with_priority(priority)],
        )
    };
    let components = vec![make("com.example.high", 10), make("com.example.low", 0)];
    let resolver = Resolver::new(&components);
    let caller = Caller::new("com.example.other");

    let restricted = Intent::browses(Uri::parse("https://example.com/x")).with_package("com.example.low");
    let resolved = resolver.resolve_activity(&restricted, &caller).unwrap();
    assert_eq!(resolved.component.package, "com.example.low");
    assert_eq!(
        resolver
            .resolve_all_activities(&restricted, &caller)
            .len(),
        1
    );
}

#[test]
fn resolver_filters_by_component_kind() {
    let filter = || {
        IntentFilter::new()
            .with_action(ACTION_VIEW)
            .with_category(CATEGORY_DEFAULT)
            .with_scheme("https")
            .with_authority("example.com")
    };
    let components = vec![
        ComponentInfo::from_manifest(
            "com.example.app",
            ".ViewService",
            ComponentKind::Service,
            Some(true),
            None,
            vec![filter()],
        ),
        ComponentInfo::from_manifest(
            "com.example.app",
            ".ViewActivity",
            ComponentKind::Activity,
            Some(true),
            None,
            vec![filter()],
        ),
    ];
    let resolver = Resolver::new(&components);
    let caller = Caller::new("com.example.other");
    let intent = Intent::new()
        .with_action(ACTION_VIEW)
        .with_data(Uri::parse("https://example.com/x"))
        .with_category(CATEGORY_DEFAULT);

    // General resolution sees both; activity resolution only the activity.
    assert_eq!(resolver.resolve_all(&intent, &caller, 0).len(), 2);
    let activity = resolver.resolve_activity(&intent, &caller).unwrap();
    assert_eq!(activity.component.class, "com.example.app.ViewActivity");
    assert_eq!(resolver.resolve_all_activities(&intent, &caller).len(), 1);
}

// ---------------------------------------------------------------------------
// Intent builder and flag handling
// ---------------------------------------------------------------------------

#[test]
fn intent_builder_follows_set_data_and_set_type_semantics() {
    let uri = Uri::parse("https://example.com/x");

    let intent = Intent::new().with_data(uri.clone());
    assert_eq!(intent.data, Some(uri.clone()));
    assert_eq!(intent.mime_type, None);

    let intent = intent.with_type("text/plain");
    assert_eq!(intent.mime_type.as_deref(), Some("text/plain"));
    assert_eq!(intent.data, None);

    let intent = intent.with_data_and_type(uri.clone(), "application/json");
    assert_eq!(intent.data, Some(uri));
    assert_eq!(intent.mime_type.as_deref(), Some("application/json"));

    let mut intent = Intent::new();
    intent.set_data(Uri::parse("myapp://x"));
    assert_eq!(intent.data_scheme(), Some("myapp"));
    assert_eq!(intent.data_host(), Some("x"));
    intent.set_type("image/png");
    assert_eq!(intent.data, None);
    assert!(intent.data_scheme().is_none());
}

#[test]
fn intent_flags_are_recorded_and_do_not_alter_filter_matching() {
    let filter = IntentFilter::new()
        .with_action(ACTION_VIEW)
        .with_category(CATEGORY_DEFAULT)
        .with_category(CATEGORY_BROWSABLE)
        .with_scheme("https")
        .with_authority("example.com");
    let components = vec![ComponentInfo::from_manifest(
        "com.example.app",
        ".LinkActivity",
        ComponentKind::Activity,
        Some(true),
        None,
        vec![filter],
    )];
    let resolver = Resolver::new(&components);
    let caller = Caller::new("com.example.other");

    let intent = Intent::browses(Uri::parse("https://example.com/x"))
        .with_flags(FLAG_ACTIVITY_NEW_TASK | FLAG_ACTIVITY_CLEAR_TOP);
    assert!(intent.has_flag(FLAG_ACTIVITY_NEW_TASK));
    assert!(intent.has_flag(FLAG_ACTIVITY_CLEAR_TOP));
    assert!(!intent.has_flag(FLAG_ACTIVITY_SINGLE_TOP));
    assert!(!intent.is_explicit());

    let mut intent = intent;
    intent.add_flags(FLAG_ACTIVITY_SINGLE_TOP);
    assert!(intent.has_flag(FLAG_ACTIVITY_SINGLE_TOP | FLAG_ACTIVITY_NEW_TASK));
    assert!(resolver.resolve_activity(&intent, &caller).is_ok());
}

#[test]
fn intent_view_and_browses_helpers() {
    let uri = Uri::parse("https://example.com/x");
    let view = Intent::view(uri.clone());
    assert_eq!(view.action.as_deref(), Some(ACTION_VIEW));
    assert_eq!(view.data, Some(uri.clone()));
    assert!(view.categories.is_empty());

    let browse = Intent::browses(uri.clone());
    assert_eq!(browse.action.as_deref(), Some(ACTION_VIEW));
    assert_eq!(browse.data, Some(uri));
    assert!(browse.categories.contains(CATEGORY_BROWSABLE));
    assert!(browse.categories.contains(CATEGORY_DEFAULT));
}

#[test]
fn check_component_access_is_callable_directly() {
    let private = ComponentInfo::new("com.example.app", ".Private", ComponentKind::Activity);
    assert_eq!(
        check_component_access(&private, &Caller::new("com.example.other")),
        Err(AccessError::NotExported)
    );
    assert!(check_component_access(&private, &Caller::new("com.example.app")).is_ok());

    let guarded = ComponentInfo::new("com.example.app", ".Guarded", ComponentKind::Activity)
        .with_exported(true)
        .with_permission("com.example.PERM");
    let caller = Caller::new("com.example.other");
    assert_eq!(
        check_component_access(&guarded, &caller),
        Err(AccessError::MissingPermission("com.example.PERM".to_string()))
    );
    assert!(check_component_access(&guarded, &caller.with_permission("com.example.PERM")).is_ok());
}

#[test]
fn authority_entry_parse_handles_host_and_port_forms() {
    let a = AuthorityEntry::parse("Example.COM:8443");
    assert_eq!(a.host, "example.com");
    assert_eq!(a.port, Some(8443));
    assert!(!a.wildcard);

    let a = AuthorityEntry::parse("*.Example.com");
    assert_eq!(a.host, "example.com");
    assert!(a.wildcard);
    assert_eq!(a.port, None);

    let a = AuthorityEntry::parse("[::1]:8080");
    assert_eq!(a.host, "::1");
    assert_eq!(a.port, Some(8080));
    assert!(a.matches("::1", Some(8080), Some("http")));
}

#[test]
fn filter_builders_deduplicate_entries() {
    let filter = IntentFilter::new()
        .with_action(ACTION_VIEW)
        .with_action(ACTION_VIEW)
        .with_category(CATEGORY_DEFAULT)
        .with_category(CATEGORY_DEFAULT)
        .with_scheme("HTTPS")
        .with_scheme("https")
        .with_mime_type("image/png")
        .with_mime_type("IMAGE/PNG");
    assert_eq!(filter.actions.len(), 1);
    assert_eq!(filter.categories.len(), 1);
    assert_eq!(filter.data_schemes, vec!["https".to_string()]);
    assert_eq!(filter.data_mime_types.len(), 1);
    assert!(filter.has_web_scheme());
    assert!(filter.has_data());
}
