-- Declared irreversible: this table is the cluster-wide anti-replay ledger
-- for signed execution contexts. Dropping it can make still-valid signed
-- nonces replayable. Retain the schema and data; retire it only through an
-- approved security operation after issuer keys are revoked and all token
-- validity windows have elapsed.
SELECT 1;
