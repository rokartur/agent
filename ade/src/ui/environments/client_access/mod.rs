//! Client access: the owner's other devices reach this computer's sessions (`client-access-*.ts*`).

mod model;
mod pairing;
mod settings;

pub use pairing::{PairReview, review};
pub use settings::ClientAccessSettings;
