//! P9b.5: Starter lockfile (`.kelson/starter.lock`) and three-way update engine (`MNC-P9b-4`).
//!
//! # Profiles and starters
//!
//! RFC §10 names five profiles — `minimal / modular / enterprise / worker /
//! api-only` — and one starter spelling, `--starter name@channel`. Before this
//! module carried them, the CLI accepted `starter / saas / business /
//! enterprise` (`main.rs`'s clap `value_parser`) and parsed `--starter` only to
//! throw it away: the identity that landed in `.kelson/starter.lock` was a
//! constant, not the template the developer selected.
//!
//! Two rules keep the selection honest:
//!
//! * **One canonical spelling per profile.** [`Profile::parse`] is the only
//!   place a profile string becomes a profile, so no caller can invent a sixth
//!   name or silently map two spellings to different behaviour. The four
//!   pre-RFC names stay as documented aliases ([`Profile::alias_of`]) so no
//!   existing invocation breaks.
//! * **The selection is recorded, not inferred.** [`resolve_starter`] turns
//!   `name@channel` into a [`StarterSelection`] whose digest is the SHA-256 of
//!   the template the generator is about to write. A lockfile that names a
//!   template the project does not contain is a lie the update engine would
//!   later act on.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StarterLock {
    pub schema: String,
    pub starter: String,
    pub version: String,
    pub channel: String,
    pub digest: String,
    pub generator_version: String,
}

impl StarterLock {
    pub fn new(
        starter: impl Into<String>,
        version: impl Into<String>,
        channel: impl Into<String>,
        digest: impl Into<String>,
    ) -> Self {
        Self {
            schema: "keel.starter-lock/1".to_string(),
            starter: starter.into(),
            version: version.into(),
            channel: channel.into(),
            digest: digest.into(),
            generator_version: env!("CARGO_PKG_VERSION").to_string(),
        }
    }

    /// Record a resolved [`StarterSelection`] — the identity, version and
    /// digest of the template actually selected by `--starter`.
    pub fn from_selection(selection: &StarterSelection) -> Self {
        Self::new(
            &selection.name,
            &selection.version,
            selection.channel.as_str(),
            &selection.digest,
        )
    }
}

// ---------------------------------------------------------------------------
// Profiles (RFC §10)
// ---------------------------------------------------------------------------

/// The five profiles RFC §10 names, in the order the RFC lists them.
///
/// `Enterprise` is both an RFC name and one of the four pre-RFC names, which is
/// why it needs no alias.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Profile {
    /// The smallest application that boots: one route, no modules.
    Minimal,
    /// A modular monolith: `modules/` discovery is wired up.
    Modular,
    /// The full composition: every adapter class enabled.
    Enterprise,
    /// A queue/worker process: no HTTP ingress of its own.
    Worker,
    /// An HTTP API with no view layer.
    ApiOnly,
}

impl Profile {
    /// Every profile, in RFC §10's order.
    pub const ALL: &'static [Profile] = &[
        Profile::Minimal,
        Profile::Modular,
        Profile::Enterprise,
        Profile::Worker,
        Profile::ApiOnly,
    ];

    /// The canonical spelling written into a manifest or a lockfile.
    pub fn as_str(self) -> &'static str {
        match self {
            Profile::Minimal => "minimal",
            Profile::Modular => "modular",
            Profile::Enterprise => "enterprise",
            Profile::Worker => "worker",
            Profile::ApiOnly => "api-only",
        }
    }

    /// The pre-RFC name this profile accepts as an alias, if any.
    ///
    /// The four names the CLI shipped (`starter / saas / business /
    /// enterprise`) are kept so no documented invocation breaks. Each maps to
    /// the RFC profile with the same shape:
    ///
    /// | Legacy | RFC §10 |
    /// | --- | --- |
    /// | `starter` | `minimal` |
    /// | `saas` | `modular` |
    /// | `business` | `api-only` |
    /// | `enterprise` | `enterprise` |
    pub fn alias_of(self) -> Option<&'static str> {
        match self {
            Profile::Minimal => Some("starter"),
            Profile::Modular => Some("saas"),
            Profile::ApiOnly => Some("business"),
            Profile::Enterprise => None,
            Profile::Worker => None,
        }
    }

    /// Resolve an operator's spelling to a profile.
    ///
    /// Accepts the canonical RFC §10 name and the documented legacy alias.
    /// Returns `None` for anything else — an unknown profile must be refused
    /// with a diagnostic naming the accepted set, never silently defaulted.
    pub fn parse(raw: &str) -> Option<Profile> {
        let needle = raw.trim().to_ascii_lowercase();
        Profile::ALL.iter().copied().find(|profile| {
            profile.as_str() == needle || profile.alias_of() == Some(needle.as_str())
        })
    }

    /// The accepted spellings, canonical first, for an error message.
    pub fn accepted_spellings() -> Vec<String> {
        let mut out = Vec::new();
        for profile in Profile::ALL {
            out.push(profile.as_str().to_string());
            if let Some(alias) = profile.alias_of() {
                out.push(alias.to_string());
            }
        }
        out
    }
}

impl std::fmt::Display for Profile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The profile's default starter identity, `name@channel`.
///
/// The starter a profile selects is the template the generator materializes;
/// naming it here (rather than in the console) is what lets `--starter` and
/// `--profile` agree by default instead of only when the operator passes both.
pub fn default_starter_for(profile: Profile) -> &'static str {
    match profile {
        Profile::Minimal => "minimal@stable",
        Profile::Modular => "modular@stable",
        Profile::Enterprise => "enterprise@stable",
        Profile::Worker => "worker@stable",
        Profile::ApiOnly => "api-only@stable",
    }
}

// ---------------------------------------------------------------------------
// Starters (`--starter name@channel`)
// ---------------------------------------------------------------------------

/// The channels a starter reference may name.
///
/// A closed set, because a channel decides which template body a project
/// receives; an unknown channel is refused rather than treated as `stable`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Channel {
    Stable,
    Beta,
    Edge,
}

impl Channel {
    pub const ALL: &'static [Channel] = &[Channel::Stable, Channel::Beta, Channel::Edge];

    pub fn as_str(self) -> &'static str {
        match self {
            Channel::Stable => "stable",
            Channel::Beta => "beta",
            Channel::Edge => "edge",
        }
    }

    pub fn parse(raw: &str) -> Option<Channel> {
        let needle = raw.trim().to_ascii_lowercase();
        Channel::ALL.iter().copied().find(|c| c.as_str() == needle)
    }
}

/// A starter reference that could not be resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StarterRefusal {
    /// The offending `--starter` value.
    pub raw: String,
    /// Why it was refused.
    pub reason: String,
    /// What was accepted instead.
    pub accepted: String,
}

impl StarterRefusal {
    fn new(raw: &str, reason: impl Into<String>, accepted: impl Into<String>) -> Self {
        Self {
            raw: raw.to_string(),
            reason: reason.into(),
            accepted: accepted.into(),
        }
    }
}

/// A resolved `--starter name@channel` selection: what the project records in
/// `.kelson/starter.lock` and what the generator materializes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StarterSelection {
    /// The starter's identity (`minimal`, `modular`, ...).
    pub name: String,
    /// The channel the identity was selected on (`stable`, `beta`, `edge`).
    pub channel: Channel,
    /// The template version materialized.
    pub version: String,
    /// SHA-256 of the template body, lowercase hex.
    pub digest: String,
}

impl StarterSelection {
    /// The `name@channel` spelling recorded in a summary or a message.
    pub fn spelling(&self) -> String {
        format!("{}@{}", self.name, self.channel.as_str())
    }
}

impl std::fmt::Display for StarterSelection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.spelling())
    }
}

/// Split a `--starter` value into its name and channel.
///
/// `name@channel` is the documented form; a bare `name` selects `stable`, which
/// is what the previous implementation silently did for every input. An empty
/// name, a missing channel or a repeated `@` is refused.
pub fn parse_starter_ref(raw: &str) -> Result<(String, Channel), StarterRefusal> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(StarterRefusal::new(
            raw,
            "the starter reference is empty",
            "name@channel, e.g. minimal@stable",
        ));
    }
    let mut parts = trimmed.split('@');
    let name = parts.next().unwrap_or_default().trim();
    let channel = parts.next().map(str::trim);
    if parts.next().is_some() {
        return Err(StarterRefusal::new(
            raw,
            "the starter reference has more than one '@'",
            "name@channel, e.g. minimal@stable",
        ));
    }
    if name.is_empty() {
        return Err(StarterRefusal::new(
            raw,
            "the starter reference has no name before '@'",
            "name@channel, e.g. minimal@stable",
        ));
    }
    // The name is a template identity, not a path: it must not be able to name
    // a directory outside the template tree.
    if name.contains(['/', '\\']) || name.contains("..") || name.contains(':') {
        return Err(StarterRefusal::new(
            raw,
            format!("the starter name {name:?} contains a path separator or '..'"),
            "a bare starter identity such as minimal",
        ));
    }
    let channel = match channel {
        None => Channel::Stable,
        Some("") => Channel::Stable,
        Some(value) => Channel::parse(value).ok_or_else(|| {
            StarterRefusal::new(
                raw,
                format!("unknown channel {value:?}"),
                "channel is one of stable, beta, edge",
            )
        })?,
    };
    Ok((name.to_string(), channel))
}

/// Resolve `--starter` into a [`StarterSelection`] whose digest pins the
/// template body.
///
/// `template_digest_source` is the rendered template the generator is about to
/// write (for the in-code scaffold, the concatenation of every generated file).
/// The digest is taken over it so the lockfile records **what the project
/// contains**, not what the console hoped it contained.
pub fn resolve_starter(
    raw: &str,
    template_digest_source: &str,
) -> Result<StarterSelection, StarterRefusal> {
    let (name, channel) = parse_starter_ref(raw)?;
    // The starter identity and the template must agree: a `--starter
    // custom@stable` that materializes the modular template would record an
    // identity the project does not have.
    if !matches!(
        name.as_str(),
        "minimal" | "modular" | "enterprise" | "worker" | "api-only"
    ) {
        return Err(StarterRefusal::new(
            raw,
            format!("{name:?} is not a starter this generator can materialize"),
            "identity is one of minimal, modular, enterprise, worker, api-only",
        ));
    }
    Ok(StarterSelection {
        name,
        channel,
        version: template_version(),
        digest: sha256_hex(template_digest_source.as_bytes()),
    })
}

/// Resolve a starter for a profile when the operator did not pass `--starter`.
///
/// The profile's own default identity, on the stable channel.
pub fn resolve_default_starter(profile: Profile, template_digest_source: &str) -> StarterSelection {
    let (name, channel) = parse_starter_ref(default_starter_for(profile))
        .expect("every profile's default starter reference is well formed");
    StarterSelection {
        name,
        channel,
        version: template_version(),
        digest: sha256_hex(template_digest_source.as_bytes()),
    }
}

/// Resolve `--starter` for a profile, treating the CLI's default as "unset".
///
/// `kelson new`'s `--starter` has `default_value = "minimal@stable"`, so the
/// console cannot tell "left at the default" from "explicitly asked for
/// minimal". Passing the *resolved profile's* default spelling as
/// `cli_default` is what closes that gap without changing the flag's type:
///
/// * `--profile modular` with no `--starter` gives `modular@stable`, not
///   `minimal@stable` — the two flags otherwise disagree, and the project
///   records a starter it does not contain.
/// * `--profile modular --starter minimal@stable` is a deliberate request for
///   a minimal starter and is honoured.
///
/// Prefer [`resolve_starter`] with a genuinely optional value where the caller
/// has one.
pub fn resolve_starter_for_profile(
    raw: &str,
    profile: Profile,
    cli_default: &str,
    template_digest_source: &str,
) -> Result<StarterSelection, StarterRefusal> {
    let wanted = raw.trim();
    let is_the_flag_default = wanted == cli_default.trim();
    let is_the_profile_identity = parse_starter_ref(wanted)
        .map(|(name, _)| name == profile.as_str())
        .unwrap_or(false);
    if wanted.is_empty() || (is_the_flag_default && !is_the_profile_identity) {
        return Ok(resolve_default_starter(profile, template_digest_source));
    }
    resolve_starter(wanted, template_digest_source)
}

/// The template version `kelson new` materializes.
///
/// Bumped when a generated file changes shape in a way an update must notice.
pub fn template_version() -> String {
    "0.1.0".to_string()
}

/// Lowercase hex SHA-256, the digest spelling `.kelson/starter.lock` records.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

// ---------------------------------------------------------------------------
// Three-way update engine
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileOwnership {
    StarterManaged,
    UserOwned,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreeWayReport {
    pub updated: Vec<String>,
    pub preserved_user_files: Vec<String>,
    pub conflicts: Vec<String>,
}

/// Three-way starter update (`MNC-P9b-4`): never wholesale-replaces user-modified or `UserOwned` files.
pub fn three_way_update(
    base: &BTreeMap<String, String>,
    current: &mut BTreeMap<String, String>,
    target: &BTreeMap<String, String>,
    ownership: &BTreeMap<String, FileOwnership>,
) -> ThreeWayReport {
    let mut report = ThreeWayReport {
        updated: Vec::new(),
        preserved_user_files: Vec::new(),
        conflicts: Vec::new(),
    };

    for (path, new_content) in target {
        if ownership.get(path) == Some(&FileOwnership::UserOwned) {
            report.preserved_user_files.push(path.clone());
            continue;
        }
        let base_content = base.get(path);
        let cur_content = current.get(path);
        match (base_content, cur_content) {
            (Some(b), Some(c)) if b != c && new_content != c => {
                // Both user and upstream modified this file -> preserve user file and report conflict.
                report.preserved_user_files.push(path.clone());
                report.conflicts.push(path.clone());
            }
            _ => {
                current.insert(path.clone(), new_content.clone());
                report.updated.push(path.clone());
            }
        }
    }

    report
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc_10_profiles_resolve_from_their_canonical_names() {
        for expected in Profile::ALL {
            assert_eq!(
                Profile::parse(expected.as_str()),
                Some(*expected),
                "the canonical spelling must resolve to its own profile"
            );
        }
        assert_eq!(Profile::ALL.len(), 5, "RFC §10 names exactly five profiles");
    }

    #[test]
    fn the_legacy_profile_names_still_resolve() {
        // Every pre-RFC spelling the CLI shipped must keep working: no
        // documented invocation may break because the RFC renamed a profile.
        assert_eq!(Profile::parse("starter"), Some(Profile::Minimal));
        assert_eq!(Profile::parse("saas"), Some(Profile::Modular));
        assert_eq!(Profile::parse("business"), Some(Profile::ApiOnly));
        assert_eq!(Profile::parse("enterprise"), Some(Profile::Enterprise));
    }

    #[test]
    fn an_unknown_profile_is_refused_rather_than_defaulted() {
        assert_eq!(Profile::parse("production"), None);
        assert_eq!(Profile::parse(""), None);
        assert_eq!(
            Profile::parse("minimal "),
            Some(Profile::Minimal),
            "trimmed"
        );
        assert_eq!(
            Profile::parse("MINIMAL"),
            Some(Profile::Minimal),
            "case-insensitive"
        );
    }

    #[test]
    fn every_alias_is_itself_a_spelling_that_parses_back() {
        // An alias that does not round-trip is a name one half of the CLI
        // accepts and the other half rejects.
        for profile in Profile::ALL {
            if let Some(alias) = profile.alias_of() {
                assert_eq!(
                    Profile::parse(alias),
                    Some(*profile),
                    "alias {alias:?} does not round-trip"
                );
            }
        }
    }

    #[test]
    fn a_bare_starter_name_selects_the_stable_channel() {
        assert_eq!(
            parse_starter_ref("minimal").unwrap(),
            ("minimal".to_string(), Channel::Stable)
        );
        assert_eq!(
            parse_starter_ref("minimal@stable").unwrap(),
            ("minimal".to_string(), Channel::Stable)
        );
        assert_eq!(
            parse_starter_ref("modular@beta").unwrap(),
            ("modular".to_string(), Channel::Beta)
        );
    }

    #[test]
    fn a_malformed_or_unknown_starter_reference_is_refused() {
        assert!(parse_starter_ref("").is_err(), "empty is refused");
        assert!(parse_starter_ref("@stable").is_err(), "no name is refused");
        assert!(
            parse_starter_ref("minimal@nightly").is_err(),
            "unknown channel"
        );
        assert!(parse_starter_ref("a@b@c").is_err(), "two '@' is refused");
        assert!(parse_starter_ref("../evil@stable").is_err(), "path escape");
        assert!(parse_starter_ref("a/b@stable").is_err(), "path separator");
    }

    #[test]
    fn the_selection_digest_pins_the_template_body() {
        let one = resolve_starter("minimal@stable", "template body A").unwrap();
        let two = resolve_starter("minimal@stable", "template body B").unwrap();
        assert_ne!(
            one.digest, two.digest,
            "a different template must produce a different digest"
        );
        assert_eq!(
            one.digest,
            sha256_hex(b"template body A"),
            "the digest is the SHA-256 of the template body"
        );
        assert_eq!(one.digest.len(), 64);
        assert_eq!(one.version, template_version());
        assert_eq!(one.channel, Channel::Stable);
    }

    #[test]
    fn a_starter_this_generator_cannot_materialize_is_refused() {
        // Recording an identity the project does not contain is exactly the
        // defect this module exists to close.
        assert!(resolve_starter("custom@stable", "body").is_err());
    }

    #[test]
    fn the_lock_records_the_selected_identity_version_and_digest() {
        let selection = resolve_starter("modular@beta", "template body").unwrap();
        let lock = StarterLock::from_selection(&selection);
        assert_eq!(lock.schema, "keel.starter-lock/1");
        assert_eq!(lock.starter, "modular");
        assert_eq!(lock.channel, "beta");
        assert_eq!(lock.version, selection.version);
        assert_eq!(lock.digest, selection.digest);
        assert_eq!(lock.generator_version, env!("CARGO_PKG_VERSION"));
        // The round trip a later `kelson upgrade` performs.
        let encoded = serde_json::to_string(&lock).unwrap();
        let decoded: StarterLock = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded, lock);
    }

    #[test]
    fn every_profile_has_a_default_starter_that_resolves() {
        for profile in Profile::ALL {
            let selection = resolve_default_starter(*profile, "body");
            assert_eq!(selection.name, profile.as_str());
            assert_eq!(selection.channel, Channel::Stable);
            assert_eq!(selection.digest, sha256_hex(b"body"));
        }
    }

    /// The two flags must agree. `--profile modular` alone must not record a
    /// `minimal@stable` starter, or the project claims a template it does not
    /// contain.
    #[test]
    fn the_profile_selects_its_own_starter_when_the_flag_is_at_its_default() {
        let selection = resolve_starter_for_profile(
            "minimal@stable",
            Profile::Modular,
            "minimal@stable",
            "body",
        )
        .expect("the default is honoured as unset");
        assert_eq!(selection.name, "modular", "the profile decides the starter");
        assert_eq!(selection.spelling(), "modular@stable");
    }

    #[test]
    fn an_explicit_starter_is_honoured_even_against_the_profile() {
        // Asking for minimal on a modular profile is deliberate -> honoured.
        let selection =
            resolve_starter_for_profile("minimal@beta", Profile::Modular, "minimal@stable", "body")
                .expect("an explicit starter resolves");
        assert_eq!(selection.name, "minimal");
        assert_eq!(selection.channel, Channel::Beta);
        // And asking for the profile's own identity explicitly is the same
        // selection the default would have produced.
        let explicit = resolve_starter_for_profile(
            "modular@stable",
            Profile::Modular,
            "minimal@stable",
            "body",
        )
        .expect("the profile's own identity resolves");
        assert_eq!(explicit.spelling(), "modular@stable");
    }

    #[test]
    fn a_refusal_names_what_was_accepted() {
        let refusal = parse_starter_ref("minimal@nightly").expect_err("unknown channel");
        assert_eq!(refusal.raw, "minimal@nightly");
        assert!(refusal.reason.contains("nightly"), "{}", refusal.reason);
        assert!(
            refusal.accepted.contains("stable"),
            "a refusal must say what is accepted: {}",
            refusal.accepted
        );
    }

    #[test]
    fn the_selection_spelling_is_name_at_channel() {
        let selection = resolve_starter("api-only@edge", "body").unwrap();
        assert_eq!(selection.spelling(), "api-only@edge");
        assert_eq!(selection.to_string(), "api-only@edge");
    }
}
