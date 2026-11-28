//! Job scheduling coordination and dispatch.

use super::job_executor::JobDescriptor;
use kernel::error::AppError;
use std::collections::VecDeque;
use std::sync::Mutex;

/// In-memory queue coordinator for background job scheduling.
#[derive(Default)]
pub struct JobScheduler {
    queue: Mutex<VecDeque<JobDescriptor>>,
}

impl JobScheduler {
    pub fn new() -> Self {
        Self {
            queue: Mutex::new(VecDeque::new()),
        }
    }

    /// Enqueues a job for asynchronous execution.
    pub fn enqueue(&self, job: JobDescriptor) -> Result<(), AppError> {
        let mut guard = self.queue.lock().unwrap();
        guard.push_back(job);
        Ok(())
    }

    /// Dequeues the next pending job.
    pub fn dequeue(&self) -> Option<JobDescriptor> {
        let mut guard = self.queue.lock().unwrap();
        guard.pop_front()
    }

    /// Pending job count.
    pub fn pending_count(&self) -> usize {
        let guard = self.queue.lock().unwrap();
        guard.len()
    }
}
