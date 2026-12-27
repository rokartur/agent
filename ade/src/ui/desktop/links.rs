//! What a link opens (an `agent://` one, or a web page when Agent is the default browser), after T3 Code's
//! `NewThreadLinkView.tsx`, `ThreadLinkPrompt.tsx` and `DesktopWebLinkCoordinator.tsx` at 3f4e5a2. A link only ever opens
//! a session and fills its draft: nothing here sends, picks a permission mode or switches a branch.
//!
//! The decisions are functions over what the window knows (its sessions, its projects and their remotes), so the tests
//! drive them without a window. `Desktop` carries them out.

use ade_host::forge::host::Remote;
use url::{Host, Url};

use super::prompt_link::{self, AppLink, LinkedPrompt, NewThreadLink, PullRequest, Repository, parse_app_link, parse_new_thread_link, parse_prompt};

/// T3 Code's titles for a link that opened nothing.
pub const LINK_FAILED: &str = "Could not open the link";
pub const PROMPT_FAILED: &str = "Could not open the linked prompt";

pub const MALFORMED_LINK: &str = "This is not a link Agent can open. Nothing was changed: your draft and the open session are as they were.";
const NOT_HERE: &str = "This link names a session that is not on this computer. Nothing was changed: your draft and the open session are as they were.";

/// A session of the window, as far as a link needs it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkSession {
    pub id: String,
    pub project: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkProject {
    pub name: String,
    pub path: String,
}

/// What the window knows, asked only when a link needs it.
pub trait World {
    fn sessions(&self) -> &[LinkSession];
    /// The project of the session in front, tried first when several projects share a repository.
    fn current_project(&self) -> Option<&str>;
    fn projects(&self) -> impl Future<Output = Result<Vec<LinkProject>, String>> + Send;
    /// The repository a project's checkout pushes to; None without one.
    fn remote_of(&self, project: &str) -> impl Future<Output = Result<Option<Remote>, String>> + Send;
    /// The numbers of the pull requests linked to a session.
    fn pull_requests_of(&self, session: &str) -> impl Future<Output = Result<Vec<u64>, String>> + Send;
}

/// A link, read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReadLink {
    /// Said to the person; the link opened nothing.
    Problem {
        title: &'static str,
        message: String,
    },
    New(NewThreadLink),
    Thread {
        session: String,
        prompt: Option<LinkedPrompt>,
        prompt_problem: Option<String>,
    },
    Pair(String),
    /// A web page, or a file by its `file:` URL, which the system handed to its default browser.
    Web {
        url: String,
        pull_request: Option<WebPullRequest>,
    },
}

/// A pull request as the address of its page names it. Any host is read: only a connected project's remote can match it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebPullRequest {
    pub host: String,
    pub path: String,
    pub number: u64,
}

fn read_web_pull_request(url: &Url) -> Option<WebPullRequest> {
    let parts: Vec<&str> = url.path().strip_prefix('/')?.split('/').collect();
    // The first folder that is one, with a repository before it.
    for at in 1..parts.len() {
        let (folder, more) = match parts[at] {
            "pull" | "pulls" | "pull-requests" | "pullrequest" => (at, 1),
            "-" if parts.get(at + 1) == Some(&"merge_requests") => (at, 2),
            _ => continue,
        };
        let Some(number) = parts.get(folder + more).filter(|number| !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit())) else { continue };
        let path = parts[..folder].join("/");
        if path.is_empty() {
            continue;
        }
        let host = url.host_str()?;
        // Azure's `_git` is not part of a remote's path.
        return Some(WebPullRequest { host: host.strip_prefix("www.").unwrap_or(host).into(), path: path.replacen("_git/", "", 1), number: number.parse().ok()? });
    }
    None
}

fn read_web_link(raw: &str) -> Option<ReadLink> {
    let url = Url::parse(raw).ok()?;
    let pull_request = match url.scheme() {
        "file" => None,
        "http" | "https" => read_web_pull_request(&url),
        _ => return None,
    };
    Some(ReadLink::Web { url: raw.into(), pull_request })
}

pub fn read_link(raw: &str, sessions: &[LinkSession]) -> ReadLink {
    if let Some(web) = read_web_link(raw) {
        return web;
    }
    let problem = |message: String| ReadLink::Problem { title: LINK_FAILED, message };
    match parse_app_link(raw) {
        None => problem(MALFORMED_LINK.into()),
        Some(AppLink::Pair { url }) => ReadLink::Pair(url),
        Some(AppLink::New { search }) => match parse_new_thread_link(&search) {
            Ok(link) => ReadLink::New(link),
            Err(error) => problem(format!("{error} Nothing was changed.")),
        },
        Some(AppLink::Thread { session, .. }) if !sessions.iter().any(|known| known.id == session) => problem(NOT_HERE.into()),
        Some(AppLink::Thread { session, search }) => match parse_prompt(&search) {
            Ok(prompt) => ReadLink::Thread { session, prompt, prompt_problem: None },
            Err(error) => ReadLink::Thread { session, prompt: None, prompt_problem: Some(format!("{error} The session's draft is as it was.")) },
        },
    }
}

/// What a new-session link leads to; each is one of T3 Code's branches.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    /// A session already works on the link's pull request: open it.
    Session(String),
    /// The link names no repository: a session without a project.
    Scratch,
    /// No project here has the repository: the person clones it or goes on without a project.
    MissingRepository(Repository),
    /// The repository is here, and the link names a pull request: the person confirms before a session starts.
    PullRequest { project: LinkProject, pull_request: PullRequest },
    /// A new session in the project.
    Draft(LinkProject),
}

/// The projects whose checkout is the repository at `path` of `host`, the current session's first.
pub async fn projects_of(host: &str, path: &str, world: &impl World) -> Result<Vec<LinkProject>, String> {
    let mut found = Vec::new();
    for project in world.projects().await? {
        // A project whose remote cannot be read is not the repository.
        let remote = world.remote_of(&project.path).await.ok().flatten();
        if remote.is_some_and(|remote| remote.host.eq_ignore_ascii_case(host) && remote.slug().to_lowercase() == path.to_lowercase()) {
            found.push(project);
        }
    }
    found.sort_by_key(|project| world.current_project() != Some(&project.path));
    Ok(found)
}

pub async fn decide(link: &NewThreadLink, world: &impl World) -> Result<Decision, String> {
    let (repository, pull_request) = match link {
        NewThreadLink::New { repository: None, .. } => return Ok(Decision::Scratch),
        NewThreadLink::New { repository: Some(repository), .. } => (repository, None),
        NewThreadLink::PullRequest { pull_request, .. } => (&pull_request.repository, Some(pull_request)),
    };
    let projects = projects_of(&repository.host, &repository.path, world).await?;
    if let Some(pull_request) = pull_request {
        for session in world.sessions().iter().filter(|session| projects.iter().any(|project| project.path == session.project)) {
            if world.pull_requests_of(&session.id).await.unwrap_or_default().contains(&pull_request.number) {
                return Ok(Decision::Session(session.id.clone()));
            }
        }
    }
    Ok(match (projects.into_iter().next(), pull_request) {
        (None, _) => Decision::MissingRepository(repository.clone()),
        (Some(project), Some(pull_request)) => Decision::PullRequest { project, pull_request: pull_request.clone() },
        (Some(project), None) => Decision::Draft(project),
    })
}

/// The draft a link fills: its prompt, and for a pull request without a checkout of its own the request's address.
pub fn draft_of(link: &NewThreadLink, with_pull_request_url: bool) -> Option<LinkedPrompt> {
    let extra = match link {
        NewThreadLink::PullRequest { pull_request, .. } if with_pull_request_url => pull_request.url.as_str(),
        _ => "",
    };
    let text: Vec<&str> = [link.prompt().map_or("", |prompt| &prompt.text), extra].into_iter().filter(|part| !part.is_empty()).collect();
    (!text.is_empty()).then(|| LinkedPrompt { text: text.join("\n\n"), hidden_characters: link.prompt().map_or(0, |prompt| prompt.hidden_characters) })
}

pub fn pull_request_name(pull_request: &PullRequest) -> String {
    format!("{}#{}", prompt_link::repository_name(&pull_request.repository), pull_request.number)
}

/// The computer a pairing link names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pairing {
    /// With a one-time code the two computers are linked directly, at the link's own address, as T3 Code pairs.
    Code { origin: String, code: String },
    /// Without one there is nothing to trade, so the computer is added by its Tailscale machine name.
    Machine { origin: String, machine: String },
}

const NOTHING_ADDED: &str = "Nothing was added. You can add a computer by name in Settings → Environments.";

/// Reads a pairing link, or says why it adds nothing: a message of the catalogs, or English. `name_problem` says what is
/// wrong with a machine name, empty for nothing.
pub fn read_pairing(url: &str, name_problem: impl Fn(&str) -> String) -> Result<Pairing, String> {
    let origin = prompt_link::pairing_origin(url).ok_or_else(|| format!("This pairing link has no http or https address. {NOTHING_ADDED}"))?;
    if let Some(code) = prompt_link::pairing_code(url) {
        let unsafe_address = address_problem(&origin);
        if !unsafe_address.is_empty() {
            return Err(unsafe_address.into());
        }
        if !looks_like_code(&code) {
            return Err("This link's pairing code does not read. Make a new link on that computer.".into());
        }
        return Ok(Pairing::Code { origin, code });
    }
    let parsed = Url::parse(&origin).map_err(|error| error.to_string())?;
    let host = parsed.host_str().unwrap_or_default();
    if !matches!(parsed.host(), Some(Host::Domain(_))) {
        return Err(format!("This pairing link names the address {host}. Agent adds a computer by its Tailscale machine name, not by an address. {NOTHING_ADDED}"));
    }
    let machine = host.split('.').next().unwrap_or_default();
    let problem = if machine.is_empty() { "The link names no computer.".into() } else { name_problem(machine) };
    if !problem.is_empty() {
        return Err(format!("{problem} {NOTHING_ADDED}"));
    }
    Ok(Pairing::Machine { origin: origin.clone(), machine: machine.into() })
}

/// Whether `text` reads as a pairing code: twelve of its letters, without the ones that look alike.
pub fn looks_like_code(text: &str) -> bool {
    let code: String = text.chars().filter(|char| !char.is_whitespace() && *char != '-').flat_map(char::to_uppercase).collect();
    code.len() == 12 && code.bytes().all(|byte| b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ".contains(&byte))
}

/// What is wrong with an address to link: https anywhere, plain http only to this computer or in a tailnet; empty for
/// one the app takes. A hint, not the check: the host checks it again and says why it refuses one.
pub fn address_problem(text: &str) -> &'static str {
    let typed = text.trim();
    if typed.is_empty() {
        return "";
    }
    let Ok(url) = Url::parse(typed) else { return "That is not an address. Enter one such as https://box.example.ts.net." };
    if !matches!(url.scheme(), "https" | "http") {
        return "An address starts with https:// or http://.";
    }
    if !url.username().is_empty() || url.password().is_some() {
        return "An address carries no user name or password. Enter it without them.";
    }
    let more = |part: Option<&str>| part.is_some_and(|part| !part.is_empty());
    if !matches!(url.path(), "/" | "") || more(url.query()) || more(url.fragment()) {
        return "Enter the address alone, such as https://box.example.ts.net, without a path.";
    }
    let private = match url.host() {
        Some(Host::Ipv4(ip)) => ip.is_loopback() || (ip.octets()[0] == 100 && ip.octets()[1] & 0xc0 == 64),
        Some(Host::Ipv6(ip)) => ip.is_loopback() || ip.segments()[..3] == [0xfd7a, 0x115c, 0xa1e0],
        // A name that only starts like an address, such as 127.example.com, is a name.
        Some(Host::Domain(name)) => name == "localhost" || name.strip_suffix(".ts.net").is_some_and(|name| !name.is_empty()),
        None => false,
    };
    if url.scheme() == "http" && !private {
        return "Plain http would send the link's credentials unencrypted. Use its https address, or its Tailscale address.";
    }
    ""
}

/// T3 Code's notes about a link's provider and model that this window cannot honour.
pub fn provider_note(provider: &str) -> String {
    format!("The link asked for {provider}, which is not set up here, so your default agent is used.")
}

pub fn model_note(model: &str, provider: &str) -> String {
    format!("The link asked for {model}, which {provider} does not offer here, so its default model is used.")
}

/// The choice of a model picker a link's `model` names, among (value, name): by value first, then by the name shown,
/// case ignored.
pub fn model_choice_for<'a, C>(model: &str, choices: &'a [C], of: impl Fn(&C) -> (&str, &str)) -> Option<&'a C> {
    let same = |text: &str| text.to_lowercase() == model.to_lowercase();
    let find = |is: &dyn Fn(&C) -> bool| choices.iter().find(|choice| is(choice));
    find(&|choice| of(choice).0 == model).or_else(|| find(&|choice| same(of(choice).0))).or_else(|| find(&|choice| same(of(choice).1)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::environments::linked::forms::pairing_link;

    fn sessions() -> Vec<LinkSession> {
        [("7", "/work/widgets"), ("8", "/work/gadgets")].map(|(id, project)| LinkSession { id: id.into(), project: project.into() }).to_vec()
    }

    struct Fake {
        sessions: Vec<LinkSession>,
        current: Option<&'static str>,
        /// The session with pull request 12.
        linked: &'static str,
        broken: bool,
    }

    fn world() -> Fake {
        Fake { sessions: sessions(), current: None, linked: "7", broken: false }
    }

    impl World for Fake {
        fn sessions(&self) -> &[LinkSession] {
            &self.sessions
        }

        fn current_project(&self) -> Option<&str> {
            self.current
        }

        async fn projects(&self) -> Result<Vec<LinkProject>, String> {
            Ok(["widgets", "widgets-again", "gadgets", "notes"].map(|name| LinkProject { name: name.into(), path: format!("/work/{name}") }).to_vec())
        }

        async fn remote_of(&self, project: &str) -> Result<Option<Remote>, String> {
            if self.broken {
                return Err("git is missing".into());
            }
            let (host, owner, name) = match project {
                "/work/widgets" => ("github.com", "Example", "Widgets"),
                "/work/widgets-again" => ("GitHub.com", "example", "widgets"),
                "/work/gadgets" => ("gitlab.com", "group/sub", "gadgets"),
                _ => return Ok(None),
            };
            Ok(Some(Remote { host: host.into(), owner: owner.into(), name: name.into() }))
        }

        async fn pull_requests_of(&self, session: &str) -> Result<Vec<u64>, String> {
            Ok(if session == self.linked { vec![12] } else { Vec::new() })
        }
    }

    fn link(search: &str) -> NewThreadLink {
        parse_new_thread_link(search).unwrap()
    }

    fn problem(raw: &str) -> String {
        match read_link(raw, &sessions()) {
            ReadLink::Problem { title, message } => {
                assert_eq!(title, LINK_FAILED);
                message
            }
            other => panic!("{raw}: {other:?}"),
        }
    }

    fn decided(search: &str, world: Fake) -> Decision {
        ade_host::shell::task::block_on(decide(&link(search), &world)).unwrap()
    }

    #[test]
    fn a_malformed_link_opens_nothing_and_says_so() {
        for raw in ["", "agent://", "agent://nowhere", "agent://new/extra?prompt=x", "ftp://example.com", "agent://threads/"] {
            assert!(problem(raw).contains("Nothing was changed"), "{raw}");
        }
        let long = problem(&format!("agent://new?prompt={}", "x".repeat(8001)));
        assert!(long.contains("longer than 8,000 characters") && long.ends_with("Nothing was changed."), "{long}");
        assert_eq!(problem("agent://new?prompt=fix&repo=https://evil.example/owner/name"), "This link names a repository Agent cannot read. Nothing was changed.");
        assert!(problem("agent://new?prompt=%E2%80%8B%E2%80%8B").contains("only hidden characters"));
    }

    #[test]
    fn a_session_link_opens_only_a_session_of_this_window() {
        let thread = |prompt, prompt_problem| ReadLink::Thread { session: "7".into(), prompt, prompt_problem };
        assert_eq!(read_link("agent://threads/7", &sessions()), thread(None, None));
        assert!(problem("agent://threads/99?prompt=hello").contains("not on this computer"));
        let cleaned = LinkedPrompt { text: "fix it".into(), hidden_characters: 1 };
        assert_eq!(read_link("agent://threads/7?prompt=fix%E2%80%8B%20it", &sessions()), thread(Some(cleaned), None));
        // One that cannot be used still opens the session.
        let ReadLink::Thread { prompt: None, prompt_problem: Some(problem), .. } = read_link(&format!("agent://threads/7?prompt={}", "x".repeat(8001)), &sessions()) else { panic!() };
        assert!(problem.contains("longer than 8,000") && problem.ends_with("draft is as it was."), "{problem}");
    }

    #[test]
    fn a_web_page_says_which_pull_request_it_is() {
        for url in ["https://example.com/a?b=c#d", "http://127.0.0.1:8080/", "file:///tmp/My%20Page.html"] {
            assert_eq!(read_link(url, &sessions()), ReadLink::Web { url: url.into(), pull_request: None });
        }
        let pull = |url: &str| match read_link(url, &sessions()) {
            ReadLink::Web { pull_request: Some(found), .. } => format!("{} {} {}", found.host, found.path, found.number),
            _ => String::new(),
        };
        for (url, found) in [
            ("https://github.com/example/widgets/pull/7", "github.com example/widgets 7"),
            ("https://www.github.com/example/widgets/pull/7/files?w=1#diff", "github.com example/widgets 7"),
            ("https://git.example.com/a/b/c/-/merge_requests/3", "git.example.com a/b/c 3"),
            ("https://bitbucket.org/a/b/pull-requests/4/diff", "bitbucket.org a/b 4"),
            ("https://codeberg.org/a/b/pulls/5", "codeberg.org a/b 5"),
            ("https://dev.azure.com/org/project/_git/api/pullrequest/6", "dev.azure.com org/project/api 6"),
            ("https://github.com/example/widgets/pulls", ""),
            ("https://github.com/example/widgets/issues/7", ""),
            ("https://github.com/example/widgets/pull/x", ""),
        ] {
            assert_eq!(pull(url), found, "{url}");
        }
    }

    #[test]
    fn a_pull_requests_page_belongs_to_the_projects_with_its_repository() {
        let paths = |path: &str, world: Fake| -> Vec<String> { ade_host::shell::task::block_on(projects_of("github.com", path, &world)).unwrap().into_iter().map(|project| project.path).collect() };
        assert_eq!(paths("example/widgets", world()), ["/work/widgets", "/work/widgets-again"]);
        assert!(paths("example/other", world()).is_empty());
        assert!(paths("example/widgets", Fake { broken: true, ..world() }).is_empty());
    }

    #[test]
    fn a_new_link_opens_where_its_repository_is() {
        let draft = |name: &str| Decision::Draft(LinkProject { name: name.into(), path: format!("/work/{name}") });
        assert_eq!(decided("?prompt=hello", world()), Decision::Scratch);
        assert_eq!(decided("?prompt=hello&repo=example/widgets", world()), draft("widgets"));
        assert_eq!(decided("?prompt=hello&repo=example/widgets", Fake { current: Some("/work/widgets-again"), ..world() }), draft("widgets-again"));
        assert_eq!(decided("?prompt=hello&repo=https://gitlab.com/group/sub/gadgets", world()), draft("gadgets"));
        let missing = Repository { host: "github.com".into(), path: "example/other".into(), url: "https://github.com/example/other".into() };
        assert_eq!(decided("?prompt=hello&repo=example/other", world()), Decision::MissingRepository(missing));
        assert!(matches!(decided("?prompt=x&repo=example/widgets", Fake { broken: true, ..world() }), Decision::MissingRepository(_)));
    }

    #[test]
    fn a_pull_request_opens_its_session_or_is_asked_about() {
        assert_eq!(decided("?pr=example/widgets%2312&prompt=review", world()), Decision::Session("7".into()));
        let Decision::PullRequest { project, pull_request } = decided("?pr=https://github.com/example/widgets/pull/13", world()) else { panic!() };
        assert_eq!((project.path.as_str(), pull_request.number), ("/work/widgets", 13));
        assert!(matches!(decided("?pr=example/other%231", world()), Decision::MissingRepository(_)));
        // A session of another project with the same number is not it.
        assert!(matches!(decided("?pr=example/widgets%2312", Fake { linked: "8", ..world() }), Decision::PullRequest { .. }));
    }

    #[test]
    fn the_draft_is_the_prompt_and_for_a_pull_request_its_address() {
        let prompt = |text: &str, hidden_characters| Some(LinkedPrompt { text: text.into(), hidden_characters });
        assert_eq!(draft_of(&link("?prompt=hello"), true), prompt("hello", 0));
        let review = link("?pr=example/widgets%2312&prompt=review%E2%80%8B%20it");
        assert_eq!(draft_of(&review, false), prompt("review it", 1));
        assert_eq!(draft_of(&review, true), prompt("review it\n\nhttps://github.com/example/widgets/pull/12", 1));
        assert_eq!(draft_of(&link("?pr=example/widgets%2312"), false), None);
    }

    #[test]
    fn a_model_is_a_choice_by_value_and_then_by_name() {
        let choices = [("opus-5", "Opus 5"), ("sonnet-5", "Sonnet 5")];
        let choice = |model: &str| model_choice_for(model, &choices, |choice| *choice).map(|choice| choice.0);
        assert_eq!([choice("sonnet-5"), choice("OPUS-5"), choice("sonnet 5"), choice("haiku")], [Some("sonnet-5"), Some("opus-5"), Some("sonnet-5"), None]);
    }

    fn name_problem(name: &str) -> String {
        if name == "local" { "That name is this computer's.".into() } else { String::new() }
    }

    #[test]
    fn a_pairing_link_names_a_computer_by_its_machine_name() {
        let machine = |origin: &str| Ok(Pairing::Machine { origin: origin.into(), machine: "studio".into() });
        assert_eq!(read_pairing("https://studio.tail1234.ts.net/pair#token", name_problem), machine("https://studio.tail1234.ts.net"));
        assert_eq!(read_pairing("http://studio:3773", name_problem), machine("http://studio:3773"));
        for url in ["http://192.168.1.20:3773", "http://[::1]:3773", "ftp://studio", "not a url", "http://local"] {
            let problem = read_pairing(url, name_problem).unwrap_err();
            assert!(problem.contains("Nothing was added. You can add a computer by name in Settings"), "{url}: {problem}");
        }
    }

    #[test]
    fn a_pairing_link_with_a_code_leads_to_its_own_address() {
        const CODE: &str = "WXYZ23456789";
        for origin in ["https://studio.tail1234.ts.net", "https://192.168.1.20:8443", "http://100.101.102.103:3773", "http://127.0.0.1:41234"] {
            for mark in ['#', '?'] {
                assert_eq!(read_pairing(&format!("{origin}/pair{mark}token={CODE}"), name_problem), Ok(Pairing::Code { origin: origin.into(), code: CODE.into() }));
            }
        }
        // Refused before anything is asked where the code would cross a network in the clear, or does not read.
        assert!(read_pairing(&format!("http://192.168.1.20:3773/pair#token={CODE}"), name_problem).unwrap_err().starts_with("Plain http would send"));
        assert!(read_pairing("https://studio.tail1234.ts.net/pair#token=nonsense", name_problem).unwrap_err().contains("pairing code does not read"));
        let link = read_link(&pairing_link("https://studio.tail1234.ts.net", "WXYZ-2345-6789"), &sessions());
        assert_eq!(link, ReadLink::Pair(format!("https://studio.tail1234.ts.net/pair#token={CODE}")));
    }

    #[test]
    fn an_address_over_plain_http_is_this_computer_or_in_a_tailnet() {
        for good in ["", "https://box.example.com", "http://localhost:1", "http://127.1", "http://[::1]:2", "http://box.example.ts.net", "http://[fd7a:115c:a1e0::1]", "http://100.64.0.1"] {
            assert_eq!(address_problem(good), "", "{good}");
        }
        for bad in ["box", "ssh://box", "https://me@box", "https://box/pair", "https://box?x", "http://127.example.com", "http://100.128.0.1", "http://.ts.net"] {
            assert_ne!(address_problem(bad), "", "{bad}");
        }
    }
}
