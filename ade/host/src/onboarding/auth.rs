//! Signing in from the welcome page, as T3 Code's `ClaudeAuth`, `CodexCliAuth` and `AntigravityAuth` do
//! (`apps/server/src/provider/`): the agent's own CLI runs the sign-in and keeps the login. Rust holds the sign-in
//! page's link and opens it only when the user asks; a code the page shows goes to the CLI's input. Codes and keys
//! never reach a log, an error message or the page's state.

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use super::process;
use super::types::{AuthFlow, AuthInput, AuthInteraction, AuthMethod, AuthPhase, CredentialField};

pub const CLAUDE: &str = "claudeAgent";
pub const CODEX: &str = "codex";
pub const ANTIGRAVITY: &str = "antigravity";
const ANTIGRAVITY_METHODS: [(&str, &str); 1] = [("google", "Google account")];
/// The page Google sends an Antigravity sign-in to, which shows the code.
const ANTIGRAVITY_REDIRECT: &str = "https://antigravity.google/oauth-callback";
/// How long an Antigravity sign-in may take in all.
const ANTIGRAVITY_LIMIT: Duration = Duration::from_secs(300);
const CLAUDE_METHODS: [(&str, &str); 3] = [("claudeai", "Claude subscription"), ("console", "Anthropic Console"), ("sso", "Single sign-on")];
const CODEX_METHODS: [(&str, &str); 2] = [("chatgpt", "ChatGPT account"), ("apiKey", "API key")];
const STATUS_TIMEOUT: Duration = Duration::from_secs(30);
/// When Claude Code prints its link first, how long the link it hands the browser may take to follow.
const OPENED_URL_GRACE: Duration = Duration::from_secs(1);
const MAX_URL_LENGTH: usize = 16_384;
const MAX_CODE_LENGTH: usize = 4_096;
const MAX_STATUS_BYTES: u64 = 64 * 1024;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const CANCEL_TIMEOUT: Duration = Duration::from_secs(5);
const TICK: Duration = Duration::from_millis(100);
/// Ended sign-ins kept for the page to read.
const MAX_KEPT_FLOWS: usize = 16;

/// How a sign-in runs the agent's CLI: its program, the variables its account adds, and the user's home folder.
#[derive(Clone, Debug)]
pub struct Launch {
    pub program: String,
    /// The arguments of the provider's own sign-in command. Claude Code and Codex are started with others.
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub home: PathBuf,
}

/// The ways `provider` signs in on the welcome page; empty for one that signs in in a terminal.
pub fn methods(provider: &str) -> Vec<AuthMethod> {
    let methods: &[(&str, &str)] = match provider {
        CLAUDE => &CLAUDE_METHODS,
        CODEX => &CODEX_METHODS,
        ANTIGRAVITY => &ANTIGRAVITY_METHODS,
        _ => &[],
    };
    methods.iter().map(|(id, name)| AuthMethod { id: id.to_string(), name: name.to_string() }).collect()
}

fn agent_name(provider: &str) -> &'static str {
    match provider {
        CLAUDE => "Claude Code",
        ANTIGRAVITY => "Antigravity",
        _ => "Codex",
    }
}

/// The sign-ins the welcome page started.
#[derive(Default)]
pub struct Flows {
    flows: Mutex<Vec<Arc<Flow>>>,
    next: AtomicU64,
}

struct Flow {
    view: Mutex<AuthFlow>,
    cancelled: AtomicBool,
    /// A code or a key goes to the sign-in's thread here.
    given: Sender<Given>,
    submitted: AtomicBool,
}

/// What the user gave a waiting sign-in. No `Debug`: it holds a code or a key.
enum Given {
    Code(String),
    ApiKey(String),
}

fn ended(phase: AuthPhase) -> bool {
    matches!(phase, AuthPhase::Succeeded | AuthPhase::Failed | AuthPhase::Cancelled)
}

impl Flow {
    fn view(&self) -> AuthFlow {
        self.view.lock().unwrap().clone()
    }

    /// Changes the page's state unless the sign-in already ended: the first end wins.
    fn update(&self, change: impl FnOnce(&mut AuthFlow)) {
        let mut view = self.view.lock().unwrap();
        if !ended(view.phase) {
            change(&mut view);
        }
    }

    fn waiting(&self, interaction: AuthInteraction) {
        self.update(|view| {
            view.phase = AuthPhase::Waiting;
            view.interaction = Some(interaction);
        });
    }

    fn verifying(&self) {
        self.update(|view| view.phase = AuthPhase::Verifying);
    }

    fn end(&self, result: Result<(), String>) {
        self.update(|view| match result {
            Ok(()) => view.phase = AuthPhase::Succeeded,
            Err(message) => {
                view.phase = AuthPhase::Failed;
                view.message = message;
            }
        });
    }

    fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        self.update(|view| view.phase = AuthPhase::Cancelled);
    }

    fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }
}

impl Flows {
    /// Starts signing in to `provider` with `method` (its first one when None). A sign-in of the same provider that is
    /// still running stops first: one at a time, as T3 Code's switch of method does.
    #[cfg(all(test, unix))]
    pub fn start(&self, provider: &str, method: Option<&str>, launch: Launch) -> Result<AuthFlow, String> {
        self.start_checked(provider, method, launch, || Ok(()), || Ok(()))
    }

    /// `start`, where an Antigravity sign-in counts only once `check` says its account answers. `sending` runs just
    /// before agy gets the code: from then on it can keep the new sign-in, even when this one is cancelled.
    pub fn start_checked(
        &self,
        provider: &str,
        method: Option<&str>,
        launch: Launch,
        sending: impl FnMut() -> Result<(), String> + Send + 'static,
        check: impl FnOnce() -> Result<(), String> + Send + 'static,
    ) -> Result<AuthFlow, String> {
        let methods = methods(provider);
        let Some(first) = methods.first() else { return Err(format!("{provider} signs in from a terminal: use Open terminal.")) };
        let method = method.filter(|method| !method.is_empty()).unwrap_or(first.id.as_str()).to_string();
        if !methods.iter().any(|known| known.id == method) {
            return Err(format!("{} has no sign-in method {method}. Pick one of the ways shown.", agent_name(provider)));
        }
        let mut flows = self.flows.lock().unwrap();
        for flow in flows.iter().filter(|flow| flow.view.lock().unwrap().provider == provider) {
            flow.cancel();
        }
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_nanos());
        let id = format!("{provider}-{nanos:x}-{}", self.next.fetch_add(1, Ordering::SeqCst));
        let view = AuthFlow { id, provider: provider.to_string(), method: method.clone(), methods, phase: AuthPhase::Starting, interaction: None, message: String::new() };
        let (given, receiver) = mpsc::channel();
        let flow = Arc::new(Flow { view: Mutex::new(view.clone()), cancelled: AtomicBool::new(false), given, submitted: AtomicBool::new(false) });
        flows.push(flow.clone());
        while flows.len() > MAX_KEPT_FLOWS {
            let Some(at) = flows.iter().position(|flow| ended(flow.view.lock().unwrap().phase)) else { break };
            flows.remove(at);
        }
        let provider = provider.to_string();
        std::thread::spawn(move || {
            let result = match provider.as_str() {
                CLAUDE => claude(&flow, &launch, &method, &receiver),
                ANTIGRAVITY => antigravity(&flow, &launch, &receiver, sending, check),
                _ => codex(&flow, &launch, &method, &receiver),
            };
            flow.end(result);
        });
        Ok(view)
    }

    fn find(&self, id: &str) -> Option<Arc<Flow>> {
        self.flows.lock().unwrap().iter().find(|flow| flow.view.lock().unwrap().id == id).cloned()
    }

    pub fn state(&self, id: &str) -> Option<AuthFlow> {
        self.find(id).map(|flow| flow.view())
    }

    /// Opens the sign-in page with `opener`, the user's click being the reason. Only the link Rust holds opens.
    pub fn open(&self, id: &str, opener: &dyn Fn(&str) -> Result<(), String>) -> Result<AuthFlow, String> {
        let flow = self.find(id).ok_or("This sign-in is no longer running. Start it again.")?;
        let view = flow.view();
        let Some(AuthInteraction::Browser { url, .. }) = view.interaction.filter(|_| !ended(view.phase)) else {
            return Err("This sign-in has no page to open now. Start it again.".into());
        };
        opener(&url).map_err(|error| format!("Could not open the sign-in page ({error}). Copy the link and open it in your browser."))?;
        flow.update(|view| {
            if let Some(AuthInteraction::Browser { opened, .. }) = &mut view.interaction {
                *opened = true;
            }
        });
        Ok(flow.view())
    }

    /// Gives a waiting sign-in the code its page showed, or a key. What is wrong with it is said; nothing of it is kept.
    pub fn submit(&self, id: &str, input: AuthInput) -> Result<AuthFlow, String> {
        let flow = self.find(id).ok_or("This sign-in is no longer running. Start it again.")?;
        let view = flow.view();
        if view.phase != AuthPhase::Waiting {
            return Err("This sign-in is not waiting for that now. Start it again to retry.".into());
        }
        let given = match (&view.interaction, input) {
            (Some(AuthInteraction::Browser { accepts_code: true, url, .. }), AuthInput::Code { code }) => {
                if flow.submitted.load(Ordering::SeqCst) {
                    return Err("A code was already sent. Start sign-in again to retry.".into());
                }
                let code = code.trim();
                if view.provider == ANTIGRAVITY {
                    if !antigravity_code(url, code) {
                        return Err("Paste the code from the Antigravity page, or that page's full URL.".into());
                    }
                } else if code.is_empty() || code.len() > MAX_CODE_LENGTH || code.chars().any(char::is_whitespace) {
                    return Err("Paste the code that claude.ai shows, then try again.".into());
                }
                Given::Code(code.to_string())
            }
            (Some(AuthInteraction::Credentials { .. }), AuthInput::Credentials { values }) => {
                let key = values.iter().find(|value| value.name == "apiKey").map(|value| value.value.trim().to_string()).unwrap_or_default();
                if key.is_empty() {
                    return Err("Enter an OpenAI API key.".into());
                }
                Given::ApiKey(key)
            }
            _ => return Err("This sign-in does not take that. Start it again.".into()),
        };
        flow.submitted.store(true, Ordering::SeqCst);
        flow.given.send(given).map_err(|_| "This sign-in is no longer running. Start it again.")?;
        flow.verifying();
        Ok(flow.view())
    }

    /// Stops a sign-in. Whatever the agent's CLI saved before stays its own.
    pub fn cancel(&self, id: &str) -> Option<AuthFlow> {
        let flow = self.find(id)?;
        flow.cancel();
        Some(flow.view())
    }

    /// Stops every running sign-in: Agent is quitting.
    pub fn stop_all(&self) {
        for flow in self.flows.lock().unwrap().iter() {
            flow.cancel();
        }
    }
}

/// Stops `child` unless it already ended.
fn stop_running(child: &mut Child) {
    if matches!(child.try_wait(), Ok(None)) {
        process::stop(child);
    }
}

fn quote(path: &Path) -> String {
    format!("'{}'", path.to_string_lossy().replace('\'', "'\"'\"'"))
}

/// A folder open to the user alone, for one sign-in's helper and the link it records.
fn login_dir() -> std::io::Result<PathBuf> {
    // Its random name keeps two sign-ins started at the same moment apart.
    let mut builder = tempfile::Builder::new();
    builder.prefix("ade-claude-login-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    Ok(builder.tempdir()?.keep())
}

/// `claude auth login --<method>`: the CLI prints a link and hands it to `$BROWSER`, which is a helper that only
/// records it; when the sign-in page shows a code, the user pastes it and it goes to the CLI's input. Success is the
/// CLI's exit code and `claude auth status`.
fn claude(flow: &Flow, launch: &Launch, method: &str, given: &Receiver<Given>) -> Result<(), String> {
    let dir = login_dir().map_err(|_| "Could not prepare Claude Code sign-in. Nothing was changed; try again.".to_string())?;
    let result = claude_in(flow, launch, method, &dir, given);
    let _ = fs::remove_dir_all(&dir);
    result
}

fn claude_in(flow: &Flow, launch: &Launch, method: &str, dir: &Path, given: &Receiver<Given>) -> Result<(), String> {
    let captured = dir.join("url");
    let mut env = launch.env.clone();
    // Windows has no helper to stand in for the browser: there the CLI only prints its link.
    let capturing = cfg!(unix);
    if capturing {
        let helper = dir.join("browser");
        let partial = dir.join("url.partial");
        let script = format!("#!/bin/sh\nprintf '%s\\n' \"$@\" > {} && mv {} {}\n", quote(&partial), quote(&partial), quote(&captured));
        write_helper(&helper, &script).map_err(|_| "Could not prepare Claude Code sign-in. Nothing was changed; try again.".to_string())?;
        env.push(("BROWSER".into(), helper.to_string_lossy().into_owned()));
    } else {
        env.push(("BROWSER".into(), "true".into()));
    }
    let mut command = ade_core::agents::command(&launch.program);
    command.args(["auth", "login", &format!("--{method}")]).current_dir(dir).envs(env).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    let mut child =
        process::spawn(&mut command).map_err(|error| format!("Could not start Claude Code sign-in ({error}). Nothing was changed; check that Claude Code is installed, then start again."))?;
    let result = claude_child(flow, launch, &mut child, capturing, &captured, given);
    stop_running(&mut child);
    result
}

/// `agy acp --login`: it prints a Google link, reads the code the Antigravity page shows and keeps the sign-in in its
/// account's profile. Its first start unpacks the runtime, so the link can take a while.
fn antigravity(flow: &Flow, launch: &Launch, given: &Receiver<Given>, sending: impl FnMut() -> Result<(), String>, check: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    let mut command = ade_core::agents::command(&launch.program);
    // Without a display it only prints the link, instead of opening a browser by itself.
    command.args(&launch.args).current_dir(std::env::temp_dir()).envs(launch.env.iter().cloned()).env_remove("DISPLAY").env_remove("WAYLAND_DISPLAY");
    command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    let mut child = process::spawn(&mut command).map_err(|error| format!("Could not start Antigravity sign-in ({error}). Nothing was changed; start sign-in again."))?;
    let result = antigravity_child(flow, &mut child, given, sending);
    stop_running(&mut child);
    result?;
    if flow.cancelled() {
        return Ok(());
    }
    flow.verifying();
    check()
}

fn antigravity_child(flow: &Flow, child: &mut Child, given: &Receiver<Given>, mut sending: impl FnMut() -> Result<(), String>) -> Result<(), String> {
    let mut stdin = child.stdin.take();
    let (printed_sender, printed) = mpsc::channel::<String>();
    if let Some(stdout) = child.stdout.take() {
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).split(b'\n').map_while(Result::ok) {
                let line = process::plain_line(&String::from_utf8_lossy(&line)).trim().to_string();
                if line.starts_with("https://accounts.google.com/") {
                    let _ = printed_sender.send(line);
                }
            }
        });
    }
    let started = Instant::now();
    let mut shown = false;
    loop {
        if flow.cancelled() {
            return Ok(());
        }
        if !shown && let Ok(url) = printed.try_recv() {
            if !antigravity_url(&url) {
                return Err("Antigravity returned an invalid Google sign-in link.".into());
            }
            let host = host_of(&url).unwrap_or_default();
            flow.waiting(AuthInteraction::Browser { url, host, accepts_code: true, opened: false });
            shown = true;
        }
        if let Ok(Given::Code(code)) = given.try_recv()
            && let Some(input) = stdin.as_mut()
        {
            sending()?;
            let _ = input.write_all(format!("{code}\n").as_bytes()).and_then(|()| input.flush());
        }
        if let Ok(Some(status)) = child.try_wait() {
            return if status.success() { Ok(()) } else { Err("Antigravity could not finish Google sign-in. Start sign-in again.".into()) };
        }
        if started.elapsed() > ANTIGRAVITY_LIMIT {
            let message =
                if shown { "Google sign-in expired. Start sign-in again." } else { "Antigravity did not show a sign-in link. Check this machine's network connection, then start sign-in again." };
            return Err(message.into());
        }
        std::thread::sleep(TICK);
    }
}

/// Google's sign-in page for Antigravity, which ends on the page that shows a code.
fn antigravity_url(text: &str) -> bool {
    if text.len() > MAX_URL_LENGTH || text.contains('#') || text.chars().any(char::is_whitespace) || !text.starts_with("https://accounts.google.com/o/oauth2/auth?") {
        return false;
    }
    let Some(url) = Url::parse(text) else { return false };
    let one = |name: &str| url.query.split('&').filter(|pair| pair.split_once('=').is_some_and(|(key, _)| decode(key) == name)).count() == 1;
    let state = url.param("state").unwrap_or_default();
    ["state", "redirect_uri", "response_type"].into_iter().all(one)
        && url.param("response_type").as_deref() == Some("code")
        && url.param("redirect_uri").as_deref() == Some(ANTIGRAVITY_REDIRECT)
        && (1..=512).contains(&state.len())
        && !state.chars().any(char::is_whitespace)
}

/// What agy reads after its link: the code the Antigravity page shows, or that page's URL for this very sign-in.
fn antigravity_code(sign_in: &str, given: &str) -> bool {
    if (1..=2048).contains(&given.len()) && given.chars().all(|char| char.is_ascii_alphanumeric() || matches!(char, '_' | '.' | '/' | '~' | '-')) {
        return true;
    }
    if given.len() > MAX_URL_LENGTH || given.chars().any(char::is_whitespace) || !given.starts_with(&format!("{ANTIGRAVITY_REDIRECT}?")) {
        return false;
    }
    let (Some(page), Some(sign_in)) = (Url::parse(given), Url::parse(sign_in)) else { return false };
    page.param("state").is_some_and(|state| Some(state) == sign_in.param("state")) && page.param("code").is_some_and(|code| !code.is_empty())
}

fn write_helper(path: &Path, script: &str) -> std::io::Result<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o700);
    }
    options.open(path)?.write_all(script.as_bytes())
}

fn read_captured(captured: &Path) -> Option<String> {
    fs::read_to_string(captured).ok()?.lines().find_map(sign_in_url)
}

fn claude_child(flow: &Flow, launch: &Launch, child: &mut Child, capturing: bool, captured: &Path, given: &Receiver<Given>) -> Result<(), String> {
    let mut stdin = child.stdin.take();
    let (printed_sender, printed) = mpsc::channel::<String>();
    if let Some(stdout) = child.stdout.take() {
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).split(b'\n').map_while(Result::ok) {
                if let Some(url) = extract_url(&String::from_utf8_lossy(&line)) {
                    let _ = printed_sender.send(url);
                }
            }
        });
    }
    let mut first_printed: Option<(String, Instant)> = None;
    let (url, from_opened) = loop {
        if flow.cancelled() {
            return Ok(());
        }
        if capturing && let Some(url) = read_captured(captured) {
            break (url, true);
        }
        if first_printed.is_none()
            && let Ok(url) = printed.try_recv()
        {
            first_printed = Some((url, Instant::now()));
        }
        if let Some((url, at)) = &first_printed
            && (!capturing || at.elapsed() >= OPENED_URL_GRACE)
        {
            // A CLI that skips `$BROWSER` (headless, over SSH) still printed its link.
            break (url.clone(), false);
        }
        if matches!(child.try_wait(), Ok(Some(_))) {
            return Err("Claude Code stopped before it showed a sign-in link. Start sign-in again.".into());
        }
        std::thread::sleep(TICK);
    };
    // A link back to this machine finishes by itself; claude.ai's code page shows a code to paste here.
    let accepts_code = !from_opened || !loopback_redirect(&url);
    let host = host_of(&url).unwrap_or_default();
    flow.waiting(AuthInteraction::Browser { url, host, accepts_code, opened: false });
    let status = loop {
        if flow.cancelled() {
            return Ok(());
        }
        if let Ok(Given::Code(code)) = given.try_recv()
            && let Some(input) = stdin.as_mut()
        {
            let _ = input.write_all(format!("{code}\n").as_bytes()).and_then(|()| input.flush());
        }
        if let Ok(Some(status)) = child.try_wait() {
            break status;
        }
        std::thread::sleep(TICK);
    };
    drop(stdin);
    flow.verifying();
    if !status.success() {
        return Err("Claude Code could not finish sign-in. Start sign-in again.".into());
    }
    if !claude_signed_in(launch) {
        return Err("Claude Code did not report a signed-in account. Start sign-in again.".into());
    }
    Ok(())
}

/// `claude auth status --json` says `loggedIn: true`.
pub fn claude_signed_in(launch: &Launch) -> bool {
    let mut command = ade_core::agents::command(&launch.program);
    command.args(["auth", "status", "--json"]).current_dir(&launch.home).envs(launch.env.iter().cloned()).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    let Ok(mut child) = process::spawn(&mut command) else { return false };
    let stdout = child.stdout.take();
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(stdout) = stdout {
            let _ = stdout.take(MAX_STATUS_BYTES).read_to_end(&mut bytes);
        }
        bytes
    });
    let Some(status) = process::wait_for(&mut child, STATUS_TIMEOUT) else {
        process::stop(&mut child);
        return false;
    };
    let bytes = reader.join().unwrap_or_default();
    status.success() && serde_json::from_slice::<Value>(&bytes).ok().and_then(|status| status["loggedIn"].as_bool()) == Some(true)
}

/// The first Claude sign-in link in a line the CLI printed, colour codes and trailing punctuation left out.
pub fn extract_url(line: &str) -> Option<String> {
    let plain = process::plain_line(line);
    let mut rest = plain.as_str();
    while let Some(at) = rest.find("https://") {
        let token: &str = rest[at..].split(char::is_whitespace).next().unwrap_or("");
        let trimmed = token.trim_end_matches(['.', ',', ';', ':', '!', '?', ')', '>', ']', '"', '\'']);
        if let Some(url) = sign_in_url(trimmed) {
            return Some(url);
        }
        rest = &rest[at + "https://".len()..];
    }
    None
}

/// A link to Claude's or Anthropic's sign-in pages; anything else is ignored.
pub fn sign_in_url(text: &str) -> Option<String> {
    let text = text.trim();
    if text.len() > MAX_URL_LENGTH || text.chars().any(char::is_whitespace) {
        return None;
    }
    let url = Url::parse(text)?;
    let host = url.host.as_str();
    let ours = ["claude.ai", "claude.com", "anthropic.com"].iter().any(|domain| host == *domain || host.strip_suffix(domain).is_some_and(|start| start.ends_with('.')));
    (url.scheme == "https" && !url.userinfo && ours).then(|| text.to_string())
}

/// The sign-in page sends the browser back to a listener on this machine instead of showing a code.
pub fn loopback_redirect(url: &str) -> bool {
    let Some(redirect) = Url::parse(url).and_then(|url| url.param("redirect_uri")) else { return false };
    let Some(target) = Url::parse(&redirect) else { return false };
    let host = target.host.strip_suffix('.').unwrap_or(&target.host);
    target.scheme == "http" && !target.userinfo && target.port.as_deref() != Some("0") && matches!(host, "localhost" | "127.0.0.1" | "[::1]" | "::1")
}

/// The host a link names, for the page's "Open claude.ai".
pub fn host_of(url: &str) -> Option<String> {
    Url::parse(url).map(|url| url.host)
}

/// Just enough of a URL for the checks above.
struct Url {
    scheme: String,
    userinfo: bool,
    host: String,
    port: Option<String>,
    query: String,
}

impl Url {
    fn parse(text: &str) -> Option<Url> {
        let (scheme, rest) = text.split_once("://")?;
        if scheme.is_empty() || !scheme.chars().all(|char| char.is_ascii_alphanumeric() || matches!(char, '+' | '-' | '.')) {
            return None;
        }
        let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let authority = &rest[..end];
        let (userinfo, place) = match authority.rsplit_once('@') {
            Some((_, place)) => (true, place),
            None => (false, authority),
        };
        let (host, port) = if place.starts_with('[') {
            let close = place.find(']')?;
            (&place[..=close], place[close + 1..].strip_prefix(':'))
        } else {
            match place.rsplit_once(':') {
                Some((host, port)) => (host, Some(port)),
                None => (place, None),
            }
        };
        if host.is_empty() || port.is_some_and(|port| !port.chars().all(|char| char.is_ascii_digit())) {
            return None;
        }
        let after = &rest[end..];
        let query = after.split('#').next().unwrap_or("").split_once('?').map_or("", |(_, query)| query);
        Some(Url { scheme: scheme.to_ascii_lowercase(), userinfo, host: host.to_ascii_lowercase(), port: port.filter(|port| !port.is_empty()).map(str::to_string), query: query.to_string() })
    }

    /// A query parameter, decoded as a form value.
    fn param(&self, name: &str) -> Option<String> {
        self.query.split('&').filter_map(|pair| pair.split_once('=')).find(|(key, _)| decode(key) == name).map(|(_, value)| decode(value))
    }
}

fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'+' => out.push(b' '),
            b'%' if at + 2 < bytes.len() => match u8::from_str_radix(std::str::from_utf8(&bytes[at + 1..at + 3]).unwrap_or("zz"), 16) {
                Ok(byte) => {
                    out.push(byte);
                    at += 2;
                }
                Err(_) => out.push(b'%'),
            },
            byte => out.push(byte),
        }
        at += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Requests sent and not yet answered, by id: their answer goes to the sender.
type Pending = Arc<Mutex<std::collections::HashMap<u64, Sender<Result<Value, String>>>>>;

/// A JSON-RPC connection to `codex app-server` over its stdio, one JSON object a line.
struct Rpc {
    stdin: Arc<Mutex<ChildStdin>>,
    next: AtomicU64,
    pending: Pending,
    notifications: Receiver<Value>,
    closed: Arc<AtomicBool>,
}

impl Rpc {
    fn new(stdin: ChildStdin, stdout: ChildStdout) -> Rpc {
        let stdin = Arc::new(Mutex::new(stdin));
        let pending: Pending = Arc::default();
        let closed = Arc::new(AtomicBool::new(false));
        let (notify, notifications) = mpsc::channel();
        let (answer, waiting, gone) = (stdin.clone(), pending.clone(), closed.clone());
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).split(b'\n').map_while(Result::ok) {
                let Ok(message) = serde_json::from_slice::<Value>(&line) else { continue };
                if message["method"].is_string() {
                    if message.get("id").is_some_and(|id| !id.is_null()) {
                        // A request of the server's: the sign-in answers none.
                        let reply = json!({"jsonrpc": "2.0", "id": message["id"], "error": {"code": -32601, "message": "Agent's sign-in does not answer this request."}});
                        let _ = write_line(&answer, &reply);
                    } else {
                        let _ = notify.send(message);
                    }
                } else if let Some(id) = message["id"].as_u64()
                    && let Some(sender) = waiting.lock().unwrap().remove(&id)
                {
                    let result = match message.get("error").filter(|error| !error.is_null()) {
                        Some(error) => Err(error["message"].as_str().unwrap_or("Codex answered with an error.").to_string()),
                        None => Ok(message["result"].clone()),
                    };
                    let _ = sender.send(result);
                }
            }
            gone.store(true, Ordering::SeqCst);
            waiting.lock().unwrap().clear();
        });
        Rpc { stdin, next: AtomicU64::new(0), pending, notifications, closed }
    }

    fn request(&self, method: &str, params: Value, timeout: Duration) -> Result<Value, String> {
        let id = self.next.fetch_add(1, Ordering::SeqCst) + 1;
        let (sender, receiver) = mpsc::channel();
        self.pending.lock().unwrap().insert(id, sender);
        if self.closed.load(Ordering::SeqCst) || write_line(&self.stdin, &json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})).is_err() {
            self.pending.lock().unwrap().remove(&id);
            return Err("Codex stopped.".into());
        }
        match receiver.recv_timeout(timeout) {
            Ok(result) => result,
            Err(RecvTimeoutError::Timeout) => {
                self.pending.lock().unwrap().remove(&id);
                Err("Codex did not answer in time.".into())
            }
            Err(RecvTimeoutError::Disconnected) => Err("Codex stopped.".into()),
        }
    }

    fn notify(&self, method: &str, params: Value) -> Result<(), String> {
        write_line(&self.stdin, &json!({"jsonrpc": "2.0", "method": method, "params": params}))
    }
}

fn write_line(stdin: &Mutex<ChildStdin>, message: &Value) -> Result<(), String> {
    let mut line = serde_json::to_vec(message).map_err(|error| error.to_string())?;
    line.push(b'\n');
    let mut stdin = stdin.lock().unwrap();
    stdin.write_all(&line).and_then(|()| stdin.flush()).map_err(|_| "Codex stopped.".to_string())
}

/// A short-lived `codex app-server` of the sign-in's own drives `account/login/*`, so Codex keeps owning its login.
fn codex(flow: &Flow, launch: &Launch, method: &str, given: &Receiver<Given>) -> Result<(), String> {
    let mut command = ade_core::agents::command(&launch.program);
    command.arg("app-server").current_dir(&launch.home).envs(launch.env.iter().cloned()).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    let mut child = process::spawn(&mut command).map_err(|error| {
        let message = if error.kind() == std::io::ErrorKind::NotFound { "Codex is not installed. Install Codex, then sign in." } else { "Could not start Codex. Try again." };
        message.to_string()
    })?;
    let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        stop_running(&mut child);
        return Err("Could not start Codex. Try again.".into());
    };
    let rpc = Rpc::new(stdin, stdout);
    let result = codex_in(flow, &rpc, method, given);
    drop(rpc);
    stop_running(&mut child);
    result
}

fn codex_in(flow: &Flow, rpc: &Rpc, method: &str, given: &Receiver<Given>) -> Result<(), String> {
    let hello = json!({"clientInfo": {"name": "ade", "title": "Agent", "version": env!("CARGO_PKG_VERSION")}, "capabilities": {"experimentalApi": true}});
    rpc.request("initialize", hello, REQUEST_TIMEOUT).map_err(|_| "Could not start Codex. Try again.".to_string())?;
    rpc.notify("initialized", Value::Null).map_err(|_| "Could not start Codex. Try again.".to_string())?;
    if method == "apiKey" { codex_api_key(flow, rpc, given) } else { codex_chatgpt(flow, rpc) }
}

/// Codex's words when the OpenAI auth server refuses device-code sign-in for the account.
fn login_failure(message: Option<&str>) -> String {
    let lower = message.unwrap_or("").to_lowercase();
    if lower.contains("device code login is not enabled") || lower.contains("device code request failed with status 403") || lower.contains("device code request failed with status 404") {
        "ChatGPT refused device code sign-in. Turn on device code sign-in for Codex in ChatGPT security settings, or use an API key.".into()
    } else {
        "Codex could not finish ChatGPT sign-in. Start again.".into()
    }
}

fn codex_chatgpt(flow: &Flow, rpc: &Rpc) -> Result<(), String> {
    // The callback is a port on this machine, which the window shares: the browser flow, never a device code.
    let started = rpc.request("account/login/start", json!({"type": "chatgpt"}), REQUEST_TIMEOUT).map_err(|error| login_failure(Some(&error)))?;
    if started["type"] != "chatgpt" {
        return Err("Codex returned an unexpected sign-in response. Start again.".into());
    }
    let login = started["loginId"].as_str().unwrap_or_default().to_string();
    let url = started["authUrl"].as_str().unwrap_or_default().to_string();
    let lower = url.to_ascii_lowercase();
    if !(lower.starts_with("https://") || lower.starts_with("http://")) || url.len() > MAX_URL_LENGTH {
        return Err("Codex returned an invalid sign-in link. Start again.".into());
    }
    let host = host_of(&url).unwrap_or_default();
    flow.waiting(AuthInteraction::Browser { url, host, accepts_code: false, opened: false });
    loop {
        if flow.cancelled() {
            let _ = rpc.request("account/login/cancel", json!({"loginId": login}), CANCEL_TIMEOUT);
            return Ok(());
        }
        match rpc.notifications.recv_timeout(TICK) {
            Ok(note) if note["method"] == "account/login/completed" && note["params"]["loginId"].as_str() == Some(login.as_str()) => {
                if note["params"]["success"].as_bool() != Some(true) {
                    return Err(login_failure(note["params"]["error"].as_str()));
                }
                break;
            }
            Ok(_) | Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Err("Codex stopped before sign-in finished. Start again.".into()),
        }
    }
    codex_confirm(flow, rpc)
}

fn codex_api_key(flow: &Flow, rpc: &Rpc, given: &Receiver<Given>) -> Result<(), String> {
    flow.waiting(AuthInteraction::Credentials { fields: vec![CredentialField { name: "apiKey".into(), label: "OpenAI API key".into(), secret: true }] });
    let key = loop {
        if flow.cancelled() {
            return Ok(());
        }
        match given.recv_timeout(TICK) {
            Ok(Given::ApiKey(key)) => break key,
            Ok(Given::Code(_)) | Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        }
        if rpc.closed.load(Ordering::SeqCst) {
            return Err("Codex stopped before sign-in finished. Start again.".into());
        }
    };
    // The key is in the request, so nothing of Codex's answer is kept on this failure.
    rpc.request("account/login/start", json!({"type": "apiKey", "apiKey": key}), REQUEST_TIMEOUT).map_err(|_| "Codex did not accept the API key. Check the key, then start again.".to_string())?;
    codex_confirm(flow, rpc)
}

fn codex_confirm(flow: &Flow, rpc: &Rpc) -> Result<(), String> {
    flow.verifying();
    let read = rpc.request("account/read", json!({"refreshToken": false}), REQUEST_TIMEOUT).map_err(|_| "Codex could not confirm the sign-in. Try again.".to_string())?;
    if read["account"].is_null() {
        return Err("Codex did not report a signed-in account. Start again.".into());
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::super::scan::tests::Scratch;
    use super::super::types::CredentialValue;
    use super::*;

    fn fake(scratch: &Scratch, name: &str, script: &str) -> Launch {
        let path = scratch.write(name, &format!("#!/bin/sh\n{script}"));
        std::process::Command::new("chmod").args(["755", &path.to_string_lossy()]).status().unwrap();
        Launch { program: path.to_string_lossy().into_owned(), args: Vec::new(), env: vec![("ADE_TEST_DIR".into(), scratch.0.to_string_lossy().into_owned())], home: scratch.0.clone() }
    }

    fn until(flows: &Flows, id: &str, done: impl Fn(&AuthFlow) -> bool) -> AuthFlow {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let view = flows.state(id).unwrap();
            if done(&view) || Instant::now() > deadline {
                return view;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn each_sign_in_has_a_folder_of_its_own_that_only_the_user_opens() {
        let dirs: Vec<_> = std::thread::scope(|scope| {
            let started: Vec<_> = (0..16).map(|_| scope.spawn(|| login_dir().unwrap())).collect();
            started.into_iter().map(|one| one.join().unwrap()).collect()
        });
        #[cfg(unix)]
        let modes: Vec<_> = dirs.iter().map(|dir| std::os::unix::fs::PermissionsExt::mode(&fs::metadata(dir).unwrap().permissions()) & 0o777).collect();
        for dir in &dirs {
            fs::remove_dir(dir).unwrap();
        }
        assert_eq!(dirs.iter().collect::<std::collections::HashSet<_>>().len(), dirs.len());
        #[cfg(unix)]
        assert!(modes.iter().all(|mode| *mode == 0o700), "{modes:?}");
    }

    const CODE_PAGE: &str = "https://claude.ai/oauth/authorize?code=true&redirect_uri=https%3A%2F%2Fconsole.anthropic.com%2Foauth%2Fcode%2Fcallback&state=s";

    /// A Claude Code that opens its link through `$BROWSER`, prints it, waits for a code and signs in on `good`.
    fn claude_cli(scratch: &Scratch, url: &str) -> Launch {
        let script = format!(
            r#"case "$1 $2" in
"auth login") "$BROWSER" '{url}'; printf 'Browser did not open? Visit: \033[4m{url}\033[0m.\n'; read code; [ "$code" = good ] && touch "$ADE_TEST_DIR/in" && exit 0; exit 1 ;;
"auth status") [ -f "$ADE_TEST_DIR/in" ] && echo '{{"loggedIn": true}}' || echo '{{"loggedIn": false}}' ;;
esac
"#
        );
        fake(scratch, "claude", &script)
    }

    #[test]
    fn claude_signs_in_with_the_code_its_page_shows() {
        let scratch = Scratch::new("auth-claude");
        let flows = Flows::default();
        let started = flows.start(CLAUDE, None, claude_cli(&scratch, CODE_PAGE)).unwrap();
        assert_eq!((started.method.as_str(), started.methods.len()), ("claudeai", 3));
        let waiting = until(&flows, &started.id, |view| view.phase != AuthPhase::Starting);
        assert_eq!(waiting.interaction, Some(AuthInteraction::Browser { url: CODE_PAGE.into(), host: "claude.ai".into(), accepts_code: true, opened: false }));
        let opened = std::cell::RefCell::new(Vec::new());
        flows
            .open(&started.id, &|url| {
                opened.borrow_mut().push(url.to_string());
                Ok(())
            })
            .unwrap();
        assert_eq!(opened.borrow().as_slice(), [CODE_PAGE.to_string()], "the link opens once, on request");
        assert!(flows.submit(&started.id, AuthInput::Code { code: "two words".into() }).unwrap_err().contains("Paste the code"));
        flows.submit(&started.id, AuthInput::Code { code: " good ".into() }).unwrap();
        assert!(flows.submit(&started.id, AuthInput::Code { code: "again".into() }).is_err());
        let done = until(&flows, &started.id, |view| ended(view.phase));
        assert_eq!((done.phase, done.message.as_str()), (AuthPhase::Succeeded, ""));
    }

    #[test]
    fn a_wrong_code_fails_and_says_how_to_go_on() {
        let scratch = Scratch::new("auth-claude-wrong");
        let flows = Flows::default();
        let started = flows.start(CLAUDE, Some("console"), claude_cli(&scratch, CODE_PAGE)).unwrap();
        until(&flows, &started.id, |view| view.phase == AuthPhase::Waiting);
        flows.submit(&started.id, AuthInput::Code { code: "bad".into() }).unwrap();
        let done = until(&flows, &started.id, |view| ended(view.phase));
        assert_eq!((done.phase, done.message.as_str()), (AuthPhase::Failed, "Claude Code could not finish sign-in. Start sign-in again."));
    }

    #[test]
    fn a_link_back_to_this_machine_takes_no_code() {
        let scratch = Scratch::new("auth-claude-loopback");
        let url = "https://claude.ai/oauth/authorize?redirect_uri=http%3A%2F%2Flocalhost%3A54545%2Fcallback";
        let flows = Flows::default();
        let started = flows.start(CLAUDE, None, claude_cli(&scratch, url)).unwrap();
        let waiting = until(&flows, &started.id, |view| view.phase != AuthPhase::Starting);
        assert!(matches!(waiting.interaction, Some(AuthInteraction::Browser { accepts_code: false, .. })), "{waiting:?}");
        assert!(flows.submit(&started.id, AuthInput::Code { code: "good".into() }).is_err());
        let stopped = flows.cancel(&started.id).unwrap();
        assert_eq!(stopped.phase, AuthPhase::Cancelled);
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(flows.state(&started.id).unwrap().phase, AuthPhase::Cancelled, "the CLI's end after a stop changes nothing");
    }

    #[test]
    fn a_cli_that_ends_before_a_link_fails() {
        let scratch = Scratch::new("auth-claude-early");
        let flows = Flows::default();
        let started = flows.start(CLAUDE, None, fake(&scratch, "claude", "echo 'not logged in' >&2; exit 1\n")).unwrap();
        let done = until(&flows, &started.id, |view| ended(view.phase));
        assert_eq!(done.message, "Claude Code stopped before it showed a sign-in link. Start sign-in again.");
        assert!(flows.start(CLAUDE, Some("password"), fake(&scratch, "claude2", "exit 0\n")).is_err());
        assert!(flows.start("kiro", None, fake(&scratch, "kiro", "exit 0\n")).unwrap_err().contains("terminal"));
    }

    const GOOGLE: &str = "https://accounts.google.com/o/oauth2/auth?response_type=code&state=S1&redirect_uri=https%3A%2F%2Fantigravity.google%2Foauth-callback";

    #[test]
    fn antigravity_takes_the_code_of_its_page_and_then_checks_the_account() {
        let scratch = Scratch::new("auth-antigravity");
        let script = format!("echo 'Open this link:'; echo '  {GOOGLE}'; read code; [ \"$code\" = good/code ]\n");
        let flows = Flows::default();
        let run = |code: &str, answer: Result<(), String>| {
            let started = flows.start_checked(ANTIGRAVITY, None, fake(&scratch, "agy", &script), || Ok(()), move || answer).unwrap();
            let waiting = until(&flows, &started.id, |view| view.phase != AuthPhase::Starting);
            assert!(matches!(&waiting.interaction, Some(AuthInteraction::Browser { host, accepts_code: true, .. }) if host == "accounts.google.com"), "{waiting:?}");
            assert!(flows.submit(&started.id, AuthInput::Code { code: "two words".into() }).unwrap_err().contains("Antigravity page"));
            flows.submit(&started.id, AuthInput::Code { code: code.into() }).unwrap();
            let done = until(&flows, &started.id, |view| ended(view.phase));
            (done.phase, done.message)
        };
        assert_eq!(run("good/code", Ok(())), (AuthPhase::Succeeded, String::new()));
        assert_eq!(run("good/code", Err("No models.".into())), (AuthPhase::Failed, "No models.".into()));
        assert_eq!(run("bad", Ok(())).1, "Antigravity could not finish Google sign-in. Start sign-in again.");
    }

    #[test]
    fn a_sign_in_cancelled_after_its_code_was_told_of_before_antigravity_could_keep_it() {
        let scratch = Scratch::new("auth-antigravity-cancel");
        let (told, kept) = (scratch.0.join("told"), scratch.0.join("kept"));
        // agy keeps the sign-in only when it was told of first, then hangs until it is stopped.
        let script = format!("echo '{GOOGLE}'; read code; [ -e {} ] && : > {}; exec sleep 30\n", quote(&told), quote(&kept));
        let flows = Flows::default();
        let mark = told.clone();
        let sending = move || fs::write(&mark, "").map_err(|error| error.to_string());
        let started = flows.start_checked(ANTIGRAVITY, None, fake(&scratch, "agy", &script), sending, || Err("checked".into())).unwrap();
        until(&flows, &started.id, |view| view.phase != AuthPhase::Starting);
        assert!(!told.exists(), "a sign-in cancelled before its code changes nothing");
        flows.submit(&started.id, AuthInput::Code { code: "good/code".into() }).unwrap();
        until(&flows, &started.id, |_| kept.exists());
        flows.cancel(&started.id);
        assert_eq!(until(&flows, &started.id, |view| ended(view.phase)).phase, AuthPhase::Cancelled);
        assert!(told.exists() && kept.exists());
    }

    #[test]
    fn only_googles_page_for_antigravity_and_its_own_answer_count() {
        assert!(antigravity_url(GOOGLE));
        for bad in [GOOGLE.replace("accounts.google.com", "evil.test"), GOOGLE.replace("antigravity.google", "evil.test"), format!("{GOOGLE}&state=S2"), GOOGLE.replace("state=S1", "state=")] {
            assert!(!antigravity_url(&bad), "{bad}");
        }
        assert!(antigravity_code(GOOGLE, "4/0Ab_c-d"));
        assert!(antigravity_code(GOOGLE, "https://antigravity.google/oauth-callback?state=S1&code=4%2F0A"));
        assert!(!antigravity_code(GOOGLE, "https://antigravity.google/oauth-callback?state=S2&code=4%2F0A"));
        assert!(!antigravity_code(GOOGLE, "https://evil.test/oauth-callback?state=S1&code=4"));
        assert!(!antigravity_code(GOOGLE, ""));
    }

    #[test]
    fn only_claude_and_anthropic_links_count() {
        assert_eq!(extract_url("\u{1b}[1mOpen https://claude.ai/oauth?x=1.\u{1b}[0m"), Some("https://claude.ai/oauth?x=1".into()));
        assert_eq!(extract_url("see https://evil.test/claude.ai then https://console.anthropic.com/a"), Some("https://console.anthropic.com/a".into()));
        assert_eq!(sign_in_url("https://user@claude.ai/x"), None);
        assert_eq!(sign_in_url("http://claude.ai/x"), None);
        assert_eq!(sign_in_url("https://notclaude.ai/x"), None);
        assert!(loopback_redirect("https://claude.ai/a?redirect_uri=http://127.0.0.1:4000/cb"));
        assert!(!loopback_redirect("https://claude.ai/a?redirect_uri=http://localhost:0/cb"));
        assert!(!loopback_redirect("https://claude.ai/a?redirect_uri=https%3A%2F%2Fconsole.anthropic.com%2Fcb"));
    }

    /// A Codex app-server that answers the sign-in requests; `login` is the answer to `account/login/start`.
    /// Its marks are written before its answers: Agent stops the app-server as soon as the last answer arrives.
    fn codex_server(scratch: &Scratch, login: &str, completed: &str) -> Launch {
        let script = format!(
            r#"while read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
  case "$line" in
    *'"method":"initialize"'*) echo "{{\"id\":$id,\"result\":{{\"userAgent\":\"codex/1\"}}}}" ;;
    *'"method":"account/login/start"'*'"type":"apiKey"'*) touch "$ADE_TEST_DIR/in"; echo "{{\"id\":$id,\"result\":{{\"type\":\"apiKey\"}}}}" ;;
    *'"method":"account/login/start"'*) echo "{{\"id\":$id,{login}}}"; (sleep 0.3; touch "$ADE_TEST_DIR/in"; echo '{completed}') & ;;
    *'"method":"account/login/cancel"'*) touch "$ADE_TEST_DIR/cancelled"; echo "{{\"id\":$id,\"result\":{{}}}}" ;;
    *'"method":"account/read"'*) if [ -f "$ADE_TEST_DIR/in" ]; then echo "{{\"id\":$id,\"result\":{{\"account\":{{\"type\":\"chatgpt\"}}}}}}"; else echo "{{\"id\":$id,\"result\":{{\"account\":null}}}}"; fi ;;
  esac
done
"#
        );
        fake(scratch, "codex", &script)
    }

    const CHATGPT: &str = r#"\"result\":{\"type\":\"chatgpt\",\"loginId\":\"L1\",\"authUrl\":\"https://auth.openai.com/oauth/authorize?x=1\"}"#;

    #[test]
    fn codex_signs_in_through_its_app_server() {
        let scratch = Scratch::new("auth-codex");
        let flows = Flows::default();
        let started = flows.start(CODEX, None, codex_server(&scratch, CHATGPT, r#"{"method":"account/login/completed","params":{"loginId":"L1","success":true}}"#)).unwrap();
        let done = until(&flows, &started.id, |view| ended(view.phase));
        assert_eq!(done.phase, AuthPhase::Succeeded, "{done:?}");
        assert_eq!(done.interaction, Some(AuthInteraction::Browser { url: "https://auth.openai.com/oauth/authorize?x=1".into(), host: "auth.openai.com".into(), accepts_code: false, opened: false }));
    }

    #[test]
    fn codex_says_when_chatgpt_refuses_device_codes_and_takes_an_api_key() {
        let scratch = Scratch::new("auth-codex-key");
        let flows = Flows::default();
        let refused = r#"\"error\":{\"code\":-32000,\"message\":\"Device code login is not enabled for this workspace\"}"#;
        let started = flows.start(CODEX, None, codex_server(&scratch, refused, "")).unwrap();
        let done = until(&flows, &started.id, |view| ended(view.phase));
        assert!(done.message.starts_with("ChatGPT refused device code sign-in."), "{}", done.message);
        let keyed = flows.start(CODEX, Some("apiKey"), codex_server(&scratch, CHATGPT, "")).unwrap();
        let waiting = until(&flows, &keyed.id, |view| view.phase == AuthPhase::Waiting);
        assert!(matches!(&waiting.interaction, Some(AuthInteraction::Credentials { fields }) if fields[0].secret && fields[0].name == "apiKey"));
        assert_eq!(flows.submit(&keyed.id, AuthInput::Credentials { values: vec![] }).unwrap_err(), "Enter an OpenAI API key.");
        flows.submit(&keyed.id, AuthInput::Credentials { values: vec![CredentialValue { name: "apiKey".into(), value: "sk-test".into() }] }).unwrap();
        let done = until(&flows, &keyed.id, |view| ended(view.phase));
        assert_eq!(done.phase, AuthPhase::Succeeded, "{done:?}");
        assert!(!format!("{done:?}").contains("sk-test"), "the key is nowhere in the state");
    }

    #[test]
    fn cancelling_a_codex_sign_in_cancels_its_login() {
        let scratch = Scratch::new("auth-codex-cancel");
        let flows = Flows::default();
        let started = flows.start(CODEX, None, codex_server(&scratch, CHATGPT, r#"{"method":"other"}"#)).unwrap();
        until(&flows, &started.id, |view| view.phase == AuthPhase::Waiting);
        flows.cancel(&started.id);
        let deadline = Instant::now() + Duration::from_secs(5);
        while !scratch.0.join("cancelled").exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(scratch.0.join("cancelled").exists(), "account/login/cancel reached Codex");
        assert_eq!(flows.state(&started.id).unwrap().phase, AuthPhase::Cancelled);
    }
}
