use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{Time, Workspace};

/// One frame of `GET /api/v1/events`.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct Event {
    /// The place to resume from. Not on `reset`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seq: Option<i64>,
    pub at: Time,
    #[serde(flatten)]
    pub body: EventBody,
}

/// The type of an event, and its `data`.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", content = "data")]
pub enum EventBody {
    #[serde(rename = "workspace.updated")]
    WorkspaceUpdated { workspace: Workspace },
    /// Everything up to `seq` has been sent. Never stored.
    #[serde(rename = "ping")]
    Ping { version: String },
    /// Call `client.boot` again. Never stored.
    #[serde(rename = "reset")]
    Reset {},
}
