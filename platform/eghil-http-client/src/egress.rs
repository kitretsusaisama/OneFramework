//! **F-23 / MNC-007**: the egress policy — what the outbound client may
//! reach.
//!
//! The default is **refusing** ✓ (MNC-007): the reachable path is a URL an
//! untrusted party supplies ✓ (the webhook adapter calls a
//! tenant-registered target ✓), so a deployment must **opt OUT** of the
//! refusal (`refuse_private_targets = false`) to reach its own network ✓ —
//! an allowlist entry is the named escape hatch ✓.
//!
//! The check resolves the target and refuses a **private** address ✓ —
//! loopback ✓, RFC1918 ✓, link-local (the cloud metadata service lives
//! there ✓), carrier-grade NAT ✓, the IPv6 unique-local range ✓ and the
//! unspecified/broadcast addresses ✓. A host that is a literal address in
//! ANY resolver-honoured form ✓ ([`literal_address`] normalises decimal ✓,
//! hex ✓, octal ✓ and short `inet_aton` shapes ✓ — `2130706433`,
//! `0x7f000001`, `0177.0.0.1`, `127.1` all ARE `127.0.0.1` to a real
//! resolver ✓) is checked without a lookup ✓, and the `localhost` name is
//! refused as the loopback it always resolves to ✓.
//!
//! The refusal is an `EXTERNAL` error whose **public** message names the
//! policy and never the resolved address ✓; the detail stays internal ✓.

use std::net::IpAddr;

use eghil_foundation::{AppError, ErrorCategory, Retryability, Severity};
use serde::{Deserialize, Serialize};

/// What the client may reach.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EgressPolicy {
    /// Refuse a target that resolves to a private/loopback/link-local
    /// address. Default **true** ✓ (MNC-007: secure by default) ✓ — a
    /// deployment that legitimately calls an internal service opts out or
    /// allowlists the host.
    #[serde(default = "refuse_by_default")]
    pub refuse_private_targets: bool,
    /// Hosts that are always allowed, whatever they resolve to: an exact
    /// host (`api.internal`) or a dotted suffix (`.internal.example`).
    #[serde(default)]
    pub allowed_hosts: Vec<String>,
}

fn refuse_by_default() -> bool {
    true
}

impl Default for EgressPolicy {
    fn default() -> Self {
        Self {
            refuse_private_targets: true,
            allowed_hosts: Vec::new(),
        }
    }
}

impl EgressPolicy {
    /// Is this host explicitly allowed? An exact match or a dotted suffix
    /// (`.internal.example` covers `a.internal.example` and
    /// `internal.example`).
    pub fn allows_host(&self, host: &str) -> bool {
        let host = host.trim().to_ascii_lowercase();
        self.allowed_hosts.iter().any(|entry| {
            let entry = entry.trim().trim_start_matches('.').to_ascii_lowercase();
            !entry.is_empty() && (entry == host || host.ends_with(&format!(".{entry}")))
        })
    }

    /// Is this address one the policy refuses? Loopback, RFC1918,
    /// link-local (the metadata service lives there), the IPv6 unique-local
    /// range, and the unspecified/broadcast addresses.
    pub fn refuses_address(ip: &IpAddr) -> bool {
        match ip {
            IpAddr::V4(v4) => {
                v4.is_loopback()
                    || v4.is_private()
                    || v4.is_link_local()
                    || v4.is_unspecified()
                    || v4.is_broadcast()
                    // Carrier-grade NAT (100.64.0.0/10) is not RFC1918 but is
                    // just as unroutable from the outside.
                    || (v4.octets()[0] == 100 && (64..=127).contains(&v4.octets()[1]))
            }
            IpAddr::V6(v6) => {
                v6.is_loopback()
                    || v6.is_unique_local()
                    || v6.is_unicast_link_local()
                    || v6.is_unspecified()
                    // An IPv4-mapped address is the IPv4 address in disguise.
                    || v6
                        .to_ipv4_mapped()
                        .is_some_and(|v4| EgressPolicy::refuses_address(&IpAddr::V4(v4)))
            }
        }
    }

    /// The refusal: an `EXTERNAL` error whose public message names the
    /// policy (never the address), with the detail kept internal.
    pub fn refusal(host: &str, detail: &str) -> AppError {
        AppError::new(
            eghil_foundation::codes::EXTERNAL,
            ErrorCategory::External,
            Severity::Medium,
            Retryability::NotRetryable,
            "http egress policy refused the target",
        )
        .with_internal(format!("egress refused {host} ({detail})"))
    }

    /// Is this host name one the policy refuses **without a lookup**? The
    /// `localhost` family always resolves to loopback ✓, so it is refused
    /// by name ✓ — a store that validates a tenant-supplied URL synchronously
    /// (no DNS available) still catches it.
    pub fn refuses_host_name(host: &str) -> bool {
        let host = host.trim().to_ascii_lowercase();
        host == "localhost" || host.ends_with(".localhost")
    }

    /// Does this host, taken literally, name a refused address ✓? A literal
    /// address in any [`literal_address`] form is checked directly ✓, and
    /// the `localhost` names are refused as loopback ✓. Names that need DNS
    /// are out of scope here — the pinning resolver checks the answer ✓.
    pub fn refuses_host_without_lookup(host: &str) -> bool {
        if Self::refuses_host_name(host) {
            return true;
        }
        literal_address(host).is_some_and(|ip| Self::refuses_address(&ip))
    }
}

/// Parse a URL host into an address the way a real resolver would ✓:
/// canonical dotted-quad and IPv6 ✓, plus the `inet_aton` shapes a plain
/// string check waves through ✓ — 1-to-4-part short forms (`127.1`),
/// decimal integers (`2130706433`) ✓, hex (`0x7f000001`) ✓ and octal
/// components (`0177.0.0.1`). A tenant who encodes the metadata service as
/// `169.254.169.254` in decimal ✓ must land in the same refusal ✓.
pub fn literal_address(host: &str) -> Option<IpAddr> {
    let host = host
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .trim_end_matches('.');
    if host.is_empty() {
        return None;
    }
    if let Ok(ip) = host.parse::<IpAddr>() {
        return Some(ip);
    }
    if host.contains(':') {
        return None; // a non-canonical IPv6-looking host is not a literal
    }
    let parts: Vec<&str> = host.split('.').collect();
    if parts.len() > 4 {
        return None;
    }
    let mut value: u64 = 0;
    for (i, part) in parts.iter().enumerate() {
        let n = aton_component(part)?;
        if i < parts.len() - 1 {
            if n > 255 {
                return None;
            }
            value += n << (8 * (3 - i));
        } else {
            // The last component absorbs the remaining low-order bytes.
            if n >= 1u64 << (32 - 8 * i) {
                return None;
            }
            value += n;
        }
    }
    Some(IpAddr::V4(std::net::Ipv4Addr::from(value as u32)))
}

/// One `inet_aton` component: decimal ✓, `0x` hex ✓ or a leading-zero
/// octal ✓.
fn aton_component(part: &str) -> Option<u64> {
    if part.is_empty() {
        return None;
    }
    let (radix, digits) =
        if let Some(rest) = part.strip_prefix("0x").or_else(|| part.strip_prefix("0X")) {
            (16, rest)
        } else if part.len() > 1 && part.starts_with('0') {
            (8, &part[1..])
        } else {
            (10, part)
        };
    if digits.is_empty() {
        return None;
    }
    u64::from_str_radix(digits, radix).ok()
}

/// The host of a URL ✓, without pulling in a URL parser: scheme and
/// credentials stripped ✓, port removed ✓, bracketed IPv6 unbracketed ✓.
pub fn url_host(url: &str) -> Option<String> {
    let rest = url.split_once("://")?.1;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    let authority = authority
        .rsplit_once('@')
        .map(|(_, h)| h)
        .unwrap_or(authority);
    if let Some(bracketed) = authority.strip_prefix('[') {
        let host = bracketed.split_once(']')?.0;
        return (!host.is_empty()).then(|| host.to_string());
    }
    let host = authority.split(':').next().unwrap_or(authority);
    (!host.is_empty()).then(|| host.to_string())
}

/// Resolve a host to its addresses. DNS is blocking, so it runs on a
/// blocking thread.
pub(crate) async fn resolve_host(host: &str, port: u16) -> Result<Vec<IpAddr>, AppError> {
    let host = host.to_string();
    tokio::task::spawn_blocking(move || {
        use std::net::ToSocketAddrs;
        (host.as_str(), port)
            .to_socket_addrs()
            .map(|addrs| addrs.map(|a| a.ip()).collect::<Vec<_>>())
    })
    .await
    .map_err(|e| AppError::external("http", format!("egress resolve failed: {e}")))?
    .map_err(|e| AppError::external("http", format!("egress resolve failed: {e}")))
}

/// The **pinning** resolver (F-8): reqwest asks it for every name, so the
/// address the client connects to is the address the policy checked ✓ — a
/// DNS answer that changes between the check and the connect (a rebind)
/// cannot slip through ✓.
///
/// The check runs here, at the only place the connection's address is
/// decided ✓ — which also means **every redirect hop** is checked ✓ (each
/// hop resolves again ✓ ✓).
pub struct PolicyResolver {
    policy: EgressPolicy,
}

impl PolicyResolver {
    pub fn new(policy: EgressPolicy) -> Self {
        Self { policy }
    }
}

impl reqwest::dns::Resolve for PolicyResolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let host = name.as_str().to_string();
        let policy = self.policy.clone();
        Box::pin(async move {
            // The operator's allowlist outranks the private refusal ✓ —
            // a listed NAME that resolves to a private address is exactly
            // what the list is for ✓.
            let refuses = policy.refuse_private_targets && !policy.allows_host(&host);
            // A literal address needs no lookup ✓ — in ANY normalised
            // form ✓ (decimal/hex/octal/short ✓ ✓).
            if let Some(ip) = literal_address(&host) {
                if refuses && EgressPolicy::refuses_address(&ip) {
                    return Err(Box::<dyn std::error::Error + Send + Sync>::from(format!(
                        "egress policy refused {host}"
                    )));
                }
                return Ok(Box::new(vec![std::net::SocketAddr::new(ip, 0)].into_iter())
                    as reqwest::dns::Addrs);
            }
            if refuses && EgressPolicy::refuses_host_name(&host) {
                // `localhost` is loopback whatever the resolver says ✓.
                return Err(Box::<dyn std::error::Error + Send + Sync>::from(format!(
                    "egress policy refused {host}"
                )));
            }
            let addrs = resolve_host(&host, 0).await.map_err(
                |e| -> Box<dyn std::error::Error + Send + Sync> {
                    Box::new(std::io::Error::other(e.public_message))
                },
            )?;
            if refuses {
                for ip in &addrs {
                    if EgressPolicy::refuses_address(ip) {
                        return Err(Box::<dyn std::error::Error + Send + Sync>::from(format!(
                            "egress policy refused {host}"
                        )));
                    }
                }
            }
            Ok(Box::new(
                addrs
                    .into_iter()
                    .map(|ip| std::net::SocketAddr::new(ip, 0))
                    .collect::<Vec<_>>()
                    .into_iter(),
            ) as reqwest::dns::Addrs)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_private_ranges_are_refused() {
        for ip in [
            "127.0.0.1",
            "10.0.0.5",
            "172.16.4.4",
            "192.168.1.1",
            "169.254.169.254", // the cloud metadata service
            "0.0.0.0",
            "100.64.0.1", // carrier-grade NAT
            "::1",
            "fd00::1",
            "fe80::1",
            "::ffff:127.0.0.1",
        ] {
            assert!(
                EgressPolicy::refuses_address(&ip.parse().unwrap()),
                "{ip} must be refused"
            );
        }
        for ip in [
            "93.184.216.34",
            "8.8.8.8",
            "2606:2800:220:1:248:1893:25c8:1946",
        ] {
            assert!(
                !EgressPolicy::refuses_address(&ip.parse().unwrap()),
                "{ip} must be reachable"
            );
        }
    }

    #[test]
    fn the_allowlist_matches_exactly_or_by_suffix() {
        let policy = EgressPolicy {
            refuse_private_targets: true,
            allowed_hosts: vec![".internal.example".into(), "api.local".into()],
        };
        assert!(policy.allows_host("internal.example"));
        assert!(policy.allows_host("a.internal.example"));
        assert!(policy.allows_host("api.local"));
        assert!(!policy.allows_host("evil-internal.example"));
        assert!(!policy.allows_host("internal.example.evil.com"));
    }

    /// **F-8**: the PINNING resolver is the soundness anchor — it is the only
    /// resolver the client has ✓, so the address it refuses is the address
    /// the client would have dialled ✓. A literal private address is
    /// refused ✓, and a NAME that resolves to a private address is refused
    /// too ✓ (the rebind's payload ✓).
    #[tokio::test]
    async fn the_pinning_resolver_refuses_a_private_answer() {
        use reqwest::dns::{Name, Resolve};

        let refusing = PolicyResolver::new(EgressPolicy {
            refuse_private_targets: true,
            allowed_hosts: Vec::new(),
        });

        // A literal private address ✓.
        let literal: Name = "127.0.0.1".parse().expect("a valid name");
        let err = match refusing.resolve(literal).await {
            Ok(_) => panic!("a private address must be refused"),
            Err(e) => e,
        };
        assert!(
            err.to_string().contains("egress policy refused"),
            "the refusal names the policy: {err}"
        );

        // A NAME whose resolution is private ✓ (localhost ✓) ✓.
        let name: Name = "localhost".parse().expect("a valid name");
        let err = match refusing.resolve(name).await {
            Ok(_) => panic!("a private resolution must be refused"),
            Err(e) => e,
        };
        assert!(
            err.to_string().contains("egress policy refused"),
            "the refusal names the policy: {err}"
        );

        // A public address is returned ✓ — the resolver is not a blanket
        // refusal ✓.
        let public: Name = "93.184.216.34".parse().expect("a valid name");
        let addrs = refusing
            .resolve(public)
            .await
            .expect("a public address resolves");
        assert_eq!(
            addrs.count(),
            1,
            "the checked address is the one the client dials"
        );

        // With the policy explicitly permissive the resolver is
        // transparent ✓ — but the DEFAULT now refuses (MNC-007) ✓.
        let permissive = PolicyResolver::new(EgressPolicy {
            refuse_private_targets: false,
            allowed_hosts: Vec::new(),
        });
        let literal: Name = "127.0.0.1".parse().expect("a valid name");
        assert!(
            permissive.resolve(literal).await.is_ok(),
            "an opted-out policy does not refuse anything"
        );
        let by_default = PolicyResolver::new(EgressPolicy::default());
        let literal: Name = "127.0.0.1".parse().expect("a valid name");
        assert!(
            by_default.resolve(literal).await.is_err(),
            "the default policy refuses a private literal (MNC-007)"
        );

        // The `localhost` NAME is refused without trusting the resolver ✓,
        // and an allowlisted host passes the resolver even when private ✓
        // (the list is the operator's escape hatch at the dial step too ✓).
        let name: Name = "localhost".parse().expect("a valid name");
        assert!(
            by_default.resolve(name).await.is_err(),
            "localhost is loopback"
        );
        let listed = PolicyResolver::new(EgressPolicy {
            refuse_private_targets: true,
            allowed_hosts: vec!["localhost".into()],
        });
        let name: Name = "localhost".parse().expect("a valid name");
        assert!(
            listed.resolve(name).await.is_ok(),
            "an allowlisted host is reachable whatever it resolves to"
        );
    }

    /// **MNC-007 — the literal-address matrix.** A tenant who supplies
    /// `http://2130706433/` reaches `127.0.0.1` through a real resolver ✓,
    /// so the normalised forms must be refused at every check ✓. Twelve
    /// literal-target cases ✓ covering decimal ✓ hex ✓ octal ✓ short-form ✓
    /// IPv6-mapped ✓ and public addresses that must STAY reachable ✓.
    #[test]
    fn mnc_007_obfuscated_literals_land_in_the_same_refusal() {
        let refused = [
            "127.0.0.1",
            "127.1",               // short-form loopback ✓
            "2130706433",          // decimal 127.0.0.1 ✓
            "0x7f000001",          // hex 127.0.0.1 ✓
            "0177.0.0.1",          // octal first component ✓
            "10.20.30.40",         // RFC1918 ✓
            "172.16.0.1",          // RFC1918 ✓
            "192.168.64.2",        // RFC1918 ✓
            "169.254.169.254",     // the metadata service ✓
            "2852039166",          // decimal 169.254.169.254 ✓
            "0251.0376.0251.0376", // octal 169.254.169.254 ✓
            "100.64.0.7",          // CGNAT ✓
            "0.0.0.0",
            "255.255.255.255",
            "::1",
            "fd00::1",
            "fe80::1",
            "::ffff:127.0.0.1", // IPv4-mapped loopback ✓
        ];
        for host in refused {
            assert!(
                EgressPolicy::refuses_host_without_lookup(host),
                "{host} must be refused as a literal target"
            );
        }
        // The bracketed/port forms a URL authority can carry ✓.
        assert!(EgressPolicy::refuses_host_without_lookup(
            &url_host("https://[::1]:8443/hook").unwrap()
        ));
        assert!(EgressPolicy::refuses_host_without_lookup(
            &url_host("https://2130706433:443/hook").unwrap()
        ));
        for host in [
            "93.184.216.34",
            "8.8.8.8",
            "2606:2800:220:1:248:1893:25c8:1946",
            "api.example.com",
            "hooks.internal.example", // a NAME — the store cannot judge it; the resolver does
        ] {
            assert!(
                !EgressPolicy::refuses_host_without_lookup(host),
                "{host} must stay reachable at the literal step"
            );
        }
        // The normalisation is exact: the obfuscated forms ARE the
        // canonical address the resolver would dial ✓.
        assert_eq!(
            literal_address("2130706433"),
            literal_address("127.0.0.1"),
            "decimal form resolves to the same address"
        );
        assert_eq!(literal_address("0x7f.1"), literal_address("127.0.0.1"));
        assert_eq!(literal_address("0177.1"), literal_address("127.0.0.1"));
        assert_eq!(
            literal_address("169.254.169.254"),
            literal_address("2852039166")
        );
    }

    #[test]
    fn url_host_extracts_the_authority_host() {
        assert_eq!(
            url_host("https://example.com/hook").as_deref(),
            Some("example.com")
        );
        assert_eq!(
            url_host("https://example.com:8443/hook").as_deref(),
            Some("example.com")
        );
        assert_eq!(
            url_host("https://user:pass@example.com/x").as_deref(),
            Some("example.com")
        );
        assert_eq!(url_host("https://[::1]:80/x").as_deref(), Some("::1"));
        assert_eq!(
            url_host("https://2130706433").as_deref(),
            Some("2130706433")
        );
        assert_eq!(url_host("not a url"), None);
        assert_eq!(url_host("https:///hook"), None);
    }

    /// **MNC-007** — the default posture refuses ✓; opting out is the
    /// explicit, documented escape ✓.
    #[test]
    fn the_default_policy_refuses_private_targets() {
        assert!(EgressPolicy::default().refuse_private_targets);
        let parsed: EgressPolicy = serde_json::from_value(serde_json::json!({})).unwrap();
        assert!(
            parsed.refuse_private_targets,
            "a config that says nothing still refuses (secure by default)"
        );
        let opted_out: EgressPolicy =
            serde_json::from_value(serde_json::json!({"refuse_private_targets": false})).unwrap();
        assert!(!opted_out.refuse_private_targets);
    }
}
