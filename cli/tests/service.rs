//! `agent service` at the process boundary: a synthetic HOME and a PATH that holds only fake system tools, so no test
//! reaches launchd, systemd, sudo or the network. A tool the fakes lack is "not found", never the computer's own.
#![cfg(unix)]
// The test plays the shell; no TUI shares its terminal, which is what process::command guards.
#![allow(clippy::disallowed_methods)]

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

const LABEL: &str = "com.rokartur.agent.tailnet";

/// Answers from the files beside it, which a test writes to set launchd's state, and logs each call.
const LAUNCHCTL: &str = r#"#!/bin/sh
dir=${0%/*}
echo "launchctl $*" >> "$dir/calls.log"
case "$1" in
  print)
    [ -f "$dir/loaded" ] || { echo "Could not find service" >&2; exit 113; }
    if [ -f "$dir/pid" ]; then printf 'job = {\n\tstate = running\n\tpid = %s\n}\n' "$(/bin/cat "$dir/pid")"; else printf 'job = {\n\tstate = not running\n}\n'; fi ;;
  print-disabled)
    printf 'disabled services = {\n\t"com.apple.other" => disabled\n'
    if [ -f "$dir/disabled" ]; then printf '\t"com.rokartur.agent.tailnet" => disabled\n'; else printf '\t"com.rokartur.agent.tailnet" => enabled\n'; fi
    printf '}\n' ;;
  bootstrap) : > "$dir/loaded"; echo 4242 > "$dir/pid" ;;
  bootout) /bin/rm -f "$dir/loaded" "$dir/pid" ;;
  kickstart) echo 4343 > "$dir/pid" ;;
esac
"#;

struct Scratch {
    root: PathBuf,
}

impl Scratch {
    fn new(name: &str) -> Scratch {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!("agent-service-cli-{name}-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("home")).unwrap();
        fs::create_dir_all(root.join("bin")).unwrap();
        // macOS hands tests /var/..., which is /private/var/...: the binary prints the path it was given.
        let root = root.canonicalize().unwrap();
        let scratch = Scratch { root };
        scratch.tool("launchctl", LAUNCHCTL);
        scratch
    }

    fn home(&self) -> PathBuf {
        self.root.join("home")
    }

    fn bin(&self) -> PathBuf {
        self.root.join("bin")
    }

    fn tool(&self, name: &str, script: &str) {
        let path = self.bin().join(name);
        fs::write(&path, script).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// The agent with nothing of this computer in its environment but the scratch home and the fake tools.
    fn agent(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_agent"));
        command.args(args).env_clear().env("HOME", self.home()).env("PATH", self.bin());
        command
    }

    fn run(&self, args: &[&str]) -> Output {
        self.agent(args).output().unwrap()
    }

    fn calls(&self) -> String {
        fs::read_to_string(self.bin().join("calls.log")).unwrap_or_default()
    }

    #[cfg(target_os = "macos")]
    fn plist(&self) -> PathBuf {
        self.home().join(format!("Library/LaunchAgents/{LABEL}.plist"))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn out(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn err(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// Every file under `dir` with its bytes and mode, so "nothing changed" is one comparison.
fn tree(dir: &Path) -> BTreeMap<PathBuf, (Vec<u8>, u32)> {
    let mut files = BTreeMap::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(next) = pending.pop() {
        for entry in fs::read_dir(&next).unwrap() {
            let path = entry.unwrap().path();
            let meta = fs::symlink_metadata(&path).unwrap();
            if meta.is_dir() {
                files.insert(path.strip_prefix(dir).unwrap().to_path_buf(), (Vec::new(), meta.permissions().mode()));
                pending.push(path);
            } else {
                files.insert(path.strip_prefix(dir).unwrap().to_path_buf(), (fs::read(&path).unwrap(), meta.permissions().mode()));
            }
        }
    }
    files
}

#[test]
fn a_fresh_home_reports_no_service_and_runs_no_tool() {
    let scratch = Scratch::new("fresh");
    let before = tree(&scratch.home());
    let status = scratch.run(&["service", "status"]);
    assert!(status.status.success(), "{}", err(&status));
    assert_eq!(out(&status), "Not installed. agent service install starts the listener at login.\n");
    assert_eq!(scratch.calls(), "", "status of a home without the service asks no tool");
    assert_eq!(tree(&scratch.home()), before, "status writes nothing");
}

#[test]
fn missing_environment_does_not_opt_in_to_a_listener() {
    let scratch = Scratch::new("missing-env");
    let before = tree(&scratch.home());
    let status = scratch.agent(&["service", "status"]).env_remove("HOME").output().unwrap();
    assert!(!status.status.success() && err(&status).contains("HOME is not set."), "{}", err(&status));
    let install = scratch.agent(&["service", "install"]).env_remove("PATH").output().unwrap();
    assert!(!install.status.success());
    if unsafe { libc::geteuid() } == 0 {
        assert!(err(&install).contains("root"));
    } else {
        assert!(err(&install).contains("PATH is not set."), "{}", err(&install));
    }
    assert_eq!(tree(&scratch.home()), before);
    assert_eq!(scratch.calls(), "");
}

#[test]
fn an_unknown_action_prints_the_usage_with_protect() {
    let scratch = Scratch::new("usage");
    for args in [&["service", "nope"][..], &["service", "protect", "--force"], &["service", "status", "--yes"], &["service"]] {
        let answer = scratch.run(args);
        assert_eq!(answer.status.code(), Some(1), "{args:?}");
        assert!(err(&answer).contains("Usage: agent service install [--on <host>]|status|restart|uninstall|protect [--undo] [--yes]."), "{args:?}: {}", err(&answer));
    }
    assert_eq!(scratch.calls(), "");
}

#[test]
fn the_listener_takes_service_env_only_when_the_service_started_it() {
    let scratch = Scratch::new("listener");
    let agents = scratch.home().join(".agents");
    fs::create_dir_all(&agents).unwrap();
    fs::write(agents.join("service.env"), "FOO=one\nPATH=/evil\nSECRET_TOKEN=\"sk-not-for-the-log\"\n").unwrap();
    let pending = agents.join("service-restart-pending");
    fs::write(&pending, "").unwrap();

    // From a terminal: the file is not read and the mark of a pending restart stays.
    let plain = scratch.run(&["serve", "--tailnet"]);
    assert_eq!(plain.status.code(), Some(1));
    assert!(err(&plain).contains("\"serve_tailnet\": true"), "{}", err(&plain));
    assert!(!err(&plain).contains("service.env"), "{}", err(&plain));
    assert!(pending.exists());

    // Started by launchd or systemd: the names go to the log, the values never, and the new release now runs.
    let served = scratch.agent(&["serve", "--tailnet"]).env("AGENT_SERVICE_UNIT", LABEL).output().unwrap();
    let said = err(&served);
    assert_eq!(served.status.code(), Some(1));
    assert!(said.contains("service.env sets 2 variables: FOO, SECRET_TOKEN."), "{said}");
    assert!(said.contains("line 2: PATH"), "{said}");
    assert!(!said.contains("sk-not-for-the-log") && !said.contains("/evil") && !said.contains("one\n"), "{said}");
    assert!(said.contains("\"serve_tailnet\": true"), "the listener goes on to its own checks: {said}");
    assert!(!pending.exists());
}

#[cfg(target_os = "linux")]
#[test]
fn systemd_lifecycle_uses_the_configured_user_directory_and_reports_health() {
    let scratch = Scratch::new("systemd");
    let config = scratch.home().join("custom config");
    let unit = config.join("systemd/user/agent-tailnet.service");
    let run = |action| scratch.agent(&["service", action]).env("XDG_CONFIG_HOME", &config).output().unwrap();
    let restart = run("restart");
    if unsafe { libc::geteuid() } == 0 {
        assert!(err(&run("install")).contains("root"));
        assert!(!unit.exists() && scratch.calls().is_empty());
        return;
    }
    assert!(err(&restart).contains("The service is not installed; run agent service install."));
    scratch.tool(
        "systemctl",
        r#"#!/bin/sh
dir=${0%/*}
echo "systemctl $*" >> "$dir/calls.log"
case "$2" in
  show) echo MainPID=4242 ;;
  show-environment) [ ! -f "$dir/offline" ] ;;
  is-enabled) echo enabled ;;
  is-active|enable|restart|disable|daemon-reload) exit 0 ;;
  *) exit 1 ;;
esac
"#,
    );
    scratch.tool(
        "loginctl",
        r#"#!/bin/sh
dir=${0%/*}
echo "loginctl $*" >> "$dir/calls.log"
case "$1" in
  enable-linger) [ ! -f "$dir/refuses" ] || { echo "Could not enable linger: Access denied" >&2; exit 1; }; echo yes > "$dir/linger" ;;
  show-user) /bin/cat "$dir/linger" ;;
  *) exit 1 ;;
esac
"#,
    );
    let install = run("install");
    assert!(install.status.success(), "{}", err(&install));
    let text = fs::read_to_string(&unit).unwrap();
    assert!(text.contains(" serve --tailnet\n") && text.contains("AGENT_SERVICE_UNIT=agent-tailnet.service") && text.contains("KillMode=process"));
    let settings: serde_json::Value = serde_json::from_slice(&fs::read(scratch.home().join(".agents/settings.json")).unwrap()).unwrap();
    assert_eq!(settings["serve_tailnet"], true);
    assert!(scratch.calls().contains("systemctl --user enable agent-tailnet.service\nsystemctl --user restart agent-tailnet.service\nloginctl show-user"));
    assert!(scratch.calls().ends_with("loginctl enable-linger\n"), "{}", scratch.calls());
    assert!(out(&run("status")).starts_with("Running, pid 4242."));
    let pending = scratch.home().join(".agents/service-restart-pending");
    fs::write(&pending, "").unwrap();
    fs::write(scratch.bin().join("linger"), "no").unwrap();
    let status = out(&run("status"));
    assert!(status.contains("[restart-pending]") && status.contains("[linger-disabled]"), "{status}");
    fs::remove_file(scratch.bin().join("linger")).unwrap();
    fs::write(scratch.bin().join("offline"), "").unwrap();
    let status = out(&run("status"));
    assert!(status.contains("[user-manager-unavailable]") && status.contains("[linger-unavailable]"), "{status}");
    fs::remove_file(scratch.bin().join("offline")).unwrap();
    // Where only root may turn lingering on, the listener still runs and the error says what is left to do.
    fs::write(scratch.bin().join("refuses"), "").unwrap();
    let refused = run("install");
    assert!(refused.status.code() == Some(1) && !pending.exists());
    assert!(
        err(&refused).contains("Could not enable linger: Access denied")
            && err(&refused).contains("The listener is installed and runs until your last logout")
            && err(&refused).contains("run `sudo loginctl enable-linger \"$(id -un)\"`"),
        "{}",
        err(&refused)
    );
    // Once root did what the error says, the same install ends well: logind would still refuse this user.
    fs::write(scratch.bin().join("linger"), "yes").unwrap();
    let again = run("install");
    assert!(again.status.success(), "{}", err(&again));
    fs::write(&pending, "").unwrap();
    assert!(run("restart").status.success() && !pending.exists());
    assert!(run("uninstall").status.success() && !unit.exists());
    assert!(scratch.calls().contains("systemctl --user disable --now agent-tailnet.service\nsystemctl --user daemon-reload"));
}

#[test]
#[cfg(target_os = "macos")]
fn the_service_installs_reports_restarts_and_uninstalls_through_launchctl_alone() {
    let scratch = Scratch::new("launchd");
    let (plist, log) = (scratch.plist(), scratch.home().join(".agents/tailnet.log"));
    let target = format!("gui/{}/{LABEL}", unsafe { libc_getuid() });

    let installed = scratch.run(&["service", "install"]);
    assert!(installed.status.success(), "{}", err(&installed));
    assert!(out(&installed).contains(&format!("Installed {}. The listener runs now and after every login; its log: {}.", plist.display(), log.display())), "{}", out(&installed));
    let text = fs::read_to_string(&plist).unwrap();
    assert!(text.contains("<string>serve</string><string>--tailnet</string></array>"), "{text}");
    assert!(text.contains(&format!("<key>AGENT_SERVICE_UNIT</key><string>{LABEL}</string>")), "{text}");
    assert!(text.contains(&format!("<key>PATH</key><string>{}</string>", scratch.bin().display())), "{text}");
    assert!(fs::read_to_string(scratch.home().join(".agents/settings.json")).unwrap().contains("\"serve_tailnet\": true"));
    assert!(scratch.calls().contains(&format!("launchctl bootstrap gui/{} {}\n", unsafe { libc_getuid() }, plist.display())), "{}", scratch.calls());

    // A healthy service reads as it always did: two lines and no problem.
    let before = tree(&scratch.home());
    let healthy = scratch.run(&["service", "status"]);
    assert_eq!(out(&healthy), format!("Running, pid 4242.\nLog: {}\n", log.display()));
    assert_eq!(tree(&scratch.home()), before, "status writes nothing");

    fs::write(scratch.bin().join("disabled"), "").unwrap();
    fs::write(scratch.home().join(".agents/service-restart-pending"), "").unwrap();
    let troubled = out(&scratch.run(&["service", "status"]));
    assert!(troubled.starts_with("Running, pid 4242.\n"), "{troubled}");
    assert!(troubled.contains("\n[service-disabled] ") && troubled.contains("\n[restart-pending] "), "{troubled}");
    assert!(troubled.contains("agent service restart"), "each problem says how to go on: {troubled}");

    let restarted = scratch.run(&["service", "restart"]);
    assert_eq!(out(&restarted), "Restarted the listener.\n", "{}", err(&restarted));
    assert!(scratch.calls().contains(&format!("launchctl kickstart -k {target}\n")));
    assert!(!scratch.home().join(".agents/service-restart-pending").exists());
    fs::remove_file(scratch.bin().join("disabled")).unwrap();
    assert_eq!(out(&scratch.run(&["service", "status"])), format!("Running, pid 4343.\nLog: {}\n", log.display()));

    let removed = scratch.run(&["service", "uninstall"]);
    assert_eq!(out(&removed), "Uninstalled. The listener stopped and no longer starts at login; running sessions keep running.\n", "{}", err(&removed));
    assert!(!plist.exists());
    assert!(scratch.calls().contains(&format!("launchctl bootout {target}\n")));
    assert_eq!(out(&scratch.run(&["service", "status"])), "Not installed. agent service install starts the listener at login.\n");
    let calls = scratch.calls();
    assert!(calls.lines().all(|line| line.starts_with("launchctl ")), "no other tool runs: {calls}");
}

#[test]
#[cfg(target_os = "macos")]
fn status_names_the_variables_of_service_env_and_never_their_values() {
    let scratch = Scratch::new("env");
    assert!(scratch.run(&["service", "install"]).status.success());
    let file = scratch.home().join(".agents/service.env");
    fs::write(&file, "# keys for the sessions\nAPI_KEY=\"sk-secret-value\"\nexport FOO=bar # note\nPATH=/evil/bin\nnot a line\nAGENT_TEST_TAILNET_ARGS=peer\n").unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
    let status = out(&scratch.run(&["service", "status"]));
    assert!(status.contains(&format!("Environment: {} sets 2 variables: API_KEY, FOO.\n", file.display())), "{status}");
    for line in ["[service-env] line 4: PATH ", "[service-env] line 5: ", "[service-env] line 6: AGENT_TEST_TAILNET_ARGS "] {
        assert!(status.contains(line), "{line} in {status}");
    }
    for value in ["sk-secret-value", "bar", "/evil/bin", "not a line", "peer", "note"] {
        assert!(!status.contains(value), "{value} leaked into {status}");
    }
    assert!(status.contains("[service-env] ") && status.contains("chmod 600"), "a file others can read is named: {status}");
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
    assert!(!out(&scratch.run(&["service", "status"])).contains("chmod 600"));
}

#[test]
#[cfg(target_os = "macos")]
fn protect_is_refused_off_linux_and_changes_nothing() {
    let scratch = Scratch::new("protect");
    assert!(scratch.run(&["service", "install"]).status.success());
    let (before, calls) = (tree(&scratch.home()), scratch.calls());
    for args in [&["service", "protect"][..], &["service", "protect", "--yes"], &["service", "protect", "--undo", "--yes"], &["service", "protect", "--yes", "--undo"]] {
        let answer = scratch.run(args);
        assert_eq!(answer.status.code(), Some(1), "{args:?}");
        assert!(err(&answer).contains("needs Linux with systemd") && err(&answer).contains("Nothing was changed"), "{args:?}: {}", err(&answer));
    }
    assert_eq!(tree(&scratch.home()), before);
    assert_eq!(scratch.calls(), calls, "no tool ran, sudo least of all");
}

/// The service under the computer's own launchd or systemd. It stays off computers that people use: cli.yml runs it on
/// its throwaway runners, and a disposable systemd container will do.
#[test]
#[ignore = "installs a real user service; set AGENT_TEST_REAL_SERVICE=1 on a throwaway computer"]
fn the_real_service_manager_keeps_the_listener_running() {
    use std::io::Read;
    use std::time::{Duration, Instant};
    assert_eq!(std::env::var("AGENT_TEST_REAL_SERVICE").as_deref(), Ok("1"), "this installs a real service");

    /// Uninstalls when an assertion fails halfway too.
    struct Service<'a>(&'a dyn Fn(&str) -> Output);
    impl Drop for Service<'_> {
        fn drop(&mut self) {
            (self.0)("uninstall");
        }
    }

    let scratch = Scratch::new("real");
    fs::remove_file(scratch.bin().join("launchctl")).unwrap();
    // Both managers start the listener with the account's own home.
    let home = PathBuf::from(std::env::var_os("HOME").unwrap());
    let agents = home.join(".agents");
    assert!(!agents.join("service.env").exists() && !agents.join("settings.json").exists(), "{} is in use", agents.display());
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    fs::create_dir_all(&agents).unwrap();
    fs::write(agents.join("settings.json"), format!("{{\"tailnet_port\": {port}}}")).unwrap();
    fs::write(agents.join("service.env"), "SERVICE_VALUE=\"two words $HOME\"\nPATH=/evil\nHOME=/evil\nAGENT_SERVICE_UNIT=evil\n").unwrap();
    fs::set_permissions(agents.join("service.env"), fs::Permissions::from_mode(0o600)).unwrap();
    // Stands in for a tailnet, and keeps the environment the listener runs it with.
    scratch.tool(
        "tailscale",
        r#"#!/bin/sh
/usr/bin/env > "${0%/*}/listener.env"
echo '{"BackendState":"Running","Self":{"UserID":7,"TailscaleIPs":["127.0.0.1"]},"User":{"7":{"LoginName":"someone@example.com"}}}'
"#,
    );
    let path = std::env::join_paths([scratch.bin()].into_iter().chain(std::env::split_paths(&std::env::var_os("PATH").unwrap()))).unwrap();
    let run = |action: &str| Command::new(env!("CARGO_BIN_EXE_agent")).args(["service", action]).env("HOME", &home).env("PATH", &path).output().unwrap();
    // The answer the listener gives this computer itself.
    let answers = || {
        let mut text = String::new();
        std::net::TcpStream::connect(("127.0.0.1", port)).is_ok_and(|mut stream| stream.read_to_string(&mut text).is_ok()) && text.contains("takes its own sessions over local sockets")
    };
    let until = |what: &str, done: &dyn Fn() -> bool| {
        let started = Instant::now();
        while !done() {
            assert!(started.elapsed() < Duration::from_secs(40), "no {what}: {}", out(&run("status")));
            std::thread::sleep(Duration::from_millis(200));
        }
    };
    let pid = || out(&run("status")).strip_prefix("Running, pid ").and_then(|rest| rest.split('.').next()?.parse::<u32>().ok());
    // Each problem `status` names, in its order.
    let problems = || out(&run("status")).lines().filter_map(|line| line.strip_prefix('[')?.split_once(']').map(|(name, _)| name.to_string())).filter(|name| name != "service-env").collect::<Vec<_>>();
    let not_installed = "The service is not installed; run agent service install.";
    assert!(err(&run("restart")).contains(not_installed));
    // Where sudo asks nothing, as on the runners, root itself is refused, with this user's home and before any change.
    if Command::new("sudo").args(["-n", "true"]).output().is_ok_and(|asked| asked.status.success()) {
        for action in ["install", "restart", "uninstall"] {
            let refused = Command::new("sudo")
                .args(["-n", "env", &format!("HOME={}", home.display()), &format!("PATH={}", path.to_str().unwrap()), env!("CARGO_BIN_EXE_agent"), "service", action])
                .output()
                .unwrap();
            assert!(!refused.status.success() && err(&refused).contains("runs as your own user, never as root"), "{action}: {}{}", out(&refused), err(&refused));
        }
        assert_eq!(out(&run("status")), "Not installed. agent service install starts the listener at login.\n");
        assert!(!fs::read_to_string(agents.join("settings.json")).unwrap().contains("serve_tailnet"));
    }

    let installed = run("install");
    let service = Service(&run);
    assert!(installed.status.success(), "{}{}", out(&installed), err(&installed));
    until("answer after the install", &answers);
    let first = pid().expect("a running listener");
    let settings = fs::read_to_string(agents.join("settings.json")).unwrap();
    assert!(settings.contains("\"serve_tailnet\": true") && settings.contains(&port.to_string()), "{settings}");
    let environment = fs::read_to_string(scratch.bin().join("listener.env")).unwrap();
    let unit = if cfg!(target_os = "macos") { LABEL } else { "agent-tailnet.service" };
    for line in ["SERVICE_VALUE=two words $HOME", &format!("PATH={}", path.to_str().unwrap()), &format!("HOME={}", home.display()), &format!("AGENT_SERVICE_UNIT={unit}")] {
        assert!(environment.lines().any(|set| set == line), "{line}: {environment}");
    }

    assert!(Command::new("kill").args(["-9", &first.to_string()]).status().unwrap().success());
    until("listener after a kill", &|| pid().is_some_and(|pid| pid != first) && answers());
    let second = pid().unwrap();
    let restarted = run("restart");
    assert_eq!(out(&restarted), "Restarted the listener.\n", "{}", err(&restarted));
    until("listener after a restart", &|| pid().is_some_and(|pid| pid != second) && answers());

    assert_eq!(problems(), Vec::<String>::new(), "{}", out(&run("status")));

    // What an update whose restart failed leaves behind; the restart that works takes it away.
    let pending = agents.join("service-restart-pending");
    fs::write(&pending, "").unwrap();
    assert_eq!(problems(), ["restart-pending"]);
    assert!(run("restart").status.success());
    assert!(!pending.exists());
    until("healthy listener", &|| answers() && problems().is_empty());

    drop(service);
    until("end of the listener", &|| !answers());
    assert_eq!(out(&run("status")), "Not installed. agent service install starts the listener at login.\n");
    assert!(err(&run("restart")).contains(not_installed));
    for file in ["settings.json", "service.env"] {
        fs::remove_file(agents.join(file)).unwrap();
    }
}

/// The test binary links no libc crate of its own; the id comes from the system's C library.
#[cfg(target_os = "macos")]
unsafe fn libc_getuid() -> u32 {
    unsafe extern "C" {
        fn getuid() -> u32;
    }
    // SAFETY: getuid takes no arguments and cannot fail.
    unsafe { getuid() }
}
