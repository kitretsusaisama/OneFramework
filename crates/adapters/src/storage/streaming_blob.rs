//! Streaming chunked storage adapter (S3-compatible semantics without memory spooling).

use kernel::error::AppError;
use std::collections::HashMap;
use std::sync::RwLock;

/// Chunked streaming writer for large objects.
pub trait StreamingBlobStore: Send + Sync {
    /// Initiate a multipart upload session.
    fn initiate_upload(
        &self,
        key: &str,
    ) -> impl std::future::Future<Output = Result<String, AppError>> + Send;

    /// Upload a single sequential chunk/part.
    fn upload_part(
        &self,
        upload_id: &str,
        part_number: u32,
        chunk: &[u8],
    ) -> impl std::future::Future<Output = Result<(), AppError>> + Send;

    /// Complete multipart upload and commit the object.
    fn complete_upload(
        &self,
        upload_id: &str,
    ) -> impl std::future::Future<Output = Result<usize, AppError>> + Send;

    /// Abort and clean up staged parts.
    fn abort_upload(
        &self,
        upload_id: &str,
    ) -> impl std::future::Future<Output = Result<(), AppError>> + Send;

    /// Read object byte range.
    fn read_range(
        &self,
        key: &str,
        start: usize,
        length: usize,
    ) -> impl std::future::Future<Output = Result<Vec<u8>, AppError>> + Send;
}

struct ActiveUpload {
    key: String,
    parts: Vec<(u32, Vec<u8>)>,
}

/// In-memory streaming blob store for testing & single-node deployments.
#[derive(Default)]
pub struct InMemoryStreamingBlobStore {
    committed: RwLock<HashMap<String, Vec<u8>>>,
    in_flight: RwLock<HashMap<String, ActiveUpload>>,
}

impl InMemoryStreamingBlobStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn object_count(&self) -> usize {
        self.committed.read().unwrap().len()
    }
}

impl StreamingBlobStore for InMemoryStreamingBlobStore {
    async fn initiate_upload(&self, key: &str) -> Result<String, AppError> {
        let upload_id = uuid::Uuid::now_v7().to_string();
        let mut inflight = self
            .in_flight
            .write()
            .map_err(|e| AppError::internal(e.to_string()))?;
        inflight.insert(
            upload_id.clone(),
            ActiveUpload {
                key: key.to_string(),
                parts: Vec::new(),
            },
        );
        Ok(upload_id)
    }

    async fn upload_part(
        &self,
        upload_id: &str,
        part_number: u32,
        chunk: &[u8],
    ) -> Result<(), AppError> {
        let mut inflight = self
            .in_flight
            .write()
            .map_err(|e| AppError::internal(e.to_string()))?;
        let upload = inflight
            .get_mut(upload_id)
            .ok_or_else(|| AppError::not_found(format!("Upload {upload_id} not found")))?;
        upload.parts.push((part_number, chunk.to_vec()));
        Ok(())
    }

    async fn complete_upload(&self, upload_id: &str) -> Result<usize, AppError> {
        let mut inflight = self
            .in_flight
            .write()
            .map_err(|e| AppError::internal(e.to_string()))?;
        let mut upload = inflight
            .remove(upload_id)
            .ok_or_else(|| AppError::not_found(format!("Upload {upload_id} not found")))?;

        // Sort by part number to ensure correct chunk reassembly
        upload.parts.sort_by_key(|&(part_num, _)| part_num);

        let total_size: usize = upload.parts.iter().map(|(_, p)| p.len()).sum();
        let mut final_data = Vec::with_capacity(total_size);
        for (_, part) in upload.parts {
            final_data.extend_from_slice(&part);
        }

        let mut committed = self
            .committed
            .write()
            .map_err(|e| AppError::internal(e.to_string()))?;
        committed.insert(upload.key, final_data);

        Ok(total_size)
    }

    async fn abort_upload(&self, upload_id: &str) -> Result<(), AppError> {
        let mut inflight = self
            .in_flight
            .write()
            .map_err(|e| AppError::internal(e.to_string()))?;
        inflight.remove(upload_id);
        Ok(())
    }

    async fn read_range(
        &self,
        key: &str,
        start: usize,
        length: usize,
    ) -> Result<Vec<u8>, AppError> {
        let committed = self
            .committed
            .read()
            .map_err(|e| AppError::internal(e.to_string()))?;
        let data = committed
            .get(key)
            .ok_or_else(|| AppError::not_found(format!("Object {key} not found")))?;

        if start >= data.len() {
            return Ok(Vec::new());
        }

        let end = (start + length).min(data.len());
        Ok(data[start..end].to_vec())
    }
}
