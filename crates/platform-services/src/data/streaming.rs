//! Streaming CDC Ingestion, Watermarking, and Incremental Materialization (P17.13).

use kernel::data::{DataError, DataValue, DatasetId};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

/// Change Data Capture (CDC) event operation kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CdcOperation {
    Insert,
    Update,
    Delete,
}

/// A single CDC event emitted by a data source.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CdcEvent {
    pub sequence_id: u64,
    pub dataset_id: DatasetId,
    pub op: CdcOperation,
    pub primary_key: String,
    pub payload: BTreeMap<String, DataValue>,
    pub timestamp_epoch_s: u64,
}

/// Incremental materializer ensuring deduplication and watermarked projections.
pub struct IncrementalMaterializer {
    high_watermark: u64,
    materialized_view: HashMap<String, BTreeMap<String, DataValue>>,
}

impl IncrementalMaterializer {
    pub fn new() -> Self {
        Self {
            high_watermark: 0,
            materialized_view: HashMap::new(),
        }
    }

    /// Process a stream of CDC events idempotently.
    /// Deduplicates out-of-order or duplicate events using sequence numbers.
    pub fn process_event(&mut self, event: CdcEvent) -> Result<(), DataError> {
        if event.sequence_id <= self.high_watermark {
            // Already processed or obsolete event -> idempotent skip
            return Ok(());
        }

        match event.op {
            CdcOperation::Insert | CdcOperation::Update => {
                self.materialized_view
                    .insert(event.primary_key, event.payload);
            }
            CdcOperation::Delete => {
                self.materialized_view.remove(&event.primary_key);
            }
        }

        self.high_watermark = event.sequence_id;
        Ok(())
    }

    pub fn high_watermark(&self) -> u64 {
        self.high_watermark
    }

    pub fn get_record(&self, key: &str) -> Option<&BTreeMap<String, DataValue>> {
        self.materialized_view.get(key)
    }

    pub fn row_count(&self) -> usize {
        self.materialized_view.len()
    }
}

impl Default for IncrementalMaterializer {
    fn default() -> Self {
        Self::new()
    }
}
