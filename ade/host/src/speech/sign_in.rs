//! "Sign in with OpenRouter": OAuth with PKCE, which ends with an API key made for this app. OpenRouter comes back to
//! an address only this computer reaches (`http://localhost:<port>`), or shows a code to paste when it cannot. The
//! verifier stays in this process, the key goes straight to the keychain (keys.rs), and one sign-in is open at a
//! time: a new one replaces the one before it.
//!
//! The requests follow T3 Code's apps/server/src/speech/OpenRouterSignIn.ts at
//! 3f4e5a218213c8885d9fe10f2c4478829385e5fc (Copyright 2026 T3 Tools Inc., MIT).

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::Engine as _;
use ring::rand::SecureRandom as _;
use serde::Serialize;
use serde_json::{Value, json};

use super::cloud::{Body, Client, Provider, Request, is_key};

const AUTHORIZE: &str = "https://openrouter.ai/auth";
const CALLBACK: &str = "/voice/openrouter";
/// OpenRouter's codes last ten minutes; a sign-in left open longer is abandoned.
const LIFETIME: Duration = Duration::from_secs(10 * 60);
const EXCHANGE: Duration = Duration::from_secs(30);
/// How often the callback's listener looks whether its sign-in is still open.
const LOOK: Duration = Duration::from_millis(100);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum SignInStatus {
    Pending,
    SignedIn,
    /// OpenRouter refused the code.
    Rejected,
    /// OpenRouter did not answer, or the key could not be kept.
    Unavailable,
    Expired,
}

/// A sign-in that has begun: its id for the calls that follow, and whether the user will paste a code.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct SignIn {
    pub id: String,
    pub paste_code: bool,
}

struct Open {
    id: String,
    /// What OpenRouter sends back with the code: a callback without it is not this sign-in's.
    state: String,
    /// Taken by the first code, so none is traded twice.
    verifier: Option<String>,
    until: Instant,
    status: SignInStatus,
    problem: Option<String>,
}

/// Trades a code, with its verifier, for a key and keeps it.
pub(super) type Finish = Arc<dyn Fn(&str, &str) -> Result<(), (SignInStatus, String)> + Send + Sync>;

#[derive(Clone, Default)]
pub(super) struct SignIns(Arc<Mutex<Option<Open>>>);

fn token(size: usize) -> Result<String, String> {
    let mut bytes = vec![0; size];
    ring::rand::SystemRandom::new().fill(&mut bytes).map_err(|_| "The system gave no random bytes. Try again.")?;
    Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes))
}

fn challenge(verifier: &str) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(ring::digest::digest(&ring::digest::SHA256, verifier.as_bytes()))
}

pub(super) fn sentence(status: SignInStatus) -> &'static str {
    match status {
        SignInStatus::Rejected => "OpenRouter didn’t accept this sign-in. Sign in again.",
        SignInStatus::Unavailable => "Couldn’t reach OpenRouter. Try again.",
        SignInStatus::Pending | SignInStatus::SignedIn | SignInStatus::Expired => "This OpenRouter sign-in expired. Sign in again.",
    }
}

impl SignIns {
    /// Begins a sign-in and returns it with the page to open. Unless `paste`, OpenRouter returns to a listener of
    /// this sign-in; where none can listen, the code is pasted.
    pub(super) fn start(&self, paste: bool, finish: Finish) -> Result<(SignIn, String), String> {
        let (id, state, verifier) = (token(16)?, token(32)?, token(64)?);
        let listener = if paste { None } else { TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).ok() };
        let port = listener.as_ref().and_then(|listener| listener.local_addr().ok()).map(|at| at.port());
        let callback = port.map(|port| format!("http://localhost:{port}{CALLBACK}"));
        let mut url = crate::shell::Url::parse(AUTHORIZE).map_err(|error| error.to_string())?;
        {
            let mut query = url.query_pairs_mut();
            if let Some(callback) = &callback {
                query.append_pair("callback_url", callback);
            }
            query.append_pair("code_challenge", &challenge(&verifier)).append_pair("code_challenge_method", "S256").append_pair("key_label", "Agent").append_pair("state", &state);
        }
        *self.0.lock().unwrap() = Some(Open { id: id.clone(), state, verifier: Some(verifier), until: Instant::now() + LIFETIME, status: SignInStatus::Pending, problem: None });
        let paste_code = callback.is_none();
        if let (Some(listener), Some(port)) = (listener, port) {
            let (sign_ins, id) = (self.clone(), id.clone());
            std::thread::spawn(move || sign_ins.listen(&listener, port, &id, &finish));
        }
        Ok((SignIn { id, paste_code }, url.into()))
    }

    pub(super) fn status(&self, id: &str) -> (SignInStatus, Option<String>) {
        match &*self.0.lock().unwrap() {
            Some(open) if open.id == id => {
                let status = if open.status == SignInStatus::Pending && Instant::now() >= open.until { SignInStatus::Expired } else { open.status };
                (status, open.problem.clone())
            }
            _ => (SignInStatus::Expired, None),
        }
    }

    /// Ends a sign-in the user left: its listener closes and a late code is worth nothing.
    pub(super) fn cancel(&self, id: &str) {
        let mut open = self.0.lock().unwrap();
        if open.as_ref().is_some_and(|open| open.id == id) {
            *open = None;
        }
    }

    /// Trades the code of the sign-in `id`. With `state`, what came back must be this sign-in's own.
    pub(super) fn finish(&self, id: &str, state: Option<&str>, code: &str, finish: &Finish) -> Result<(), String> {
        let code = code.trim();
        let verifier = {
            let mut open = self.0.lock().unwrap();
            let open = open.as_mut().filter(|open| open.id == id && Instant::now() < open.until && open.status == SignInStatus::Pending);
            let open = open.filter(|open| state.is_none_or(|state| crate::linked_hosts::secret::same(state, &open.state)));
            open.and_then(|open| open.verifier.take())
        };
        let verifier = verifier.ok_or(sentence(SignInStatus::Expired))?;
        let ended = if is_key(code) { finish(code, &verifier) } else { Err((SignInStatus::Rejected, sentence(SignInStatus::Rejected).into())) };
        if let Some(open) = self.0.lock().unwrap().as_mut().filter(|open| open.id == id) {
            (open.status, open.problem) = match &ended {
                Ok(()) => (SignInStatus::SignedIn, None),
                Err((status, problem)) => (*status, Some(problem.clone())),
            };
        }
        ended.map_err(|(_, problem)| problem)
    }

    /// Waits for OpenRouter's return while the sign-in is open. Anything else that knocks gets nothing.
    fn listen(&self, listener: &TcpListener, port: u16, id: &str, finish: &Finish) {
        if listener.set_nonblocking(true).is_err() {
            return;
        }
        while self.status(id).0 == SignInStatus::Pending {
            match listener.accept() {
                Ok((stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    self.returned(stream, port, id, finish);
                }
                Err(_) => std::thread::sleep(LOOK),
            }
        }
    }

    fn returned(&self, stream: TcpStream, port: u16, id: &str, finish: &Finish) {
        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
        let (mut line, mut reader) = (String::new(), BufReader::new((&stream).take(16 * 1024)));
        let _ = reader.read_line(&mut line);
        // The rest of the head, so closing does not cut the answer off.
        let mut head = String::new();
        while reader.read_line(&mut head).is_ok_and(|read| read > 2) {
            head.clear();
        }
        let Some((state, given)) = callback(&line, port) else {
            answer(&stream, "404 Not Found", "There is nothing here.");
            return;
        };
        if !self.0.lock().unwrap().as_ref().is_some_and(|open| open.id == id && crate::linked_hosts::secret::same(&state, &open.state)) {
            answer(&stream, "404 Not Found", "This sign-in is not open. Go back to Agent and sign in again.");
            return;
        }
        // A refusal on OpenRouter's page comes back without a code; it ends the sign-in as a refused code does.
        match self.finish(id, Some(&state), given.as_deref().unwrap_or_default(), finish) {
            Ok(()) => answer(&stream, "200 OK", "Signed in to OpenRouter. You can close this page and go back to Agent."),
            Err(problem) => answer(&stream, "200 OK", &problem),
        }
    }
}

/// The state and code of a return from OpenRouter; None for any other request.
fn callback(line: &str, port: u16) -> Option<(String, Option<String>)> {
    let target = line.strip_prefix("GET ")?.split(' ').next()?;
    let url = crate::shell::Url::parse(&format!("http://localhost:{port}")).ok()?.join(target).ok()?;
    if url.host_str() != Some("localhost") || url.path() != CALLBACK {
        return None;
    }
    let field = |name: &str| url.query_pairs().find(|(key, _)| key == name).map(|(_, value)| value.into_owned());
    Some((field("state")?, field("code")))
}

fn answer(mut stream: &TcpStream, status: &str, said: &str) {
    let page = format!("<!doctype html><meta charset=\"utf-8\"><title>Agent</title><body style=\"font:16px system-ui;margin:3rem\"><p>{said}</p>");
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'none'; style-src 'unsafe-inline'\r\nConnection: close\r\n\r\n{page}",
        page.len()
    );
}

/// Trades `code` for a key with OpenRouter.
pub(super) fn exchange(client: &Client, code: &str, verifier: &str) -> Result<String, (SignInStatus, String)> {
    let failed = |status: SignInStatus| (status, sentence(status).to_string());
    let body = Body::Json(json!({"code": code, "code_verifier": verifier, "code_challenge_method": "S256"}));
    let request = Request { provider: Provider::Openrouter, path: "/api/v1/auth/keys", key: None, body, limit: EXCHANGE };
    let answer = client.send(&request, &mut || false).ok().flatten().ok_or_else(|| failed(SignInStatus::Unavailable))?;
    match answer.status {
        200..=299 => {}
        400 | 403 => return Err(failed(SignInStatus::Rejected)),
        _ => return Err(failed(SignInStatus::Unavailable)),
    }
    let key = serde_json::from_slice::<Value>(&answer.body).ok().and_then(|body| body["key"].as_str().map(str::to_string));
    key.filter(|key| is_key(key)).ok_or_else(|| failed(SignInStatus::Unavailable))
}

#[cfg(test)]
mod tests {
    use super::super::cloud::tests::{Stand, curl};
    use super::*;

    fn query(url: &str) -> std::collections::HashMap<String, String> {
        crate::shell::Url::parse(url).unwrap().query_pairs().map(|(key, value)| (key.into_owned(), value.into_owned())).collect()
    }

    type Seen = Arc<Mutex<Vec<(String, String)>>>;

    /// A finish that keeps what it was given and ends as `ended` says.
    fn kept(ended: Result<(), (SignInStatus, String)>) -> (Finish, Seen) {
        let seen: Seen = Arc::default();
        let seeing = seen.clone();
        (
            Arc::new(move |code, verifier| {
                seeing.lock().unwrap().push((code.into(), verifier.into()));
                ended.clone()
            }),
            seen,
        )
    }

    fn visit(url: &str) -> String {
        let output = std::process::Command::new(curl()).args(["-q", "--silent", "--include", "--noproxy", "*", "--max-time", "10", url]).output().unwrap();
        String::from_utf8_lossy(&output.stdout).into_owned()
    }

    #[test]
    fn openrouter_returns_to_this_computer_and_its_code_is_traded_once() {
        let (sign_ins, (finish, seen)) = (SignIns::default(), kept(Ok(())));
        let (sign_in, url) = sign_ins.start(false, finish.clone()).unwrap();
        assert!(url.starts_with("https://openrouter.ai/auth?") && !sign_in.paste_code, "{url}");
        let asked = query(&url);
        assert_eq!((asked["code_challenge_method"].as_str(), asked["key_label"].as_str()), ("S256", "Agent"));
        let callback = &asked["callback_url"];
        assert!(callback.starts_with("http://localhost:") && callback.ends_with(CALLBACK), "{callback}");
        assert!(!url.contains(&sign_in.id), "the id the page holds opens nothing at OpenRouter");
        assert_eq!(sign_ins.status(&sign_in.id), (SignInStatus::Pending, None));

        // Another page of the browser that guesses the address gives no code and ends nothing.
        for other in [callback.replace(CALLBACK, "/"), format!("{callback}?code=evil"), format!("{callback}?code=evil&state=guess")] {
            assert!(visit(&other).starts_with("HTTP/1.1 404"), "{other}");
        }
        assert_eq!(sign_ins.status(&sign_in.id).0, SignInStatus::Pending);

        let back = format!("{callback}?code=the-code&state={}", asked["state"]);
        let page = visit(&back);
        assert!(page.starts_with("HTTP/1.1 200") && page.contains("Signed in to OpenRouter."), "{page}");
        assert_eq!(sign_ins.status(&sign_in.id), (SignInStatus::SignedIn, None));
        let seen = seen.lock().unwrap().clone();
        assert_eq!((seen.len(), seen[0].0.as_str()), (1, "the-code"));
        assert_eq!(challenge(&seen[0].1), asked["code_challenge"], "the verifier is the one its challenge was made of");
        assert_eq!(sign_ins.finish(&sign_in.id, None, "again", &finish), Err(sentence(SignInStatus::Expired).into()));
        std::thread::sleep(LOOK * 3);
        assert_eq!(visit(&back), "", "the listener closed");
    }

    #[test]
    fn a_pasted_code_works_a_refused_one_ends_it_and_a_new_sign_in_replaces_the_old() {
        let sign_ins = SignIns::default();
        let (finish, seen) = kept(Err((SignInStatus::Rejected, sentence(SignInStatus::Rejected).into())));
        let (old, _) = sign_ins.start(true, finish.clone()).unwrap();
        let (sign_in, url) = sign_ins.start(true, finish.clone()).unwrap();
        assert!(sign_in.paste_code && !query(&url).contains_key("callback_url"));
        assert_eq!(sign_ins.status(&old.id).0, SignInStatus::Expired);
        assert!(sign_ins.finish(&old.id, None, "late", &finish).is_err() && seen.lock().unwrap().is_empty());
        assert_eq!(sign_ins.finish(&sign_in.id, None, " wrong ", &finish), Err("OpenRouter didn’t accept this sign-in. Sign in again.".into()));
        assert_eq!(sign_ins.status(&sign_in.id).0, SignInStatus::Rejected);
        assert_eq!(seen.lock().unwrap()[0].0, "wrong");

        let (finish, _) = kept(Ok(()));
        let (sign_in, _) = sign_ins.start(true, finish.clone()).unwrap();
        assert_eq!(sign_ins.finish(&sign_in.id, None, "good", &finish), Ok(()));
        assert_eq!(sign_ins.status(&sign_in.id).0, SignInStatus::SignedIn);
        let (left, _) = sign_ins.start(true, finish.clone()).unwrap();
        sign_ins.0.lock().unwrap().as_mut().unwrap().until = Instant::now();
        assert_eq!(sign_ins.status(&left.id).0, SignInStatus::Expired);
        assert_eq!(sign_ins.finish(&left.id, None, "good", &finish), Err("This OpenRouter sign-in expired. Sign in again.".into()));
        sign_ins.cancel(&left.id);
        assert!(sign_ins.0.lock().unwrap().is_none());
    }

    #[test]
    fn a_code_and_its_verifier_become_a_key() {
        let dir = tempfile::tempdir().unwrap();
        let stand = Stand::new(|_| (200, r#"{"key":"sk-or-v1-new"}"#.into()));
        let client = Client::to(&curl(), dir.path(), &stand.at);
        assert_eq!(exchange(&client, "the-code", "the-verifier"), Ok("sk-or-v1-new".into()));
        let (head, body) = stand.last();
        assert!(head.starts_with("POST /openrouter/api/v1/auth/keys HTTP/1.1\r\n") && !head.contains("Authorization"), "{head}");
        assert_eq!(serde_json::from_slice::<Value>(&body).unwrap(), json!({"code": "the-code", "code_verifier": "the-verifier", "code_challenge_method": "S256"}));
        for (status, said, ended) in
            [(403, "{}", SignInStatus::Rejected), (400, "{}", SignInStatus::Rejected), (500, "{}", SignInStatus::Unavailable), (200, r#"{"key":""}"#, SignInStatus::Unavailable)]
        {
            let stand = Stand::new(move |_| (status, said.into()));
            assert_eq!(exchange(&Client::to(&curl(), dir.path(), &stand.at), "c", "v"), Err((ended, sentence(ended).to_string())), "{status} {said}");
        }
    }
}
