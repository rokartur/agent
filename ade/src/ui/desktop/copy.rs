//! "Copy prompt link", "Copy prompt link with repo and model" and "Copy session reference", after T3 Code's
//! `copyPromptLink.ts` and `copyThreadReference.ts` at 3f4e5a2. What there is to copy is worked out here; `Desktop` reads
//! the window, writes the clipboard and says how it went.

use std::time::Duration;

use ade_host::forge::host::Remote;

use super::linked::ComposerDraft;
use super::prompt_link::{KNOWN_HOSTS, LinkContext, MAX_PROMPT, Repository, build_thread_link, length, prompt_link_for, read_repository_url, thousands, trim_message_text};

pub const PROMPT_COPY_FAILED: &str = "Could not copy the prompt link";
/// How long a copied reference is shown.
pub const SHOWN: Duration = Duration::from_millis(2500);
pub const NOT_TAKEN: &str = "The system refused the clipboard. Nothing was copied.";
pub const NO_DRAFT: &str = "Open a session and write a prompt in its composer first. Nothing was copied.";
pub const NO_SESSION: &str = "Open a session first. Nothing was copied.";
/// Said beside a link that could not name the repository.
pub const NO_REPOSITORY: &str = "This session has no repository on a host Agent's links can name, so the link carries the prompt and the model only.";

/// The repository a link may name for a checkout's remote; None for a host the links do not know.
pub fn link_repository(remote: Option<&Remote>) -> Option<Repository> {
    let remote = remote?;
    read_repository_url(&format!("https://{}/{}/{}", remote.host, remote.owner, remote.name), &KNOWN_HOSTS)
}

/// The link to the prompt alone, or why the draft has none.
pub fn prompt_link(text: &str, context: &LinkContext) -> Result<String, String> {
    let trimmed = trim_message_text(text);
    if length(trimmed) > MAX_PROMPT {
        return Err(format!("This prompt is {} characters long, and a link holds {}. Shorten it, then copy again. Nothing was copied.", thousands(length(trimmed)), thousands(MAX_PROMPT)));
    }
    prompt_link_for(trimmed, context).ok_or_else(|| "Write a prompt in the composer first. Nothing was copied.".into())
}

/// What a link says beside the prompt: the repository, the agent and the model. It never carries a permission mode or a
/// branch.
pub fn context(draft: &ComposerDraft, remote: Option<&Remote>) -> LinkContext {
    LinkContext { repository: link_repository(remote), provider: draft.provider.clone(), model: draft.model.clone().filter(|_| draft.provider.is_some()) }
}

/// What "Copy session reference" copies: the session's pull request when it has one, else the link that opens it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reference {
    PullRequest(String),
    Session(String),
}

/// `links` are what is linked to the session, each its kind and address.
pub fn reference<'a>(session: &str, links: impl IntoIterator<Item = (&'a str, &'a str)>) -> Reference {
    match links.into_iter().find(|(kind, url)| *kind == "pr" && !url.is_empty()) {
        Some((_, url)) => Reference::PullRequest(url.into()),
        None => Reference::Session(build_thread_link(session, None)),
    }
}

#[cfg(test)]
mod tests {
    use super::super::prompt_link::{AppLink, NewThreadLink, parse_app_link, parse_new_thread_link};
    use super::*;

    fn remote(host: &str, owner: &str) -> Remote {
        Remote { host: host.into(), owner: owner.into(), name: "widgets".into() }
    }

    fn opened(link: &str) -> NewThreadLink {
        let Some(AppLink::New { search }) = parse_app_link(link) else { panic!("{link}") };
        parse_new_thread_link(&search).unwrap()
    }

    #[test]
    fn a_prompt_link_opens_the_draft_as_a_new_sessions_prompt() {
        let draft = ComposerDraft { text: "  fix the build\n".into(), provider: Some("claude".into()), model: Some("opus-5".into()), place: None };
        assert_eq!(prompt_link(&draft.text, &LinkContext::default()).unwrap(), "agent://new?prompt=fix+the+build");
        let link = prompt_link(&draft.text, &context(&draft, Some(&remote("github.com", "example")))).unwrap();
        assert_eq!(link, "agent://new?prompt=fix+the+build&repo=example%2Fwidgets&provider=claude&model=opus-5");
        assert!(matches!(opened(&link), NewThreadLink::New { repository: Some(repository), .. } if repository.url == "https://github.com/example/widgets"));
        // A model without an agent, or a repository on a host the links do not know, is left out.
        let draft = ComposerDraft { text: "fix".into(), provider: None, model: Some("opus-5".into()), place: None };
        assert_eq!(prompt_link(&draft.text, &context(&draft, Some(&remote("git.internal.example", "team")))).unwrap(), "agent://new?prompt=fix");
    }

    #[test]
    fn a_draft_without_room_or_words_has_no_link() {
        let problem = |text: &str| prompt_link(text, &LinkContext::default()).unwrap_err();
        assert!(problem(" \n ").starts_with("Write a prompt in the composer first"));
        assert!(problem("\u{200b}\u{200b}").starts_with("Write a prompt in the composer first"));
        assert!(problem(&"x".repeat(8001)).starts_with("This prompt is 8,001 characters long, and a link holds 8,000."));
        assert!(prompt_link(&format!("{}   \n", "x".repeat(8000)), &LinkContext::default()).is_ok());
    }

    #[test]
    fn a_reference_is_the_pull_request_else_the_sessions_own_link() {
        let issue = ("issue", "https://github.com/e/w/issues/3");
        assert_eq!(reference("a b", [issue]), Reference::Session("agent://threads/a%20b".into()));
        let pull = "https://github.com/example/widgets/pull/12";
        assert_eq!(reference("7", [issue, ("pr", ""), ("pr", pull)]), Reference::PullRequest(pull.into()));
    }

    #[test]
    fn the_repository_a_link_names_is_the_checkouts_remote_on_a_known_host() {
        assert_eq!(link_repository(Some(&remote("gitlab.com", "group/sub"))).unwrap().path, "group/sub/widgets");
        assert_eq!([link_repository(Some(&remote("git.internal.example", "team"))), link_repository(None)], [None, None]);
    }
}
