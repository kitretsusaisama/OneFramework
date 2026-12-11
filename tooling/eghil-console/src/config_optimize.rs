//! `kelson config:optimize` (D23, profile-aware codegen).
//!
//! A generated project carries exactly one dependency, `kelson`, optionally
//! with features. Those features select compile-time surface (the live view
//! transport, the WASM component model). They drift: a starter ships with
//! `realtime`, the project never imports it; or a project starts using the
//! live wire and nobody remembers which alias enables it.
//!
//! This command audits the project's sources *lexically* — the same honest
//! level as an import scan, no compiler required — against the two framework
//! areas the fused crate feature-gates, plus `kelson.toml`'s
//! `[runtime] realtime` intent, and rewrites only the `features` list of the
//! one dependency line. Unknown features are preserved verbatim; the
//! dependency's version/path/package identity is verified unchanged before
//! anything is written.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// The feature spellings this command owns. `realtime` is the stable alias;
/// `framework-realtime` and `views-live-transport` are equivalent spellings
/// in the fused crate and are normalised away rather than duplicated.
const OWNED_FEATURES: &[&str] = &[
    "realtime",
    "framework-realtime",
    "views-live-transport",
    "wasm-component-model",
];

/// Symbol-level evidence that the project serves live views. Comments can
/// produce a false positive; this is an audit, and the report names every
/// line so a reader can check it.
const REALTIME_MARKERS: &[&str] = &[
    "eghil_views::live",
    "views::live",
    "LiveRender",
    "LiveSession",
    "LiveWire",
    "LiveSessions",
    "live_transport",
    "views-live-transport",
];

/// Evidence that the project loads ABI v2 WASM components.
const WASM_COMPONENT_MARKERS: &[&str] = &[
    "wasm_component",
    "wasm-component-model",
    "ComponentModel",
    "component_model",
    "wasmtime::component",
    "eghil_wasm::component",
    "Guest::V2",
];

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ImportEvidence {
    pub realtime: Vec<String>,
    pub wasm_component: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeaturePlan {
    pub manifest: PathBuf,
    pub before: Vec<String>,
    pub after: Vec<String>,
    pub imports: ImportEvidence,
    pub profile_realtime: bool,
    pub wasm_artifacts: Vec<String>,
    pub changed: bool,
}

impl FeaturePlan {
    pub fn realtime_needed(&self) -> bool {
        !self.imports.realtime.is_empty() || self.profile_realtime
    }

    pub fn wasm_needed(&self) -> bool {
        !self.imports.wasm_component.is_empty() || !self.wasm_artifacts.is_empty()
    }
}

pub fn run(dry_run: bool, json: bool) -> anyhow::Result<ExitCode> {
    let workspace = crate::workspace_root()?;
    let cwd = std::env::current_dir()?;
    let manifest = find_project_manifest(&workspace, &cwd)?;
    run_at(&manifest, dry_run, json)
}

/// The project manifest is the nearest ancestor of the cwd (up to the
/// workspace root) that declares `dependencies.kelson` — in workspace mode
/// that is `applications/<name>/Cargo.toml`, standalone it is the root.
fn find_project_manifest(workspace: &Path, cwd: &Path) -> anyhow::Result<PathBuf> {
    let mut dir = cwd.to_path_buf();
    loop {
        let candidate = dir.join("Cargo.toml");
        if candidate.is_file() && declares_kelson(&candidate) {
            return Ok(candidate);
        }
        if dir == workspace || !dir.pop() {
            break;
        }
    }
    anyhow::bail!(
        "no `kelson` dependency found between {} and {}: config:optimize rewrites a \
         project manifest's one dependency line",
        cwd.display(),
        workspace.display()
    )
}

fn declares_kelson(manifest: &Path) -> bool {
    std::fs::read_to_string(manifest)
        .ok()
        .and_then(|raw| raw.parse::<toml::Value>().ok())
        .and_then(|parsed| {
            parsed
                .get("dependencies")
                .and_then(|deps| deps.get("kelson"))
                .cloned()
        })
        .is_some()
}

pub fn run_at(manifest: &Path, dry_run: bool, json: bool) -> anyhow::Result<ExitCode> {
    let raw = std::fs::read_to_string(manifest)
        .map_err(|error| anyhow::anyhow!("{}: {error}", manifest.display()))?;
    let parsed: toml::Value = raw
        .parse()
        .map_err(|error| anyhow::anyhow!("{}: {error}", manifest.display()))?;
    let spec = parsed
        .get("dependencies")
        .and_then(|deps| deps.get("kelson"))
        .ok_or_else(|| {
            anyhow::anyhow!(
                "{}: no `kelson` entry under [dependencies]",
                manifest.display()
            )
        })?;
    let before = features_of(spec);
    let project = manifest.parent().unwrap_or_else(|| Path::new("."));
    let imports = scan_imports(project);
    let profile_realtime = profile_realtime(project);
    let wasm_artifacts = wasm_artifacts(project);
    let after = minimal_features(&before, &imports, profile_realtime, &wasm_artifacts);
    let plan = FeaturePlan {
        manifest: manifest.to_path_buf(),
        changed: after != before,
        before,
        after,
        imports,
        profile_realtime,
        wasm_artifacts,
    };

    let mut rewritten = false;
    if plan.changed && !dry_run {
        let text = rewrite_dependency(&raw, &plan.after)?;
        verify_rewrite(&text, spec, &plan.after, manifest)?;
        std::fs::write(manifest, text)
            .map_err(|error| anyhow::anyhow!("{}: {error}", manifest.display()))?;
        rewritten = true;
    }

    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&render_json(&plan, dry_run, rewritten))?
        );
    } else {
        print_human(&plan, dry_run, rewritten);
    }
    Ok(ExitCode::SUCCESS)
}

/// Preserve every feature this command does not own, in its original order,
/// then append the minimal owned set the evidence requires.
fn minimal_features(
    before: &[String],
    imports: &ImportEvidence,
    profile_realtime: bool,
    wasm_artifacts: &[String],
) -> Vec<String> {
    let realtime = !imports.realtime.is_empty() || profile_realtime;
    let wasm = !imports.wasm_component.is_empty() || !wasm_artifacts.is_empty();
    let mut after: Vec<String> = before
        .iter()
        .filter(|feature| !OWNED_FEATURES.contains(&feature.as_str()))
        .cloned()
        .collect();
    if realtime {
        after.push("realtime".to_string());
    }
    if wasm {
        after.push("wasm-component-model".to_string());
    }
    after
}

fn features_of(spec: &toml::Value) -> Vec<String> {
    match spec {
        toml::Value::Table(table) => table
            .get("features")
            .and_then(|features| features.as_array())
            .map(|features| {
                features
                    .iter()
                    .filter_map(|feature| feature.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// Lexical scan of every `.rs` file in the project (synergy: no compiler, no
/// build, works on a broken tree). Returns `rel:line` evidence per marker.
fn scan_imports(project: &Path) -> ImportEvidence {
    let mut files = Vec::new();
    collect_sources(project, &mut files, 0);
    files.sort();
    let mut evidence = ImportEvidence::default();
    for path in files {
        let Ok(raw) = std::fs::read_to_string(&path) else {
            continue;
        };
        if raw.len() > 1024 * 1024 {
            continue;
        }
        let relative = path
            .strip_prefix(project)
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|_| path.display().to_string());
        for (index, line) in raw.lines().enumerate() {
            if REALTIME_MARKERS.iter().any(|marker| line.contains(marker)) {
                evidence.realtime.push(format!("{relative}:{}", index + 1));
            }
            if WASM_COMPONENT_MARKERS
                .iter()
                .any(|marker| line.contains(marker))
            {
                evidence
                    .wasm_component
                    .push(format!("{relative}:{}", index + 1));
            }
        }
    }
    evidence
}

fn collect_sources(dir: &Path, out: &mut Vec<PathBuf>, depth: usize) {
    if depth > 12 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if matches!(
            name.as_str(),
            "target" | ".git" | "storage" | "node_modules" | ".qoder"
        ) {
            continue;
        }
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if kind.is_dir() {
            collect_sources(&path, out, depth + 1);
        } else if kind.is_file() && name.ends_with(".rs") {
            out.push(path);
        }
    }
}

/// `kelson.toml` records the project's intent, so an explicit
/// `[runtime] realtime = true` keeps the feature even before the first
/// import is written.
fn profile_realtime(project: &Path) -> bool {
    std::fs::read_to_string(project.join("kelson.toml"))
        .ok()
        .and_then(|raw| raw.parse::<toml::Value>().ok())
        .and_then(|parsed| {
            parsed
                .get("runtime")
                .and_then(|runtime| runtime.get("realtime"))
                .and_then(|realtime| realtime.as_bool())
        })
        .unwrap_or(false)
}

/// A project that ships WASM artifacts loads them at boot even though no
/// source line names the component model.
fn wasm_artifacts(project: &Path) -> Vec<String> {
    let mut out = Vec::new();
    collect_wasm(project, project, &mut out, 0);
    out.sort();
    out
}

fn collect_wasm(root: &Path, dir: &Path, out: &mut Vec<String>, depth: usize) {
    if depth > 12 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if matches!(
            name.as_str(),
            "target" | ".git" | "storage" | "node_modules" | ".qoder"
        ) {
            continue;
        }
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if kind.is_dir() {
            collect_wasm(root, &path, out, depth + 1);
        } else if (name.ends_with(".wasm") || name.ends_with(".component.wasm")) && kind.is_file() {
            let relative = path
                .strip_prefix(root)
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .unwrap_or_else(|_| path.display().to_string());
            out.push(relative);
        }
    }
}

fn render_features(features: &[String]) -> Option<String> {
    if features.is_empty() {
        return None;
    }
    let list = features
        .iter()
        .map(|feature| format!("\"{}\"", feature.replace('\\', "\\\\").replace('"', "\\\"")))
        .collect::<Vec<_>>()
        .join(", ");
    Some(format!("features = [{list}]"))
}

/// Rewrite only the `features` member of the `kelson` dependency, preserving
/// every other byte of the line/seccion it touches. Multi-line inline tables
/// are refused rather than reformatted — a minimal rewrite that reformats is
/// not minimal.
pub fn rewrite_dependency(raw: &str, features: &[String]) -> anyhow::Result<String> {
    let literal = render_features(features);
    let lines: Vec<&str> = raw.split_inclusive('\n').collect();
    let content_of = |line: &str| line.trim_end_matches(['\r', '\n']).to_string();
    let ending_of = |line: &str| {
        if line.ends_with("\r\n") {
            "\r\n"
        } else if line.ends_with('\n') {
            "\n"
        } else {
            ""
        }
    };

    // Table form: [dependencies.kelson]
    if let Some(header) = lines.iter().position(|line| {
        let content = content_of(line);
        content.trim() == "[dependencies.kelson]" || content.trim() == "[dependencies.\"kelson\"]"
    }) {
        let mut section_end = lines.len();
        for (index, line) in lines.iter().enumerate().skip(header + 1) {
            let content = content_of(line);
            let trimmed = content.trim_start();
            if trimmed.starts_with('[') && trimmed.ends_with(']') {
                section_end = index;
                break;
            }
        }
        let features_line = (header + 1..section_end).find(|&index| {
            content_of(lines[index])
                .trim_start()
                .starts_with("features")
        });
        let mut out = String::with_capacity(raw.len() + 32);
        for (index, line) in lines.iter().enumerate() {
            if Some(index) == features_line {
                if let Some(literal) = &literal {
                    let indent = content_of(line)
                        .chars()
                        .take_while(|c| c.is_whitespace())
                        .collect::<String>();
                    out.push_str(&format!("{indent}{literal}{}", ending_of(line)));
                }
                continue;
            }
            out.push_str(line);
            if index == header && features_line.is_none() {
                if let Some(literal) = &literal {
                    let ending = ending_of(line);
                    let ending = if ending.is_empty() { "\n" } else { ending };
                    out.push_str(&format!("{literal}{ending}"));
                }
            }
        }
        return Ok(out);
    }

    // Inline form inside [dependencies]: kelson = { ... } or kelson = "x"
    let mut in_dependencies = false;
    for (index, line) in lines.iter().enumerate() {
        let content = content_of(line);
        let trimmed = content.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            in_dependencies = trimmed == "[dependencies]";
            continue;
        }
        if !in_dependencies {
            continue;
        }
        let Some((key, value)) = trimmed.split_once('=') else {
            continue;
        };
        if key.trim() != "kelson" {
            continue;
        }
        let indent = content
            .chars()
            .take_while(|c| c.is_whitespace())
            .collect::<String>();
        let value = value.trim();
        let replacement = if value.starts_with('{') {
            if value.rfind('}').is_none_or(|end| end == 0) {
                anyhow::bail!(
                    "the kelson dependency spans multiple lines; config:optimize rewrites only \
                     single-line entries — edit its features by hand"
                );
            }
            let end = value.rfind('}').unwrap();
            let inner = &value[1..end];
            let tail = &value[end + 1..];
            let mut entries: Vec<String> = split_top_level(inner)
                .into_iter()
                .filter(|entry| !entry.trim().is_empty())
                .filter(|entry| {
                    entry
                        .split_once('=')
                        .map(|(name, _)| name.trim() != "features")
                        .unwrap_or(true)
                })
                .map(|entry| entry.trim().to_string())
                .collect();
            if let Some(literal) = &literal {
                entries.push(literal.clone());
            }
            if entries.is_empty() {
                anyhow::bail!(
                    "the kelson dependency is an empty inline table; refusing to rewrite it"
                );
            }
            let tail = tail.trim_start();
            let tail = if tail.is_empty() {
                String::new()
            } else {
                format!(" {tail}")
            };
            format!(
                "{indent}kelson = {{ {} }}{tail}{}",
                entries.join(", "),
                ending_of(line)
            )
        } else if value.starts_with('"') {
            match &literal {
                Some(literal) => format!(
                    "{indent}kelson = {{ version = {value}, {literal} }}{}",
                    ending_of(line)
                ),
                None => continue,
            }
        } else {
            anyhow::bail!(
                "the kelson dependency is not a table or inline table; config:optimize will not \
                 guess at its shape"
            );
        };
        let mut out = String::with_capacity(raw.len() + 48);
        for (line_index, line) in lines.iter().enumerate() {
            if line_index == index {
                out.push_str(&replacement);
            } else {
                out.push_str(line);
            }
        }
        return Ok(out);
    }
    anyhow::bail!("no `kelson` entry under [dependencies] to rewrite")
}

/// Split an inline table body on top-level commas, respecting strings,
/// escapes and nested brackets.
fn split_top_level(inner: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0i32;
    let mut in_string = false;
    let mut escaped = false;
    let mut start = 0usize;
    for (index, ch) in inner.char_indices() {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            '[' | '{' | '(' => depth += 1,
            ']' | '}' | ')' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(&inner[start..index]);
                start = index + 1;
            }
            _ => {}
        }
    }
    parts.push(&inner[start..]);
    parts
}

/// Prove the rewrite did exactly one thing: the features became `features`,
/// and every other key of the dependency is byte-equal after parsing.
fn verify_rewrite(
    text: &str,
    original: &toml::Value,
    features: &[String],
    manifest: &Path,
) -> anyhow::Result<()> {
    let parsed: toml::Value = text.parse().map_err(|error| {
        anyhow::anyhow!(
            "{}: the rewritten manifest does not parse ({error}); nothing was written",
            manifest.display()
        )
    })?;
    let rewritten = parsed
        .get("dependencies")
        .and_then(|deps| deps.get("kelson"))
        .ok_or_else(|| anyhow::anyhow!("rewritten manifest lost its kelson dependency"))?;
    if features_of(rewritten) != features {
        anyhow::bail!(
            "rewritten features {:?} != planned {:?}; nothing was written",
            features_of(rewritten),
            features
        );
    }
    if identity_of(rewritten) != identity_of(original) {
        anyhow::bail!("rewriting features changed the dependency identity; nothing was written");
    }
    Ok(())
}

fn identity_of(spec: &toml::Value) -> toml::Value {
    match spec {
        toml::Value::Table(table) => {
            let mut clone = table.clone();
            clone.remove("features");
            toml::Value::Table(clone)
        }
        // The version shorthand is sugar for `{ version = "…" }`; the rewrite
        // turns it into the expanded inline table, which must compare equal.
        toml::Value::String(version) => {
            let mut table = toml::map::Map::new();
            table.insert("version".to_string(), toml::Value::String(version.clone()));
            toml::Value::Table(table)
        }
        other => other.clone(),
    }
}

fn render_json(plan: &FeaturePlan, dry_run: bool, rewritten: bool) -> serde_json::Value {
    serde_json::json!({
        "manifest": plan.manifest.display().to_string(),
        "changed": plan.changed,
        "dry_run": dry_run,
        "rewritten": rewritten,
        "before": plan.before,
        "after": plan.after,
        "realtime": {
            "needed": plan.realtime_needed(),
            "imports": plan.imports.realtime,
            "profile_intent": plan.profile_realtime,
        },
        "wasm_component_model": {
            "needed": plan.wasm_needed(),
            "imports": plan.imports.wasm_component,
            "artifacts": plan.wasm_artifacts,
        },
    })
}

fn print_human(plan: &FeaturePlan, dry_run: bool, rewritten: bool) {
    println!("kelson config:optimize — {}", plan.manifest.display());
    println!(
        "  realtime            needed={} imports={} profile_intent={}",
        plan.realtime_needed(),
        if plan.imports.realtime.is_empty() {
            "none".to_string()
        } else {
            plan.imports.realtime.join(", ")
        },
        plan.profile_realtime
    );
    println!(
        "  wasm component      needed={} imports={} artifacts={}",
        plan.wasm_needed(),
        if plan.imports.wasm_component.is_empty() {
            "none".to_string()
        } else {
            plan.imports.wasm_component.join(", ")
        },
        if plan.wasm_artifacts.is_empty() {
            "none".to_string()
        } else {
            plan.wasm_artifacts.join(", ")
        }
    );
    println!("  features before     {:?}", plan.before);
    println!("  features after      {:?}", plan.after);
    if !plan.changed {
        println!("  result              already minimal; nothing written");
    } else if dry_run {
        println!("  result              dry run: the manifest was not written");
    } else if rewritten {
        println!("  result              rewritten and verified (dependency identity unchanged)");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture_root(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "kelson-config-optimize-{tag}-{}",
            uuid::Uuid::now_v7()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(root: &Path, rel: &str, body: &str) {
        let path = root.join(rel);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(path, body).unwrap();
    }

    fn features(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    #[test]
    fn unknown_features_are_preserved_and_owned_ones_normalised() {
        let imports = ImportEvidence::default();
        let after = minimal_features(
            &features(&["framework-realtime", "std-http", "views-live-transport"]),
            &imports,
            true,
            &[],
        );
        assert_eq!(after, features(&["std-http", "realtime"]));
    }

    #[test]
    fn an_unused_realtime_feature_is_removed() {
        let after = minimal_features(
            &features(&["realtime", "wasm-component-model", "std-http"]),
            &ImportEvidence::default(),
            false,
            &[],
        );
        assert_eq!(after, features(&["std-http"]));
    }

    #[test]
    fn a_live_import_keeps_realtime() {
        let root = fixture_root("imports");
        write(
            &root,
            "src/view.rs",
            "use kelson::eghil_views::{LiveSession, LiveWire};\nfn x() {}\n",
        );
        let imports = scan_imports(&root);
        assert_eq!(imports.realtime.len(), 1);
        assert!(imports.realtime[0].ends_with("src/view.rs:1"));
        let after = minimal_features(&features(&[]), &imports, false, &[]);
        assert_eq!(after, features(&["realtime"]));
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn wasm_evidence_comes_from_sources_or_shipped_artifacts() {
        let root = fixture_root("wasm");
        write(
            &root,
            "src/lib.rs",
            "fn load() { let _ = wasmtime::component::Component::new; }\n",
        );
        assert_eq!(scan_imports(&root).wasm_component.len(), 1);
        write(&root, "applications/demo/artifact/guest.wasm", "bytes");
        assert_eq!(
            wasm_artifacts(&root),
            vec!["applications/demo/artifact/guest.wasm"]
        );
        let imports = ImportEvidence::default();
        let after = minimal_features(&features(&[]), &imports, false, &wasm_artifacts(&root));
        assert_eq!(after, features(&["wasm-component-model"]));
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn the_profile_intent_keeps_realtime_without_an_import() {
        let root = fixture_root("profile");
        write(
            &root,
            "kelson.toml",
            "[project]\nname = \"app\"\n\n[runtime]\nrealtime = true\n",
        );
        assert!(profile_realtime(&root));
        let after = minimal_features(&features(&[]), &ImportEvidence::default(), true, &[]);
        assert_eq!(after, features(&["realtime"]));
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn an_inline_entry_is_rewritten_without_losing_identity_or_the_comment() {
        let raw = "[package]\nname = \"app\"\n\n[dependencies]\nkelson = { version = \"=0.1.0\", features = [\"framework-realtime\"] } # pinned\n";
        let rewritten = rewrite_dependency(raw, &features(&["realtime", "std-http"])).unwrap();
        assert!(
            rewritten.contains(
                "kelson = { version = \"=0.1.0\", features = [\"realtime\", \"std-http\"] } # pinned"
            ),
            "{rewritten}"
        );
        let parsed: toml::Value = rewritten.parse().unwrap();
        let spec = parsed["dependencies"]["kelson"].clone();
        assert_eq!(features_of(&spec), features(&["realtime", "std-http"]));
        assert_eq!(identity_of(&spec)["version"].as_str(), Some("=0.1.0"));
    }

    #[test]
    fn removing_every_feature_drops_the_member_entirely() {
        let raw = "[dependencies]\nkelson = { path = \"../kelson\", features = [\"realtime\"] }\n";
        let rewritten = rewrite_dependency(raw, &[]).unwrap();
        assert!(
            rewritten.contains("kelson = { path = \"../kelson\" }"),
            "{rewritten}"
        );
        let parsed: toml::Value = rewritten.parse().unwrap();
        assert!(features_of(&parsed["dependencies"]["kelson"]).is_empty());
    }

    #[test]
    fn a_table_form_entry_is_updated_in_place() {
        let raw = "[package]\nname = \"app\"\n\n[dependencies.kelson]\nversion = \"=0.1.0\"\nfeatures = [\"realtime\"]\n\n[dev-dependencies]\n";
        let rewritten = rewrite_dependency(raw, &features(&["std-http"])).unwrap();
        assert!(
            rewritten.contains("features = [\"std-http\"]"),
            "{rewritten}"
        );
        assert!(!rewritten.contains("\"realtime\""), "{rewritten}");
    }

    #[test]
    fn a_table_form_entry_gains_a_features_line_when_needed() {
        let raw = "[dependencies.kelson]\nversion = \"=0.1.0\"\n\n[dev-dependencies]\n";
        let rewritten = rewrite_dependency(raw, &features(&["realtime"])).unwrap();
        assert_eq!(
            rewritten,
            "[dependencies.kelson]\nfeatures = [\"realtime\"]\nversion = \"=0.1.0\"\n\n[dev-dependencies]\n"
        );
        let parsed: toml::Value = rewritten.parse().unwrap();
        assert_eq!(
            features_of(&parsed["dependencies"]["kelson"]),
            features(&["realtime"])
        );
    }

    #[test]
    fn a_version_shorthand_grows_into_an_inline_table() {
        let raw = "[dependencies]\nkelson = \"=0.1.0\"\n";
        let rewritten = rewrite_dependency(raw, &features(&["realtime"])).unwrap();
        assert_eq!(
            rewritten,
            "[dependencies]\nkelson = { version = \"=0.1.0\", features = [\"realtime\"] }\n"
        );
        assert_eq!(
            features_of(&rewritten.parse::<toml::Value>().unwrap()["dependencies"]["kelson"]),
            features(&["realtime"])
        );
    }

    #[test]
    fn a_multiline_inline_entry_is_refused_rather_than_reformatted() {
        let raw = "[dependencies]\nkelson = {\n  version = \"=0.1.0\",\n  features = [\"realtime\"],\n}\n";
        let error = rewrite_dependency(raw, &features(&["realtime"])).unwrap_err();
        assert!(
            format!("{error}").contains("spans multiple lines"),
            "{error}"
        );
    }

    #[test]
    fn a_dry_run_audits_without_writing() {
        let root = fixture_root("dry-run");
        let manifest = root.join("Cargo.toml");
        write(
            &root,
            "Cargo.toml",
            "[package]\nname = \"app\"\n\n[dependencies]\nkelson = { version = \"=0.1.0\", features = [\"realtime\", \"std-http\"] }\n",
        );
        write(&root, "src/lib.rs", "pub fn boot() {}\n");
        let code = run_at(&manifest, true, false).unwrap();
        assert_eq!(format!("{code:?}"), format!("{:?}", ExitCode::SUCCESS));
        let raw = std::fs::read_to_string(&manifest).unwrap();
        assert!(
            raw.contains("features = [\"realtime\", \"std-http\"]"),
            "dry run wrote the manifest: {raw}"
        );
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_real_run_rewrites_only_the_features_and_keeps_the_rest() {
        let root = fixture_root("rewrite");
        let manifest = root.join("Cargo.toml");
        let original = "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\nkelson = { version = \"=0.1.0\", features = [\"realtime\", \"std-http\"] }\n";
        write(&root, "Cargo.toml", original);
        write(
            &root,
            "src/lib.rs",
            "use kelson::eghil_views::LiveWire;\npub fn boot() {}\n",
        );
        run_at(&manifest, false, false).unwrap();
        let rewritten = std::fs::read_to_string(&manifest).unwrap();
        assert!(
            rewritten.contains("features = [\"std-http\", \"realtime\"]"),
            "{rewritten}"
        );
        assert!(rewritten.contains("version = \"=0.1.0\""));
        assert!(rewritten.starts_with("[package]\nname = \"app\"\nversion = \"0.1.0\"\n"));
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn the_nearest_project_manifest_wins() {
        let root = fixture_root("find");
        write(
            &root,
            "Cargo.toml",
            "[workspace]\nmembers = [\"applications/app\"]\n",
        );
        write(
            &root,
            "applications/app/Cargo.toml",
            "[package]\nname = \"app\"\n\n[dependencies]\nkelson = { path = \"../../..\" }\n",
        );
        let found = find_project_manifest(&root, &root.join("applications/app/src")).unwrap();
        assert_eq!(found, root.join("applications/app/Cargo.toml"));
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn splitting_an_inline_table_respects_strings_and_nesting() {
        let parts = split_top_level(
            "version = \"=0.1.0\", package = \"kelson\", features = [\"a\", \"b\"]",
        );
        assert_eq!(parts.len(), 3);
        assert_eq!(parts[1].trim(), "package = \"kelson\"");
        assert_eq!(parts[2].trim(), "features = [\"a\", \"b\"]");
    }
}
