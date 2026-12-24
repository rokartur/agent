//! Where a host's device commands run, and how: programs found on this computer's PATH and Android SDK, or the same
//! programs on another machine through `ssh`. Every command is a program and its arguments, never a line of the
//! page's text; arguments reach a remote shell quoted, through `sh -s` on its stdin, so the remote login shell (bash,
//! zsh or fish) parses nothing but `sh -s`.

use std::ffi::OsString;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// Output past this is cut: a screenshot is a few megabytes.
const MAX_STDOUT: usize = 64 << 20;
const MAX_STDERR: usize = 16 << 10;

/// Where the Android SDK is and what it has.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sdk {
    pub root: Option<PathBuf>,
    pub adb: bool,
    pub emulator: bool,
}

/// This computer's programs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Local {
    /// The directories programs are looked up in, in order; children get them as their PATH.
    pub path: Vec<PathBuf>,
    pub sdk: Sdk,
}

/// Another machine's programs, reached with this computer's `ssh` and keys, never with a password prompt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Remote {
    pub target: String,
    pub port: Option<u16>,
    pub identity: Option<String>,
    /// Where `ssh` itself is found.
    pub local: Local,
    /// A private directory for the connection `ssh` keeps open between commands, so a stream's frames do not each
    /// log in again.
    pub control: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Exec {
    Local(Local),
    Ssh(Remote),
}

#[derive(Debug)]
pub struct Output {
    /// None when it was killed: a timeout or a signal.
    pub code: Option<i32>,
    pub stdout: Vec<u8>,
    pub stderr: String,
    pub timed_out: bool,
}

impl Output {
    pub fn ok(&self) -> bool {
        self.code == Some(0)
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }

    /// The last line of stderr worth showing, for a message.
    pub fn reason(&self) -> String {
        if self.timed_out {
            return "it did not answer in time".into();
        }
        let line = self.stderr.lines().map(str::trim).rfind(|line| !line.is_empty()).unwrap_or("");
        match (line.is_empty(), self.code) {
            (false, _) => line.chars().take(300).collect(),
            (true, Some(code)) => format!("exit code {code}"),
            (true, None) => "it was stopped".into(),
        }
    }
}

const EXE: &str = if cfg!(windows) { ".exe" } else { "" };

impl Local {
    /// This app's PATH and the Android SDK it finds, as T3 Code looks for one.
    pub fn current() -> Local {
        let path: Vec<PathBuf> = std::env::var_os("PATH").map(|path| std::env::split_paths(&path).collect()).unwrap_or_default();
        let home = std::env::home_dir().unwrap_or_default();
        let explicit: Vec<PathBuf> = ["ANDROID_HOME", "ANDROID_SDK_ROOT"].iter().filter_map(std::env::var_os).filter(|value| !value.is_empty()).map(PathBuf::from).collect();
        let local_app_data = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| home.join("AppData").join("Local"));
        let sdk = find_sdk(&explicit, &[home.join("Library/Android/sdk"), home.join("Android/Sdk"), local_app_data.join("Android/Sdk")], &path);
        Local { path, sdk }
    }

    /// `program`'s file: the SDK's adb and emulator first, then PATH.
    pub fn which(&self, program: &str) -> Option<PathBuf> {
        if let Some(root) = &self.sdk.root {
            let own = match program {
                "adb" if self.sdk.adb => Some(root.join("platform-tools").join(format!("adb{EXE}"))),
                "emulator" if self.sdk.emulator => Some(root.join("emulator").join(format!("emulator{EXE}"))),
                _ => None,
            };
            if let Some(own) = own {
                return Some(own);
            }
        }
        // npm installs a batch file on Windows.
        let endings: &[&str] = if cfg!(windows) { &[EXE, ".cmd"] } else { &[EXE] };
        endings.iter().find_map(|ending| self.path.iter().map(|dir| dir.join(format!("{program}{ending}"))).find(|file| file.is_file()))
    }

    fn child_path(&self) -> OsString {
        let mut dirs = self.path.clone();
        if let Some(root) = &self.sdk.root {
            dirs.insert(0, root.join("emulator"));
            dirs.insert(0, root.join("platform-tools"));
        }
        std::env::join_paths(dirs).unwrap_or_default()
    }

    fn command(&self, program: &str, args: &[String]) -> Result<Command, String> {
        let file = self.which(program).ok_or_else(|| format!("{program} was not found on this computer"))?;
        // npm's batch file runs a bare `node`, which cmd.exe looks for in the current folder first.
        let mut command = ade_core::agents::command(&file.to_string_lossy());
        command.args(args).env("PATH", self.child_path());
        Ok(command)
    }
}

/// T3 Code's order: ANDROID_HOME and ANDROID_SDK_ROOT, the usual install places, then an `adb` on PATH. A complete
/// SDK wins over one with only adb (enough for phones), which wins over one with only the emulator.
pub fn find_sdk(explicit: &[PathBuf], usual: &[PathBuf], path: &[PathBuf]) -> Sdk {
    let inspect = |root: &Path| Sdk {
        root: Some(root.to_path_buf()),
        adb: root.join("platform-tools").join(format!("adb{EXE}")).is_file(),
        emulator: root.join("emulator").join(format!("emulator{EXE}")).is_file(),
    };
    let (mut adb_only, mut emulator_only) = (None, None);
    for root in explicit.iter().chain(usual) {
        let sdk = inspect(root);
        if sdk.adb && sdk.emulator {
            return sdk;
        }
        if sdk.adb {
            adb_only.get_or_insert(sdk);
        } else if sdk.emulator {
            emulator_only.get_or_insert(sdk);
        }
    }
    if let Some(sdk) = adb_only {
        return sdk;
    }
    for dir in path {
        let adb = dir.join(format!("adb{EXE}"));
        if !adb.is_file() {
            continue;
        }
        let resolved = ade_core::workspace::canonicalize(&adb).unwrap_or(adb);
        if let Some(root) = resolved.parent().and_then(Path::parent) {
            let sdk = inspect(root);
            if sdk.adb || sdk.emulator {
                return sdk;
            }
        }
    }
    if let Some(sdk) = emulator_only {
        return sdk;
    }
    match explicit.first() {
        Some(root) => inspect(root),
        None => Sdk::default(),
    }
}

/// A word for a POSIX shell: as it is when it is plainly safe, else in single quotes.
pub fn sh_quote(word: &str) -> String {
    if !word.is_empty() && word.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"@%+=:,./_-".contains(&byte)) { word.to_string() } else { format!("'{}'", word.replace('\'', "'\\''")) }
}

/// Where a remote non-interactive shell finds Homebrew's tools and the Android SDK.
const REMOTE_PATH: &str = r#"PATH="$PATH:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin"
for sdk in "${ANDROID_HOME:-}" "${ANDROID_SDK_ROOT:-}" "$HOME/Library/Android/sdk" "$HOME/Android/Sdk"; do
  [ -n "$sdk" ] && [ -d "$sdk/platform-tools" ] && PATH="$sdk/platform-tools:$sdk/emulator:$PATH" && break
done
export PATH
"#;

impl Remote {
    /// `ssh`'s own arguments: no prompt, a bounded connect, and none of the alias's own remote command or TTY.
    pub fn ssh_args(&self) -> Vec<String> {
        let mut args: Vec<String> =
            ["-o", "BatchMode=yes", "-o", "ConnectTimeout=10", "-o", "RemoteCommand=none", "-o", "RequestTTY=no", "-o", "ServerAliveInterval=15", "-o", "ServerAliveCountMax=3"]
                .iter()
                .map(|arg| arg.to_string())
                .collect();
        // A forward from the user's config would hold its port, on a kept connection for as long as that stays open.
        args.extend(["-o".into(), "ClearAllForwardings=yes".into()]);
        if let Some(dir) = &self.control {
            for option in ["ControlMaster=auto".to_string(), "ControlPersist=120".into(), format!("ControlPath={}", dir.join("%C").display())] {
                args.extend(["-o".into(), option]);
            }
        }
        if let Some(port) = self.port {
            args.extend(["-p".into(), port.to_string()]);
        }
        if let Some(identity) = &self.identity {
            let expanded = match identity.strip_prefix("~/") {
                Some(rest) => std::env::home_dir().unwrap_or_default().join(rest).to_string_lossy().into_owned(),
                None => identity.clone(),
            };
            args.extend(["-i".into(), expanded]);
        }
        args.extend(["--".into(), self.target.clone(), "sh".into(), "-s".into()]);
        args
    }

    /// The script `sh -s` reads: the PATH, then the program. `data` reaches the program's stdin base64 encoded
    /// inside the script, since the script itself is ssh's stdin.
    pub fn script(program: &str, args: &[String], data: Option<&[u8]>) -> String {
        use base64::Engine as _;
        let line = std::iter::once(program.to_string()).chain(args.iter().cloned()).map(|word| sh_quote(&word)).collect::<Vec<_>>().join(" ");
        match data {
            Some(data) => format!("{REMOTE_PATH}printf %s {} | base64 -d | {line}\n", sh_quote(&base64::engine::general_purpose::STANDARD.encode(data))),
            None => format!("{REMOTE_PATH}exec {line}\n"),
        }
    }

    /// A script of the caller's own, with the remote PATH set first.
    pub fn raw_script(body: &str) -> String {
        format!("{REMOTE_PATH}{body}")
    }
}

impl Exec {
    /// Runs `program` with `args`, `input` on its stdin, for at most `limit`.
    pub fn run(&self, program: &str, args: &[String], input: Option<&[u8]>, limit: Duration) -> Result<Output, String> {
        match self {
            Exec::Local(local) => {
                let command = local.command(program, args)?;
                run_command(command, input, limit)
            }
            Exec::Ssh(remote) => {
                let mut command = remote.local.command("ssh", &remote.ssh_args())?;
                command.env_remove("SSH_ASKPASS");
                let script = Remote::script(program, args, input);
                run_command(command, Some(script.as_bytes()), limit)
            }
        }
    }

    /// Runs a script of `sh` on the host: on this computer through `sh -c` (unix only), elsewhere through ssh.
    pub fn run_script(&self, body: &str, limit: Duration) -> Result<Output, String> {
        match self {
            Exec::Local(local) => {
                let mut command = Command::new("/bin/sh");
                command.arg("-s").env("PATH", local.child_path());
                run_command(command, Some(body.as_bytes()), limit)
            }
            Exec::Ssh(remote) => {
                let mut command = remote.local.command("ssh", &remote.ssh_args())?;
                command.env_remove("SSH_ASKPASS");
                run_command(command, Some(Remote::raw_script(body).as_bytes()), limit)
            }
        }
    }

    /// Starts `program` and leaves it running on its own, its output in `log` (local) or discarded (remote): an
    /// emulator that keeps running after the app quits, as it would from Android Studio.
    pub fn spawn_detached(&self, program: &str, args: &[String], log: &Path) -> Result<(), String> {
        match self {
            Exec::Local(local) => {
                let mut command = local.command(program, args)?;
                if let Some(dir) = log.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                let out = std::fs::File::create(log).map_err(|error| format!("Cannot write {}: {error}", log.display()))?;
                let err = out.try_clone().map_err(|error| error.to_string())?;
                command.stdin(Stdio::null()).stdout(out).stderr(err);
                #[cfg(unix)]
                {
                    std::os::unix::process::CommandExt::process_group(&mut command, 0);
                    ade_core::prepare_spawn();
                }
                let child = command.spawn().map_err(|error| format!("Cannot start {program}: {error}"))?;
                // Reaped by a thread of its own, so it never lingers as a zombie of the app.
                std::thread::spawn(move || {
                    let mut child = child;
                    let _ = child.wait();
                });
                Ok(())
            }
            Exec::Ssh(_) => {
                let line = std::iter::once(program.to_string()).chain(args.iter().cloned()).map(|word| sh_quote(&word)).collect::<Vec<_>>().join(" ");
                let output = self.run_script(&format!("nohup {line} >/dev/null 2>&1 </dev/null &\n"), Duration::from_secs(30))?;
                if output.ok() { Ok(()) } else { Err(format!("Cannot start {program} there: {}", output.reason())) }
            }
        }
    }
}

fn run_command(mut command: Command, input: Option<&[u8]>, limit: Duration) -> Result<Output, String> {
    command.stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::piped());
    let program = command.get_program().to_string_lossy().into_owned();
    let mut child = command.spawn().map_err(|error| format!("Cannot run {program}: {error}"))?;
    let stdin = child.stdin.take();
    let data = input.map(<[u8]>::to_vec);
    let writer = std::thread::spawn(move || {
        if let (Some(mut stdin), Some(data)) = (stdin, data) {
            let _ = stdin.write_all(&data);
        }
    });
    let stdout = read_capped(child.stdout.take(), MAX_STDOUT);
    let stderr = read_capped(child.stderr.take(), MAX_STDERR);
    let (code, timed_out) = wait(&mut child, limit);
    let _ = writer.join();
    let stdout = stdout.join().unwrap_or_default();
    let stderr = String::from_utf8_lossy(&stderr.join().unwrap_or_default()).into_owned();
    Ok(Output { code, stdout, stderr, timed_out })
}

fn read_capped(pipe: Option<impl std::io::Read + Send + 'static>, cap: usize) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut out = Vec::new();
        if let Some(pipe) = pipe {
            let mut limited = pipe.take(cap as u64);
            let _ = limited.read_to_end(&mut out);
            // Drain the rest, so the program never blocks on a full pipe.
            let mut pipe = limited.into_inner();
            let _ = std::io::copy(&mut pipe, &mut std::io::sink());
        }
        out
    })
}

fn wait(child: &mut Child, limit: Duration) -> (Option<i32>, bool) {
    let deadline = Instant::now() + limit;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return (status.code(), false),
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return (None, true);
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(10)),
            Err(_) => return (None, false),
        }
    }
}

#[cfg(all(test, windows))]
mod windows_tests {
    use super::*;

    #[test]
    fn a_folders_own_node_never_runs_for_a_device_tool() {
        const PATH: &str = "ADE_TEST_DEVICE_PATH";
        if let Some(path) = std::env::var_os(PATH) {
            let local = Local { path: std::env::split_paths(&path).collect(), sdk: Sdk::default() };
            for program in ade_core::agents::Hostile::PROGRAMS {
                Exec::Local(local.clone()).run(program, &[], None, Duration::from_secs(20)).unwrap();
            }
            return;
        }
        // A tool runs in the app's own folder, so this test runs itself again in another.
        let hostile = ade_core::agents::Hostile::new();
        let test = "devices::exec::windows_tests::a_folders_own_node_never_runs_for_a_device_tool";
        let output = Command::new(std::env::current_exe().unwrap()).args(["--exact", test]).current_dir(&hostile.folder).env(PATH, &hostile.path).env("PATH", &hostile.path).output().unwrap();
        let said = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success() && said.contains("1 passed"), "{said}");
        assert!(!hostile.ran());
    }
}

#[cfg(all(test, unix))]
pub mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt as _;

    /// A directory of fake tools: each a `/bin/sh` script, so no real device tool is ever found.
    pub fn fake_tools(scripts: &[(&str, &str)]) -> (tempfile::TempDir, Local) {
        let dir = tempfile::tempdir().unwrap();
        for (name, body) in scripts {
            let file = dir.path().join(name);
            std::fs::write(&file, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let local = Local { path: vec![dir.path().to_path_buf()], sdk: Sdk::default() };
        (dir, local)
    }

    #[test]
    fn programs_are_found_only_where_the_host_says() {
        let (_dir, local) = fake_tools(&[("adb", "echo fake-adb \"$@\"")]);
        let exec = Exec::Local(local.clone());
        let out = exec.run("adb", &["devices".into(), "-l".into()], None, Duration::from_secs(5)).unwrap();
        assert!(out.ok() && out.text().trim() == "fake-adb devices -l");
        assert!(exec.run("xcrun", &[], None, Duration::from_secs(5)).unwrap_err().contains("not found"), "no fake xcrun, and the real one is not on this PATH");
    }

    #[test]
    fn a_program_past_its_limit_is_killed() {
        let (_dir, local) = fake_tools(&[("slow", "exec /bin/sleep 5")]);
        let started = Instant::now();
        let out = Exec::Local(local).run("slow", &[], None, Duration::from_millis(200)).unwrap();
        assert!(out.timed_out && out.code.is_none() && started.elapsed() < Duration::from_secs(3));
        assert_eq!(out.reason(), "it did not answer in time");
    }

    #[test]
    fn stdin_reaches_the_program_and_stderr_names_the_failure() {
        let (_dir, local) = fake_tools(&[("cat2", "/bin/cat; echo 'boom: no device' >&2; exit 3")]);
        let out = Exec::Local(local).run("cat2", &[], Some(b"payload"), Duration::from_secs(5)).unwrap();
        assert_eq!(out.stdout, b"payload");
        assert_eq!((out.code, out.reason()), (Some(3), "boom: no device".to_string()));
    }

    #[test]
    fn remote_words_are_quoted_once_for_sh_and_data_travels_inside_the_script() {
        assert_eq!(sh_quote("emulator-5554"), "emulator-5554");
        assert_eq!(sh_quote("it's a b"), "'it'\\''s a b'");
        assert_eq!(sh_quote(""), "''");
        let script = Remote::script("xcrun", &["simctl".into(), "push".into(), "A-B".into(), "com.x".into(), "-".into()], Some(b"{\"aps\":{}}"));
        assert!(script.ends_with("printf %s eyJhcHMiOnt9fQ== | base64 -d | xcrun simctl push A-B com.x -\n"), "{script}");
        let remote = Remote { target: "me@mini".into(), port: Some(2222), identity: None, local: Local::default(), control: Some(PathBuf::from("/tmp/c")) };
        let args = remote.ssh_args();
        assert!(args.windows(2).any(|pair| pair == ["-o", "BatchMode=yes"]) && args.windows(2).any(|pair| pair == ["-p", "2222"]));
        assert!(args.windows(2).any(|pair| pair == ["-o", "ControlPath=/tmp/c/%C"]) && args.windows(2).any(|pair| pair == ["-o", "ClearAllForwardings=yes"]));
        assert_eq!(&args[args.len() - 4..], ["--", "me@mini", "sh", "-s"], "the destination follows --, so it is never an option");
    }

    #[test]
    fn a_script_runs_through_sh_with_the_hosts_path() {
        let (dir, local) = fake_tools(&[("hello", "echo hi from \"$0\"")]);
        let out = Exec::Local(local).run_script("hello\n", Duration::from_secs(5)).unwrap();
        assert_eq!(out.text().trim(), format!("hi from {}", dir.path().join("hello").display()));
    }

    #[test]
    fn the_sdk_with_both_tools_wins_over_a_stale_android_home() {
        let (stale, _) = fake_tools(&[]);
        let full = tempfile::tempdir().unwrap();
        for (dir, name) in [("platform-tools", "adb"), ("emulator", "emulator")] {
            std::fs::create_dir_all(full.path().join(dir)).unwrap();
            std::fs::write(full.path().join(dir).join(name), "").unwrap();
        }
        let sdk = find_sdk(&[stale.path().to_path_buf()], &[full.path().to_path_buf()], &[]);
        assert_eq!(sdk, Sdk { root: Some(full.path().to_path_buf()), adb: true, emulator: true });
        assert_eq!(find_sdk(&[], &[stale.path().to_path_buf()], &[]), Sdk::default());
    }
}
