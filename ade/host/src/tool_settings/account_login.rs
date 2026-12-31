//! Signs a subscription in without a terminal: `agent --login-stdio` owns the codes and the tokens, and the window shows
//! the page to open. Never log what goes over the pipe.
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, Stdio};
use std::sync::Mutex;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::json;

/// The page to sign in on, and the code to type there when the provider gives one.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize, specta::Type)]
pub struct AccountLoginPage {
    url: String,
    code: Option<String>,
}

struct Pending {
    id: String,
    /// Empty until the CLI names the page.
    url: String,
    child: Child,
}

impl Drop for Pending {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// One sign-in at a time, since ChatGPT's browser returns to a fixed port: a new one ends the last.
static PENDING: Mutex<Option<Pending>> = Mutex::new(None);
const STOPPED: &str = "The sign-in ended. Start again.";

fn read_page(line: &str) -> Option<AccountLoginPage> {
    serde_json::from_str(line).ok().filter(|page: &AccountLoginPage| page.url.starts_with("https://"))
}

fn failure(child: &mut Child) -> String {
    let mut said = String::new();
    if let Some(stderr) = child.stderr.as_mut() {
        let _ = stderr.read_to_string(&mut said);
    }
    let said = said.lines().next().unwrap_or_default().trim_start_matches("error: ");
    if said.is_empty() || said.starts_with("Unknown option") {
        return "The installed Agent CLI cannot sign in from this window yet. Update it.".into();
    }
    ade_core::log::redact(said).replace(" Start /login again.", " Start again.")
}

/// Runs `child` as the sign-in `id` and waits for the page it names. `cancel` ends the wait.
fn start(id: &str, mut child: Child, asked: &serde_json::Value) -> Result<AccountLoginPage, String> {
    let stdout = child.stdout.take().expect("piped");
    // A CLI that refuses its flag is gone before this is written; its error is read below.
    let _ = writeln!(child.stdin.as_mut().expect("piped"), "{asked}");
    *PENDING.lock().unwrap() = Some(Pending { id: id.into(), url: String::new(), child });
    let mut line = String::new();
    let _ = BufReader::new(stdout).read_line(&mut line);
    let Some(page) = read_page(&line) else {
        let mut job = take(id)?;
        let _ = job.child.kill();
        return Err(failure(&mut job.child));
    };
    PENDING.lock().unwrap().as_mut().filter(|job| job.id == id).ok_or(STOPPED)?.url = page.url.clone();
    Ok(page)
}

fn take(id: &str) -> Result<Pending, String> {
    PENDING.lock().unwrap().take_if(|job| job.id == id).ok_or_else(|| STOPPED.into())
}

/// Gives the CLI what the user pasted. Its stdin stays open, since closing it cancels the sign-in.
fn paste(id: &str, text: &str) -> Result<(), String> {
    let mut pending = PENDING.lock().unwrap();
    let job = pending.as_mut().filter(|job| job.id == id).ok_or(STOPPED)?;
    writeln!(job.child.stdin.as_mut().expect("piped"), "{}", text.trim()).map_err(|_| STOPPED.into())
}

fn finish(id: &str) -> Result<(), String> {
    loop {
        {
            let mut pending = PENDING.lock().unwrap();
            let job = pending.as_mut().filter(|job| job.id == id).ok_or(STOPPED)?;
            if let Some(status) = job.child.try_wait().map_err(|error| error.to_string())? {
                let outcome = if status.success() { Ok(()) } else { Err(failure(&mut job.child)) };
                pending.take();
                return outcome;
            }
        }
        std::thread::sleep(Duration::from_millis(150));
    }
}

type Store = Mutex<ade_core::store::Store>;

/// The account to sign in; `replace` signs a saved one in again. `method` and `host` are what the CLI knows them as.
#[derive(Deserialize, Serialize)]
pub struct AccountLogin {
    provider: String,
    name: String,
    replace: bool,
    method: Option<String>,
    host: Option<String>,
}

/// Starts the sign-in `id`.
#[tauri::command]
pub async fn account_login_start(store: crate::shell::State<'_, Store>, id: String, login: AccountLogin) -> Result<AccountLoginPage, String> {
    super::accounts_unlocked(&store)?;
    super::blocking("The sign-in", move || {
        if !super::device_accounts::public(&login.name) {
            return Err("Enter an account name.".into());
        }
        let child = ade_core::agents::attach::isolated("agent")
            .arg("--login-stdio")
            .current_dir(super::home()?)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| format!("Cannot start agent: {error}"))?;
        start(&id, child, &json!(login))
    })
    .await
}

/// Opens the page of the sign-in `id`. The window names no address, so it can open no other.
#[tauri::command]
pub fn account_login_open(id: String) -> Result<(), String> {
    let url = PENDING.lock().unwrap().as_ref().filter(|job| job.id == id && !job.url.is_empty()).ok_or(STOPPED)?.url.clone();
    crate::onboarding::open_url(&url)
}

/// Waits until the account is saved.
#[tauri::command]
pub async fn account_login_finish(id: String) -> Result<(), String> {
    super::blocking("The sign-in", move || finish(&id)).await
}

/// Takes the code Claude's page showed, or the localhost address ChatGPT's page could not load.
#[tauri::command]
pub fn account_login_paste(id: String, text: String) -> Result<(), String> {
    paste(&id, &text)
}

#[tauri::command]
pub fn account_login_cancel(id: String) {
    let _ = take(&id);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_web_page_is_opened() {
        assert_eq!(
            read_page(r#"{"url":"https://github.com/login/device","code":"AB12-CD34"}"#),
            Some(AccountLoginPage { url: "https://github.com/login/device".into(), code: Some("AB12-CD34".into()) })
        );
        assert_eq!(read_page(r#"{"url":"file:///etc/passwd","code":null}"#), None);
        assert_eq!(read_page(""), None);
    }

    #[cfg(unix)]
    fn cli(script: &str) -> Child {
        std::process::Command::new("sh").args(["-c", script]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap()
    }

    // One test, since every sign-in shares PENDING.
    #[cfg(unix)]
    #[test]
    fn a_sign_in_shows_its_page_takes_a_code_and_ends_when_cancelled() {
        const PAGE: &str = r#"read asked; echo '{"url":"https://example.com","code":null}';"#;
        let asked = json!({"provider": "anthropic"});
        assert_eq!(start("a", cli(&format!("{PAGE} read code; test \"$code\" = a#b")), &asked).unwrap().url, "https://example.com");
        let waits = std::thread::spawn(|| finish("a"));
        paste("a", " a#b ").unwrap();
        assert_eq!(waits.join().unwrap(), Ok(()));
        assert_eq!(paste("a", "a#b"), Err(STOPPED.into()));

        start("b", cli(&format!("{PAGE} echo 'error: OAuth state mismatch. Start /login again.' >&2; exit 1")), &asked).unwrap();
        assert_eq!(finish("b"), Err("OAuth state mismatch. Start again.".into()));

        assert_eq!(start("c", cli("echo 'error: An account named work already exists.' >&2; exit 1"), &asked), Err("An account named work already exists.".into()));
        assert!(start("d", cli("echo 'Unknown option --login-stdio.' >&2; exit 2"), &asked).unwrap_err().contains("Update it"));

        start("e", cli(&format!("{PAGE} exec sleep 60")), &asked).unwrap();
        assert_eq!(finish("another"), Err(STOPPED.into()));
        let waits = std::thread::spawn(|| finish("e"));
        take("e").unwrap();
        assert_eq!(waits.join().unwrap(), Err(STOPPED.into()));
    }
}
