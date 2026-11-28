use std::sync::RwLock;

#[derive(Debug, Clone)]
pub struct PublishedMessage {
    pub topic: String,
    pub payload: Vec<u8>,
}

#[derive(Debug, Default)]
pub struct FakeBroker {
    messages: RwLock<Vec<PublishedMessage>>,
}

impl FakeBroker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn publish(&self, topic: &str, payload: Vec<u8>) {
        let mut msgs = self.messages.write().unwrap();
        msgs.push(PublishedMessage {
            topic: topic.to_string(),
            payload,
        });
    }

    pub fn recorded_messages(&self) -> Vec<PublishedMessage> {
        self.messages.read().unwrap().clone()
    }

    pub fn count_for_topic(&self, topic: &str) -> usize {
        self.messages
            .read()
            .unwrap()
            .iter()
            .filter(|m| m.topic == topic)
            .count()
    }
}
