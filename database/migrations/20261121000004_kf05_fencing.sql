-- KF05: durable monotonic fencing authority and protected-resource high-water marks.
-- Runtime role gets DML only; migration role owns these tables.
CREATE TABLE IF NOT EXISTS keel_coordination_fence_counters (
    namespace TEXT PRIMARY KEY,
    last_epoch BIGINT NOT NULL CHECK (last_epoch > 0)
);

CREATE TABLE IF NOT EXISTS keel_resource_fences (
    scope TEXT NOT NULL,
    resource_key TEXT NOT NULL,
    last_epoch BIGINT NOT NULL CHECK (last_epoch > 0),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (scope, resource_key)
);

REVOKE ALL ON keel_coordination_fence_counters FROM PUBLIC;
REVOKE ALL ON keel_resource_fences FROM PUBLIC;

-- Tenant rows are selected by the transaction-scoped tenant context. Platform
-- coordination (the `p:` namespace) is reserved to the dedicated platform role.
-- Tenant namespaces use the canonical `t:<byte-length>:<tenant-id>:` prefix.
ALTER TABLE keel_coordination_fence_counters ENABLE ROW LEVEL SECURITY;
ALTER TABLE keel_resource_fences ENABLE ROW LEVEL SECURITY;

CREATE POLICY tenant_or_platform_fence_counters ON keel_coordination_fence_counters
    USING (
        current_user = 'kelson_platform'
        OR namespace LIKE (
            't:' || length(kelson_current_tenant()::text)::text || ':'
            || kelson_current_tenant()::text || ':%'
        )
    )
    WITH CHECK (
        current_user = 'kelson_platform'
        OR namespace LIKE (
            't:' || length(kelson_current_tenant()::text)::text || ':'
            || kelson_current_tenant()::text || ':%'
        )
    );

CREATE POLICY tenant_or_platform_resource_fences ON keel_resource_fences
    USING (
        current_user = 'kelson_platform'
        OR scope = (
            't:' || length(kelson_current_tenant()::text)::text || ':'
            || kelson_current_tenant()::text
        )
        OR scope LIKE (
            't:' || length(kelson_current_tenant()::text)::text || ':'
            || kelson_current_tenant()::text || ':%'
        )
    )
    WITH CHECK (
        current_user = 'kelson_platform'
        OR scope = (
            't:' || length(kelson_current_tenant()::text)::text || ':'
            || kelson_current_tenant()::text
        )
        OR scope LIKE (
            't:' || length(kelson_current_tenant()::text)::text || ':'
            || kelson_current_tenant()::text || ':%'
        )
    );
