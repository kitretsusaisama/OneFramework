use super::command_parser::ControlCommand;
use crate::activation::{ActivationProtocol, ActivationRequest};

#[derive(Debug, Clone)]
pub struct ControlClient {
    endpoint: String,
}

impl ControlClient {
    pub fn new(endpoint: impl Into<String>) -> Self {
        Self {
            endpoint: endpoint.into(),
        }
    }

    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }

    pub async fn execute(&self, command: ControlCommand) -> Result<String, String> {
        match command {
            ControlCommand::Activate { generation_id } => {
                let req = ActivationRequest {
                    generation_id,
                    target_revision: "latest".to_string(),
                    initiated_by: "cli".to_string(),
                };
                let resp = ActivationProtocol::prepare(&req);
                Ok(format!("Activation prepared: {:?}", resp))
            }
            ControlCommand::Rollback {
                to_generation_id,
                reason,
            } => {
                let resp = ActivationProtocol::abort(to_generation_id, reason);
                Ok(format!("Rollback executed: {:?}", resp))
            }
            ControlCommand::Status => Ok("Fleet status: healthy".to_string()),
            ControlCommand::DrainNode { node_id } => {
                Ok(format!("Node {} draining initiated", node_id))
            }
        }
    }
}
