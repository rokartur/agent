//! Agent for an outside app that speaks MCP, the owner's side of it (`external-mcp-*.ts*`): the wizard that hands an
//! app this computer's address and a one-time code, the sign-ins that wait, the tools an app gets, and webhooks.

mod approval;
mod model;
mod settings;
mod views;
mod wizard;

pub use approval::review;
#[cfg(any(test, feature = "driver"))]
pub use model::tests as fixtures;
pub use settings::{ExternalMcpSettings, notice};
pub use wizard::use_in_another_app;
