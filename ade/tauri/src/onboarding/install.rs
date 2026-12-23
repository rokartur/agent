//! The welcome page's Install step: the provider's install line from Agent's catalog, the one Settings → Providers
//! shows, run in a shell of Agent's with its output kept for the page. The line comes from Rust, never from the page.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use super::process;
use super::types::{InstallPhase, InstallState};

/// The newest output lines the page shows.
const MAX_OUTPUT_LINES: usize = 200;
const INSTALL_LIMIT: Duration = Duration::from_secs(20 * 60);
const TICK: Duration = Duration::from_millis(100);

/// The installs the welcome page started, by provider id.
#[derive(Default)]
pub struct Installs {
    runs: Mutex<HashMap<String, Arc<Run>>>,
}

struct Run {
    state: Mutex<InstallState>,
    stop: AtomicBool,
}

impl Installs {
    /// Runs `line` for provider `id`, or answers with the install already running for it. `redact` masks secrets in
    /// the output before the page sees it.
    pub fn start(&self, id: &str, line: &str, redact: fn(&str) -> String) -> InstallState {
        self.start_with(id, line, redact, INSTALL_LIMIT)
    }

    fn start_with(&self, id: &str, line: &str, redact: fn(&str) -> String, limit: Duration) -> InstallState {
        let command = line.to_string();
        self.begin(id, line, move |run| execute(run, &command, redact, limit))
    }

    /// Installs provider `id` with `work` instead of a shell line, or answers with the install already running for it.
    /// `work` can ask whether the page stopped it; `about` says what it does.
    pub fn start_task(&self, id: &str, about: &str, work: impl FnOnce(&dyn Fn() -> bool) -> Result<(), String> + Send + 'static) -> InstallState {
        self.begin(id, about, move |run| match work(&|| run.stop.load(Ordering::SeqCst)) {
            Ok(()) => finish(run, InstallPhase::Succeeded, None, String::new()),
            Err(message) => finish(run, InstallPhase::Failed, None, message),
        })
    }

    fn begin(&self, id: &str, command: &str, work: impl FnOnce(&Arc<Run>) + Send + 'static) -> InstallState {
        let mut runs = self.runs.lock().unwrap();
        if let Some(run) = runs.get(id) {
            let state = run.state.lock().unwrap().clone();
            if state.phase == InstallPhase::Running {
                return state;
            }
        }
        let state = InstallState {
            id: id.to_string(),
            phase: InstallPhase::Running,
            command: command.to_string(),
            output: Vec::new(),
            exit_code: None,
            message: String::new(),
            started_at: now_ms(),
            ended_at: None,
        };
        let run = Arc::new(Run { state: Mutex::new(state.clone()), stop: AtomicBool::new(false) });
        runs.insert(id.to_string(), run.clone());
        std::thread::spawn(move || work(&run));
        state
    }

    pub fn state(&self, id: &str) -> Option<InstallState> {
        self.runs.lock().unwrap().get(id).map(|run| run.state.lock().unwrap().clone())
    }

    /// Stops the install of provider `id`. The page shows it stopped at once; the process group goes within seconds.
    pub fn cancel(&self, id: &str) -> Option<InstallState> {
        let run = self.runs.lock().unwrap().get(id).cloned()?;
        run.stop.store(true, Ordering::SeqCst);
        let mut state = run.state.lock().unwrap();
        if state.phase == InstallPhase::Running {
            state.phase = InstallPhase::Cancelled;
            state.ended_at = Some(now_ms());
            state.message = "Installation stopped. Anything the installer already wrote stays; Install starts it again.".into();
        }
        Some(state.clone())
    }

    /// Stops every running install: Agent is quitting. `process::terminate_all` signals their groups.
    pub fn stop_all(&self) {
        // Release the map before cancel() looks each run up in it. A guard
        // in the for expression would live until the end of the loop.
        let ids = self.runs.lock().unwrap().keys().cloned().collect::<Vec<_>>();
        for id in ids {
            self.cancel(&id);
        }
    }
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_millis() as u64)
}

fn shell(line: &str) -> Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // As typed: `args` would escape the line's own quotes, which cmd does not undo. /S drops only the outer pair.
        let mut command = Command::new("cmd");
        command.raw_arg(format!("/D /S /C \"{line}\""));
        // cmd would run an `npm.bat` of the folder the app was started in.
        command.envs(ade_core::agents::NOT_IN_THE_CURRENT_FOLDER.iter().copied());
        command
    }
    #[cfg(not(windows))]
    {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", line]);
        command
    }
}

/// Sets the run's end unless the page already stopped it.
fn finish(run: &Run, phase: InstallPhase, exit_code: Option<i32>, message: String) {
    let mut state = run.state.lock().unwrap();
    if state.phase != InstallPhase::Running {
        return;
    }
    state.phase = phase;
    state.exit_code = exit_code;
    state.message = message;
    state.ended_at = Some(now_ms());
}

fn execute(run: &Arc<Run>, line: &str, redact: fn(&str) -> String, limit: Duration) {
    let mut command = shell(line);
    // Plain output: no colours and no progress bars to redraw.
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).env("NO_COLOR", "1").env("TERM", "dumb").env("npm_config_progress", "false").env("npm_config_fund", "false");
    let mut child = match process::spawn(&mut command) {
        Ok(child) => child,
        Err(error) => {
            let message = format!("Could not start the installer ({error}). Nothing was installed. Run the command in a terminal to see why, then try again.");
            return finish(run, InstallPhase::Failed, None, message);
        }
    };
    let readers: Vec<Box<dyn Read + Send>> =
        [child.stdout.take().map(|out| Box::new(out) as Box<dyn Read + Send>), child.stderr.take().map(|err| Box::new(err) as Box<dyn Read + Send>)].into_iter().flatten().collect();
    for reader in readers {
        let run = run.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(reader).split(b'\n').map_while(Result::ok) {
                let text = redact(&process::plain_line(&String::from_utf8_lossy(&line)));
                if text.trim().is_empty() {
                    continue;
                }
                let mut state = run.state.lock().unwrap();
                state.output.push(text);
                let extra = state.output.len().saturating_sub(MAX_OUTPUT_LINES);
                state.output.drain(..extra);
            }
        });
    }
    let started = Instant::now();
    loop {
        if run.stop.load(Ordering::SeqCst) {
            process::stop(&mut child);
            return finish(run, InstallPhase::Cancelled, None, "Installation stopped. Anything the installer already wrote stays; Install starts it again.".into());
        }
        if started.elapsed() > limit {
            process::stop(&mut child);
            let message = format!("The installer did not finish in {} minutes and was stopped. Anything it already wrote stays; Retry starts it again.", limit.as_secs().div_ceil(60));
            return finish(run, InstallPhase::Failed, None, message);
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                // The output a process wrote just before it ended may still be on its way.
                std::thread::sleep(TICK);
                // An installer adds its folder to the saved PATH, which this app read when it started.
                #[cfg(windows)]
                ade_core::windows::refresh_path();
                return match status.code() {
                    Some(0) => finish(run, InstallPhase::Succeeded, Some(0), String::new()),
                    code => {
                        let what = code.map_or("was stopped by a signal".to_string(), |code| format!("exited with code {code}"));
                        finish(run, InstallPhase::Failed, code, format!("The installer {what}. Its last lines are below. Nothing else was changed; fix what they name, then Retry."))
                    }
                };
            }
            Ok(None) => std::thread::sleep(TICK),
            Err(error) => {
                process::stop(&mut child);
                return finish(run, InstallPhase::Failed, None, format!("Lost track of the installer ({error}). Run the command in a terminal to finish, then check again."));
            }
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn keep(text: &str) -> String {
        text.to_string()
    }

    fn mask(text: &str) -> String {
        text.replace("sk-secret", "[redacted]")
    }

    fn settled(installs: &Installs, id: &str) -> InstallState {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let state = installs.state(id).unwrap();
            if state.phase != InstallPhase::Running || Instant::now() > deadline {
                return state;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn a_task_ends_as_it_answers_and_learns_that_it_was_stopped() {
        let installs = Installs::default();
        installs.start_task("good", "Downloads it", |_| Ok(()));
        assert_eq!(settled(&installs, "good").phase, InstallPhase::Succeeded);
        installs.start_task("bad", "Downloads it", |_| Err("No connection.".into()));
        let bad = settled(&installs, "bad");
        assert_eq!((bad.phase, bad.message.as_str()), (InstallPhase::Failed, "No connection."));
        let (send, receive) = std::sync::mpsc::channel();
        installs.start_task("stopped", "Downloads it", move |stopped| {
            while !stopped() {
                std::thread::sleep(Duration::from_millis(5));
            }
            send.send(()).unwrap();
            Ok(())
        });
        installs.cancel("stopped");
        receive.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(settled(&installs, "stopped").phase, InstallPhase::Cancelled);
    }

    #[test]
    fn closing_after_an_install_does_not_lock_the_registry_twice() {
        let installs = Installs::default();
        installs.start("complete", "exit 1", keep);
        assert_eq!(settled(&installs, "complete").phase, InstallPhase::Failed);
        installs.start("stopped", "sleep 5", keep);
        installs.cancel("stopped");
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            installs.stop_all();
            installs.stop_all();
            send.send(installs).unwrap();
        });
        let result = receive.recv_timeout(Duration::from_secs(2)).expect("shutdown must not wait on its own lock");
        assert_eq!(result.state("complete").unwrap().phase, InstallPhase::Failed);
        assert_eq!(result.state("stopped").unwrap().phase, InstallPhase::Cancelled);
    }

    #[test]
    fn an_install_keeps_its_output_and_a_failure_its_exit_code() {
        let installs = Installs::default();
        installs.start("good", "printf '\\033[32madded\\033[0m 1 package\\n'; echo token sk-secret >&2", mask);
        let good = settled(&installs, "good");
        assert_eq!((good.phase, good.exit_code), (InstallPhase::Succeeded, Some(0)));
        assert!(good.output.contains(&"added 1 package".to_string()) && good.output.contains(&"token [redacted]".to_string()), "{:?}", good.output);
        installs.start("bad", "echo npm ERR! EACCES; exit 243", keep);
        let bad = settled(&installs, "bad");
        assert_eq!((bad.phase, bad.exit_code), (InstallPhase::Failed, Some(243)));
        assert!(bad.message.contains("exited with code 243") && bad.output == vec!["npm ERR! EACCES".to_string()]);
        let again = installs.start("bad", "exit 0", keep);
        assert_eq!(again.phase, InstallPhase::Running, "Retry starts a new run");
        assert_eq!(settled(&installs, "bad").phase, InstallPhase::Succeeded);
    }

    #[test]
    fn a_second_start_joins_the_running_install_and_cancel_stops_it() {
        let installs = Installs::default();
        let first = installs.start("slow", "sleep 30", keep);
        let second = installs.start("slow", "echo other", keep);
        assert_eq!((first.started_at, second.command.as_str()), (second.started_at, "sleep 30"));
        let cancelled = installs.cancel("slow").unwrap();
        assert_eq!(cancelled.phase, InstallPhase::Cancelled);
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(installs.state("slow").unwrap().phase, InstallPhase::Cancelled, "the run does not overwrite the stop");
    }

    #[test]
    fn an_install_that_runs_too_long_is_stopped() {
        let installs = Installs::default();
        installs.start_with("hung", "sleep 30", keep, Duration::from_millis(200));
        let state = settled(&installs, "hung");
        assert_eq!(state.phase, InstallPhase::Failed);
        assert!(state.message.contains("did not finish"), "{}", state.message);
    }
}

#[cfg(all(test, windows))]
mod windows_tests {
    use super::*;

    #[test]
    fn a_line_with_quotes_and_a_pipe_runs_as_typed() {
        let installs = Installs::default();
        // The shape of Agent's own install line: PowerShell gets the pipe, not cmd.
        installs.start("agent", "powershell -NoProfile -ExecutionPolicy Bypass -Command \"'one two' | ForEach-Object { $_.ToUpper() }; exit 3\"", |text| text.to_string());
        let started = Instant::now();
        while installs.state("agent").unwrap().phase == InstallPhase::Running && started.elapsed() < Duration::from_secs(60) {
            std::thread::sleep(Duration::from_millis(50));
        }
        let state = installs.state("agent").unwrap();
        assert_eq!((state.phase, state.exit_code, state.output), (InstallPhase::Failed, Some(3), vec!["ONE TWO".to_string()]));
    }
}
