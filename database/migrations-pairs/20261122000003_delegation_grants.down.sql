DROP TRIGGER IF EXISTS trg_delegation_grants_no_delete ON delegation_grants;
DROP TRIGGER IF EXISTS trg_delegation_grants_immutable_update ON delegation_grants;
DROP FUNCTION IF EXISTS kf09_reject_delegation_grant_delete();
DROP FUNCTION IF EXISTS kf09_guard_delegation_grant_mutation();
DROP TABLE IF EXISTS delegation_grants;
