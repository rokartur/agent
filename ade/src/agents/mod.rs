//! `enum Agent` and its functions; each adapter turns its process's output into `Event`s.

pub mod acp;
pub mod rpc;

use serde_json::Value;

use crate::event::{ConfigOption, Event, Tokens};

pub enum Agent {
    Acp(acp::Acp),
}

/// Starts `command` in `cwd`, resuming the agent's own session `resume` when it is not empty.
pub async fn start(command: &[String], cwd: &str, resume: &str, events: async_channel::Sender<Event>) -> Result<Agent, String> {
    acp::start(command, cwd, resume, events).await.map(Agent::Acp)
}

impl Agent {
    pub async fn prompt(&self, blocks: Vec<Value>) -> Result<(String, Option<Tokens>), String> {
        match self {
            Agent::Acp(acp) => acp.prompt(blocks).await,
        }
    }

    pub fn cancel(&self) -> Result<(), String> {
        match self {
            Agent::Acp(acp) => acp.cancel(),
        }
    }

    /// Answers the agent's permission request or question `request` with the JSON-RPC result `answer`.
    pub fn answer(&self, request: &Value, answer: Value) -> Result<(), String> {
        match self {
            Agent::Acp(acp) => acp.answer(request, answer),
        }
    }

    pub async fn set_option(&self, option: &ConfigOption, value: &str) -> Result<Vec<ConfigOption>, String> {
        match self {
            Agent::Acp(acp) => acp.set_option(option, value).await,
        }
    }

    pub fn close(&self) {
        match self {
            Agent::Acp(acp) => acp.close(),
        }
    }

    #[cfg(test)]
    pub fn pid(&self) -> u32 {
        match self {
            Agent::Acp(acp) => acp.pid(),
        }
    }
}
