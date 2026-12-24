//! Git actions (T3-125) and the commit settings (T3-124): initialise, commit chosen files, push with Cancel, pull,
//! publish a repository with no remote, open a pull request, fast-forward the default branch.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use ade_core::review::git::COMMIT_HOOKS;
use ade_core::workspace::pull_request;
use serde::{Deserialize, Serialize};

use super::confirm::{ForgeOutcome, ask};
use super::host::{Provider, cli_for, provider_of, remote_of};
use super::run::{CANCELLED, Cli, Program, TRANSFER, WRITE, git, git_ok};
use super::settings::{ForgeSettings, WritingStyle};
use super::{Reach, azure, bitbucket, forgejo};

#[derive(Clone, Debug, Default, PartialEq, Serialize, specta::Type)]
pub struct ForgeGitFile {
    pub path: String,
    /// The two letters of `git status --porcelain`: `??` untracked, ` M` changed, `A ` added, `D ` deleted.
    pub status: String,
}

#[derive(Clone, Debug, Default, Serialize, specta::Type)]
pub struct ForgeGitStatus {
    /// False for a folder outside a repository: only Initialize Git is offered.
    pub repo: bool,
    /// Empty when HEAD is detached.
    pub branch: String,
    pub detached: bool,
    pub head: String,
    /// The branch the remote's HEAD names; else `main` or `master` when the repository has it.
    pub default_branch: String,
    pub on_default: bool,
    /// The remote's URL; empty for a repository with none, which Publish repository is for.
    pub remote: String,
    pub provider: Option<Provider>,
    /// The branch it tracks; empty before the first push.
    pub upstream: String,
    pub ahead: u32,
    pub behind: u32,
    pub files: Vec<ForgeGitFile>,
    /// The repository has a pull request template.
    pub template: bool,
    /// A push from this folder is running; Cancel stops it.
    pub pushing: bool,
    /// What to know before acting: the default branch, a detached HEAD.
    pub warning: String,
}

/// What the Git actions row asks for.
#[derive(Clone, Debug, Deserialize, specta::Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ForgeGitAction {
    Init,
    /// Commits `paths`, every change when empty. With `branch`, on a new branch of that name; with `push`, pushed after.
    Commit {
        message: String,
        #[serde(default)]
        paths: Vec<String>,
        #[serde(default)]
        push: bool,
        #[serde(default)]
        branch: String,
    },
    Push,
    Pull,
    /// A new branch at HEAD, checked out: what a detached HEAD needs before a push.
    CreateBranch {
        name: String,
    },
    SwitchBranch {
        name: String,
    },
    /// Creates the remote repository, adds it as `origin` and pushes.
    Publish {
        provider: Provider,
        name: String,
        private: bool,
    },
    /// Pushes the branch when it must and opens a pull request from it.
    CreatePr {
        title: String,
        #[serde(default)]
        body: String,
        #[serde(default)]
        draft: bool,
        #[serde(default)]
        base: String,
    },
    /// Fast-forwards a clean checkout when Settings turn automatic pull on.
    AutoPull,
}

const TEMPLATES: [&str; 6] = [
    ".github/pull_request_template.md",
    ".github/PULL_REQUEST_TEMPLATE.md",
    "pull_request_template.md",
    "PULL_REQUEST_TEMPLATE.md",
    "docs/pull_request_template.md",
    ".gitlab/merge_request_templates/Default.md",
];

/// The repository's pull request template, when it has one.
pub fn template(dir: &Path) -> Option<String> {
    let root = PathBuf::from(git_ok(&Cli::default(), dir, &["rev-parse", "--show-toplevel"])?);
    TEMPLATES.iter().find_map(|name| std::fs::read_to_string(root.join(name)).ok()).filter(|text| !text.trim().is_empty())
}

fn pushes() -> &'static Mutex<BTreeMap<PathBuf, Arc<AtomicBool>>> {
    static PUSHES: Mutex<BTreeMap<PathBuf, Arc<AtomicBool>>> = Mutex::new(BTreeMap::new());
    &PUSHES
}

/// Stops the push running from `dir`; false when none is.
pub fn cancel(dir: &Path) -> bool {
    match pushes().lock().unwrap().get(dir) {
        Some(flag) => {
            flag.store(true, Ordering::SeqCst);
            true
        }
        None => false,
    }
}

pub fn default_branch(cli: &Cli, dir: &Path) -> String {
    if let Some(head) = git_ok(cli, dir, &["symbolic-ref", "--quiet", "--short", "refs/remotes/origin/HEAD"]) {
        return head.strip_prefix("origin/").unwrap_or(&head).to_string();
    }
    let has = |branch: &str| git_ok(cli, dir, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{branch}")]).is_some();
    ["main", "master"].into_iter().find(|branch| has(branch)).unwrap_or("").to_string()
}

pub fn status(cli: &Cli, dir: &Path, settings: &ForgeSettings) -> ForgeGitStatus {
    if git_ok(cli, dir, &["rev-parse", "--is-inside-work-tree"]).as_deref() != Some("true") {
        return ForgeGitStatus::default();
    }
    let branch = git_ok(cli, dir, &["branch", "--show-current"]).unwrap_or_default();
    let head = git_ok(cli, dir, &["rev-parse", "--verify", "--quiet", "HEAD"]).unwrap_or_default();
    let default_branch = default_branch(cli, dir);
    let remote = git_ok(cli, dir, &["remote", "get-url", "origin"]).unwrap_or_default();
    let upstream = git_ok(cli, dir, &["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{upstream}"]).unwrap_or_default();
    let (mut ahead, mut behind) = (0, 0);
    if !upstream.is_empty()
        && let Some(counts) = git_ok(cli, dir, &["rev-list", "--left-right", "--count", "HEAD...@{upstream}"])
    {
        let mut counts = counts.split_whitespace().map(|count| count.parse().unwrap_or(0));
        (ahead, behind) = (counts.next().unwrap_or(0), counts.next().unwrap_or(0));
    }
    let detached = branch.is_empty() && !head.is_empty();
    let on_default = !branch.is_empty() && (branch == default_branch || ade_core::workspace::protected(&branch));
    let warning = if detached {
        "HEAD is detached. Create a branch to push or open a pull request; a commit made here belongs to no branch.".to_string()
    } else if on_default {
        format!("You are on {branch}, the default branch. Commits and pushes here change it directly.")
    } else {
        String::new()
    };
    ForgeGitStatus {
        repo: true,
        detached,
        on_default,
        provider: remote_of(cli, dir).and_then(|remote| provider_of(&remote.host, settings)),
        files: changed(cli, dir),
        template: template(dir).is_some(),
        pushing: pushes().lock().unwrap().contains_key(dir),
        branch,
        head,
        default_branch,
        remote,
        upstream,
        ahead,
        behind,
        warning,
    }
}

/// The changed and untracked files, each with its two status letters.
pub fn changed(cli: &Cli, dir: &Path) -> Vec<ForgeGitFile> {
    let Some(listed) = git_ok(cli, dir, &["status", "--porcelain=v1", "-z", "--untracked-files=all"]) else { return Vec::new() };
    let mut files = Vec::new();
    let mut entries = listed.split('\0');
    while let Some(entry) = entries.next() {
        let Some((status, path)) = entry.split_at_checked(3).map(|(status, path)| (&status[..2], path)) else { continue };
        // A rename lists the old name next; the row shows the new one.
        if status.contains('R') || status.contains('C') {
            entries.next();
        }
        files.push(ForgeGitFile { path: path.to_string(), status: status.to_string() });
    }
    files
}

/// A branch name `git` accepts that cannot be read as an option.
pub(super) fn branch_name(cli: &Cli, dir: &Path, name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() || name.starts_with('-') || git(cli, dir, &["check-ref-format", "--branch", name]).is_err() {
        return Err(format!("\"{name}\" is not a branch name Git accepts. Nothing was changed."));
    }
    Ok(name.to_string())
}

#[cfg(test)]
pub fn act(cli: &Cli, dir: &Path, settings: &ForgeSettings, action: ForgeGitAction, confirm: Option<&str>) -> Result<ForgeOutcome, String> {
    act_for_session(cli, dir, settings, action, confirm, &|_| {})
}

/// Report a successful push even when a later step (opening the PR) fails.
pub fn act_for_session(cli: &Cli, dir: &Path, settings: &ForgeSettings, action: ForgeGitAction, confirm: Option<&str>, on_push: &dyn Fn(&str)) -> Result<ForgeOutcome, String> {
    let place = dir.to_string_lossy();
    match action {
        ForgeGitAction::Init => {
            if git_ok(cli, dir, &["rev-parse", "--is-inside-work-tree"]).as_deref() == Some("true") {
                return Err("This folder is already in a Git repository. Nothing was changed.".to_string());
            }
            git(cli, dir, &["init", "--quiet", "--initial-branch=main"])?;
            Ok(ForgeOutcome::done("Initialized a Git repository on main. Commit your files next."))
        }
        ForgeGitAction::Commit { message, paths, push, branch } => {
            let now = status(cli, dir, settings);
            let message = message.trim();
            if message.is_empty() {
                return Err("The commit has no message. Write one, or let Agent write it. Nothing was committed.".to_string());
            }
            if now.files.is_empty() {
                return Err("There is nothing to commit.".to_string());
            }
            if let Some(unknown) = paths.iter().find(|path| !now.files.iter().any(|file| &file.path == *path)) {
                return Err(format!("{unknown} has no change to commit any more. Refresh the list; nothing was committed."));
            }
            let target = if branch.trim().is_empty() { None } else { Some(branch_name(cli, dir, &branch)?) };
            if push && now.detached && target.is_none() {
                return Err("HEAD is detached, so there is no branch to push. Choose \"Commit on new branch\", or create a branch first. Nothing was committed.".to_string());
            }
            if target.is_none() && (now.on_default || now.detached) {
                let title = if now.detached { "Commit on a detached HEAD?".to_string() } else { format!("Commit to {}?", now.branch) };
                let pushed = if push { " and pushes it" } else { "" };
                let detail = format!("{} This commits {}{pushed}.", now.warning, count(if paths.is_empty() { now.files.len() } else { paths.len() }, "file"));
                if let Some(asked) = ask(confirm, &["commit", &place, &now.head, &now.branch, message, &paths.join("\n"), if push { "push" } else { "" }], title, detail) {
                    return Ok(asked);
                }
            }
            // The index as it is now: a commit that fails puts it back, so nothing stays staged that was not.
            let index = git_ok(cli, dir, &["write-tree"]);
            if let Some(target) = &target {
                git(cli, dir, &["switch", "--quiet", "-c", target])?;
            }
            let committed = if paths.is_empty() {
                git(cli, dir, &["add", "--all"]).and_then(|_| git(cli, dir, &["commit", "--quiet", &format!("--message={message}")]))
            } else {
                let mut add = vec!["--literal-pathspecs", "add", "--"];
                add.extend(paths.iter().map(String::as_str));
                let message = format!("--message={message}");
                let mut commit = vec!["--literal-pathspecs", "commit", "--quiet", &message, "--only", "--"];
                commit.extend(paths.iter().map(String::as_str));
                git(cli, dir, &add).and_then(|_| git(cli, dir, &commit))
            };
            if let Err(error) = committed {
                if let Some(index) = &index {
                    _ = git(cli, dir, &["read-tree", index]);
                }
                // The branch made for this commit goes again, so a failed hook leaves the checkout where it was.
                if let Some(target) = &target {
                    let back = if now.branch.is_empty() { vec!["switch", "--quiet", "--detach", now.head.as_str()] } else { vec!["switch", "--quiet", now.branch.as_str()] };
                    if git(cli, dir, &back).is_ok() {
                        _ = git(cli, dir, &["branch", "--quiet", "-D", target]);
                    }
                }
                return Err(format!("{error}\nNothing was committed; your message and the files you picked are kept."));
            }
            let made = git_ok(cli, dir, &["rev-parse", "--short", "HEAD"]).unwrap_or_default();
            if !push {
                return Ok(ForgeOutcome::done(with_hooks_note(format!("Committed {made}."), dir, COMMIT_HOOKS)));
            }
            match push_branch(cli, dir, on_push) {
                Ok(pushed) => Ok(ForgeOutcome::done(with_hooks_note(format!("Committed {made} and pushed {pushed}."), dir, &[COMMIT_HOOKS, PUSH_HOOKS].concat()))),
                Err(error) if error == CANCELLED => Ok(ForgeOutcome::done(format!("Push cancelled. The commit {made} is kept. A push the remote already accepted is not undone."))),
                Err(error) => Err(format!("The commit {made} is kept, but the push failed: {error}")),
            }
        }
        ForgeGitAction::Push => {
            let now = status(cli, dir, settings);
            if now.detached {
                return Err("HEAD is detached, so there is no branch to push. Create a branch first. Nothing was pushed.".to_string());
            }
            if now.on_default
                && let Some(asked) =
                    ask(confirm, &["push", &place, &now.head, &now.branch], format!("Push to {}?", now.branch), format!("{} This pushes {}.", now.warning, count(now.ahead as usize, "commit")))
            {
                return Ok(asked);
            }
            match push_branch(cli, dir, on_push) {
                Ok(pushed) => Ok(ForgeOutcome::done(with_hooks_note(format!("Pushed {pushed}."), dir, PUSH_HOOKS))),
                Err(error) if error == CANCELLED => Ok(ForgeOutcome::done("Push cancelled. Your commits are kept. A push the remote already accepted is not undone.")),
                Err(error) => Err(format!("The push failed and your commits are kept: {error}")),
            }
        }
        ForgeGitAction::Pull => {
            cli.text(Program::Git, dir, &["pull", "--ff-only", "--quiet"], TRANSFER)
                .map_err(|error| format!("{error}\nNothing was changed. Pull fast-forwards only; merge or rebase the branch yourself when it has diverged."))?;
            Ok(ForgeOutcome::done("Pulled."))
        }
        ForgeGitAction::CreateBranch { name } => {
            let name = branch_name(cli, dir, &name)?;
            git(cli, dir, &["switch", "--quiet", "-c", &name])?;
            Ok(ForgeOutcome::done(format!("Created {name} and switched to it.")))
        }
        ForgeGitAction::SwitchBranch { name } => {
            let name = branch_name(cli, dir, &name)?;
            git(cli, dir, &["switch", "--quiet", &name]).map_err(|error| format!("{error}\nYou are still on the branch you were on."))?;
            Ok(ForgeOutcome::done(format!("Switched to {name}.")))
        }
        ForgeGitAction::Publish { provider, name, private } => publish(cli, dir, settings, (provider, &name, private), confirm, on_push),
        ForgeGitAction::CreatePr { title, body, draft, base } => create_pr(cli, dir, settings, (&title, &body, draft, &base), confirm, on_push),
        ForgeGitAction::AutoPull => auto_pull(cli, dir, settings),
    }
}

const PUSH_HOOKS: &[&str] = &["pre-push"];

/// `done`, and that `hooks` did not run when `dir` is a pull request's worktree.
fn with_hooks_note(done: String, dir: &Path, hooks: &[&str]) -> String {
    match pull_request::skipped_hooks(dir, hooks) {
        Some(note) => format!("{done} {note}"),
        None => done,
    }
}

fn count(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

/// Pushes the current branch to `origin` under its own name; Cancel stops it. Never a force push.
fn push_branch(cli: &Cli, dir: &Path, on_push: &dyn Fn(&str)) -> Result<String, String> {
    push_branch_with(cli, dir, &[], on_push)
}

/// As [`push_branch`], with `config` given to Git for this push alone.
fn push_branch_with(cli: &Cli, dir: &Path, config: &[String], on_push: &dyn Fn(&str)) -> Result<String, String> {
    let branch = git(cli, dir, &["branch", "--show-current"])?;
    let flag = Arc::new(AtomicBool::new(false));
    {
        let mut running = pushes().lock().unwrap();
        if running.contains_key(dir) {
            return Err("A push from this folder is already running.".to_string());
        }
        running.insert(dir.to_path_buf(), flag.clone());
    }
    let mut pushing = cli.clone();
    pushing.cancel = Some(flag);
    let refspec = format!("refs/heads/{branch}:refs/heads/{branch}");
    let args: Vec<&str> = config.iter().map(String::as_str).chain(["push", "--set-upstream", "origin", &refspec]).collect();
    let pushed = upload_lfs(&pushing, dir, &branch).and_then(|()| pushing.text(Program::Git, dir, &args, TRANSFER));
    pushes().lock().unwrap().remove(dir);
    pushed?;
    on_push(&branch);
    Ok(branch)
}

/// Uploads the Git LFS files of `branch`, as the pre-push hook of Git LFS does where hooks run. Git LFS starts in the
/// project's own checkout, which has the same branches and LFS files: in the pull request's worktree the `.lfsconfig`
/// there would choose the server that gets the files and is signed in to.
fn upload_lfs(cli: &Cli, dir: &Path, branch: &str) -> Result<(), String> {
    if pull_request::of(dir).is_none() {
        return Ok(());
    }
    let common = PathBuf::from(git(cli, dir, &["rev-parse", "--path-format=absolute", "--git-common-dir"])?);
    let storage = git_ok(cli, dir, &["config", "--type=path", "lfs.storage"]).unwrap_or_else(|| "lfs".to_string());
    if !common.join(storage).join("objects").is_dir() {
        return Ok(());
    }
    let project = ade_core::workspace::repo_of(dir).unwrap_or(common);
    match cli.text(Program::Git, &project, &["lfs", "push", "origin", &format!("refs/heads/{branch}")], TRANSFER) {
        Ok(_) => Ok(()),
        Err(error) if error == CANCELLED => Err(error),
        Err(error) => Err(format!("The branch's Git LFS files could not be uploaded, so nothing was pushed. {error}")),
    }
}

fn publish(cli: &Cli, dir: &Path, settings: &ForgeSettings, (provider, name, private): (Provider, &str, bool), confirm: Option<&str>, on_push: &dyn Fn(&str)) -> Result<ForgeOutcome, String> {
    let now = status(cli, dir, settings);
    if !now.remote.is_empty() {
        return Err(format!("This repository already has a remote, {}. Nothing was published.", now.remote));
    }
    if now.head.is_empty() {
        return Err("There is no commit to publish yet. Commit first.".to_string());
    }
    let name = name.trim();
    if name.is_empty() || name.starts_with('-') || name.contains(|c: char| c.is_whitespace()) {
        return Err(format!("\"{name}\" is not a repository name. Give it as name or owner/name. Nothing was published."));
    }
    let visibility = if private { "private" } else { "public" };
    let detail = format!("This creates the {visibility} repository {name} on {}, adds it as origin and pushes {}.", provider.label(), if now.branch.is_empty() { "HEAD" } else { &now.branch });
    if let Some(asked) = ask(confirm, &["publish", &dir.to_string_lossy(), provider.id(), name, visibility, &now.head], format!("Publish {name} as {visibility}?"), detail) {
        return Ok(asked);
    }
    let visibility = format!("--{visibility}");
    match provider {
        Provider::Github => {
            let out = cli
                .text(Program::Gh, dir, &["repo", "create", name, &visibility, "--source=.", "--remote=origin", "--push"], TRANSFER)
                .map_err(|error| format!("{error}\nYour local repository is unchanged."))?;
            on_push(&now.branch);
            Ok(ForgeOutcome::made(format!("Published {name}."), web_url(&out)))
        }
        Provider::Gitlab => {
            let out = cli.text(Program::Glab, dir, &["repo", "create", name, &visibility, "--defaultBranch=main"], WRITE).map_err(|error| format!("{error}\nYour local repository is unchanged."))?;
            let url = web_url(&out);
            if git_ok(cli, dir, &["remote", "get-url", "origin"]).is_none() && !url.is_empty() {
                git(cli, dir, &["remote", "add", "origin", &format!("{url}.git")])?;
            }
            push_branch(cli, dir, on_push).map_err(|error| format!("The repository {name} was created, but the push failed: {error}"))?;
            Ok(ForgeOutcome::made(format!("Published {name}."), url))
        }
        other => Err(format!("Agent cannot publish to {} yet. Create the repository on the host and add it with `git remote add origin <url>`; nothing was changed.", other.label())),
    }
}

/// The last https URL a tool printed: only that opens in the browser on a click.
pub fn web_url(printed: &str) -> String {
    printed.split_whitespace().rev().find(|word| word.starts_with("https://")).unwrap_or("").trim_end_matches(['.', ',']).to_string()
}

/// Pushes what a pull request needs of the branch, after the hooks it would run are confirmed. `Some` when nothing was
/// pushed: it asks first, or was cancelled.
pub(super) fn push_for_pr(cli: &Cli, dir: &Path, now: &ForgeGitStatus, confirm: Option<&str>, on_push: &dyn Fn(&str)) -> Result<Option<ForgeOutcome>, String> {
    if !now.upstream.is_empty() && now.ahead == 0 {
        return Ok(None);
    }
    if let Some(review) = super::push_hooks::review(cli, dir, now, confirm)? {
        return Ok(Some(review));
    }
    match push_branch(cli, dir, on_push) {
        Ok(_) => Ok(None),
        Err(error) if error == CANCELLED => Ok(Some(ForgeOutcome::done("Push cancelled, so no pull request was opened. Your commits are kept."))),
        Err(error) => Err(format!("The push failed, so no pull request was opened: {error}")),
    }
}

/// As [`push_for_pr`], with every hook off, so nothing needs a confirmation. Whether it pushed.
pub(super) fn push_without_hooks(cli: &Cli, dir: &Path, now: &ForgeGitStatus, on_push: &dyn Fn(&str)) -> Result<bool, String> {
    if !now.upstream.is_empty() && now.ahead == 0 {
        return Ok(false);
    }
    let config = super::push_hooks::off(cli, dir)?;
    push_branch_with(cli, dir, &config, on_push).map_err(|error| if error == CANCELLED { error } else { format!("The push failed, so no pull request was opened: {error}") })?;
    Ok(true)
}

/// Why no pull request can come from the checkout as it is.
pub(super) fn ready_for_pr(now: &ForgeGitStatus) -> Result<(), String> {
    if now.detached {
        return Err("HEAD is detached, so there is no branch to open a pull request from. Create a branch first.".to_string());
    }
    if now.on_default {
        return Err(format!("You are on {}, the default branch. Create a branch for the change, then open the pull request from it.", now.branch));
    }
    Ok(())
}

/// The pull request to open from a branch that is pushed, on a host Agent reaches through its API.
pub(super) struct NewPull<'a> {
    pub title: &'a str,
    pub body: &'a str,
    pub draft: bool,
    pub head: &'a str,
    pub base: &'a str,
}

fn create_pr(cli: &Cli, dir: &Path, settings: &ForgeSettings, (title, body, draft, base): (&str, &str, bool, &str), confirm: Option<&str>, on_push: &dyn Fn(&str)) -> Result<ForgeOutcome, String> {
    let now = status(cli, dir, settings);
    ready_for_pr(&now)?;
    let title = title.trim();
    if title.is_empty() {
        return Err("The pull request has no title. Write one, or let Agent write it.".to_string());
    }
    if !base.is_empty() {
        branch_name(cli, dir, base)?;
    }
    if let Some(stopped) = push_for_pr(cli, dir, &now, confirm, on_push)? {
        return Ok(stopped);
    }
    let host = cli_for(cli, dir, settings)?;
    let titled = format!("--title={title}");
    let printed = match now.provider {
        Some(Provider::Gitlab) => {
            let (description, source, target) = (format!("--description={body}"), format!("--source-branch={}", now.branch), format!("--target-branch={base}"));
            let mut args = vec!["mr", "create", &titled, &description, &source, "--yes"];
            if draft {
                args.push("--draft");
            }
            if !base.is_empty() {
                args.push(&target);
            }
            host.text(Program::Glab, dir, &args, WRITE)?
        }
        // A remote Agent does not know is asked of `gh`, which knows the hosts it is signed in to.
        Some(Provider::Github) | None => {
            let (body, head, base_flag) = (format!("--body={body}"), format!("--head={}", now.branch), format!("--base={base}"));
            let mut args = vec!["pr", "create", &head, &titled, &body];
            if draft {
                args.push("--draft");
            }
            if !base.is_empty() {
                args.push(&base_flag);
            }
            host.text(Program::Gh, dir, &args, WRITE)?
        }
        Some(provider @ (Provider::Forgejo | Provider::Bitbucket | Provider::AzureDevops)) => {
            let repo = remote_of(cli, dir).map(|remote| format!("{}/{}", remote.host, remote.slug()).to_lowercase()).unwrap_or_default();
            let reach = Reach { cli: host, provider, settings: settings.clone(), repo };
            let target = if base.is_empty() { now.default_branch.as_str() } else { base };
            if target.is_empty() {
                return Err("Agent does not know this repository's default branch. The branch is pushed; name the base branch and try again.".to_string());
            }
            let asked = NewPull { title, body, draft, head: &now.branch, base: target };
            let made = match provider {
                Provider::Forgejo => forgejo::create_pull(&reach, dir, &asked),
                Provider::Bitbucket => bitbucket::create_pull(&reach, &asked),
                _ => azure::create_pull(&reach, dir, &asked),
            };
            made.map_err(|error| format!("The branch is pushed, but no pull request was opened: {error}"))?
        }
        Some(other) => return Err(format!("Agent cannot open a pull request on {} yet. The branch is pushed; open the pull request on the host.", other.label())),
    };
    let url = web_url(&printed);
    if url.is_empty() {
        return Err(format!("The branch is pushed, but the host printed no pull request URL: {}", printed.trim()));
    }
    Ok(ForgeOutcome::made(format!("Opened {url}."), url))
}

/// Fast-forwards the checkout when automatic pull is on. A checkout with local changes, untracked files, commits of
/// its own or no upstream is left alone, and says why.
pub fn auto_pull(cli: &Cli, dir: &Path, settings: &ForgeSettings) -> Result<ForgeOutcome, String> {
    let root = ade_core::workspace::git_path(&git_ok(cli, dir, &["rev-parse", "--show-toplevel"]).unwrap_or_default());
    if !super::settings::auto_pull(settings, &root.to_string_lossy()) && !super::settings::auto_pull(settings, &dir.to_string_lossy()) {
        return Ok(ForgeOutcome { message: "Automatic pull is off.".to_string(), ..ForgeOutcome::default() });
    }
    let skipped = |why: &str| Ok(ForgeOutcome { message: format!("Not pulled: {why}."), ..ForgeOutcome::default() });
    let now = status(cli, dir, settings);
    if !now.repo || now.detached {
        return skipped("HEAD is detached");
    }
    if !now.files.is_empty() {
        return skipped("the checkout has local changes or untracked files");
    }
    if now.upstream.is_empty() {
        return skipped("the branch has no upstream");
    }
    if now.branch.is_empty() || now.branch != now.default_branch {
        return skipped("not on the default branch");
    }
    let before = now;
    // A background fetch never prompts: no askpass helper, unless one that never opens a dialog is kept on purpose.
    let mut fetch = cli.command(Program::Git, dir);
    fetch.args(["fetch", "--quiet"]);
    if cli.var("AGENT_GIT_PRESERVE_ASKPASS").as_deref() != Some("1") {
        fetch.env_remove("GIT_ASKPASS").env_remove("SSH_ASKPASS");
    }
    let fetched = ade_core::workspace::run(fetch, None, TRANSFER)?;
    if !fetched.status.success() {
        return Err(format!("git fetch failed: {}. Nothing was changed.", String::from_utf8_lossy(&fetched.stderr).trim()));
    }
    let now = status(cli, dir, settings);
    // A network fetch can take long enough to switch branches, edit files or change the upstream.
    if now.branch != before.branch || now.branch != now.default_branch || now.head != before.head || now.upstream != before.upstream {
        return skipped("the checkout changed during fetch");
    }
    // Status in the badge is best-effort. Here an unreadable status must stop the merge.
    if !git(cli, dir, &["status", "--porcelain=v1", "--untracked-files=normal"])?.is_empty() {
        return skipped("the checkout has local changes or untracked files");
    }
    if now.ahead > 0 {
        return skipped("the branch has commits of its own");
    }
    if now.behind == 0 {
        return Ok(ForgeOutcome::done("Already up to date."));
    }
    git(cli, dir, &["merge", "--ff-only", "--quiet", "@{upstream}"])?;
    Ok(ForgeOutcome::done(format!("Pulled {}.", count(now.behind as usize, "commit"))))
}

/// What the side turn that writes a commit message or a pull request is told about style.
pub fn writing_brief(settings: &ForgeSettings, template: Option<&str>) -> String {
    let mut brief = match settings.writing_style {
        WritingStyle::RepoConventions => "Follow the conventions of this repository's recent commits and pull requests.".to_string(),
        WritingStyle::ConventionalCommits => "Use Conventional Commits: `type(scope): summary` in the imperative, under 72 characters.".to_string(),
        WritingStyle::Custom => settings.writing_instructions.trim().to_string(),
    };
    if settings.follow_templates
        && let Some(template) = template
    {
        brief.push_str("\n\nFill in the repository's pull request template for the body, keeping its headings:\n\n");
        brief.push_str(template);
    }
    brief
}

const AGENT_EMAILS: [&str; 7] = ["noreply@anthropic.com", "claude@anthropic.com", "noreply@openai.com", "codex@openai.com", "cursoragent@cursor.com", "copilot@github.com", "noreply@github.com"];
const AGENT_NAMES: [&str; 9] = ["claude code", "claude", "codex", "cursor", "github copilot", "copilot", "opencode", "grok", "antigravity"];
const AGENT_SITES: [&str; 10] = ["claude.ai", "claude.com", "www.anthropic.com", "chatgpt.com", "openai.com", "cursor.com", "github.com", "opencode.ai", "x.ai", "antigravity.google"];

fn agent_author(line: &str) -> bool {
    let Some(rest) = line.get(..15).filter(|prefix| prefix.eq_ignore_ascii_case("co-authored-by:")).map(|_| &line[15..]) else { return false };
    let Some((name, email)) = rest.rsplit_once('<') else { return false };
    let Some(email) = email.strip_suffix('>') else { return false };
    let (name, email) = (name.trim().to_lowercase(), email.to_lowercase());
    // GitHub writes Copilot's trailer with its bot account's numbered noreply address.
    if let Some(number) = email.strip_suffix("+copilot@users.noreply.github.com") {
        return !number.is_empty() && number.chars().all(|c| c.is_ascii_digit());
    }
    // People use GitHub's generic noreply address too: only Copilot's name makes it an agent's.
    AGENT_EMAILS.contains(&email.as_str()) && (email != "noreply@github.com" || name == "copilot" || name == "github copilot")
}

fn generated_by(line: &str) -> bool {
    // `[Claude Code](https://claude.com/claude-code)` reads as its text.
    let mut text = line.trim_start_matches('🤖').trim().to_string();
    if let (Some(open), Some(middle), true) = (text.find('['), text.find("](https://"), text.ends_with(')') || text.ends_with(").") || text.ends_with(")!")) {
        let close = text.rfind(')').unwrap_or(text.len());
        let site = text[middle + 10..close].split('/').next().unwrap_or("").to_lowercase();
        if open < middle && AGENT_SITES.contains(&site.as_str()) {
            text = format!("{}{}{}", &text[..open], &text[open + 1..middle], &text[close + 1..]);
        }
    }
    let text = text.trim_end_matches(['.', '!']).to_lowercase();
    ["generated with ", "generated by "].iter().any(|start| text.strip_prefix(start).is_some_and(|agent| AGENT_NAMES.contains(&agent.trim())))
}

/// `message` without agents' co-author and generated-by lines; human co-authors, code blocks and everything else stay.
pub fn remove_agent_credits(message: &str) -> String {
    let mut fence: Option<(char, usize)> = None;
    let mut removed = false;
    let mut kept: Vec<&str> = Vec::new();
    for line in message.split('\n') {
        let bare = line.trim_end_matches('\r');
        let indented = bare.starts_with("    ") || bare.starts_with('\t');
        let trimmed = bare.trim_start();
        let marker = trimmed.chars().next().filter(|c| *c == '`' || *c == '~').filter(|_| !indented && bare.len() - trimmed.len() <= 3);
        let run = marker.map_or(0, |marker| trimmed.chars().take_while(|c| *c == marker).count());
        if let (Some(marker), true) = (marker, run >= 3) {
            match fence {
                None => fence = Some((marker, run)),
                Some((open, length)) if open == marker && run >= length && trimmed[run..].trim().is_empty() => fence = None,
                Some(_) => {}
            }
            kept.push(line);
            continue;
        }
        let text = bare.trim();
        let text = text.strip_prefix("- ").or_else(|| text.strip_prefix("* ")).unwrap_or(text).trim();
        if fence.is_none() && !indented && (agent_author(text) || generated_by(text)) {
            removed = true;
            continue;
        }
        kept.push(line);
    }
    if !removed {
        return message.to_string();
    }
    while kept.len() > 1 && kept.last().is_some_and(|line| line.trim().is_empty()) {
        kept.pop();
    }
    kept.join("\n")
}
