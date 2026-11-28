from scripts.kf10_increment_10_guard import run_checks


def test_kf10_increment_10_trusted_ingress_contracts():
    result = run_checks()
    failures = [check for check in result["checks"] if check["result"] != "PASS"]
    assert not failures, failures


def test_kf10_increment_10_keeps_worker_and_production_acceptance_gated():
    result = run_checks()
    assert result["acceptance_blockers"]
    assert any("Worker ingress is still disabled" in item for item in result["acceptance_blockers"])
    assert "not Rust compilation" in result["interpretation"]


def test_kf10_increment_10_final_dispatch_boundary_rechecks_membership():
    result = run_checks()
    checks = {item["name"]: item["result"] for item in result["checks"]}
    assert checks["every_dispatch_rechecks_identity_then_signs_verifies_and_executes_verified"] == "PASS"
    assert checks["identity_boundary_enforces_active_principal_and_plane_tenant_rules"] == "PASS"
