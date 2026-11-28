//! OpenAPI 3.1 emission from the platform graph (L71 SDK generation, S6).
//!
//! The module manifests (`module.toml`) are the single source of truth:
//! every declared route becomes one operation. SDKs for any language are
//! generated downstream from this document with standard ecosystem tooling.
//! Emission is deterministic (sorted paths, stable shapes) so diffs are
//! reviewable and CI can gate on it.

use keel_registry::PlatformGraph;
use serde_json::json;

/// Wave 1: compile one field's manifest rule tokens into OpenAPI schema
/// constraints (required/min/max/one_of, type + format hints, numeric
/// comparisons). Tokens speak the same grammar as the HTTP edge
/// (keel_validation::Rule), so the SDK contract cannot drift from the
/// enforced validation. Emission stays exhaustive over the Rule enum —
/// new grammar lands here in the same commit.
fn field_constraints(tokens: &[String]) -> (serde_json::Map<String, serde_json::Value>, bool) {
    let mut schema = serde_json::Map::new();
    let mut required = false;
    // Type declaration tracked separately so `nullable` can widen it to a
    // 3.1 type array (["string", "null"]) instead of a separate keyword.
    let mut declared: Option<&'static str> = None;
    let mut nullable = false;
    let rules = keel_validation::parse_rules(tokens).unwrap_or_default();
    for rule in &rules {
        match rule {
            keel_validation::Rule::Required => required = true,
            keel_validation::Rule::Min(n) => {
                schema.insert("minLength".into(), json!(n));
            }
            keel_validation::Rule::Max(n) => {
                schema.insert("maxLength".into(), json!(n));
            }
            keel_validation::Rule::OneOf(values) => {
                schema.insert("enum".into(), json!(values));
            }
            keel_validation::Rule::Range(lo, hi) => {
                schema.insert("minimum".into(), json!(lo));
                schema.insert("maximum".into(), json!(hi));
            }
            keel_validation::Rule::Email => {
                schema.insert("format".into(), json!("email"));
            }
            keel_validation::Rule::Url => {
                schema.insert("format".into(), json!("uri"));
            }
            keel_validation::Rule::Uuid => {
                schema.insert("format".into(), json!("uuid"));
            }
            keel_validation::Rule::Date => {
                schema.insert("format".into(), json!("date-time"));
            }
            keel_validation::Rule::E164 => {}
            // Wave 4 types -> JSON Schema types (OpenAPI 3.1).
            keel_validation::Rule::Nullable => nullable = true,
            keel_validation::Rule::Boolean => declared = Some("boolean"),
            keel_validation::Rule::Integer => declared = Some("integer"),
            keel_validation::Rule::Numeric => declared = Some("number"),
            keel_validation::Rule::String => declared = Some("string"),
            keel_validation::Rule::Array => declared = Some("array"),
            // No standard JSON Schema hint for these; runtime enforces them.
            keel_validation::Rule::Json
            | keel_validation::Rule::Ascii
            | keel_validation::Rule::Alpha
            | keel_validation::Rule::AlphaNum
            | keel_validation::Rule::AlphaDash
            | keel_validation::Rule::Lowercase
            | keel_validation::Rule::Uppercase
            | keel_validation::Rule::StartsWith(_)
            | keel_validation::Rule::EndsWith(_)
            | keel_validation::Rule::Contains(_)
            | keel_validation::Rule::DoesntStartWith(_)
            | keel_validation::Rule::DoesntEndWith(_)
            | keel_validation::Rule::DoesntContain(_)
            | keel_validation::Rule::HexColor
            | keel_validation::Rule::MacAddress
            | keel_validation::Rule::Timezone
            | keel_validation::Rule::Ulid
            | keel_validation::Rule::Decimal(_)
            | keel_validation::Rule::Digits(_)
            | keel_validation::Rule::DigitsBetween(_, _)
            // Presence/conditional and cross-field rules describe WHEN a
            // field must validate, not its wire shape — no schema hints.
            | keel_validation::Rule::RequiredIf(_, _)
            | keel_validation::Rule::RequiredUnless(_, _)
            | keel_validation::Rule::RequiredWith(_)
            | keel_validation::Rule::RequiredWithout(_)
            | keel_validation::Rule::Accepted
            | keel_validation::Rule::AcceptedIf(_, _)
            | keel_validation::Rule::Declined
            | keel_validation::Rule::DeclinedIf(_, _)
            | keel_validation::Rule::Prohibited
            | keel_validation::Rule::ProhibitedIf(_, _)
            | keel_validation::Rule::ProhibitedWith(_)
            | keel_validation::Rule::Exclude
            | keel_validation::Rule::ExcludeIf(_, _)
            | keel_validation::Rule::Missing
            | keel_validation::Rule::MissingIf(_, _)
            | keel_validation::Rule::MissingWith(_)
            | keel_validation::Rule::Sometimes
            | keel_validation::Rule::Filled
            | keel_validation::Rule::Present
            | keel_validation::Rule::Same(_)
            | keel_validation::Rule::Different(_)
            | keel_validation::Rule::Confirmed
            | keel_validation::Rule::InArray(_)
            | keel_validation::Rule::Distinct
            | keel_validation::Rule::Bail
            // Dates/files/auth are runtime-only checks (comparisons target
            // sibling fields or stored parts; no static wire-shape hint).
            | keel_validation::Rule::DateFormat(_)
            | keel_validation::Rule::Before(_)
            | keel_validation::Rule::After(_)
            | keel_validation::Rule::BeforeOrEqual(_)
            | keel_validation::Rule::AfterOrEqual(_)
            | keel_validation::Rule::File
            | keel_validation::Rule::Image
            | keel_validation::Rule::Mimes(_)
            | keel_validation::Rule::MimeTypes(_)
            | keel_validation::Rule::Extensions(_)
            | keel_validation::Rule::Dimensions(_)
            | keel_validation::Rule::Password
            | keel_validation::Rule::CurrentPassword
            | keel_validation::Rule::Letters
            | keel_validation::Rule::Numbers
            | keel_validation::Rule::Symbols
            | keel_validation::Rule::MixedCase
            // Wave 4 Phase 4: DB membership + custom rules carry no type
            // information (they constrain rows/values, not the wire shape).
            | keel_validation::Rule::Unique(_)
            | keel_validation::Rule::Exists(_)
            | keel_validation::Rule::Custom(_) => {}
            keel_validation::Rule::MultipleOf(n) => {
                schema.insert("multipleOf".into(), json!(n));
            }
            // Numeric comparisons: 3.1 uses numeric exclusiveMinimum/Maximum.
            // Field-ref targets cannot be expressed statically — skipped.
            keel_validation::Rule::Gt(keel_validation::NumTarget::Literal(n)) => {
                schema.insert("exclusiveMinimum".into(), json!(n));
            }
            keel_validation::Rule::Gte(keel_validation::NumTarget::Literal(n)) => {
                schema.insert("minimum".into(), json!(n));
            }
            keel_validation::Rule::Lt(keel_validation::NumTarget::Literal(n)) => {
                schema.insert("exclusiveMaximum".into(), json!(n));
            }
            keel_validation::Rule::Lte(keel_validation::NumTarget::Literal(n)) => {
                schema.insert("maximum".into(), json!(n));
            }
            keel_validation::Rule::Gt(_)
            | keel_validation::Rule::Gte(_)
            | keel_validation::Rule::Lt(_)
            | keel_validation::Rule::Lte(_) => {}
        }
    }
    let ty = match (declared, nullable) {
        (Some(t), true) => json!([t, "null"]),
        (Some(t), false) => json!(t),
        (None, true) => json!(["string", "null"]),
        (None, false) => json!("string"),
    };
    schema.insert("type".into(), ty);
    (schema, required)
}

/// Wave 1: request body schema assembled from the module's [[validation]]
/// entries for one operation. None when the operation declares no rules.
fn request_body_schema(
    module: &keel_registry::ModuleManifest,
    operation: &str,
) -> Option<serde_json::Value> {
    let entries: Vec<&keel_registry::ValidationSpec> = module
        .validation
        .iter()
        .filter(|s| s.operation == operation)
        .collect();
    if entries.is_empty() {
        return None;
    }
    let mut properties = serde_json::Map::new();
    let mut required: Vec<String> = Vec::new();
    for spec in entries {
        let (schema, is_required) = field_constraints(&spec.rules);
        properties.insert(spec.field.clone(), serde_json::Value::Object(schema));
        if is_required {
            required.push(spec.field.clone());
        }
    }
    let mut schema = serde_json::Map::new();
    schema.insert("type".into(), json!("object"));
    schema.insert("properties".into(), serde_json::Value::Object(properties));
    if !required.is_empty() {
        schema.insert("required".into(), json!(required));
    }
    Some(serde_json::Value::Object(schema))
}

/// One path parameter detected inside a route path (`/api/v1/items/{id}`).
fn path_parameters(path: &str) -> Vec<serde_json::Value> {
    path.split('/')
        .filter(|segment| segment.starts_with('{') && segment.ends_with('}') && segment.len() > 2)
        .map(|segment| {
            json!({
                "name": &segment[1..segment.len() - 1],
                "in": "path",
                "required": true,
                "schema": { "type": "string" },
            })
        })
        .collect()
}

/// Every known HTTP error class shares the same public error envelope. The
/// explicit status list makes generated clients handle expected boundary
/// failures without treating them as undocumented transport accidents.
fn responses() -> serde_json::Value {
    let error = |description: &str| {
        json!({
            "description": description,
            "content": { "application/json": { "schema": { "$ref": "#/components/schemas/ErrorEnvelope" } } },
        })
    };
    json!({
        "200": {
            "description": "Success envelope { ok: true, data: ... }",
            "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Envelope" } } },
        },
        "400": error("Malformed or ambiguous request metadata"),
        "401": error("Authentication required or invalid"),
        "403": error("Authenticated principal lacks authority"),
        "404": error("Resource or route not found"),
        "409": error("State or idempotency conflict"),
        "412": error("If-Match precondition failed"),
        "413": error("Request body exceeds the configured limit"),
        "414": error("Request target exceeds the configured limit"),
        "415": error("Unsupported request representation"),
        "431": error("Request header fields exceed the configured limit"),
        "422": error("Request validation failed"),
        "428": error("Required conditional request precondition missing"),
        "429": error("Rate limit exceeded"),
        "500": error("Unexpected internal failure"),
        "501": error("Required transport capability is not implemented"),
        "502": error("Upstream dependency failed"),
        "503": error("Service or persistence dependency unavailable"),
        "504": error("Request deadline elapsed"),
        "default": error("Unclassified error using the stable Kelson error envelope"),
    })
}

/// Generate an OpenAPI 3.1 document from the compiled platform graph.
/// `title`/`version` describe the emitted API (usually the platform version).
pub fn emit_openapi(graph: &PlatformGraph, title: &str, version: &str) -> serde_json::Value {
    let mut paths: std::collections::BTreeMap<String, serde_json::Map<String, serde_json::Value>> =
        std::collections::BTreeMap::new();

    for module in &graph.modules {
        for route in &module.routes {
            let method = route.method.to_lowercase();
            let qualified_operation = if route.operation.contains('.') {
                route.operation.clone()
            } else {
                format!("{}.{}", module.name(), route.operation)
            };
            let mut operation = serde_json::Map::new();
            operation.insert(
                "operationId".into(),
                json!(qualified_operation.replace('.', "__")),
            );
            operation.insert("summary".into(), json!(qualified_operation));
            operation.insert("tags".into(), json!([module.name().to_string()]));
            operation.insert("x-kelson-capability".into(), json!(route.capability));
            operation.insert(
                "x-kelson-plane".into(),
                json!(route.plane.as_deref().unwrap_or("api")),
            );
            operation.insert("x-kelson-public".into(), json!(route.public));
            if let Some(sunset) = route.sunset.as_deref() {
                operation.insert("x-kelson-sunset".into(), json!(sunset));
            }
            let mut parameters = path_parameters(&route.path);
            let requires_if_match = route
                .bindings
                .iter()
                .any(|binding| binding.require_if_match);
            let has_versioned_binding = route
                .bindings
                .iter()
                .any(|binding| binding.version_column.is_some());
            if requires_if_match {
                parameters.push(json!({
                    "name": "If-Match",
                    "in": "header",
                    "required": true,
                    "description": "Exactly one strong versioned resource entity-tag returned by the resource GET endpoint; wildcard and tag lists are not accepted on version-pinned mutations.",
                    "schema": { "type": "string", "minLength": 72, "pattern": r#"^"kr1\.[1-9][0-9]*\.[a-f0-9]{64}"$"# },
                }));
            }
            if has_versioned_binding && matches!(method.as_str(), "get" | "head") {
                parameters.push(json!({
                    "name": "If-None-Match",
                    "in": "header",
                    "required": false,
                    "description": "Return 304 when the current resource validator matches.",
                    "schema": { "type": "string" },
                }));
            }
            if !parameters.is_empty() {
                operation.insert("parameters".into(), json!(parameters));
            }
            // Wave 1: manifest FormRequest constraints on the request body
            // (body methods only), plus the OpenAPI-native deprecation
            // marker for deprecated routes (L72).
            if matches!(method.as_str(), "post" | "put" | "patch") {
                if let Some(schema) = request_body_schema(module, &route.operation) {
                    let body_required = schema
                        .get("required")
                        .and_then(|v| v.as_array())
                        .map(|a| !a.is_empty())
                        .unwrap_or(false);
                    operation.insert(
                        "requestBody".into(),
                        json!({
                            "required": body_required,
                            "content": { "application/json": { "schema": schema } },
                        }),
                    );
                }
            }
            if route.deprecated {
                operation.insert("deprecated".into(), json!(true));
            }
            // Wave 4 Phase 8 (docs/19 L223): the route's declared API
            // version rides alongside the deprecation marker as an OpenAPI
            // vendor extension (`version` is not an operation field).
            operation.insert("x-kelson-version".into(), json!(route.version));
            let mut response_contract = responses();
            if has_versioned_binding && matches!(method.as_str(), "get" | "head") {
                let etag_header = json!({
                    "description": "Strong, model/id-bound resource validator derived from the persisted model revision.",
                    "schema": { "type": "string", "minLength": 72, "pattern": r#"^"kr1\.[1-9][0-9]*\.[a-f0-9]{64}"$"# },
                });
                let response_200 = response_contract
                    .get_mut("200")
                    .and_then(serde_json::Value::as_object_mut)
                    .expect("the base OpenAPI response contract includes 200");
                let response_headers = response_200
                    .entry("headers")
                    .or_insert_with(|| json!({}))
                    .as_object_mut()
                    .expect("OpenAPI response headers are an object");
                response_headers.insert("ETag".into(), etag_header.clone());
                response_contract
                    .as_object_mut()
                    .expect("the OpenAPI response contract is an object")
                    .insert(
                        "304".into(),
                        json!({
                            "description": "The current representation matches If-None-Match.",
                            "headers": { "ETag": etag_header },
                        }),
                    );
            }
            operation.insert("responses".into(), response_contract);
            paths
                .entry(route.path.clone())
                .or_default()
                .insert(method, serde_json::Value::Object(operation));
        }
    }

    json!({
        "openapi": "3.1.0",
        "info": {
            "title": title,
            "version": version,
            "description": "Generated from module.toml manifests (kelson sdk:openapi). Authorization is capability-based and enforced by the execution engine; OpenAPI describes shape only.",
        },
        "paths": serde_json::Value::Object(paths.into_iter().map(|(path, methods)| (path, serde_json::Value::Object(methods))).collect()),
        "components": {
            "schemas": {
                "Envelope": {
                    "type": "object",
                    "description": "Frozen wire envelope (11-SPEC §10).",
                    "required": ["ok"],
                    "properties": {
                        "ok": { "type": "boolean", "const": true },
                        "data": {},
                        "error": { "$ref": "#/components/schemas/ErrorBody" },
                        "meta": {},
                    },
                    "additionalProperties": false,
                },
                "ErrorEnvelope": {
                    "type": "object",
                    "description": "{ ok: false, error: { code, message, retryable, meta? } } — internals never leak.",
                    "required": ["ok", "error"],
                    "properties": {
                        "ok": { "type": "boolean", "const": false },
                        "error": { "$ref": "#/components/schemas/ErrorBody" },
                    },
                    "additionalProperties": false,
                },
                "ErrorBody": {
                    "type": "object",
                    "required": ["code", "message", "retryable"],
                    "properties": {
                        "code": { "type": "string", "minLength": 1 },
                        "message": { "type": "string" },
                        "retryable": { "type": "boolean" },
                        "meta": {},
                        "debug": { "description": "Only emitted in explicitly enabled, redacted debug mode." },
                    },
                    "additionalProperties": false,
                },
            },
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use keel_registry::ModuleManifest;

    fn manifest() -> ModuleManifest {
        ModuleManifest::from_toml(
            r#"
[module]
name = "appointments"
version = "0.1.0"
api = 1
maturity = "L0"
plane = "tenant"
description = "Clinic appointments"

[capabilities]
book = { profile = "COMMAND" }
list = { profile = "READ" }

[[routes]]
method = "POST"
path = "/api/v1/appointments"
operation = "book"
capability = "book"

[[routes]]
method = "GET"
path = "/api/v1/appointments/{id}"
operation = "list"
capability = "list"
"#,
        )
        .expect("manifest parses")
    }

    #[test]
    fn openapi_follows_the_platform_graph() {
        let graph = PlatformGraph::compile(vec![manifest()]).expect("graph compiles");
        let doc = emit_openapi(&graph, "keel-platform", "0.1.0");
        assert_eq!(doc["openapi"], "3.1.0");
        assert_eq!(doc["info"]["title"], "keel-platform");

        let paths = doc["paths"].as_object().expect("paths object");
        assert_eq!(paths.len(), 2);
        let book = &doc["paths"]["/api/v1/appointments"]["post"];
        assert_eq!(book["operationId"], "appointments__book");
        assert_eq!(book["tags"][0], "appointments");
        assert_eq!(book["x-kelson-capability"], "book");
        assert_eq!(book["x-kelson-plane"], "api");
        assert_eq!(book["x-kelson-public"], false);
        assert!(book["responses"]["200"].is_object());

        let list = &doc["paths"]["/api/v1/appointments/{id}"]["get"];
        assert_eq!(list["operationId"], "appointments__list");
        assert_eq!(list["parameters"][0]["name"], "id");
        assert_eq!(list["parameters"][0]["in"], "path");
    }

    #[test]
    fn conditional_routes_publish_if_match_and_etag_contracts() {
        let manifest = ModuleManifest::from_toml(
            r#"
[module]
name = "appointments"
version = "0.1.0"
api = 1
maturity = "L0"
plane = "tenant"
description = "Clinic appointments"

[capabilities]
show = { profile = "READ" }
cancel = { profile = "COMMAND" }

[[routes]]
method = "GET"
path = "/api/v1/appointments/{id}"
operation = "show"
capability = "show"
bindings = [{ param = "id", model = "Appointment", version_column = "version" }]

[[routes]]
method = "DELETE"
path = "/api/v1/appointments/{id}"
operation = "cancel"
capability = "cancel"
bindings = [{ param = "id", model = "Appointment", version_column = "version", require_if_match = true }]
"#,
        ).expect("conditional routes parse");
        let graph = PlatformGraph::compile(vec![manifest]).expect("conditional graph compiles");
        let doc = emit_openapi(&graph, "keel-platform", "0.1.0");
        let show = &doc["paths"]["/api/v1/appointments/{id}"]["get"];
        assert_eq!(
            show["responses"]["200"]["headers"]["ETag"]["schema"]["type"],
            "string"
        );
        assert_eq!(
            show["responses"]["304"]["headers"]["ETag"]["schema"]["type"],
            "string"
        );
        let cancel = &doc["paths"]["/api/v1/appointments/{id}"]["delete"];
        let params = cancel["parameters"].as_array().expect("parameters");
        assert!(params.iter().any(|parameter| {
            parameter["name"] == "If-Match"
                && parameter["in"] == "header"
                && parameter["required"] == true
        }));
        assert!(cancel["responses"]["412"].is_object());
        assert!(cancel["responses"]["428"].is_object());
    }

    #[test]
    fn emission_is_deterministic() {
        let graph = PlatformGraph::compile(vec![manifest()]).expect("graph compiles");
        let first = emit_openapi(&graph, "t", "1").to_string();
        let second = emit_openapi(&graph, "t", "1").to_string();
        assert_eq!(first, second);
    }

    fn constrained_manifest() -> ModuleManifest {
        ModuleManifest::from_toml(
            r#"
[module]
name = "notes"
version = "0.1.0"
api = 1
maturity = "L0"
plane = "tenant"
description = "Notes"

[capabilities]
create = { profile = "COMMAND" }

[[routes]]
method = "POST"
path = "/api/v1/notes"
operation = "create"
capability = "create"

[[routes]]
method = "GET"
path = "/api/v1/notes/legacy"
operation = "create"
capability = "create"
deprecated = true
sunset = "Wed, 11 Nov 2026 00:00:00 GMT"

[[validation]]
operation = "create"
field = "title"
rules = ["required", "max:120"]

[[validation]]
operation = "create"
field = "body"
rules = ["min:10"]

[[validation]]
operation = "create"
field = "kind"
rules = ["one_of:personal,work"]
"#,
        )
        .expect("manifest parses")
    }

    /// Wave 1: sdk:openapi emits required/min/max/one_of constraints from
    /// [[validation]] entries, and deprecated routes carry the
    /// OpenAPI-native marker.
    #[test]
    fn openapi_emits_validation_constraints_and_deprecation() {
        let graph = PlatformGraph::compile(vec![constrained_manifest()]).expect("graph compiles");
        let doc = emit_openapi(&graph, "keel-platform", "0.1.0");

        let create = &doc["paths"]["/api/v1/notes"]["post"];
        let schema = &create["requestBody"]["content"]["application/json"]["schema"];
        assert_eq!(schema["type"], "object");
        assert_eq!(schema["properties"]["title"]["maxLength"], 120);
        assert_eq!(schema["properties"]["body"]["minLength"], 10);
        assert_eq!(
            schema["properties"]["kind"]["enum"],
            json!(["personal", "work"])
        );
        let required = schema["required"].as_array().expect("required list");
        assert!(required.contains(&json!("title")));
        assert!(!required.contains(&json!("body")));
        assert_eq!(create["requestBody"]["required"], true);

        // Deprecated route carries the OpenAPI-native marker; GET routes
        // carry no request body. Both carry their declared route version as
        // an operation extension (Wave 4 Phase 8, docs/19 L223).
        let legacy = &doc["paths"]["/api/v1/notes/legacy"]["get"];
        assert_eq!(legacy["deprecated"], true);
        assert!(legacy.get("requestBody").is_none());
        assert_eq!(create["x-kelson-version"], "v1");
        assert_eq!(legacy["x-kelson-version"], "v1");
    }

    /// Wave 4 Phase 1: type rules override the default `"type": "string"`
    /// (3.1 type arrays with `nullable`), numeric comparisons emit the
    /// JSON-Schema-2020-12 numeric keywords, and `multipleOf` carries over.
    #[test]
    fn openapi_emits_wave4_type_and_numeric_hints() {
        let manifest = ModuleManifest::from_toml(
            r#"
[module]
name = "ledger"
version = "0.1.0"
api = 1
maturity = "L0"
plane = "tenant"
description = "Ledger"

[capabilities]
create = { profile = "COMMAND" }

[[routes]]
method = "POST"
path = "/api/v1/ledger"
operation = "create"
capability = "create"

[[validation]]
operation = "create"
field = "amount"
rules = ["required", "numeric", "gt:0", "lte:1000", "multiple_of:0.5"]

[[validation]]
operation = "create"
field = "note"
rules = ["nullable", "string", "max:64"]

[[validation]]
operation = "create"
field = "kind"
rules = ["string", "max:16"]
"#,
        )
        .expect("manifest parses");

        let graph = PlatformGraph::compile(vec![manifest]).expect("graph compiles");
        let doc = emit_openapi(&graph, "keel-platform", "0.1.0");
        let schema = &doc["paths"]["/api/v1/ledger"]["post"]["requestBody"]["content"]
            ["application/json"]["schema"];

        let amount = &schema["properties"]["amount"];
        assert_eq!(amount["type"], "number");
        assert_eq!(amount["exclusiveMinimum"], json!(0.0));
        assert_eq!(amount["maximum"], json!(1000.0));
        assert_eq!(amount["multipleOf"], json!(0.5));

        // nullable widens the type to a 3.1 type array; without it the
        // declared (or default) type stays a plain string.
        assert_eq!(
            json!(["string", "null"]),
            schema["properties"]["note"]["type"]
        );
        assert_eq!(json!("string"), schema["properties"]["kind"]["type"]);

        let required = schema["required"].as_array().expect("required list");
        assert!(required.contains(&json!("amount")));
        assert!(!required.contains(&json!("note")));
    }
    #[test]
    fn openapi_publishes_bounded_ingress_and_precondition_error_contracts() {
        let graph = PlatformGraph::compile(vec![manifest()]).expect("graph compiles");
        let doc = emit_openapi(&graph, "keel-platform", "0.1.0");
        let responses = &doc["paths"]["/api/v1/appointments"]["post"]["responses"];
        for status in [
            "400", "401", "403", "409", "412", "413", "414", "422", "428", "429", "431", "503",
            "504",
        ] {
            assert!(responses[status].is_object(), "missing response {status}");
            assert_eq!(
                responses[status]["content"]["application/json"]["schema"]["$ref"],
                "#/components/schemas/ErrorEnvelope"
            );
        }
        assert_eq!(
            doc["components"]["schemas"]["ErrorBody"]["required"],
            json!(["code", "message", "retryable"])
        );
        assert_eq!(
            doc["components"]["schemas"]["ErrorEnvelope"]["properties"]["ok"]["const"],
            false
        );
    }
}
