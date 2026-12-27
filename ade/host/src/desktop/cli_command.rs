//! Settings' "CLI command" row, as T3 Code's (`apps/desktop/src/app/DesktopCliCommand.ts`, `DesktopCliShim.ts`): the
//! app writes a small launcher in its own folder that runs the CLI shipped with it, links `agent` to it from
//! `~/.local/bin` or `~/bin`, and can add that folder to the shell's PATH.
//!
//! It only ever writes and removes what it made: a link that leads to its launcher and a launcher that carries its
//! marker. Anything else named `agent` stays, and the row says where it is. An agent CLI already first on PATH (from
//! `install.sh`) counts as installed, so the app adds no second one.

use serde::Serialize;

#[derive(Clone, Debug, Default, PartialEq, Serialize, specta::Type)]
pub struct CliCommandState {
    /// False where the app cannot manage the command; `reason` says why.
    pub supported: bool,
    pub reason: Option<String>,
    /// The app's link, when it leads to this app's launcher.
    pub installed_path: Option<String>,
    /// Whether `agent` in a new terminal runs this app's launcher.
    pub on_path: bool,
    /// An agent CLI that runs first and is not the app's: the app adds no second one.
    pub existing: Option<Existing>,
    /// Another program named `agent` that runs first.
    pub shadowed_by: Option<String>,
    /// For an installed command that is off PATH: the shell startup file that adds it, and whether it has.
    pub path_setup: Option<PathSetup>,
    /// The app's launcher, which runs without a PATH entry.
    pub launcher_path: Option<String>,
    /// Whether this copy of the app ships the CLI the launcher runs. Without it Install has nothing to link.
    pub bundled: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct Existing {
    pub path: String,
    pub version: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct PathSetup {
    /// As the user reads it: `~/.zshrc`.
    pub file: String,
    pub added: bool,
}

#[cfg(not(unix))]
pub fn unsupported() -> CliCommandState {
    let reason = "Agent cannot install the agent command on this system yet. Install the CLI with install.ps1 from the README, or add its folder to your PATH yourself.";
    CliCommandState { reason: Some(reason.into()), ..CliCommandState::default() }
}

#[cfg(unix)]
pub use unix::{Context, add_to_path, install, state, uninstall};

#[cfg(unix)]
mod unix {
    use std::ffi::{OsStr, OsString};
    use std::io::Write as _;
    use std::os::unix::fs::PermissionsExt as _;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    use super::{CliCommandState, Existing, PathSetup};

    /// In every launcher the app writes. A file without it is someone else's and is never replaced.
    pub const MARKER: &str = "Written by Agent: runs the desktop app's bundled agent CLI.";
    const MOVED: &str = "Agent has moved or been removed. Open the app once to update this command.";
    /// A launcher is a few hundred bytes; a larger file another `agent` links to is never read.
    const MAX_LAUNCHER_BYTES: u64 = 16_384;
    const NAME: &str = "agent";

    /// Where the command lives, read at each call: PATH changes while the app runs.
    #[derive(Clone, Debug)]
    pub struct Context {
        pub home: PathBuf,
        /// `<app store>/bin/agent`.
        pub launcher: PathBuf,
        /// The CLI beside the app's executable.
        pub bundled: PathBuf,
        pub path: OsString,
        pub shell: Option<String>,
        pub config_home: Option<String>,
        pub zdotdir: Option<String>,
        pub macos: bool,
    }

    /// One change at a time, so two clicks cannot both append the PATH line.
    static CHANGES: Mutex<()> = Mutex::new(());

    fn text(path: &Path) -> String {
        path.to_string_lossy().into_owned()
    }

    /// A word a POSIX shell reads back as `value`.
    fn shell_word(value: &str) -> String {
        format!("'{}'", value.replace('\'', "'\"'\"'"))
    }

    /// The launcher: it runs the CLI shipped with the app, and says so when the app is gone.
    pub fn render_launcher(cli: &Path) -> String {
        [
            "#!/bin/sh",
            &format!("# {MARKER}"),
            &format!("app={}", shell_word(&text(cli))),
            "if [ ! -x \"$app\" ]; then",
            &format!("  echo \"{MOVED}\" >&2"),
            "  exit 127",
            "fi",
            "exec \"$app\" \"$@\"",
            "",
        ]
        .join("\n")
    }

    /// `safe` is what a startup file may hold unquoted: `[\w./-]+`.
    fn safe(value: &str) -> bool {
        !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'/' | b'-'))
    }

    /// The startup file and the line that put `directory` on PATH for `shell`, or None when no file is safe to write:
    /// macOS bash reads only the first of three files, and a folder with a space cannot go in unquoted.
    pub fn path_setup(directory: &str, home: &str, shell: Option<&str>, macos: bool, config_home: Option<&str>, zdotdir: Option<&str>) -> Option<(String, String)> {
        // A relative folder on PATH would follow the working directory into any checkout.
        if !directory.starts_with('/') {
            return None;
        }
        let under_home = directory.strip_prefix(home).filter(|rest| rest.starts_with('/'));
        let rest = under_home.unwrap_or(directory);
        if !safe(rest) {
            return None;
        }
        let directory = if under_home.is_some() { format!("$HOME{rest}") } else { rest.to_string() };
        // A folder the shell reads from replaces the default; one unsafe to write means no setup.
        let read_from = |value: Option<&str>, fallback: &str| match value.filter(|value| !value.is_empty()) {
            None => Some(fallback.to_string()),
            Some(value) => (value.starts_with('/') && safe(value)).then(|| value.to_string()),
        };
        match shell?.rsplit('/').next()? {
            // --path changes $PATH itself; fish_user_paths would go ahead of the system folders.
            "fish" => Some((format!("{}/fish/config.fish", read_from(config_home, "~/.config")?), format!("fish_add_path --append --path {directory}"))),
            "zsh" => Some((format!("{}/.zshrc", read_from(zdotdir, "~")?), format!("export PATH=\"$PATH:{directory}\""))),
            "bash" if !macos => Some(("~/.bashrc".to_string(), format!("export PATH=\"$PATH:{directory}\""))),
            _ => None,
        }
    }

    /// `agent --version` as `0.1.149`, within 5 s: how an agent CLI is told from another program of that name.
    fn version(program: &Path) -> Option<String> {
        let mut child = Command::new(program).arg("--version").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            match child.try_wait() {
                Ok(Some(_)) => break,
                Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
            }
        }
        let mut out = String::new();
        std::io::Read::read_to_string(&mut child.stdout.take()?, &mut out).ok()?;
        let version = out.trim().strip_prefix("agent ")?.trim();
        (!version.is_empty() && version.len() <= 64 && version.bytes().all(|byte| byte.is_ascii_graphic())).then(|| version.to_string())
    }

    fn user_candidates(home: &Path) -> [PathBuf; 2] {
        [home.join(".local/bin"), home.join("bin")]
    }

    fn path_entries(path: &OsStr) -> Vec<PathBuf> {
        std::env::split_paths(path).filter(|entry| !entry.as_os_str().is_empty()).map(|entry| PathBuf::from(text(&entry).trim_end_matches('/'))).collect()
    }

    fn marked(file: &Path) -> bool {
        let small = std::fs::metadata(file).is_ok_and(|metadata| metadata.is_file() && metadata.len() <= MAX_LAUNCHER_BYTES);
        small && std::fs::read_to_string(file).is_ok_and(|content| content.contains(MARKER))
    }

    /// A link the app made: it leads to a launcher with the marker. Only these are ever removed.
    fn is_our_link(link: &Path) -> bool {
        std::fs::read_link(link).is_ok() && marked(link)
    }

    /// Another Agent home's link is marked too, so compare where it leads.
    fn leads_here(context: &Context, link: &Path) -> bool {
        std::fs::read_link(link).is_ok_and(|target| target == context.launcher)
    }

    fn runs_our_launcher(context: &Context, candidate: &Path) -> bool {
        let same = matches!((ade_core::workspace::canonicalize(candidate), ade_core::workspace::canonicalize(&context.launcher)), (Ok(resolved), Ok(ours)) if resolved == ours);
        same && marked(candidate)
    }

    fn executable(file: &Path) -> bool {
        std::fs::metadata(file).is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
    }

    fn first_on_path(context: &Context) -> Option<PathBuf> {
        path_entries(&context.path).into_iter().map(|directory| directory.join(NAME)).find(|candidate| executable(candidate))
    }

    fn foreign_first_on_path(context: &Context) -> Option<PathBuf> {
        first_on_path(context).filter(|first| !runs_our_launcher(context, first))
    }

    fn installed_at(context: &Context) -> Option<PathBuf> {
        user_candidates(&context.home).into_iter().map(|directory| directory.join(NAME)).find(|link| is_our_link(link))
    }

    fn folder_on_path(context: &Context, link: &Path) -> bool {
        link.parent().is_some_and(|folder| path_entries(&context.path).iter().any(|entry| entry == folder))
    }

    /// The startup file as shown, its real path and the line.
    fn startup_line(context: &Context, installed: &Path) -> Option<(String, PathBuf, String)> {
        let (file, line) = path_setup(&text(installed.parent()?), &text(&context.home), context.shell.as_deref(), context.macos, context.config_home.as_deref(), context.zdotdir.as_deref())?;
        let path = match file.strip_prefix("~/") {
            Some(rest) => context.home.join(rest),
            None => PathBuf::from(&file),
        };
        Some((file, path, line))
    }

    fn has_line(path: &Path, line: &str) -> bool {
        std::fs::read_to_string(path).is_ok_and(|content| content.lines().any(|existing| existing.trim() == line))
    }

    pub fn state(context: &Context) -> CliCommandState {
        let found = installed_at(context);
        // The app's link into another Agent home is not this app's command; Install updates it in place.
        let installed = found.clone().filter(|link| leads_here(context, link));
        let first = first_on_path(context);
        let foreign = foreign_first_on_path(context).filter(|first| Some(first) != found.as_ref());
        let existing = foreign.as_ref().and_then(|path| version(path).map(|version| Existing { path: text(path), version }));
        let shadowed_by = foreign.filter(|_| existing.is_none());
        let on_path = first.is_some_and(|first| runs_our_launcher(context, &first));
        // Only a folder missing from PATH, with no other agent first: with one, the added folder (last on PATH)
        // would still not run this agent.
        let setup = match &installed {
            Some(link) if !on_path && existing.is_none() && shadowed_by.is_none() && !folder_on_path(context, link) => startup_line(context, link),
            _ => None,
        };
        CliCommandState {
            supported: true,
            reason: None,
            installed_path: installed.as_deref().map(text),
            on_path,
            existing,
            shadowed_by: shadowed_by.as_deref().map(text),
            path_setup: setup.map(|(file, path, line)| PathSetup { added: has_line(&path, &line), file }),
            launcher_path: context.launcher.exists().then(|| text(&context.launcher)),
            bundled: executable(&context.bundled),
        }
    }

    /// A name beside `target` that nothing else uses, for a write that a rename then commits.
    fn staging(target: &Path) -> PathBuf {
        let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |elapsed| elapsed.subsec_nanos());
        let mut name = target.file_name().unwrap_or_default().to_os_string();
        name.push(format!(".{}.{unique:x}.tmp", std::process::id()));
        target.with_file_name(name)
    }

    /// Writes the launcher, unless a file the app did not write is in its place.
    fn ensure_launcher(context: &Context) -> Result<(), String> {
        let failed = || format!("Could not set up the agent launcher at {}. Nothing else was changed. Check that the folder is writable, then try again.", context.launcher.display());
        let content = render_launcher(&context.bundled);
        match std::fs::read_to_string(&context.launcher) {
            Ok(existing) if existing == content => return Ok(()),
            Ok(existing) if !existing.contains(MARKER) => return Err(failed()),
            // Not text, or a folder: not a launcher the app wrote.
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(failed()),
            _ => {}
        }
        let folder = context.launcher.parent().ok_or_else(failed)?;
        std::fs::create_dir_all(folder).map_err(|_| failed())?;
        let staged = staging(&context.launcher);
        let written = std::fs::OpenOptions::new().write(true).create_new(true).open(&staged).and_then(|mut file| {
            file.write_all(content.as_bytes())?;
            file.set_permissions(std::fs::Permissions::from_mode(0o755))
        });
        if written.and_then(|_| std::fs::rename(&staged, &context.launcher)).is_err() {
            let _ = std::fs::remove_file(&staged);
            return Err(failed());
        }
        Ok(())
    }

    fn writable(directory: &Path) -> bool {
        // A probe file says more than the mode bits: ACLs and read-only mounts refuse here too.
        let probe = staging(&directory.join(NAME));
        let made = std::fs::OpenOptions::new().write(true).create_new(true).open(&probe).is_ok();
        let _ = std::fs::remove_file(&probe);
        made
    }

    pub fn install(context: &Context) -> Result<CliCommandState, String> {
        let _change = CHANGES.lock().unwrap();
        if !executable(&context.bundled) {
            return Err(format!(
                "This copy of Agent does not include the agent CLI ({} is missing), so there is nothing to link. Nothing was changed. Install the CLI with install.sh from the README; this row then shows it.",
                context.bundled.display()
            ));
        }
        let launcher = context.launcher.display();
        let replaced = installed_at(context);
        if replaced.as_ref().is_some_and(|link| leads_here(context, link)) {
            ensure_launcher(context)?;
            return Ok(state(context));
        }
        // The app's own link into another Agent home runs first too; it is the one this install updates.
        if let Some(first) = foreign_first_on_path(context).filter(|first| Some(first) != replaced.as_ref()) {
            return Err(match version(&first) {
                Some(version) => format!("The agent command is already installed at {} (version {version}). Agent left it in place and added no second one.", first.display()),
                None => format!("Another agent at {} runs first in a new terminal. Nothing was changed. Remove it, or run the launcher directly at {launcher}.", first.display()),
            });
        }
        ensure_launcher(context)?;
        // An old link of the app's is updated where it is, so an agent that works now keeps working. It is removed
        // only once a new link exists elsewhere.
        let on_path = path_entries(&context.path);
        let candidates = user_candidates(&context.home);
        let mut directories: Vec<PathBuf> = replaced.iter().filter_map(|link| link.parent().map(Path::to_path_buf)).collect();
        directories.extend(candidates.iter().filter(|candidate| on_path.contains(candidate)).cloned());
        directories.extend(candidates.iter().filter(|candidate| !on_path.contains(candidate)).cloned());
        let mut tried: Vec<PathBuf> = Vec::new();
        for directory in directories {
            if tried.contains(&directory) {
                continue;
            }
            tried.push(directory.clone());
            let link = directory.join(NAME);
            let ready = if directory.exists() { writable(&directory) } else { std::fs::create_dir_all(&directory).is_ok() };
            if !ready {
                continue;
            }
            // The app's own link is swapped in place; anything else there makes the link fail and stays.
            let linked = if Some(&link) == replaced.as_ref() {
                let staged = staging(&link);
                let swapped = std::os::unix::fs::symlink(&context.launcher, &staged).and_then(|_| std::fs::rename(&staged, &link));
                if swapped.is_err() {
                    let _ = std::fs::remove_file(&staged);
                }
                swapped.is_ok()
            } else {
                std::os::unix::fs::symlink(&context.launcher, &link).is_ok()
            };
            if !linked {
                continue;
            }
            if let Some(replaced) = replaced.filter(|replaced| *replaced != link) {
                let _ = std::fs::remove_file(replaced);
            }
            return Ok(state(context));
        }
        Err(format!("Another agent command is already in ~/.local/bin and ~/bin, or neither is writable. Nothing was replaced. Run the launcher directly at {launcher}."))
    }

    pub fn uninstall(context: &Context) -> Result<CliCommandState, String> {
        let _change = CHANGES.lock().unwrap();
        for directory in user_candidates(&context.home) {
            let link = directory.join(NAME);
            if is_our_link(&link) {
                std::fs::remove_file(&link).map_err(|_| format!("Could not remove {}. It is still installed. Check that its folder is writable, then try again.", link.display()))?;
            }
        }
        Ok(state(context))
    }

    pub fn add_to_path(context: &Context) -> Result<CliCommandState, String> {
        let _change = CHANGES.lock().unwrap();
        let Some(installed) = installed_at(context).filter(|link| leads_here(context, link)) else { return Err("Install the agent command first.".into()) };
        let Some((file, path, line)) = startup_line(context, &installed) else {
            return Err(format!("Agent cannot add agent to this shell's PATH. Nothing was changed. Add {} to your PATH yourself.", installed.parent().unwrap_or(&installed).display()));
        };
        if let Some(first) = foreign_first_on_path(context) {
            return Err(format!("Another agent at {} runs first; Agent leaves it in place. Nothing was changed.", first.display()));
        }
        if !folder_on_path(context, &installed) && !has_line(&path, &line) {
            let failed = |_| format!("Could not add agent to {file}. The file was left as it was. Check that it is writable, then try again.");
            if let Some(folder) = path.parent() {
                std::fs::create_dir_all(folder).map_err(failed)?;
            }
            // The leading newline keeps the line out of a final comment with no newline after it.
            std::fs::OpenOptions::new().append(true).create(true).open(&path).and_then(|mut startup| startup.write_all(format!("\n# Added by Agent\n{line}\n").as_bytes())).map_err(failed)?;
        }
        Ok(state(context))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        struct Fixture {
            _temp: tempfile::TempDir,
            context: Context,
        }

        fn script(path: &Path, body: &str) {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }

        /// A home of its own with a bundled CLI; `path` names folders under it.
        fn fixture(path: &[&str]) -> Fixture {
            let temp = tempfile::tempdir().unwrap();
            let home = ade_core::workspace::canonicalize(temp.path()).unwrap().join("home");
            std::fs::create_dir_all(&home).unwrap();
            let bundled = home.join("Agent.app/Contents/MacOS/agent");
            script(&bundled, "echo \"agent 9.9.9\"");
            let path = std::env::join_paths(path.iter().map(|entry| home.join(entry))).unwrap();
            let context = Context { launcher: home.join(".agents/app/bin/agent"), bundled, path, shell: Some("/bin/zsh".into()), config_home: None, zdotdir: None, macos: true, home };
            Fixture { _temp: temp, context }
        }

        fn run(program: &Path) -> String {
            let output = Command::new(program).arg("--version").output().unwrap();
            String::from_utf8_lossy(&output.stdout).trim().to_string()
        }

        #[test]
        fn the_launcher_runs_the_bundled_cli_and_says_when_the_app_is_gone() {
            let Fixture { context, _temp } = fixture(&[]);
            let launcher = context.home.join("it's here/agent");
            let cli = context.home.join("it's here/Agent.app/agent");
            script(&cli, "echo \"agent $1\"");
            std::fs::write(&launcher, render_launcher(&cli)).unwrap();
            std::fs::set_permissions(&launcher, std::fs::Permissions::from_mode(0o755)).unwrap();
            assert!(render_launcher(&cli).starts_with(&format!("#!/bin/sh\n# {MARKER}\n")));
            assert_eq!(run(&launcher), "agent --version");
            std::fs::remove_file(&cli).unwrap();
            let gone = Command::new(&launcher).output().unwrap();
            assert_eq!((gone.status.code(), String::from_utf8_lossy(&gone.stderr).trim()), (Some(127), MOVED));
        }

        #[test]
        fn a_startup_file_is_named_only_when_it_is_safe_to_write() {
            let setup = |directory: &str, shell: Option<&str>, macos: bool, config: Option<&str>, zdotdir: Option<&str>| path_setup(directory, "/home/me", shell, macos, config, zdotdir);
            let export = |directory: &str| format!("export PATH=\"$PATH:{directory}\"");
            assert_eq!(setup("/home/me/.local/bin", Some("/bin/zsh"), true, None, None), Some(("~/.zshrc".into(), export("$HOME/.local/bin"))));
            assert_eq!(setup("/opt/agent/bin", Some("/usr/bin/zsh"), false, None, Some("/home/me/.zsh")), Some(("/home/me/.zsh/.zshrc".into(), export("/opt/agent/bin"))));
            assert_eq!(setup("/home/me/bin", Some("/bin/bash"), false, None, None), Some(("~/.bashrc".into(), export("$HOME/bin"))));
            assert_eq!(setup("/home/me/bin", Some("/usr/bin/fish"), false, None, None), Some(("~/.config/fish/config.fish".into(), "fish_add_path --append --path $HOME/bin".into())));
            assert_eq!(setup("/home/me/bin", Some("fish"), true, Some("/home/me/cfg"), None), Some(("/home/me/cfg/fish/config.fish".into(), "fish_add_path --append --path $HOME/bin".into())));
            // macOS bash reads only the first of .bash_profile, .bash_login and .profile; no file is safe.
            assert_eq!(setup("/home/me/bin", Some("/bin/bash"), true, None, None), None);
            assert_eq!(setup("/home/me/bin", Some("/bin/tcsh"), false, None, None), None);
            assert_eq!(setup("/home/me/bin", None, false, None, None), None);
            // A folder that needs quoting, a relative one, and a startup folder that is not a plain path.
            assert_eq!(setup("/home/me/my bin", Some("/bin/zsh"), true, None, None), None);
            assert_eq!(setup("/home/me/$(x)/bin", Some("/bin/zsh"), true, None, None), None);
            assert_eq!(setup("bin", Some("/bin/zsh"), true, None, None), None);
            assert_eq!(setup("/home/me/bin", Some("/bin/zsh"), true, None, Some("relative")), None);
            assert_eq!(setup("/home/me/bin", Some("/bin/fish"), true, Some("/a b"), None), None);
            // A home that is only a prefix of the folder's name is not its home.
            assert_eq!(setup("/home/meow/bin", Some("/bin/zsh"), true, None, None), Some(("~/.zshrc".into(), export("/home/meow/bin"))));
        }

        #[test]
        fn install_links_the_launcher_and_uninstall_removes_only_that_link() {
            let Fixture { context, _temp } = fixture(&[".local/bin", "usr/bin"]);
            let before = state(&context);
            assert_eq!(before, CliCommandState { supported: true, bundled: true, ..CliCommandState::default() });

            let installed = install(&context).unwrap();
            let link = context.home.join(".local/bin/agent");
            assert_eq!(
                installed,
                CliCommandState { supported: true, bundled: true, installed_path: Some(text(&link)), on_path: true, launcher_path: Some(text(&context.launcher)), ..CliCommandState::default() }
            );
            assert_eq!(std::fs::read_link(&link).unwrap(), context.launcher);
            assert_eq!(std::fs::read_to_string(&context.launcher).unwrap(), render_launcher(&context.bundled));
            assert_eq!(std::fs::metadata(&context.launcher).unwrap().permissions().mode() & 0o777, 0o755);
            assert_eq!(run(&link), "agent 9.9.9");
            // A second install changes nothing and makes no second link.
            assert_eq!(install(&context).unwrap(), installed);
            assert!(!context.home.join("bin/agent").exists());

            let removed = uninstall(&context).unwrap();
            assert_eq!(removed, CliCommandState { supported: true, bundled: true, launcher_path: Some(text(&context.launcher)), ..CliCommandState::default() });
            assert!(std::fs::symlink_metadata(&link).is_err());
            assert!(context.launcher.exists(), "the launcher stays; only the link goes");
        }

        #[test]
        fn an_agent_cli_already_on_path_is_not_duplicated() {
            let Fixture { context, _temp } = fixture(&[".local/bin"]);
            let cli = context.home.join(".local/bin/agent");
            script(&cli, "echo \"agent 0.1.149\"");
            let before = state(&context);
            assert_eq!(before.existing, Some(Existing { path: text(&cli), version: "0.1.149".into() }));
            assert_eq!((before.installed_path.as_ref(), before.on_path, before.shadowed_by.as_ref(), before.path_setup.as_ref()), (None, false, None, None));

            let refused = install(&context).unwrap_err();
            assert_eq!(refused, format!("The agent command is already installed at {} (version 0.1.149). Agent left it in place and added no second one.", cli.display()));
            assert!(!context.launcher.exists() && !context.home.join("bin").exists(), "nothing was written");
            // Remove leaves a CLI the app did not link.
            uninstall(&context).unwrap();
            assert_eq!(run(&cli), "agent 0.1.149");
            assert_eq!(add_to_path(&context).unwrap_err(), "Install the agent command first.");
        }

        #[test]
        fn another_program_named_agent_is_never_replaced() {
            let Fixture { context, _temp } = fixture(&["bin", ".local/bin"]);
            // Not an agent CLI, and first on PATH: install refuses and names it.
            let other = context.home.join("bin/agent");
            script(&other, "echo \"ssh-agent 1.0\"");
            let before = state(&context);
            assert_eq!((before.shadowed_by.as_ref(), before.existing.as_ref(), before.installed_path.as_ref()), (Some(&text(&other)), None, None));
            let refused = install(&context).unwrap_err();
            assert_eq!(
                refused,
                format!("Another agent at {} runs first in a new terminal. Nothing was changed. Remove it, or run the launcher directly at {}.", other.display(), context.launcher.display())
            );
            assert_eq!(std::fs::read_to_string(&other).unwrap(), "#!/bin/sh\necho \"ssh-agent 1.0\"\n");
            assert!(!context.home.join(".local/bin/agent").exists());

            // Off PATH it does not run first, so the other folder gets the link and the file stays.
            let off_path = Context { path: std::env::join_paths([context.home.join(".local/bin")]).unwrap(), ..context.clone() };
            let installed = install(&off_path).unwrap();
            assert_eq!(installed.installed_path, Some(text(&context.home.join(".local/bin/agent"))));
            assert_eq!(std::fs::read_to_string(&other).unwrap(), "#!/bin/sh\necho \"ssh-agent 1.0\"\n");
            uninstall(&off_path).unwrap();
            assert!(other.exists(), "uninstall removes the app's link only");
        }

        #[test]
        fn a_foreign_file_in_both_folders_or_no_writable_folder_is_an_error_that_changes_nothing() {
            let Fixture { context, _temp } = fixture(&["usr/bin"]);
            // Both folders hold a file named agent that is not executable, so nothing runs first, yet neither may be replaced.
            for folder in [".local/bin", "bin"] {
                std::fs::create_dir_all(context.home.join(folder)).unwrap();
                std::fs::write(context.home.join(folder).join("agent"), "mine").unwrap();
            }
            let expected =
                format!("Another agent command is already in ~/.local/bin and ~/bin, or neither is writable. Nothing was replaced. Run the launcher directly at {}.", context.launcher.display());
            assert_eq!(install(&context).unwrap_err(), expected);
            for folder in [".local/bin", "bin"] {
                assert_eq!(std::fs::read_to_string(context.home.join(folder).join("agent")).unwrap(), "mine");
            }
            assert_eq!(run(&context.launcher), "agent 9.9.9", "the launcher the error names is there to run");

            // Read-only folders: nothing can be linked.
            let Fixture { context, _temp } = fixture(&["usr/bin"]);
            for folder in [".local/bin", "bin"] {
                std::fs::create_dir_all(context.home.join(folder)).unwrap();
                std::fs::set_permissions(context.home.join(folder), std::fs::Permissions::from_mode(0o555)).unwrap();
            }
            let refused = install(&context);
            for folder in [".local/bin", "bin"] {
                std::fs::set_permissions(context.home.join(folder), std::fs::Permissions::from_mode(0o755)).unwrap();
            }
            assert!(refused.unwrap_err().starts_with("Another agent command is already in ~/.local/bin and ~/bin, or neither is writable."));
            assert!(std::fs::read_dir(context.home.join(".local/bin")).unwrap().next().is_none());
        }

        #[test]
        fn a_launcher_the_app_did_not_write_is_left_alone() {
            let Fixture { context, _temp } = fixture(&[".local/bin"]);
            std::fs::create_dir_all(context.launcher.parent().unwrap()).unwrap();
            std::fs::write(&context.launcher, "#!/bin/sh\necho mine\n").unwrap();
            let refused = install(&context).unwrap_err();
            assert!(refused.starts_with(&format!("Could not set up the agent launcher at {}.", context.launcher.display())), "{refused}");
            assert_eq!(std::fs::read_to_string(&context.launcher).unwrap(), "#!/bin/sh\necho mine\n");
            assert!(!context.home.join(".local/bin/agent").exists());
        }

        #[test]
        fn a_copy_of_the_app_without_the_cli_cannot_install() {
            let Fixture { context, _temp } = fixture(&[".local/bin"]);
            std::fs::remove_file(&context.bundled).unwrap();
            assert!(!state(&context).bundled);
            let refused = install(&context).unwrap_err();
            assert!(refused.starts_with("This copy of Agent does not include the agent CLI"), "{refused}");
            assert!(!context.launcher.exists());
        }

        #[test]
        fn a_folder_off_path_is_added_to_the_shell_startup_file_once() {
            let Fixture { context, _temp } = fixture(&["usr/bin"]);
            std::fs::write(context.home.join(".zshrc"), "# mine").unwrap();
            let installed = install(&context).unwrap();
            assert_eq!((installed.on_path, installed.path_setup.as_ref()), (false, Some(&PathSetup { file: "~/.zshrc".into(), added: false })));
            let added = add_to_path(&context).unwrap();
            assert_eq!(added.path_setup, Some(PathSetup { file: "~/.zshrc".into(), added: true }));
            let startup = "# mine\n# Added by Agent\nexport PATH=\"$PATH:$HOME/.local/bin\"\n";
            assert_eq!(std::fs::read_to_string(context.home.join(".zshrc")).unwrap(), startup);
            add_to_path(&context).unwrap();
            assert_eq!(std::fs::read_to_string(context.home.join(".zshrc")).unwrap(), startup, "not appended twice");

            // A shell without a safe startup file: the error names the folder to add by hand.
            let bash = Context { shell: Some("/bin/bash".into()), ..context.clone() };
            assert_eq!(state(&bash).path_setup, None);
            assert_eq!(
                add_to_path(&bash).unwrap_err(),
                format!("Agent cannot add agent to this shell's PATH. Nothing was changed. Add {} to your PATH yourself.", context.home.join(".local/bin").display())
            );
            // A startup file that cannot be written is named, and stays as it was.
            let fish = Context { shell: Some("/usr/bin/fish".into()), ..context.clone() };
            std::fs::write(context.home.join(".config"), "a file where the folder would be").unwrap();
            assert_eq!(add_to_path(&fish).unwrap_err(), "Could not add agent to ~/.config/fish/config.fish. The file was left as it was. Check that it is writable, then try again.");
        }

        #[test]
        fn a_link_into_another_agent_home_is_updated_in_place() {
            let Fixture { context, _temp } = fixture(&["bin"]);
            // Another Agent home's launcher, linked from ~/bin by that app.
            let theirs = context.home.join("other-home/bin/agent");
            std::fs::create_dir_all(theirs.parent().unwrap()).unwrap();
            std::fs::write(&theirs, render_launcher(&context.bundled)).unwrap();
            std::fs::set_permissions(&theirs, std::fs::Permissions::from_mode(0o755)).unwrap();
            std::fs::create_dir_all(context.home.join("bin")).unwrap();
            let link = context.home.join("bin/agent");
            std::os::unix::fs::symlink(&theirs, &link).unwrap();
            let before = state(&context);
            assert_eq!((before.installed_path.as_ref(), before.shadowed_by.as_ref(), before.existing.as_ref(), before.on_path), (None, None, None, false));

            let installed = install(&context).unwrap();
            assert_eq!((installed.installed_path, installed.on_path), (Some(text(&link)), true));
            assert_eq!(std::fs::read_link(&link).unwrap(), context.launcher);
            assert!(!context.home.join(".local/bin/agent").exists(), "the working link was swapped where it is");
            assert!(theirs.exists());
        }

        #[test]
        fn a_program_that_never_answers_is_not_an_agent_cli() {
            let Fixture { context, _temp } = fixture(&[]);
            let silent = context.home.join("silent/agent");
            script(&silent, "echo \"agent \"");
            assert_eq!(version(&silent), None);
            let other = context.home.join("other/agent");
            script(&other, "echo \"OpenSSH agent 9\"");
            assert_eq!(version(&other), None);
            assert_eq!(version(&context.home.join("missing/agent")), None);
            assert_eq!(version(&context.bundled), Some("9.9.9".into()));
        }
    }
}
