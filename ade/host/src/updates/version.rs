//! Release order, as the Agent CLI orders its own releases (`cli/src/update.rs`): semver precedence, a pre-release
//! below its release, build metadata ignored. A version that does not parse is never newer, so a malformed tag cannot
//! win a comparison.

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Identifier {
    Number(u64),
    Text(String),
}

/// `(core numbers, is a release, pre-release identifiers)`; a release sorts above its pre-releases.
fn precedence(version: &str) -> Option<(Vec<u64>, bool, Vec<Identifier>)> {
    let version = version.split_once('+').map_or(version, |(version, _)| version);
    let (core, pre) = match version.split_once('-') {
        Some((core, pre)) => (core, Some(pre)),
        None => (version, None),
    };
    let core = core.split('.').map(|part| part.parse().ok()).collect::<Option<Vec<u64>>>()?;
    if core.len() != 3 || pre.is_some_and(|pre| pre.is_empty() || pre.split('.').any(str::is_empty)) {
        return None;
    }
    let identifiers = pre.into_iter().flat_map(|pre| pre.split('.')).map(|id| id.parse().map_or_else(|_| Identifier::Text(id.to_string()), Identifier::Number)).collect();
    Some((core, pre.is_none(), identifiers))
}

/// Whether `candidate` is a valid version above `current`.
pub fn is_newer(candidate: &str, current: &str) -> bool {
    matches!((precedence(candidate), precedence(current)), (Some(candidate), Some(current)) if candidate > current)
}

/// Whether `version` parses as `MAJOR.MINOR.PATCH[-pre][+build]`.
pub fn is_valid(version: &str) -> bool {
    precedence(version).is_some()
}

/// Whether `version` carries a pre-release part, as the pre-release channel's builds do.
pub fn is_pre_release(version: &str) -> bool {
    precedence(version).is_some_and(|(_, release, _)| !release)
}
