//! Uploads and object storage (ADR 0032 §1, §5): the storage port reached
//! through the facade door, recorded by the testkit's object fake — the one
//! door-visible stand-in for a bucket. Directory walking and streaming sinks
//! belong to the real adapters, and a fake that cannot do them says so.

use eghil_framework::axum::body::Bytes;
use eghil_framework::axum::extract::Multipart;
use eghil_framework::axum::http::{HeaderMap, StatusCode};
use eghil_framework::axum::routing::post;
use eghil_framework::axum::Router;
use eghil_framework::eghil_http::upload::{mime_claim_agrees, sniff_mime};
use eghil_framework::eghil_http::{ingest_multipart, sanitize_filename, UploadLimits};
use eghil_framework::eghil_storage::{validate_dir_prefix, ObjectRef, StoragePort};
use eghil_framework::serde_json::json;
use eghil_framework::tokio;
use eghil_framework::uuid::Uuid;
use eghil_framework::TenantId;
use eghil_testkit::{StorageFake, TestApp, TENANT_HEADER};
use std::sync::Arc;

fn object(bucket: &str, key: &str) -> ObjectRef {
    ObjectRef {
        bucket: bucket.to_string(),
        key: key.to_string(),
    }
}

#[test]
fn an_object_round_trips_and_is_never_silently_truncated() {
    let port = StorageFake::new();
    let written = port
        .put("uploads", "consent/signed.pdf", b"the form".to_vec())
        .expect("the put lands");
    assert_eq!(written.bucket, "uploads");
    assert_eq!(written.key, "consent/signed.pdf");
    assert_eq!(
        port.get(&written).expect("a read-back"),
        b"the form".to_vec(),
        "the bytes come back unchanged"
    );
    assert_eq!(
        port.presigned_url(&written, 300).expect("a url"),
        "fake://uploads/consent/signed.pdf?ttl=300",
        "the fake names the object it holds"
    );

    // A capped read refuses over the cap — never a short read that looks
    // like the whole object.
    port.put("exports", "big.csv", vec![7u8; 4096])
        .expect("a large object");
    let capped = port
        .get_capped(&object("exports", "big.csv"), 1024)
        .expect_err("4 KiB does not fit a 1 KiB cap");
    assert!(
        format!("{capped:?}").contains("1024"),
        "the refusal names the cap: {capped:?}"
    );
    assert_eq!(
        port.get_capped(&object("exports", "big.csv"), 4096)
            .expect("exactly at the cap reads"),
        vec![7u8; 4096]
    );

    // A missing object is NOT_FOUND and a delete of it is refused, not a
    // silent success.
    assert!(port.get(&object("uploads", "never/uploaded")).is_err());
    port.delete(&written).expect("the delete runs");
    assert!(port.get(&written).is_err(), "the object is gone");
    assert!(
        port.delete(&written).is_err(),
        "deleting what is not there fails"
    );

    // The honest limit (ADR 0032 §5): the fake records puts and reads them
    // back; a prefix walk is the real adapters' job and the fake refuses.
    assert!(
        port.list("exports/").is_err(),
        "the fake says NOT_IMPLEMENTED rather than answering empty"
    );

    // The prefix a request may name is validated at the port: nothing that
    // escapes the namespace gets through.
    validate_dir_prefix("reports/2026").expect("a plain prefix is fine");
    for escape in ["../secrets", "/absolute", "reports/../../etc"] {
        assert!(
            validate_dir_prefix(escape).is_err(),
            "{escape:?} is refused as a prefix"
        );
    }
}

/// A route uploads under the tenant's own prefix: the request cannot name a
/// prefix outside it, and the fake proves where the bytes landed.
#[eghil_framework::tokio::test]
async fn a_route_uploads_under_the_scope_the_tenant_owns() {
    let port = Arc::new(StorageFake::new());
    let upload_port = Arc::clone(&port);
    let router = Router::new().route(
        "/upload",
        post(move |headers: HeaderMap, body: Bytes| {
            let port = Arc::clone(&upload_port);
            async move {
                let raw = headers
                    .get(TENANT_HEADER)
                    .expect("the harness names the tenant")
                    .to_str()
                    .expect("utf8 tenant");
                let tenant = TenantId::from_uuid(Uuid::parse_str(raw).expect("uuid tenant"));
                let key = format!("tenant/{tenant}/intake.json");
                let written = port
                    .put("uploads", &key, body.to_vec())
                    .expect("the upload lands under the tenant prefix");
                json!({"key": written.key}).to_string()
            }
        }),
    );

    let acme = TenantId::new();
    let app = TestApp::new(router).tenant(acme.to_string());
    let response = app
        .post("/upload")
        .body(b"{\"patient\":\"ada\"}".to_vec())
        .send()
        .await
        .assert_status(200);
    let key = response.json_value()["key"]
        .as_str()
        .expect("the route reports the key")
        .to_string();
    assert_eq!(key, format!("tenant/{acme}/intake.json"));

    assert!(port.contains("uploads", &key), "the object is where the route said");
    port.assert_exists(&format!("uploads/{key}"));
    port.assert_missing("uploads/intake.json");
    assert_eq!(port.object_count(), 1, "exactly one object lives");
    port.assert_directory_empty("tenant/other");

    // A second tenant's prefix stays empty: the scope is in the key the route
    // builds, and the fake proves it.
    let other = TenantId::new();
    TestApp::new(Router::new())
        .tenant(other.to_string())
        .get("/")
        .send()
        .await;
    port.assert_directory_empty(&format!("tenant/{other}"));
    assert_eq!(port.object_count(), 1, "the other tenant uploaded nothing");
}

/// The edge's own validators: an untrusted name is neutralised before it can
/// become a key, and the bytes — not the client's claim — decide the type.
#[test]
fn the_upload_edge_neutralises_a_name_and_reads_the_bytes() {
    assert_eq!(sanitize_filename("../../etc/passwd"), "passwd");
    assert_eq!(
        sanitize_filename(r"..\intake\consent form.pdf"),
        "consent form.pdf",
        "the last segment survives, the separators do not"
    );
    assert_eq!(
        sanitize_filename("..."),
        "upload.bin",
        "a name that survives nothing gets the default"
    );
    assert_eq!(
        sanitize_filename(&"a".repeat(200)).len(),
        128,
        "the name is capped where the column is"
    );

    let png: Vec<u8> = vec![0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n'];
    assert_eq!(sniff_mime(&png), Some("image/png"));
    assert_eq!(
        sniff_mime(b"not a format the sniffer knows"),
        None,
        "an unknown format is never a refusal"
    );
    assert!(
        mime_claim_agrees("image/png", &png),
        "a claim the bytes agree with passes"
    );
    assert!(
        !mime_claim_agrees("image/png", b"GIF89a"),
        "a spoofed claim is refused"
    );
    assert!(
        mime_claim_agrees("application/x-does-not-exist", &png),
        "a type outside the governed set is not a refusal"
    );

    let limits = UploadLimits {
        max_file_bytes: 1024,
        allowed_mime: vec!["image/png".into()],
        ..UploadLimits::default()
    };
    assert_eq!(limits.max_parts, 8, "the untouched bound stays the default");
}

/// One multipart body, built the way a browser builds it, handed to the
/// pipeline the framework owns: the accepted part lands under the prefix, the
/// refused parts land nowhere.
#[eghil_framework::tokio::test]
async fn a_multipart_body_is_ingested_through_the_pipeline() {
    fn body(boundary: &str, filename: &str, claim: &str, bytes: &[u8]) -> Vec<u8> {
        let head = format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"consent\"; \
             filename=\"{filename}\"\r\nContent-Type: {claim}\r\n\r\n"
        );
        let tail = format!("\r\n--{boundary}--\r\n");
        let mut out = Vec::new();
        out.extend_from_slice(head.as_bytes());
        out.extend_from_slice(bytes);
        out.extend_from_slice(tail.as_bytes());
        out
    }

    let png: Vec<u8> = vec![0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n', b'i', b'c', b'v'];
    let port = Arc::new(StorageFake::new());
    let ingest_port = Arc::clone(&port);
    let router = Router::new().route(
        "/consents",
        post(move |multipart: Multipart| {
            let port = Arc::clone(&ingest_port);
            async move {
                let limits = UploadLimits {
                    max_file_bytes: 64,
                    allowed_mime: vec!["image/png".into()],
                    ..UploadLimits::default()
                };
                match ingest_multipart(multipart, &limits, &*port, "uploads", "consents", "intake").await {
                    Ok(stored) => (
                        StatusCode::OK,
                        json!({
                            "files": stored.iter().map(|f| f.filename.clone()).collect::<Vec<_>>(),
                            "bytes": stored.iter().map(|f| f.size).sum::<usize>(),
                        })
                        .to_string(),
                    ),
                    Err(_) => (StatusCode::UNPROCESSABLE_ENTITY, String::new()),
                }
            }
        }),
    );

    let app = TestApp::new(router);
    let accepted = app
        .post("/consents")
        .header("content-type", "multipart/form-data; boundary=keelboundary")
        .body(body(
            "keelboundary",
            "../../etc/consent.png",
            "image/png",
            &png,
        ))
        .send()
        .await
        .assert_status(200);
    assert_eq!(
        accepted.json_value()["files"][0],
        json!("consent.png"),
        "the path in the untrusted name never reaches the key"
    );
    assert_eq!(accepted.json_value()["bytes"], json!(png.len()));
    assert_eq!(port.object_count(), 1, "one object landed");

    // Over the byte cap: refused, and nothing is written.
    let mut oversized = png.clone();
    oversized.extend(std::iter::repeat(b'x').take(200));
    app.post("/consents")
        .header("content-type", "multipart/form-data; boundary=keelboundary")
        .body(body("keelboundary", "big.png", "image/png", &oversized))
        .send()
        .await
        .assert_status(422);
    assert_eq!(port.object_count(), 1, "a refused part stores nothing");

    // A GIF wearing a PNG claim: the bytes decide, so this is the same refusal.
    app.post("/consents")
        .header("content-type", "multipart/form-data; boundary=keelboundary")
        .body(body("keelboundary", "consent.png", "image/png", b"GIF89a"))
        .send()
        .await
        .assert_status(422);
    assert_eq!(port.object_count(), 1, "a spoofed claim stores nothing");
}
