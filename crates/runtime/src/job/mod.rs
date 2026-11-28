//! Background job descriptors, execution under generation leases, and scheduling.

pub mod job_executor;
pub mod job_scheduler;

pub use job_executor::{JobDescriptor, JobExecutor};
pub use job_scheduler::JobScheduler;
