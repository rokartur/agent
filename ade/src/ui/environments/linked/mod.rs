//! Linked computers: other computers this one works on, and they on it (`linked-hosts-*.ts*`).

mod call;
mod data;
mod forms;
mod layout;
mod map;
mod model;
mod requests;
mod rows;
mod session;
mod settings;

pub use call::{LinkedCall, linked_session_card, linked_session_of_call};
pub use data::{view, watched};
pub use forms::pairing_link;
#[cfg(any(test, feature = "driver"))]
pub use model::tests as fixtures;
pub use model::{Kind, address_problem, looks_like_code, plural, pr_sharing, read_sessions, read_transcript};
pub use requests::LinkRequests;
pub use session::watch;
pub use settings::LinkedHostsSettings;
