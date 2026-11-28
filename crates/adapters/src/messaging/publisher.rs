use super::channel::ChannelId;

pub trait MessagePublisher: Send + Sync {
    fn publish(
        &self,
        channel: &ChannelId,
        payload: &[u8],
    ) -> impl std::future::Future<Output = Result<(), String>> + Send;
}

#[derive(Debug, Default)]
pub struct InMemoryMessagePublisher;

impl MessagePublisher for InMemoryMessagePublisher {
    async fn publish(&self, _channel: &ChannelId, _payload: &[u8]) -> Result<(), String> {
        Ok(())
    }
}
