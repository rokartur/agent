//! `Agent doctor [--dry-run] [--fix]`: the check and the repairs from a terminal, before the app opens its store,
//! captures its log or starts a window. T3 Code's `t3 doctor` is the model: the same flags, order and words where the
//! store allows.

use std::io::{BufRead, IsTerminal as _, Write};
use std::path::Path;
use std::time::{Duration, Instant};

use super::inspect::{Paths, inspect};
use super::model::{Repair, RepairId};
use super::repair::{self, Said, Writer};
use super::report;

/// The word after the program that selects this command; diagnostics skips processes started with it.
pub const WORD: &str = "doctor";
const OK: i32 = 0;
const FAILED: i32 = 1;
const BAD_USAGE: i32 = 2;
pub const USAGE: &str = "Usage: Agent doctor [--dry-run] [--fix]";
const HELP: &str = "Usage: Agent doctor [--dry-run] [--fix]

Checks Agent's store in ~/.agents/app and repairs it. Repairs run only while Agent is closed.

Options:
  --fix       Apply the recommended repairs without prompting.
  --dry-run   Show the repairs without changing anything, even with --fix.
  -h, --help  Show this help.
";

/// The app running on the store: it listens on `instance.sock`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Running {
    pub pid: Option<u32>,
}

pub struct Host<'a> {
    pub interactive: bool,
    /// How to run this command again, for the window's report.
    pub command: String,
    pub running: &'a dyn Fn(&Path) -> Option<Running>,
    pub free_space: &'a dyn Fn(&Path) -> Option<u64>,
}

/// `Some(exit code)` when `args[1]` is exactly `doctor`; `None` leaves the arguments to the app.
pub fn run(args: &[String]) -> Option<i32> {
    if args.get(1).map(String::as_str) != Some(WORD) {
        return None;
    }
    let (stdin, mut stdout, mut stderr) = (std::io::stdin(), std::io::stdout(), std::io::stderr());
    let Some(home) = std::env::home_dir() else {
        let _ = writeln!(stderr, "Agent cannot find your home directory, so it cannot find its store. Nothing was read or written.");
        return Some(FAILED);
    };
    let host = Host { interactive: stdin.is_terminal() && stdout.is_terminal(), command: command(), running: &running, free_space: &repair::free_space };
    let mut input = stdin.lock();
    Some(execute(&args[2..], &Paths::of_home(&home), &host, &mut input, &mut stdout, &mut stderr))
}

/// This program's `doctor` command, quoted for a terminal.
pub fn command() -> String {
    let exe = std::env::current_exe().map(|exe| exe.display().to_string()).unwrap_or_else(|_| "Agent".into());
    if cfg!(windows) { format!("& \"{exe}\" doctor") } else { format!("'{}' doctor", exe.replace('\'', "'\\''")) }
}

/// Whether an Agent window listens on the store's `instance.sock`, and its process when the process list shows it.
pub fn running(root: &Path) -> Option<Running> {
    let socket = root.join("instance.sock");
    std::fs::symlink_metadata(&socket).ok()?;
    ade_core::local_socket::connect(&socket).ok()?;
    Some(Running { pid: app_pid() })
}

/// Another process of this program that is not a helper or a command answered in a terminal.
#[cfg(unix)]
fn app_pid() -> Option<u32> {
    let exe = std::env::current_exe().ok()?;
    let (whole, name) = (exe.to_str()?.to_owned(), exe.file_name()?.to_str()?.to_owned());
    let output = ade_core::agents::attach::isolated("ps").args(["-A", "-ww", "-o", "pid=,args="]).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output().ok()?;
    let own = std::process::id();
    String::from_utf8_lossy(&output.stdout).lines().find_map(|line| {
        let (pid, args) = line.trim_start().split_once(' ')?;
        let pid: u32 = pid.parse().ok()?;
        let args = args.trim_start();
        let rest = args.strip_prefix(whole.as_str()).filter(|rest| rest.is_empty() || rest.starts_with(' ')).or_else(|| {
            let (program, rest) = args.split_at(args.find(' ').unwrap_or(args.len()));
            (Path::new(program).file_name()?.to_str()? == name).then_some(rest)
        })?;
        let command = rest.split_whitespace().next().is_some_and(|first| matches!(first, WORD | "triage" | "trace" | "feedback" | "--fake-agent" | "--device-mcp"));
        (pid != own && !command && !rest.split_whitespace().any(|word| word.starts_with("--type="))).then_some(pid)
    })
}

#[cfg(not(unix))]
fn app_pid() -> Option<u32> {
    None
}

fn process(running: &Running) -> String {
    running.pid.map(|pid| format!(" (process {pid})")).unwrap_or_default()
}

fn elapsed(time: Duration) -> String {
    let seconds = time.as_secs();
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// The numbered choice T3 Code makes with a multi-select: Enter takes the recommended ones, numbers choose, `n` or the
/// end of input chooses none.
fn choose(repairs: &[Repair], input: &mut dyn BufRead, out: &mut dyn Write) -> Vec<RepairId> {
    let recommended: Vec<RepairId> = repairs.iter().filter(|repair| repair.recommended).map(|repair| repair.id).collect();
    let _ = writeln!(out, "\nChoose repairs to run");
    for (at, repair) in repairs.iter().enumerate() {
        let _ = writeln!(out, "  {}. [{}] {}{}", at + 1, if repair.recommended { "x" } else { " " }, repair.title, if repair.recommended { " (recommended)" } else { "" });
    }
    for _ in 0..3 {
        let _ = write!(out, "Enter runs the checked ones; type their numbers to choose others, or n for none: ");
        let _ = out.flush();
        let mut line = String::new();
        if input.read_line(&mut line).unwrap_or(0) == 0 {
            let _ = writeln!(out);
            return Vec::new();
        }
        let answer = line.trim();
        if answer.is_empty() {
            return recommended;
        }
        if matches!(answer.to_lowercase().as_str(), "n" | "no" | "none") {
            return Vec::new();
        }
        let picked: Option<Vec<RepairId>> = answer
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter(|word| !word.is_empty())
            .map(|word| word.parse::<usize>().ok().filter(|number| (1..=repairs.len()).contains(number)).map(|number| repairs[number - 1].id))
            .collect();
        match picked {
            Some(ids) if !ids.is_empty() => return ids,
            _ => {
                let _ = writeln!(out, "Choose by number, 1 to {}.", repairs.len());
            }
        }
    }
    Vec::new()
}

/// `args` follow the `doctor` word.
pub fn execute(args: &[String], paths: &Paths, host: &Host, input: &mut dyn BufRead, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let (mut fix, mut dry_run) = (false, false);
    for arg in args {
        match arg.as_str() {
            "--fix" => fix = true,
            "--dry-run" => dry_run = true,
            "-h" | "--help" => {
                let _ = write!(out, "{HELP}");
                return OK;
            }
            other => {
                let _ = writeln!(err, "Unknown option {other}.\n{USAGE}");
                return BAD_USAGE;
            }
        }
    }
    let inspection = inspect(paths);
    if !inspection.exists {
        let _ = writeln!(out, "No Agent store in {}. Nothing to check.", paths.root.display());
        return OK;
    }
    let running = (host.running)(&paths.root);
    let report = report::report(&inspection, &host.command);
    let _ = write!(out, "{}", report::text(&report));
    if let Some(running) = &running {
        let _ = writeln!(out, "Agent is running{}. Repairs wait until you quit it.", process(running));
    }
    if report.repairs.is_empty() {
        let _ = writeln!(out, "Nothing to repair.");
        return OK;
    }
    for repair in &report.repairs {
        let _ = writeln!(out, "{}", report::offer_text(repair));
    }
    if dry_run {
        let _ = writeln!(out, "\nDry run: nothing changed.");
        return OK;
    }
    if !fix && !host.interactive {
        let _ = writeln!(out, "\nRun in a terminal to choose repairs, or pass --fix for the recommended ones.");
        return OK;
    }
    if let Some(running) = &running {
        let _ = writeln!(err, "\nQuit Agent{} before repairing its store.", process(running));
        return FAILED;
    }
    let selected = if fix { report.repairs.iter().filter(|repair| repair.recommended).map(|repair| repair.id).collect() } else { choose(&report.repairs, input, out) };
    if selected.is_empty() {
        let _ = writeln!(out, "{}", if fix { "No recommended repairs; nothing changed." } else { "No repairs selected; nothing changed." });
        return OK;
    }
    let _ = writeln!(out, "\nRepairing the store. Each step is shown as it starts.");
    let started = Instant::now();
    let ran = repair::run(&inspection, &selected, Writer::Alone, host.free_space, &mut |said| {
        let _ = match said {
            Said::Step(id) => writeln!(out, "  [{}] {}", elapsed(started.elapsed()), repair::title(id)),
            Said::Line(line) => writeln!(out, "    {line}"),
        };
    });
    match ran.error {
        Some(error) => {
            let _ = writeln!(err, "{error}");
            FAILED
        }
        None => {
            let _ = writeln!(out, "Done in {}.", elapsed(started.elapsed()));
            OK
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doctor::index::tests::{index, session};
    use crate::doctor::inspect::tests::{records, scratch, snapshot, text, write};
    use std::fs;

    struct Output {
        code: i32,
        out: String,
        err: String,
    }

    fn doctor(paths: &Paths, args: &[&str], interactive: bool, input: &str, running: Option<Running>) -> Output {
        let running = move |_: &Path| running;
        let host = Host { interactive, command: "'/Applications/Agent.app/Contents/MacOS/ade-tauri' doctor".into(), running: &running, free_space: &|_| None };
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let args: Vec<String> = args.iter().map(|arg| arg.to_string()).collect();
        let code = execute(&args, paths, &host, &mut input.as_bytes(), &mut out, &mut err);
        Output { code, out: String::from_utf8(out).unwrap(), err: String::from_utf8(err).unwrap() }
    }

    /// A store with something for each kind of repair: superseded records, a torn transcript and a copy.
    fn troubled(paths: &Paths) {
        write(&paths.root.join("index.log"), &index(&[session("a", "1"), session("a", "2"), session("a", "3"), session("a", "4"), session("a", "5")]));
        write(&paths.root.join("sessions/a.log"), &[records(&[text("one")]), b"\x07\x00".to_vec()].concat());
        write(&paths.root.join("settings.json.pre-migration"), b"{}");
    }

    #[test]
    fn inspecting_and_a_dry_run_change_nothing_and_create_nothing() {
        let (dir, paths) = scratch();
        let missing = doctor(&paths, &[], false, "", None);
        assert_eq!((missing.code, missing.out.as_str()), (0, format!("No Agent store in {}. Nothing to check.\n", paths.root.display()).as_str()));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0, "neither the store nor ~/.agents/sessions is created");
        troubled(&paths);
        let before = snapshot(dir.path());
        let plain = doctor(&paths, &[], false, "", None);
        assert_eq!(plain.code, 0);
        assert!(plain.out.starts_with("Store: "), "{}", plain.out);
        assert!(plain.out.ends_with("\nRun in a terminal to choose repairs, or pass --fix for the recommended ones.\n"), "{}", plain.out);
        for title in ["\nReclaim index space (recommended)\n", "\nRepair session transcripts (recommended)\n", "\nDelete copies\n"] {
            assert!(plain.out.contains(title), "{title:?} in {}", plain.out);
        }
        let dry = doctor(&paths, &["--dry-run"], true, "\n", None);
        assert_eq!(dry.code, 0);
        assert!(dry.out.ends_with("\nDry run: nothing changed.\n"));
        assert_eq!(snapshot(dir.path()), before);
    }

    #[test]
    fn dry_run_wins_over_fix() {
        let (dir, paths) = scratch();
        troubled(&paths);
        let before = snapshot(dir.path());
        let output = doctor(&paths, &["--fix", "--dry-run"], false, "", None);
        assert_eq!(output.code, 0);
        assert!(output.out.ends_with("\nDry run: nothing changed.\n"));
        assert_eq!(snapshot(dir.path()), before);
    }

    #[test]
    fn fix_runs_only_the_recommended_repairs() {
        let (_dir, paths) = scratch();
        troubled(&paths);
        let fixed = doctor(&paths, &["--fix"], false, "", None);
        assert_eq!(fixed.code, 0, "{}{}", fixed.out, fixed.err);
        let steps: Vec<&str> = fixed.out.lines().filter(|line| line.starts_with("  [")).collect();
        assert_eq!(steps, ["  [0:00] Repairing session transcripts", "  [0:00] Reclaiming index space"]);
        assert!(fixed.out.ends_with("Done in 0:00.\n"));
        assert!(paths.root.join("settings.json.pre-migration").exists(), "--fix never deletes a copy");
        let again = doctor(&paths, &["--fix"], false, "", None);
        assert_eq!(again.code, 0);
        assert!(again.out.contains("\nDelete copies\n") && again.out.ends_with("No recommended repairs; nothing changed.\n"), "{}", again.out);
    }

    #[test]
    fn fix_refuses_while_agent_listens_and_changes_nothing() {
        let (dir, paths) = scratch();
        troubled(&paths);
        let before = snapshot(dir.path());
        let agent = Some(Running { pid: Some(4242) });
        let fix = doctor(&paths, &["--fix"], false, "", agent);
        assert_eq!((fix.code, fix.err.as_str()), (1, "\nQuit Agent (process 4242) before repairing its store.\n"));
        assert!(fix.out.contains("Agent is running (process 4242). Repairs wait until you quit it."));
        let chosen = doctor(&paths, &[], true, "\n", agent);
        assert_eq!(chosen.code, 1);
        let dry = doctor(&paths, &["--dry-run"], false, "", agent);
        assert_eq!(dry.code, 0);
        assert_eq!(snapshot(dir.path()), before);
        // The probe itself: a listener on instance.sock is a running Agent; a socket file nobody listens on is not.
        #[cfg(unix)]
        {
            let socket = paths.root.join("instance.sock");
            let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
            assert!(running(&paths.root).is_some());
            drop(listener);
            // A process another test starts meanwhile holds a copy of the listener until it execs, and the socket
            // answers until then: the probe has to come back empty once that copy is gone.
            let gone = (0..100).any(|_| {
                let gone = running(&paths.root).is_none();
                if !gone {
                    std::thread::sleep(Duration::from_millis(50));
                }
                gone
            });
            assert!(gone && socket.exists(), "a socket file nobody listens on is not a running Agent");
        }
    }

    #[test]
    fn the_interactive_choice_takes_enter_numbers_or_none() {
        let (_dir, paths) = scratch();
        troubled(&paths);
        let none = doctor(&paths, &[], true, "n\n", None);
        assert!(none.out.ends_with("No repairs selected; nothing changed.\n"), "{}", none.out);
        let closed = doctor(&paths, &[], true, "", None);
        assert!(closed.out.ends_with("No repairs selected; nothing changed.\n"));
        assert!(
            closed.out.contains("Choose repairs to run\n  1. [x] Repair session transcripts (recommended)\n  2. [x] Reclaim index space (recommended)\n  3. [ ] Delete copies\n"),
            "{}",
            closed.out
        );
        let wrong_then_three = doctor(&paths, &[], true, "9\n3\n", None);
        assert_eq!(wrong_then_three.code, 0, "{}", wrong_then_three.err);
        assert!(wrong_then_three.out.contains("Choose by number, 1 to 3.") && wrong_then_three.out.contains("  [0:00] Deleting copies"), "{}", wrong_then_three.out);
        assert!(!paths.root.join("settings.json.pre-migration").exists());
        let enter = doctor(&paths, &[], true, "\n", None);
        assert!(enter.out.contains("  [0:00] Repairing session transcripts") && enter.out.contains("  [0:00] Reclaiming index space"), "{}", enter.out);
    }

    #[test]
    fn bad_arguments_print_the_usage_and_exit_2() {
        let (_dir, paths) = scratch();
        let bad = doctor(&paths, &["--force"], false, "", None);
        assert_eq!((bad.code, bad.err.as_str(), bad.out.as_str()), (2, "Unknown option --force.\nUsage: Agent doctor [--dry-run] [--fix]\n", ""));
        let help = doctor(&paths, &["--help"], false, "", None);
        assert_eq!(help.code, 0);
        assert!(help.out.starts_with(USAGE));
        assert!(run(&["ade-tauri".into(), "./doctor".into()]).is_none() && run(&["ade-tauri".into(), "triage".into()]).is_none() && run(&["ade-tauri".into()]).is_none());
    }
}
