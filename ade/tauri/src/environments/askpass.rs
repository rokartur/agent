//! What `ssh` asks while it connects, a host key to confirm, a password, a one-time code, reaches the window instead
//! of a terminal. `ssh` runs the script named by `SSH_ASKPASS` for each question; the script hands the question to
//! this process through a private directory and reads the answer from a FIFO, so an answer is never an argument, an
//! environment variable or a file on disk, and never enters a log or the job's events.
//!
//! Host key checking stays `ssh`'s: an unknown key is a question the user answers with its fingerprint in view, a
//! changed key is refused by `ssh` before any question.

use std::collections::BTreeSet;
use std::io::Write as _;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// POSIX sh only: no bashism, and `printf` is a builtin, so the answer is not in a process's arguments.
const SCRIPT: &str = r#"#!/bin/sh
# Written by Agent for one ssh run. ssh calls it for a host key question, a password or a one-time code.
dir=${0%/*}
id=$$
umask 077
mkfifo "$dir/ans.$id" || exit 1
{ printf '%s\n' "${SSH_ASKPASS_PROMPT:-secret}"; printf '%s' "$1"; } > "$dir/req.$id.tmp" || exit 1
mv "$dir/req.$id.tmp" "$dir/req.$id" || exit 1
answer=$(cat "$dir/ans.$id")
rm -f "$dir/ans.$id" "$dir/req.$id"
if [ -e "$dir/no.$id" ]; then rm -f "$dir/no.$id"; exit 1; fi
printf '%s\n' "$answer"
"#;

/// A FIFO opened for writing without a reader fails with ENXIO instead of waiting, so a script that died cannot hold
/// a thread forever.
#[cfg(any(target_os = "linux", target_os = "android"))]
const O_NONBLOCK: i32 = 0o4000;
#[cfg(not(any(target_os = "linux", target_os = "android")))]
const O_NONBLOCK: i32 = 0x0004;
const ENXIO: i32 = 6;
const READER_WAIT: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A password, passphrase or one-time code: typed hidden.
    Secret,
    /// A yes or no question, such as an unknown host key.
    Confirm,
    /// A message to acknowledge.
    Notice,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub id: String,
    pub kind: Kind,
    pub text: String,
}

pub struct Askpass {
    dir: tempfile::TempDir,
    seen: Mutex<BTreeSet<String>>,
}

impl Askpass {
    pub fn new() -> Result<Askpass, String> {
        use std::os::unix::fs::PermissionsExt as _;
        // mkdtemp makes it 0700: no other user reads a question or reaches the FIFO.
        let dir = tempfile::Builder::new().prefix("agent-askpass-").tempdir().map_err(|error| format!("Cannot make a directory for ssh questions: {error}"))?;
        let script = dir.path().join("askpass");
        std::fs::write(&script, SCRIPT)
            .and_then(|()| std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o700)))
            .map_err(|error| format!("Cannot write {}: {error}", script.display()))?;
        Ok(Askpass { dir, seen: Mutex::default() })
    }

    fn file(&self, name: &str, id: &str) -> PathBuf {
        self.dir.path().join(format!("{name}.{id}"))
    }

    /// `force` makes ssh ask through the script even though the app has no terminal; ssh before 8.4 asks through it
    /// only when `DISPLAY` is set.
    pub fn env(&self) -> Vec<(String, String)> {
        let mut env = vec![("SSH_ASKPASS".to_string(), self.dir.path().join("askpass").to_string_lossy().into_owned()), ("SSH_ASKPASS_REQUIRE".to_string(), "force".to_string())];
        if std::env::var_os("DISPLAY").is_none() {
            env.push(("DISPLAY".to_string(), ":0".to_string()));
        }
        env
    }

    /// The questions that arrived since the last call.
    pub fn arrived(&self) -> Vec<Request> {
        let mut seen = self.seen.lock().unwrap();
        let mut requests = Vec::new();
        for entry in std::fs::read_dir(self.dir.path()).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let Some(id) = name.strip_prefix("req.").filter(|id| !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit())) else { continue };
            if seen.contains(id) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(entry.path()) else { continue };
            let (kind, text) = text.split_once('\n').unwrap_or(("secret", &text));
            let kind = match kind {
                "confirm" => Kind::Confirm,
                "none" => Kind::Notice,
                // ssh reads the host key question as a passphrase with echo and gives no hint for it.
                _ if yes_or_no(text) => Kind::Confirm,
                _ => Kind::Secret,
            };
            seen.insert(id.to_string());
            requests.push(Request { id: id.to_string(), kind, text: text.trim().to_string() });
        }
        requests
    }

    /// Hands `answer` to the script that asked `id`, or declines with None: ssh then gives up on that question.
    pub fn answer(&self, id: &str, answer: Option<&str>) -> Result<(), String> {
        use std::os::unix::fs::OpenOptionsExt as _;
        const GONE: &str = "ssh no longer waits for this answer. Nothing was sent.";
        if id.is_empty() || !id.bytes().all(|byte| byte.is_ascii_digit()) || !self.seen.lock().unwrap().contains(id) {
            return Err(GONE.into());
        }
        if answer.is_some_and(|answer| answer.contains(['\n', '\r', '\0'])) {
            return Err("An answer is one line. Nothing was sent.".into());
        }
        if answer.is_none() {
            std::fs::write(self.file("no", id), "").map_err(|_| GONE)?;
        }
        let fifo = self.file("ans", id);
        let deadline = Instant::now() + READER_WAIT;
        let mut pipe = loop {
            match std::fs::OpenOptions::new().write(true).custom_flags(O_NONBLOCK).open(&fifo) {
                Ok(pipe) => break pipe,
                Err(error) if error.raw_os_error() == Some(ENXIO) && Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
                Err(_) => return Err(GONE.into()),
            }
        };
        // Shorter than PIPE_BUF, so the write is whole or fails.
        pipe.write_all(answer.unwrap_or_default().as_bytes()).map_err(|_| GONE.to_string())
    }

    /// A question waits for its answer.
    pub fn waiting(&self) -> bool {
        self.seen.lock().unwrap().iter().any(|id| self.file("ans", id).exists())
    }

    /// Declines every question still open, so no script outlives the ssh that asked.
    pub fn close(&self) {
        let open: Vec<String> = self.seen.lock().unwrap().iter().filter(|id| self.file("ans", id).exists()).cloned().collect();
        for id in open {
            let _ = self.answer(&id, None);
        }
    }
}

/// The question of `confirm` in OpenSSH's sshconnect.c, and its repeat after an answer it did not take.
fn yes_or_no(text: &str) -> bool {
    let text = text.trim_end();
    text.ends_with("(yes/no/[fingerprint])?") || text.ends_with("(yes/no)?") || text.starts_with("Please type 'yes'")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};

    fn ask(askpass: &Askpass, kind: Option<&str>, prompt: &str) -> std::process::Child {
        let mut command = Command::new(askpass.dir.path().join("askpass"));
        command.arg(prompt).stdout(Stdio::piped()).stderr(Stdio::null());
        match kind {
            Some(kind) => command.env("SSH_ASKPASS_PROMPT", kind),
            None => command.env_remove("SSH_ASKPASS_PROMPT"),
        };
        command.spawn().unwrap()
    }

    fn wait_for(askpass: &Askpass) -> Request {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(request) = askpass.arrived().pop() {
                return request;
            }
            assert!(Instant::now() < deadline, "the script asked nothing");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn an_answer_reaches_the_script_once_and_leaves_nothing_on_disk() {
        let askpass = Askpass::new().unwrap();
        let child = ask(&askpass, None, "tester@host's password: ");
        let request = wait_for(&askpass);
        assert_eq!((request.kind.clone(), request.text.as_str()), (Kind::Secret, "tester@host's password:"));
        assert!(askpass.arrived().is_empty());
        let secret = "correct horse $HOME `id` 'quoted' \\ battery";
        askpass.answer(&request.id, Some(secret)).unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success());
        assert_eq!(String::from_utf8(output.stdout).unwrap(), format!("{secret}\n"));
        let left: Vec<_> = std::fs::read_dir(askpass.dir.path()).unwrap().flatten().map(|entry| entry.file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(left, ["askpass"]);
        assert!(askpass.answer(&request.id, Some("again")).is_err());
    }

    #[test]
    fn the_host_key_question_ssh_asks_without_a_hint_is_a_confirmation_not_a_secret() {
        let askpass = Askpass::new().unwrap();
        // As OpenSSH 9 words it, with the trailing space it leaves for the answer.
        let question = "The authenticity of host '[127.0.0.1]:29471 ([127.0.0.1]:29471)' can't be established.\nED25519 key fingerprint is: SHA256:zT6t.\nThis key is not known by any other names.\nAre you sure you want to continue connecting (yes/no/[fingerprint])? ";
        let child = ask(&askpass, None, question);
        let request = wait_for(&askpass);
        assert_eq!(request.kind, Kind::Confirm);
        askpass.answer(&request.id, Some("yes")).unwrap();
        assert_eq!(String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap(), "yes\n");
        let child = ask(&askpass, None, "Please type 'yes', 'no' or the fingerprint: ");
        let request = wait_for(&askpass);
        assert_eq!(request.kind, Kind::Confirm);
        askpass.answer(&request.id, None).unwrap();
        assert!(!child.wait_with_output().unwrap().status.success());
        let child = ask(&askpass, None, "Enter passphrase for key '/h/.ssh/id_ed25519': ");
        let request = wait_for(&askpass);
        assert_eq!(request.kind, Kind::Secret);
        askpass.answer(&request.id, None).unwrap();
        let _ = child.wait_with_output();
    }

    #[test]
    fn a_host_key_question_is_a_confirmation_and_a_decline_fails_the_script() {
        let askpass = Askpass::new().unwrap();
        let question = "The authenticity of host 'box' can't be established.\nED25519 key fingerprint is SHA256:abc.\nAre you sure you want to continue connecting (yes/no/[fingerprint])?";
        let child = ask(&askpass, Some("confirm"), question);
        let request = wait_for(&askpass);
        assert_eq!((request.kind.clone(), request.text.as_str()), (Kind::Confirm, question));
        askpass.answer(&request.id, None).unwrap();
        let output = child.wait_with_output().unwrap();
        assert_eq!((output.status.code(), output.stdout.is_empty()), (Some(1), true));
    }

    #[test]
    fn closing_declines_what_is_still_open_and_unknown_or_multiline_answers_are_refused() {
        let askpass = Askpass::new().unwrap();
        assert!(askpass.answer("1", Some("x")).is_err());
        assert!(askpass.answer("../x", Some("x")).is_err());
        let child = ask(&askpass, None, "Verification code: ");
        let request = wait_for(&askpass);
        assert!(askpass.answer(&request.id, Some("two\nlines")).is_err());
        askpass.close();
        assert_eq!(child.wait_with_output().unwrap().status.code(), Some(1));
    }
}
