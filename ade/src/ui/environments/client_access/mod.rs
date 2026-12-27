//! Client access: the owner's other devices reach this computer's sessions (`client-access-*.ts*`).

mod model;
mod pairing;
mod settings;

pub use model::{since, until};
#[cfg(test)]
pub use model::tests;
pub use pairing::{PairReview, review};
pub use settings::{ClientAccessSettings, follow, reread, show, view};
