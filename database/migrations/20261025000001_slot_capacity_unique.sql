-- MNC-011 (S-011b): the slot, not the (patient, slot) pair, is the scarce
-- clinical resource. The base guard keyed the partial unique index on
-- (tenant, patient, slot), so two DIFFERENT patients booking one clinician's
-- one instant neither tripped the probe nor violated the index - a clinical
-- double-booking the schema never saw.
--
-- The key becomes (tenant, slot) over live BOOKED rows, which is exactly the
-- invariant the module declares at the edge
-- (`examples/app-appointments/module.toml`: `unique:Appointment,slot,status=booked`)
-- and the handler probes (`AppointmentStore::has_conflict`). Probe and insert
-- are still two statements, so this index is the ARBITER of the race: the
-- losing writer gets 23505, which the model store answers as CONFLICT.
--
-- Cancelled and soft-deleted rows stay outside the key, so cancelling frees
-- the slot exactly as before.
--
-- Operator note: a database that ALREADY double-booked one slot (the defect
-- this closes) fails the CREATE with 23505 by design. Resolve the offending
-- rows - keep the earlier booking, cancel the rest - and re-run.
DROP INDEX IF EXISTS ux_appointments_booked_slot;
CREATE UNIQUE INDEX IF NOT EXISTS ux_appointments_booked_slot
    ON appointments (tenant_id, slot)
    WHERE deleted_at IS NULL AND status = 'booked';
