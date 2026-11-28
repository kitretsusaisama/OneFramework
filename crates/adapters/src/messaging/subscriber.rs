use super::channel::ChannelId;

pub trait MessageSubscriber: Send + Sync {
    fn subscribe(
        &self,
        channel: &ChannelId,
    ) -> impl std::future::Future<Output = Result<(), String>> + Send;
    fn unsubscribe(
        &self,
        channel: &ChannelId,
    ) -> impl std::future::Future<Output = Result<(), String>> + Send;
}
