//! The tools, skills, plugins and extensions of the agents (`tool-settings*`, `open-vsx*`, `skill-visibility*`).

mod extras;
mod hooks;
pub mod layout;
mod mcp;
mod mcp_dialog;
mod model;
mod page;
mod provider_skills;
mod skills;
pub mod visibility;

pub use page::settings_page;
