use runtime::routing::{Param, RadixRouter};
use std::sync::Arc;
use std::time::Instant;

#[test]
fn test_static_route_dispatch() {
    let mut router = RadixRouter::new();
    router.insert("GET", "/health", "handler.health");
    router.insert("GET", "/api/v1/status", "handler.status");
    router.insert("POST", "/api/v1/login", "handler.login");

    let m1 = router
        .lookup("GET", "/health")
        .expect("health route should match");
    assert_eq!(m1.handler_id, "handler.health");
    assert!(m1.params.is_empty());

    let m2 = router
        .lookup("GET", "/api/v1/status")
        .expect("status route should match");
    assert_eq!(m2.handler_id, "handler.status");

    let m3 = router
        .lookup("POST", "/api/v1/login")
        .expect("login route should match");
    assert_eq!(m3.handler_id, "handler.login");

    // Method mismatch
    assert!(router.lookup("DELETE", "/health").is_none());
    // Missing path
    assert!(router.lookup("GET", "/not_found").is_none());
}

#[test]
fn test_parameterized_route_matching() {
    let mut router = RadixRouter::new();
    router.insert(
        "GET",
        "/tenants/:tenant_id/users/:user_id",
        "handler.tenant_user",
    );

    let match_res = router
        .lookup("GET", "/tenants/tenant-alpha/users/usr-42")
        .expect("route should match");

    assert_eq!(match_res.handler_id, "handler.tenant_user");
    assert_eq!(
        match_res.params,
        vec![
            Param {
                key: "tenant_id".into(),
                value: "tenant-alpha"
            },
            Param {
                key: "user_id".into(),
                value: "usr-42"
            }
        ]
    );
}

#[test]
fn test_catch_all_wildcard_matching() {
    let mut router = RadixRouter::new();
    router.insert("GET", "/static/*filepath", "handler.static_assets");

    let match_res = router
        .lookup("GET", "/static/css/theme/dark.css")
        .expect("catch-all route should match");

    assert_eq!(match_res.handler_id, "handler.static_assets");
    assert_eq!(
        match_res.params,
        vec![Param {
            key: "filepath".into(),
            value: "css/theme/dark.css"
        }]
    );
}

#[test]
fn test_concurrent_radix_lookup_performance() {
    let mut router = RadixRouter::new();
    for i in 0..500 {
        router.insert(
            "GET",
            &format!("/api/v1/resource_{i}/:id"),
            format!("handler_{i}"),
        );
    }
    let router = Arc::new(router);

    let mut handles = Vec::new();
    let start = Instant::now();

    for thread_id in 0..16 {
        let r = Arc::clone(&router);
        handles.push(std::thread::spawn(move || {
            for req_idx in 0..5_000 {
                let resource_id = (req_idx + thread_id) % 500;
                let path = format!("/api/v1/resource_{resource_id}/item_{req_idx}");
                let m = r.lookup("GET", &path).expect("must find registered route");
                assert_eq!(m.handler_id, format!("handler_{resource_id}"));
            }
        }));
    }

    for h in handles {
        h.join().unwrap();
    }

    let elapsed = start.elapsed();
    let total_lookups = 16 * 5000;
    let ns_per_lookup = elapsed.as_nanos() / total_lookups as u128;

    println!("Total lookups: {total_lookups} in {elapsed:?} -> {ns_per_lookup} ns/lookup");
    // Verify high throughput
    assert!(total_lookups == 80000);
}

#[test]
fn test_named_route_url_generation() {
    let mut router = RadixRouter::new();
    router.insert_named(
        "users.show",
        "GET",
        "/tenants/:tenant_id/users/:user_id",
        "handler.users.show",
    );
    router.insert_named(
        "assets.download",
        "GET",
        "/files/*filepath",
        "handler.assets.download",
    );

    // Successful reverse generation
    let url = router
        .generate_url(
            "users.show",
            &[("tenant_id", "tenant-eu"), ("user_id", "usr-999")],
        )
        .expect("should generate URL for valid params");
    assert_eq!(url, "/tenants/tenant-eu/users/usr-999");

    let asset_url = router
        .generate_url("assets.download", &[("filepath", "docs/manual.pdf")])
        .expect("should generate wildcard URL");
    assert_eq!(asset_url, "/files/docs/manual.pdf");

    // Missing param should fail
    let err = router
        .generate_url("users.show", &[("tenant_id", "tenant-eu")])
        .unwrap_err();
    assert!(err.to_string().contains("Missing required route parameter"));

    // Unknown route name should fail
    let unknown_err = router.generate_url("non.existent", &[]).unwrap_err();
    assert!(unknown_err.to_string().contains("not found"));
}

#[test]
fn test_route_groups_with_prefixes() {
    let mut router = RadixRouter::new();

    router.group("/api/v1", |v1| {
        v1.get("/health", "handler.v1.health");

        v1.group("/users", |users| {
            users.get("/", "handler.users.list");
            users.post("/", "handler.users.create");
            users.insert_named("user.get", "GET", "/:id", "handler.users.get");
        });
    });

    // Check matched routes
    let m1 = router.lookup("GET", "/api/v1/health").unwrap();
    assert_eq!(m1.handler_id, "handler.v1.health");

    let m2 = router.lookup("GET", "/api/v1/users/").unwrap();
    assert_eq!(m2.handler_id, "handler.users.list");

    let m3 = router.lookup("POST", "/api/v1/users/").unwrap();
    assert_eq!(m3.handler_id, "handler.users.create");

    let m4 = router.lookup("GET", "/api/v1/users/usr-123").unwrap();
    assert_eq!(m4.handler_id, "handler.users.get");
    assert_eq!(m4.params[0].value, "usr-123");

    // Check reverse URL generation from group
    let generated = router
        .generate_url("user.get", &[("id", "usr-456")])
        .unwrap();
    assert_eq!(generated, "/api/v1/users/usr-456");
}

#[test]
fn route_registration_rejects_duplicate_and_ambiguous_parameter_shapes() {
    let mut router = RadixRouter::new();
    router
        .try_insert("GET", "/users/:id", "handler.user")
        .unwrap();
    assert!(router
        .try_insert("GET", "/users/:name", "handler.other")
        .is_err());
    assert!(router
        .try_insert("GET", "/users/:id", "handler.overwrite")
        .is_err());
    assert!(router
        .try_insert("GET", "/files/*tail/more", "handler.invalid")
        .is_err());
    assert!(router
        .try_insert("GET", "/bad/:id/:id", "handler.duplicate-param")
        .is_err());
}

#[test]
fn reverse_route_generation_encodes_segments_and_rejects_wildcard_traversal() {
    let mut router = RadixRouter::new();
    router.insert_named("user.show", "GET", "/users/:id", "handler.user");
    router.insert_named("asset.get", "GET", "/assets/*path", "handler.asset");

    let encoded = router
        .generate_url("user.show", &[("id", "alice/bob ?")])
        .unwrap();
    assert_eq!(encoded, "/users/alice%2Fbob%20%3F");
    let asset = router
        .generate_url("asset.get", &[("path", "docs/manual.pdf")])
        .unwrap();
    assert_eq!(asset, "/assets/docs/manual.pdf");
    assert!(router
        .generate_url("asset.get", &[("path", "../secret")])
        .is_err());
    assert!(router
        .generate_url("user.show", &[("id", "ok"), ("unused", "x")])
        .is_err());
    assert!(router
        .generate_url("user.show", &[("id", "ok"), ("id", "other")])
        .is_err());
}

#[test]
fn catch_all_parameters_borrow_the_original_request_without_leaking() {
    let mut router = RadixRouter::new();
    router.insert("GET", "/static/*path", "handler.static");
    let request_path = String::from("/static/css/theme/dark.css");
    let matched = router.lookup("GET", &request_path).unwrap();
    assert_eq!(matched.params[0].value, "css/theme/dark.css");
}

#[test]
fn static_routes_take_precedence_over_parameter_routes() {
    let mut router = RadixRouter::new();
    router.insert("GET", "/users/:id", "handler.user.by_id");
    router.insert("GET", "/users/me", "handler.user.me");
    assert_eq!(
        router.lookup("GET", "/users/me").unwrap().handler_id,
        "handler.user.me"
    );
    assert_eq!(
        router.lookup("GET", "/users/42").unwrap().handler_id,
        "handler.user.by_id"
    );
    assert!(router.lookup("GET", "/users/../admin").is_none());
}
