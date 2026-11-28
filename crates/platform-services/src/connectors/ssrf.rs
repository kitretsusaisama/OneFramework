//! Server-Side Request Forgery (SSRF) Protection and URL boundary validator (P14.9).

use std::net::IpAddr;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum SsrfError {
    #[error("Invalid URL format: '{0}'")]
    InvalidUrl(String),

    #[error("Unsupported URL scheme: '{0}' (only http and https are permitted)")]
    UnsupportedScheme(String),

    #[error("Missing host in URL: '{0}'")]
    MissingHost(String),

    #[error("SSRF Violation: target host '{0}' resolves to a restricted/private network address")]
    RestrictedHost(String),
}

/// SSRF protection guard blocking internal, loopback, private, and cloud-metadata addresses.
pub struct SsrfGuard;

impl SsrfGuard {
    /// Validates an outbound URL to prevent SSRF vulnerabilities.
    pub fn validate_url(raw_url: &str) -> Result<(), SsrfError> {
        let trimmed = raw_url.trim();

        // Scheme check
        let (scheme, rest) = trimmed
            .split_once("://")
            .ok_or_else(|| SsrfError::InvalidUrl(raw_url.to_string()))?;

        if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
            return Err(SsrfError::UnsupportedScheme(scheme.to_string()));
        }

        // Host parsing
        let host_and_path = rest;
        let host = host_and_path
            .split(['/', '?', '#'])
            .next()
            .ok_or_else(|| SsrfError::MissingHost(raw_url.to_string()))?;

        // Strip port if present
        let host_name = if host.starts_with('[') && host.contains(']') {
            // IPv6 enclosed in brackets
            let end = host.find(']').unwrap();
            &host[1..end]
        } else if let Some((h, _port)) = host.split_once(':') {
            h
        } else {
            host
        };

        if host_name.is_empty() {
            return Err(SsrfError::MissingHost(raw_url.to_string()));
        }

        // Check well-known hostnames
        let lower = host_name.to_ascii_lowercase();
        if lower == "localhost"
            || lower.ends_with(".localhost")
            || lower.ends_with(".local")
            || lower.ends_with(".internal")
            || lower == "metadata.google.internal"
            || lower == "instance-data"
        {
            return Err(SsrfError::RestrictedHost(host_name.to_string()));
        }

        // Check if host parses directly as an IP address
        if let Ok(ip) = host_name.parse::<IpAddr>() {
            if Self::is_restricted_ip(&ip) {
                return Err(SsrfError::RestrictedHost(host_name.to_string()));
            }
        }

        Ok(())
    }

    /// Checks if an IP address is in a private, loopback, link-local, or cloud metadata range.
    pub fn is_restricted_ip(ip: &IpAddr) -> bool {
        match ip {
            IpAddr::V4(ipv4) => {
                let octets = ipv4.octets();
                // 0.0.0.0/8
                octets[0] == 0
                    // 127.0.0.0/8 (Loopback)
                    || octets[0] == 127
                    // 10.0.0.0/8 (RFC 1918 Private)
                    || octets[0] == 10
                    // 172.16.0.0/12 (RFC 1918 Private)
                    || (octets[0] == 172 && (16..=31).contains(&octets[1]))
                    // 192.168.0.0/16 (RFC 1918 Private)
                    || (octets[0] == 192 && octets[1] == 168)
                    // 169.254.0.0/16 (Link Local & AWS/GCP/Azure Metadata 169.254.169.254)
                    || (octets[0] == 169 && octets[1] == 254)
                    // 224.0.0.0/4 (Multicast)
                    || octets[0] >= 224
            }
            IpAddr::V6(ipv6) => {
                let segments = ipv6.segments();
                // ::1 (Loopback)
                ipv6.is_loopback()
                    // fe80::/10 (Link-Local)
                    || (segments[0] & 0xffc0) == 0xfe80
                    // fc00::/7 (Unique Local)
                    || (segments[0] & 0xfe00) == 0xfc00
                    // ::ffff:0:0/96 (IPv4-mapped)
                    || (segments[0] == 0 && segments[1] == 0 && segments[2] == 0 && segments[3] == 0 && segments[4] == 0 && segments[5] == 0xffff)
            }
        }
    }
}
