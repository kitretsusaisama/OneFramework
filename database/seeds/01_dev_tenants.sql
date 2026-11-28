-- Deterministic idempotent dev/test seed fixtures (`P6.1.3`).
-- Safe to re-run (`ON CONFLICT DO NOTHING`).

INSERT INTO tenants (id, slug, name, status, plan)
VALUES
    ('00000000-0000-7000-8000-000000000001', 'alpha-clinic', 'Alpha Clinic', 'active', 'standard'),
    ('00000000-0000-7000-8000-000000000002', 'beta-clinic', 'Beta Clinic', 'active', 'enterprise')
ON CONFLICT (id) DO NOTHING;

INSERT INTO principals (id, status, email)
VALUES
    ('00000000-0000-7000-8000-000000000101', 'active', 'admin@alpha.example'),
    ('00000000-0000-7000-8000-000000000102', 'active', 'admin@beta.example')
ON CONFLICT (id) DO NOTHING;

INSERT INTO memberships (id, principal_id, tenant_id, status)
VALUES
    ('00000000-0000-7000-8000-000000000201', '00000000-0000-7000-8000-000000000101', '00000000-0000-7000-8000-000000000001', 'active'),
    ('00000000-0000-7000-8000-000000000202', '00000000-0000-7000-8000-000000000102', '00000000-0000-7000-8000-000000000002', 'active')
ON CONFLICT (id) DO NOTHING;

