-- KF05: durable monotonic fencing authority and protected-resource high-water marks.
-- Requires InnoDB. Deployments must use failover that cannot promote an
-- asynchronously lagging replica behind an acknowledged fence allocation.
CREATE TABLE IF NOT EXISTS eghil_coordination_fence_counters (
    namespace VARBINARY(512) NOT NULL PRIMARY KEY,
    last_epoch BIGINT UNSIGNED NOT NULL,
    CONSTRAINT ck_kf05_fence_epoch_positive CHECK (last_epoch > 0)
) ENGINE=InnoDB;

CREATE TABLE IF NOT EXISTS eghil_resource_fences (
    scope VARBINARY(256) NOT NULL,
    resource_key VARBINARY(512) NOT NULL,
    last_epoch BIGINT UNSIGNED NOT NULL,
    updated_at DATETIME(6) NOT NULL,
    PRIMARY KEY (scope, resource_key),
    CONSTRAINT ck_kf05_resource_fence_positive CHECK (last_epoch > 0)
) ENGINE=InnoDB;
