pub mod activation_protocol;
pub mod cutover_coordinator;
pub mod delta_transport;
pub mod durable_recovery;
pub mod generation_barrier;

pub use activation_protocol::{
    ActivationPhase, ActivationProtocol, ActivationRequest, ActivationResponse,
};
pub use cutover_coordinator::{CutoverCoordinator, CutoverError, CutoverState};
pub use delta_transport::{
    CommitOrder, DeltaTransportCoordinator, DeltaUpdateEnvelope, DurableIntentJournal,
    NodeActivatedReport, NodePreparedAck,
};
pub use durable_recovery::{ActivationRecord, DurableActivationJournal, JournalStatus};
pub use generation_barrier::GenerationBarrier;
// The canonical Ed25519 signer and trust root the delta transport signs/verifies
// with (B6), re-exported so consumers need not name eghil-integrity directly.
pub use eghil_integrity::signature::{SignatureEnvelope, SigningKey, TrustRoot};
