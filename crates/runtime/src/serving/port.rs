//! Serving activation port (ADR-0052: the engine declares the port).
//!
//! The control plane receives an opaque, single-claim publisher handle from the
//! serving plane. Once claimed, direct public publication methods are rejected;
//! callers cannot keep a raw `Arc<ServingPlane>` and silently bypass activation
//! fencing or readiness admission. Only the serving crate can construct this
//! handle, so external implementations cannot weaken these guarantees.

use super::AdmissionLeaseDeadline;
use super::{ServingHandler, ServingPlane};
use crate::generation::Generation;
use kernel::error::AppError;
use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::Arc;

mod private {
    pub trait Sealed {}
}

/// Publishes a resolved generation into the serving plane.
///
/// This is a sealed port: only the opaque claimed handle created by
/// `ServingPlane::claim_activation_authority` can implement it.
#[allow(private_bounds)]
pub trait ServingActivation: Send + Sync + private::Sealed {
    fn publish(&self, candidate: Generation) -> Result<u64, AppError>;
    fn publish_with_handlers(
        &self,
        candidate: Generation,
        handlers: HashMap<String, ServingHandler>,
    ) -> Result<u64, AppError>;
    fn current_generation(&self) -> u64;
    fn current_generation_id(&self) -> kernel::identity::GenerationId;
    /// The actual request timeout enforced by the serving plane. KF18 uses this
    /// exact value in its lease-expiry drain reserve.
    fn request_timeout(&self) -> std::time::Duration;
    fn set_admission_blocked(&self, blocked: bool);
    /// Attach the conservative deadline for the node's current DB admission lease.
    fn set_admission_lease_deadline(&self, deadline: AdmissionLeaseDeadline);
}

struct ClaimedServingActivation {
    plane: Arc<ServingPlane>,
}

impl private::Sealed for ClaimedServingActivation {}

impl ServingActivation for ClaimedServingActivation {
    fn publish(&self, candidate: Generation) -> Result<u64, AppError> {
        self.plane.publish_via_controller(candidate)
    }

    fn publish_with_handlers(
        &self,
        candidate: Generation,
        handlers: HashMap<String, ServingHandler>,
    ) -> Result<u64, AppError> {
        self.plane
            .publish_with_handlers_via_controller(candidate, handlers)
    }

    fn current_generation(&self) -> u64 {
        self.plane.current_generation()
    }

    fn current_generation_id(&self) -> kernel::identity::GenerationId {
        self.plane.current_generation_id()
    }

    fn request_timeout(&self) -> std::time::Duration {
        self.plane.request_timeout()
    }

    fn set_admission_blocked(&self, blocked: bool) {
        self.plane.set_admission_blocked(blocked)
    }

    fn set_admission_lease_deadline(&self, deadline: AdmissionLeaseDeadline) {
        self.plane.set_admission_lease_deadline(deadline)
    }
}

impl ServingPlane {
    /// Permanently claims generation publication for one control-plane bridge.
    /// Claiming is serialized with requests and direct publication, and closes
    /// bootstrap handler registration. The returned handle is the only object
    /// the control plane should receive; keep the plane itself for serving only.
    pub fn claim_activation_authority(
        self: &Arc<Self>,
    ) -> Result<Box<dyn ServingActivation>, AppError> {
        let _gate = self.publication_lock.lock().unwrap();
        if self.publisher_claimed.swap(true, Ordering::AcqRel) {
            return Err(AppError::conflict("ERR_SERVING_PUBLISHER_ALREADY_CLAIMED"));
        }
        self.registration_closed.store(true, Ordering::Release);
        // A claim is not readiness. Fail closed until the bridge has reconciled
        // control identity and explicitly acknowledges generation health.
        self.admission_blocked.store(true, Ordering::Release);
        Ok(Box::new(ClaimedServingActivation {
            plane: Arc::clone(self),
        }))
    }
}
