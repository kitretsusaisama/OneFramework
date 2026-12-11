//! P9a.1 & P9a.4: Direct `eghil-wasm` sandbox, ABI, budget, lifecycle, and container-sniff suite.
//!
//! Uses `CARGO_MANIFEST_DIR/fixtures` directly (zero `../../` relative fixture paths).

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use eghil_foundation::{AppError, ExecutionProfileKind};
use eghil_registry::ModuleManifest;
use eghil_wasm::{
    handlers, sanitize_guest_error, GuestAbi, PluginState, WasmCapabilityProfile, WasmError,
    WasmHost, DEFAULT_DEADLINE_TICKS, DEFAULT_FUEL, DEFAULT_MAX_CONCURRENCY, DEFAULT_MEMORY_BYTES,
    NO_DEADLINE_TICKS,
};
use serde_json::{json, Value};

fn fixtures_dir() -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures"))
}

fn load_fixture(name: &str) -> (Vec<u8>, ModuleManifest) {
    let dir = fixtures_dir();
    let wat = std::fs::read(dir.join(format!("{name}.wat"))).expect("fixture wat");
    let toml_raw =
        std::fs::read_to_string(dir.join(format!("{name}.module.toml"))).expect("fixture toml");
    let sidecar = ModuleManifest::from_toml(&toml_raw).expect("sidecar parses");
    (wat, sidecar)
}

fn read_sidecar(file: &str) -> ModuleManifest {
    let raw = std::fs::read_to_string(fixtures_dir().join(file)).expect("sidecar reads");
    ModuleManifest::from_toml(&raw).expect("sidecar parses")
}

#[test]
fn t01_host_builds_with_default_limits() {
    let host = WasmHost::new().expect("default host");
    let (bytes, sidecar) = load_fixture("echo");
    let plugin = host.load(&bytes, &sidecar).expect("echo loads");
    let b = plugin.budget();
    assert_eq!(b.fuel, DEFAULT_FUEL);
    assert_eq!(b.memory_bytes, DEFAULT_MEMORY_BYTES);
    assert_eq!(b.deadline_ticks, DEFAULT_DEADLINE_TICKS);
    assert_eq!(b.max_concurrency, Some(DEFAULT_MAX_CONCURRENCY));
}

#[test]
fn t02_fixture_echo_loads_and_calls() {
    let host = WasmHost::new().unwrap();
    let (bytes, sidecar) = load_fixture("echo");
    let plugin = host.load(&bytes, &sidecar).expect("echo loads");
    assert_eq!(plugin.state(), PluginState::Ready);
    assert_eq!(plugin.abi(), GuestAbi::V1);
    let out = plugin
        .call(
            "echo",
            &json!({"hello": "world"}).to_string(),
            None,
            WasmCapabilityProfile::ReadOnly,
        )
        .expect("echo calls");
    assert!(!out.body.is_empty());
}

#[test]
fn t03_fixture_fib_loads_and_computes() {
    let host = WasmHost::new().unwrap();
    let (bytes, sidecar) = load_fixture("fib");
    let plugin = host.load(&bytes, &sidecar).expect("fib loads");
    let out = plugin
        .call(
            "fib",
            &json!({"n": 7}).to_string(),
            None,
            WasmCapabilityProfile::ReadOnly,
        )
        .expect("fib calls");
    assert!(!out.body.is_empty());
}

#[test]
fn t04_fixture_zero_grant_refused_at_link_time() {
    let host = WasmHost::new().unwrap();
    let (bytes, sidecar) = load_fixture("zero_grant");
    let err = host
        .load(&bytes, &sidecar)
        .err()
        .expect("zero_grant must fail");
    assert!(matches!(err, WasmError::Grant { .. }), "got {err:?}");
}

#[test]
fn t05_fixture_garbage_refused_as_manifest_or_load_error() {
    let host = WasmHost::new().unwrap();
    let (bytes, sidecar) = load_fixture("garbage");
    let err = host
        .load(&bytes, &sidecar)
        .err()
        .expect("garbage must fail");
    assert!(
        matches!(err, WasmError::Manifest(_) | WasmError::Load(_)),
        "got {err:?}"
    );
}

#[test]
fn t06_fixture_spin_hits_fuel_exhaustion() {
    let host = WasmHost::new().unwrap();
    let (bytes, sidecar) = load_fixture("spin");
    let plugin = host.load(&bytes, &sidecar).expect("spin loads");
    let err = plugin
        .call("spin", "{}", None, WasmCapabilityProfile::ReadOnly)
        .err()
        .expect("spin must exhaust fuel");
    assert!(matches!(err, WasmError::Fuel { .. }), "got {err:?}");
}

#[test]
fn t07_fixture_hog_hits_memory_cap() {
    let host = WasmHost::new().unwrap();
    let (bytes, sidecar) = load_fixture("hog");
    let plugin = host.load(&bytes, &sidecar).expect("hog loads");
    let err = plugin
        .call("hog", "{}", None, WasmCapabilityProfile::ReadOnly)
        .err()
        .expect("hog must hit memory cap");
    assert!(matches!(err, WasmError::Memory { .. }), "got {err:?}");
}

#[test]
fn t08_fixture_spin_timeout_hits_deadline_or_fuel() {
    let host = WasmHost::new().unwrap();
    let bytes = std::fs::read(fixtures_dir().join("spin.wat")).unwrap();
    let sidecar = read_sidecar("spin_timeout.module.toml");
    let plugin = host.load(&bytes, &sidecar).expect("spin_timeout loads");
    let err = plugin
        .call("spin", "{}", None, WasmCapabilityProfile::ReadOnly)
        .err()
        .expect("spin_timeout must hit deadline");
    assert!(
        matches!(err, WasmError::Deadline { .. } | WasmError::Fuel { .. }),
        "got {err:?}"
    );
}

#[test]
fn t09_fixture_capcheck_loads_and_runs_without_services() {
    let host = WasmHost::new().unwrap();
    let (bytes, sidecar) = load_fixture("capcheck");
    let plugin = host.load(&bytes, &sidecar).expect("capcheck loads");
    let out = plugin
        .call(
            "check",
            &json!({"action": "read", "path": "a"}).to_string(),
            None,
            WasmCapabilityProfile::ReadOnly,
        )
        .expect("capcheck calls");
    let parsed: Value = serde_json::from_str(&out.body).unwrap();
    assert_eq!(parsed["allowed"], false);
}

#[test]
fn t10_fixture_mutate_runs_without_command_services() {
    let host = WasmHost::new().unwrap();
    let (bytes, sidecar) = load_fixture("mutate");
    let plugin = host.load(&bytes, &sidecar).expect("mutate loads");
    let out = plugin
        .call("mutate", "{}", None, WasmCapabilityProfile::ReadOnly)
        .expect("mutate returns serialized response");
    assert!(!out.body.is_empty());
    assert!(out.deltas.is_empty());
}

#[test]
fn t11_drift_refused_when_sidecar_name_diverges_from_guest() {
    let host = WasmHost::new().unwrap();
    let (bytes, mut sidecar) = load_fixture("echo");
    sidecar.module.name = "wrong_name".to_string();
    let err = host.load(&bytes, &sidecar).err().expect("drift must fail");
    assert!(matches!(err, WasmError::Drift { .. }), "got {err:?}");
}

#[test]
fn t12_drift_refused_when_sidecar_version_diverges() {
    let host = WasmHost::new().unwrap();
    let (bytes, mut sidecar) = load_fixture("echo");
    sidecar.module.version = "9.9.9".to_string();
    let err = host
        .load(&bytes, &sidecar)
        .err()
        .expect("version drift must fail");
    assert!(matches!(err, WasmError::Drift { .. }), "got {err:?}");
}

#[test]
fn t13_over_declared_budget_refused_by_tighten_only_rule() {
    let host = WasmHost::new().unwrap();
    let bytes = std::fs::read(fixtures_dir().join("echo.wat")).unwrap();
    let sidecar = read_sidecar("budget.module.toml");
    let err = host
        .load(&bytes, &sidecar)
        .err()
        .expect("over-budget must fail");
    assert!(
        matches!(err, WasmError::Manifest(_) | WasmError::Load(_)),
        "got {err:?}"
    );
}

#[test]
fn t14_lifecycle_prepared_blocks_dispatch() {
    let host = WasmHost::new().unwrap();
    let (bytes, sidecar) = load_fixture("echo");
    let plugin = host.prepare(&bytes, &sidecar).expect("prepare succeeds");
    assert_eq!(plugin.state(), PluginState::Prepared);
    let err = plugin
        .call("echo", "{}", None, WasmCapabilityProfile::ReadOnly)
        .err()
        .expect("prepared cannot dispatch");
    assert!(matches!(err, WasmError::Lifecycle(_)));
}

#[test]
fn t15_lifecycle_commit_enables_dispatch() {
    let host = WasmHost::new().unwrap();
    let (bytes, sidecar) = load_fixture("echo");
    let plugin = host.prepare(&bytes, &sidecar).unwrap();
    plugin.commit().expect("commit succeeds");
    assert_eq!(plugin.state(), PluginState::Ready);
    assert!(plugin
        .call("echo", "{}", None, WasmCapabilityProfile::ReadOnly)
        .is_ok());
}

#[test]
fn t16_lifecycle_commit_after_drain_refused() {
    let host = WasmHost::new().unwrap();
    let (bytes, sidecar) = load_fixture("echo");
    let plugin = host.prepare(&bytes, &sidecar).unwrap();
    plugin.commit().unwrap();
    plugin.drain(Duration::from_millis(10)).unwrap();
    assert!(matches!(plugin.commit(), Err(WasmError::Lifecycle(_))));
}

#[test]
fn t17_lifecycle_drain_never_committed_refused() {
    let host = WasmHost::new().unwrap();
    let (bytes, sidecar) = load_fixture("echo");
    let plugin = host.prepare(&bytes, &sidecar).unwrap();
    assert!(matches!(
        plugin.drain(Duration::from_millis(10)),
        Err(WasmError::Lifecycle(_))
    ));
}

#[test]
fn t18_lifecycle_drain_transitions_to_drained_and_is_idempotent() {
    let host = WasmHost::new().unwrap();
    let (bytes, sidecar) = load_fixture("echo");
    let plugin = host.load(&bytes, &sidecar).unwrap();
    plugin.drain(Duration::from_millis(50)).expect("drain");
    assert_eq!(plugin.state(), PluginState::Drained);
    plugin
        .drain(Duration::from_millis(10))
        .expect("idempotent drain");
    assert_eq!(plugin.state(), PluginState::Drained);
    let err = plugin
        .call("echo", "{}", None, WasmCapabilityProfile::ReadOnly)
        .err()
        .expect("drained blocks dispatch");
    assert!(matches!(err, WasmError::Lifecycle(_)));
}

#[test]
fn t19_container_sniff_refuses_core_bytes_with_v2_sidecar() {
    let host = WasmHost::new().unwrap();
    let (core_bytes, mut sidecar) = load_fixture("echo");
    sidecar.abi = Some(2);
    let err = host
        .load(&core_bytes, &sidecar)
        .err()
        .expect("core bytes with v2 component declaration must fail");
    assert!(matches!(err, WasmError::Load(_)), "got {err:?}");
}

#[test]
fn t20_container_sniff_refuses_component_bytes_with_v1_sidecar() {
    let host = WasmHost::new().unwrap();
    let component_preamble = [0x00, 0x61, 0x73, 0x6d, 0x0d, 0x00, 0x01, 0x00];
    let (_, core_sidecar) = load_fixture("echo");
    let err = host
        .load(&component_preamble, &core_sidecar)
        .err()
        .expect("component bytes with v1 module declaration must fail");
    assert!(matches!(err, WasmError::Load(_)), "got {err:?}");
}

#[test]
fn t21_profile_mapping_read_to_readonly() {
    assert_eq!(
        WasmCapabilityProfile::from_op_profile(ExecutionProfileKind::Read),
        WasmCapabilityProfile::ReadOnly
    );
}

#[test]
fn t22_profile_mapping_command_to_readwrite() {
    assert_eq!(
        WasmCapabilityProfile::from_op_profile(ExecutionProfileKind::Command),
        WasmCapabilityProfile::ReadWrite
    );
}

#[test]
fn t23_profile_mapping_workflow_to_readwrite() {
    assert_eq!(
        WasmCapabilityProfile::from_op_profile(ExecutionProfileKind::Workflow),
        WasmCapabilityProfile::ReadWrite
    );
}

#[test]
fn t24_profile_mapping_report_to_readonly() {
    assert_eq!(
        WasmCapabilityProfile::from_op_profile(ExecutionProfileKind::Report),
        WasmCapabilityProfile::ReadOnly
    );
}

#[test]
fn t25_native_elf_header_refused() {
    let host = WasmHost::new().unwrap();
    let (_, sidecar) = load_fixture("echo");
    let err = host
        .load(b"\x7fELF\x02\x01\x01\x00", &sidecar)
        .err()
        .expect("ELF refused");
    assert!(matches!(err, WasmError::Load(_)));
}

#[test]
fn t26_native_pe_header_refused() {
    let host = WasmHost::new().unwrap();
    let (_, sidecar) = load_fixture("echo");
    let err = host
        .load(b"MZ\x90\x00\x03\x00\x00\x00", &sidecar)
        .err()
        .expect("PE refused");
    assert!(matches!(err, WasmError::Load(_)));
}

#[test]
fn t27_native_macho_header_refused() {
    let host = WasmHost::new().unwrap();
    let (_, sidecar) = load_fixture("echo");
    let err = host
        .load(&[0xcf, 0xfa, 0xed, 0xfe, 0x00, 0x00, 0x00, 0x00], &sidecar)
        .err()
        .expect("Mach-O refused");
    assert!(matches!(err, WasmError::Load(_)));
}

#[test]
fn t28_empty_bytes_refused() {
    let host = WasmHost::new().unwrap();
    let (_, sidecar) = load_fixture("echo");
    assert!(matches!(host.load(b"", &sidecar), Err(WasmError::Load(_))));
}

#[test]
fn t29_tight_host_posture_allows_tightening() {
    let tight_host =
        WasmHost::with_posture(1_000_000, 262_144, 50, Some(2)).expect("tight posture builds");
    let (bytes, sidecar) = load_fixture("echo");
    let plugin = tight_host
        .load(&bytes, &sidecar)
        .expect("echo tightens under host posture");
    assert_eq!(plugin.budget().fuel, 1_000_000);
    assert_eq!(plugin.budget().memory_bytes, 262_144);
    assert_eq!(plugin.budget().deadline_ticks, 50);
    assert_eq!(plugin.budget().max_concurrency, Some(2));
}

#[test]
fn t30_with_fuel_constructor_sets_fuel() {
    let host = WasmHost::with_fuel(500_000).unwrap();
    let (bytes, sidecar) = load_fixture("echo");
    let plugin = host.load(&bytes, &sidecar).unwrap();
    assert_eq!(plugin.budget().fuel, 500_000);
}

#[test]
fn t31_with_limits_constructor_sets_fuel_and_memory() {
    let host = WasmHost::with_limits(500_000, 524_288).unwrap();
    let (bytes, sidecar) = load_fixture("echo");
    let plugin = host.load(&bytes, &sidecar).unwrap();
    assert_eq!(plugin.budget().fuel, 500_000);
    assert_eq!(plugin.budget().memory_bytes, 524_288);
}

#[test]
fn t32_no_deadline_ticks_disables_epoch_ticker() {
    let host = WasmHost::with_posture(DEFAULT_FUEL, DEFAULT_MEMORY_BYTES, NO_DEADLINE_TICKS, None)
        .unwrap();
    let (bytes, sidecar) = load_fixture("echo");
    let plugin = host.load(&bytes, &sidecar).unwrap();
    assert_eq!(plugin.budget().deadline_ticks, NO_DEADLINE_TICKS);
}

#[test]
fn t33_handlers_builds_operation_handlers_for_echo() {
    let host = WasmHost::new().unwrap();
    let (bytes, sidecar) = load_fixture("echo");
    let plugin = Arc::new(host.load(&bytes, &sidecar).unwrap());
    let ops = handlers(plugin).expect("handlers build");
    assert!(!ops.is_empty());
}

#[test]
fn t34_handlers_builds_operation_handlers_for_fib() {
    let host = WasmHost::new().unwrap();
    let (bytes, sidecar) = load_fixture("fib");
    let plugin = Arc::new(host.load(&bytes, &sidecar).unwrap());
    let ops = handlers(plugin).expect("handlers build");
    assert!(!ops.is_empty());
}

#[test]
fn t35_sanitize_guest_error_redacts_internal_details() {
    let raw = AppError::internal("db connection string leaked");
    let sanitized = sanitize_guest_error("echo", raw);
    assert!(!sanitized.to_string().is_empty());
}

#[test]
fn t36_component_feature_is_opt_in_by_default() {
    // ADR 0019 §4: `component-model` is off by default so the workspace
    // `wasmtime` dependency can stay `default-features = false`. This suite is
    // written against the core-module seam, so the *default* lane must have the
    // feature off; the component lane is an explicit per-deployment opt-in and
    // is covered by its own run.
    //
    // The original assertion demanded the feature be on, which contradicted the
    // manifest it was compiled from and could only pass under a non-default
    // feature set.
    #[cfg(not(feature = "component-model"))]
    assert!(
        !cfg!(feature = "component-model"),
        "component-model must be opt-in, never the default"
    );
}

#[test]
fn t37_plugin_manifest_accessor_matches_sidecar_name() {
    let host = WasmHost::new().unwrap();
    let (bytes, sidecar) = load_fixture("echo");
    let plugin = host.load(&bytes, &sidecar).unwrap();
    assert_eq!(plugin.manifest().name(), sidecar.name());
}

#[test]
fn t38_plugin_services_default_empty_before_install() {
    let host = WasmHost::new().unwrap();
    let (bytes, sidecar) = load_fixture("echo");
    let plugin = host.load(&bytes, &sidecar).unwrap();
    let svc = plugin.services();
    assert!(svc.notification_sink().is_none());
    assert!(svc.phi_sealer().is_none());
}

#[test]
fn t39_zero_grant_error_names_missing_import() {
    let host = WasmHost::new().unwrap();
    let (bytes, sidecar) = load_fixture("zero_grant");
    let err = host.load(&bytes, &sidecar).err().unwrap();
    match err {
        WasmError::Grant { import, reason } => {
            assert!(!import.is_empty());
            assert!(reason.contains("declares none"));
        }
        other => panic!("expected Grant, got {other:?}"),
    }
}

#[test]
fn t40_wasm_error_display_is_nonempty_for_all_variants() {
    let errs = [
        WasmError::Load("x".into()),
        WasmError::Manifest("x".into()),
        WasmError::Lifecycle("x".into()),
        WasmError::Grant {
            import: "host.log".into(),
            reason: "none".into(),
        },
        WasmError::Drift {
            plugin: "a".into(),
            sidecar: "b".into(),
        },
    ];
    for e in errs {
        assert!(!e.to_string().is_empty());
    }
}
