//! Linked computers: other computers this one works on, and they on it (`linked-hosts-*.ts*`).

mod call;
mod data;
pub(crate) mod forms;
mod layout;
mod map;
mod model;
mod requests;
mod rows;
mod session;
mod settings;

pub use call::LinkedCall;
pub use data::view;
#[cfg(any(test, feature = "driver"))]
pub use model::tests as fixtures;
pub use model::{Kind, plural, read_sessions, read_transcript};
pub use requests::LinkRequests;
pub use session::watch;
pub use settings::LinkedHostsSettings;
