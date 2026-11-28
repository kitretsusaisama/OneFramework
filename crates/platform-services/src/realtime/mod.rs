//! Real-time event broadcasting and presence channels.

pub mod broadcast;

pub use broadcast::{
    global_channel, presence_channel, tenant_channel, RealtimeEvent, RealtimeHub, CHANNEL_CAPACITY,
};
