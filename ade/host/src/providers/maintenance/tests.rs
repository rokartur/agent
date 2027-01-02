use super::*;
use install::Feed;
use std::collections::HashMap;

/// A computer whose programs are in `folder` and whose network answers from `pages`.
struct Lab {
    folder: tempfile::TempDir,
    pages: HashMap<String, String>,
    vars: HashMap<String, String>,
}

impl Lab {
    fn new() -> Self {
        Self { folder: tempfile::tempdir().unwrap(), pages: HashMap::new(), vars: HashMap::new() }
    }

    fn at(&self, path: &str) -> PathBuf {
        ade_core::workspace::canonicalize(self.folder.path()).unwrap().join(path)
    }

    fn machine<T>(&self, work: impl FnOnce(&Machine) -> T) -> T {
        let (home, root) = (self.at("home"), self.at("app"));
        std::fs::create_dir_all(&root).unwrap();
        work(&Machine {
            home: &home,
            root: &root,
            locate: &|name| ade_core::agents::find_program(name, self.at("path").as_os_str()),
            var: &|name| self.vars.get(name).cloned(),
            run: &|program, args, env, limit| probe::run_at(&root, program, args, env, limit),
            fetch: &|url| self.pages.get(url).cloned().ok_or_else(|| format!("no page {url}")),
        })
    }

    fn write(&self, path: &str, text: &str) -> PathBuf {
        let path = self.at(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        #[cfg(unix)]
        std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        path
    }
}

fn cli(id: &str) -> &'static Cli {
    CLIS.iter().find(|cli| cli.id == id).unwrap()
}

#[test]
fn versions_compare_by_number_and_prereleases_are_none() {
    for (older, newer) in [("1.9.0", "1.10.0"), ("0.0.405", "0.1.0"), ("1.2.3-R4.1", "1.2.3-R5"), ("2026.1.2", "2026.1.10")] {
        assert!(numbers(older).unwrap() < numbers(newer).unwrap(), "{older} {newer}");
    }
    assert_eq!(numbers("1.2"), numbers("1.2.0"));
    for text in ["", "latest", "1", "1.2.3-beta.1", "1.2.3 --flag", "-1.2", "1.2.3;rm"] {
        assert_eq!(numbers(text), None, "{text}");
    }
}

#[test]
fn an_automatic_update_waits_a_day_and_tries_twice() {
    let old = Some(5 * DAY);
    let now = 10 * DAY;
    assert!(due(now, old, &Value::Null, "2.0.0"));
    assert!(!due(now, Some(now - DAY / 2), &Value::Null, "2.0.0"), "out for half a day");
    assert!(!due(now, None, &Value::Null, "2.0.0"), "seen for the first time");
    let seen = |attempts: u64, at: u64| json!({"version": "2.0.0", "attempts": attempts, "at": at});
    assert!(!due(now, None, &seen(0, now - DAY / 2), "2.0.0"));
    assert!(due(now, None, &seen(0, now - DAY), "2.0.0"));
    assert!(!due(now, old, &seen(1, now - DAY / 2), "2.0.0"), "failed half a day ago");
    assert!(due(now, old, &seen(1, now - DAY), "2.0.0"));
    assert!(!due(now, old, &seen(2, now - 3 * DAY), "2.0.0"), "failed twice");
    assert!(due(now, old, &seen(2, now), "2.1.0"), "a newer version starts over");
}

#[test]
fn the_user_picks_which_agents_update_by_themselves() {
    let home = tempfile::tempdir().unwrap();
    let mut store = Store::open(home.path()).unwrap();
    let request = json!({"checks": true, "automatic": true, "seconds": 0, "skip": ["gemini", "codex"]});
    assert!(save(&mut store, &request).unwrap_err().contains("Confirm"), "turning it on is confirmed");
    let mut confirmed = request.clone();
    confirmed["confirmed"] = json!(true);
    let saved = save(&mut store, &confirmed).unwrap();
    assert_eq!((&saved["automatic"], &saved["skip"]), (&json!(true), &json!(["codex", "gemini"])));
    let interval = save(&mut store, &json!({"checks": true, "automatic": true, "seconds": 300})).unwrap();
    assert_eq!(interval["skip"], json!(["codex", "gemini"]), "a change of something else keeps the choice");
    for skip in [json!(["codex", "rm -rf"]), json!("codex"), json!([1])] {
        assert!(save(&mut store, &json!({"checks": true, "automatic": true, "seconds": 0, "skip": skip})).is_err(), "{skip}");
    }
    assert_eq!(values(&store)["skip"], json!(["codex", "gemini"]));
}

#[test]
fn rows_are_kept_for_every_agent_with_source_and_time() {
    let root = tempfile::tempdir().unwrap();
    assert_eq!(rows(root.path()), []);
    let row = |id: &str, current: &str| Row { id: id.into(), current: current.into(), source: "Homebrew".into(), checked: 7, ..Row::default() };
    write(root.path(), vec![row("gemini", "1.0.0"), row("codex", "2.0.0")]);
    keep(root.path(), &[row("gemini", "1.1.0")]);
    let kept = rows(root.path());
    assert_eq!(kept.iter().map(|row| (row.id.as_str(), row.current.as_str(), row.checked)).collect::<Vec<_>>(), [("codex", "2.0.0", 7), ("gemini", "1.1.0", 7)]);
}

#[test]
fn a_winget_package_is_updated_by_its_id_and_an_administrators_one_is_not() {
    let lab = Lab::new();
    let winget = lab.write(if cfg!(windows) { "path/winget.exe" } else { "path/winget" }, "");
    let user = lab.write("AppData/Local/Microsoft/WinGet/Packages/Anthropic.ClaudeCode_Microsoft.Winget.Source_8wekyb3d8bbwe/claude.exe", "");
    let shared = lab.write("Program Files/WinGet/Packages/Anthropic.ClaudeCode_Microsoft.Winget.Source_8wekyb3d8bbwe/claude.exe", "");
    lab.machine(|machine| {
        let install = recognise(cli("claude-terminal"), &user, machine);
        assert_eq!((install.source, &install.feed), ("winget", &Feed::Winget { winget: winget.clone(), id: "Anthropic.ClaudeCode".into() }));
        let update = install.update.unwrap();
        assert_eq!((&update.program, update.args[..4].join(" ")), (&winget, "upgrade --id Anthropic.ClaudeCode --exact".into()));
        let install = recognise(cli("claude-terminal"), &shared, machine);
        assert_eq!((install.update, install.command.as_str()), (None, "winget upgrade --id Anthropic.ClaudeCode --exact"));
    });
}

#[cfg(unix)]
mod unix {
    use super::*;
    use install::{Released, Update};

    fn link(target: &Path, at: PathBuf) -> PathBuf {
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(target, &at).unwrap();
        at
    }

    fn command(update: &Update) -> String {
        format!("{} {}", update.program.file_name().unwrap().to_string_lossy(), update.args.join(" "))
    }

    #[test]
    fn each_installer_is_recognised_and_updated_by_its_own_command() {
        let lab = Lab::new();
        for name in ["path/npm", "path/volta", "path/yarn", "home/.bun/bin/bun", "opt/bin/brew"] {
            lab.write(name, "#!/bin/sh\n");
        }
        lab.write("path/pnpm", "#!/bin/sh\necho 10.20.0\n");
        let npm = |prefix: &str, package: &str, file: &str| {
            lab.write(&format!("{prefix}/node_modules/{package}/package.json"), &json!({"name": package, "version": "1.0.0"}).to_string());
            lab.write(&format!("{prefix}/node_modules/{package}/{file}"), "")
        };
        let prefix = lab.at("node").display().to_string();
        let cases = [
            (
                "codex",
                link(&npm("node/lib", "@openai/codex", "bin/codex.js"), lab.at("node/bin/codex")),
                "npm",
                format!("npm install --global --prefix {prefix} --no-audit --no-fund --registry=https://registry.npmjs.org/ --allow-scripts=@openai/codex"),
            ),
            // Homebrew's own node puts npm's packages in its prefix, which makes them npm's.
            (
                "qwen",
                link(&npm("opt/lib", "@qwen-code/qwen-code", "cli.js"), lab.at("opt/bin/qwen")),
                "npm",
                format!("npm install --global --prefix {} --no-audit --no-fund --registry=https://registry.npmjs.org/ --allow-scripts=@qwen-code/qwen-code", lab.at("opt").display()),
            ),
            ("gemini", link(&npm("opt/Cellar/gemini-cli/0.9.0/libexec/lib", "@google/gemini-cli", "dist/index.js"), lab.at("opt/bin/gemini")), "Homebrew", "brew upgrade gemini-cli".into()),
            ("codex", link(&lab.write("opt/Caskroom/codex/0.9.0/codex", ""), lab.at("opt/bin/codex")), "Homebrew", "brew upgrade --cask codex".into()),
            ("goose", link(&lab.write("opt/Cellar/block-goose-cli/1.2.0/bin/goose", ""), lab.at("opt/bin/goose")), "Homebrew", "brew upgrade block-goose-cli".into()),
            ("cline", link(&npm("home/.bun/install/global", "cline", "cli.js"), lab.at("home/.bun/bin/cline")), "bun", "bun add --global".into()),
            (
                "auggie",
                lab.write("home/Library/pnpm/auggie", "#!/bin/sh\nexec node \"$basedir/global/5/node_modules/@augmentcode/auggie/augment.mjs\"\n"),
                "pnpm",
                "pnpm add --global --allow-build=@augmentcode/auggie".into(),
            ),
            ("gemini", lab.write("home/.volta/bin/gemini", ""), "Volta", "volta install".into()),
            ("claude-terminal", link(&lab.write("home/.local/share/claude/versions/2.1.0", ""), lab.at("home/.local/bin/claude")), "own installer", "claude update".into()),
            ("codex", link(&lab.write("home/.codex/packages/standalone/releases/0.9.0/codex", ""), lab.at("home/.local/bin/codex")), "own installer", "codex update".into()),
            ("opencode", lab.write("home/.opencode/bin/opencode", ""), "own installer", "opencode upgrade --method curl".into()),
            ("muse", lab.write("home/.local/bin/muse", "#!/bin/bash\n# muse-code/launcher-2\n# MUSE_SYNC_UPDATE\n"), "own installer", "muse --version".into()),
            ("copilot", lab.write("home/.local/bin/copilot", ""), "own installer", "copilot --no-auto-update update".into()),
        ];
        lab.machine(|machine| {
            for (id, path, source, wanted) in cases {
                let install = recognise(cli(id), &path, machine);
                assert_eq!(install.source, source, "{}", path.display());
                let update = install.update.expect("a command");
                assert_eq!(command(&update), wanted, "{}", path.display());
                match source {
                    "own installer" => assert_eq!(update.program, path, "its own updater is the program the user runs"),
                    "Homebrew" => assert_eq!(update.program, lab.at("opt/bin/brew")),
                    _ => assert_eq!(update.package, Some(cli(id).package), "a version from before can be put back"),
                }
            }
        });
    }

    #[test]
    fn what_another_program_or_a_project_owns_gets_a_command_to_run_at_most() {
        let lab = Lab::new();
        lab.write("project/node_modules/@github/copilot/package.json", r#"{"name":"@github/copilot","version":"1.0.0"}"#);
        let project = link(&lab.write("project/node_modules/@github/copilot/index.js", ""), lab.at("project/node_modules/.bin/copilot"));
        let cases = [
            ("copilot", project, "unknown", ""),
            ("claude-terminal", lab.write("home/.local/share/mise/installs/claude/2.1.0/claude", ""), "mise", "mise upgrade claude"),
            ("codex", lab.write("home/scoop/shims/codex", ""), "Scoop", "scoop update codex"),
            ("kiro", lab.write("home/.local/bin/kiro-cli", ""), "own installer", "kiro-cli update"),
            ("codex", lab.write("home/bin/codex", ""), "unknown", ""),
        ];
        lab.machine(|machine| {
            for (id, path, source, wanted) in cases {
                let install = recognise(cli(id), &path, machine);
                assert_eq!((install.source, install.command.as_str()), (source, wanted), "{}", path.display());
                assert_eq!(install.update, None, "{}", path.display());
            }
        });
    }

    #[test]
    fn the_newest_version_comes_from_the_source_that_installs_it() {
        let mut lab = Lab::new();
        lab.vars.insert("HOMEBREW_NO_AUTO_UPDATE".into(), "1".into());
        let brew = lab
            .write("opt/bin/brew", "#!/bin/sh\ncase \"$*\" in *--cask*) echo '{\"casks\":[{\"version\":\"1.4.0,88\"}]}';; *) echo '{\"formulae\":[{\"versions\":{\"stable\":\"0.9.1\"}}]}';; esac\n");
        lab.write("path/npm", "#!/bin/sh\necho '{\"version\":\"1.5.0\",\"time\":{\"1.5.0\":\"1970-01-02T00:00:00.000Z\"}}'\n");
        let winget = lab.write("path/winget", "#!/bin/sh\nprintf 'Gefunden Claude Code\\nVersion\\n-------\\n2.1.9\\n2.1.8\\n'\n");
        lab.pages.insert("https://registry.npmjs.org/-/package/@openai%2fcodex/dist-tags".into(), r#"{"alpha":"0.99.0-alpha.1","latest":"0.98.0"}"#.into());
        lab.pages.insert("https://releases.openai.com/codex/channels/latest".into(), r#"{"tag_name":"rust-v0.98.1"}"#.into());
        lab.machine(|machine| {
            let read = |feed: Feed| newest(&feed, machine).unwrap().unwrap();
            let plain = |version: &str| Released { version: version.into(), at: None };
            assert_eq!(read(Feed::Brew { brew: brew.clone(), name: "gemini-cli".into(), cask: false }), plain("0.9.1"));
            assert_eq!(read(Feed::Brew { brew, name: "codex".into(), cask: true }), plain("1.4.0"));
            assert_eq!(read(Feed::Winget { winget, id: "Anthropic.ClaudeCode".into() }), plain("2.1.9"));
            assert_eq!(read(Feed::Npm("@openai/codex")), Released { version: "1.5.0".into(), at: Some(DAY) });
            assert_eq!(read(Feed::Tags("@openai/codex")), plain("0.98.0"));
            assert_eq!(read(Feed::Codex), plain("0.98.1"));
            assert_eq!(newest(&Feed::Unknown, machine), Ok(None));
            assert!(newest(&Feed::Muse, machine).is_err(), "no answer is an error, never up to date");
        });
    }

    /// An npm whose `install` runs `script` with `$pkg`, the package's folder, and `$version`, the one asked for.
    fn with_npm(script: &str) -> (Lab, PathBuf) {
        let lab = Lab::new();
        let folder = lab.at("node/lib/node_modules/@openai/codex");
        lab.write("node/lib/node_modules/@openai/codex/package.json", r#"{"name":"@openai/codex","version":"1.0.0"}"#);
        let file = lab.write("node/lib/node_modules/@openai/codex/codex.js", "#!/bin/sh\necho codex-cli 1.0.0\n");
        let npm = format!(
            "#!/bin/sh\npkg='{}'\nfor version; do :; done\nversion=\"${{version##*@}}\"\nput() {{ printf '{{\"name\":\"@openai/codex\",\"version\":\"%s\"}}' \"$1\" > \"$pkg/package.json\"; printf '#!/bin/sh\\necho codex-cli %s\\nexit %s\\n' \"$1\" \"$2\" > \"$pkg/codex.js\"; }}\n{script}\n",
            folder.display()
        );
        lab.write("node/bin/npm", &npm);
        let path = link(&file, lab.at("node/bin/codex"));
        (lab, path)
    }

    fn updated(lab: &Lab, path: &Path) -> (Result<String, String>, run::State) {
        lab.machine(|machine| {
            let install = recognise(cli("codex"), path, machine);
            let before = run::state(path, &install, machine);
            assert_eq!(before, run::State { version: "1.0.0".into(), starts: true });
            let done = run::update(cli("codex"), path, &install, &before, "2.0.0", machine);
            (done, run::state(path, &recognise(cli("codex"), path, machine), machine))
        })
    }

    #[test]
    fn an_update_installs_the_version_that_was_confirmed() {
        let (lab, path) = with_npm("put \"$version\" 0");
        assert_eq!(updated(&lab, &path), (Ok("2.0.0".into()), run::State { version: "2.0.0".into(), starts: true }));
    }

    #[test]
    fn after_a_failed_update_the_version_from_before_still_starts() {
        let works = run::State { version: "1.0.0".into(), starts: true };
        let (lab, path) = with_npm("echo 'npm error code EACCES' >&2; echo 'npm error syscall rename' >&2; echo 'npm error Your account may not write there' >&2; exit 243");
        let (done, after) = updated(&lab, &path);
        assert_eq!(done.unwrap_err(), "npm could not install 2.0.0: npm error Your account may not write there. Version 1.0.0 still runs.");
        assert_eq!(after, works);

        // The installer breaks off halfway: the package is gone, and the one from before is installed again.
        let (lab, path) = with_npm("if [ \"$version\" = 2.0.0 ]; then rm \"$pkg\"/*; exit 1; fi; put \"$version\" 0; chmod +x \"$pkg/codex.js\"");
        let (done, after) = updated(&lab, &path);
        assert!(done.as_ref().unwrap_err().ends_with("Version 1.0.0 was put back and runs."), "{done:?}");
        assert_eq!(after, works);

        // It installs, and what it installed does not start.
        let (lab, path) = with_npm("if [ \"$version\" = 2.0.0 ]; then put 2.0.0 1; else put \"$version\" 0; fi");
        let (done, after) = updated(&lab, &path);
        assert_eq!(done.unwrap_err(), "Version 2.0.0 does not start. Version 1.0.0 was put back and runs.");
        assert_eq!(after, works);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_computer_stays_awake_while_an_installer_runs() {
        let hold = format!("caffeinate -i -w {}", std::process::id());
        let (lab, path) = with_npm(&format!("pgrep -f '{hold}' > \"$pkg/../awake\"; put \"$version\" 0"));
        updated(&lab, &path).0.unwrap();
        let held = std::fs::read_to_string(lab.at("node/lib/node_modules/@openai/awake")).unwrap();
        assert!(!held.trim().is_empty(), "no caffeinate ran beside the installer");
        assert!(!std::process::Command::new("pgrep").args(["-f", &hold]).output().unwrap().status.success(), "and it ended with it");
    }
}

/// npm on Windows: `codex.cmd` beside `node_modules`, whose package has the program itself.
#[cfg(windows)]
mod windows {
    use super::*;

    fn npm(lab: &Lab) -> (PathBuf, PathBuf) {
        let package = "npm/node_modules/@openai/codex";
        lab.write(&format!("{package}/package.json"), r#"{"name":"@openai/codex","version":"1.0.0"}"#);
        let exe = lab.at(&format!("{package}/vendor/codex.exe"));
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        std::fs::copy(r"C:\Windows\System32\ping.exe", &exe).unwrap();
        let manifest = lab.at(&format!("{package}/package.json"));
        // Each version this npm installs is the one its last argument names.
        let script = format!(
            "@echo off\r\nfor %%a in (%*) do set last=%%~a\r\nfor /f \"tokens=2 delims=@\" %%v in (\"%last%\") do echo {{\"name\":\"@openai/codex\",\"version\":\"%%v\"}}> \"{}\"\r\n",
            manifest.display()
        );
        lab.write("npm/npm.cmd", &script);
        (lab.write("npm/codex.cmd", "@echo off\r\necho codex-cli\r\n"), exe)
    }

    #[test]
    fn an_npm_cli_updates_and_one_whose_exe_runs_is_left_alone() {
        let lab = Lab::new();
        let (path, exe) = npm(&lab);
        lab.machine(|machine| {
            let install = recognise(cli("codex"), &path, machine);
            assert_eq!((install.source, install.feed == Feed::Npm("@openai/codex")), ("npm", true));
            let before = run::state(&path, &install, machine);
            assert_eq!(before, run::State { version: "1.0.0".into(), starts: true });

            let mut running = std::process::Command::new(&exe).args(["-n", "60", "127.0.0.1"]).stdout(Stdio::null()).spawn().unwrap();
            assert_eq!(run::in_use(&install).as_deref(), Some(exe.as_path()), "its program runs, so nothing is replaced");
            running.kill().unwrap();
            running.wait().unwrap();
            assert_eq!(run::in_use(&install), None);

            assert_eq!(run::update(cli("codex"), &path, &install, &before, "2.0.0", machine), Ok("2.0.0".into()));
        });
    }
}
