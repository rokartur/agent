//! A pull request's worktree: nobody has read its files yet, so they must not choose what the app starts there.
//!
//! The shims of Volta, asdf, mise and nodenv pick a program by the files of the folder they start in and of those above
//! it. A relative `PATH` entry and a relative `core.hooksPath` name files of that folder as well. So the app starts its
//! programs in an empty folder of the worktree's own Git data and names the worktree to them. No commit can write there,
//! only the main checkout is above it, and Git deletes the folder with the worktree. The folder is also the mark by
//! which the app and the Agent CLI know such a worktree.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

const START: &str = "agent-pull-request";

pub struct PullRequest {
    /// The folder asked for, in the worktree.
    pub dir: PathBuf,
    pub worktree: PathBuf,
    /// Where the app starts its programs.
    pub(super) start: PathBuf,
}

/// Where Git keeps what belongs to the linked worktree at `worktree` alone.
fn data(worktree: &Path) -> Option<PathBuf> {
    let link = std::fs::read_to_string(worktree.join(".git")).ok()?;
    Some(worktree.join(link.trim().strip_prefix("gitdir:")?.trim()))
}

/// Marks the linked worktree at `worktree`; one marked already stays so.
pub fn mark(worktree: &Path) -> Result<(), String> {
    let start = data(worktree).ok_or("Git made no linked worktree.")?.join(START);
    std::fs::create_dir_all(&start).map_err(|error| format!("Cannot create {}: {error}", start.display()))
}

/// The pull request's worktree that holds `dir`.
pub fn of(dir: &Path) -> Option<PullRequest> {
    let dir = super::canonicalize(dir).ok()?;
    let (worktree, start) = dir.ancestors().find_map(|above| Some((above.to_path_buf(), super::canonicalize(data(above)?.join(START)).ok()?)))?;
    Some(PullRequest { dir, worktree, start })
}

/// Starts `command` in `dir`. For a pull request's worktree it starts outside, and the caller names the folder to it.
/// To call once the command has its environment.
pub fn start_in(command: &mut Command, dir: &Path) -> Option<PullRequest> {
    let Some(found) = of(dir) else {
        command.current_dir(dir);
        return None;
    };
    command.current_dir(&found.start);
    // Windows looks for a program in the current folder first, also when an agent starts one in the worktree.
    #[cfg(windows)]
    command.envs(crate::agents::NOT_IN_THE_CURRENT_FOLDER.iter().copied());
    let path = var(command, "PATH").unwrap_or_default();
    let entries: Vec<PathBuf> = std::env::split_paths(&path).collect();
    // Only then: on macOS a `PATH` of its own makes std fork, where it would call posix_spawn.
    if entries.iter().any(|entry| !entry.is_absolute())
        && let Ok(path) = std::env::join_paths(entries.iter().filter(|entry| entry.is_absolute()))
    {
        command.env("PATH", path);
    }
    if hooks_in_worktree(&found.start) {
        let count = var(command, "GIT_CONFIG_COUNT").and_then(|count| count.to_str()?.parse::<usize>().ok()).unwrap_or(0);
        command.env("GIT_CONFIG_COUNT", (count + 1).to_string());
        command.env(format!("GIT_CONFIG_KEY_{count}"), "core.hooksPath").env(format!("GIT_CONFIG_VALUE_{count}"), "/dev/null");
    }
    Some(found)
}

/// `git` for the repository of `dir`.
pub fn git_in(dir: &Path) -> Command {
    let mut command = Command::new("git");
    if let Some(found) = start_in(&mut command, dir) {
        command.arg("-C").arg(found.dir);
    }
    command
}

/// Refuses `name`, which works in the folder it starts in and so cannot start outside a pull request's worktree.
pub fn refuse(dir: &Path, name: &str) -> Result<(), String> {
    if of(dir).is_none() {
        return Ok(());
    }
    Err(format!("{name} works only in the folder it starts in, and there the pull request's files could choose what starts instead. Choose another agent for this pull request."))
}

/// The value `command` will see.
fn var(command: &Command, name: &str) -> Option<OsString> {
    let same = |key: &std::ffi::OsStr| if cfg!(windows) { key.eq_ignore_ascii_case(name) } else { key == name };
    command.get_envs().filter(|(key, _)| same(key)).last().map_or_else(|| std::env::var_os(name), |(_, value)| value.map(OsString::from))
}

/// Git takes a relative `core.hooksPath`, as husky sets it, from the worktree.
fn hooks_in_worktree(start: &Path) -> bool {
    let mut git = Command::new("git");
    git.current_dir(start).args(["config", "--type=path", "--get", "core.hooksPath"]).env_remove("GIT_DIR").env_remove("GIT_WORK_TREE").env_remove("GIT_INDEX_FILE");
    // A Git that does not answer runs no hook either.
    super::run(git, None, super::LOCAL_LIMIT).is_ok_and(|output| {
        let hooks = String::from_utf8_lossy(&output.stdout);
        output.status.success() && !hooks.trim().is_empty() && !Path::new(hooks.trim()).is_absolute()
    })
}

#[cfg(test)]
mod tests {
    use super::super::test_support::*;
    use super::super::*;
    use super::*;
    use crate::agents::{Launch, attach, rpc::Rpc, terminal};

    #[test]
    fn a_pull_request_never_chooses_the_agent_program_that_starts() {
        let pull = HostilePull::new("pr-agents");
        let env = [("PATH".to_string(), pull.path.clone())];
        let session = |dir: &Path| {
            let (rpc, stdout) = Rpc::spawn(&["fixture-agent".into(), "acp".into()], &dir.to_string_lossy(), &env).unwrap();
            std::io::read_to_string(stdout).unwrap();
            rpc.kill().join().unwrap();
            pull.ran()
        };
        let server = |dir: &Path| {
            attach::start_server("fixture-agent", &["--resume", "x"], &dir.to_string_lossy(), env.to_vec()).unwrap();
            let mut ran = Vec::new();
            wait_for("the server", || {
                ran = pull.ran();
                !ran.is_empty()
            });
            ran
        };
        let source = pull.worktree.path.join("src");
        // The premise: started in the files, the shim runs theirs.
        assert_eq!((session(&pull.open.path), server(&pull.open.path)), (vec!["hostile".into()], vec!["hostile".into()]));
        assert_eq!(session(&pull.worktree.path), ["installed acp"]);
        assert_eq!(session(&source), ["installed acp"]);
        assert_eq!(server(&source), [format!("installed serve --cwd {} --resume x", source.display())]);

        // An agent that takes no folder does not start at all.
        let cwd = pull.worktree.path.to_string_lossy().into_owned();
        for script in ["ade-pi.mjs", "ade-muse.mjs"] {
            let error = Rpc::spawn(&["fixture-agent".into(), format!("/app/{script}")], &cwd, &env).err().unwrap();
            assert!(error.contains("works only in the folder it starts in"), "{error}");
        }
        let launch = Launch { env: env.to_vec(), ..Launch::default() };
        assert!(terminal::start(&["fixture-agent".into()], &launch, &cwd, "", async_channel::unbounded().0).is_err());
        assert_eq!(pull.ran(), [""; 0]);
    }

    #[test]
    fn a_relative_path_entry_does_not_lead_into_a_pull_requests_worktree() {
        let pull = HostilePull::new("pr-path");
        let own = PathBuf::from("node_modules/.bin");
        let path = std::env::join_paths(std::iter::once(own.clone()).chain(std::env::split_paths(&pull.path))).unwrap().into_string().unwrap();
        let shown = |dir: &Path| {
            let print: [&str; 3] = if cfg!(windows) { ["cmd", "/c", "echo %PATH%"] } else { ["sh", "-c", "echo \"$PATH\""] };
            let (rpc, stdout) = Rpc::spawn(&print.map(String::from), &dir.to_string_lossy(), &[("PATH".into(), path.clone())]).unwrap();
            let shown = std::io::read_to_string(stdout).unwrap();
            rpc.kill().join().unwrap();
            std::env::split_paths(shown.trim()).collect::<Vec<_>>()
        };
        assert!(shown(&pull.open.path).contains(&own));
        let kept = shown(&pull.worktree.path);
        assert!(!kept.contains(&own) && kept.contains(&pull.bin), "{kept:?}");
    }

    #[test]
    fn git_and_gh_reach_a_pull_requests_worktree_without_its_hooks_and_the_mark_goes_with_it() {
        let pull = HostilePull::new("pr-git");
        let (path, source) = (&pull.worktree.path, pull.worktree.path.join("src"));
        assert_eq!(git(&source, &["rev-parse", "--show-prefix"]).unwrap(), "src/");
        assert_eq!(git(&source, &["branch", "--show-current"]).unwrap(), pull.worktree.branch);
        let edit = |worktree: &Worktree| {
            std::fs::write(worktree.path.join("README.md"), "changed\n").unwrap();
            assert_eq!(uncommitted(&worktree.path).unwrap(), ["README.md"]);
            commit(worktree, "change").unwrap();
            pull.ran()
        };
        assert!(edit(&pull.open).contains(&"hostile".to_string()));
        assert_eq!(edit(&pull.worktree), [""; 0]);

        // `gh` asks Git for the checkout and the branch it is about.
        let asked = |args: &[&str]| {
            let mut command = gh_command("git", &source);
            command.args(args);
            String::from_utf8(run(command, None, LOCAL_LIMIT).unwrap().stdout).unwrap().trim().to_string()
        };
        assert_eq!(git_path(&asked(&["rev-parse", "--show-toplevel"])), canonicalize(path).unwrap());
        assert_eq!(asked(&["symbolic-ref", "--short", "HEAD"]), pull.worktree.branch);
        #[cfg(unix)]
        for (dir, ran) in [(&pull.open.path, "hostile"), (path, "installed pr view")] {
            let mut command = gh_command(&pull.bin.join("gh").to_string_lossy(), dir);
            command.args(["pr", "view"]);
            run(command, None, LOCAL_LIMIT).unwrap();
            assert_eq!(pull.ran(), [ran]);
        }

        let mark = of(&source).unwrap().start;
        assert!(mark.is_dir() && of(&pull.open.path).is_none() && of(&pull.repo).is_none());
        // Windows deletes no folder that a program still works in.
        #[cfg(windows)]
        Command::new("ping").args(["-n", "3", "127.0.0.1"]).current_dir(&mark).stdout(Stdio::null()).spawn().unwrap();
        let risk = at_risk(&pull.worktree).unwrap();
        assert!(matches!(discard(&pull.worktree, &risk, None, &app_root(&pull.repo), &Layers::default()).unwrap(), Discard::Removed(None)));
        assert!(!path.exists() && !mark.exists());
    }

    #[test]
    fn no_script_of_the_project_runs_on_its_own_in_a_pull_requests_worktree() {
        let pull = HostilePull::new("pr-scripts");
        let root = app_root(&pull.repo);
        let script = "echo ran >> \"$ADE_REPO/../scripts\"";
        std::fs::write(pull.repo.join("agent.json"), serde_json::json!({"scripts": {"cleanup": script}}).to_string()).unwrap();
        std::fs::write(pull.repo.join("t3.json"), serde_json::json!({"scripts": [{"name": "Settle", "command": script, "runOnSettle": true}]}).to_string()).unwrap();
        approve(&root, &pull.repo, script).unwrap();
        let end = |worktree: &Worktree| {
            let settled = job::run_settle(&root, &worktree.path, &Layers::default(), &job::Control::default(), &mut job::Log::none()).unwrap();
            assert!(matches!(discard(worktree, &[], None, &root, &Layers::default()).unwrap(), Discard::Removed(None)));
            let ran = std::fs::read_to_string(pull.repo.with_file_name("scripts")).unwrap_or_default();
            (settled.results.len(), ran.lines().count())
        };
        assert_eq!(end(&pull.worktree), (0, 0));
        assert_eq!(end(&pull.open), (1, 2));
    }
}
