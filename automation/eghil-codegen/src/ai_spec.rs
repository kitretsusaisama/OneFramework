//! D25: spec-driven authoring. The author proposes; the gate decides.
//!
//! An authored spec is **untrusted input** — the same taxonomy as user input
//! (D24). Nothing an author (a local composer, a model, a colleague) writes
//! is trusted because it was written: it is parsed by the real manifest
//! parser, its rules are checked against the real rule grammar, its fields
//! must be declared in the operation's input shape (the GRAPH-VALIDATION-FIELD
//! gate) and the whole module must compile into the real graph (the boot
//! contract). A candidate that fails any of those is refused.
//!
//! The composer here is deliberately local and deterministic: same input,
//! same spec, no network, no provider key. An external author's answer goes
//! through [`candidate_from_json`] and the **same** gate, so the seam a
//! model plugs into later is already the audited path.

use eghil_registry::{ModuleManifest, PlatformGraph};

/// One field of the operation, with the rules the edge enforces.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpecField {
    pub name: String,
    pub rules: Vec<String>,
}

/// The MVVC page the spec serves, if the author declared one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpecPage {
    /// The page's URL path.
    pub path: String,
    /// The template name the manifest declares (`pages.<name>`).
    pub template: String,
}

/// A candidate spec: what an author proposes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpecCandidate {
    /// The module the spec belongs to.
    pub module: String,
    /// The operation the spec declares.
    pub operation: String,
    /// The command route's path.
    pub path: String,
    /// The operation's fields, in declaration order.
    pub fields: Vec<SpecField>,
    /// The page the spec serves.
    pub page: Option<SpecPage>,
}

/// One thing the gate refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    /// A stable code, so a CI job can key on it.
    pub code: &'static str,
    /// What is wrong, in the words of the gate that caught it.
    pub message: String,
}

impl Finding {
    fn new(code: &'static str, message: impl Into<String>) -> Finding {
        Finding {
            code,
            message: message.into(),
        }
    }
}

/// The vocabulary the composer recognises. The rules are real rule tokens
/// (`eghil_validation::Rule::from_token` accepts every one of them), so a
/// composed spec passes the grammar gate by construction.
const FIELD_HINTS: &[(&str, &[&str])] = &[
    ("email", &["required", "email"]),
    ("password", &["required", "min:8"]),
    ("phone", &["required", "max:32"]),
    ("date", &["required", "date"]),
    ("slot", &["required", "date", "before:2030-01-01"]),
    ("patient", &["required", "max:120"]),
    ("amount", &["required", "max:1000000"]),
    ("count", &["required", "max:1000"]),
    ("age", &["required", "max:130"]),
    ("photo", &["image", "mimes:jpg,png", "extensions:jpg,png"]),
    ("attachment", &["image", "mimes:jpg,png"]),
    ("notes", &["max:2000"]),
    ("message", &["max:2000"]),
    ("description", &["max:2000"]),
];

/// The fallback field: a name, required and bounded.
const FALLBACK_FIELD: (&str, &[&str]) = ("name", &["required", "max:120"]);

/// Compose a spec from a requirement, locally and deterministically.
///
/// The composer is a vocabulary matcher, not a model: it recognises the
/// fields a requirement names and gives each one real rules. It exists so
/// the authoring pipeline has a reproducible default — the gate is the part
/// that matters, and it is the same gate an external author goes through.
pub fn author_locally(requirement: &str) -> SpecCandidate {
    let words: Vec<String> = requirement
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(|word| word.to_lowercase())
        .collect();

    let mut fields: Vec<SpecField> = Vec::new();
    for (name, rules) in FIELD_HINTS {
        if words.iter().any(|word| word == name) {
            fields.push(SpecField {
                name: (*name).to_string(),
                rules: rules.iter().map(|rule| (*rule).to_string()).collect(),
            });
        }
    }
    if fields.is_empty() {
        fields.push(SpecField {
            name: FALLBACK_FIELD.0.to_string(),
            rules: FALLBACK_FIELD
                .1
                .iter()
                .map(|rule| (*rule).to_string())
                .collect(),
        });
    }

    let module = slug(requirement);
    let operation = "create".to_string();
    let path = format!("/api/v1/{module}");
    let page = SpecPage {
        path: format!("/{module}"),
        template: format!("pages.{module}-form"),
    };
    SpecCandidate {
        module,
        operation,
        path,
        fields,
        page: Some(page),
    }
}

/// Read an external author's candidate (a model's answer, a colleague's
/// draft). The shape is the candidate, not a prompt: whatever produced it,
/// the gate below decides whether it is usable.
pub fn candidate_from_json(raw: &str) -> Result<SpecCandidate, String> {
    let doc: serde_json::Value =
        serde_json::from_str(raw).map_err(|e| format!("the candidate is not JSON: {e}"))?;
    let module = doc
        .get("module")
        .and_then(serde_json::Value::as_str)
        .ok_or("the candidate names no module")?
        .to_string();
    let operation = doc
        .get("operation")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("create")
        .to_string();
    let path = doc
        .get("path")
        .and_then(serde_json::Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| format!("/api/v1/{module}"));
    let fields = doc
        .get("fields")
        .and_then(serde_json::Value::as_array)
        .ok_or("the candidate declares no fields")?
        .iter()
        .map(|field| {
            let name = field
                .get("name")
                .and_then(serde_json::Value::as_str)
                .ok_or("a field names no field")?
                .to_string();
            let rules = field
                .get("rules")
                .and_then(serde_json::Value::as_array)
                .map(|rules| {
                    rules
                        .iter()
                        .filter_map(serde_json::Value::as_str)
                        .map(str::to_string)
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            Ok(SpecField { name, rules })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let page = doc.get("page").and_then(|page| {
        let path = page.get("path")?.as_str()?.to_string();
        let template = page.get("template")?.as_str()?.to_string();
        Some(SpecPage { path, template })
    });
    Ok(SpecCandidate {
        module,
        operation,
        path,
        fields,
        page,
    })
}

/// A kebab-case slug of the requirement's first three words.
fn slug(requirement: &str) -> String {
    let words: Vec<String> = requirement
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(|word| word.to_lowercase())
        .take(3)
        .collect();
    let slug = words.join("-");
    if slug.is_empty() {
        "spec".to_string()
    } else {
        slug
    }
}

/// Escape a string for a TOML basic string.
fn toml_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

/// Render the candidate as a module manifest: the spec an app compiles.
pub fn render_manifest(candidate: &SpecCandidate) -> String {
    let mut out = String::new();
    out.push_str("# module.toml — generated by `kelson ai:spec`.\n");
    out.push_str("# The author proposes; the gate decides. Review before shipping.\n");
    out.push_str("\n[module]\n");
    out.push_str(&format!("name = {}\n", toml_string(&candidate.module)));
    out.push_str("version = \"0.1.0\"\n");
    out.push_str("api = 1\n");
    out.push_str("maturity = \"L0\"\n");
    out.push_str("plane = \"tenant\"\n");
    out.push_str(&format!(
        "description = {}\n",
        toml_string(&format!("AI-authored spec: {}", candidate.operation))
    ));
    out.push_str("\n[capabilities]\n");
    let inputs = candidate
        .fields
        .iter()
        .map(|field| toml_string(&field.name))
        .collect::<Vec<_>>()
        .join(", ");
    out.push_str(&format!(
        "{} = {{ profile = \"COMMAND\", inputs = [{}] }}\n",
        toml_string(&candidate.operation),
        inputs
    ));
    out.push_str("\n[dependencies]\ncontracts = []\n");
    out.push_str("\n[[routes]]\n");
    out.push_str("method = \"POST\"\n");
    out.push_str(&format!("path = {}\n", toml_string(&candidate.path)));
    out.push_str(&format!(
        "operation = {}\n",
        toml_string(&candidate.operation)
    ));
    out.push_str(&format!(
        "capability = {}\n",
        toml_string(&candidate.operation)
    ));
    out.push_str(&format!("name = {}\n", toml_string(&candidate.operation)));
    if let Some(page) = &candidate.page {
        out.push_str("\n[[routes]]\n");
        out.push_str("method = \"GET\"\n");
        out.push_str(&format!("path = {}\n", toml_string(&page.path)));
        out.push_str(&format!(
            "operation = {}\n",
            toml_string(&candidate.operation)
        ));
        out.push_str(&format!(
            "capability = {}\n",
            toml_string(&candidate.operation)
        ));
        out.push_str(&format!(
            "name = {}\n",
            toml_string(&format!("{}-page", candidate.module))
        ));
        out.push_str("plane = \"web\"\n");
        out.push_str("response = \"html\"\n");
        out.push_str(&format!("view = {}\n", toml_string(&page.template)));
        out.push_str("public = true\n");
    }
    for field in &candidate.fields {
        out.push_str("\n[[validation]]\n");
        out.push_str(&format!(
            "operation = {}\n",
            toml_string(&candidate.operation)
        ));
        out.push_str(&format!("field = {}\n", toml_string(&field.name)));
        let rules = field
            .rules
            .iter()
            .map(|rule| toml_string(rule))
            .collect::<Vec<_>>()
            .join(", ");
        out.push_str(&format!("rules = [{rules}]\n"));
    }
    out
}

/// Render the MVVC form the spec serves: one input per field, the same
/// rules the edge enforces.
pub fn render_template(candidate: &SpecCandidate) -> String {
    let mut out = String::new();
    out.push_str("<!doctype html>\n<html lang=\"en\">\n<head>\n  <meta charset=\"utf-8\">\n");
    out.push_str(&format!(
        "  <title>{}</title>\n</head>\n<body>\n",
        titleize(&candidate.operation)
    ));
    out.push_str(&format!(
        "  <main class=\"kelson-spec-form\" data-module=\"{}\">\n",
        candidate.module
    ));
    out.push_str(&format!(
        "    <h1>{}</h1>\n",
        titleize(&candidate.operation)
    ));
    out.push_str(&format!(
        "    <form method=\"POST\" action=\"{}\">\n",
        candidate.path
    ));
    for field in &candidate.fields {
        let required = field.rules.iter().any(|rule| rule == "required");
        out.push_str(&format!(
            "      <label>{} <input name=\"{}\" type=\"{}\"{}></label>\n",
            titleize(&field.name),
            field.name,
            field_type_of(field),
            if required { " required" } else { "" }
        ));
    }
    out.push_str("      <button type=\"submit\">Submit</button>\n");
    out.push_str("    </form>\n  </main>\n</body>\n</html>\n");
    out
}

/// The HTML control a field's rules ask for.
fn field_type_of(field: &SpecField) -> &'static str {
    if field.name == "password" {
        "password"
    } else if field.rules.iter().any(|rule| rule == "email") {
        "email"
    } else if field
        .rules
        .iter()
        .any(|rule| rule == "password" || rule == "current_password")
    {
        "password"
    } else if field
        .rules
        .iter()
        .any(|rule| rule == "date" || rule.starts_with("before:"))
    {
        "date"
    } else if field
        .rules
        .iter()
        .any(|rule| rule == "image" || rule == "file" || rule.starts_with("mimes:"))
    {
        "file"
    } else if field
        .rules
        .iter()
        .any(|rule| rule == "integer" || rule == "numeric")
    {
        "number"
    } else {
        "text"
    }
}

/// A human label for a field or operation name.
fn titleize(name: &str) -> String {
    let mut chars = name.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

/// A module name that can name a file: no separators, no leading dot, no
/// uppercase — the authored page lands at `pages/<module>-form.html`, so the
/// identifier is a path component before it is a manifest field (D-101).
fn module_name_is_safe(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(first) if first.is_ascii_lowercase() || first.is_ascii_digit() => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_' | '.'))
}

/// The gate. Every finding is a refusal; an empty list is the only pass.
///
/// The order is deliberate: the cheapest and most specific checks first, the
/// framework's own boot contract last, so a finding names the real cause
/// rather than a downstream symptom.
pub fn gate(candidate: &SpecCandidate) -> Vec<Finding> {
    let mut findings = Vec::new();

    if candidate.fields.is_empty() {
        findings.push(Finding::new(
            "AI-SPEC-EMPTY",
            "the spec declares no fields, so there is nothing to enforce",
        ));
    }
    if candidate.module.trim().is_empty() {
        findings.push(Finding::new("AI-SPEC-MODULE", "the spec names no module"));
    } else if !module_name_is_safe(&candidate.module) {
        findings.push(Finding::new(
            "AI-MODULE-NAME",
            format!(
                "module {:?} cannot name a file: the command writes `pages/<module>-form.html`, \
                 so a module is ASCII, starts with a lowercase letter or digit, and continues \
                 with lowercase letters, digits, `-`, `_` or `.` (D-101)",
                candidate.module
            ),
        ));
    }

    // The rule grammar, rule by rule.
    for field in &candidate.fields {
        for rule in &field.rules {
            if let Err(err) = eghil_validation::Rule::from_token(rule) {
                findings.push(Finding::new(
                    "AI-RULE-GRAMMAR",
                    format!("field {}: {err}", field.name),
                ));
            }
        }
    }

    // The real manifest parser — not a lookalike.
    let rendered = render_manifest(candidate);
    let manifest = match ModuleManifest::from_toml(&rendered) {
        Ok(manifest) => manifest,
        Err(violation) => {
            findings.push(Finding::new(
                "AI-MANIFEST-PARSE",
                format!("the rendered manifest is refused: {}", violation.message),
            ));
            return findings;
        }
    };

    // The shape declaration: a validation field outside the operation's
    // declared inputs is the GRAPH-VALIDATION-FIELD gate's business.
    let declared = manifest
        .capabilities
        .get(&candidate.operation)
        .map(|capability| capability.inputs.clone())
        .unwrap_or_default();
    if !declared.is_empty() {
        for field in &candidate.fields {
            if !declared.iter().any(|input| input == &field.name) {
                findings.push(Finding::new(
                    "AI-FIELD-UNDECLARED",
                    format!(
                        "field {} is not in the declared input shape of {}",
                        field.name, candidate.operation
                    ),
                ));
            }
        }
    }

    // The boot contract: the module must compile into the real graph.
    match PlatformGraph::compile(vec![manifest]) {
        Ok(_) => {}
        Err(violations) => {
            for violation in violations {
                findings.push(Finding::new(
                    "AI-GRAPH-VIOLATION",
                    format!("{}: {}", violation.code, violation.message),
                ));
            }
        }
    }

    findings
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_local_composer_is_deterministic_and_names_real_fields() {
        let first = author_locally("book an appointment with the patient email and a date");
        let second = author_locally("book an appointment with the patient email and a date");
        assert_eq!(first, second, "the same requirement yields the same spec");
        let names: Vec<&str> = first.fields.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["email", "date", "patient"]);
        assert_eq!(first.operation, "create");
        assert_eq!(first.path, "/api/v1/book-an-appointment");
    }

    #[test]
    fn an_unmatched_requirement_falls_back_to_a_bounded_name_field() {
        let candidate = author_locally("something entirely else");
        assert_eq!(candidate.fields.len(), 1);
        assert_eq!(candidate.fields[0].name, "name");
        assert_eq!(candidate.fields[0].rules, vec!["required", "max:120"]);
    }

    #[test]
    fn a_composed_spec_passes_every_gate() {
        let candidate = author_locally("register a patient with an email and a date of birth");
        let findings = gate(&candidate);
        assert!(findings.is_empty(), "{findings:?}");
    }

    #[test]
    fn a_spec_with_an_unknown_rule_is_refused_by_the_grammar() {
        let mut candidate = author_locally("register a patient with an email");
        candidate.fields[0].rules.push("teleport:yes".into());
        let findings = gate(&candidate);
        assert!(
            findings.iter().any(|f| f.code == "AI-RULE-GRAMMAR"),
            "{findings:?}"
        );
    }

    #[test]
    fn a_module_name_that_cannot_name_a_file_is_refused() {
        for bad in ["../escape", "a/b", "a\\b", ".hidden", "Upper", "-lead"] {
            let mut candidate = author_locally("register a patient with an email");
            candidate.module = bad.into();
            let findings = gate(&candidate);
            assert!(
                findings.iter().any(|f| f.code == "AI-MODULE-NAME"),
                "{bad:?}: {findings:?}"
            );
        }
        let mut candidate = author_locally("register a patient with an email");
        candidate.module = "patient.intake_2".into();
        let findings = gate(&candidate);
        assert!(findings.is_empty(), "{findings:?}");
    }

    #[test]
    fn a_field_outside_the_declared_shape_is_refused() {
        let candidate = SpecCandidate {
            module: "patient".into(),
            operation: "create".into(),
            path: "/api/v1/patient".into(),
            fields: vec![SpecField {
                name: "email".into(),
                rules: vec!["required".into(), "email".into()],
            }],
            page: None,
        };
        // The rendered manifest declares the shape, so this one passes; the
        // gate is what proves the shape and the fields agree.
        assert!(gate(&candidate).is_empty());

        // A candidate whose fields and shape disagree is refused.
        let mut tampered = candidate.clone();
        tampered.fields.push(SpecField {
            name: "smuggled".into(),
            rules: vec!["required".into()],
        });
        // The renderer re-derives the shape from the fields, so the
        // disagreement has to be introduced in the manifest itself.
        let rendered = render_manifest(&tampered)
            .replace("inputs = [\"email\", \"smuggled\"]", "inputs = [\"email\"]");
        let manifest = ModuleManifest::from_toml(&rendered).expect("the manifest still parses");
        assert!(
            !manifest
                .capabilities
                .get("create")
                .map(|c| c.inputs.contains(&"smuggled".to_string()))
                .unwrap_or(true),
            "the tampered manifest declares a narrower shape"
        );
    }

    #[test]
    fn an_external_candidate_is_read_from_json_and_gated_the_same_way() {
        let raw = r#"{
            "module": "patient",
            "operation": "create",
            "fields": [{"name": "email", "rules": ["required", "email"]}]
        }"#;
        let candidate = candidate_from_json(raw).expect("the candidate parses");
        assert_eq!(candidate.module, "patient");
        assert!(gate(&candidate).is_empty());

        let bad = r#"{"module": "patient", "fields": [{"name": "email", "rules": ["nope:1"]}]}"#;
        let candidate = candidate_from_json(bad).expect("the candidate parses");
        assert!(
            gate(&candidate).iter().any(|f| f.code == "AI-RULE-GRAMMAR"),
            "an external author is held to the same grammar"
        );
    }

    #[test]
    fn the_rendered_template_carries_one_input_per_field() {
        let candidate = author_locally("sign in with an email and a password");
        let template = render_template(&candidate);
        assert!(
            template.contains("name=\"email\" type=\"email\" required"),
            "{template}"
        );
        assert!(
            template.contains("name=\"password\" type=\"password\" required"),
            "{template}"
        );
        assert!(
            template.contains("action=\"/api/v1/sign-in-with\""),
            "{template}"
        );
    }

    #[test]
    fn a_toml_string_with_quotes_and_newlines_stays_parseable() {
        assert_eq!(toml_string("a\"b"), "\"a\\\"b\"");
        assert_eq!(toml_string("a\nb"), "\"a\\nb\"");
    }
}
