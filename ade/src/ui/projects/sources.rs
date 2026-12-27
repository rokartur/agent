//! What Add project decides without the app: paths typed and browsed, folder filtering and Tab completion, clone URLs
//! and destinations, new project folder names, the rows of sources and the text of a clone's progress
//! (`project-sources-model.ts`, `forge-offers.ts`). Ported from T3 Code 0.1.18-nightly.20261220.6517
//! (packages/shared/src/path.ts, cloneUrl.ts, searchRanking.ts and
//! packages/client-runtime/src/state/{filesystem,projects}.ts and operations/projects.ts) so both behave alike.
//! Copyright (c) 2026 T3 Tools Inc. MIT license in ade/web/public/licenses/t3-code-MIT.txt.

use std::cmp::Ordering;
use std::sync::LazyLock;

use ade_host::forge::host::PROVIDERS;
use ade_host::forge::{ForgeSettings, Provider};
use ade_host::project_sources::BrowseEntry;
use ade_host::project_sources::clone::{Phase, Snapshot, Stage};
use icu_normalizer::{ComposingNormalizerBorrowed, DecomposingNormalizerBorrowed};
use onig::Regex;
use unicode_segmentation::UnicodeSegmentation as _;

fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).expect("the pattern compiles")
}

pub fn composed(text: &str) -> String {
    ComposingNormalizerBorrowed::new_nfc().normalize(text).into_owned()
}

pub fn is_windows(platform: &str) -> bool {
    platform.to_ascii_lowercase().starts_with("win")
}

pub fn is_mac(platform: &str) -> bool {
    let platform = platform.to_ascii_lowercase();
    platform.contains("mac") || platform.contains("darwin")
}

/// The file manager the footer names.
pub fn file_manager(platform: &str) -> &'static str {
    if is_mac(platform) {
        "Finder"
    } else if is_windows(platform) {
        "Explorer"
    } else {
        "Files"
    }
}

/// `C:`, alone.
fn is_drive(value: &str) -> bool {
    matches!(value.as_bytes(), [letter, b':'] if letter.is_ascii_alphabetic())
}

fn is_drive_path(value: &str) -> bool {
    value.is_char_boundary(2) && value.get(..2).is_some_and(is_drive) && matches!(value.as_bytes().get(2), None | Some(b'/' | b'\\'))
}

fn is_unc(value: &str) -> bool {
    value.starts_with("\\\\")
}

fn is_windows_absolute(value: &str) -> bool {
    is_unc(value) || is_drive_path(value)
}

fn is_absolute(value: &str) -> bool {
    value.starts_with('/') || is_windows_absolute(value)
}

pub fn is_explicit_relative(value: &str) -> bool {
    matches!(value, "." | "..") || ["./", "../", ".\\", "..\\"].iter().any(|start| value.starts_with(start))
}

/// A bare `C:` means the current directory on C, not its root: the drive needs its separator.
fn is_root(value: &str) -> bool {
    matches!(value, "/" | "\\") || (value.len() == 3 && is_drive_path(value))
}

fn normalized(value: &str) -> String {
    let value = value.trim();
    if value.is_empty() || is_root(value) || is_drive(value) {
        return value.into();
    }
    let trimmed = if value.starts_with('/') { value.trim_end_matches('/') } else { value.trim_end_matches(['/', '\\']) };
    match trimmed {
        "" => value.into(),
        drive if is_drive(drive) => format!("{drive}\\"),
        trimmed => trimmed.into(),
    }
}

fn collapse_root(value: &str, platform: &str) -> String {
    if is_windows(platform) || !value.starts_with("//") { value.into() } else { format!("/{}", value.trim_start_matches('/')) }
}

fn separator_of(value: &str) -> char {
    if is_windows_absolute(value) || (!value.starts_with('/') && value.contains('\\')) { '\\' } else { '/' }
}

pub fn ends_in_separator(value: &str) -> bool {
    value.ends_with('/') || (!value.starts_with('/') && value.ends_with('\\'))
}

fn segments(value: &str, separator: char) -> Vec<String> {
    value.split(|char| char == '/' || (separator == '\\' && char == '\\')).filter(|segment| !segment.is_empty()).map(String::from).collect()
}

fn last_separator(value: &str) -> Option<usize> {
    if value.starts_with('/') { value.rfind('/') } else { value.rfind(['/', '\\']) }
}

struct Absolute {
    root: String,
    separator: char,
    segments: Vec<String>,
}

fn split_absolute(value: &str) -> Option<Absolute> {
    if is_drive_path(value) {
        return Some(Absolute { root: format!("{}\\", &value[..2]), separator: '\\', segments: segments(&value[2..], '\\') });
    }
    if is_unc(value) || (value.starts_with("//") && !value.starts_with("///")) {
        let separator = if is_unc(value) { '\\' } else { '/' };
        let mut parts = segments(value, separator).into_iter();
        let (server, share) = (parts.next()?, parts.next()?);
        return Some(Absolute { root: format!("{separator}{separator}{server}{separator}{share}{separator}"), separator, segments: parts.collect() });
    }
    value.starts_with('/').then(|| Absolute { root: "/".into(), separator: '/', segments: segments(value, '/') })
}

/// Whether the query names a folder to browse rather than text to search.
fn browses(value: &str, platform: &str) -> bool {
    ["./", "../", ".\\", "..\\", "/", "~/"].iter().any(|start| value.starts_with(start)) || (is_windows(platform) && is_windows_absolute(value))
}

pub fn is_unsupported_windows(value: &str, platform: &str) -> bool {
    is_windows_absolute(value) && !is_windows(platform)
}

/// The path the app is given: `./` and `../` resolved against `cwd`, `.` and `..` segments folded.
pub fn resolve_path(value: &str, cwd: Option<&str>, platform: &str) -> String {
    let value = collapse_root(value.trim(), platform);
    let relative_to = cwd.filter(|cwd| !cwd.is_empty() && is_explicit_relative(&value));
    let base = match (relative_to, value.strip_prefix("~/")) {
        // The app expands `~/`, so it is a root of its own, and `..` cannot leave it here.
        (None, Some(rest)) => Some(Absolute { root: "~/".into(), separator: '/', segments: segments(rest, '/') }),
        _ => split_absolute(&normalized(relative_to.unwrap_or(&value))),
    };
    let Some(mut base) = base else { return normalized(&value) };
    if relative_to.is_some() {
        base.segments.extend(segments(&value, base.separator));
    } else if !base.segments.iter().any(|segment| segment == "." || segment == "..") {
        return normalized(&value);
    }
    let mut folded: Vec<String> = Vec::new();
    for segment in base.segments {
        match segment.as_str() {
            "." => {}
            // `~/..` is the home folder's parent, which the app resolves; it stays.
            ".." if base.root == "~/" && folded.last().is_none_or(|last| last == "..") => folded.push(segment),
            ".." => drop(folded.pop()),
            _ => folded.push(segment),
        }
    }
    normalized(&format!("{}{}", base.root, folded.join(&base.separator.to_string())))
}

/// A folder picked in a native dialog is a physical path, so trimming it can name its sibling. Project roots are
/// stored trimmed, so POSIX paths ending in whitespace cannot be added as picked.
pub fn is_unrepresentable(value: &str, platform: &str) -> bool {
    // Some pickers append a separator: `/srv/demo /` still ends at a folder named `demo `.
    let path = value.trim_end_matches('/');
    !is_windows(platform) && path != path.trim()
}

/// The name a project gets from its folder.
pub fn project_title(value: &str) -> String {
    let path = normalized(value);
    match split_absolute(&path) {
        Some(mut absolute) => {
            let root = || (absolute.separator == '/' || is_unc(&path)).then(|| segments(&absolute.root, absolute.separator).pop()).flatten();
            let root = root();
            absolute.segments.pop().or(root).unwrap_or(path)
        }
        None => segments(&path, '\\').pop().unwrap_or(path),
    }
}

/// `current` with the folder `segment` entered.
pub fn enter_folder(current: &str, segment: &str) -> String {
    format!("{}{segment}{}", directory_of(current), separator_of(current))
}

fn directory_of(current: &str) -> &str {
    if ends_in_separator(current) {
        return current;
    }
    last_separator(current).map_or(current, |at| &current[..=at])
}

fn as_directory(current: &str) -> String {
    let trimmed = current.trim();
    if trimmed.is_empty() || ends_in_separator(trimmed) { trimmed.into() } else { format!("{trimmed}{}", separator_of(trimmed)) }
}

fn parent_of(current: &str) -> Option<String> {
    let trimmed = normalized(current);
    if let Some(Absolute { root, separator, segments }) = split_absolute(&trimmed) {
        return match segments.as_slice() {
            [] => None,
            [_] => Some(root),
            [parents @ .., _] => Some(format!("{root}{}{separator}", parents.join(&separator.to_string()))),
        };
    }
    last_separator(&trimmed).map(|at| trimmed[..=at].into())
}

/// What the box of Add project browses.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowsePath {
    pub browsing: bool,
    /// The folder listed; it ends in a separator.
    pub directory: String,
    /// The name being typed in it.
    pub filter: String,
    /// The folder above, where there is one.
    pub parent: Option<String>,
}

pub fn browse_path(query: &str, platform: &str) -> BrowsePath {
    if !browses(query, platform) {
        return BrowsePath::default();
    }
    // A bare drive has no separator, so it would otherwise filter its own listing by "D:".
    let query = if is_drive(query) { format!("{query}\\") } else { collapse_root(query, platform) };
    let directory = directory_of(&query).to_string();
    let filter = if ends_in_separator(&query) { String::new() } else { query[last_separator(&query).map_or(0, |at| at + 1)..].into() };
    let parent = parent_of(&directory).filter(|_| ends_in_separator(&directory));
    BrowsePath { browsing: true, directory, filter, parent }
}

/// Where Add project starts browsing: `~/` without a configured folder; a bare relative folder is under home.
pub fn initial_query(base: Option<&str>) -> String {
    let base = base.unwrap_or_default().trim();
    if base.is_empty() {
        return "~/".into();
    }
    let anchored = base == "~" || is_absolute(base) || base.starts_with("~/") || is_explicit_relative(base);
    as_directory(&if anchored { base.into() } else { format!("~/{base}") })
}

// Finder and Explorer copy a path ready for a shell: `'/a b'`, `/a\'s\ b`, or `"C:\a b"`.
static QUOTED_AT_END: LazyLock<Regex> = LazyLock::new(|| regex(r#"(?m)(?:'((?:[^']|'\\'')+)'|"([a-zA-Z]:[^"]*|\\\\[^"]*)"|"((?:[^"\\]|\\.)+)")\s*\z"#));
static NETWORK_SHARE: LazyLock<Regex> = LazyLock::new(|| regex(r"\A/[/\\][^/\\,]+[/\\]+[^/\\]+(?:[/\\]|\z)"));

/// `text` with the backslash taken from before every char `escaped` names.
fn unescape(text: &str, escaped: impl Fn(char) -> bool) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(char) = chars.next() {
        match chars.peek() {
            Some(&next) if char == '\\' && escaped(next) => {
                plain.push(next);
                chars.next();
            }
            _ => plain.push(char),
        }
    }
    plain
}

/// What a folder box holds after a change. A full path pasted into it replaces the box, even after the text already
/// there, because `~/'/a b'` would create that nested folder.
pub fn resolve_pasted(previous: &str, next: &str) -> String {
    let typed = next.strip_prefix(previous);
    if typed.map_or(previous.starts_with(next), |typed| typed.chars().count() == 1) {
        return next.into();
    }
    let is_folder = |path: &str| is_absolute(path) || path.starts_with("~/");
    // Text before the quote that wasn't in the box is a search, not a folder to paste after.
    if let Some(found) = QUOTED_AT_END.captures(next)
        && previous.starts_with(next[..found.pos(0).map_or(0, |at| at.0)].trim_end())
    {
        let quoted = match (found.at(1), found.at(2), found.at(3)) {
            (Some(single), ..) => single.replace("'\\''", "'"),
            (_, Some(windows), _) => windows.into(),
            // Inside POSIX double quotes a backslash only escapes these; `"\q"` keeps its backslash.
            (.., double) => unescape(double.unwrap_or_default(), |char| matches!(char, '"' | '\\' | '$' | '`')),
        };
        if is_folder(&quoted) {
            return quoted;
        }
    }
    // Without a trailing separator, `/a` then `/a/b` is a longer path, not one pasted after a folder.
    let path = typed.filter(|_| previous.ends_with(['/', '\\'])).unwrap_or(next);
    if !is_folder(path) {
        return next.into();
    }
    // `\` separates folders in Windows paths, so it only escapes in `/` and `~/` paths.
    if is_windows_absolute(path) {
        return path.into();
    }
    let share = NETWORK_SHARE.find(path).is_some();
    unescape(path, |char| (char.is_whitespace() || "'\"\\()[]{}<>|&;$`!*?#~^=,".contains(char)) && !(char == ',' && share))
}

fn count(text: &str) -> usize {
    text.chars().count()
}

/// The cost of `query` as a subsequence of `value`: earlier, tighter and shorter is better.
fn score_subsequence(value: &str, query: &str) -> Option<usize> {
    let mut wanted = query.chars().peekable();
    let (mut first, mut last, mut gaps) = (None, 0, 0);
    for (index, char) in value.chars().enumerate() {
        if wanted.peek() != Some(&char) {
            continue;
        }
        wanted.next();
        match first {
            None => first = Some(index),
            Some(_) => gaps += index - last - 1,
        }
        last = index;
        if wanted.peek().is_none() {
            let (first, query) = (first.unwrap_or(index), count(query));
            return Some(first * 2 + gaps * 3 + (last - first + 1 - query) + (count(value) - query).min(64));
        }
    }
    None
}

/// Tiers that never overlap: exact, prefix, word boundary, substring, then fuzzy. Lower is better.
pub fn score_name(value: &str, query: &str) -> Option<usize> {
    if value.is_empty() || query.is_empty() {
        return None;
    }
    let penalty = count(value).saturating_sub(count(query)).min(64);
    if value == query {
        return Some(0);
    }
    if value.starts_with(query) {
        return Some(1000 + penalty);
    }
    let Some(at) = value.find(query) else { return Some(4000 + score_subsequence(value, query)?) };
    let boundary = [" ", "-", "_", "."].iter().filter_map(|marker| value.find(&format!("{marker}{query}")).map(|at| at + 1)).min();
    Some(match boundary {
        Some(at) => 2000 + count(&value[..at]) * 2 + penalty,
        None => 3000 + count(&value[..at]) * 2 + penalty,
    })
}

/// The folders shown while a name is typed, and the one it names.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Folders {
    pub visible: Vec<BrowseEntry>,
    pub exact: Option<BrowseEntry>,
}

/// The entry `same` finds by its own name, else the only one it finds by its composed name: macOS Finder stores names
/// decomposed, while typed text is composed.
fn exact(entries: &[BrowseEntry], query: &str, same: impl Fn(&str, &str) -> bool) -> Option<BrowseEntry> {
    if query.is_empty() {
        return None;
    }
    if let Some(entry) = entries.iter().find(|entry| same(&entry.name, query)) {
        return Some(entry.clone());
    }
    let query = composed(query);
    let mut found = entries.iter().filter(|entry| same(&composed(&entry.name), &query));
    let entry = found.next()?;
    found.next().is_none().then(|| entry.clone())
}

pub fn filter_folders(entries: &[BrowseEntry], query: &str) -> Folders {
    let (lower, lower_composed) = (query.to_lowercase(), composed(query).to_lowercase());
    let candidates = entries.iter().filter(|entry| query.starts_with('.') || !entry.name.starts_with('.'));
    let visible: Vec<BrowseEntry> = if query.is_empty() {
        candidates.cloned().collect()
    } else {
        let score = |entry: &BrowseEntry| {
            let raw = score_name(&entry.name.to_lowercase(), &lower);
            raw.into_iter().chain(score_name(&composed(&entry.name).to_lowercase(), &lower_composed)).min()
        };
        let mut found: Vec<(usize, &BrowseEntry)> = candidates.filter_map(|entry| Some((score(entry)?, entry))).collect();
        found.sort_by_key(|(score, _)| *score);
        found.into_iter().map(|(_, entry)| entry.clone()).collect()
    };
    let exact = exact(&visible, query, |name, query| name == query);
    Folders { visible, exact }
}

fn same_name(left: &str, right: &str, case_sensitive: bool) -> bool {
    left == right || (!case_sensitive && left.to_lowercase() == right.to_lowercase())
}

/// The clone destination's own folder stays listed while its name is the leaf being typed.
pub fn filter_pinned_folders(entries: &[BrowseEntry], query: &str, pinned: &str, case_sensitive: bool) -> Folders {
    let shown = if same_name(query, pinned, case_sensitive) { "" } else { query };
    let exact = exact(entries, query, |name, query| same_name(name, query, case_sensitive));
    Folders { visible: filter_folders(entries, shown).visible, exact }
}

/// The longest cut at or before `end` chars that splits no grapheme (an accent, an emoji, a joined pair).
fn grapheme_cut(chars: &[char], end: usize) -> usize {
    let text: String = chars.iter().collect();
    let mut cut = 0;
    for grapheme in text.graphemes(true) {
        let next = cut + count(grapheme);
        if next > end {
            break;
        }
        cut = next;
    }
    cut
}

/// The start all `names` share beyond `query`, in the spelling of the first.
fn shared_prefix(names: &[String], query: &str) -> Option<String> {
    let names: Vec<Vec<char>> = names.iter().map(|name| name.chars().collect()).collect();
    let (first, rest) = names.split_first()?;
    let same = |left: &char, right: &char| left.to_lowercase().eq(right.to_lowercase());
    let mut length = rest.iter().map(|name| first.iter().zip(name).take_while(|(left, right)| same(left, right)).count()).min().unwrap_or(first.len());
    loop {
        let cut = names.iter().map(|name| grapheme_cut(name, length)).min()?;
        if cut == length {
            break;
        }
        length = cut;
    }
    let name: String = first[..length].iter().collect();
    (name.to_lowercase().len() > query.len()).then_some(name)
}

/// Shell-style Tab: a single match is entered (true), several extend to the start they share.
pub fn tab_completion(visible: &[BrowseEntry], query: &str) -> Option<(String, bool)> {
    let (lower, lower_composed) = (query.to_lowercase(), composed(query).to_lowercase());
    let starts = |entry: &&BrowseEntry| entry.name.to_lowercase().starts_with(&lower) || composed(&entry.name).to_lowercase().starts_with(&lower_composed);
    let names: Vec<String> = visible.iter().filter(starts).map(|entry| entry.name.clone()).collect();
    if let [only] = names.as_slice() {
        return Some((only.clone(), true));
    }
    if let Some(name) = shared_prefix(&names, &lower) {
        let shared = composed(&name).to_lowercase();
        if name.to_lowercase().starts_with(&lower) || (shared.len() > lower_composed.len() && shared.starts_with(&lower_composed)) {
            return Some((name, false));
        }
    }
    // A shared accented prefix spelled decomposed (macOS) and composed has no raw match; the composed forms do.
    let names: Vec<String> = names.iter().map(|name| composed(name)).collect();
    let name = shared_prefix(&names, &lower_composed)?;
    name.to_lowercase().starts_with(&lower_composed).then_some((name, false))
}

/// Reading order: letters without their accents and case, numbers by value (`v2` before `v10`).
fn natural(left: &str, right: &str) -> Ordering {
    let (left_folded, right_folded) = (fold_latin(left).to_lowercase(), fold_latin(right).to_lowercase());
    let (mut a, mut b) = (left_folded.as_str(), right_folded.as_str());
    let digits = |text: &str| text.find(|char: char| !char.is_ascii_digit()).unwrap_or(text.len());
    while let (Some(x), Some(y)) = (a.chars().next(), b.chars().next()) {
        let order = if x.is_ascii_digit() && y.is_ascii_digit() {
            let (number, other) = (a.split_at(digits(a)), b.split_at(digits(b)));
            (a, b) = (number.1, other.1);
            let (number, other) = (number.0.trim_start_matches('0'), other.0.trim_start_matches('0'));
            number.len().cmp(&other.len()).then_with(|| number.cmp(other))
        } else {
            (a, b) = (&a[x.len_utf8()..], &b[y.len_utf8()..]);
            // Punctuation reads before digits, and digits before letters.
            (x.is_alphanumeric(), x.is_alphabetic(), x).cmp(&(y.is_alphanumeric(), y.is_alphabetic(), y))
        };
        if order.is_ne() {
            return order;
        }
    }
    // Of the same letters, the small one comes first.
    a.len().cmp(&b.len()).then_with(|| right.cmp(left))
}

pub fn sort_folders(entries: &mut [BrowseEntry]) {
    entries.sort_by(|left, right| natural(&left.name, &right.name));
}

static SCP_LIKE: LazyLock<Regex> = LazyLock::new(|| regex(r"\A(?:[^@/\s]+@)?(\[[^\]@/\s]+\]|[^:/\s\[\]]+):(?!//)(.+)\z"));
static SSH_URL: LazyLock<Regex> = LazyLock::new(|| regex(r"\Assh://(?:[^/\s]*@)?(\[[^\]@/\s]+\]|[^@:/\s]+)(:\d+)?/(.+)\z"));
static SHORTHAND: LazyLock<Regex> = LazyLock::new(|| regex(r"\A[A-Za-z0-9][A-Za-z0-9-]{0,38}/[A-Za-z0-9._-]+\z"));
static GITHUB_PAGE: LazyLock<Regex> = LazyLock::new(|| regex(r"\A/([^/]+/[^/]+)/(?:tree|blob|pull|issues|commit)/[^/]"));
/// Owner present, repository name missing: `owner/` or `owner//`.
static OWNER_ALONE: LazyLock<Regex> = LazyLock::new(|| regex(r"\A[A-Za-z0-9][A-Za-z0-9_-]{0,38}/+\z"));
static AT_HOST: LazyLock<Regex> = LazyLock::new(|| regex(r"\A[^/\\:]+@[^/\\:]+:"));
static URL_PATH: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)\A(?:git|ssh|https?)://([^/]+)/(.+)\z"));
static SCP_PATH: LazyLock<Regex> = LazyLock::new(|| regex(r"\A(?:[^/@:]+@)?([^/:]+):(.+)\z"));

fn is_scp_like(url: &str) -> bool {
    !is_drive_path(url) && SCP_LIKE.find(url).is_some()
}

fn before<'a>(text: &'a str, any: &[char]) -> &'a str {
    text.split(any).next().unwrap_or(text)
}

/// A GitHub page inside a repository (a file, a pull request) names the repository to clone.
fn github_repository(text: &str) -> Option<String> {
    let mut url = url::Url::parse(text).ok()?;
    if !matches!(url.host_str()?, "github.com" | "www.github.com") {
        return None;
    }
    let repository = format!("/{}", GITHUB_PAGE.captures(url.path())?.at(1)?);
    // The credentials and port a private clone relies on stay.
    url.set_path(&repository);
    url.set_query(None);
    url.set_fragment(None);
    Some(url.into())
}

/// `owner/repo` is GitHub's; a GitHub page becomes its repository; anything else is cloned as typed.
pub fn pasted_clone_url(input: &str) -> String {
    let input = input.trim();
    if SHORTHAND.find(input).is_some() {
        return format!("https://github.com/{input}{}", if input.ends_with(".git") { "" } else { ".git" });
    }
    github_repository(input).unwrap_or_else(|| input.into())
}

pub fn incomplete_owner(source: Source, input: &str) -> Option<&'static str> {
    (source == Source::Host(Provider::Github) && OWNER_ALONE.find(input.trim()).is_some()).then_some("Enter the full owner/repository name.")
}

/// The folder a clone gets: the repository's name without `.git`, or "" when the URL names no repository.
pub fn clone_folder(repository: &str) -> String {
    let url = repository.trim();
    // Local paths keep both delimiters. SSH remotes keep a literal # in the repository path.
    let is_local = !url.contains("://") && (is_absolute(url) || url.starts_with("~/") || url.starts_with("~\\") || is_explicit_relative(url));
    let plain = if is_local {
        url
    } else if is_scp_like(url) || SSH_URL.find(url).is_some() {
        before(url, &['?'])
    } else {
        before(url, &['?', '#'])
    };
    let scheme = plain.find("://");
    let is_file = plain.get(..8).is_some_and(|start| start.eq_ignore_ascii_case("file:///"));
    let has_host = (scheme.is_some() && !is_file) || AT_HOST.find(plain).is_some();
    let path = scheme.map_or(plain, |at| &plain[at + 3..]);
    let parts: Vec<&str> = path.split(['/', '\\', ':']).filter(|part| !part.trim().is_empty()).collect();
    let last = parts.last().map_or("", |part| part.trim());
    let is_port = parts.len() == 2 && last.bytes().all(|byte| byte.is_ascii_digit());
    if has_host && (parts.len() < 2 || is_port) {
        return String::new();
    }
    let name = last.strip_suffix(".git").unwrap_or(last);
    if matches!(name, "." | "..") { String::new() } else { name.into() }
}

fn is_reserved(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let numbered = |start: &str| name.strip_prefix(start).is_some_and(|rest| matches!(rest.as_bytes(), [b'1'..=b'9']));
    matches!(name.as_str(), "con" | "prn" | "aux" | "nul") || numbered("com") || numbered("lpt")
}

/// The folder of a clone, with its host and groups in front in the layout of `ghq`. The path is read before a URL
/// parser can hide its dot segments; a local clone keeps its last part.
pub fn clone_path(remote: &str, ghq: bool, repository: Option<&str>) -> String {
    let leaf = clone_folder(repository.unwrap_or(remote));
    let grouped = || {
        let remote = remote.trim();
        let (host, path) = if let Some(found) = SCP_PATH.captures(remote).filter(|_| is_scp_like(remote)) {
            (found.at(1)?.to_lowercase(), before(found.at(2)?, &['?']).to_string())
        } else {
            let found = URL_PATH.captures(remote)?;
            let ssh = remote.get(..4).is_some_and(|scheme| scheme.eq_ignore_ascii_case("ssh:"));
            let path = before(found.at(2)?, if ssh { &['?'] } else { &['?', '#'] });
            (url::Url::parse(remote).ok()?.host_str()?.to_lowercase(), percent_encoding::percent_decode_str(path).decode_utf8().ok()?.into_owned())
        };
        let mut parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
        let last = parts.pop()?;
        parts.push(last.strip_suffix(".git").unwrap_or(last));
        parts.insert(0, &host);
        let unsafe_name = |part: &&str| {
            part.is_empty() || part.ends_with([' ', '.']) || part.contains(|char: char| char.is_control() || "\\:*?\"<>|".contains(char)) || is_reserved(before(part, &['.']))
        };
        (!parts.iter().any(unsafe_name)).then(|| parts.join("/"))
    };
    if ghq { grouped().unwrap_or(leaf) } else { leaf }
}

pub fn clone_destination(directory: &str, name: &str) -> String {
    let name = name.trim();
    if name.is_empty() {
        return directory.into();
    }
    let base = as_directory(directory);
    let name = if base.ends_with('\\') { name.replace('/', "\\") } else { name.into() };
    base + &name
}

/// Entering a folder while choosing a clone destination keeps the clone's own folder at the end.
pub fn entered_destination(directory: &str, entered: &str, clone: &str, case_sensitive: bool) -> String {
    let path = enter_folder(directory, entered);
    if same_name(entered, clone, case_sensitive) { path } else { clone_destination(&path, clone) }
}

/// A folder picked natively that is already named after the repository stays that folder, not repo/repo.
pub fn picked_destination(picked: &str, clone: &str, case_sensitive: bool) -> String {
    match parent_of(picked) {
        Some(parent) => entered_destination(&parent, &project_title(picked), clone, case_sensitive),
        None => clone_destination(picked, clone),
    }
}

/// Accented Latin letters as ASCII ("Zażółć" becomes "Zazolc"); other scripts pass through.
fn fold_latin(text: &str) -> String {
    if text.is_ascii() {
        return text.into();
    }
    // The letters NFKD leaves whole (ł, ø, ß) or splits with a spacing mark (Ŀ, ŉ).
    let folded: String = text
        .chars()
        .map(|char| match char {
            'Ŀ' | 'Ł' => "L".into(),
            'ŀ' | 'ł' => "l".into(),
            'ŉ' | 'ŋ' => "n".into(),
            'Đ' | 'Ð' => "D".into(),
            'đ' | 'ð' => "d".into(),
            'ß' => "ss".into(),
            'ẞ' => "SS".into(),
            'Ø' => "O".into(),
            'ø' => "o".into(),
            'Æ' => "AE".into(),
            'æ' => "ae".into(),
            'Œ' => "OE".into(),
            'œ' => "oe".into(),
            'Þ' => "TH".into(),
            'þ' => "th".into(),
            'Ħ' => "H".into(),
            'ħ' => "h".into(),
            'ı' => "i".into(),
            'ĸ' => "q".into(),
            'Ŋ' => "N".into(),
            'Ŧ' => "T".into(),
            'ŧ' => "t".into(),
            char => String::from(char),
        })
        .collect();
    DecomposingNormalizerBorrowed::new_nfkd().normalize(&folded).chars().filter(|char| !('\u{300}'..='\u{36f}').contains(char)).collect()
}

/// The folder a new project gets: `My App!` is `my-app`, nothing usable `project`. The app adds `-2`, `-3`.
pub fn new_project_folder(name: &str) -> String {
    let folded = fold_latin(name).to_lowercase();
    let words: Vec<&str> = folded.split(|char: char| !char.is_ascii_lowercase() && !char.is_ascii_digit()).filter(|word| !word.is_empty()).collect();
    let mut slug = words.join("-");
    slug.truncate(64);
    let slug = slug.trim_end_matches('-');
    if slug.is_empty() {
        "project".into()
    } else if is_reserved(slug) {
        format!("{slug}-project")
    } else {
        slug.into()
    }
}

/// The text of a clone's progress.
pub fn clone_progress(snapshot: &Snapshot) -> String {
    let stage = match snapshot.stage {
        Stage::Connecting => "Connecting",
        Stage::Counting => "Counting objects",
        Stage::Receiving => "Receiving objects",
        Stage::Resolving => "Resolving deltas",
        Stage::Checkout => "Checking out files",
    };
    let mut parts = vec![stage.to_string()];
    parts.extend(snapshot.percent.map(|percent| format!("{percent}%")));
    // The detail carries git's last transfer speed, which a stall makes a lie.
    parts.extend(if snapshot.stalled { Some("Stalled".into()) } else { snapshot.detail.clone().filter(|detail| !detail.is_empty()) });
    parts.join(" · ")
}

pub fn clone_name(snapshot: &Snapshot) -> String {
    snapshot.repository.clone().filter(|name| !name.is_empty()).unwrap_or_else(|| {
        let separator = if is_drive_path(&snapshot.path) || is_unc(&snapshot.path) { '\\' } else { '/' };
        segments(&snapshot.path, separator).pop().unwrap_or_else(|| snapshot.path.clone())
    })
}

/// Why a session in this project cannot start yet.
pub fn clone_block(phase: Option<Phase>) -> Option<&'static str> {
    match phase? {
        Phase::Done => None,
        Phase::Running => Some("Cloning repository"),
        Phase::Failed | Phase::Cancelled => Some("Repository not cloned"),
    }
}

/// Where a project comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    New,
    Folder,
    Url,
    Host(Provider),
}

impl Source {
    pub fn id(self) -> &'static str {
        match self {
            Source::New => "new",
            Source::Folder => "folder",
            Source::Url => "url",
            Source::Host(host) => host.id(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SourceItem {
    pub source: Source,
    pub title: String,
    pub description: String,
    terms: Vec<&'static str>,
    /// Why the row is off and what fixes it, shown in the tooltip of "Setup Required"; None for one that works.
    pub setup: Option<String>,
}

/// The name of a host in Add project, and the host its short names are on.
pub fn host_name(provider: Provider) -> (&'static str, &'static str) {
    let host = match provider {
        Provider::Github => "github.com",
        Provider::Gitlab => "gitlab.com",
        Provider::Forgejo => "codeberg.org",
        Provider::Bitbucket => "bitbucket.org",
        Provider::AzureDevops => "dev.azure.com",
        Provider::Gitcafe => "git.cafe",
        Provider::CursorOrigin => "origin.cursor.com",
        Provider::TanstackSource => "tanstack.dev",
    };
    (if provider == Provider::Forgejo { "Forgejo" } else { provider.label() }, host)
}

/// The hosts the settings offer to clone from.
pub fn clone_hosts(settings: Option<&ForgeSettings>) -> Vec<Provider> {
    let Some(settings) = settings else { return vec![Provider::Github] };
    let is_off = |host: &str| settings.hosts.iter().any(|setting| setting.disabled && setting.host.eq_ignore_ascii_case(host));
    PROVIDERS.into_iter().filter(|provider| settings.offered.contains(provider) && !is_off(host_name(*provider).1)).collect()
}

/// The hosts a new repository can be published to.
pub fn publish_hosts(settings: Option<&ForgeSettings>) -> Vec<Provider> {
    clone_hosts(settings).into_iter().filter(|provider| matches!(provider, Provider::Github | Provider::Gitlab)).collect()
}

/// The clone URL of `owner/repo` on a host; None when it names no repository there.
pub fn host_clone_url(provider: Provider, raw: &str) -> Option<String> {
    let host = host_name(provider).1;
    let parts: Vec<&str> = raw.trim().split('/').collect();
    let is_name = |part: &&str| !matches!(*part, "" | "." | "..") && part.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"-._".contains(&byte));
    if parts.len() < 2 || !parts.iter().all(is_name) {
        return None;
    }
    if provider == Provider::AzureDevops {
        let [organization, project, repository] = parts.as_slice() else { return None };
        return Some(format!("https://{host}/{organization}/{project}/_git/{repository}"));
    }
    if provider != Provider::Gitlab && parts.len() != 2 {
        return None;
    }
    let path = parts.join("/");
    Some(format!("https://{host}/{path}{}", if path.ends_with(".git") { "" } else { ".git" }))
}

/// Whether `gh` is installed and signed in, and what to do when it is not.
#[derive(Clone, Debug, PartialEq)]
pub struct Readiness {
    pub ready: bool,
    pub hint: Option<String>,
}

/// New project, Local folder, Git URL, then the hosts; GitHub is off until `gh` is installed and signed in.
pub fn source_items(github: Option<&Readiness>, settings: Option<&ForgeSettings>) -> Vec<SourceItem> {
    let item = |source, title: &str, description: &str, terms: &[&'static str]| SourceItem { source, title: title.into(), description: description.into(), terms: terms.to_vec(), setup: None };
    let mut items = vec![
        item(Source::New, "New project", "Start a new Git repository from a name", &["new project", "create", "empty", "repository", "git init"]),
        item(Source::Folder, "Local folder", "Browse a folder on disk", &["local", "folder", "directory", "browse"]),
        item(Source::Url, "Git URL", "Clone from a remote URL", &["clone", "remote", "repository", "repo", "git", "Git URL"]),
    ];
    items.extend(clone_hosts(settings).into_iter().map(|provider| {
        let (label, host) = host_name(provider);
        if provider != Provider::Github {
            return item(Source::Host(provider), &format!("{label} repository"), &format!("Clone from {host}"), &["clone", "git", label, host]);
        }
        let mut item = item(Source::Host(provider), "GitHub repository", "Clone GitHub owner/repo", &["clone", "remote", "repository", "repo", "git", "GitHub"]);
        item.setup = match github {
            None => Some("Provider status unavailable. Open Source Control settings and rescan.".into()),
            Some(Readiness { ready: true, .. }) => None,
            Some(Readiness { hint, .. }) => Some(hint.clone().unwrap_or_else(|| "Open Settings -> Source control & issues to configure this provider.".into())),
        };
        if item.setup.is_some() {
            item.terms.push("setup required");
        }
        item
    }));
    items
}

fn folded(text: &str) -> String {
    fold_latin(text).to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Rows whose title or keywords hold every typed word, best first: a title word that starts with it, then a title
/// holding it, then a keyword. An empty query keeps every row in order.
pub fn filter_sources(items: Vec<SourceItem>, query: &str) -> Vec<SourceItem> {
    let query = folded(query);
    let words: Vec<&str> = query.split_whitespace().collect();
    let mut ranked: Vec<(u8, SourceItem)> = items
        .into_iter()
        .filter_map(|item| {
            let title = folded(&item.title);
            let terms: Vec<String> = item.terms.iter().map(|term| folded(term)).collect();
            let starts = |word: &&str| title.split(' ').any(|title| title.starts_with(*word));
            let rank = if words.iter().all(starts) {
                0
            } else if words.iter().all(|word| title.contains(word)) {
                1
            } else if words.iter().all(|word| title.contains(word) || terms.iter().any(|term| term.contains(word))) {
                2
            } else {
                return None;
            };
            Some((rank, item))
        })
        .collect();
    ranked.sort_by_key(|(rank, _)| *rank);
    ranked.into_iter().map(|(_, item)| item).collect()
}

/// The next row that works from `current`, down or up and around, or the nearest end when none is highlighted.
pub fn move_highlight(enabled: &[bool], current: Option<usize>, down: bool) -> Option<usize> {
    let rows: Vec<usize> = enabled.iter().enumerate().filter_map(|(index, on)| on.then_some(index)).collect();
    let last = rows.len().checked_sub(1)?;
    let at = match (current.and_then(|current| rows.iter().position(|row| *row == current)), down) {
        (None, true) => 0,
        (None, false) => last,
        (Some(at), true) => (at + 1) % rows.len(),
        (Some(at), false) => at.checked_sub(1).unwrap_or(last),
    };
    Some(rows[at])
}

/// The Windows picker needs the root of an installed distribution, not an arbitrary UNC host.
pub fn wsl_root(platform: &str, distros: &[(String, bool)]) -> Option<String> {
    let (name, _) = distros.iter().find(|(_, is_default)| *is_default).or(distros.first())?;
    let is_name = name.trim() == name && !matches!(name.as_str(), "" | "." | "..") && !name.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|']);
    (is_windows(platform) && is_name).then(|| format!("\\\\wsl.localhost\\{name}\\"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAC: &str = "macos";
    const WINDOWS: &str = "windows";

    fn entries(names: &[&str]) -> Vec<BrowseEntry> {
        names.iter().map(|name| BrowseEntry { name: name.to_string(), full_path: format!("/h/{name}") }).collect()
    }

    fn names(entries: &[BrowseEntry]) -> Vec<&str> {
        entries.iter().map(|entry| entry.name.as_str()).collect()
    }

    #[test]
    fn a_query_browses_only_when_it_starts_like_a_path() {
        for (query, platform, browsing) in [("~/", MAC, true), ("/tmp", MAC, true), ("./src", MAC, true), ("projects", MAC, false), ("C:\\Users", MAC, false), ("C:\\Users", WINDOWS, true)] {
            assert_eq!(browse_path(query, platform).browsing, browsing, "{query} on {platform}");
        }
    }

    #[test]
    fn relative_paths_resolve_against_the_active_project() {
        assert_eq!(resolve_path("./app", Some("/Users/a/proj"), MAC), "/Users/a/proj/app");
        assert_eq!(resolve_path("../x/", Some("/Users/a/proj"), MAC), "/Users/a/x");
        assert_eq!(resolve_path("~/a/../b/", None, MAC), "~/b");
        // `~/..` is the home folder's parent, which the app resolves.
        assert_eq!(resolve_path("~/../x", None, MAC), "~/../x");
        assert_eq!(resolve_path("//tmp/a", None, MAC), "/tmp/a");
    }

    #[test]
    fn windows_paths_are_refused_off_windows() {
        assert!(is_unsupported_windows("C:\\code", MAC));
        assert!(!is_unsupported_windows("C:\\code", WINDOWS));
        assert!(!is_unsupported_windows("/code", MAC));
    }

    #[test]
    fn browsing_splits_the_query_into_its_folder_and_the_name_being_typed() {
        let browsed = |directory: &str, filter: &str, parent: Option<&str>| BrowsePath { browsing: true, directory: directory.into(), filter: filter.into(), parent: parent.map(String::from) };
        assert_eq!(browse_path("~/pro", MAC), browsed("~/", "pro", None));
        assert_eq!(browse_path("~/projects/", MAC), browsed("~/projects/", "", Some("~/")));
        assert_eq!(browse_path("D:", WINDOWS), browsed("D:\\", "", None));
    }

    #[test]
    fn the_root_has_no_parent_and_one_level_down_goes_back_to_it() {
        assert_eq!(parent_of("/"), None);
        assert_eq!(parent_of("/Users/").as_deref(), Some("/"));
        assert_eq!(parent_of("/Users/a/b/").as_deref(), Some("/Users/a/"));
        assert_eq!(browse_path("/", MAC).parent, None);
        assert_eq!(browse_path("/Users/a", MAC).parent.as_deref(), Some("/"));
    }

    #[test]
    fn add_project_starts_at_home_and_a_bare_setting_means_a_folder_under_it() {
        assert_eq!(initial_query(None), "~/");
        assert_eq!(initial_query(Some("Desktop/dev")), "~/Desktop/dev/");
        assert_eq!(initial_query(Some("/tmp")), "/tmp/");
    }

    #[test]
    fn a_pasted_shell_quoted_or_escaped_path_replaces_the_box() {
        assert_eq!(resolve_pasted("~/", "~/'/Users/a/My Folder'"), "/Users/a/My Folder");
        assert_eq!(resolve_pasted("~/", "~//Users/a\\ b"), "/Users/a b");
        assert_eq!(resolve_pasted("~/", "~/\"/Users/a \\\"b\\\"\""), "/Users/a \"b\"");
        assert_eq!(resolve_pasted("~/", "~/pr"), "~/pr");
        assert_eq!(resolve_pasted("~/p", "~/pr"), "~/pr");
    }

    #[test]
    fn a_picked_folder_whose_name_ends_in_whitespace_cannot_be_kept() {
        assert!(is_unrepresentable("/srv/demo /", MAC));
        assert!(!is_unrepresentable("/srv/demo", MAC));
        assert!(!is_unrepresentable("C:\\demo ", WINDOWS));
    }

    #[test]
    fn a_project_is_named_after_its_folder() {
        assert_eq!(project_title("/Users/a/demo/"), "demo");
        assert_eq!(project_title("C:\\code\\demo"), "demo");
        assert_eq!(project_title("\\\\host\\share"), "share");
    }

    #[test]
    fn matches_rank_exact_prefix_word_boundary_substring_then_fuzzy() {
        let listed = entries(&[".git", "app", "my-app", "apple", "Application", "zapp"]);
        let found = filter_folders(&listed, "app");
        assert_eq!(names(&found.visible), ["app", "apple", "Application", "my-app", "zapp"]);
        assert_eq!(found.exact.unwrap().name, "app");
        // Folders that start with a dot stay hidden until one is typed.
        assert_eq!(names(&filter_folders(&listed, "").visible), ["app", "my-app", "apple", "Application", "zapp"]);
        assert_eq!(names(&filter_folders(&listed, ".g").visible), [".git"]);
        assert!(score_name("a-long-pathway", "alp").unwrap() > 4000);
    }

    #[test]
    fn a_name_finder_stored_decomposed_matches_the_composed_text_typed() {
        let found = filter_folders(&entries(&["cafe\u{301}"]), "caf\u{e9}");
        assert_eq!(names(&found.visible), ["cafe\u{301}"]);
        assert_eq!(found.exact.unwrap().name, "cafe\u{301}");
    }

    #[test]
    fn tab_enters_a_single_match_and_extends_several_to_their_shared_start() {
        let tab = |listed: &[&str], query: &str| tab_completion(&entries(listed), query);
        assert_eq!(tab(&["projects"], "pro"), Some(("projects".into(), true)));
        assert_eq!(tab(&["project-a", "project-b", "other"], "pro"), Some(("project-".into(), false)));
        assert_eq!(tab(&["abc", "abd"], "ab"), None);
        assert_eq!(tab(&["other"], "x"), None);
        // A joined emoji is never cut in half.
        assert_eq!(tab(&["\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}x", "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F466}y"], ""), None);
    }

    #[test]
    fn folders_sort_in_reading_order_with_numbers_by_value() {
        let mut listed = entries(&["v10", "Zoo", "v2", "b", "a", "Ąb", "_x"]);
        sort_folders(&mut listed);
        assert_eq!(names(&listed), ["_x", "a", "Ąb", "b", "v2", "v10", "Zoo"]);
    }

    #[test]
    fn the_clone_folder_stays_listed_while_its_own_name_is_typed() {
        let pinned = filter_pinned_folders(&entries(&["demo", "docs"]), "demo", "demo", true);
        assert_eq!(names(&pinned.visible), ["demo", "docs"]);
        assert_eq!(pinned.exact.unwrap().name, "demo");
    }

    #[test]
    fn a_short_name_is_githubs_and_a_github_page_is_its_repository() {
        for (typed, url) in [
            ("octo/demo", "https://github.com/octo/demo.git"),
            (" octo/demo.git ", "https://github.com/octo/demo.git"),
            ("https://github.com/octo/demo/tree/main/src", "https://github.com/octo/demo"),
            ("git@github.com:octo/demo.git", "git@github.com:octo/demo.git"),
            ("file:///tmp/fixtures/demo.git", "file:///tmp/fixtures/demo.git"),
        ] {
            assert_eq!(pasted_clone_url(typed), url);
        }
    }

    #[test]
    fn the_clone_folder_is_the_repositorys_name() {
        for remote in ["https://github.com/octo/demo.git", "git@github.com:octo/demo.git", "file:///tmp/fixtures/demo.git", "/tmp/fixtures/demo.git"] {
            assert_eq!(clone_folder(remote), "demo");
        }
        assert_eq!(clone_folder("https://github.com"), "");
        assert_eq!(clone_folder("https://example.com:8443"), "");
    }

    #[test]
    fn entering_a_folder_keeps_the_clone_folder_at_the_end() {
        assert_eq!(clone_destination("~/", "demo"), "~/demo");
        assert_eq!(entered_destination("~/", "code", "demo", true), "~/code/demo");
        assert_eq!(entered_destination("~/", "demo", "demo", true), "~/demo/");
        assert_eq!(picked_destination("/Users/a/demo", "demo", true), "/Users/a/demo/");
        assert_eq!(picked_destination("/Users/a/code", "demo", true), "/Users/a/code/demo");
    }

    #[test]
    fn an_owner_alone_asks_for_the_repository_name() {
        let github = Source::Host(Provider::Github);
        assert_eq!(incomplete_owner(github, "octo/"), Some("Enter the full owner/repository name."));
        assert_eq!(incomplete_owner(github, "octo/demo"), None);
        assert_eq!(incomplete_owner(Source::Url, "octo/"), None);
    }

    #[test]
    fn folder_names_fold_accents_and_avoid_reserved_names() {
        let long = "a".repeat(70);
        for (name, folder) in [("My App!", "my-app"), ("Zażółć gęślą jaźń", "zazolc-gesla-jazn"), ("!!!", "project"), ("日本語", "project"), ("CON", "con-project"), (&long, &long[..64])] {
            assert_eq!(new_project_folder(name), folder);
        }
        assert_eq!(clone_destination("/Users/a/.agents/app/projects", &new_project_folder("My App")), "/Users/a/.agents/app/projects/my-app");
    }

    fn snapshot() -> Snapshot {
        Snapshot {
            path: "/tmp/x/demo".into(),
            remote_url: String::new(),
            repository: None,
            phase: Phase::Running,
            stage: Stage::Receiving,
            percent: Some(42),
            detail: Some("1.2 MiB | 600 KiB/s".into()),
            stalled: false,
            error: None,
            started_at: 0,
            ended_at: None,
        }
    }

    #[test]
    fn progress_is_the_stage_the_percent_and_gits_detail_unless_git_went_quiet() {
        assert_eq!(clone_progress(&snapshot()), "Receiving objects · 42% · 1.2 MiB | 600 KiB/s");
        assert_eq!(clone_progress(&Snapshot { stalled: true, ..snapshot() }), "Receiving objects · 42% · Stalled");
        assert_eq!(clone_progress(&Snapshot { stage: Stage::Connecting, percent: None, detail: None, ..snapshot() }), "Connecting");
    }

    #[test]
    fn a_clone_is_named_after_its_repository_else_its_folder() {
        assert_eq!(clone_name(&snapshot()), "demo");
        assert_eq!(clone_name(&Snapshot { repository: Some("octo/demo".into()), ..snapshot() }), "octo/demo");
    }

    #[test]
    fn a_session_waits_for_its_clone() {
        assert_eq!(clone_block(Some(Phase::Running)), Some("Cloning repository"));
        assert_eq!(clone_block(Some(Phase::Failed)), Some("Repository not cloned"));
        assert_eq!(clone_block(Some(Phase::Cancelled)), Some("Repository not cloned"));
        assert_eq!((clone_block(Some(Phase::Done)), clone_block(None)), (None, None));
    }

    #[test]
    fn github_is_off_until_gh_is_ready_with_the_reason_as_its_hint() {
        let unknown = source_items(None, None);
        assert_eq!(unknown.iter().map(|item| item.title.as_str()).collect::<Vec<_>>(), ["New project", "Local folder", "Git URL", "GitHub repository"]);
        assert_eq!(unknown[3].setup.as_deref(), Some("Provider status unavailable. Open Source Control settings and rescan."));
        let setup = |ready, hint: Option<&str>| source_items(Some(&Readiness { ready, hint: hint.map(String::from) }), None)[3].setup.clone();
        assert_eq!(setup(true, None), None);
        assert_eq!(setup(false, Some("Run `gh auth login` to authenticate GitHub CLI.")).as_deref(), Some("Run `gh auth login` to authenticate GitHub CLI."));
    }

    #[test]
    fn typing_filters_rows_by_title_and_keywords() {
        let ids = |query: &str| filter_sources(source_items(Some(&Readiness { ready: true, hint: None }), None), query).iter().map(|item| item.source.id()).collect::<Vec<_>>();
        assert_eq!(ids(""), ["new", "folder", "url", "github"]);
        assert_eq!(ids("clone"), ["url", "github"]);
        assert_eq!(ids("local"), ["folder"]);
        assert_eq!(ids("git init"), ["new"]);
        assert!(ids("zzz").is_empty());
    }

    #[test]
    fn arrows_skip_rows_that_are_off_and_wrap() {
        let rows = [true, true, true, false];
        assert_eq!(move_highlight(&rows, None, true), Some(0));
        assert_eq!(move_highlight(&rows, Some(0), true), Some(1));
        assert_eq!(move_highlight(&rows, Some(2), true), Some(0));
        assert_eq!(move_highlight(&rows, Some(0), false), Some(2));
        assert_eq!(move_highlight(&rows, None, false), Some(2));
        assert_eq!(move_highlight(&[false], None, true), None);
    }

    #[test]
    fn the_footer_names_the_platforms_file_manager() {
        assert_eq!([MAC, WINDOWS, "linux"].map(file_manager), ["Finder", "Explorer", "Files"]);
    }

    #[test]
    fn ghq_keeps_the_host_and_all_groups_and_falls_back_for_unsafe_names() {
        for remote in ["git@host.test:team/sub/repo.git", "ssh://git@host.test:222/team/sub/repo.git", "https://host.test/team/sub/repo.git?q=1"] {
            assert_eq!(clone_path(remote, true, None), "host.test/team/sub/repo");
            assert_eq!(clone_path(remote, false, None), "repo");
        }
        for remote in ["file:///tmp/repo.git", "https://host.test/%2e%2e/repo", "https://host.test/CON/repo", "https://host.test/team%5Cdir/repo"] {
            assert_eq!(clone_path(remote, true, None), "repo");
        }
    }

    #[test]
    fn a_host_takes_the_short_name_of_its_repositories() {
        assert_eq!(host_clone_url(Provider::Gitlab, "team/sub/repo").as_deref(), Some("https://gitlab.com/team/sub/repo.git"));
        assert_eq!(host_clone_url(Provider::AzureDevops, "org/project/repo").as_deref(), Some("https://dev.azure.com/org/project/_git/repo"));
        assert_eq!(host_clone_url(Provider::Forgejo, "a/b.git").as_deref(), Some("https://codeberg.org/a/b.git"));
        for raw in ["a", "a/b/c", "a/..", "a/b c", ""] {
            assert_eq!(host_clone_url(Provider::Bitbucket, raw), None);
        }
    }

    #[test]
    fn the_wsl_picker_starts_in_the_default_distribution() {
        let distros = [("Debian".to_string(), false), ("Ubuntu-24.04".to_string(), true)];
        assert_eq!(wsl_root("linux", &distros), None);
        assert_eq!(wsl_root(WINDOWS, &[]), None);
        assert_eq!(wsl_root(WINDOWS, &[("../outside".into(), true)]), None);
        let root = wsl_root(WINDOWS, &distros).unwrap();
        assert_eq!(root, "\\\\wsl.localhost\\Ubuntu-24.04\\");
        let folder = format!("{root}home\\dev\\repo");
        assert_eq!(resolve_path(&folder, None, WINDOWS), folder);
    }
}
