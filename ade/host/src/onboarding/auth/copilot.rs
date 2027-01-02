//! Signing in to GitHub Copilot, which runs the sign-in on its own server and keeps the login: on GitHub.com, or on a
//! company's ghe.com address.

use std::sync::mpsc::{Receiver, RecvTimeoutError};

use ade_core::agents::copilot::account::{SignIn, Step, enterprise_host};

use super::{AuthInteraction, CredentialField, Flow, Given, Launch, TICK, host_of};

pub const HOST_FIELD: &str = "host";
pub const BAD_HOST: &str = "Enter an address that ends in .ghe.com, such as acme.ghe.com.";

pub(super) fn sign_in(flow: &Flow, launch: &Launch, method: &str, given: &Receiver<Given>) -> Result<(), String> {
    let host = if method == "enterprise" {
        let Some(host) = own_host(launch).or_else(|| asked_host(flow, given)) else { return Ok(()) };
        Some(host)
    } else {
        None
    };
    let dir = crate::providers::probe::scratch()?;
    let cwd = dir.path().to_string_lossy().into_owned();
    let command: Vec<String> = std::iter::once(&launch.program).chain(&launch.args).cloned().collect();
    let agent = ade_core::agents::Launch { env: launch.env.clone(), ..Default::default() };
    let Some(begun) = until_cancelled(flow, SignIn::begin(&command, &agent, &cwd, host.as_deref())) else { return Ok(()) };
    let sign_in = begun?;
    let browser = |url: String, user_code: String| flow.waiting(AuthInteraction::Browser { host: host_of(&url).unwrap_or_default(), url, accepts_code: false, user_code, opened: false });
    let mut plain_file = None;
    loop {
        let Some(step) = until_cancelled(flow, sign_in.advance(plain_file.take())) else { return Ok(()) };
        match step? {
            Step::Open { url } => browser(url, String::new()),
            Step::Code { url, code } => browser(url, code),
            Step::PlainFile => {
                flow.waiting(AuthInteraction::PlainFile);
                let Some(Given::PlainFile(allow)) = answer(flow, given) else { return Ok(()) };
                plain_file = Some(allow);
            }
            Step::Done { account } => {
                flow.verifying();
                return until_cancelled(flow, sign_in.select(&account)).unwrap_or(Ok(()));
            }
        }
    }
}

/// The company's address in the provider's variables or the app's own, which Copilot and `gh` read too.
fn own_host(launch: &Launch) -> Option<String> {
    let set = |name: &str| launch.env.iter().rev().find(|(key, _)| key == name).map(|(_, value)| value.clone()).or_else(|| std::env::var(name).ok());
    enterprise_host(&set("COPILOT_GH_HOST").or_else(|| set("GH_HOST"))?)
}

fn asked_host(flow: &Flow, given: &Receiver<Given>) -> Option<String> {
    flow.waiting(AuthInteraction::Credentials { fields: vec![CredentialField { name: HOST_FIELD.into(), label: "ghe.com address".into(), secret: false }] });
    match answer(flow, given)? {
        Given::Host(host) => Some(host),
        _ => None,
    }
}

/// What the user gives next; None once they stopped the sign-in.
fn answer(flow: &Flow, given: &Receiver<Given>) -> Option<Given> {
    loop {
        if flow.cancelled() {
            return None;
        }
        match given.recv_timeout(TICK) {
            Ok(given) => return Some(given),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return None,
        }
    }
}

/// `work`'s result; None once the user stopped the sign-in, which drops the work.
fn until_cancelled<T>(flow: &Flow, work: impl Future<Output = T>) -> Option<T> {
    let cancelled = async {
        while !flow.cancelled() {
            smol::Timer::after(TICK).await;
        }
        None
    };
    crate::shell::task::block_on(smol::future::or(async { Some(work.await) }, cancelled))
}

#[cfg(all(test, unix))]
mod tests {
    use std::time::{Duration, Instant};

    use super::super::super::scan::tests::Scratch;
    use super::super::super::types::CredentialValue;
    use super::super::{AuthFlow, AuthInput, AuthPhase, COPILOT, Flows, ended};
    use super::*;

    /// A Copilot server that keeps each request it gets in `seen` and answers a sign-in with `steps`; past the last it
    /// says nothing.
    const SERVER: &str = r#"import json, os, sys
steps = json.loads(os.environ["STEPS"])
def send(message):
    data = json.dumps(message).encode()
    sys.stdout.buffer.write(b"Content-Length: %d\r\n\r\n" % len(data) + data)
    sys.stdout.buffer.flush()
while True:
    size = 0
    while True:
        line = sys.stdin.buffer.readline()
        if not line: sys.exit()
        if line == b"\r\n": break
        if line.lower().startswith(b"content-length:"): size = int(line.split(b":")[1])
    message = json.loads(sys.stdin.buffer.read(size))
    method = message.get("method", "")
    with open(os.environ["SEEN"], "a") as seen: seen.write(json.dumps([method, message.get("params")]) + "\n")
    answers = {"connect": {"protocolVersion": 4}, "auth.getStatus": {"isAuthenticated": False}, "account.authenticate.begin": {"flowId": "f"}}
    if method == "account.authenticate.advance":
        if not steps: continue
        answers[method] = steps.pop(0)
    if "id" in message: send({"jsonrpc": "2.0", "id": message["id"], "result": answers.get(method, {})})
"#;

    fn server(scratch: &Scratch, steps: serde_json::Value) -> Launch {
        let script = scratch.write("copilot.py", SERVER);
        let env = [("STEPS", steps.to_string()), ("SEEN", scratch.0.join("seen").to_string_lossy().into_owned()), ("GH_HOST", String::new()), ("COPILOT_GH_HOST", String::new())];
        Launch {
            program: "python3".into(),
            args: vec![script.to_string_lossy().into_owned(), "--headless".into()],
            env: env.map(|(name, value)| (name.to_string(), value)).to_vec(),
            home: scratch.0.clone(),
        }
    }

    fn until(flows: &Flows, id: &str, done: impl Fn(&AuthFlow) -> bool) -> AuthFlow {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let view = flows.state(id).unwrap();
            if done(&view) || Instant::now() > deadline {
                return view;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn a_company_sign_in_takes_only_a_ghe_com_address_and_asks_before_a_plain_file() {
        let scratch = Scratch::new("auth-copilot-company");
        let steps = serde_json::json!([
            {"kind": "device-code", "verificationUri": "https://acme.ghe.com/login/device", "userCode": "AB-12"},
            {"kind": "plaintext-consent-required"},
            {"kind": "completed", "account": {"accountId": "one"}}
        ]);
        let flows = Flows::default();
        let started = flows.start(COPILOT, Some("enterprise"), server(&scratch, steps)).unwrap();
        let asked = until(&flows, &started.id, |view| view.phase == AuthPhase::Waiting);
        assert!(matches!(&asked.interaction, Some(AuthInteraction::Credentials { fields }) if fields[0].name == HOST_FIELD && !fields[0].secret), "{asked:?}");
        let host = |value: &str| AuthInput::Credentials { values: vec![CredentialValue { name: HOST_FIELD.into(), value: value.into() }] };
        assert_eq!(flows.submit(&started.id, host("acme.ghe.com.evil.dev")).unwrap_err(), BAD_HOST);
        flows.submit(&started.id, host(" https://Acme.ghe.com ")).unwrap();
        // The script gives the next step at once, so the page with the code can already be past.
        let asked = until(&flows, &started.id, |view| view.interaction == Some(AuthInteraction::PlainFile));
        assert_eq!(asked.phase, AuthPhase::Waiting, "{asked:?}");
        flows.submit(&started.id, AuthInput::PlainFile { allow: true }).unwrap();
        let done = until(&flows, &started.id, |view| ended(view.phase));
        assert_eq!((done.phase, done.message.as_str()), (AuthPhase::Succeeded, ""));
        let seen = std::fs::read_to_string(scratch.0.join("seen")).unwrap();
        assert!(seen.contains(r#""host": "acme.ghe.com""#) && seen.contains(r#""allowPlaintext": true"#), "{seen}");
    }

    #[test]
    fn a_sign_in_shows_its_page_and_stops_when_the_user_does() {
        let scratch = Scratch::new("auth-copilot-page");
        let flows = Flows::default();
        let steps = serde_json::json!([{"kind": "device-code", "verificationUri": "https://github.com/login/device", "userCode": "AB-12"}]);
        let started = flows.start(COPILOT, None, server(&scratch, steps)).unwrap();
        assert_eq!(started.method, "github");
        let waiting = until(&flows, &started.id, |view| view.phase == AuthPhase::Waiting);
        let page = AuthInteraction::Browser { url: "https://github.com/login/device".into(), host: "github.com".into(), accepts_code: false, user_code: "AB-12".into(), opened: false };
        assert_eq!(waiting.interaction, Some(page));
        assert_eq!(flows.cancel(&started.id).unwrap().phase, AuthPhase::Cancelled);

        let refused = flows.start(COPILOT, None, server(&scratch, serde_json::json!([{"kind": "failed", "reason": "other", "message": "access_denied ghu_1"}]))).unwrap();
        let failed = until(&flows, &refused.id, |view| ended(view.phase));
        assert_eq!((failed.phase, failed.message.as_str()), (AuthPhase::Failed, "The sign-in was declined on GitHub. Start again."));
    }
}
