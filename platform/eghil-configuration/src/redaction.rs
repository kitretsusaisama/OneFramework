//! Redaction registry & boundary scrubbers (`P7.1.3`).

/// Scrub `userinfo` (`user:pass@`) from database/Redis/HTTP URLs before logging or printing.
pub fn redact_url_userinfo(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        return url.to_string();
    };
    let Some((userinfo, host_and_path)) = rest.split_once('@') else {
        return url.to_string();
    };
    let user = userinfo.split(':').next().unwrap_or("***");
    format!("{scheme}://{user}:[REDACTED]@{host_and_path}")
}

/// True if a configuration key name is secret-bearing (`MNC-P7-1`).
pub fn is_secret_key_name(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    lower.contains("secret")
        || lower.contains("key")
        || lower.contains("token")
        || lower.contains("password")
        || lower.contains("dsn")
}

/// Redact a value if its key is secret-bearing, or scrub URL userinfo if it is a URL.
pub fn redact_key_value(key: &str, value: &str) -> String {
    if is_secret_key_name(key) {
        format!("<redacted:{key}>")
    } else if value.contains("://") && value.contains('@') {
        redact_url_userinfo(value)
    } else {
        value.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canary_secret_and_url_userinfo_are_scrubbed() {
        let canary = "CANARY_SECRET_991188";
        let scrubbed = redact_key_value("EGHIL_APP_KEY", canary);
        assert!(!scrubbed.contains(canary));
        assert_eq!(scrubbed, "<redacted:EGHIL_APP_KEY>");

        let pg = "postgres://eghil_tenant:CANARY_PW_77@db.internal:5432/eghil";
        let scrubbed_url = redact_key_value("DATABASE_URL", pg);
        assert!(!scrubbed_url.contains("CANARY_PW_77"));
        assert_eq!(
            scrubbed_url,
            "postgres://eghil_tenant:[REDACTED]@db.internal:5432/eghil"
        );
    }
}
