//! Client access: the owner's other devices reach this computer's sessions (`client-access-*.ts*`).

mod model;
mod pairing;
mod settings;

pub use model::{since, until};
#[cfg(any(test, feature = "driver"))]
pub use model::tests;
pub use pairing::{PairReview, review, show as show_ticket};
pub use settings::{ClientAccessSettings, follow, reread, show, view};
