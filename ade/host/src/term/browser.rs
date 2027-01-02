//! Pages that programs open come to the browser of their thread. Terminals and agents' commands get `BROWSER` and, on
//! macOS and Linux, an `open` or `xdg-open` of ours first in `PATH`. Each runs this app's `browser open`, which hands
//! the page to the running window; whatever is no page goes to the system's own opener.

use std::ffi::OsString;
#[cfg(unix)]
use std::io::Write as _;
use std::io::{BufRead, BufReader};
use std::path::Path;
#[cfg(unix)]
use std::path::PathBuf;
use std::time::Duration;

use ade_core::local_socket::{self, Stream};
use serde_json::json;

/// Names an agent's command in place of a terminal: its proof says which thread's it is.
pub(super) const SESSION: &str = "session";
pub(super) const SESSION_ENV: &str = "AGENT_PAGE_SESSION";
pub(super) const SOCKET_ENV: &str = "AGENT_PAGE_SOCKET";

/// The variables a program in a thread gets, for `var` the ones it starts with. `interactive` is a shell the user types in.
#[cfg(unix)]
pub(super) fn environment(root: &Path, executable: &Path, var: impl Fn(&str) -> Option<OsString>, interactive: bool) -> Vec<(String, OsString)> {
    let path = var("PATH").unwrap_or_default();
    let Some(installed) = install(root, executable, &path) else { return Vec::new() };
    let mut env = Vec::new();
    // The user's own choice stays, an empty one too.
    if var("BROWSER").is_none() && splits_into_one_word(&installed.launcher) {
        env.push(("BROWSER".to_string(), installed.launcher.clone().into_os_string()));
    }
    let folders = std::iter::once(installed.bin.clone()).chain(std::env::split_paths(&path).filter(|dir| *dir != installed.bin));
    let Ok(path) = std::env::join_paths(folders) else { return env };
    env.push(("PATH".into(), path));
    env.extend(shells(&installed, var, interactive));
    env
}

/// This app is the browser itself: a `.cmd` script would read the `&` of a URL as the end of the command. `/` because
/// tools split BROWSER as a shell does and would drop each `\`.
#[cfg(windows)]
pub(super) fn environment(_root: &Path, executable: &Path, var: impl Fn(&str) -> Option<OsString>, _interactive: bool) -> Vec<(String, OsString)> {
    let Some(path) = executable.to_str().map(|path| path.replace('\\', "/")) else { return Vec::new() };
    if var("BROWSER").is_some() || path.contains(|c: char| c.is_whitespace() || "'\"`$&".contains(c)) {
        return Vec::new();
    }
    vec![("BROWSER".into(), path.into())]
}

/// A login shell puts the system's folders first again (`path_helper` on macOS) or sets `PATH` anew (Debian's
/// /etc/profile), so each shell is given a file that runs after that.
#[cfg(unix)]
fn shells(installed: &Installed, var: impl Fn(&str) -> Option<OsString>, interactive: bool) -> Vec<(String, OsString)> {
    let mut env: Vec<(String, OsString)> = Vec::new();
    let zsh = installed.shell.join("zsh");
    let own = var("ZDOTDIR").filter(|dir| Path::new(dir) != zsh);
    env.push(("AGENT_ZDOTDIR".into(), own.unwrap_or_default()));
    env.push(("ZDOTDIR".into(), zsh.into()));
    if interactive && var("PROMPT_COMMAND").is_none() {
        env.push(("PROMPT_COMMAND".into(), bash(&installed.bin).into()));
    }
    if !interactive && var("BASH_ENV").is_none() {
        env.push(("BASH_ENV".into(), installed.shell.join("bash-env").into()));
    }
    if var("SHELL").is_some_and(|shell| Path::new(&shell).file_name() == Some("fish".as_ref())) {
        let own = var("XDG_DATA_DIRS").unwrap_or_default();
        let mut dirs = installed.shell.clone().into_os_string();
        dirs.push(":");
        dirs.push(if own.is_empty() { "/usr/local/share:/usr/share".as_ref() } else { own.as_os_str() });
        env.push(("AGENT_XDG_DATA_DIRS".into(), own));
        env.push(("XDG_DATA_DIRS".into(), dirs));
    }
    env
}

#[cfg(unix)]
struct Installed {
    bin: PathBuf,
    launcher: PathBuf,
    shell: PathBuf,
}

/// Tools split BROWSER as a shell does, and take `:` between several.
#[cfg(unix)]
fn splits_into_one_word(path: &Path) -> bool {
    path.to_str().is_some_and(|path| !path.chars().any(|c| c.is_whitespace() || "'\"\\`$;|&()<>*?[]{}!:#%".contains(c)))
}

/// Writes the scripts under `root`. None where they cannot be, and programs open pages as they did.
#[cfg(unix)]
fn install(root: &Path, executable: &Path, path: &std::ffi::OsStr) -> Option<Installed> {
    if !root.is_absolute() {
        return None;
    }
    let (bin, shell) = (root.join("bin"), root.join("shell"));
    let (launcher, wrapper) = (bin.join("ade-browser"), bin.join(if cfg!(target_os = "macos") { "open" } else { "xdg-open" }));
    let (app, own) = (quoted(executable)?, quoted(&launcher)?);
    let opener = if cfg!(target_os = "macos") { Some(PathBuf::from("/usr/bin/open")) } else { system_opener(path, &bin) };
    let system = quoted(opener.as_deref().unwrap_or(Path::new("xdg-open")))?;
    write(&launcher, &format!("#!/bin/sh\n[ -x {app} ] || exec {system} \"$@\"\nexec {app} browser open {system} \"$@\"\n"), 0o700)?;
    // Where the system has no xdg-open, programs still find none and try the next way.
    if opener.is_some() {
        // npm's `open` hands BROWSER over as `open -a <BROWSER> <url>`.
        let script = format!(
            "#!/bin/sh\nif [ \"$1\" = -a ] && [ \"$2\" = {own} ]; then shift 2; fi\n[ $# -gt 0 ] && [ -x {app} ] || exec {system} \"$@\"\nfor arg; do\n  case $arg in http://*|https://*) ;; *) exec {system} \"$@\" ;; esac\ndone\nexec {app} browser open {system} \"$@\"\n"
        );
        write(&wrapper, &script, 0o700)?;
    }
    let folder = quoted(&bin)?;
    let zsh = shell.join("zsh");
    let first = format!("path=({folder} ${{path:#{folder}}})\n");
    let restore = |saved: &str| format!("if [[ -n ${{{saved}-}} ]]; then export ZDOTDIR=${saved}; else unset ZDOTDIR; fi\n");
    let source = |file: &str| format!("[[ -r ${{ZDOTDIR-$HOME}}/{file} ]] && source \"${{ZDOTDIR-$HOME}}/{file}\"\n");
    let zshenv = format!("{}{}if [[ -o login ]]; then\n  _agent_zdotdir=${{ZDOTDIR-}}\n  ZDOTDIR={}\nelse\n  {first}fi\n", restore("AGENT_ZDOTDIR"), source(".zshenv"), quoted(&zsh)?);
    write(&zsh.join(".zshenv"), &zshenv, 0o600)?;
    write(&zsh.join(".zprofile"), &format!("{}unset _agent_zdotdir\n{}{first}", restore("_agent_zdotdir"), source(".zprofile")), 0o600)?;
    // For a program that reads `$ZDOTDIR/.zshrc` by its own hand.
    write(&zsh.join(".zshrc"), &source(".zshrc"), 0o600)?;
    write(&shell.join("bash-env"), &format!("{}\n", bash(&bin)), 0o600)?;
    let fish = format!(
        "if set -q AGENT_XDG_DATA_DIRS[1]; and test -n \"$AGENT_XDG_DATA_DIRS\"\n    set -gx XDG_DATA_DIRS $AGENT_XDG_DATA_DIRS\nelse\n    set -e XDG_DATA_DIRS\nend\nset -gx PATH {folder} (string match -v -- {folder} $PATH)\n"
    );
    write(&shell.join("fish/vendor_conf.d/agent-pages.fish"), &fish, 0o600)?;
    Some(Installed { bin, launcher, shell })
}

/// Puts `bin` first in bash's `PATH` unless it is there.
#[cfg(unix)]
fn bash(bin: &Path) -> String {
    let bin = quoted(bin).unwrap_or_default();
    format!("case $PATH in {bin}:*) ;; *) PATH={bin}:$PATH ;; esac")
}

#[cfg(unix)]
fn quoted(path: &Path) -> Option<String> {
    Some(format!("'{}'", path.to_str()?.replace('\'', "'\"'\"'")))
}

/// The system's own xdg-open: with ours asked for again, a page that no window took would go round for ever.
#[cfg(unix)]
fn system_opener(path: &std::ffi::OsStr, bin: &Path) -> Option<PathBuf> {
    std::env::split_paths(path).filter(|dir| dir.is_absolute() && dir != bin).map(|dir| dir.join("xdg-open")).find(|file| file.is_file())
}

#[cfg(unix)]
fn write(path: &Path, text: &str, mode: u32) -> Option<()> {
    use std::os::unix::fs::PermissionsExt;
    if std::fs::read_to_string(path).is_ok_and(|kept| kept == text) {
        return Some(());
    }
    let dir = path.parent()?;
    std::fs::create_dir_all(dir).ok()?;
    if !dir.symlink_metadata().ok()?.is_dir() {
        return None;
    }
    // A shell that starts now reads the old file until the new one is whole.
    let mut file = tempfile::NamedTempFile::new_in(dir).ok()?;
    file.write_all(text.as_bytes()).ok()?;
    file.as_file().set_permissions(std::fs::Permissions::from_mode(mode)).ok()?;
    file.persist(path).ok()?;
    Some(())
}

/// The exit code of `ade browser open <system opener> <url>...`, and on Windows of `ade <url>` from a program in a
/// thread; None for any other launch.
pub(super) fn command(args: &[String]) -> Option<i32> {
    #[cfg(unix)]
    if let [_, command, action, system, urls @ ..] = args
        && command == "browser"
        && action == "open"
    {
        return Some(i32::from(!urls.iter().all(|url| open(Path::new(system), url))));
    }
    #[cfg(windows)]
    if let [_, url] = args
        && is_page(url)
        && Caller::read().is_some()
    {
        return Some(i32::from(!open(Path::new("rundll32.exe"), url)));
    }
    None
}

fn is_page(url: &str) -> bool {
    (url.starts_with("https://") || url.starts_with("http://")) && !url.chars().any(char::is_control)
}

fn open(system: &Path, url: &str) -> bool {
    if url.is_empty() || url.starts_with('-') || url.chars().any(char::is_control) {
        return false;
    }
    if is_page(url) && Caller::read().and_then(|caller| caller.send(url).ok()) == Some(true) {
        return true;
    }
    let mut command = std::process::Command::new(system);
    #[cfg(windows)]
    command.arg("url.dll,FileProtocolHandler");
    // With BROWSER, xdg-open would come back here; with the rest, this app would as the default browser.
    for name in ["BROWSER", SESSION_ENV, "AGENT_TERMINAL_ID"] {
        command.env_remove(name);
    }
    command.arg(url).status().is_ok_and(|status| status.success())
}

/// Whose program this is: an agent's command in a thread, or one in a terminal.
struct Caller {
    socket: OsString,
    terminal: String,
    token: String,
}

impl Caller {
    fn read() -> Option<Caller> {
        let var = |name: &str| std::env::var(name).ok();
        if let (Some(socket), Some(token)) = (std::env::var_os(SOCKET_ENV), var(SESSION_ENV)) {
            return Some(Caller { socket, terminal: SESSION.into(), token });
        }
        Some(Caller { socket: std::env::var_os("AGENT_SOCKET")?, terminal: var("AGENT_TERMINAL_ID")?, token: var("AGENT_ACTIVITY_TOKEN")? })
    }

    fn send(&self, url: &str) -> std::io::Result<bool> {
        let mut socket: Stream = local_socket::connect(Path::new(&self.socket))?;
        let limit = Some(Duration::from_secs(3));
        socket.set_read_timeout(limit)?;
        socket.set_write_timeout(limit)?;
        std::io::Write::write_all(&mut socket, format!("{}\n", json!({"kind": "browser", "terminal": self.terminal, "token": self.token, "url": url})).as_bytes())?;
        let mut reply = String::new();
        BufReader::new(socket).read_line(&mut reply)?;
        Ok(serde_json::from_str::<serde_json::Value>(&reply).is_ok_and(|value| value["ok"] == true))
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::os::unix::fs::PermissionsExt;
    use std::process::Command;

    /// An app that prints what it was asked, and a home of its own.
    struct Fake {
        home: tempfile::TempDir,
        app: PathBuf,
    }

    impl Fake {
        fn new() -> Fake {
            let home = tempfile::Builder::new().prefix("ade-pages-").tempdir_in("/tmp").unwrap();
            let app = home.path().join("ade's app");
            script(&app, "#!/bin/sh\nprintf 'app'\nprintf ' %s' \"$@\"\n");
            Fake { home, app }
        }

        fn root(&self) -> PathBuf {
            self.home.path().join("root")
        }

        fn environment(&self, own: &[(&str, &str)], interactive: bool) -> HashMap<String, OsString> {
            let own: HashMap<&str, &str> = own.iter().copied().collect();
            environment(&self.root(), &self.app, |name| own.get(name).map(Into::into), interactive).into_iter().collect()
        }

        fn run(&self, program: &str, args: &[&str], env: &HashMap<String, OsString>) -> String {
            let output = Command::new(program).args(args).env_clear().env("HOME", self.home.path()).envs(env).output().unwrap();
            String::from_utf8_lossy(&output.stdout).trim_end().to_string()
        }
    }

    fn script(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700)).unwrap();
    }

    const PAGE: &str = "https://example.test/a?x=1&y='$(echo no)'";

    #[test]
    fn browser_is_one_word_that_hands_the_page_over_unchanged() {
        let fake = Fake::new();
        let env = fake.environment(&[("PATH", "/usr/bin:/bin")], true);
        let browser = env["BROWSER"].to_str().unwrap();
        assert!(fake.run(browser, &[PAGE], &env).starts_with("app browser open "));
        assert!(fake.run(browser, &[PAGE], &env).ends_with(&format!("open {PAGE}")));
        assert_eq!(std::fs::metadata(browser).unwrap().permissions().mode() & 0o777, 0o700);
        for bad in ["has spaces", "a'b", "a\"b", "a\\b", "a`b", "a$b", "a;b", "a\tb"] {
            let env: HashMap<_, _> = environment(&fake.home.path().join(bad), &fake.app, |_| None, true).into_iter().collect();
            assert!(!env.contains_key("BROWSER"), "{bad} would split");
        }
        for own in ["firefox", ""] {
            assert!(!fake.environment(&[("BROWSER", own)], true).contains_key("BROWSER"), "the user's BROWSER stays");
        }
    }

    #[test]
    fn the_wrapper_takes_pages_and_leaves_the_rest_to_the_system() {
        let fake = Fake::new();
        // The system's opener of this test: on macOS its path is fixed, so the script is pointed at it here.
        let system = fake.home.path().join("system/xdg-open");
        script(&system, "#!/bin/sh\nprintf 'system'\nprintf ' %s' \"$@\"\n");
        let path = format!("{}:/usr/bin:/bin", system.parent().unwrap().display());
        let env = fake.environment(&[("PATH", &path)], true);
        let wrapper = fake.root().join("bin").join(if cfg!(target_os = "macos") { "open" } else { "xdg-open" });
        let text = std::fs::read_to_string(&wrapper).unwrap().replace("'/usr/bin/open'", &format!("'{}'", system.display()));
        script(&wrapper, &text);
        let run = |args: &[&str]| fake.run(wrapper.to_str().unwrap(), args, &env);
        let launcher = fake.root().join("bin/ade-browser");
        assert_eq!(run(&[PAGE]), format!("app browser open {} {PAGE}", system.display()));
        assert_eq!(run(&["-a", launcher.to_str().unwrap(), PAGE]), format!("app browser open {} {PAGE}", system.display()), "npm's `open` with BROWSER");
        for other in [&["notes.md"][..], &["file:///tmp/a.html"], &["mailto:a@b.test"], &["-a", "Safari", PAGE], &["-R", "a b"], &[PAGE, "notes.md"], &[]] {
            assert_eq!(run(other), ["system"].iter().chain(other).copied().collect::<Vec<_>>().join(" ").trim_end());
        }
        std::fs::remove_file(&fake.app).unwrap();
        assert_eq!(run(&[PAGE]), format!("system {PAGE}"), "the app is gone");
    }

    /// The first folder of `PATH` in each login shell of this computer, after the system's own start files ran.
    #[test]
    fn our_folder_is_first_in_every_login_shell_and_the_users_files_still_run() {
        let fake = Fake::new();
        let home = fake.home.path();
        std::fs::create_dir_all(home.join("dots")).unwrap();
        std::fs::write(home.join(".zshenv"), format!("export ENV_RAN=1 ZDOTDIR='{}'\n", home.join("dots").display())).unwrap();
        std::fs::write(home.join("dots/.zprofile"), "export PROFILE_RAN=1\n").unwrap();
        std::fs::write(home.join("dots/.zshrc"), "export RC_RAN=1\n").unwrap();
        let bin = fake.root().join("bin");
        let first = |line: &str| line.split(':').next().unwrap_or_default().to_string();
        let path = ("PATH", "/usr/bin:/bin:/opt/homebrew/bin");
        let agent = fake.environment(&[path], false);
        if Path::new("/bin/zsh").exists() {
            assert_eq!(first(&fake.run("/bin/zsh", &["-lc", "print $PATH"], &agent)), bin.to_string_lossy());
            assert_eq!(first(&fake.run("/bin/zsh", &["-c", "print $PATH"], &agent)), bin.to_string_lossy());
            let said = fake.run("/bin/zsh", &["-lic", "print $ENV_RAN$PROFILE_RAN$RC_RAN $ZDOTDIR"], &agent);
            assert_eq!(said, format!("111 {}", home.join("dots").display()));
            std::fs::remove_file(home.join(".zshenv")).unwrap();
            assert_eq!(fake.run("/bin/zsh", &["-lc", "print ${ZDOTDIR-none}"], &agent), "none");
        }
        assert_eq!(first(&fake.run("/bin/bash", &["-lc", "echo $PATH"], &agent)), bin.to_string_lossy());
        let typed = fake.environment(&[path], true);
        let prompted = fake.run("/bin/bash", &["-lc", "eval \"$PROMPT_COMMAND\"; eval \"$PROMPT_COMMAND\"; echo $PATH"], &typed);
        assert_eq!(prompted.matches(&*bin.to_string_lossy()).count().min(1), 1);
        assert_eq!(first(&prompted), bin.to_string_lossy());
        for fish in ["/opt/homebrew/bin/fish", "/usr/bin/fish"] {
            if Path::new(fish).exists() {
                let env = fake.environment(&[path, ("SHELL", fish)], true);
                assert_eq!(fake.run(fish, &["-lc", "echo $PATH[1]; set -q XDG_DATA_DIRS; and echo set"], &env), bin.to_string_lossy());
                let env = fake.environment(&[path, ("SHELL", fish), ("XDG_DATA_DIRS", "/own/share")], true);
                assert_eq!(fake.run(fish, &["-lc", "echo $XDG_DATA_DIRS"], &env), "/own/share");
            }
        }
    }

    #[test]
    fn a_page_goes_to_the_app_with_its_proof_and_a_refusal_is_told() {
        let dir = tempfile::Builder::new().prefix("ade-pages-").tempdir_in("/tmp").unwrap();
        let socket = dir.path().join("s");
        let listener = local_socket::bind(&socket).unwrap();
        let app = std::thread::spawn(move || {
            listener
                .incoming()
                .take(2)
                .map(|stream| {
                    let mut stream = stream.unwrap();
                    let mut line = String::new();
                    BufReader::new(stream.try_clone().unwrap()).read_line(&mut line).unwrap();
                    let asked: serde_json::Value = serde_json::from_str(&line).unwrap();
                    writeln!(stream, "{}", json!({"ok": asked["token"] == "one.proof"})).unwrap();
                    asked
                })
                .collect::<Vec<_>>()
        });
        let caller = |token: &str| Caller { socket: socket.clone().into(), terminal: SESSION.into(), token: token.into() };
        assert!(caller("one.proof").send(PAGE).unwrap());
        assert!(!caller("another").send(PAGE).unwrap());
        let asked = app.join().unwrap();
        assert_eq!((&asked[0]["kind"], &asked[0]["terminal"], &asked[0]["url"]), (&json!("browser"), &json!("session"), &json!(PAGE)));
    }
}
