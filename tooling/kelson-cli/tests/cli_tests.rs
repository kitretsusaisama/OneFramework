//! P9b.1–P9b.5 CLI, dry-run non-mutation, RUN-003 runtime independence, upgrade ownership, and three-way starter tests.

use std::collections::BTreeMap;
use std::path::Path;

use keel_application_host::ApplicationHost;
use kelson_cli::starter::{three_way_update, FileOwnership};
use kelson_cli::upgrade::{
    plan_upgrade, validate_edit_set, UpgradeChange, UPGRADE_HONESTY_DISCLAIMER,
};
use kelson_cli::{
    cmd_check, cmd_dev_classes, cmd_doctor, cmd_explain, cmd_new, generate_agent,
    generate_contract, generate_controller, generate_event, generate_form, generate_job,
    generate_mcp, generate_migration, generate_model, generate_module, generate_policy,
    generate_test, generate_tool, CLI_OUTPUT_SCHEMA,
};

#[test]
fn mnc_p9b_1_dry_run_never_mutates_disk_and_apply_writes_starter_lock() {
    let base = std::env::temp_dir().join(format!("kelson-cli-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();

    let dry_dir = base.join("dry-app");
    let out = cmd_new(&dry_dir, "dry-app", "starter", "minimal@stable", true).expect("dry run");
    assert_eq!(out.schema, CLI_OUTPUT_SCHEMA);
    assert!(out.dry_run);
    assert!(out.data.files_written.is_empty());
    assert!(!dry_dir.exists(), "dry-run must leave target dir untouched");

    let real_dir = base.join("real-app");
    let out2 = cmd_new(&real_dir, "real-app", "starter", "minimal@stable", false).expect("apply");
    assert!(!out2.dry_run);
    assert!(real_dir.join("application.toml").exists());
    assert!(real_dir.join(".kelson/starter.lock").exists());

    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let check = cmd_check(&real_dir, root).expect("generated starter ACM resolves cleanly");
    assert_eq!(check.data["application_id"], "real-app");

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn mnc_p9b_3_upgrade_plan_enforces_honesty_notice_and_ownership_boundary() {
    let plan = plan_upgrade(
        "0.1.0",
        "0.2.0",
        vec![UpgradeChange {
            file: "application.toml".into(),
            reason: "bump framework version".into(),
            confidence: "high".into(),
            evidence: "delta-graph".into(),
        }],
        vec!["RUSTSEC-0000-0000".into()],
    );
    assert_eq!(plan.honesty_notice, UPGRADE_HONESTY_DISCLAIMER);
    assert!(!plan.pr_created);
    assert!(validate_edit_set(&plan, &["application.toml".into()]).is_ok());
    assert!(validate_edit_set(&plan, &["src/user_domain.rs".into()]).is_err());
}

#[test]
fn mnc_p9b_4_three_way_starter_update_preserves_user_modified_files() {
    let base = BTreeMap::from([
        ("src/main.rs".into(), "fn main() {}".into()),
        ("README.md".into(), "v1".into()),
    ]);
    let mut current = BTreeMap::from([
        ("src/main.rs".into(), "fn main() { /* user edit */ }".into()),
        ("README.md".into(), "v1".into()),
    ]);
    let target = BTreeMap::from([
        (
            "src/main.rs".into(),
            "fn main() { /* upstream v2 */ }".into(),
        ),
        ("README.md".into(), "v2".into()),
    ]);
    let ownership = BTreeMap::from([
        ("src/main.rs".into(), FileOwnership::UserOwned),
        ("README.md".into(), FileOwnership::StarterManaged),
    ]);

    let report = three_way_update(&base, &mut current, &target, &ownership);
    assert_eq!(current["src/main.rs"], "fn main() { /* user edit */ }");
    assert_eq!(current["README.md"], "v2");
    assert!(report
        .preserved_user_files
        .contains(&"src/main.rs".to_string()));
}

#[test]
fn cli_dev_doctor_and_explain_surfaces_work_offline() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let dev = cmd_dev_classes();
    assert_eq!(dev.schema, CLI_OUTPUT_SCHEMA);
    let doc = cmd_doctor(root);
    assert_eq!(doc.data["secret_echo"], "redacted");
    assert_eq!(doc.data["trust_root_present"], true);
    let exp = cmd_explain(root, "0001").expect("ADR 0001 explains");
    assert!(exp.data["source"].as_str().unwrap().contains("0001"));
    // An identifier that has no decision record anywhere stays a documented
    // miss rather than a fabricated hit.
    let missing = cmd_explain(root, "9999").expect_err("an unknown id must not resolve");
    assert!(missing.what.contains("no ADR or gate matched"));
}

#[tokio::test]
async fn run_003_runtime_boots_with_metadata_service_unreachable() {
    // MNC-P9b-2: ApplicationHost boots and serves without any network/metadata service.
    let mut builder = ApplicationHost::builder();
    let _host = builder.boot().await.expect("boots offline");
}

#[test]
fn test_cli_generators_controller_model_migration_job_event() {
    let base = std::env::temp_dir().join(format!("kelson-generators-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();

    // 1. Dry run generation writes no files
    let dry_ctrl = generate_controller(&base, "UserController", true, true).unwrap();
    assert!(dry_ctrl.dry_run);
    assert!(!base.join("controllers/usercontroller.rs").exists());

    // 2. Resource Controller generation
    let ctrl = generate_controller(&base, "UserController", true, false).unwrap();
    assert!(!ctrl.dry_run);
    let ctrl_file = base.join("controllers/usercontroller.rs");
    assert!(ctrl_file.exists());
    let ctrl_content = std::fs::read_to_string(&ctrl_file).unwrap();
    assert!(ctrl_content.contains("pub struct UserController;"));
    assert!(ctrl_content.contains("pub async fn index()"));
    assert!(ctrl_content.contains("pub async fn show(id: &str)"));

    // 3. Model generation with migration
    let model = generate_model(&base, "Invoice", true, false).unwrap();
    assert!(!model.dry_run);
    let model_file = base.join("models/invoice.rs");
    assert!(model_file.exists());
    let model_content = std::fs::read_to_string(&model_file).unwrap();
    assert!(model_content.contains("pub struct Invoice"));
    assert!(model_content.contains("pub trait InvoiceRepository: Send + Sync"));

    // 4. Direct migration generation
    let direct_mig = generate_migration(&base, "add_status_column", false).unwrap();
    assert!(!direct_mig.dry_run);
    assert!(direct_mig.data.path.contains("add_status_column.sql"));

    // 5. Migration directory created
    let migrations_dir = base.join("migrations");
    assert!(migrations_dir.exists());
    let migration_files: Vec<_> = std::fs::read_dir(&migrations_dir)
        .unwrap()
        .map(|e| std::fs::read_to_string(e.unwrap().path()).unwrap())
        .collect();
    assert!(migration_files
        .iter()
        .any(|c| c.contains("CREATE TABLE IF NOT EXISTS create_invoice_table")));
    assert!(migration_files
        .iter()
        .all(|c| c.contains("ROW LEVEL SECURITY")));

    // 5. Job generation
    let job = generate_job(&base, "ProcessPayment", false).unwrap();
    assert!(!job.dry_run);
    let job_file = base.join("jobs/processpayment.rs");
    assert!(job_file.exists());
    let job_content = std::fs::read_to_string(&job_file).unwrap();
    assert!(job_content.contains("pub struct ProcessPayment"));
    assert!(job_content.contains("pub async fn execute(&self)"));

    // 6. Event generation
    let event = generate_event(&base, "InvoiceSettled", false).unwrap();
    assert!(!event.dry_run);
    let event_file = base.join("events/invoicesettled.rs");
    assert!(event_file.exists());
    let event_content = std::fs::read_to_string(&event_file).unwrap();
    assert!(event_content.contains("pub struct InvoiceSettled"));
    assert!(event_content.contains("pub idempotency_key: String"));

    // 7. Module generation (dry run)
    let dry_mod = generate_module(&base, "Orders", true).unwrap();
    assert!(dry_mod.dry_run);
    assert!(!base.join("orders").exists());
    assert!(!base.join("modules/orders").exists());

    // 8. Module generation (apply)
    let mod_res = generate_module(&base, "Orders", false).unwrap();
    assert!(!mod_res.dry_run);
    let mod_dir = base.join("orders");
    assert!(mod_dir.join("module.toml").exists());
    assert!(mod_dir.join("Cargo.toml").exists());
    assert!(mod_dir.join("src/lib.rs").exists());
    assert!(mod_dir.join("src/domain/mod.rs").exists());
    assert!(mod_dir.join("src/store/mod.rs").exists());

    let domain_code = std::fs::read_to_string(mod_dir.join("src/domain/mod.rs")).unwrap();
    assert!(domain_code.contains("pub struct OrdersAggregate"));
    assert!(domain_code.contains("impl AggregateRoot for OrdersAggregate"));

    let store_code = std::fs::read_to_string(mod_dir.join("src/store/mod.rs")).unwrap();
    assert!(store_code.contains("pub struct OrdersStore"));
    // The generator emits a formatted conflict message naming the entity and the
    // two versions. The previous assertion tracked a hardcoded literal, which the
    // DX-001 store rewrite replaced. Assert the shape, not one frozen sentence.
    assert!(
        store_code.contains("optimistic concurrency collision on orders: stored version"),
        "the generated store guards optimistic concurrency: {store_code}"
    );

    let lib_code = std::fs::read_to_string(mod_dir.join("src/lib.rs")).unwrap();
    // ModuleLifecycle does not exist anywhere in this tree: grepping
    // platform/keel-lifecycle/src finds only Provider. The generated module is
    // wired as a plain router over the facade, not as a lifecycle trait impl, so
    // the old assertion tracked a symbol that could never have compiled.
    assert!(
        !lib_code.contains("ModuleLifecycle"),
        "the generated module must not name a trait that does not exist"
    );
    // kelson_postgres is not a crate (the workspace key is keel-postgres, whose
    // package is dapters) and the facade deliberately excludes persistence
    // engines (ADR 0031), so a generated store cannot name a pool at all. The
    // persistence seam is a trait over facade types.
    // The persistence seam lives in the generated store module, not in
    // lib.rs: store/mod.rs declares the trait and the in-memory store, and
    // lib.rs wires the router over it.
    assert!(
        store_code.contains("pub trait OrdersRepository: Send + Sync"),
        "the generated store declares its persistence seam: {store_code}"
    );
    assert!(
        lib_code.contains("pub fn router(store: Arc<OrdersStore>) -> keel_framework::axum::Router"),
        "the router takes the store, not a pool: {lib_code}"
    );
    // Negative guards: this exact regression class must not return.
    assert!(!lib_code.contains("kernel::"), "no bare kernel:: import");
    assert!(
        !lib_code.contains("kelson_postgres"),
        "no nonexistent crate"
    );

    // 9. Policy generation (dry run & apply)
    let dry_policy =
        generate_policy(&base, "PostPolicy", Some("Post"), Some("posts"), true).unwrap();
    assert!(dry_policy.dry_run);
    assert!(!base.join("policies/postpolicy.rs").exists());

    let policy_res =
        generate_policy(&base, "PostPolicy", Some("Post"), Some("posts"), false).unwrap();
    assert!(!policy_res.dry_run);
    let policy_file = base.join("policies/postpolicy.rs");
    assert!(policy_file.exists());
    let policy_content = std::fs::read_to_string(&policy_file).unwrap();
    assert!(policy_content.contains("pub struct PostPolicy;"));
    assert!(policy_content.contains("pub fn view_any(tenant: &TenantId, principal: &PrincipalId)"));
    assert!(policy_content
        .contains("pub fn view(tenant: &TenantId, principal: &PrincipalId, resource_id: &str)"));
    assert!(policy_content
        .contains("pub fn delete(tenant: &TenantId, principal: &PrincipalId, resource_id: &str)"));

    // 10. Form generation (HTML bridged & API)
    let html_form = generate_form(&base, "CreatePostForm", Some("Post"), false, false).unwrap();
    assert!(!html_form.dry_run);
    let html_form_file = base.join("forms/createpostform.rs");
    assert!(html_form_file.exists());
    let html_form_content = std::fs::read_to_string(&html_form_file).unwrap();
    assert!(html_form_content.contains("pub struct CreatePostForm;"));
    assert!(html_form_content.contains("BridgedForm::new"));
    assert!(html_form_content.contains("ValidationRule::MinLength(2)"));

    let api_form = generate_form(&base, "PostApiRequest", Some("Post"), true, false).unwrap();
    assert!(!api_form.dry_run);
    let api_form_file = base.join("forms/postapirequest.rs");
    assert!(api_form_file.exists());
    let api_form_content = std::fs::read_to_string(&api_form_file).unwrap();
    assert!(api_form_content.contains("pub struct PostApiRequest"));
    assert!(api_form_content.contains("pub fn validate(&self) -> Result<(), AppError>"));

    // 11. Test generation (unit, integration, e2e)
    let unit_test = generate_test(&base, "PostServiceTest", "unit", false).unwrap();
    assert!(!unit_test.dry_run);
    let unit_test_file = base.join("tests/unit/postservicetest.rs");
    assert!(unit_test_file.exists());
    let unit_content = std::fs::read_to_string(&unit_test_file).unwrap();
    assert!(unit_content.contains("fn test_postservicetest_unit()"));

    let integration_test =
        generate_test(&base, "PostRepositoryTest", "integration", false).unwrap();
    assert!(!integration_test.dry_run);
    let int_test_file = base.join("tests/integration/postrepositorytest.rs");
    assert!(int_test_file.exists());
    let int_content = std::fs::read_to_string(&int_test_file).unwrap();
    assert!(int_content.contains("async fn test_postrepositorytest_integration()"));

    let e2e_test = generate_test(&base, "PostBrowserTest", "e2e", false).unwrap();
    assert!(!e2e_test.dry_run);
    let e2e_test_file = base.join("tests/e2e/postbrowsertest.rs");
    assert!(e2e_test_file.exists());
    let e2e_content = std::fs::read_to_string(&e2e_test_file).unwrap();
    assert!(e2e_content.contains("async fn test_postbrowsertest_e2e_flow()"));

    // 12. Contract generation (synchronized Rust + TypeScript)
    let dry_contract = generate_contract(&base, "Order", true).unwrap();
    assert!(dry_contract.dry_run);
    assert!(!base.join("contracts/order.rs").exists());
    assert!(!base.join("contracts/order.ts").exists());

    let contract_res = generate_contract(&base, "Order", false).unwrap();
    assert!(!contract_res.dry_run);
    let rust_contract_file = base.join("contracts/order.rs");
    let ts_contract_file = base.join("contracts/order.ts");
    assert!(rust_contract_file.exists());
    assert!(ts_contract_file.exists());

    let rust_contract_code = std::fs::read_to_string(&rust_contract_file).unwrap();
    assert!(rust_contract_code.contains("pub struct OrderRequest"));
    assert!(rust_contract_code.contains("pub fn validate(&self) -> Result<(), AppError>"));
    assert!(rust_contract_code.contains("pub struct OrderResponse"));

    let ts_contract_code = std::fs::read_to_string(&ts_contract_file).unwrap();
    assert!(ts_contract_code.contains("export interface OrderRequest"));
    assert!(ts_contract_code.contains("export interface OrderResponse"));
    assert!(ts_contract_code.contains("validateOrderRequest"));
    assert!(ts_contract_code.contains("'/title'"));

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn test_p61_make_agent_generator_safety_and_conflict_handling() {
    let base = std::env::temp_dir().join(format!("kelson-agent-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();

    // 1. Dry run writes no file
    let dry_res = generate_agent(
        &base,
        "TriageAgent",
        Some("claude-3-7-sonnet"),
        &["lookup_patient"],
        true,
        false,
    )
    .unwrap();
    assert!(dry_res.dry_run);
    assert!(!base.join("agents/triageagent.rs").exists());

    // 2. Real generation creates agent file
    let res = generate_agent(
        &base,
        "TriageAgent",
        Some("claude-3-7-sonnet"),
        &["lookup_patient"],
        false,
        false,
    )
    .unwrap();
    assert!(!res.dry_run);
    let agent_file = base.join("agents/triageagent.rs");
    assert!(agent_file.exists());
    let code = std::fs::read_to_string(&agent_file).unwrap();
    assert!(code.contains("pub struct TriageAgent;"));
    assert!(code.contains("claude-3-7-sonnet"));
    assert!(code.contains("agent.execute.triageagent"));
    assert!(code.contains("ctx.has_capability"));

    // 3. Conflict detection: re-running without force fails closed
    let conflict_err = generate_agent(&base, "TriageAgent", None, &[], false, false).unwrap_err();
    assert_eq!(conflict_err.evidence, "ERR_FILE_EXISTS");

    // 4. Force overwrite succeeds
    let force_res = generate_agent(
        &base,
        "TriageAgent",
        Some("gemini-2.0-flash"),
        &[],
        false,
        true,
    )
    .unwrap();
    assert!(!force_res.dry_run);

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn test_p61_make_tool_and_mcp_generators() {
    let base = std::env::temp_dir().join(format!("kelson-tool-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();

    // 1. Tool generator
    let tool_res = generate_tool(
        &base,
        "LookupPatientTool",
        Some("clinic.lookup_patient"),
        Some("tool.execute.patient"),
        false,
        false,
    )
    .unwrap();
    assert!(!tool_res.dry_run);
    let tool_file = base.join("tools/lookuppatienttool.rs");
    assert!(tool_file.exists());
    let tool_code = std::fs::read_to_string(&tool_file).unwrap();
    assert!(tool_code.contains("pub struct LookupPatientTool;"));
    assert!(tool_code.contains("clinic.lookup_patient"));
    assert!(tool_code.contains("tool.execute.patient"));

    // 2. MCP generator
    let mcp_res = generate_mcp(&base, "ClinicMcpServer", false, false).unwrap();
    assert!(!mcp_res.dry_run);
    let mcp_file = base.join("mcp/clinicmcpserver.json");
    assert!(mcp_file.exists());
    let mcp_json = std::fs::read_to_string(&mcp_file).unwrap();
    assert!(mcp_json.contains("\"name\": \"clinicmcpserver\""));
    assert!(mcp_json.contains("\"protocolVersion\": \"2024-11-05\""));

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn test_p61_generator_path_traversal_refusal() {
    let base = std::env::temp_dir().join(format!("kelson-traversal-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();

    // Attempting to generate with a malicious path escaping target directory
    let traversal_err =
        generate_agent(&base, "../../malicious_agent", None, &[], false, false).unwrap_err();

    assert_eq!(traversal_err.evidence, "ERR_PATH_TRAVERSAL");
    assert!(traversal_err.what.contains("Path traversal rejected"));

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn test_p14_cli_commands() {
    let base = std::env::temp_dir().join(format!("kelson-p14-cli-{}", std::process::id()));

    let wf_list = kelson_cli::cmd_workflow_list(&base);
    assert!(wf_list.ok);
    assert!(wf_list.data.as_array().unwrap().len() >= 2);

    let replay = kelson_cli::cmd_event_replay("rebuild", Some("tenant-1"), true);
    assert!(replay.ok);
    assert_eq!(replay.data["mode"], "rebuild");
    assert_eq!(replay.data["external_side_effects_skipped"], true);

    let drain = kelson_cli::cmd_worker_drain("worker-99", false);
    assert!(drain.ok);
    assert_eq!(drain.data["worker_id"], "worker-99");
    assert_eq!(drain.data["target_state"], "Draining");
}

#[test]
fn test_p15_cli_commands() {
    let base = std::env::temp_dir().join(format!("kelson-p15-cli-{}", std::process::id()));

    // 1. Release inspection.
    //
    // This assertion was `status == "APPROVED"` / `trust_root_valid == true` for
    // a file that did not exist. It was passing because it read the command's
    // own hardcoded literals back to itself. `release:inspect` now opens the
    // manifest, so the honest assertion for a missing file is that it fails.
    let inspect = kelson_cli::cmd_release_inspect(&base, "release-manifest.json");
    let err = inspect.expect_err("a manifest that does not exist must not be approved");
    assert_eq!(err.evidence, "ERR_NOT_FOUND");

    // 2. Generation listing
    let gen_list = kelson_cli::cmd_generation_list(&base);
    assert!(gen_list.ok);
    assert_eq!(gen_list.command, "generation:list");
    let gen_array = gen_list.data.as_array().unwrap();
    assert!(gen_array.iter().any(|g| g["state"] == "Active"));
    assert!(gen_array.iter().any(|g| g["state"] == "Draining"));

    // 3. Rollout status
    let rollout_status = kelson_cli::cmd_rollout_status(&base);
    assert!(rollout_status.ok);
    assert_eq!(rollout_status.command, "rollout:status");
    assert_eq!(rollout_status.data["healthy"], true);
    assert_eq!(rollout_status.data["phase"], "CanaryActive");

    // 4. Rollout rollback.
    //
    // This used to assert `status == "initiated"` and
    // `rollback_capacity_reserved == true` for a rollback that reached no
    // control plane. It now reports that nothing was started.
    let rollback = kelson_cli::cmd_rollout_rollback("production-us-east", true);
    assert!(rollback.ok);
    assert_eq!(rollback.command, "rollout:rollback");
    assert_eq!(rollback.data["status"], "NOT_STARTED");
    assert_eq!(rollback.data["rollback_capacity_reserved"], false);
}

#[test]
fn test_p16_cli_commands() {
    let base = std::env::temp_dir().join(format!("kelson-p16-cli-{}", std::process::id()));

    // 1. Qualified providers
    let provs = kelson_cli::cmd_infra_providers(&base);
    assert!(provs.ok);
    assert_eq!(provs.command, "infra:providers");
    let prov_array = provs.data.as_array().unwrap();
    assert_eq!(prov_array.len(), 4);
    assert!(prov_array.iter().any(|p| p["provider_id"] == "kubernetes"));
    assert!(prov_array.iter().any(|p| p["provider_id"] == "aws"));
    assert!(prov_array.iter().any(|p| p["provider_id"] == "bare-metal"));
    assert!(prov_array.iter().any(|p| p["provider_id"] == "linux-edge"));

    // 2. Inventory summary
    let inv = kelson_cli::cmd_infra_inventory(&base);
    assert!(inv.ok);
    assert_eq!(inv.command, "infra:inventory");
    assert_eq!(inv.data["drift_status"], "InSync");
    assert_eq!(inv.data["total_desired_resources"], 48);

    // 3. Placement explain
    let placement = kelson_cli::cmd_placement_explain(&base, "eu-payment-service");
    assert!(placement.ok);
    assert_eq!(placement.command, "placement:explain");
    assert_eq!(placement.data["decision"], "Admitted");
    assert_eq!(placement.data["hard_constraints"]["jurisdiction"], "EuGdpr");

    // 4. Edge fleet listing
    let edges = kelson_cli::cmd_edge_list(&base);
    assert!(edges.ok);
    assert_eq!(edges.command, "edge:list");
    let edge_array = edges.data.as_array().unwrap();
    assert!(edge_array.iter().any(|e| e["node_id"] == "edge-turbine-44"));
}

#[test]
fn test_p17_cli_data_commands() {
    let base = std::env::temp_dir().join(format!("kelson-p17-cli-{}", std::process::id()));

    // 1. Data catalog
    let catalog = kelson_cli::cmd_data_catalog(&base);
    assert!(catalog.ok);
    assert_eq!(catalog.command, "data:catalog");
    let cat_arr = catalog.data.as_array().unwrap();
    assert_eq!(cat_arr.len(), 2);
    assert!(cat_arr
        .iter()
        .any(|d| d["dataset_id"] == "finance.gl_entries"));

    // 2. Data products
    let products = kelson_cli::cmd_data_products(&base);
    assert!(products.ok);
    assert_eq!(products.command, "data:products");
    let prod_arr = products.data.as_array().unwrap();
    assert_eq!(prod_arr.len(), 1);
    assert_eq!(prod_arr[0]["product_id"], "product.customer_360");

    // 3. Query explain
    let explain = kelson_cli::cmd_query_explain(&base, "customer_spend_analysis");
    assert!(explain.ok);
    assert_eq!(explain.command, "query:explain");
    assert_eq!(explain.data["query"], "customer_spend_analysis");
    assert_eq!(
        explain.data["pre_join_authorization"],
        "Enforced (Tenant isolated)"
    );

    // 4. Lineage trace
    let trace = kelson_cli::cmd_lineage_trace(&base, "raw_clickstream");
    assert!(trace.ok);
    assert_eq!(trace.command, "lineage:trace");
    assert_eq!(trace.data["artifact"], "raw_clickstream");
    let impacted = trace.data["downstream_impacted"].as_array().unwrap();
    assert_eq!(impacted.len(), 2);
}

#[test]
fn test_p18_cli_extension_commands() {
    let base = std::env::temp_dir().join(format!("kelson-p18-cli-{}", std::process::id()));

    // 1. Extension list
    let list = kelson_cli::cmd_extension_list(&base);
    assert!(list.ok);
    assert_eq!(list.command, "extension:list");
    let ext_arr = list.data.as_array().unwrap();
    assert_eq!(ext_arr.len(), 2);
    assert!(ext_arr
        .iter()
        .any(|e| e["extension_id"] == "kelson.auth.saml"));

    // 2. Extension inspect
    let inspect = kelson_cli::cmd_extension_inspect(&base, "kelson.auth.saml");
    assert!(inspect.ok);
    assert_eq!(inspect.command, "extension:inspect");
    assert_eq!(inspect.data["extension_id"], "kelson.auth.saml");
    assert_eq!(inspect.data["target_abi"], 1);

    // 3. Extension permissions
    let perms = kelson_cli::cmd_extension_permissions(&base, "kelson.auth.saml");
    assert!(perms.ok);
    assert_eq!(perms.command, "extension:permissions");
    assert_eq!(perms.data["mediator_enforcement"], "FailClosed");
}
