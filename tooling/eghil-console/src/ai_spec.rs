//! D25: `kelson ai:spec` — the authoring seam and the gate around it.
//!
//! The command composes (or reads) a candidate spec, then hands it to the
//! gates before anything reaches the disk:
//!
//! * the spec gate (in `kelson-codegen`): the real rule grammar, the real
//!   manifest parser, the declared input shape and the real graph compile;
//! * the view gate: the generated page must lint clean against the real
//!   views engine.
//!
//! A refusal writes nothing. AI output is untrusted input, and the taxonomy
//! is the same one user input gets (D24).

use std::path::Path;
use std::process::ExitCode;

use eghil_codegen::ai_spec::{self, Finding};

/// Run the command. `out` is the directory the accepted spec lands in;
/// `print` writes nothing and prints instead.
pub fn run(
    requirement: &str,
    from_json: Option<&str>,
    out: Option<&str>,
    print: bool,
    json: bool,
) -> anyhow::Result<ExitCode> {
    let candidate = match from_json {
        Some(path) => {
            let raw = std::fs::read_to_string(path)
                .map_err(|e| anyhow::anyhow!("ai:spec: cannot read {path}: {e}"))?;
            ai_spec::candidate_from_json(&raw).map_err(|e| anyhow::anyhow!("ai:spec: {e}"))?
        }
        None => ai_spec::author_locally(requirement),
    };

    let mut findings = ai_spec::gate(&candidate);
    let template = ai_spec::render_template(&candidate);
    if let Err(finding) = lint_template(&template) {
        findings.push(finding);
    }

    if !findings.is_empty() {
        if json {
            let report = serde_json::json!({
                "accepted": false,
                "module": candidate.module,
                "findings": findings
                    .iter()
                    .map(|finding| serde_json::json!({
                        "code": finding.code,
                        "message": finding.message,
                    }))
                    .collect::<Vec<_>>(),
            });
            println!("{}", serde_json::to_string_pretty(&report)?);
        } else {
            for finding in &findings {
                println!("  [!!] {} - {}", finding.code, finding.message);
            }
            println!("  the spec was refused; nothing was written");
        }
        return Ok(ExitCode::FAILURE);
    }

    let manifest = ai_spec::render_manifest(&candidate);
    let page = format!("{}-form.html", candidate.module);
    if print {
        println!("# module.toml\n{manifest}");
        println!("# pages/{page}\n{template}");
    } else {
        let dir = Path::new(out.unwrap_or("ai-spec"));
        let manifest_path = dir.join("module.toml");
        let page_path = dir.join("pages").join(&page);
        write_file(&manifest_path, &manifest)?;
        write_file(&page_path, &template)?;
        println!("ai:spec: wrote {}", manifest_path.display());
        println!("ai:spec: wrote {}", page_path.display());
    }
    println!("ai:spec: the spec passed every gate — review it, then wire it into a module");
    Ok(ExitCode::SUCCESS)
}

/// Write a file, creating the directories it needs.
fn write_file(path: &Path, content: &str) -> anyhow::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| anyhow::anyhow!("ai:spec: cannot create {}: {e}", parent.display()))?;
    }
    std::fs::write(path, content)
        .map_err(|e| anyhow::anyhow!("ai:spec: cannot write {}: {e}", path.display()))
}

/// The view gate: the generated page must parse and lint clean against the
/// real views engine. A page the engine cannot read is a page the app would
/// fail to serve — the refusal happens here, not in production.
fn lint_template(template: &str) -> Result<(), Finding> {
    let dir = std::env::temp_dir().join(format!("kelson-ai-spec-{}", uuid::Uuid::now_v7()));
    let pages = dir.join("pages");
    std::fs::create_dir_all(&pages).map_err(|e| Finding {
        code: "AI-VIEW-LINT",
        message: format!("cannot stage the generated page: {e}"),
    })?;
    std::fs::write(pages.join("generated.html"), template).map_err(|e| Finding {
        code: "AI-VIEW-LINT",
        message: format!("cannot stage the generated page: {e}"),
    })?;
    let engine = eghil_views::ViewsEngine::new(eghil_views::ViewsConfig {
        paths: vec![dir.clone()],
        cache_dir: None,
        env: "dev".into(),
    });
    let result = engine.lint_roots_all();
    let _ = std::fs::remove_dir_all(&dir);
    result.map(|_| ()).map_err(|e| Finding {
        code: "AI-VIEW-LINT",
        message: format!("the generated page does not lint clean: {e}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refused_candidate_writes_nothing_and_fails() {
        let dir =
            std::env::temp_dir().join(format!("kelson-ai-spec-test-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        let candidate = std::fs::write(
            dir.join("candidate.json"),
            br#"{"module": "patient", "fields": [{"name": "email", "rules": ["teleport:1"]}]}"#,
        );
        assert!(candidate.is_ok());
        let code = run(
            "ignored",
            Some(dir.join("candidate.json").to_str().unwrap()),
            Some(dir.join("out").to_str().unwrap()),
            false,
            false,
        )
        .unwrap();
        assert_eq!(code, ExitCode::FAILURE);
        assert!(
            !dir.join("out").join("module.toml").exists(),
            "a refused spec writes nothing"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_accepted_spec_is_written_both_ways() {
        let dir =
            std::env::temp_dir().join(format!("kelson-ai-spec-test-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("out");
        let code = run(
            "register a patient with an email",
            None,
            Some(out.to_str().unwrap()),
            false,
            false,
        )
        .unwrap();
        assert_eq!(code, ExitCode::SUCCESS);
        assert!(out.join("module.toml").exists());
        let page = out.join("pages").join("register-a-patient-form.html");
        assert!(page.exists(), "the page is written next to the spec");
        let manifest = std::fs::read_to_string(out.join("module.toml")).unwrap();
        assert!(manifest.contains("[[validation]]"));
        assert!(manifest.contains("field = \"email\""));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
