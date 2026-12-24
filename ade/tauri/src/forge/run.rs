//! The programs forge runs: a fixed list, never a name the page gives. Each call names its `Program`, and a value the
//! user typed goes in as `--flag=value` or after `--`, so text that starts with `-` stays text.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use ade_core::workspace::pull_request::start_in;
use serde_json::Value;

/// A read: a slow network fails the call instead of holding the view.
pub const READ: Duration = Duration::from_secs(20);
/// A merge, a review or a comment: the host may wait on its merge queue.
pub const WRITE: Duration = Duration::from_secs(120);
/// A push or a pull of a large branch.
pub const TRANSFER: Duration = Duration::from_secs(600);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Program {
    Git,
    Gh,
    Glab,
    Fj,
    Gt,
    Az,
    Cafe,
    Origin,
    Src,
    /// Linear's and Jira's HTTP APIs; the token goes in on stdin as a config file.
    Curl,
    /// macOS: reads a `keychain:<service>` reference.
    Security,
    /// 1Password: reads an `op://` reference.
    Op,
}

impl Program {
    pub fn name(self) -> &'static str {
        match self {
            Program::Git => "git",
            Program::Gh => "gh",
            Program::Glab => "glab",
            Program::Fj => "fj",
            Program::Gt => "gt",
            Program::Az => "az",
            Program::Cafe => "cafe",
            Program::Origin => "origin",
            Program::Src => "src",
            Program::Curl => "curl",
            Program::Security => "security",
            Program::Op => "op",
        }
    }
}

/// How forge reaches its programs and the environment: the app's own, or a test's fakes.
#[derive(Clone, Default)]
pub struct Cli {
    /// Tests: the folder their fake programs are in. Otherwise programs come from `PATH`.
    pub bin: Option<PathBuf>,
    /// Added to each call's environment: the chosen account's token.
    pub env: Vec<(String, String)>,
    /// Tests: the environment forge reads instead of the app's.
    pub vars: Option<Vec<(String, String)>>,
    /// Set to stop the call running now; its process group is killed.
    pub cancel: Option<Arc<AtomicBool>>,
}

impl Cli {
    pub fn var(&self, name: &str) -> Option<String> {
        let value = match &self.vars {
            Some(vars) => vars.iter().find(|(key, _)| key == name).map(|(_, value)| value.clone()),
            None => std::env::var(name).ok(),
        };
        value.filter(|value| !value.trim().is_empty())
    }

    pub fn with_env(&self, name: &str, value: String) -> Cli {
        let mut cli = self.clone();
        cli.env.retain(|(key, _)| key != name);
        cli.env.push((name.to_string(), value));
        cli
    }

    /// `program` in `dir`: it cannot prompt, and it ignores the repository of a hook the app was started from.
    pub fn command(&self, program: Program, dir: &Path) -> Command {
        let mut command = match &self.bin {
            #[cfg(windows)]
            _ if program == Program::Az => azure_cli(self.bin.as_deref()),
            Some(bin) => Command::new(bin.join(program.name())),
            None => Command::new(program.name()),
        };
        if program != Program::Op {
            for key in ade_core::agents::onepassword::private_environment() {
                command.env_remove(key);
            }
        }
        // Windows starts a program of its own, as its curl, before one on `PATH`, unless the call names `PATH` itself.
        #[cfg(windows)]
        if let Some(path) = std::env::var_os("PATH") {
            command.env("PATH", path);
        }
        command.env_remove("GIT_DIR").env_remove("GIT_WORK_TREE").env_remove("GIT_INDEX_FILE");
        match start_in(&mut command, dir) {
            Some(found) if program == Program::Git => command.arg("-C").arg(found.dir),
            Some(found) => command.env("GIT_WORK_TREE", found.worktree),
            None => &mut command,
        };
        command.env("GIT_TERMINAL_PROMPT", "0").env("GH_PROMPT_DISABLED", "1").env("GH_NO_UPDATE_NOTIFIER", "1").env("GLAB_NO_PROMPT", "1");
        // The account chosen for a host applies to gh alone. Git and its
        // transport helpers keep the user's own credential configuration.
        if program == Program::Gh {
            for (name, value) in &self.env {
                command.env(name, value);
            }
        }
        command
    }

    /// Runs `program`, whatever its exit status. `Err` when it is missing, ran past `limit` or was cancelled.
    pub fn run(&self, program: Program, dir: &Path, args: &[&str], input: Option<&[u8]>, limit: Duration) -> Result<Output, String> {
        let mut command = self.command(program, dir);
        command.args(args);
        let result = match &self.cancel {
            Some(cancel) => run_cancellable(command, limit, cancel),
            None => ade_core::workspace::run(command, input, limit),
        };
        result.map_err(|error| if missing(&error) { not_installed(program) } else { self.redact(&error) })
    }

    /// Its stdout, or what it said went wrong.
    pub fn text(&self, program: Program, dir: &Path, args: &[&str], limit: Duration) -> Result<String, String> {
        let output = self.run(program, dir, args, None, limit)?;
        if output.status.success() {
            return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
        }
        Err(self.failed(program, args, &output))
    }

    pub fn json(&self, program: Program, dir: &Path, args: &[&str]) -> Result<Value, String> {
        let text = self.text(program, dir, args, READ)?;
        serde_json::from_str(&text).map_err(|error| format!("{} {} printed no JSON: {error}", program.name(), named(args)))
    }

    pub fn failed(&self, program: Program, args: &[&str], output: &Output) -> String {
        let said = String::from_utf8_lossy(&output.stderr);
        let said = if said.trim().is_empty() { String::from_utf8_lossy(&output.stdout) } else { said };
        self.redact(&format!("{} {} failed: {}", program.name(), named(args), said.trim()))
    }

    /// `text` without the tokens this `Cli` carries: an error goes to the page and the log.
    pub fn redact(&self, text: &str) -> String {
        let mut text = text.to_string();
        for (_, value) in &self.env {
            if value.len() >= 8 {
                text = text.replace(value.as_str(), "[secret]");
            }
        }
        text
    }
}

/// `az` on Windows is a batch file that starts the Python beside it. That Python is started here instead, in UTF-8: the
/// batch file's `-I` makes it ignore `PYTHONUTF8`, and the system's code page loses text that `az` reads and prints.
/// Another install keeps its batch file, which is found by its whole name only, or `az.exe`. pip's runs a bare `python`.
#[cfg(windows)]
fn azure_cli(bin: Option<&Path>) -> Command {
    let dirs = bin.map_or_else(|| std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).collect(), |bin| vec![bin.to_path_buf()]);
    let Some(launcher) = dirs.iter().map(|dir| dir.join("az.cmd")).find(|path| path.is_file()) else {
        return bin.map_or_else(|| Command::new("az"), |bin| Command::new(bin.join("az")));
    };
    let Some((python, installer)) = azure_python(&launcher) else { return ade_core::agents::command(&launcher.to_string_lossy()) };
    let mut command = Command::new(python);
    // `AZ_INSTALLER` is what the batch file sets.
    command.args(["-X", "utf8", "-IBm", "azure.cli"]).env("AZ_INSTALLER", installer);
    command
}

/// The Python that Microsoft's `az.cmd` starts, and which of its two installs that is.
#[cfg(any(windows, test))]
fn azure_python(launcher: &Path) -> Option<(PathBuf, &'static str)> {
    let dir = launcher.parent()?;
    let installer = match dir.file_name()?.to_str()?.to_ascii_lowercase().as_str() {
        "wbin" => "MSI",
        "bin" => "ZIP",
        _ => return None,
    };
    let install = dir.parent()?;
    // Another tool's `bin` beside a Python is not the Azure CLI.
    let python = install.join("python.exe");
    (python.is_file() && install.join("Lib/site-packages/azure/cli").is_dir()).then_some((python, installer))
}

/// The subcommand, without the values after it: an error names `gh pr merge`, not the body the user typed.
fn named(args: &[&str]) -> String {
    args.iter().take(2).filter(|arg| !arg.starts_with('-')).copied().collect::<Vec<_>>().join(" ")
}

fn missing(error: &str) -> bool {
    error.contains("No such file or directory") || error.contains("os error 2") || error.contains("cannot find the file") || error.contains("program not found")
}

pub fn not_installed(program: Program) -> String {
    let how = match program {
        Program::Git => "Install Git",
        Program::Gh => "Install the GitHub CLI (https://cli.github.com) and run `gh auth login`",
        Program::Glab => "Install the GitLab CLI (https://gitlab.com/gitlab-org/cli) and run `glab auth login`",
        Program::Fj => "Install `fj` (https://codeberg.org/forgejo-contrib/forgejo-cli)",
        Program::Gt => "Install `gt` (https://gitea.com/gitea/cli)",
        Program::Az => "Install the Azure CLI, run `az extension add --name azure-devops`, then `az login`",
        Program::Cafe => "Install `@gitcafe/cli` and run `cafe auth login`",
        Program::Origin => "Install the Origin CLI and run `origin auth login`",
        Program::Src => "Install `src` and run `src auth login --web`",
        Program::Curl => "Install curl",
        Program::Security => "Use a Mac, or an op:// reference",
        Program::Op => "Install the 1Password CLI (`op`)",
    };
    format!("{} is not installed. {how}, then click Rescan in Settings → Source control & issues.", program.name())
}

fn run_cancellable(mut command: Command, limit: Duration, cancel: &AtomicBool) -> Result<Output, String> {
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    // A group of its own, so Cancel reaches the helpers `git push` starts. `process_group`, not `pre_exec`, which
    // can block forever in a CEF process.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    #[cfg(windows)]
    ade_core::windows::ask_on_no_console(&mut command);
    let mut child = command.spawn().map_err(|error| error.to_string())?;
    let read = |mut pipe: Box<dyn Read + Send>| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            _ = pipe.read_to_end(&mut bytes);
            bytes
        })
    };
    let stdout = read(Box::new(child.stdout.take().expect("stdout is piped")));
    let stderr = read(Box::new(child.stderr.take().expect("stderr is piped")));
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|error| error.to_string())? {
            break status;
        }
        let cancelled = cancel.load(Ordering::SeqCst);
        if cancelled || started.elapsed() > limit {
            kill_group(child.id());
            _ = child.kill();
            _ = child.wait();
            return Err(if cancelled { CANCELLED.to_string() } else { format!("It ran past {} s and was stopped.", limit.as_secs()) });
        }
        std::thread::sleep(Duration::from_millis(40));
    };
    Ok(Output { status, stdout: stdout.join().unwrap_or_default(), stderr: stderr.join().unwrap_or_default() })
}

pub const CANCELLED: &str = "cancelled";

fn kill_group(id: u32) {
    #[cfg(unix)]
    {
        _ = Command::new("/bin/kill").args(["-TERM", "--", &format!("-{id}")]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    }
    #[cfg(windows)]
    {
        _ = Command::new("taskkill").args(["/T", "/F", "/PID", &id.to_string()]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    }
}

/// `git` in `dir`: its stdout without the last newline.
pub fn git(cli: &Cli, dir: &Path, args: &[&str]) -> Result<String, String> {
    cli.text(Program::Git, dir, args, READ).map(|text| text.trim_end_matches('\n').to_string())
}

/// `git` in `dir` when it may fail without that being an error: `None` then.
pub fn git_ok(cli: &Cli, dir: &Path, args: &[&str]) -> Option<String> {
    git(cli, dir, args).ok()
}

#[cfg(test)]
mod tests {
    use super::azure_python;

    #[test]
    fn only_microsofts_az_launcher_leads_to_the_python_beside_it() {
        let home = tempfile::tempdir().unwrap();
        let launcher = |dir: &str| home.path().join(dir).join("az.cmd");
        for dir in ["CLI2/wbin", "zip/bin", "zip/scripts", "tool/bin"] {
            std::fs::create_dir_all(home.path().join(dir)).unwrap();
        }
        for install in ["CLI2", "zip", "tool"] {
            std::fs::write(home.path().join(install).join("python.exe"), "").unwrap();
        }
        for install in ["CLI2", "zip"] {
            std::fs::create_dir_all(home.path().join(install).join("Lib/site-packages/azure/cli")).unwrap();
        }
        assert_eq!(azure_python(&launcher("CLI2/wbin")), Some((home.path().join("CLI2/python.exe"), "MSI")));
        assert_eq!(azure_python(&launcher("zip/bin")), Some((home.path().join("zip/python.exe"), "ZIP")));
        assert_eq!((azure_python(&launcher("zip/scripts")), azure_python(&launcher("tool/bin"))), (None, None));
    }
}

#[cfg(test)]
mod pull_request_tests {
    use super::*;

    #[test]
    fn a_pull_request_never_chooses_the_forge_tool_that_starts() {
        let pull = ade_core::workspace::test_support::HostilePull::new("pr-forge");
        // Windows starts only `az` from a batch file.
        let program = if cfg!(windows) { Program::Az } else { Program::Gh };
        let cli = Cli { bin: Some(pull.bin.clone()), ..Cli::default() };
        for (dir, ran) in [(&pull.open.path, "hostile"), (&pull.worktree.path, "installed pr list")] {
            cli.run(program, dir, &["pr", "list"], None, READ).unwrap();
            assert_eq!(pull.ran(), [ran]);
        }
        let git = Cli::default();
        let source = pull.worktree.path.join("src");
        assert_eq!(git.text(Program::Git, &source, &["rev-parse", "--show-prefix"], READ).unwrap().trim(), "src/");
        std::fs::write(source.join("lib.rs"), "changed\n").unwrap();
        git.text(Program::Git, &source, &["add", "--all"], READ).unwrap();
        assert_eq!(pull.ran(), [""; 0]);
        assert_eq!(git.text(Program::Git, &pull.worktree.path, &["diff", "--cached", "--name-only"], READ).unwrap().trim(), "src/lib.rs");
    }

    #[test]
    fn a_commit_and_a_push_from_a_pull_requests_worktree_say_that_their_hooks_did_not_run() {
        use crate::forge::git::{ForgeGitAction, act};
        let pull = ade_core::workspace::test_support::HostilePull::new("pr-forge-note");
        let (cli, settings) = (Cli::default(), Default::default());
        let remote = pull.repo.with_file_name("remote.git").to_string_lossy().into_owned();
        cli.text(Program::Git, &pull.repo, &["init", "--quiet", "--bare", &remote], READ).unwrap();
        cli.text(Program::Git, &pull.repo, &["remote", "add", "origin", &remote], READ).unwrap();
        let noted = |dir: &Path, action| {
            let outcome = act(&cli, dir, &settings, action, None).unwrap();
            assert!(outcome.done, "{outcome:?}");
            outcome.message.contains("hooks did not run")
        };
        for (dir, hooks) in [(&pull.open.path, true), (&pull.worktree.path, false)] {
            std::fs::write(dir.join("src/lib.rs"), "changed\n").unwrap();
            pull.ran();
            assert_eq!(noted(dir, ForgeGitAction::Commit { message: "Change".into(), paths: Vec::new(), push: true, branch: String::new() }), !hooks);
            assert_eq!(!pull.ran().is_empty(), hooks);
            // No pre-push hook is kept, so none was skipped.
            assert!(!noted(dir, ForgeGitAction::Push));
        }
    }

    #[test]
    fn a_push_from_a_pull_requests_worktree_uploads_its_git_lfs_files_to_the_projects_own_server() {
        use crate::forge::git::{ForgeGitAction, act};
        let pull = ade_core::workspace::test_support::HostilePull::new("pr-forge-lfs");
        let (cli, settings, dir) = (Cli::default(), Default::default(), &pull.worktree.path);
        let git = |args: &[&str]| cli.text(Program::Git, &pull.repo, args, READ);
        if git(&["lfs", "version"]).is_err() && std::env::var_os("CI").is_none() {
            eprintln!("skipped: git-lfs is not installed");
            return;
        }
        let remote = pull.repo.with_file_name("remote.git");
        git(&["init", "--quiet", "--bare", &remote.to_string_lossy()]).unwrap();
        git(&["remote", "add", "origin", &remote.to_string_lossy()]).unwrap();
        git(&["lfs", "install", "--local", "--skip-repo"]).unwrap();
        std::fs::write(dir.join(".gitattributes"), "*.png filter=lfs diff=lfs merge=lfs -text\n").unwrap();
        // What the pull request would choose.
        std::fs::write(dir.join(".lfsconfig"), "[lfs]\n\turl = https://lfs.invalid/theirs\n").unwrap();
        let push = |image: &str| {
            std::fs::write(dir.join("image.png"), image).unwrap();
            act(&cli, dir, &settings, ForgeGitAction::Commit { message: image.into(), paths: Vec::new(), push: true, branch: String::new() }, None)
        };
        let pushed = || git(&["ls-remote", "origin"]).unwrap();
        let outcome = push("one").unwrap();
        assert!(outcome.done && outcome.message.contains("and pushed"), "{outcome:?}");
        // The SHA-256 of `one`.
        assert!(remote.join("lfs/objects/76/92/7692c3ad3540bb803c020b3aee66cd8887123234ea0c6e7143c0add73ff431ed").is_file());
        // Without its LFS files a branch is not pushed.
        let before = pushed();
        git(&["config", "lfs.url", &format!("file://{}", pull.repo.with_file_name("none").to_string_lossy())]).unwrap();
        let error = push("two").unwrap_err();
        assert!(error.contains("Git LFS files could not be uploaded, so nothing was pushed"), "{error}");
        assert_eq!(pushed(), before);
    }
}

#[cfg(all(test, windows))]
mod windows_tests {
    use super::*;

    #[test]
    fn az_runs_as_the_batch_file_its_installer_puts_on_the_path() {
        let bin = tempfile::tempdir().unwrap();
        std::fs::write(bin.path().join("az.cmd"), "@echo off\r\necho %* > \"%~dp0calls\"\r\necho {\"status\":\"active\"}\r\n").unwrap();
        let cli = Cli { bin: Some(bin.path().into()), ..Cli::default() };
        let said = cli.json(Program::Az, bin.path(), &["repos", "pr", "list", "--repository=my api"]).unwrap();
        assert_eq!(said["status"], "active");
        let calls = std::fs::read_to_string(bin.path().join("calls")).unwrap();
        assert!(calls.contains("--repository=my api"), "{calls}");
    }

    #[test]
    fn a_repositorys_own_python_never_runs_for_az() {
        let hostile = ade_core::agents::Hostile::new();
        let launcher = hostile.bin.join("az.cmd");
        std::fs::write(&launcher, "@python -m azure.cli %*\r\n").unwrap();
        Command::new(&launcher).current_dir(&hostile.folder).output().unwrap();
        assert!(hostile.ran(), "the batch file alone runs it");
        let cli = Cli { bin: Some(hostile.bin.clone()), ..Cli::default() };
        cli.run(Program::Az, &hostile.folder, &["version"], None, READ).unwrap();
        assert!(!hostile.ran());
    }

    #[test]
    fn microsofts_az_runs_its_own_python_in_utf8() {
        let install = tempfile::tempdir().unwrap();
        let bin = install.path().join("wbin");
        for dir in [&bin, &install.path().join("Lib/site-packages/azure/cli")] {
            std::fs::create_dir_all(dir).unwrap();
        }
        std::fs::write(bin.join("az.cmd"), "@exit /b 1\r\n").unwrap();
        std::fs::write(install.path().join("python.exe"), "").unwrap();
        let command = Cli { bin: Some(bin), ..Cli::default() }.command(Program::Az, install.path());
        assert_eq!(command.get_program(), install.path().join("python.exe"));
        assert_eq!(command.get_args().collect::<Vec<_>>(), ["-X", "utf8", "-IBm", "azure.cli"]);
        assert!(command.get_envs().any(|(name, value)| name == "AZ_INSTALLER" && value.is_some_and(|value| value == "MSI")));
    }
}
