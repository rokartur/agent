//! The questions of `ssh` on Windows, which runs no script and has no FIFO: `SSH_ASKPASS` is this executable, and
//! `ADDRESS` in its environment makes it a helper that hands one question to the window's process over loopback and
//! prints the answer. The address carries a key of this run, so no other program can ask or listen in its name.

use std::collections::BTreeMap;
use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

use super::{GONE, Request, one_line};

const ADDRESS: &str = "AGENT_SSH_ASKPASS";
/// A question arrives at once; only its answer takes the user's time.
const HELLO: Duration = Duration::from_secs(5);
const QUESTION_LIMIT: u64 = 64 << 10;

#[derive(Default)]
struct Asked {
    next: u64,
    arrived: Vec<Request>,
    waiting: BTreeMap<String, TcpStream>,
}

pub struct Askpass {
    address: SocketAddr,
    key: String,
    asked: Arc<Mutex<Asked>>,
    ended: Arc<AtomicBool>,
}

impl Askpass {
    pub fn new() -> Result<Askpass, String> {
        let failed = |error: std::io::Error| format!("Cannot listen for ssh questions: {error}");
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(failed)?;
        let address = listener.local_addr().map_err(failed)?;
        let askpass = Askpass { address, key: crate::client_access::secret::token()?.expose().to_string(), asked: Arc::default(), ended: Arc::default() };
        let (key, asked, ended) = (askpass.key.clone(), askpass.asked.clone(), askpass.ended.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                if ended.load(Ordering::Relaxed) {
                    return;
                }
                let (key, asked) = (key.clone(), asked.clone());
                std::thread::spawn(move || {
                    if let Some(question) = read_question(&stream, &key) {
                        let mut asked = asked.lock().unwrap();
                        asked.next += 1;
                        let id = asked.next.to_string();
                        asked.arrived.push(Request::new(&id, question["hint"].as_str().unwrap_or_default(), question["text"].as_str().unwrap_or_default()));
                        asked.waiting.insert(id, stream);
                    }
                });
            }
        });
        Ok(askpass)
    }

    pub fn env(&self) -> Vec<(String, String)> {
        let program = std::env::current_exe().unwrap_or_default().to_string_lossy().into_owned();
        vec![
            // Windows' own ssh takes a quoted value as a command line; Git's runs the value as a path.
            ("SSH_ASKPASS".to_string(), if windows_openssh() { format!("\"{program}\"") } else { program }),
            ("SSH_ASKPASS_REQUIRE".to_string(), "force".to_string()),
            ("DISPLAY".to_string(), ":0".to_string()),
            (ADDRESS.to_string(), format!("{} {}", self.address, self.key)),
        ]
    }

    /// The questions that arrived since the last call.
    pub fn arrived(&self) -> Vec<Request> {
        std::mem::take(&mut self.asked.lock().unwrap().arrived)
    }

    /// Hands `answer` to the helper that asked `id`, or declines with None: ssh then gives up on that question.
    pub fn answer(&self, id: &str, answer: Option<&str>) -> Result<(), String> {
        one_line(answer)?;
        let mut stream = self.asked.lock().unwrap().waiting.remove(id).ok_or(GONE)?;
        writeln!(stream, "{}", json!({ "answer": answer })).map_err(|_| GONE.to_string())
    }

    /// A question waits for its answer.
    pub fn waiting(&self) -> bool {
        !self.asked.lock().unwrap().waiting.is_empty()
    }

    /// Declines every question still open, so no helper outlives the ssh that asked.
    pub fn close(&self) {
        let open: Vec<String> = self.asked.lock().unwrap().waiting.keys().cloned().collect();
        for id in open {
            let _ = self.answer(&id, None);
        }
    }
}

impl Drop for Askpass {
    fn drop(&mut self) {
        self.close();
        self.ended.store(true, Ordering::Relaxed);
        // The listener sees that it ended at its next connection.
        let _ = TcpStream::connect_timeout(&self.address, HELLO);
    }
}

fn read_question(stream: &TcpStream, key: &str) -> Option<Value> {
    stream.set_read_timeout(Some(HELLO)).ok()?;
    let mut line = String::new();
    BufReader::new(stream.take(QUESTION_LIMIT)).read_line(&mut line).ok()?;
    let question: Value = serde_json::from_str(&line).ok()?;
    (question["key"] == key).then_some(question)
}

fn windows_openssh() -> bool {
    static KIND: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *KIND.get_or_init(|| {
        let output = ade_core::agents::attach::isolated("ssh").arg("-V").stdin(std::process::Stdio::null()).output();
        output.is_ok_and(|output| String::from_utf8_lossy(&output.stderr).contains("OpenSSH_for_Windows"))
    })
}

/// This process as the helper `ssh` started: its exit code, or None when it is the app.
#[cfg(windows)]
pub fn helper(args: &[String]) -> Option<i32> {
    let address = std::env::var(ADDRESS).ok()?;
    let hint = std::env::var("SSH_ASKPASS_PROMPT").unwrap_or_default();
    let answer = ask(&address, &hint, &args.get(1..).unwrap_or_default().join(" "));
    Some(match answer {
        Some(answer) => i32::from(std::io::stdout().write_all(format!("{answer}\n").as_bytes()).is_err()),
        None => 1,
    })
}

/// The window's answer to `text`; None when it was declined or nobody waits there.
fn ask(address: &str, hint: &str, text: &str) -> Option<String> {
    let (address, key) = address.split_once(' ')?;
    let mut stream = TcpStream::connect_timeout(&address.parse().ok()?, HELLO).ok()?;
    writeln!(stream, "{}", json!({ "key": key, "hint": hint, "text": text })).ok()?;
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).ok()?;
    serde_json::from_str::<Value>(&line).ok()?["answer"].as_str().map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::super::Kind;
    use super::*;
    use std::time::Instant;

    fn wait_for(askpass: &Askpass) -> Request {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(request) = askpass.arrived().pop() {
                return request;
            }
            assert!(Instant::now() < deadline, "nothing was asked");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn address(askpass: &Askpass) -> String {
        askpass.env().into_iter().find(|(key, _)| key == ADDRESS).unwrap().1
    }

    #[test]
    fn an_answer_reaches_the_helper_that_asked_once_and_a_decline_gives_it_none() {
        let askpass = Askpass::new().unwrap();
        let ask = |hint: &'static str, text: &'static str| {
            let address = address(&askpass);
            std::thread::spawn(move || super::ask(&address, hint, text))
        };
        let helper = ask("", "tester@box's password: ");
        let request = wait_for(&askpass);
        assert_eq!((request.kind.clone(), request.text.as_str()), (Kind::Secret, "tester@box's password:"));
        assert!(askpass.waiting() && askpass.arrived().is_empty());
        assert!(askpass.answer(&request.id, Some("two\nlines")).is_err());
        let secret = "correct horse %PATH% \"quoted\" \\ zażółć";
        askpass.answer(&request.id, Some(secret)).unwrap();
        assert_eq!(helper.join().unwrap().as_deref(), Some(secret));
        assert!(!askpass.waiting() && askpass.answer(&request.id, Some("again")).is_err());

        let helper = ask("", "ED25519 key fingerprint is SHA256:abc.\nAre you sure you want to continue connecting (yes/no/[fingerprint])? ");
        let request = wait_for(&askpass);
        assert_eq!(request.kind, Kind::Confirm);
        askpass.answer(&request.id, None).unwrap();
        assert_eq!(helper.join().unwrap(), None);

        let helper = ask("", "Verification code: ");
        wait_for(&askpass);
        askpass.close();
        assert_eq!(helper.join().unwrap(), None);
    }

    #[test]
    fn a_program_without_the_key_asks_nothing_and_after_the_run_nobody_answers() {
        let askpass = Askpass::new().unwrap();
        let real = address(&askpass);
        let stranger = real.split(' ').next().unwrap().to_string() + " not-the-key";
        assert_eq!(ask(&stranger, "", "Password: "), None);
        assert!(askpass.arrived().is_empty() && !askpass.waiting());
        assert!(!format!("{:?}", askpass.env()).contains("Password"));
        drop(askpass);
        assert_eq!(ask(&real, "", "Password: "), None);
    }
}
