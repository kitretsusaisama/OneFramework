//! Browser end-to-end testing (Dusk-equivalent) over headless Chrome.
//!
//! This is real client-side verification: Chrome renders the page, executes its
//! JavaScript under a virtual-time budget, and the resulting DOM is asserted.
//! It is not an HTTP-body string check — client-rendered content only appears
//! after the browser runs the page's scripts.
//!
//! Fail-not-skip (AGENTS.md §9): if no Chrome binary is found the driver
//! returns [`BrowserError::ChromeNotFound`]; a lane using it must report BLOCKED
//! with that cause, never a silent pass.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

/// Errors from the browser lane. Each is actionable.
#[derive(Debug, thiserror::Error)]
pub enum BrowserError {
    #[error("no Chrome binary found; set CHROME_PATH or install Chrome")]
    ChromeNotFound,
    #[error("chrome launch failed: {0}")]
    Launch(String),
    #[error("chrome timed out after {0:?} rendering {1}")]
    Timeout(Duration, String),
    #[error("assertion failed: {0}")]
    Assertion(String),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
}

/// Tuning for one render.
#[derive(Debug, Clone)]
pub struct RenderOptions {
    /// Milliseconds of virtual time to let page scripts run before dumping DOM.
    pub virtual_time_budget_ms: u64,
    pub window_size: (u32, u32),
    /// Wall-clock ceiling for the whole Chrome invocation.
    pub timeout: Duration,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            virtual_time_budget_ms: 3000,
            window_size: (1280, 900),
            timeout: Duration::from_secs(30),
        }
    }
}

/// A rendered page: the live DOM after client-side execution.
#[derive(Debug, Clone)]
pub struct RenderedPage {
    pub url: String,
    pub dom: String,
}

impl RenderedPage {
    pub fn assert_contains(&self, needle: &str) -> Result<(), BrowserError> {
        if self.dom.contains(needle) {
            Ok(())
        } else {
            Err(BrowserError::Assertion(format!(
                "rendered DOM of {} does not contain {needle:?}",
                self.url
            )))
        }
    }

    pub fn assert_not_contains(&self, needle: &str) -> Result<(), BrowserError> {
        if self.dom.contains(needle) {
            Err(BrowserError::Assertion(format!(
                "rendered DOM of {} unexpectedly contains {needle:?}",
                self.url
            )))
        } else {
            Ok(())
        }
    }

    /// Extracts the inner text of the element carrying `id="..."`.
    /// A minimal scanner over the rendered DOM; sufficient for test assertions.
    pub fn text_of_id(&self, id: &str) -> Option<String> {
        let marker = format!("id=\"{id}\"");
        let start = self.dom.find(&marker)?;
        let after = &self.dom[start..];
        let open_end = after.find('>')? + 1;
        let body = &after[open_end..];
        let close = body.find('<')?;
        Some(body[..close].trim().to_string())
    }
}

/// Locates and drives a headless Chrome binary.
#[derive(Debug, Clone)]
pub struct BrowserDriver {
    chrome: PathBuf,
}

impl BrowserDriver {
    /// Resolves Chrome from `CHROME_PATH`, then standard install locations.
    pub fn locate() -> Result<Self, BrowserError> {
        if let Ok(path) = std::env::var("CHROME_PATH") {
            let p = PathBuf::from(path);
            if p.exists() {
                return Ok(Self { chrome: p });
            }
        }
        for candidate in standard_paths() {
            if candidate.exists() {
                return Ok(Self { chrome: candidate });
            }
        }
        Err(BrowserError::ChromeNotFound)
    }

    pub fn with_binary(chrome: impl Into<PathBuf>) -> Self {
        Self {
            chrome: chrome.into(),
        }
    }

    pub fn binary(&self) -> &Path {
        &self.chrome
    }

    /// Renders `url` in headless Chrome and returns the executed DOM.
    pub fn render(&self, url: &str, opts: &RenderOptions) -> Result<RenderedPage, BrowserError> {
        let profile = scratch_profile();
        let size = format!("{},{}", opts.window_size.0, opts.window_size.1);
        let mut cmd = Command::new(&self.chrome);
        cmd.args([
            "--headless=new",
            "--disable-gpu",
            "--no-sandbox",
            "--disable-dev-shm-usage",
            "--hide-scrollbars",
            &format!("--user-data-dir={}", profile.display()),
            &format!("--window-size={size}"),
            &format!("--virtual-time-budget={}", opts.virtual_time_budget_ms),
            "--dump-dom",
            url,
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null());

        let dom = run_with_timeout(&mut cmd, opts.timeout, url)?;
        let _ = std::fs::remove_dir_all(&profile);
        Ok(RenderedPage {
            url: url.to_string(),
            dom,
        })
    }

    /// Renders `url` and writes a PNG screenshot to `path`.
    pub fn screenshot(
        &self,
        url: &str,
        path: &Path,
        opts: &RenderOptions,
    ) -> Result<(), BrowserError> {
        let profile = scratch_profile();
        let size = format!("{},{}", opts.window_size.0, opts.window_size.1);
        let mut cmd = Command::new(&self.chrome);
        cmd.args([
            "--headless=new",
            "--disable-gpu",
            "--no-sandbox",
            "--disable-dev-shm-usage",
            "--hide-scrollbars",
            &format!("--user-data-dir={}", profile.display()),
            &format!("--window-size={size}"),
            &format!("--virtual-time-budget={}", opts.virtual_time_budget_ms),
            &format!("--screenshot={}", path.display()),
            url,
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null());
        run_with_timeout(&mut cmd, opts.timeout, url)?;
        let _ = std::fs::remove_dir_all(&profile);
        if path.exists() {
            Ok(())
        } else {
            Err(BrowserError::Launch(format!(
                "screenshot not produced at {}",
                path.display()
            )))
        }
    }
}

fn standard_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if cfg!(windows) {
        for base in [
            std::env::var("PROGRAMFILES").ok(),
            std::env::var("PROGRAMFILES(X86)").ok(),
            std::env::var("LOCALAPPDATA").ok(),
        ]
        .into_iter()
        .flatten()
        {
            paths.push(PathBuf::from(base).join("Google/Chrome/Application/chrome.exe"));
        }
    } else if cfg!(target_os = "macos") {
        paths.push(PathBuf::from(
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        ));
    } else {
        for name in [
            "google-chrome",
            "google-chrome-stable",
            "chromium",
            "chromium-browser",
        ] {
            paths.push(PathBuf::from("/usr/bin").join(name));
            paths.push(PathBuf::from("/usr/local/bin").join(name));
        }
    }
    paths
}

fn scratch_profile() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("kelson-browser-{}", uuid::Uuid::new_v4()));
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn run_with_timeout(
    cmd: &mut Command,
    timeout: Duration,
    url: &str,
) -> Result<String, BrowserError> {
    let mut child = cmd
        .spawn()
        .map_err(|e| BrowserError::Launch(e.to_string()))?;
    let stdout = child.stdout.take();
    let (tx, rx) = mpsc::channel();
    let reader = std::thread::spawn(move || {
        use std::io::Read;
        let mut buf = String::new();
        if let Some(mut out) = stdout {
            let _ = out.read_to_string(&mut buf);
        }
        let _ = tx.send(buf);
    });
    match rx.recv_timeout(timeout) {
        Ok(dom) => {
            let _ = child.wait();
            let _ = reader.join();
            Ok(dom)
        }
        Err(_) => {
            let _ = child.kill();
            let _ = child.wait();
            let _ = reader.join();
            Err(BrowserError::Timeout(timeout, url.to_string()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(dom: &str) -> RenderedPage {
        RenderedPage {
            url: "http://test/".into(),
            dom: dom.into(),
        }
    }

    #[test]
    fn assert_contains_and_not_contains() {
        let p = page("<h1>hello</h1>");
        assert!(p.assert_contains("hello").is_ok());
        assert!(p.assert_contains("absent").is_err());
        assert!(p.assert_not_contains("absent").is_ok());
        assert!(p.assert_not_contains("hello").is_err());
    }

    #[test]
    fn text_of_id_extracts_inner_text() {
        let p = page(r#"<div id="app">  client-rendered  </div><div id="other">x</div>"#);
        assert_eq!(p.text_of_id("app").as_deref(), Some("client-rendered"));
        assert_eq!(p.text_of_id("other").as_deref(), Some("x"));
        assert_eq!(p.text_of_id("missing"), None);
    }

    #[test]
    fn locate_reports_chrome_not_found_actionably() {
        // With an explicitly bad binary path the driver must not silently pass.
        let driver = BrowserDriver::with_binary("/nonexistent/chrome");
        let err = driver
            .render("http://127.0.0.1:1/", &RenderOptions::default())
            .unwrap_err();
        assert!(matches!(err, BrowserError::Launch(_)));
    }
}
