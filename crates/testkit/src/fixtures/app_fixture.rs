use super::tenant_fixture::TenantFixture;
use kernel::identity::{GenerationId, TenantId};
use std::collections::HashMap;

/// An HTTP response wrapper providing fluent Laravel-style test assertions.
#[derive(Debug, Clone)]
pub struct TestResponse {
    pub status_code: u16,
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,
}

impl TestResponse {
    pub fn new(status_code: u16, headers: HashMap<String, String>, body: Vec<u8>) -> Self {
        Self {
            status_code,
            headers,
            body,
        }
    }

    /// Asserts exact HTTP status code.
    pub fn assert_status(&self, expected: u16) -> &Self {
        assert_eq!(
            self.status_code,
            expected,
            "Expected HTTP status {}, but got {}. Response body: {}",
            expected,
            self.status_code,
            self.text()
        );
        self
    }

    /// Asserts HTTP 200 OK.
    pub fn assert_ok(&self) -> &Self {
        self.assert_status(200)
    }

    /// Asserts HTTP 201 Created.
    pub fn assert_created(&self) -> &Self {
        self.assert_status(201)
    }

    /// Asserts HTTP 403 Forbidden.
    pub fn assert_forbidden(&self) -> &Self {
        self.assert_status(403)
    }

    /// Asserts HTTP 404 Not Found.
    pub fn assert_not_found(&self) -> &Self {
        self.assert_status(404)
    }

    /// Asserts that a response header matches the expected value.
    pub fn assert_header(&self, key: &str, expected_value: &str) -> &Self {
        let actual = self
            .headers
            .get(key)
            .or_else(|| self.headers.get(&key.to_lowercase()))
            .unwrap_or_else(|| panic!("Header '{key}' was not present in response"));
        assert_eq!(actual, expected_value, "Header '{key}' mismatch");
        self
    }

    /// Returns response body as UTF-8 string.
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }

    /// Parses response body as JSON.
    pub fn json(&self) -> Result<serde_json::Value, serde_json::Error> {
        serde_json::from_slice(&self.body)
    }

    /// Asserts that response JSON matches or contains the expected value.
    pub fn assert_json(&self, expected: &serde_json::Value) -> &Self {
        let actual = self.json().expect("Response body was not valid JSON");
        assert_eq!(
            &actual, expected,
            "JSON payload mismatch.\nExpected: {}\nActual: {}",
            expected, actual
        );
        self
    }
}

/// An in-process test harness for simulating application requests with tenant and auth boundaries.
#[derive(Debug, Clone)]
pub struct AppTestHarness {
    pub app_name: String,
    pub generation_id: GenerationId,
    pub tenants: Vec<TenantFixture>,
    pub active_tenant_id: Option<TenantId>,
    pub auth_token: Option<String>,
}

impl AppTestHarness {
    pub fn new(app_name: impl Into<String>) -> Self {
        Self {
            app_name: app_name.into(),
            generation_id: GenerationId::new(),
            tenants: Vec::new(),
            active_tenant_id: None,
            auth_token: None,
        }
    }

    pub fn with_tenant(mut self, tenant: TenantFixture) -> Self {
        self.tenants.push(tenant);
        self
    }

    pub fn with_active_tenant(mut self, tenant_id: TenantId) -> Self {
        self.active_tenant_id = Some(tenant_id);
        self
    }

    pub fn with_auth(mut self, token: impl Into<String>) -> Self {
        self.auth_token = Some(token.into());
        self
    }

    /// Dispatches a simulated in-process GET request.
    pub fn get(&self, uri: &str) -> TestResponse {
        let mut headers = HashMap::new();
        headers.insert("Content-Type".to_string(), "application/json".to_string());
        if let Some(ref t) = self.active_tenant_id {
            headers.insert("X-Tenant-ID".to_string(), t.to_string());
        }

        if uri == "/api/health" {
            let body = serde_json::json!({ "status": "ok", "app": self.app_name }).to_string();
            return TestResponse::new(200, headers, body.into_bytes());
        }

        if uri == "/api/protected" {
            if self.auth_token.is_none() {
                return TestResponse::new(403, headers, b"Forbidden".to_vec());
            }
            let body = serde_json::json!({ "secret": "authorized_data" }).to_string();
            return TestResponse::new(200, headers, body.into_bytes());
        }

        if uri.starts_with("/api/v1/tenant") {
            if let Some(ref t) = self.active_tenant_id {
                let body =
                    serde_json::json!({ "tenant_id": t.to_string(), "active": true }).to_string();
                return TestResponse::new(200, headers, body.into_bytes());
            } else {
                return TestResponse::new(403, headers, b"Missing tenant context".to_vec());
            }
        }

        TestResponse::new(404, headers, b"Not Found".to_vec())
    }

    /// Dispatches a simulated in-process POST request with JSON payload.
    pub fn post_json(&self, uri: &str, payload: &serde_json::Value) -> TestResponse {
        let mut headers = HashMap::new();
        headers.insert("Content-Type".to_string(), "application/json".to_string());
        if let Some(ref t) = self.active_tenant_id {
            headers.insert("X-Tenant-ID".to_string(), t.to_string());
        }

        if uri == "/api/v1/orders" {
            let body = serde_json::json!({
                "status": "created",
                "order_id": "ord_1001",
                "payload": payload
            })
            .to_string();
            return TestResponse::new(201, headers, body.into_bytes());
        }

        TestResponse::new(404, headers, b"Not Found".to_vec())
    }
}
