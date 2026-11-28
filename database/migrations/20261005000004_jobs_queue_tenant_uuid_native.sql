-- MNC-017 (set-symmetry twin): the MySQL set carries
-- migrations-mysql/20261005000004_jobs_queue_tenant_binary.sql -- the P0 F5
-- fix that rebuilt jobs_queue.tenant_id as BINARY(16) because sqlx's MySQL
-- UUID codec is binary. The PostgreSQL set had no twin, so the two single
-- sets were asymmetric by one version prefix each way and parity could not
-- be a machine check.
--
-- There is no conversion to run here: 20261005000001_jobs_queue_tenant.sql
-- declared this column `uuid` from the start, which IS this driver's native
-- codec form -- exactly the property the MySQL file had to restore. So this
-- migration is a verifier, not a change: it fails the run if the column ever
-- stops being uuid (or disappears), and otherwise records the invariant in
-- the migration history where the checksum locks it.
--
-- Division, not a DO-block ASSERT: migration runners split files on ';', so
-- plpgsql blocks are not portable here. `1 / 0` raises division_by_zero
-- inside a plain SELECT, which fails the migration and rolls it back like
-- any other failed statement -- fail closed, no fake success.
SELECT CASE
    WHEN (SELECT udt_name FROM information_schema.columns
          WHERE table_name = 'jobs_queue' AND column_name = 'tenant_id')
         = 'uuid'
    THEN 1
    ELSE 1 / 0
END;
