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

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000_000;

    fn link() -> Link {
        Link { label: "Studio".into(), routes: vec!["https://studio.example.ts.net".into()], created: NOW - DAY_MS, reached: NOW - 1000, expires: NOW + 20 * DAY_MS, ..Link::default() }
    }

    #[test]
    fn a_used_link_is_reachable_and_says_when_it_ends_only_when_that_is_soon() {
        assert_eq!(of(&link(), NOW), (Status::Reachable, String::new(), None));
        let soon = Link { expires: NOW + 4 * DAY_MS + 1, ..link() };
        assert_eq!(of(&soon, NOW).2, Some(5));
        let fresh = Link { reached: 0, ..link() };
        assert_eq!(of(&fresh, NOW).0, Status::Unchecked);
    }

    #[test]
    fn unreachable_failing_expired_and_revoked_say_why() {
        let down = Link { failed: NOW, error: "https://studio.example.ts.net did not answer (timed out).".into(), ..link() };
        assert_eq!(of(&down, NOW), (Status::Unreachable, down.error.clone(), None));
        let silent = Link { failed: NOW, ..link() };
        assert_eq!(of(&silent, NOW).1, "Studio did not answer at https://studio.example.ts.net.");
        let failing = Link { error: "Studio refused: no session x".into(), ..link() };
        assert_eq!(of(&failing, NOW).0, Status::Failing);
        let expired = Link { expires: NOW, ..link() };
        assert_eq!(of(&expired, NOW), (Status::Expired, "The link to Studio expired. Link it again with a new pairing code from Studio.".into(), None));
        let revoked = Link { ended: "revoked".into(), name: "Build box".into(), ..link() };
        assert_eq!(of(&revoked, NOW).0, Status::Revoked);
        assert!(of(&revoked, NOW).1.starts_with("Build box revoked this link."));
    }
}
