//! Domain-perimeter repository pilot: `AppointmentRepository` (`P5.3.4`).
//!
//! Demonstrates a concrete, domain-named repository port instead of raw
//! `ModelStore::query_raw` leaking SQL builders to application modules.

use std::collections::BTreeMap;
use std::sync::Mutex;

use eghil_foundation::{AppError, TenantId};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppointmentStatus {
    Scheduled,
    Cancelled,
    Completed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Appointment {
    pub id: Uuid,
    pub tenant_id: TenantId,
    pub subject: String,
    pub starts_at_unix: i64,
    pub ends_at_unix: i64,
    pub status: AppointmentStatus,
}

/// Domain-specific repository port for appointments.
pub trait AppointmentRepository: Send + Sync {
    fn create(&self, appt: Appointment) -> Result<Appointment, AppError>;
    fn find(&self, tenant: TenantId, id: Uuid) -> Result<Option<Appointment>, AppError>;
    fn list_upcoming(
        &self,
        tenant: TenantId,
        from_unix: i64,
        limit: usize,
    ) -> Result<Vec<Appointment>, AppError>;
    fn cancel(&self, tenant: TenantId, id: Uuid) -> Result<Appointment, AppError>;
}

/// In-memory reference implementation for unit tests and contract verification.
#[derive(Default)]
pub struct InMemoryAppointmentRepository {
    rows: Mutex<BTreeMap<(TenantId, Uuid), Appointment>>,
}

impl InMemoryAppointmentRepository {
    pub fn new() -> Self {
        Self::default()
    }
}

impl AppointmentRepository for InMemoryAppointmentRepository {
    fn create(&self, appt: Appointment) -> Result<Appointment, AppError> {
        if appt.ends_at_unix <= appt.starts_at_unix {
            return Err(AppError::validation("appointment end must be after start"));
        }
        let mut guard = self.rows.lock().unwrap();
        let key = (appt.tenant_id, appt.id);
        if guard.contains_key(&key) {
            return Err(AppError::conflict("appointment already exists"));
        }
        guard.insert(key, appt.clone());
        Ok(appt)
    }

    fn find(&self, tenant: TenantId, id: Uuid) -> Result<Option<Appointment>, AppError> {
        Ok(self.rows.lock().unwrap().get(&(tenant, id)).cloned())
    }

    fn list_upcoming(
        &self,
        tenant: TenantId,
        from_unix: i64,
        limit: usize,
    ) -> Result<Vec<Appointment>, AppError> {
        let guard = self.rows.lock().unwrap();
        let mut out: Vec<Appointment> = guard
            .iter()
            .filter(|((t, _), a)| {
                *t == tenant
                    && a.starts_at_unix >= from_unix
                    && a.status == AppointmentStatus::Scheduled
            })
            .map(|(_, a)| a.clone())
            .collect();
        out.sort_by_key(|a| (a.starts_at_unix, a.id));
        out.truncate(limit);
        Ok(out)
    }

    fn cancel(&self, tenant: TenantId, id: Uuid) -> Result<Appointment, AppError> {
        let mut guard = self.rows.lock().unwrap();
        let row = guard
            .get_mut(&(tenant, id))
            .ok_or_else(|| AppError::not_found("appointment not found"))?;
        row.status = AppointmentStatus::Cancelled;
        Ok(row.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tenant_isolation_and_upcoming_ordering() {
        let repo = InMemoryAppointmentRepository::new();
        let t1 = TenantId::new();
        let t2 = TenantId::new();

        let a1 = repo
            .create(Appointment {
                id: Uuid::new_v4(),
                tenant_id: t1,
                subject: "Checkup".to_string(),
                starts_at_unix: 2000,
                ends_at_unix: 2600,
                status: AppointmentStatus::Scheduled,
            })
            .unwrap();
        let a2 = repo
            .create(Appointment {
                id: Uuid::new_v4(),
                tenant_id: t1,
                subject: "Intake".to_string(),
                starts_at_unix: 1000,
                ends_at_unix: 1500,
                status: AppointmentStatus::Scheduled,
            })
            .unwrap();
        let _other = repo
            .create(Appointment {
                id: Uuid::new_v4(),
                tenant_id: t2,
                subject: "Other tenant".to_string(),
                starts_at_unix: 1200,
                ends_at_unix: 1800,
                status: AppointmentStatus::Scheduled,
            })
            .unwrap();

        assert!(repo.find(t2, a1.id).unwrap().is_none());
        let list = repo.list_upcoming(t1, 900, 10).unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].id, a2.id);
        assert_eq!(list[1].id, a1.id);

        repo.cancel(t1, a2.id).unwrap();
        let after_cancel = repo.list_upcoming(t1, 900, 10).unwrap();
        assert_eq!(after_cancel.len(), 1);
        assert_eq!(after_cancel[0].id, a1.id);
    }
}
