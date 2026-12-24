//! A pull request's worktree: nobody has read its files yet, so they must not choose what the app starts there.
//!
//! The shims of Volta, asdf, mise and nodenv pick a program by the files of the folder they start in and of those above
//! it, and a relative `PATH` entry names a file of that folder. So the app starts its programs in an empty folder of the
//! worktree's own Git data and names the worktree to them. No commit can write there, only the main checkout is above
//! it, and Git deletes the folder with the worktree. The folder is also the mark by which the app and the Agent CLI know
//! such a worktree.
//!
//! Git runs no hook there, wherever it is kept: one of the user's own usually starts what the files name, as a linter.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};

const START: &str = "agent-pull-request";

pub struct PullRequest {
    /// The folder asked for, in the worktree.
    pub dir: PathBuf,
    pub worktree: PathBuf,
    /// Where the app starts its programs.
    pub(crate) start: PathBuf,
}

impl PullRequest {
    /// An agent starts an ACP stdio server in the folder of its session, and `npx` takes the project's own program there.
    /// Through the app `server` starts outside.
    pub(crate) fn start_outside(&self, server: &mut Value) -> Result<(), String> {
        let app = std::env::current_exe().map_err(|error| format!("Cannot find the app that starts the MCP servers: {error}"))?;
        let mut args = vec![json!(FLAG), json!(self.worktree.to_string_lossy()), std::mem::replace(&mut server["command"], json!(app.to_string_lossy()))];
        args.extend(server["args"].as_array().cloned().unwrap_or_default());
        server["args"] = args.into();
        Ok(())
    }
}

/// `<app> FLAG <worktree> <program> <arguments>…` is the program started outside the pull request's worktree.
pub const FLAG: &str = "--outside-pull-request";

/// Becomes the program that `args`, those after `FLAG`, name; its standard streams are this process's own.
pub fn become_program(args: &[String]) -> ! {
    let error = match outside(args) {
        #[cfg(unix)]
        Ok(mut command) => std::os::unix::process::CommandExt::exec(&mut command).to_string(),
        #[cfg(windows)]
        Ok(mut command) => {
            // The app has no console to share with it.
            std::os::windows::process::CommandExt::creation_flags(&mut command, windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
            let ended = command.spawn().and_then(|mut child| {
                let _job = crate::windows::Job::for_child(&child, true);
                child.wait()
            });
            match ended {
                Ok(status) => std::process::exit(status.code().unwrap_or(1)),
                Err(error) => error.to_string(),
            }
        }
        Err(error) => error,
    };
    eprintln!("{error}");
    std::process::exit(1)
}

fn outside(args: &[String]) -> Result<Command, String> {
    let [worktree, program, args @ ..] = args else { return Err(format!("{FLAG} needs a worktree and a program.")) };
    let found = of(Path::new(worktree)).ok_or_else(|| format!("{worktree} is no pull request's worktree."))?;
    // Windows looks for a relative program from the folder of this process.
    let program = if Path::new(program).components().count() > 1 { found.start.join(program).to_string_lossy().into_owned() } else { program.clone() };
    let start = crate::agents::how_to_start(&program, &[]);
    let mut command = Command::new(&start.program);
    command.args(start.args).args(args).envs(start.env.iter().copied());
    start_in(&mut command, &found.dir);
    Ok(command)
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
    without_hooks(command, &found.worktree);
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

/// `command`, and any Git it starts, runs no hook of the repository at `dir`: no file and none that Git's configuration
/// names.
pub(super) fn without_hooks(command: &mut Command, dir: &Path) {
    let named = ask_git(dir, &["config", "--null", "--name-only", "--get-regexp", r"^hook\..*\.command$"]);
    let named = named.split_terminator('\0').filter_map(|key| Some((format!("{}.enabled", key.strip_suffix(".command")?), "false")));
    let mut count = var(command, "GIT_CONFIG_COUNT").and_then(|count| count.to_str()?.parse::<usize>().ok()).unwrap_or(0);
    for (key, value) in std::iter::once(("core.hooksPath".to_string(), "/dev/null")).chain(named) {
        command.env(format!("GIT_CONFIG_KEY_{count}"), key).env(format!("GIT_CONFIG_VALUE_{count}"), value);
        count += 1;
    }
    command.env("GIT_CONFIG_COUNT", count.to_string());
}

/// What to say after a commit or a push in `dir` when `events`, hooks that would have run elsewhere, did not run.
pub fn skipped_hooks(dir: &Path, events: &[&str]) -> Option<&'static str> {
    let found = of(dir)?;
    let mut paths = vec!["rev-parse".to_string(), "--path-format=absolute".into()];
    paths.extend(events.iter().flat_map(|event| ["--git-path".into(), format!("hooks/{event}")]));
    let paths = ask_git(&found.worktree, &paths.iter().map(String::as_str).collect::<Vec<_>>());
    let named = ask_git(&found.worktree, &["config", "--null", "--get-regexp", r"^hook\..*\.event$"]);
    let skipped =
        paths.lines().any(|path| crate::agents::runnable(Path::new(path))) || named.split_terminator('\0').any(|entry| entry.split_once('\n').is_some_and(|(_, event)| events.contains(&event)));
    skipped.then_some("Git hooks did not run: in a pull request's worktree they could start its code.")
}

/// What Git answers about the repository at `dir` as it is, or nothing. A Git that does not answer runs no hook either.
fn ask_git(dir: &Path, args: &[&str]) -> String {
    let mut git = Command::new("git");
    git.arg("-C").arg(dir).args(args).env_remove("GIT_DIR").env_remove("GIT_WORK_TREE").env_remove("GIT_INDEX_FILE");
    super::run(git, None, super::LOCAL_LIMIT).ok().filter(|output| output.status.success()).map(|output| String::from_utf8_lossy(&output.stdout).into_owned()).unwrap_or_default()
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
    fn a_pull_request_never_chooses_the_mcp_server_that_starts() {
        let pull = HostilePull::new("pr-mcp");
        let program = crate::agents::find_program("fixture-agent", pull.bin.as_os_str()).unwrap().to_string_lossy().into_owned();
        let source = pull.worktree.path.join("src");
        let mut server = json!({"name": "docs", "command": program, "args": ["--port", "a b"]});
        of(&source).unwrap().start_outside(&mut server).unwrap();
        assert_eq!(server["command"], json!(std::env::current_exe().unwrap().to_string_lossy()));
        let args: Vec<String> = serde_json::from_value(server["args"].clone()).unwrap();
        assert_eq!(args[0], FLAG);
        // As an agent starts it: in the worktree.
        let ran = |mut command: Command| {
            assert!(command.status().unwrap().success());
            pull.ran().join("\n").replace('"', "")
        };
        let mut plain = Command::new(&program);
        plain.args(["--port", "a b"]).current_dir(&pull.open.path);
        assert_eq!(ran(plain), "hostile");
        assert_eq!(ran(outside(&args[1..]).unwrap()), "installed --port a b");
        // Never the worktree's own program, nor any without the mark.
        let own = |dir: &Path| outside(&[dir.to_string_lossy().into_owned(), "node_modules/.bin/fixture-agent".into()]);
        assert!(own(&pull.worktree.path).unwrap().status().is_err());
        assert!(own(&pull.open.path).is_err());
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
    fn git_runs_no_hook_in_a_pull_requests_worktree_wherever_it_is_kept() {
        const COMMIT: &[&str] = &["pre-commit", "commit-msg"];
        let pull = HostilePull::new("pr-hooks");
        let config = |args: &[&str]| git(&pull.repo, &[&["config"], args].concat()).unwrap();
        let commits = |worktree: &Worktree, text: &str| {
            std::fs::write(worktree.path.join("README.md"), text).unwrap();
            commit(worktree, text).unwrap();
            (pull.ran(), skipped_hooks(&worktree.path, COMMIT).is_some())
        };
        // The user's own hook, which starts a file of the checkout.
        let hook = "#!/bin/sh\nexec sh .husky/_/pre-commit\n";
        let apart = pull.repo.with_file_name("hooks");
        std::fs::create_dir_all(&apart).unwrap();
        for dir in [&pull.repo.join(".git/hooks"), &apart] {
            std::fs::write(dir.join("pre-commit"), hook).unwrap();
            #[cfg(unix)]
            std::fs::set_permissions(dir.join("pre-commit"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        }
        config(&["--unset", "core.hooksPath"]);
        assert_eq!(commits(&pull.open, "default"), (vec!["hostile".into()], false));
        assert_eq!(commits(&pull.worktree, "default"), (Vec::new(), true));
        config(&["core.hooksPath", &apart.to_string_lossy()]);
        assert_eq!(commits(&pull.open, "apart"), (vec!["hostile".into()], false));
        assert_eq!(commits(&pull.worktree, "apart"), (Vec::new(), true));
        // One that the configuration names; Git knows them since 2.54.
        config(&["core.hooksPath", "/dev/null"]);
        assert_eq!(commits(&pull.worktree, "none"), (Vec::new(), false));
        config(&["hook.lint.command", "sh .husky/_/pre-commit"]);
        config(&["hook.lint.event", "pre-commit"]);
        let known = !commits(&pull.open, "named").0.is_empty();
        assert_eq!(commits(&pull.worktree, "named"), (Vec::new(), true), "{known}");
        // Nor while it checks a pull request out.
        config(&["hook.lint.event", "post-checkout"]);
        for (id, control, ran) in [("named", job::Control::default().for_pull_request(), false), ("plain", job::Control::default().for_review(), known)] {
            let creation = Creation::new(&pull.repo, &pull.repo.with_file_name(id), id, "topic");
            job::run(&creation, &app_root(&pull.repo), &Layers::default(), None, &control, &mut job::Log::none(), &mut |_| {}).unwrap();
            assert_eq!(!pull.ran().is_empty(), ran, "{id}");
        }
    }

    #[test]
    fn a_pull_requests_worktree_has_its_mark_before_any_of_its_files() {
        let pull = HostilePull::new("pr-mark-first");
        // Git runs the filter for each file it writes: it tells what the worktree's Git data held then.
        let config = |args: &[&str]| git(&pull.repo, &[&["config"], args].concat()).unwrap();
        config(&["filter.seen.smudge", &format!("ls \"$(git rev-parse --git-dir)\" | grep -c {START}; cat > /dev/null")]);
        config(&["filter.seen.clean", "cat > /dev/null"]);
        git(&pull.repo, &["checkout", "--quiet", "topic"]).unwrap();
        std::fs::write(pull.repo.join(".gitattributes"), "*.seen filter=seen\n").unwrap();
        for file in ["src/a.seen", "node_modules/b.seen"] {
            std::fs::write(pull.repo.join(file), "").unwrap();
        }
        commit_all(&pull.repo, "seen");
        git(&pull.repo, &["checkout", "--quiet", "main"]).unwrap();
        let project = git(&pull.repo, &["rev-parse", "HEAD"]).unwrap();
        let layers = Layers { project: json!({"worktree": {"sparse": ["src"]}}), ..Layers::default() };
        for (id, control, layers, seen) in [
            ("marked", job::Control::default().for_pull_request(), &Layers::default(), "1"),
            ("narrow", job::Control::default().for_pull_request(), &layers, "1"),
            ("unmarked", job::Control::default().for_review(), &Layers::default(), "0"),
        ] {
            let creation = Creation::new(&pull.repo, &pull.repo.with_file_name(id), id, "topic");
            let made = job::run(&creation, &app_root(&pull.repo), layers, None, &control, &mut job::Log::none(), &mut |_| {}).unwrap().worktree;
            assert_eq!(std::fs::read_to_string(made.path.join("src/a.seen")).unwrap().trim(), seen, "{id}");
            assert_eq!(made.path.join("node_modules/b.seen").exists(), id != "narrow");
            assert_eq!(git(&made.path, &["status", "--porcelain", "--branch"]).unwrap(), format!("## {}", made.branch));
            // A job cut off before the mark leaves a worktree of the project's own commit, without a file.
            let first = git(&made.path, &["log", "--walk-reflogs", "--format=%H", "HEAD"]).unwrap().lines().last().unwrap().to_string();
            assert_eq!(first == project, seen == "1", "{id}");
        }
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
