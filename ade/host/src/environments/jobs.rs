//! A host action as a job: its output, the questions `ssh` asks and its end are numbered events that every window
//! hears and a reloaded window reads again. Lines pass through the log's redaction before they are kept or sent. An
//! answer to a question goes to `ssh` only and is in no event.

use std::io::{BufRead as _, BufReader, Read, Write as _};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::askpass::{Askpass, Kind};

/// Jobs kept so a window that reloads reads them again.
const JOBS_KEPT: usize = 20;
/// Events kept per job. Past this the oldest output lines go first; questions and the end never do.
const EVENTS_KEPT: usize = 2000;
const LINE_LIMIT: usize = 4000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum JobUpdate {
    Line {
        text: String,
        /// From the command's error output.
        error: bool,
    },
    /// `ssh` waits for the user. `secret` is typed hidden, `confirm` is a yes or no question, neither is a message.
    Prompt {
        prompt: String,
        text: String,
        secret: bool,
        confirm: bool,
    },
    PromptClosed {
        prompt: String,
    },
    End {
        ok: bool,
        /// What happened, what was kept and how to continue.
        message: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct JobEvent {
    pub job: String,
    pub seq: u64,
    pub update: JobUpdate,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct JobSummary {
    pub job: String,
    pub title: String,
    /// The host the job acts on, `local` for this computer.
    pub host: String,
    pub started: u64,
    pub done: bool,
    pub ok: bool,
}

pub type Sink = Arc<dyn Fn(&JobEvent) + Send + Sync>;

#[derive(Default)]
struct Recorded {
    events: Vec<JobEvent>,
    next: u64,
    done: bool,
    ok: bool,
}

pub struct Job {
    pub id: String,
    title: String,
    host: String,
    started: u64,
    canceled: AtomicBool,
    declined: AtomicBool,
    recorded: Mutex<Recorded>,
    askpass: Mutex<Option<Arc<Askpass>>>,
    sink: Sink,
}

/// What a finished command left.
pub struct Ran {
    pub code: Option<i32>,
    pub out: String,
    pub err: String,
}

impl Ran {
    pub fn ok(&self) -> bool {
        self.code == Some(0)
    }

    /// The last line the command wrote, which says why it failed.
    pub fn reason(&self) -> String {
        let text = if self.err.trim().is_empty() { &self.out } else { &self.err };
        text.lines().rev().find(|line| !line.trim().is_empty()).unwrap_or("it wrote no reason").trim().to_string()
    }
}

impl Job {
    fn push(&self, update: JobUpdate) {
        let mut recorded = self.recorded.lock().unwrap();
        if recorded.done {
            return;
        }
        if let JobUpdate::End { ok, .. } = &update {
            recorded.done = true;
            recorded.ok = *ok;
        }
        let event = JobEvent { job: self.id.clone(), seq: recorded.next, update };
        recorded.next += 1;
        if recorded.events.len() >= EVENTS_KEPT
            && let Some(at) = recorded.events.iter().position(|event| matches!(event.update, JobUpdate::Line { .. }))
        {
            recorded.events.remove(at);
        }
        recorded.events.push(event.clone());
        drop(recorded);
        (self.sink)(&event);
    }

    pub fn line(&self, text: &str, error: bool) {
        let mut text = ade_core::log::redact(text.trim_end_matches(['\r', '\n']));
        if text.len() > LINE_LIMIT {
            let cut = (0..=LINE_LIMIT).rev().find(|at| text.is_char_boundary(*at)).unwrap_or(0);
            text.truncate(cut);
            text.push('…');
        }
        self.push(JobUpdate::Line { text, error });
    }

    pub fn canceled(&self) -> bool {
        self.canceled.load(Ordering::Relaxed)
    }

    /// Runs `command` to its end, feeding it `stdin`, with `ssh`'s questions shown when `prompts` is set. Each output
    /// line becomes an event. Stopped when the job is canceled or `limit` passes.
    pub fn run(&self, mut command: Command, stdin: Option<&str>, prompts: bool, limit: Duration) -> Result<Ran, String> {
        let askpass = if prompts {
            let askpass = Arc::new(Askpass::new()?);
            command.envs(askpass.env());
            *self.askpass.lock().unwrap() = Some(askpass.clone());
            Some(askpass)
        } else {
            None
        };
        let program = command.get_program().to_string_lossy().into_owned();
        command.stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = command.spawn().map_err(|error| format!("Cannot run {program}: {error}. Nothing was changed."))?;
        if let (Some(text), Some(mut pipe)) = (stdin, child.stdin.take()) {
            let text = text.to_string();
            // On a thread: a command that never reads must not block the job, and dropping the pipe ends its input.
            std::thread::spawn(move || {
                let _ = pipe.write_all(text.as_bytes());
            });
        }
        let ran = std::thread::scope(|scope| {
            let read = |pipe: Option<Box<dyn Read + Send>>, error: bool| {
                scope.spawn(move || {
                    let mut text = String::new();
                    for bytes in pipe.into_iter().flat_map(|pipe| BufReader::new(pipe).split(b'\n')).map_while(Result::ok) {
                        let line = String::from_utf8_lossy(&bytes);
                        self.line(&line, error);
                        text.push_str(line.trim_end_matches('\r'));
                        text.push('\n');
                    }
                    text
                })
            };
            let out = read(child.stdout.take().map(|pipe| Box::new(pipe) as Box<dyn Read + Send>), false);
            let err = read(child.stderr.take().map(|pipe| Box::new(pipe) as Box<dyn Read + Send>), true);
            let mut deadline = Instant::now() + limit;
            let mut stopped = None;
            let mut waited = None;
            loop {
                match child.try_wait() {
                    Ok(Some(status)) => {
                        waited = Some(status);
                        break;
                    }
                    Ok(None) => {}
                    Err(_) => break,
                }
                if let Some(askpass) = &askpass {
                    for request in askpass.arrived() {
                        self.push(JobUpdate::Prompt { prompt: request.id, text: ade_core::log::redact(&request.text), secret: request.kind == Kind::Secret, confirm: request.kind == Kind::Confirm });
                    }
                    // The limit waits with the user: an open question is not the host being slow.
                    if askpass.waiting() {
                        deadline = Instant::now() + limit;
                    }
                }
                let declined = self.declined.load(Ordering::Relaxed);
                if self.canceled() || declined || Instant::now() > deadline {
                    stopped = Some(match (self.canceled(), declined) {
                        (true, _) => "Canceled.",
                        (_, true) => "You declined to sign in. Nothing was run there.",
                        _ => "It did not finish in time and was stopped.",
                    });
                    let _ = child.kill();
                    if let Some(askpass) = &askpass {
                        askpass.close();
                    }
                    waited = child.wait().ok();
                    break;
                }
                std::thread::sleep(Duration::from_millis(40));
            }
            if let Some(askpass) = &askpass {
                askpass.close();
            }
            let (out, err) = (out.join().unwrap_or_default(), err.join().unwrap_or_default());
            match stopped {
                Some(reason) => Err(reason.to_string()),
                None => Ok(Ran { code: waited.and_then(|status| status.code()), out, err }),
            }
        });
        self.clear_prompts();
        ran
    }

    fn clear_prompts(&self) {
        *self.askpass.lock().unwrap() = None;
        let open: Vec<String> = {
            let recorded = self.recorded.lock().unwrap();
            let mut open = Vec::new();
            for event in &recorded.events {
                match &event.update {
                    JobUpdate::Prompt { prompt, .. } => open.push(prompt.clone()),
                    JobUpdate::PromptClosed { prompt } => open.retain(|known| known != prompt),
                    _ => {}
                }
            }
            open
        };
        for prompt in open {
            self.push(JobUpdate::PromptClosed { prompt });
        }
    }

    fn signs_in(&self, id: &str) -> bool {
        self.recorded.lock().unwrap().events.iter().any(|event| matches!(&event.update, JobUpdate::Prompt { prompt, text, secret: true, .. } if prompt == id && !text.starts_with("Enter passphrase")))
    }

    /// Hands the user's answer to the `ssh` that asked, or declines with None. A declined password or code ends the run:
    /// `ssh` would send an empty one, which the host counts as a failed sign-in, and ask again. A declined passphrase
    /// only skips that key.
    pub fn answer(&self, prompt: &str, answer: Option<&str>) -> Result<(), String> {
        let askpass = self.askpass.lock().unwrap().clone().ok_or("ssh no longer waits for this answer. Nothing was sent.")?;
        if answer.is_none() && self.signs_in(prompt) {
            if !askpass.waiting() {
                return Err("ssh no longer waits for this answer. Nothing was sent.".into());
            }
            self.declined.store(true, Ordering::Relaxed);
        } else {
            askpass.answer(prompt, answer)?;
        }
        self.push(JobUpdate::PromptClosed { prompt: prompt.to_string() });
        Ok(())
    }
}

#[derive(Default)]
pub struct Jobs {
    jobs: Mutex<Vec<Arc<Job>>>,
}

impl Jobs {
    /// Starts `work` on a thread of its own. Its Ok is the job's closing message, its Err the failure's.
    pub fn start(&self, id: String, title: &str, host: &str, sink: Sink, work: impl FnOnce(&Job) -> Result<String, String> + Send + 'static) -> Result<String, String> {
        let job = Arc::new(Job {
            id: id.clone(),
            title: title.to_string(),
            host: host.to_string(),
            started: ade_core::store::now_ms(),
            canceled: AtomicBool::new(false),
            declined: AtomicBool::new(false),
            recorded: Mutex::default(),
            askpass: Mutex::default(),
            sink,
        });
        {
            let mut jobs = self.jobs.lock().unwrap();
            // Reserve the host under the same lock as insertion. Two confirmed
            // tickets can arrive concurrently even when both plans were valid.
            if jobs.iter().any(|running| running.host == host && !running.recorded.lock().unwrap().done) {
                return Err(format!("Another action still runs on {host}. Wait for it to end or cancel it. Nothing was changed."));
            }
            jobs.push(job.clone());
            while jobs.len() > JOBS_KEPT
                && let Some(at) = jobs.iter().position(|job| job.recorded.lock().unwrap().done)
            {
                jobs.remove(at);
            }
        }
        std::thread::spawn(move || {
            let update = match work(&job) {
                Ok(message) => JobUpdate::End { ok: true, message: ade_core::log::redact(&message) },
                Err(message) => JobUpdate::End { ok: false, message: ade_core::log::redact(&message) },
            };
            job.clear_prompts();
            job.push(update);
        });
        Ok(id)
    }

    fn find(&self, id: &str) -> Result<Arc<Job>, String> {
        self.jobs.lock().unwrap().iter().find(|job| job.id == id).cloned().ok_or_else(|| "This job is no longer kept. Start the action again.".to_string())
    }

    /// A job that still runs on `host`: two actions on one host would race over its service.
    pub fn busy(&self, host: &str) -> bool {
        self.jobs.lock().unwrap().iter().any(|job| job.host == host && !job.recorded.lock().unwrap().done)
    }

    pub fn list(&self) -> Vec<JobSummary> {
        self.jobs
            .lock()
            .unwrap()
            .iter()
            .map(|job| {
                let recorded = job.recorded.lock().unwrap();
                JobSummary { job: job.id.clone(), title: job.title.clone(), host: job.host.clone(), started: job.started, done: recorded.done, ok: recorded.ok }
            })
            .collect()
    }

    /// The events of `id` numbered `after` and later.
    pub fn events(&self, id: &str, after: u64) -> Result<Vec<JobEvent>, String> {
        Ok(self.find(id)?.recorded.lock().unwrap().events.iter().filter(|event| event.seq >= after).cloned().collect())
    }

    pub fn cancel(&self, id: &str) -> Result<(), String> {
        self.find(id)?.canceled.store(true, Ordering::Relaxed);
        Ok(())
    }

    pub fn answer(&self, id: &str, prompt: &str, answer: Option<&str>) -> Result<(), String> {
        self.find(id)?.answer(prompt, answer)
    }
}

#[cfg(all(test, unix))]
pub(crate) fn settle(jobs: &Jobs, id: &str) -> Vec<JobEvent> {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let events = jobs.events(id, 0).unwrap();
        if events.iter().any(|event| matches!(event.update, JobUpdate::End { .. })) {
            return events;
        }
        assert!(Instant::now() < deadline, "the job did not end: {events:?}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn quiet() -> Sink {
        Arc::new(|_| {})
    }

    fn sh(script: &str) -> Command {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", script]);
        command
    }

    #[test]
    fn output_is_numbered_redacted_and_replayed_from_any_point() {
        let jobs = Jobs::default();
        let heard = Arc::new(Mutex::new(Vec::new()));
        let sink: Sink = {
            let heard = heard.clone();
            Arc::new(move |event: &JobEvent| heard.lock().unwrap().push(event.seq))
        };
        let id = jobs
            .start("j1".into(), "Check", "local", sink, |job| {
                let ran = job.run(sh("cat; echo 'Authorization: Bearer abcdefghijklmnopqrstuvwxyz012345' >&2; exit 3"), Some("from stdin\n"), false, Duration::from_secs(20))?;
                Err(format!("It failed with {:?}: {}", ran.code, ran.reason()))
            })
            .unwrap();
        let events = settle(&jobs, &id);
        assert_eq!(events.iter().map(|event| event.seq).collect::<Vec<_>>(), (0..events.len() as u64).collect::<Vec<_>>());
        assert!(events.contains(&JobEvent {
            job: "j1".into(),
            seq: events.iter().find(|event| matches!(&event.update, JobUpdate::Line { error: false, .. })).unwrap().seq,
            update: JobUpdate::Line { text: "from stdin".into(), error: false }
        }));
        let text = format!("{events:?}");
        assert!(!text.contains("abcdefghijklmnopqrstuvwxyz012345"), "{text}");
        let JobUpdate::End { ok, message } = &events.last().unwrap().update else { panic!("{events:?}") };
        assert!(!ok && message.contains("Some(3)"), "{message}");
        assert_eq!(jobs.events(&id, events.len() as u64 - 1).unwrap(), events[events.len() - 1..]);
        assert_eq!(*heard.lock().unwrap(), events.iter().map(|event| event.seq).collect::<Vec<_>>());
        assert_eq!(jobs.list(), [JobSummary { job: "j1".into(), title: "Check".into(), host: "local".into(), started: jobs.list()[0].started, done: true, ok: false }]);
        assert!(!jobs.busy("local") && jobs.events("gone", 0).is_err());
    }

    #[test]
    fn a_cancel_stops_the_command_and_the_job_says_so() {
        let jobs = Jobs::default();
        let id = jobs.start("j2".into(), "Install", "box", quiet(), |job| job.run(sh("echo started; sleep 30"), None, false, Duration::from_secs(60)).map(|_| "done".to_string())).unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        while jobs.events(&id, 0).unwrap().is_empty() {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(jobs.busy("box") && !jobs.busy("local"));
        let duplicate = jobs.start("duplicate".into(), "Stop", "box", quiet(), |_| panic!("duplicate action must never start"));
        assert_eq!(duplicate.unwrap_err(), "Another action still runs on box. Wait for it to end or cancel it. Nothing was changed.");
        assert!(jobs.find("duplicate").is_err());
        jobs.cancel(&id).unwrap();
        let events = settle(&jobs, &id);
        assert_eq!(events.last().unwrap().update, JobUpdate::End { ok: false, message: "Canceled.".into() });
    }

    #[test]
    fn a_command_past_its_limit_is_stopped() {
        let jobs = Jobs::default();
        let id = jobs.start("j3".into(), "Check", "box", quiet(), |job| job.run(sh("sleep 30"), None, false, Duration::from_millis(200)).map(|_| "done".to_string())).unwrap();
        let events = settle(&jobs, &id);
        assert_eq!(events.last().unwrap().update, JobUpdate::End { ok: false, message: "It did not finish in time and was stopped.".into() });
    }

    #[test]
    fn a_question_is_an_event_its_answer_is_not_and_an_unanswered_one_closes_with_the_job() {
        let jobs = Arc::new(Jobs::default());
        // Stands in for ssh: asks through SSH_ASKPASS as ssh does, then prints whether the answer arrived.
        let asks = r#"answer=$("$SSH_ASKPASS" "tester@box's password: ") && [ "$answer" = "hunter2-not-real" ] && echo accepted"#;
        let id = jobs
            .start("j4".into(), "Check", "box", quiet(), move |job| {
                let ran = job.run(sh(asks), None, true, Duration::from_secs(30))?;
                if ran.ok() { Ok(ran.out.trim().to_string()) } else { Err("refused".into()) }
            })
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        let prompt = loop {
            let found = jobs.events(&id, 0).unwrap().into_iter().find_map(|event| match event.update {
                JobUpdate::Prompt { prompt, text, secret: true, confirm: false } => Some((prompt, text)),
                _ => None,
            });
            if let Some(found) = found {
                break found;
            }
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(10));
        };
        assert_eq!(prompt.1, "tester@box's password:");
        jobs.answer(&id, &prompt.0, Some("hunter2-not-real")).unwrap();
        let events = settle(&jobs, &id);
        assert_eq!(events.last().unwrap().update, JobUpdate::End { ok: true, message: "accepted".into() });
        assert!(events.iter().any(|event| event.update == JobUpdate::PromptClosed { prompt: prompt.0.clone() }));
        assert!(!format!("{events:?}").contains("hunter2"));
        assert!(jobs.answer(&id, &prompt.0, Some("late")).is_err());

        // A declined code ends the run before ssh could send an empty one; a declined passphrase only skips its key.
        for (host, question, message) in [("box", "Verification code: ", "You declined to sign in. Nothing was run there."), ("mini", "Enter passphrase for key '/h/.ssh/id': ", "Some(7) skipped")] {
            let asks = format!(r#""$SSH_ASKPASS" "{question}" || {{ echo skipped; exit 7; }}"#);
            let id = jobs
                .start(format!("ask-{host}"), "Check", host, quiet(), move |job| job.run(sh(&asks), None, true, Duration::from_secs(30)).map(|ran| format!("{:?} {}", ran.code, ran.out.trim())))
                .unwrap();
            let deadline = Instant::now() + Duration::from_secs(20);
            let asked = loop {
                let found = jobs.events(&id, 0).unwrap().into_iter().find_map(|event| if let JobUpdate::Prompt { prompt, .. } = event.update { Some(prompt) } else { None });
                if let Some(found) = found {
                    break found;
                }
                assert!(Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(10));
            };
            jobs.answer(&id, &asked, None).unwrap();
            assert_eq!(settle(&jobs, &id).last().unwrap().update, JobUpdate::End { ok: message.starts_with("Some"), message: message.into() });
        }
    }
}
