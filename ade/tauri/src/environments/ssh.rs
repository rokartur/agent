//! `ssh` as the route to administer a host: check it, install agent and its listener there, restart or remove the
//! listener. Sessions do not run over this route. They reach the host's session server through `agent connect`, on
//! the tailnet, where Tailscale proves who connects (ADR 0002).
//!
//! Every run forbids forwarding and local commands, whatever `~/.ssh/config` says, so a route opens no tunnel. Host
//! key checking is `ask`, never weaker: an unknown key is a question in the window and a changed key ends the run.
//! Connection sharing is the user's own: a live `ControlMaster` from `~/.ssh/config` is used, so a host that asks for
//! a second factor asks once, in the user's terminal.
//! The script goes to the host's `sh` on stdin, so the user's login shell there, fish or another, never parses it.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use ade_core::agents::attach;
use serde::Serialize;

/// `INSTALLER` of `cli/src/service.rs`.
pub const INSTALLER: &str = "https://agent.rokartur.com/install.sh";
/// The lines a script reports its findings on, so a login banner or a profile's output is not read as one.
pub const FACT: &str = "agent-env:";
const INCLUDE_DEPTH: usize = 4;

/// A host `~/.ssh/config` names.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct SshHost {
    pub alias: String,
    pub hostname: String,
    pub user: String,
    pub port: String,
}

/// An alias or `user@host`, as `ssh` takes a destination. It is passed after `--` too, so it is never an option.
pub fn valid_target(target: &str) -> Result<(), String> {
    let allowed = |byte: u8| byte.is_ascii_alphanumeric() || b"._-@:[]%+".contains(&byte);
    if target.is_empty() || target.len() > 255 || target.starts_with('-') || !target.bytes().all(allowed) || target.starts_with('@') || target.ends_with('@') {
        return Err(format!("{target:?} is not an ssh destination. Use an alias from ~/.ssh/config or user@host. Nothing was changed."));
    }
    Ok(())
}

/// The hosts of `~/.ssh/config` and the files it includes that name one computer: a pattern is not a host.
pub fn discover(home: &Path) -> Vec<SshHost> {
    let mut hosts: Vec<SshHost> = Vec::new();
    read_config(&home.join(".ssh").join("config"), &home.join(".ssh"), home, 0, &mut hosts);
    hosts.retain(|host| valid_target(&host.alias).is_ok());
    hosts.sort_by(|a, b| a.alias.cmp(&b.alias));
    hosts.dedup_by(|later, first| later.alias == first.alias);
    hosts
}

fn read_config(file: &Path, dir: &Path, home: &Path, depth: usize, hosts: &mut Vec<SshHost>) {
    let Ok(text) = std::fs::read_to_string(file) else { return };
    // The aliases the current `Host` line names, as indexes into `hosts`.
    let mut current: Vec<usize> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, value) = line.split_once(|c: char| c.is_whitespace() || c == '=').unwrap_or((line, ""));
        let value = value.trim().trim_start_matches('=').trim();
        let unquoted = |word: &str| word.trim_matches('"').to_string();
        match key.to_ascii_lowercase().as_str() {
            "host" => {
                current.clear();
                for alias in value.split_whitespace().map(unquoted).filter(|alias| !alias.contains(['*', '?', '!'])) {
                    hosts.push(SshHost { alias, hostname: String::new(), user: String::new(), port: String::new() });
                    current.push(hosts.len() - 1);
                }
            }
            "match" => current.clear(),
            "include" if depth < INCLUDE_DEPTH => {
                for pattern in value.split_whitespace().map(unquoted) {
                    let path = match pattern.strip_prefix("~/") {
                        Some(rest) => home.join(rest),
                        None if Path::new(&pattern).is_absolute() => PathBuf::from(&pattern),
                        None => dir.join(&pattern),
                    };
                    for included in expand(&path) {
                        read_config(&included, dir, home, depth + 1, hosts);
                    }
                }
            }
            // ssh takes the first value it reads for a key.
            "hostname" => current.iter().for_each(|at| hosts[*at].hostname = first(&hosts[*at].hostname, value)),
            "user" => current.iter().for_each(|at| hosts[*at].user = first(&hosts[*at].user, value)),
            "port" => current.iter().for_each(|at| hosts[*at].port = first(&hosts[*at].port, value)),
            _ => {}
        }
    }
}

fn first(known: &str, value: &str) -> String {
    if known.is_empty() { value.trim_matches('"').to_string() } else { known.to_string() }
}

/// `path`, or the files its last component's `*` matches, in name order as ssh reads them.
fn expand(path: &Path) -> Vec<PathBuf> {
    let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let Some((before, after)) = name.split_once('*') else { return vec![path.to_path_buf()] };
    let Some(dir) = path.parent() else { return Vec::new() };
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            name.len() >= before.len() + after.len() && name.starts_with(before) && name.ends_with(after) && !name.starts_with('.')
        })
        .map(|entry| entry.path())
        .collect();
    found.sort();
    found
}

/// The directory `ssh` itself reads its files from, which is the account's home and not `$HOME`.
fn own_ssh_dir() -> Option<&'static PathBuf> {
    static DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
    DIR.get_or_init(|| {
        let output = attach::isolated("ssh").args(["-G", "localhost"]).stdin(std::process::Stdio::null()).output().ok()?;
        let text = String::from_utf8_lossy(&output.stdout).into_owned();
        let files = text.lines().find_map(|line| line.strip_prefix("userknownhostsfile "))?;
        Path::new(files.split_whitespace().next()?).parent().map(Path::to_path_buf)
    })
    .as_ref()
}

/// The options that keep a run inside `home` when the app runs on a home that is not the account's, as a sandboxed
/// profile or a test does: `ssh` would otherwise read the account's config, keys and known hosts.
fn home_options(home: &Path, own: Option<&Path>) -> Vec<String> {
    let dir = home.join(".ssh");
    if own.is_none_or(|own| own == dir) {
        return Vec::new();
    }
    let config = dir.join("config");
    let config = if config.is_file() { config.to_string_lossy().into_owned() } else { "none".to_string() };
    vec!["-F".into(), config, "-o".into(), format!("UserKnownHostsFile={}", dir.join("known_hosts").display()), "-o".into(), "GlobalKnownHostsFile=/dev/null".into()]
}

/// The arguments of one run on `target`. `asks` is whether a window can answer `ssh`'s questions: without one `ssh`
/// fails instead of waiting for an answer nobody sees.
pub fn arguments(home: &Path, own: Option<&Path>, target: &str, asks: bool) -> Vec<String> {
    let mut args = home_options(home, own);
    for option in [
        if asks { "BatchMode=no" } else { "BatchMode=yes" },
        "StrictHostKeyChecking=ask",
        "ClearAllForwardings=yes",
        "ForwardAgent=no",
        "ForwardX11=no",
        "PermitLocalCommand=no",
        // An alias's own command would take the place of the script.
        "RemoteCommand=none",
        "RequestTTY=no",
        "ConnectTimeout=10",
        "ServerAliveInterval=5",
        "ServerAliveCountMax=3",
        "NumberOfPasswordPrompts=2",
    ] {
        args.extend(["-o".to_string(), option.to_string()]);
    }
    // The script is the standard input of `sh` there; `ssh` takes the destination after `--` as no option.
    args.extend(["--".to_string(), target.to_string(), "sh".to_string()]);
    args
}

pub fn command(home: &Path, target: &str, asks: bool) -> Result<Command, String> {
    valid_target(target)?;
    let mut command = attach::isolated("ssh");
    command.args(arguments(home, own_ssh_dir().map(PathBuf::as_path), target, asks));
    Ok(command)
}

/// A preview is an explicit, separate action: no shell, configured forwards or interactive authentication. OpenSSH's
/// stdio mode connects only to the loopback port selected by the owner. It goes over the user's live `ControlMaster`
/// when there is one, the only way to a host that wants a password or a code, and never becomes one itself.
pub(crate) fn preview(home: &Path, target: &str, port: u16) -> Result<Command, String> {
    valid_target(target)?;
    let mut command = attach::isolated("ssh");
    command.args(home_options(home, own_ssh_dir().map(PathBuf::as_path)));
    for option in [
        "BatchMode=yes",
        "StrictHostKeyChecking=yes",
        "ControlMaster=no",
        "ClearAllForwardings=yes",
        "ForwardAgent=no",
        "ForwardX11=no",
        "PermitLocalCommand=no",
        "RemoteCommand=none",
        "ConnectTimeout=10",
        "ServerAliveInterval=10",
        "ServerAliveCountMax=2",
    ] {
        command.args(["-o", option]);
    }
    command.args(["-T", "-W", &format!("127.0.0.1:{port}"), "--", target]);
    Ok(command)
}

/// Why a run of `ssh` itself failed (it exits 255), in words that say what to do.
pub fn failure(target: &str, reason: &str) -> String {
    let advice = if reason.contains("Host key verification failed") || reason.contains("REMOTE HOST IDENTIFICATION HAS CHANGED") {
        "The host's key was not confirmed or does not match the one saved for it. Nothing was run there. If the host was reinstalled, remove its old key with `ssh-keygen -R` after you checked the new one, then retry."
    } else if reason.contains("Permission denied") {
        "The host refused the sign-in. Nothing was run there. Check the user name, add your key to the host or answer its questions, then retry."
    } else if reason.contains("Could not resolve hostname") || reason.contains("timed out") || reason.contains("Connection refused") || reason.contains("No route to host") {
        "The host was not reached. Nothing was run there. Check its name, that it is on and that ssh is enabled on it, then retry."
    } else {
        "Nothing was run there. Check that `ssh` to it works in a terminal, then retry."
    };
    format!("ssh to {target} failed: {reason}. {advice}")
}

/// Why a preview got nothing from `port` on `target`, from what its `ssh` wrote.
pub(crate) fn preview_failure(target: &str, port: u16, said: &str) -> String {
    let reason = said.lines().map(str::trim).rfind(|line| !line.is_empty()).unwrap_or("it wrote no reason");
    // Over a shared connection ssh gives the second, shorter reason.
    if said.contains("open failed") || said.contains("Session open refused by peer") {
        return format!("Nothing answers on port {port} of {target}. Start the server there, then reload.");
    }
    if said.contains("Permission denied") {
        return format!(
            "ssh to {target} failed: {reason}. A forwarded port cannot ask for a password or a code. Add your key to the host, or set ControlMaster and ControlPath for it in ~/.ssh/config, sign in with `ssh {target}` in a terminal and keep it open, then reload."
        );
    }
    failure(target, reason)
}

/// The systems `site/install.sh` has a release for. Both scripts ask it, so a check says what the setup would refuse.
const PLATFORM: &str = r#"supported() {
  os=$(uname -s 2>/dev/null)
  arch=$(uname -m 2>/dev/null)
  case "$os:$arch" in
    Linux:x86_64|Linux:aarch64|Linux:arm64|Darwin:arm64|Darwin:aarch64|Darwin:x86_64) ;;
    *) return 1 ;;
  esac
}
"#;

/// Finds agent as a login shell does, since a non-interactive `ssh` command gets a short PATH, then where the
/// installer puts it.
const FIND: &str = r#"find_agent() {
  bin=$("${SHELL:-/bin/sh}" -lc "command -v agent" 2>/dev/null | tail -n 1)
  [ -x "$bin" ] || bin=$(command -v agent 2>/dev/null)
  [ -x "$bin" ] || bin="$HOME/.local/bin/agent"
}
"#;

/// Reads what the host is and runs; changes nothing there.
pub fn check_script() -> String {
    format!(
        r#"{FIND}{PLATFORM}main() {{
  say() {{ printf '{FACT}%s=%s\n' "$1" "$2"; }}
  supported || say unsupported yes
  say os "$os"
  say arch "$arch"
  find_agent
  if [ -x "$bin" ]; then
    say agent "$("$bin" --version 2>/dev/null | head -n 1)"
    # A release without --check would take it as an unknown word, so its help is read first.
    # Its answer and its reason for having none are both the last line.
    if "$bin" --help 2>/dev/null | grep -q -e "--check only says"; then
      say update "$("$bin" update --check 2>&1 | grep . | tail -n 1)"
    fi
    say service "$("$bin" service status 2>&1 | head -n 1)"
  else
    say agent ""
  fi
  ts=$(command -v tailscale 2>/dev/null)
  [ -x "$ts" ] || ts=/Applications/Tailscale.app/Contents/MacOS/Tailscale
  if [ -x "$ts" ]; then
    say tailscale "$(TAILSCALE_BE_CLI=1 "$ts" status --json --peers=false 2>/dev/null | tr -d '\n' | sed -n 's/.*"Self"[^}}]*"DNSName": *"\([^".]*\).*/\1/p')"
  fi
}}
main </dev/null
"#
    )
}

/// `remote_install` of `cli/src/service.rs`: installs agent when it is missing, refuses a release without
/// `agent service`, then installs the listener from the login shell, whose PATH the sessions there get.
pub fn install_script() -> String {
    format!(
        r#"{FIND}{PLATFORM}main() {{
  if ! supported; then
    echo "Unsupported Agent host ($os $arch). Choose macOS or Linux on arm64 or x86_64. Nothing was downloaded." >&2
    exit 1
  fi
  find_agent
  if [ ! -x "$bin" ]; then
    echo "Installing agent..."
    curl -fsSL {INSTALLER} | sh || exit 1
    bin="$HOME/.local/bin/agent"
  fi
  if ! "$bin" --help | grep -q "service install"; then
    echo "$("$bin" --version) here has no agent service; run agent update here, then try again." >&2
    exit 1
  fi
  echo "Found $("$bin" --version) at $bin; installing the listener..."
  exec "${{SHELL:-/bin/sh}}" -lc "'$bin' service install"
}}
main </dev/null
"#
    )
}

/// `agent update` on the host. A release that knows `--unattended` refuses, before it changes anything, sessions too
/// large to convert while a connection waits; an older one updates as it always did. One from before `agent update`
/// would take the word as a message and run an agent turn, so it is refused first.
pub fn update_script() -> String {
    format!(
        r#"{FIND}main() {{
  find_agent
  if [ ! -x "$bin" ]; then
    echo "agent is not installed here." >&2
    exit 1
  fi
  printf '{FACT}before=%s\n' "$("$bin" --version 2>/dev/null | head -n 1)"
  help=$("$bin" --help 2>/dev/null)
  case "$help" in
    *--unattended*) exec "$bin" update --unattended ;;
    *"  update "*) exec "$bin" update ;;
  esac
  echo "$("$bin" --version) here has no agent update; install it again with curl -fsSL {INSTALLER} | sh" >&2
  exit 1
}}
main </dev/null
"#
    )
}

/// The version `agent update --check` offers: empty when there is none, None when `answer` says neither.
pub fn offered(answer: &str) -> Option<String> {
    if answer.ends_with(" is up to date.") {
        return Some(String::new());
    }
    answer.strip_prefix("agent v")?.split_once(" is available.").map(|(version, _)| version.to_string())
}

/// Why `answer` names no version, as `agent update --check` said it: None when it does, or when nothing was said.
pub fn refused(answer: &str) -> Option<String> {
    let reason = answer.trim().trim_start_matches("error: ");
    (!reason.is_empty() && offered(answer).is_none()).then(|| ade_core::log::redact(reason))
}

/// `agent service <verb>` on the host, for `restart` and `uninstall`.
pub fn service_script(verb: &str) -> String {
    debug_assert!(matches!(verb, "restart" | "uninstall" | "status"));
    format!(
        r#"{FIND}main() {{
  find_agent
  if [ ! -x "$bin" ]; then
    echo "agent is not installed here." >&2
    exit 1
  fi
  exec "$bin" service {verb}
}}
main </dev/null
"#
    )
}

/// The facts a script reported, by name.
pub fn facts(output: &str) -> std::collections::BTreeMap<String, String> {
    output.lines().filter_map(|line| line.trim().strip_prefix(FACT)).filter_map(|fact| fact.split_once('=')).map(|(key, value)| (key.to_string(), value.trim().to_string())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_destination_that_could_be_an_option_or_a_command_is_refused() {
        for target in ["", "-oProxyCommand=sh", "box; rm -rf ~", "a b", "box\n", "$(id)", "@box", "user@", "`id`", "box|sh"] {
            assert!(valid_target(target).is_err(), "{target}");
        }
        for target in ["box", "me@box.example.com", "me@[fe80::1%en0]", "host-1_a", "me@10.0.0.2"] {
            assert!(valid_target(target).is_ok(), "{target}");
        }
    }

    #[test]
    fn a_run_asks_about_unknown_keys_forbids_tunnels_and_never_weakens_what_the_config_says() {
        let home = Path::new("/home/me");
        let args = arguments(home, Some(Path::new("/home/me/.ssh")), "me@box", true);
        let options: Vec<&str> = args.iter().map(String::as_str).collect();
        for needed in ["StrictHostKeyChecking=ask", "ClearAllForwardings=yes", "ForwardAgent=no", "ForwardX11=no", "PermitLocalCommand=no", "RemoteCommand=none", "BatchMode=no"] {
            assert!(options.contains(&needed), "{needed}");
        }
        assert_eq!(&options[options.len() - 3..], ["--", "me@box", "sh"]);
        assert!(!options.contains(&"-F"));
        let joined = options.join(" ");
        for forbidden in ["StrictHostKeyChecking=no", "StrictHostKeyChecking=accept-new", "UserKnownHostsFile=/dev/null", " -L", " -R", " -D", " -A", " -N"] {
            assert!(!joined.contains(forbidden), "{forbidden}");
        }
        assert!(arguments(home, None, "box", false).contains(&"BatchMode=yes".to_string()));
        // A live master of the user's own carries both kinds of run; neither turns that off.
        assert!(!joined.contains("Control"));
        let preview = format!("{:?}", preview(home, "box", 6789).unwrap());
        assert!(preview.contains("ControlMaster=no") && !preview.contains("ControlPath") && preview.contains("BatchMode=yes"), "{preview}");
    }

    #[test]
    fn a_preview_that_got_nothing_says_what_to_do_about_it() {
        let closed = preview_failure("box", 6789, "channel 0: open failed: connect failed: Connection refused\r\nstdio forwarding failed\r\n");
        assert_eq!(closed, "Nothing answers on port 6789 of box. Start the server there, then reload.");
        assert_eq!(preview_failure("box", 6789, "Stdio forwarding request failed: Session open refused by peer\r\n"), closed);
        let refused = preview_failure("me@box", 6789, "Authorized use only.\nme@box: Permission denied (password,keyboard-interactive).\n\n");
        assert!(refused.contains("Permission denied (password,keyboard-interactive).") && refused.contains("`ssh me@box`") && refused.contains("ControlMaster"), "{refused}");
        assert!(preview_failure("box", 1, "Host key verification failed.\n").contains("ssh-keygen -R"));
        assert!(preview_failure("box", 1, "").contains("it wrote no reason"));
    }

    #[test]
    fn a_redirected_home_keeps_ssh_inside_it() {
        let home = tempfile::tempdir().unwrap();
        let account = Path::new("/Users/someone/.ssh");
        let args = arguments(home.path(), Some(account), "box", true);
        assert_eq!(&args[..2], ["-F".to_string(), "none".to_string()]);
        assert!(args.contains(&format!("UserKnownHostsFile={}", home.path().join(".ssh").join("known_hosts").display())));
        std::fs::create_dir_all(home.path().join(".ssh")).unwrap();
        std::fs::write(home.path().join(".ssh").join("config"), "").unwrap();
        assert_eq!(arguments(home.path(), Some(account), "box", true)[1], home.path().join(".ssh").join("config").to_string_lossy());
    }

    #[test]
    fn the_config_lists_named_hosts_through_includes_and_skips_patterns() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join(".ssh");
        std::fs::create_dir_all(dir.join("conf.d")).unwrap();
        std::fs::write(
            dir.join("config"),
            "# mine\nInclude conf.d/*.conf\nHost studio  work-*  \"quoted\"\n  HostName studio.example.com\n  User me\n  Port 2222\n  HostName ignored.example.com\nHost *\n  User everyone\nMatch host x\n  User nobody\nHost=eq\n  HostName=eq.example.com\nHost -bad\n",
        )
        .unwrap();
        std::fs::write(dir.join("conf.d/a.conf"), "Host included\n  HostName 10.0.0.9\nInclude ~/.ssh/conf.d/deep\n").unwrap();
        std::fs::write(dir.join("conf.d/deep"), "Host deep\n").unwrap();
        std::fs::write(dir.join("conf.d/skipped.txt"), "Host skipped\n").unwrap();
        let found = discover(home.path());
        let host = |alias: &str, hostname: &str, user: &str, port: &str| SshHost { alias: alias.into(), hostname: hostname.into(), user: user.into(), port: port.into() };
        assert_eq!(
            found,
            [
                host("deep", "", "", ""),
                host("eq", "eq.example.com", "", ""),
                host("included", "10.0.0.9", "", ""),
                host("quoted", "studio.example.com", "me", "2222"),
                host("studio", "studio.example.com", "me", "2222")
            ]
        );
        assert!(discover(Path::new("/nonexistent")).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn unsupported_hosts_are_rejected_before_download() {
        let home = std::env::temp_dir().join(format!("ade-env-platform-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        for (name, script) in [("uname", r#"case "$1" in -s) echo "$OS_TEST";; -m) echo "$ARCH_TEST";; esac"#), ("curl", r#"echo attempted > "$HOME/download"; exit 1"#)] {
            let path = home.join(name);
            std::fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
            std::fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        }
        for (os, arch) in [("FreeBSD", "x86_64"), ("Linux", "riscv64"), ("Darwin", "unknown")] {
            let out = std::process::Command::new("/bin/sh")
                .args(["-c", &install_script()])
                .env_clear()
                .env("PATH", &home)
                .env("HOME", &home)
                .env("SHELL", "/bin/false")
                .env("OS_TEST", os)
                .env("ARCH_TEST", arch)
                .output()
                .unwrap();
            assert!(!out.status.success());
            assert!(String::from_utf8_lossy(&out.stderr).contains(&format!("Unsupported Agent host ({os} {arch})")));
            assert!(!home.join("download").exists());
            let check = |os: &str, arch: &str| {
                let out = std::process::Command::new("/bin/sh")
                    .args(["-c", &check_script()])
                    .env_clear()
                    .env("PATH", format!("{}:/usr/bin:/bin", home.display()))
                    .env("HOME", &home)
                    .env("SHELL", "/bin/false")
                    .env("OS_TEST", os)
                    .env("ARCH_TEST", arch)
                    .output()
                    .unwrap();
                facts(&String::from_utf8_lossy(&out.stdout))
            };
            let found = check(os, arch);
            assert_eq!((found["os"].as_str(), found["arch"].as_str(), found["unsupported"].as_str()), (os, arch, "yes"));
            assert!(!check("Linux", "aarch64").contains_key("unsupported"));
        }
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn the_answer_of_a_check_is_a_version_none_or_unknown() {
        assert_eq!(offered("agent v0.2.0-beta.1 is available. Install it with agent update."), Some("0.2.0-beta.1".into()));
        assert_eq!(offered("agent v0.1.159 is up to date."), Some(String::new()));
        assert_eq!(offered("error: Only release builds update themselves."), None);
        assert_eq!(offered(""), None);
        assert_eq!(refused("error: Only release builds update themselves."), Some("Only release builds update themselves.".into()));
        for answered in ["", "agent v0.1.159 is up to date.", "agent v0.1.160 is available. Install it with agent update."] {
            assert_eq!(refused(answered), None, "{answered}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_check_reports_the_answer_of_agent_or_why_it_has_none() {
        let home = tempfile::tempdir().unwrap();
        let bin = home.path().join(".local/bin");
        std::fs::create_dir_all(&bin).unwrap();
        let found = |help: &str, update: &str| {
            let agent = bin.join("agent");
            std::fs::write(&agent, format!("#!/bin/sh\ncase \"$1\" in --help) echo '{help}';; --version) echo 'agent 0.0.1';; update) {update};; *) echo 'Not installed.';; esac\n")).unwrap();
            std::fs::set_permissions(&agent, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
            let out = std::process::Command::new("/bin/sh").args(["-c", &check_script()]).env_clear().env("PATH", "/usr/bin:/bin").env("HOME", home.path()).env("SHELL", "/bin/sh").output().unwrap();
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            facts(&String::from_utf8(out.stdout).unwrap())
        };
        let help = "  --check only says whether there is a newer one";
        assert_eq!(found(help, "echo Checking >&2; echo 'agent v0.0.1 is up to date.'")["update"], "agent v0.0.1 is up to date.");
        assert_eq!(found(help, "echo 'error: Cannot check for updates: GitHub answered 403.' >&2; exit 1")["update"], "error: Cannot check for updates: GitHub answered 403.");
        // A release from before --check is not asked: it would install.
        assert!(!found("  update  Install the newest release", "echo installed").contains_key("update"));
    }

    #[cfg(unix)]
    #[test]
    fn an_update_asks_the_hosts_agent_only_for_what_its_help_names() {
        let home = tempfile::tempdir().unwrap();
        let bin = home.path().join(".local/bin");
        std::fs::create_dir_all(&bin).unwrap();
        let run = |help: &str| {
            let agent = bin.join("agent");
            std::fs::write(&agent, format!("#!/bin/sh\ncase \"$1\" in --help) echo '{help}';; --version) echo 'agent 0.0.1';; *) echo \"ran: $*\";; esac\n")).unwrap();
            std::fs::set_permissions(&agent, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
            let out = std::process::Command::new("/bin/sh").args(["-c", &update_script()]).env_clear().env("PATH", "/usr/bin:/bin").env("HOME", home.path()).env("SHELL", "/bin/sh").output().unwrap();
            (out.status.success(), String::from_utf8(out.stdout).unwrap(), String::from_utf8(out.stderr).unwrap())
        };
        let before = "agent-env:before=agent 0.0.1\n";
        assert_eq!(run("  update [version]  Check. --unattended is"), (true, format!("{before}ran: update --unattended\n"), String::new()));
        assert_eq!(run("  update            Check for a newer release"), (true, format!("{before}ran: update\n"), String::new()));
        let (ok, out, err) = run("  attach [id]");
        assert!(!ok && out == before && err.contains("agent 0.0.1 here has no agent update"), "{out}{err}");
    }

    #[test]
    fn facts_are_read_from_marked_lines_only_and_failures_say_what_to_do() {
        let output = "Welcome to box\nos=fake\nagent-env:os=Linux\nagent-env:agent=agent 0.1.149\nagent-env:service=Running, pid 4.\nagent-env:tailscale=\n";
        let found = facts(output);
        assert_eq!((found["os"].as_str(), found["agent"].as_str(), found["service"].as_str(), found["tailscale"].as_str()), ("Linux", "agent 0.1.149", "Running, pid 4.", ""));
        assert!(failure("box", "Host key verification failed.").contains("was not confirmed"));
        assert!(failure("box", "me@box: Permission denied (publickey).").contains("refused the sign-in"));
        assert!(failure("box", "ssh: connect to host box port 22: Connection refused").contains("was not reached"));
        for script in [check_script(), install_script(), update_script(), service_script("restart")] {
            assert!(script.ends_with("main </dev/null\n") && script.contains("find_agent"));
        }
        assert!(!check_script().contains("install") && install_script().contains(INSTALLER));
    }
}
