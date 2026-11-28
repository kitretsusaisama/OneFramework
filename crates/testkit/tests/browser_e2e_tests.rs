#![cfg(feature = "browser-e2e")]
//! Opt-in browser E2E lane (Dusk-equivalent).
//!
//! Run: `cargo test -p testkit --features browser-e2e`
//!
//! Proves the headless driver executes client-side JavaScript: the asserted
//! text only exists after Chrome runs the page's script. Fail-not-skip: if no
//! Chrome binary is present the lane fails with an actionable cause.

use std::io::Write;
use testkit::{BrowserDriver, RenderOptions};

#[test]
fn headless_chrome_executes_client_side_script() {
    let driver = BrowserDriver::locate().expect(
        "browser-e2e lane requires Chrome; set CHROME_PATH or install Chrome (fail-not-skip)",
    );

    let dir = std::env::temp_dir().join(format!("kelson-browser-test-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let page = dir.join("index.html");
    let mut f = std::fs::File::create(&page).unwrap();
    f.write_all(
        br#"<!doctype html><html><body>
<div id="app">server-initial</div>
<script>document.getElementById('app').textContent = 'client-rendered';</script>
</body></html>"#,
    )
    .unwrap();
    drop(f);

    let url = format!("file://{}", page.display().to_string().replace('\\', "/"));
    let rendered = driver
        .render(&url, &RenderOptions::default())
        .expect("Chrome must render the page");

    // The script replaced the server-initial text; only a real browser run does this.
    rendered.assert_contains("client-rendered").unwrap();
    rendered.assert_not_contains("server-initial").unwrap();
    assert_eq!(
        rendered.text_of_id("app").as_deref(),
        Some("client-rendered")
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn screenshot_is_produced() {
    let driver = BrowserDriver::locate().expect("Chrome required (fail-not-skip)");
    let dir = std::env::temp_dir().join(format!("kelson-browser-shot-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let page = dir.join("index.html");
    std::fs::write(&page, "<html><body><h1>shot</h1></body></html>").unwrap();
    let url = format!("file://{}", page.display().to_string().replace('\\', "/"));
    let shot = dir.join("page.png");
    driver
        .screenshot(&url, &shot, &RenderOptions::default())
        .expect("screenshot must be produced");
    assert!(shot.exists());
    assert!(std::fs::metadata(&shot).unwrap().len() > 0);
    let _ = std::fs::remove_dir_all(&dir);
}
