//! Client access: the owner's other devices reach this computer's sessions (`client-access-*.ts*`).

mod model;
pub(super) mod pairing;
mod settings;

#[cfg(any(test, feature = "driver"))]
pub use model::tests;
pub use model::{since, until};
pub use pairing::{PairReview, review};
pub use settings::{ClientAccessSettings, follow, reread, show, view};
