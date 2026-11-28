from scripts.kf10_tenant_guard import run_checks


def test_kf10_static_source_contract_guard():
    result = run_checks()
    failures = [check for check in result["checks"] if check["result"] != "PASS"]
    assert not failures, failures


def test_kf10_is_not_misreported_as_accepted():
    result = run_checks()
    assert result["acceptance_blockers"]
    assert "not Rust compilation" in result["interpretation"]


def test_mysql_tenant_model_and_read_model_capabilities_are_context_bound():
    result = run_checks()
    names = {check["name"]: check["result"] for check in result["checks"]}
    assert names["mysql_tenant_pool_capability_is_context_minted"] == "PASS"
    assert names["mysql_tenant_pool_revalidates_each_connection"] == "PASS"
    assert names["mysql_tenant_model_store_enforces_scope_on_every_port"] == "PASS"
    assert names["mysql_tenant_read_model_store_blocks_global_refresh"] == "PASS"


def test_mysql_tenant_job_store_is_context_bound_and_has_no_tenant_argument():
    result = run_checks()
    names = {check["name"]: check["result"] for check in result["checks"]}
    assert names["mysql_tenant_job_store_is_minted_from_verified_execution"] == "PASS"
    assert names["mysql_tenant_job_store_pins_all_claim_and_mutation_operations"] == "PASS"
