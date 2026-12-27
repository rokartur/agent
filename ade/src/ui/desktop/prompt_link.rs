//! Prompt links, after T3 Code's `packages/shared/src/promptLinks.ts` at 3f4e5a2: `agent://new?prompt=…` fills the draft
//! of a new session, `agent://threads/<id>?prompt=…` the draft of that session. A link never sends, never picks a
//! permission mode and never switches a branch: any web page can open one, so a person reads the prompt first.
//! T3 Code routes its links through its hosted app; Agent has none, so a link is the `agent://` address itself.

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use url::Url;
use url::form_urlencoded::{self, Serializer};

/// In UTF-16 units, as the web counts.
pub const MAX_PROMPT: usize = 8_000;

pub fn length(text: &str) -> usize {
    text.encode_utf16().count()
}

/// `8000` as `8,000`.
pub fn thousands(number: usize) -> String {
    let digits = number.to_string();
    let mut out = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repository {
    /// Lower case, as repository keys spell it.
    pub host: String,
    /// The repository's path below the host, as written in the link: `owner/name`.
    pub path: String,
    /// The repository's browser URL, which also clones it.
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PullRequest {
    pub repository: Repository,
    pub number: u64,
    pub url: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LinkedPrompt {
    pub text: String,
    pub hidden_characters: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NewThreadLink {
    New { prompt: LinkedPrompt, repository: Option<Repository>, provider: Option<String>, model: Option<String> },
    PullRequest { pull_request: PullRequest, prompt: Option<LinkedPrompt> },
}

impl NewThreadLink {
    pub fn prompt(&self) -> Option<&LinkedPrompt> {
        match self {
            NewThreadLink::New { prompt, .. } => Some(prompt),
            NewThreadLink::PullRequest { prompt, .. } => prompt.as_ref(),
        }
    }
}

/// Hidden characters let models read instructions invisible to the person reviewing the prompt: controls (but tab and
/// line feed), soft hyphen, fillers, bidi marks and overrides, zero-width characters, variation selectors, the byte order
/// mark, shorthand and musical format controls, and the tag block. T3 Code's set, as code point ranges.
const HIDDEN: [(u32, u32); 22] = [
    (0x0000, 0x0008),
    (0x000b, 0x000c),
    (0x000e, 0x001f),
    (0x007f, 0x009f),
    (0x00ad, 0x00ad),
    (0x034f, 0x034f),
    (0x061c, 0x061c),
    (0x115f, 0x1160),
    (0x17b4, 0x17b5),
    (0x180b, 0x180f),
    (0x200b, 0x200c),
    (0x200e, 0x200f),
    (0x202a, 0x202e),
    (0x2060, 0x206f),
    (0x3164, 0x3164),
    (0xfe00, 0xfe0d),
    (0xfeff, 0xfeff),
    (0xffa0, 0xffa0),
    (0xfff0, 0xfffb),
    (0x1bca0, 0x1bca3),
    (0x1d173, 0x1d17a),
    (0xe0000, 0xe0fff),
];
const JOINER: char = '\u{200d}';

fn is_hidden(char: char) -> bool {
    HIDDEN.iter().any(|(first, last)| (*first..=*last).contains(&u32::from(char)))
}

/// A script as its approval shows it: a character a reader cannot see is written as its code.
pub fn visible_script(script: &str) -> String {
    let mut out = String::with_capacity(script.len());
    for char in script.chars() {
        if is_hidden(char) || [JOINER, '\r', '\u{2028}', '\u{2029}'].contains(&char) {
            out.push_str(&format!("\\u{{{:04x}}}", u32::from(char)));
        } else {
            out.push(char);
        }
    }
    out
}

fn is_emoji_part(char: Option<&char>) -> bool {
    char.is_some_and(|char| matches!(u32::from(*char), 0x1f000..=0x1faff | 0x2190..=0x2bff | 0xfe0f))
}

/// `/name` at the start of a message, with a space or nothing after it.
fn is_slash_command(body: &str) -> bool {
    let Some(rest) = body.strip_prefix('/') else { return false };
    let name = rest.find(|char: char| char.is_whitespace() || char == '/').unwrap_or(rest.len());
    name > 0 && !rest[name..].starts_with('/')
}

/// A message's text as the composer sends it: no leading blank lines, no trailing space, a single line trimmed.
pub fn trim_message_text(text: &str) -> &str {
    let blank = &text[..text.len() - text.trim_start().len()];
    let trimmed = text[blank.rfind('\n').map_or(0, |at| at + 1)..].trim_end();
    let body = trimmed.trim_start();
    if trimmed.contains('\n') && !is_slash_command(body) { trimmed } else { body }
}

/// The prompt a person can read in full: line ends as `\n`, invisible characters removed and counted.
pub fn sanitize(raw: &str) -> LinkedPrompt {
    let lines = raw.replace("\r\n", "\n").replace(['\r', '\u{2028}', '\u{2029}'], "\n");
    let visible: Vec<char> = lines.chars().filter(|char| !is_hidden(*char)).collect();
    // A joiner stays only inside an emoji sequence, where it draws one glyph.
    let joins = |index: usize| is_emoji_part(index.checked_sub(1).and_then(|before| visible.get(before))) && is_emoji_part(visible.get(index + 1));
    let kept: String = visible.iter().enumerate().filter(|(index, char)| **char != JOINER || joins(*index)).map(|(_, char)| char).collect();
    LinkedPrompt { text: trim_message_text(&kept).to_string(), hidden_characters: lines.chars().count() - kept.chars().count() }
}

/// The hosts whose repositories a link may name: the public hosts Agent's source control views read.
pub const KNOWN_HOSTS: [&str; 4] = ["github.com", "gitlab.com", "bitbucket.org", "codeberg.org"];
/// `owner/name` and `owner/name/123` (or `#123`) are short for GitHub.
const SHORT_FORM_HOST: &str = "github.com";

fn is_owner(owner: &str) -> bool {
    owner.len() <= 39 && owner.starts_with(|char: char| char.is_ascii_alphanumeric()) && owner.chars().all(|char| char.is_ascii_alphanumeric() || char == '-')
}

fn is_name(name: &str) -> bool {
    (1..=100).contains(&name.len()) && name.chars().all(|char| char.is_ascii_alphanumeric() || "._-".contains(char)) && !name.chars().all(|char| char == '.')
}

fn without_git(name: &str) -> &str {
    let cut = name.len().saturating_sub(4);
    if name.get(cut..).is_some_and(|end| end.eq_ignore_ascii_case(".git")) { &name[..cut] } else { name }
}

fn short_form_url(owner: &str, name: &str) -> Option<String> {
    let name = without_git(name);
    (is_owner(owner) && is_name(name)).then(|| format!("https://{SHORT_FORM_HOST}/{owner}/{name}"))
}

/// The number of the pull request whose page is at `path` below the repository; each host calls it otherwise.
fn pull_number<'a>(host: &str, path: &'a str) -> Option<&'a str> {
    let folder = match host {
        "github.com" => "pull/",
        "gitlab.com" => "-/merge_requests/",
        "bitbucket.org" => "pull-requests/",
        "codeberg.org" => "pulls/",
        _ => return None,
    };
    path.strip_prefix(folder).filter(|number| !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit()))
}

/// The host and the parts of the path of a plain https address.
fn https(value: &str) -> Option<(Url, String, Vec<String>)> {
    let url = Url::parse(value).ok()?;
    if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() || url.port().is_some() {
        return None;
    }
    let host = url.host_str()?.to_lowercase();
    let host = if host == "www.github.com" { "github.com".into() } else { host };
    let parts = url.path().trim_matches('/').split('/').map(str::to_string).collect();
    Some((url, host, parts))
}

/// The repository a full URL names, on a host in `hosts`; None for any other host or a page that is not a repository.
pub fn read_repository_url(value: &str, hosts: &[&str]) -> Option<Repository> {
    let (url, host, parts) = https(value)?;
    if url.query().is_some_and(|query| !query.is_empty()) || url.fragment().is_some_and(|hash| !hash.is_empty()) || !hosts.contains(&host.as_str()) {
        return None;
    }
    repository_at(&host, &parts)
}

fn repository_at(host: &str, parts: &[String]) -> Option<Repository> {
    // GitLab nests groups; every other known host has exactly an owner and a name.
    if parts.len() < 2 || (parts.len() > 2 && host != "gitlab.com") || parts.iter().any(|part| part == "-") {
        return None;
    }
    let (name, owners) = parts.split_last()?;
    let name = without_git(name);
    if !is_name(name) || !owners.iter().all(|part| is_name(part)) {
        return None;
    }
    let path = format!("{}/{name}", owners.join("/"));
    Some(Repository { host: host.into(), url: format!("https://{host}/{path}"), path })
}

/// The pull request a full URL names, on a host in `hosts`.
pub fn read_pull_request_url(value: &str, hosts: &[&str]) -> Option<PullRequest> {
    let (_, host, parts) = https(value)?;
    if !hosts.contains(&host.as_str()) {
        return None;
    }
    let (cut, page) = (2..parts.len()).map(|cut| (cut, parts[cut..].join("/"))).find(|(_, page)| pull_number(&host, page).is_some())?;
    // The largest whole number the web holds exactly.
    let number = pull_number(&host, &page)?.parse::<u64>().ok().filter(|number| (1..=(1 << 53) - 1).contains(number))?;
    let repository = repository_at(&host, &parts[..cut])?;
    Some(PullRequest { url: format!("{}/{page}", repository.url), repository, number })
}

fn read_repository(value: &str, hosts: &[&str]) -> Option<Repository> {
    let value = value.trim();
    match value.split_once('/') {
        Some((owner, name)) if !owner.is_empty() && !name.is_empty() && !owner.contains(|char: char| char == ':' || char.is_whitespace()) && !name.contains(|char: char| char == '/' || char.is_whitespace()) => {
            read_repository_url(&short_form_url(owner, name)?, hosts)
        }
        _ => read_repository_url(value, hosts),
    }
}

/// `owner/name/123` or `owner/name#123`.
fn short_pull_request(value: &str) -> Option<(&str, &str, &str)> {
    let digits = value.len() - value.trim_end_matches(|char: char| char.is_ascii_digit()).len();
    let (before, number) = value.split_at(value.len() - digits);
    let (owner, name) = before.strip_suffix(['/', '#'])?.split_once('/')?;
    let plain = |text: &str, more: &str| !text.is_empty() && !text.contains(|char: char| char == '/' || char == '#' || char.is_whitespace() || more.contains(char));
    (digits > 0 && plain(owner, ":") && plain(name, "")).then_some((owner, name, number))
}

fn read_pull_request(value: &str, hosts: &[&str]) -> Option<PullRequest> {
    let value = value.trim();
    match short_pull_request(value) {
        Some((owner, name, number)) => read_pull_request_url(&format!("{}/pull/{number}", short_form_url(owner, name)?), hosts),
        None => read_pull_request_url(value, hosts),
    }
}

/// Why a link did not open, said so that the person knows nothing was changed.
fn too_long() -> String {
    format!("This prompt is longer than {} characters, so Agent did not open it.", thousands(MAX_PROMPT))
}
const ONLY_HIDDEN: &str = "This prompt had only hidden characters, so it may be malicious. Agent did not open it.";
const UNREADABLE_PULL_REQUEST: &str = "This link names a pull request Agent cannot read.";
const MISSING_PROMPT: &str = "This link has no prompt.";
const UNREADABLE_REPOSITORY: &str = "This link names a repository Agent cannot read.";

/// The first value of `key` in a query, `?a=b` or `a=b`.
fn param(search: &str, key: &str) -> Option<String> {
    form_urlencoded::parse(search.strip_prefix('?').unwrap_or(search).as_bytes()).find(|(name, _)| name == key).map(|(_, value)| value.into_owned())
}

/// The prompt a link's query carries, if any.
pub fn parse_prompt(search: &str) -> Result<Option<LinkedPrompt>, String> {
    let Some(raw) = param(search, "prompt") else { return Ok(None) };
    if length(&raw) > MAX_PROMPT {
        return Err(too_long());
    }
    let prompt = sanitize(&raw);
    if prompt.text.is_empty() && prompt.hidden_characters > 0 {
        return Err(ONLY_HIDDEN.into());
    }
    Ok((!prompt.text.is_empty()).then_some(prompt))
}

/// What an `agent://new` link asks for, from its query.
pub fn parse_new_thread_link(search: &str) -> Result<NewThreadLink, String> {
    let prompt = parse_prompt(search)?;
    if let Some(pr) = param(search, "pr") {
        let pull_request = read_pull_request(&pr, &KNOWN_HOSTS).ok_or(UNREADABLE_PULL_REQUEST)?;
        return Ok(NewThreadLink::PullRequest { pull_request, prompt });
    }
    let prompt = prompt.ok_or(MISSING_PROMPT)?;
    let repository = param(search, "repo").map(|repo| read_repository(&repo, &KNOWN_HOSTS).ok_or(UNREADABLE_REPOSITORY)).transpose()?;
    let optional = |key| param(search, key).map(|value| value.trim().to_string()).filter(|value| !value.is_empty());
    Ok(NewThreadLink::New { prompt, repository, provider: optional("provider").map(|name| name.to_lowercase()), model: optional("model") })
}

/// How a link names its repository to the person opening it: the host too, unless GitHub.
pub fn repository_name(repository: &Repository) -> String {
    if repository.host == SHORT_FORM_HOST { repository.path.clone() } else { format!("{}/{}", repository.host, repository.path) }
}

/// A saved key's name, private file path and instructions belong to its originating session: the whole chip goes before
/// the text is put in a link, on every route. The chip is ``NAME (saved in `…/secrets/files/<32 hex>`; read it inside
/// commands and never print it)``.
fn shared_prompt(text: &str) -> String {
    const OPEN: &str = " (saved in `";
    const CLOSE: &str = "`; read it inside commands and never print it)";
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    let lower = text.to_ascii_lowercase();
    while let Some(open) = lower[text.len() - rest.len()..].find(OPEN) {
        let inside = &rest[open + OPEN.len()..];
        let end = inside.find('`').unwrap_or(inside.len());
        let (path, after) = inside.split_at(end);
        let word = |char: char| char.is_ascii_alphanumeric() || char == '_';
        let start = rest[..open].rfind(|char| !word(char)).map_or(0, |at| at + rest[at..].chars().next().map_or(1, char::len_utf8));
        let name = &rest[start..open];
        let named = (1..=64).contains(&name.len()) && !name.starts_with(|char: char| char.is_ascii_digit());
        let closed = after.get(..CLOSE.len()).is_some_and(|close| close.eq_ignore_ascii_case(CLOSE));
        if named && closed && is_secret_file(path) {
            out.push_str(&rest[..start]);
            rest = &after[CLOSE.len()..];
        } else {
            out.push_str(&rest[..open + OPEN.len()]);
            rest = inside;
        }
    }
    out + rest
}

fn is_secret_file(path: &str) -> bool {
    let parts: Vec<&str> = path.rsplitn(4, ['/', '\\']).collect();
    let [file, files, secrets, root] = parts[..] else { return false };
    let hex = file.len() == 32 && file.bytes().all(|byte| byte.is_ascii_hexdigit());
    hex && files.eq_ignore_ascii_case("files") && secrets.eq_ignore_ascii_case("secrets") && !root.is_empty() && !path.contains(['\r', '\n'])
}

/// Where a copied link should open, when it says so.
#[derive(Clone, Debug, Default)]
pub struct LinkContext {
    pub repository: Option<Repository>,
    pub provider: Option<String>,
    pub model: Option<String>,
}

/// An `agent://new` link carrying `prompt`, and where it should open when given.
pub fn build_new_thread_link(prompt: &str, context: &LinkContext) -> String {
    let mut query = Serializer::new(String::new());
    query.append_pair("prompt", &shared_prompt(prompt));
    if let Some(repository) = &context.repository {
        query.append_pair("repo", if repository.host == SHORT_FORM_HOST { &repository.path } else { &repository.url });
    }
    if let Some(provider) = &context.provider {
        query.append_pair("provider", provider);
        if let Some(model) = &context.model {
            query.append_pair("model", model);
        }
    }
    format!("agent://new?{}", query.finish())
}

/// What `encodeURIComponent` leaves as it is.
const COMPONENT: &AsciiSet = &NON_ALPHANUMERIC.remove(b'-').remove(b'_').remove(b'.').remove(b'!').remove(b'~').remove(b'*').remove(b'\'').remove(b'(').remove(b')');

/// The link that opens session `id` from anywhere on this computer: the chip link "Copy thread reference" copies.
pub fn build_thread_link(id: &str, prompt: Option<&str>) -> String {
    let link = format!("agent://threads/{}", utf8_percent_encode(id, COMPONENT));
    match prompt.map(shared_prompt).filter(|prompt| !prompt.is_empty()) {
        Some(prompt) => format!("{link}?{}", Serializer::new(String::new()).append_pair("prompt", &prompt).finish()),
        None => link,
    }
}

/// A shareable link to `prompt`, or None when the prompt cannot fit in one or is empty once cleaned.
pub fn prompt_link_for(prompt: &str, context: &LinkContext) -> Option<String> {
    let shared = shared_prompt(prompt);
    let trimmed = trim_message_text(&shared);
    if length(trimmed) > MAX_PROMPT || sanitize(trimmed).text.is_empty() {
        return None;
    }
    Some(build_new_thread_link(trimmed, context))
}

/// What an `agent://` link asks the window for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppLink {
    New { search: String },
    Thread { session: String, search: String },
    Pair { url: String },
}

/// Reads an `agent://` link. None for anything else, for a host the window does not know and for a path with more to it
/// than the link kinds have: a malformed link opens nothing.
pub fn parse_app_link(value: &str) -> Option<AppLink> {
    let url = Url::parse(value.trim()).ok()?;
    let hash = url.fragment().is_some_and(|hash| !hash.is_empty());
    if url.scheme() != "agent" || !url.username().is_empty() || url.password().is_some() || url.port().is_some() || hash {
        return None;
    }
    let search = url.query().filter(|query| !query.is_empty()).map(|query| format!("?{query}")).unwrap_or_default();
    let bare = matches!(url.path(), "" | "/");
    match url.host_str()? {
        "new" => bare.then_some(AppLink::New { search }),
        "threads" => {
            let path = url.path().strip_prefix('/')?;
            let path = path.strip_suffix('/').unwrap_or(path);
            if path.is_empty() || path.contains('/') {
                return None;
            }
            Some(AppLink::Thread { session: decode_component(path)?, search })
        }
        "pair" => {
            let pairing = param(&search, "url").map(|url| url.trim().to_string()).filter(|url| !url.is_empty())?;
            bare.then_some(AppLink::Pair { url: pairing })
        }
        _ => None,
    }
}

/// `decodeURIComponent`; None where that throws.
fn decode_component(text: &str) -> Option<String> {
    let whole = text.split('%').skip(1).all(|part| part.as_bytes().get(..2).is_some_and(|hex| hex.iter().all(u8::is_ascii_hexdigit)));
    whole.then(|| percent_decode_str(text).decode_utf8().ok().map(|text| text.into_owned())).flatten()
}

/// The machine a pairing link names, with its scheme, so a plain HTTP backend is not mistaken for HTTPS.
pub fn pairing_origin(pairing: &str) -> Option<String> {
    let url = Url::parse(pairing).ok()?;
    matches!(url.scheme(), "https" | "http").then(|| url.origin().ascii_serialization())
}

/// The one-time code a pairing link carries as T3 Code's does, `#token=` or `?token=`; None when it has none.
pub fn pairing_code(pairing: &str) -> Option<String> {
    let url = Url::parse(pairing).ok()?;
    let token = |part: Option<&str>| param(part?, "token").map(|token| token.trim().to_string()).filter(|token| !token.is_empty());
    token(url.fragment()).or_else(|| token(url.query()))
}

/// The link that pairs another computer's Agent with the one at `address`, by a code made there.
pub fn pairing_link(address: &str, code: &str) -> String {
    let url = format!("{address}/pair#token={}", code.replace('-', ""));
    format!("agent://pair?{}", Serializer::new(String::new()).append_pair("url", &url).finish())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query(params: &[(&str, &str)]) -> String {
        format!("?{}", Serializer::new(String::new()).extend_pairs(params).finish())
    }

    fn prompt(text: &str, hidden_characters: usize) -> LinkedPrompt {
        LinkedPrompt { text: text.into(), hidden_characters }
    }

    fn github() -> Repository {
        Repository { host: "github.com".into(), path: "rokartur/agent".into(), url: "https://github.com/rokartur/agent".into() }
    }

    #[test]
    fn a_linked_prompt_keeps_what_a_person_can_read_and_counts_what_they_cannot() {
        assert_eq!(sanitize("fix\u{200b} the\u{200e} build\u{feff}"), prompt("fix the build", 3));
        // Tag characters spell instructions no font draws.
        assert_eq!(sanitize("hi\u{e0041}\u{e0042}"), prompt("hi", 2));
        assert_eq!(sanitize("a\r\nb\rc\u{2028}d"), prompt("a\nb\nc\nd", 0));
        let family = "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}";
        assert_eq!(sanitize(family), prompt(family, 0));
        assert_eq!(sanitize("a\u{200d}b"), prompt("ab", 1));
    }

    #[test]
    fn it_is_trimmed_as_a_sent_message_is() {
        assert_eq!(trim_message_text("\n\n  one line  "), "one line");
        assert_eq!(trim_message_text("  first\nsecond  "), "  first\nsecond");
        assert_eq!(trim_message_text("  /plan\nnow"), "/plan\nnow");
    }

    #[test]
    fn a_script_shows_what_a_reader_cannot_see() {
        assert_eq!(visible_script("ls\u{200b}\r\n\u{e0041}"), "ls\\u{200b}\\u{000d}\n\\u{e0041}");
    }

    #[test]
    fn a_new_link_carries_a_prompt_and_a_provider_and_model_when_named() {
        let link = parse_new_thread_link(&query(&[("prompt", "fix it"), ("provider", " Codex "), ("model", " gpt-5 ")]));
        assert_eq!(link, Ok(NewThreadLink::New { prompt: prompt("fix it", 0), repository: None, provider: Some("codex".into()), model: Some("gpt-5".into()) }));
        let repository = |repo: &str| match parse_new_thread_link(&query(&[("prompt", "p"), ("repo", repo)])) {
            Ok(NewThreadLink::New { repository, .. }) => repository.unwrap(),
            other => panic!("{other:?}"),
        };
        assert_eq!(repository("rokartur/agent.git"), github());
        assert_eq!(repository("https://gitlab.com/group/sub/project").path, "group/sub/project");
    }

    #[test]
    fn a_new_link_names_a_pull_request_with_or_without_a_prompt() {
        let pull_request = PullRequest { number: 635, url: "https://github.com/rokartur/agent/pull/635".into(), repository: github() };
        assert_eq!(parse_new_thread_link(&query(&[("pr", "rokartur/agent#635")])), Ok(NewThreadLink::PullRequest { pull_request, prompt: None }));
        assert!(parse_new_thread_link(&query(&[("pr", "rokartur/agent/635"), ("prompt", "review")])).is_ok());
        assert!(parse_new_thread_link(&query(&[("pr", "https://gitlab.com/g/p/-/merge_requests/7")])).is_ok());
    }

    #[test]
    fn a_new_link_is_refused_with_the_reason_when_it_cannot_be_read() {
        let refused = |params: &[(&str, &str)]| parse_new_thread_link(&query(params)).err().unwrap_or_else(|| "opened".into());
        assert_eq!(refused(&[]), MISSING_PROMPT);
        assert_eq!(refused(&[("prompt", "   ")]), MISSING_PROMPT);
        assert_eq!(refused(&[("prompt", &"x".repeat(MAX_PROMPT + 1))]), "This prompt is longer than 8,000 characters, so Agent did not open it.");
        assert_eq!(refused(&[("prompt", &"x".repeat(MAX_PROMPT))]), "opened");
        assert_eq!(refused(&[("prompt", "\u{200b}\u{200b}")]), ONLY_HIDDEN);
        // The first is a host Agent's source control views do not read.
        for repo in ["https://git.example.com/a/b", "http://github.com/a/b", "https://user:pw@github.com/a/b", "../etc"] {
            assert_eq!(refused(&[("prompt", "p"), ("repo", repo)]), UNREADABLE_REPOSITORY, "{repo}");
        }
        for pr in ["https://git.example.com/a/b/pull/1", "rokartur/agent#0"] {
            assert_eq!(refused(&[("pr", pr)]), UNREADABLE_PULL_REQUEST, "{pr}");
        }
    }

    #[test]
    fn a_repository_is_its_host_and_path_nothing_deeper() {
        let read = |url: &str| read_repository_url(url, &KNOWN_HOSTS);
        assert_eq!(read("https://www.github.com/a/b/").unwrap().url, "https://github.com/a/b");
        for url in ["https://github.com/a/b/issues/1", "https://github.com/a", "https://github.com/a/b?tab=readme", "https://github.com:8443/a/b", "https://github.com/a/.."] {
            assert_eq!(read(url), None, "{url}");
        }
        assert_eq!(read_repository_url("https://git.example.com/a/b", &["git.example.com"]).unwrap().host, "git.example.com");
        let named = |host: &str| repository_name(&Repository { host: host.into(), path: "a/b".into(), url: String::new() });
        assert_eq!([named("github.com"), named("gitlab.com")], ["a/b", "gitlab.com/a/b"]);
    }

    #[test]
    fn a_pull_request_is_read_by_each_hosts_own_page_path() {
        let read = |url: &str| read_pull_request_url(url, &KNOWN_HOSTS).map(|found| found.number);
        assert_eq!(read("https://github.com/a/b/pull/12"), Some(12));
        assert_eq!(read("https://bitbucket.org/a/b/pull-requests/3"), Some(3));
        assert_eq!(read("https://codeberg.org/a/b/pulls/4"), Some(4));
        assert_eq!(read("https://github.com/a/b/issues/12"), None);
        assert_eq!(read("https://github.com/a/b/pull/12/files"), None);
    }

    #[test]
    fn a_link_the_window_builds_round_trips_its_prompt_and_context() {
        let context = LinkContext { repository: Some(github()), provider: Some("codex".into()), model: Some("gpt-5".into()) };
        let link = build_new_thread_link("fix & ship\nnow", &context);
        assert_eq!(link, "agent://new?prompt=fix+%26+ship%0Anow&repo=rokartur%2Fagent&provider=codex&model=gpt-5");
        let Some(AppLink::New { search }) = parse_app_link(&link) else { panic!() };
        assert_eq!(parse_new_thread_link(&search), Ok(NewThreadLink::New { prompt: prompt("fix & ship\nnow", 0), repository: context.repository, provider: context.provider, model: context.model }));
        // A model only with its provider, and another host's repository in full.
        let gitlab = Repository { host: "gitlab.com".into(), path: "g/p".into(), url: "https://gitlab.com/g/p".into() };
        let context = LinkContext { repository: Some(gitlab), provider: None, model: Some("m".into()) };
        assert_eq!(build_new_thread_link("p", &context), "agent://new?prompt=p&repo=https%3A%2F%2Fgitlab.com%2Fg%2Fp");
    }

    #[test]
    fn no_link_is_made_for_a_prompt_that_is_empty_or_too_long() {
        let link = |text: &str| prompt_link_for(text, &LinkContext::default());
        assert_eq!(link("  hi  ").as_deref(), Some("agent://new?prompt=hi"));
        assert_eq!([link("   "), link("\u{200b}"), link(&"x".repeat(MAX_PROMPT + 1))], [None, None, None]);
    }

    #[test]
    fn a_link_opens_a_session_by_its_id() {
        assert_eq!(build_thread_link("01J/a b", None), "agent://threads/01J%2Fa%20b");
        let link = parse_app_link(&build_thread_link("01J/a b", Some("continue")));
        assert_eq!(link, Some(AppLink::Thread { session: "01J/a b".into(), search: "?prompt=continue".into() }));
        assert_eq!(parse_prompt("?prompt=continue"), Ok(Some(prompt("continue", 0))));
        assert_eq!(parse_prompt(""), Ok(None));
    }

    #[test]
    fn an_agent_link_is_one_of_the_three_kinds_the_window_opens() {
        let new = Some(AppLink::New { search: "?prompt=hi".into() });
        assert_eq!(parse_app_link("agent://new?prompt=hi"), new);
        assert_eq!(parse_app_link("  agent://new/?prompt=hi "), new);
        assert_eq!(parse_app_link("AGENT://threads/abc"), Some(AppLink::Thread { session: "abc".into(), search: String::new() }));
        assert_eq!(parse_app_link("agent://pair?url=https%3A%2F%2Fstudio.tail.ts.net%2Fpair%23token"), Some(AppLink::Pair { url: "https://studio.tail.ts.net/pair#token".into() }));
        for link in [
            "",
            "not a link",
            "https://example.com/new?prompt=hi",
            "agent://settings",
            "agent://newer?prompt=hi",
            "agent://new/extra?prompt=hi",
            "agent://threads",
            "agent://threads/",
            "agent://threads/a/b",
            "agent://threads/%E0%A4%A",
            "agent://pair",
            "agent://pair?url=",
            "agent://pair/x?url=https://a",
            "agent://user@new?prompt=hi",
            "agent://new:80?prompt=hi",
            "agent://new?prompt=hi#frag",
            "t3code://new?prompt=hi",
        ] {
            assert_eq!(parse_app_link(link), None, "{link}");
        }
    }

    #[test]
    fn a_pairing_link_shows_its_machine_with_the_scheme() {
        assert_eq!(pairing_origin("http://192.168.1.4:3773/pair#t").as_deref(), Some("http://192.168.1.4:3773"));
        assert_eq!(pairing_origin("https://studio.tail.ts.net/pair").as_deref(), Some("https://studio.tail.ts.net"));
        assert_eq!([pairing_origin("ssh://studio"), pairing_origin("nope")], [None, None]);
    }

    #[test]
    fn saved_key_references_never_leave_through_prompt_links() {
        let chip = |root: &str| format!("TEST_TOKEN (saved in `{root}0123456789abcdef0123456789abcdef`; read it inside commands and never print it)");
        let (unix, windows) = (chip("/tmp/example/secrets/files/"), chip("C:\\User data\\secrets\\files\\"));
        let link = |text: &str| prompt_link_for(text, &LinkContext::default());
        assert_eq!(link(&unix), None);
        assert_eq!(link(&format!("{unix} Run {windows}")).as_deref(), Some("agent://new?prompt=Run"));
        let local = LinkContext { provider: Some("local".into()), ..LinkContext::default() };
        assert_eq!(build_new_thread_link(&format!("Check {unix}"), &local), "agent://new?prompt=Check+&provider=local");
        assert_eq!(build_thread_link("abc", Some(&windows)), "agent://threads/abc");
        assert_eq!(link("read secrets/files/README").as_deref(), Some("agent://new?prompt=read+secrets%2Ffiles%2FREADME"));
        // Not a chip: it stays as written.
        assert_eq!(shared_prompt("żółw (saved in `notes`)"), "żółw (saved in `notes`)");
    }
}
