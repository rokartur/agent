//! How a link is doing, as the list and the map show it: T3 Code's statuses, with the reason in words.

use serde::Serialize;

use super::model::{DAY_MS, Link};

/// A link that ends within this many days says so.
pub const WARN_DAYS: u64 = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum Status {
    /// Not looked at since it was made or the app started.
    Unchecked,
    Reachable,
    /// A route answers, but the last call failed.
    Failing,
    /// No route answered the last time.
    Unreachable,
    /// Unused for 30 days, here or as the other computer says.
    Expired,
    /// The other computer revoked it, or it was unlinked there.
    Revoked,
}

/// A link's status, why, and in how many days it ends when that is soon.
pub fn of(link: &Link, now: u64) -> (Status, String, Option<u32>) {
    let name = link.shown();
    match link.ended.as_str() {
        "revoked" => return (Status::Revoked, format!("{name} revoked this link. Link it again with a new pairing code from {name}."), None),
        "unlinked" => return (Status::Revoked, format!("This link was removed on {name}. Link it again with a new pairing code from {name}."), None),
        "expired" => return (Status::Expired, format!("The link to {name} expired. Link it again with a new pairing code from {name}."), None),
        _ => {}
    }
    if link.expires != 0 && now >= link.expires {
        return (Status::Expired, format!("The link to {name} expired. Link it again with a new pairing code from {name}."), None);
    }
    let soon = (link.expires > now && link.expires - now <= WARN_DAYS * DAY_MS).then(|| (link.expires - now).div_ceil(DAY_MS) as u32);
    if link.failed > link.reached {
        let detail = if link.error.is_empty() { format!("{name} did not answer at {}.", link.routes.join(", ")) } else { link.error.clone() };
        return (Status::Unreachable, detail, soon);
    }
    if !link.error.is_empty() {
        return (Status::Failing, link.error.clone(), soon);
    }
    if link.reached == 0 {
        return (Status::Unchecked, String::new(), soon);
    }
    (Status::Reachable, String::new(), soon)
}
