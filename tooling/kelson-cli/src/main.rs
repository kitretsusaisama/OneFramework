use std::path::PathBuf;
use std::process::ExitCode;

use kelson_cli::{
    cmd_about, cmd_agent_list, cmd_check, cmd_config_show, cmd_data_catalog, cmd_data_products,
    cmd_dev_classes, cmd_doctor, cmd_edge_list, cmd_event_replay, cmd_explain,
    cmd_extension_inspect, cmd_extension_list, cmd_extension_permissions, cmd_generation_list,
    cmd_infra_inventory, cmd_infra_providers, cmd_lineage_trace, cmd_migrate_rollback,
    cmd_migrate_status, cmd_new, cmd_placement_explain, cmd_query_explain, cmd_queue_work,
    cmd_release_inspect, cmd_release_verify, cmd_rollout_rollback, cmd_rollout_status,
    cmd_route_list, cmd_serve, cmd_tool_list, cmd_worker_drain, cmd_workflow_list, generate_agent,
    generate_contract, generate_controller, generate_event, generate_form, generate_job,
    generate_mcp, generate_middleware, generate_migration, generate_model, generate_module,
    generate_policy, generate_seeder, generate_test, generate_tool, CliOutput,
};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dry_run = args.iter().any(|a| a == "--dry-run");
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));

    match args.first().map(String::as_str) {
        Some("new") => {
            let app = args.get(1).map(String::as_str).unwrap_or("my-app");
            let profile = arg_value(&args, "--profile").unwrap_or("starter");
            let starter = arg_value(&args, "--starter").unwrap_or("minimal@stable");
            print_result(cmd_new(&cwd.join(app), app, profile, starter, dry_run))
        }
        Some("make:controller") => {
            let name = args.get(1).map(String::as_str).unwrap_or("AppController");
            let is_resource = args.iter().any(|a| a == "--resource");
            print_result(generate_controller(&cwd, name, is_resource, dry_run))
        }
        Some("make:model") => {
            let name = args.get(1).map(String::as_str).unwrap_or("Item");
            let with_migration = args.iter().any(|a| a == "--migration" || a == "-m");
            print_result(generate_model(&cwd, name, with_migration, dry_run))
        }
        Some("make:module") => {
            let name = args.get(1).map(String::as_str).unwrap_or("Orders");
            print_result(generate_module(&cwd, name, dry_run))
        }
        Some("make:migration") => {
            let name = args.get(1).map(String::as_str).unwrap_or("create_table");
            print_result(generate_migration(&cwd, name, dry_run))
        }
        Some("make:job") => {
            let name = args
                .get(1)
                .map(String::as_str)
                .unwrap_or("SendNotificationJob");
            print_result(generate_job(&cwd, name, dry_run))
        }
        Some("make:event") => {
            let name = args
                .get(1)
                .map(String::as_str)
                .unwrap_or("UserRegisteredEvent");
            print_result(generate_event(&cwd, name, dry_run))
        }
        Some("make:policy") => {
            let name = args.get(1).map(String::as_str).unwrap_or("PostPolicy");
            let model = arg_value(&args, "--model");
            let resource = arg_value(&args, "--resource");
            print_result(generate_policy(&cwd, name, model, resource, dry_run))
        }
        Some("make:form") => {
            let name = args.get(1).map(String::as_str).unwrap_or("CreatePostForm");
            let model = arg_value(&args, "--model");
            let is_api = args.iter().any(|a| a == "--api");
            print_result(generate_form(&cwd, name, model, is_api, dry_run))
        }
        Some("make:test") => {
            let name = args.get(1).map(String::as_str).unwrap_or("PostServiceTest");
            let test_type = arg_value(&args, "--type").unwrap_or("unit");
            print_result(generate_test(&cwd, name, test_type, dry_run))
        }
        Some("make:contract") => {
            let name = args.get(1).map(String::as_str).unwrap_or("Order");
            print_result(generate_contract(&cwd, name, dry_run))
        }
        Some("make:agent") => {
            let name = args.get(1).map(String::as_str).unwrap_or("AssistantAgent");
            let model = arg_value(&args, "--model");
            let force = args.iter().any(|a| a == "--force");
            print_result(generate_agent(&cwd, name, model, &[], dry_run, force))
        }
        Some("make:tool") => {
            let name = args
                .get(1)
                .map(String::as_str)
                .unwrap_or("LookupPatientTool");
            let operation = arg_value(&args, "--operation");
            let capability = arg_value(&args, "--capability");
            let force = args.iter().any(|a| a == "--force");
            print_result(generate_tool(
                &cwd, name, operation, capability, dry_run, force,
            ))
        }
        Some("make:mcp") => {
            let name = args.get(1).map(String::as_str).unwrap_or("ClinicMcpServer");
            let force = args.iter().any(|a| a == "--force");
            print_result(generate_mcp(&cwd, name, dry_run, force))
        }
        Some("make:middleware") => {
            let name = args.get(1).map(String::as_str).unwrap_or("Authenticate");
            print_result(generate_middleware(&cwd, name, dry_run))
        }
        Some("make:seeder") => {
            let name = args.get(1).map(String::as_str).unwrap_or("DatabaseSeeder");
            print_result(generate_seeder(&cwd, name, dry_run))
        }
        Some("route:list") => print_ok(cmd_route_list(&cwd)),
        Some("about") => print_ok(cmd_about(&cwd)),
        Some("config:show") => print_result(cmd_config_show(&cwd)),
        Some("migrate:status") => print_ok(cmd_migrate_status(&cwd)),
        Some("migrate:rollback") => {
            let steps = arg_value(&args, "--step")
                .and_then(|s| s.parse::<u32>().ok())
                .unwrap_or(1);
            print_ok(cmd_migrate_rollback(&cwd, steps, dry_run))
        }
        Some("serve") => {
            let host = arg_value(&args, "--host").unwrap_or("127.0.0.1");
            let port = arg_value(&args, "--port")
                .and_then(|p| p.parse::<u16>().ok())
                .unwrap_or(8000);
            print_ok(cmd_serve(host, port, dry_run))
        }
        Some("queue:work") => {
            let queue = arg_value(&args, "--queue").unwrap_or("default");
            print_ok(cmd_queue_work(queue, dry_run))
        }
        Some("agent:list") => print_ok(cmd_agent_list(&cwd)),
        Some("tool:list") => print_ok(cmd_tool_list(&cwd)),
        Some("workflow:list") => print_ok(cmd_workflow_list(&cwd)),
        Some("event:replay") => {
            let mode = arg_value(&args, "--mode").unwrap_or("rebuild");
            let tenant = arg_value(&args, "--tenant");
            print_ok(cmd_event_replay(mode, tenant, dry_run))
        }
        Some("worker:drain") => {
            let worker = arg_value(&args, "--worker").unwrap_or("relay-worker-1");
            print_ok(cmd_worker_drain(worker, dry_run))
        }
        Some("release:inspect") => {
            let manifest = args
                .get(1)
                .map(String::as_str)
                .unwrap_or("release-manifest.json");
            print_ok(cmd_release_inspect(&cwd, manifest))
        }
        Some("generation:list") => print_ok(cmd_generation_list(&cwd)),
        Some("rollout:status") => print_ok(cmd_rollout_status(&cwd)),
        Some("rollout:rollback") => {
            let env = args.get(1).map(String::as_str).unwrap_or("production");
            print_ok(cmd_rollout_rollback(env, dry_run))
        }
        Some("infra:providers") => print_ok(cmd_infra_providers(&cwd)),
        Some("infra:inventory") => print_ok(cmd_infra_inventory(&cwd)),
        Some("placement:explain") => {
            let workload = args.get(1).map(String::as_str).unwrap_or("app-workload");
            print_ok(cmd_placement_explain(&cwd, workload))
        }
        Some("edge:list") => print_ok(cmd_edge_list(&cwd)),
        Some("data:catalog") => print_ok(cmd_data_catalog(&cwd)),
        Some("data:products") => print_ok(cmd_data_products(&cwd)),
        Some("query:explain") => {
            let name = args
                .get(1)
                .map(String::as_str)
                .unwrap_or("federated_analytics_query");
            print_ok(cmd_query_explain(&cwd, name))
        }
        Some("lineage:trace") => {
            let artifact = args.get(1).map(String::as_str).unwrap_or("core_dataset");
            print_ok(cmd_lineage_trace(&cwd, artifact))
        }
        Some("extension:list") => print_ok(cmd_extension_list(&cwd)),
        Some("extension:inspect") => {
            let id = args
                .get(1)
                .map(String::as_str)
                .unwrap_or("kelson.auth.saml");
            print_ok(cmd_extension_inspect(&cwd, id))
        }
        Some("extension:permissions") => {
            let id = args
                .get(1)
                .map(String::as_str)
                .unwrap_or("kelson.auth.saml");
            print_ok(cmd_extension_permissions(&cwd, id))
        }
        Some("dev") => print_ok(cmd_dev_classes()),
        Some("check") => print_result(cmd_check(&cwd, &cwd)),
        Some("doctor") => print_ok(cmd_doctor(&cwd)),
        Some("explain") => {
            let id = args.get(1).map(String::as_str).unwrap_or("0034");
            print_result(cmd_explain(&cwd, id))
        }
        Some("release") if args.get(1).map(String::as_str) == Some("verify") => {
            let Some(path) = args.get(2) else {
                eprintln!("usage: kelson release verify <install-manifest.json>");
                return ExitCode::FAILURE;
            };
            print_result(cmd_release_verify(&cwd, PathBuf::from(path).as_path()))
        }
        _ => {
            println!("usage: kelson <new|make:controller|make:model|make:module|make:migration|make:job|make:event|make:policy|make:form|make:test|make:contract|make:agent|make:tool|make:mcp|dev|check|doctor|explain|release verify> [--dry-run] [--force] [--json]");
            ExitCode::SUCCESS
        }
    }
}

fn arg_value<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    args.windows(2)
        .find(|w| w[0] == flag)
        .map(|w| w[1].as_str())
}

fn print_ok<T: serde::Serialize>(out: CliOutput<T>) -> ExitCode {
    println!(
        "{}",
        serde_json::to_string_pretty(&out).unwrap_or_else(|_| "{}".to_string())
    );
    ExitCode::SUCCESS
}

fn print_result<T: serde::Serialize>(
    res: Result<CliOutput<T>, kelson_cli::CliDiagnostic>,
) -> ExitCode {
    match res {
        Ok(out) => print_ok(out),
        Err(diag) => {
            eprintln!(
                "{}",
                serde_json::to_string_pretty(&diag).unwrap_or_else(|_| "{}".to_string())
            );
            ExitCode::FAILURE
        }
    }
}
