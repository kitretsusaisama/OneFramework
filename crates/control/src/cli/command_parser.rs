use kernel::identity::GenerationId;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ControlCommand {
    Activate {
        generation_id: GenerationId,
    },
    Rollback {
        to_generation_id: GenerationId,
        reason: String,
    },
    Status,
    DrainNode {
        node_id: String,
    },
}

pub struct CommandParser;

impl CommandParser {
    pub fn parse(args: &[String]) -> Result<ControlCommand, String> {
        if args.is_empty() {
            return Err("No command provided".to_string());
        }
        match args[0].as_str() {
            "activate" => {
                let id_str = args.get(1).ok_or("Missing generation id")?;
                let uuid = uuid::Uuid::parse_str(id_str).map_err(|e| e.to_string())?;
                Ok(ControlCommand::Activate {
                    generation_id: GenerationId::from_uuid(uuid),
                })
            }
            "rollback" => {
                let id_str = args.get(1).ok_or("Missing target generation id")?;
                let uuid = uuid::Uuid::parse_str(id_str).map_err(|e| e.to_string())?;
                let reason = args
                    .get(2)
                    .cloned()
                    .unwrap_or_else(|| "Manual rollback".to_string());
                Ok(ControlCommand::Rollback {
                    to_generation_id: GenerationId::from_uuid(uuid),
                    reason,
                })
            }
            "status" => Ok(ControlCommand::Status),
            "drain" => {
                let node_id = args.get(1).ok_or("Missing node id")?.clone();
                Ok(ControlCommand::DrainNode { node_id })
            }
            other => Err(format!("Unknown control command: {other}")),
        }
    }
}
