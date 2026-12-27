//! The review of changes: the diff, comments, staging and commits (`diff-*.ts*`, `review-*.ts*`, `recorded-diff.tsx`).

mod bars;
mod changes;
mod commit;
mod files;
mod finish;
mod image;
mod kind;
mod model;
mod parts;
mod recorded;
mod request;
#[cfg(test)]
mod tests;
mod view;
pub mod voice;

pub use self::changes::ThreadChanges;
pub use self::view::Diff;
