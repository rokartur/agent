//! Computers in one process: each with a client access of its own over an app that is not there
//! (`client_access::testing::Lab`), each with linked environments, and every request between them HTTP text through
//! the same admission, tokens and scopes as the listener's. Nothing leaves the process and nothing of the user's is
//! read: the stores are temporary folders and the clock is the test's.

use std::collections::{HashMap, HashSet};
use std::io::BufReader;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

use crate::client_access::testing::{Lab, NOW, request, said, update};
use crate::client_access::{End, Outcome, Scope};

use super::access::Access;
use super::address::Origin;
use super::health::Status;
use super::hosts::{App, Hosts, LinkResult, SessionEvent, Sharing, Ticket};
use super::inbound::Links;
use super::model::{self, Pr};
use super::peer::{Failure, There};
use super::requests::{self, RequestState};
use super::settings::{self, Change, Edit, HostSettings};
use super::wire::{self, Answer, Call, Fault, Transport};
use super::{batch, tools};

/// B, the computer worked on: client access's own address in the lab.
const B: &str = "http://127.0.0.1:4000";
/// A, when it is worked on too: a tailnet address it declared.
const A: &str = "http://100.100.1.1:4000";
const DAY: u64 = 24 * 60 * 60 * 1000;
/// A code no computer made.
const WRONG: &str = "ABCD-EFGH-JKMN";

/// The app as linked environments see it: what it was asked, and the client access of its computer.
#[derive(Default)]
struct Fake {
    name: String,
    lab: Option<Arc<Lab>>,
    addresses: Vec<String>,
    limits: Mutex<HashMap<String, String>>,
    modes: Mutex<HashMap<String, String>>,
    parents: Mutex<HashMap<String, Vec<String>>>,
    told: Mutex<Vec<(String, String)>>,
    forged: Mutex<Vec<(String, Value)>>,
    /// What it was asked to transcribe: the recording, the language and whether to translate.
    heard: Mutex<Vec<(Vec<u8>, String, bool)>>,
    /// Its settings, for the tests that read or change them.
    settings: Mutex<Option<ade_core::store::Store>>,
}

impl App for Fake {
    fn name(&self) -> String {
        self.name.clone()
    }

    fn sharing(&self) -> Sharing {
        Sharing { on: self.lab.is_some(), addresses: self.addresses.clone() }
    }

    fn invite(&self, label: &str) -> Result<Ticket, String> {
        let lab = self.lab.as_ref().ok_or("Turn on client access first.")?;
        let now = lab.context.now();
        let pairing = lab.context.access.lock().unwrap().pair_as("link", label, vec![Scope::Read], None, now)?;
        Ok(Ticket { id: pairing.id.clone(), code: pairing.code().expose().to_string(), expires: pairing.expires })
    }

    fn cancel_invite(&self, pairing: &str) {
        if let Some(lab) = &self.lab {
            lab.context.access.lock().unwrap().cancel_pairing(pairing);
        }
    }

    fn revoke_client(&self, client: &str) -> Result<(), String> {
        let lab = self.lab.as_ref().ok_or("no client access")?;
        let now = lab.context.now();
        lab.context.access.lock().unwrap().revoke(client, now)?;
        lab.context.drop_client(client, End::Revoked);
        Ok(())
    }

    fn limit(&self, session: &str, max_mode: &str) -> Result<(), String> {
        self.limits.lock().unwrap().insert(session.into(), max_mode.into());
        Ok(())
    }

    fn limit_of(&self, session: &str) -> Option<String> {
        Some(self.limits.lock().unwrap().get(session).cloned().unwrap_or_default())
    }

    fn working(&self) -> u32 {
        2
    }

    fn pair_device(&self, label: &str, address: &str) -> Result<(String, u64), String> {
        Ok((format!("{address}/pair#for={label}"), NOW + 300_000))
    }

    fn forge(&self, method: &str, params: Value) -> Result<Value, String> {
        self.forged.lock().unwrap().push((method.into(), params));
        Ok(json!({"done": true}))
    }

    fn voice(&self) -> Value {
        json!({})
    }

    fn transcribe(&self, wav: &[u8], language: &str, translate: bool, _: bool) -> Value {
        self.heard.lock().unwrap().push((wav.to_vec(), language.into(), translate));
        json!({"text": "fix the parser"})
    }

    fn mode_of(&self, session: &str) -> String {
        self.modes.lock().unwrap().get(session).cloned().unwrap_or_default()
    }

    fn ancestors(&self, session: &str) -> Vec<String> {
        self.parents.lock().unwrap().get(session).cloned().unwrap_or_default()
    }

    fn tell(&self, session: &str, text: &str) -> Result<(), String> {
        self.told.lock().unwrap().push((session.into(), text.into()));
        Ok(())
    }

    fn settings(&self, project: Option<&str>) -> Result<HostSettings, String> {
        settings::read(self.settings.lock().unwrap().as_ref().expect("a computer with settings"), project)
    }

    fn change_settings(&self, change: &Change, still: &mut dyn FnMut() -> Result<(), String>) -> Result<(), String> {
        let mut store = self.settings.lock().unwrap();
        still()?;
        settings::apply(store.as_mut().expect("a computer with settings"), change)
    }

    fn emit(&self, _: &str, _: Value) {}
}

/// The network between the computers of a test: each address leads to a lab, unless it is down.
#[derive(Default)]
struct Switchboard {
    labs: Mutex<HashMap<String, Arc<Lab>>>,
    down: Mutex<HashSet<String>>,
    /// Every request: the address it went to, its path, and whether it carried a token.
    heard: Mutex<Vec<(String, String, bool)>>,
    /// How long a computer takes to use a pairing code.
    redeeming: Mutex<Duration>,
}

impl Switchboard {
    fn lab(&self, origin: &Origin, call: &Call) -> Result<Arc<Lab>, Fault> {
        let at = origin.origin();
        self.heard.lock().unwrap().push((at.clone(), call.path.clone(), call.token.is_some()));
        let refused = || Fault::Unreachable(format!("{at} did not answer (connection refused)."));
        if self.down.lock().unwrap().contains(&at) {
            return Err(refused());
        }
        self.labs.lock().unwrap().get(&at).cloned().ok_or_else(refused)
    }

    fn outcome(lab: &Lab, origin: &Origin, call: &Call) -> Outcome {
        let mut asked = request(call.method, &call.path).header("Host", &origin.authority());
        if let Some(token) = &call.token {
            asked = asked.bearer(token);
        }
        if call.method == "POST" {
            asked = asked.json(call.body.clone().unwrap_or_else(|| json!({})));
        }
        lab.outcome(asked)
    }

    fn tokens_to(&self, address: &str) -> usize {
        self.heard.lock().unwrap().iter().filter(|(at, _, token)| at == address && *token).count()
    }
}

impl Transport for Switchboard {
    fn send(&self, origin: &Origin, call: &Call, timeout: Duration) -> Result<Answer, Fault> {
        let lab = self.lab(origin, call)?;
        let outcome = Switchboard::outcome(&lab, origin, call);
        if call.path.ends_with("/redeem") && timeout < *self.redeeming.lock().unwrap() {
            return Err(Fault::Unreachable(format!("{} did not answer (timed out).", origin.origin())));
        }
        match outcome {
            Outcome::Answer(response) => Ok(Answer { status: response.status, body: response.body }),
            _ => Err(Fault::Unreachable("A stream came where an answer was asked for.".into())),
        }
    }

    fn events(&self, origin: &Origin, call: &Call, event: &mut dyn FnMut(&str, &str) -> bool) -> Result<u16, Fault> {
        let lab = self.lab(origin, call)?;
        match Switchboard::outcome(&lab, origin, call) {
            Outcome::Answer(response) => Ok(response.status),
            Outcome::Stream { write, .. } => {
                let (reader, mut writer) = std::io::pipe().map_err(|error| Fault::Unreachable(error.to_string()))?;
                std::thread::spawn(move || write(&mut writer));
                wire::read_events(&mut BufReader::new(reader), event).map_err(|error| Fault::Unreachable(error.to_string()))?;
                Ok(200)
            }
            Outcome::Events { .. } => Err(Fault::Unreachable("Client access's own stream came for a link's.".into())),
        }
    }
}

struct Computer {
    hosts: Arc<Hosts>,
    app: Arc<Fake>,
    lab: Option<Arc<Lab>>,
    root: tempfile::TempDir,
}

impl Computer {
    fn lab(&self) -> &Lab {
        self.lab.as_deref().expect("this computer has client access")
    }

    /// The token of the link `id` here.
    fn token(&self, id: &str) -> String {
        self.hosts.store.lock().unwrap().token(id).expect("a kept token").expose().to_string()
    }

    fn file(&self, name: &str) -> String {
        std::fs::read_to_string(self.root.path().join(name)).unwrap_or_default()
    }
}

struct World {
    net: Arc<Switchboard>,
    clock: Arc<AtomicU64>,
}

impl World {
    fn new() -> World {
        World { net: Arc::default(), clock: Arc::new(AtomicU64::new(NOW)) }
    }

    /// A computer with linked environments on, named `name`; with `address`, with client access answering there.
    fn computer(&self, name: &str, address: Option<&str>) -> Computer {
        let root = tempfile::tempdir().unwrap();
        let clock = self.clock.clone();
        let hosts = Arc::new(Hosts::open(root.path(), self.net.clone(), Arc::new(move || clock.load(Ordering::Relaxed)), None));
        let lab = address.map(|address| {
            let lab = Arc::new(Lab::new());
            if address != B {
                lab.context.access.lock().unwrap().add_address(address).unwrap();
            }
            lab.mount(Arc::new(Links::new(hosts.clone())));
            self.net.labs.lock().unwrap().insert(address.to_string(), lab.clone());
            lab
        });
        let app = Arc::new(Fake { name: name.into(), lab: lab.clone(), addresses: address.map(|address| vec![address.to_string()]).unwrap_or_default(), ..Fake::default() });
        hosts.attach(app.clone());
        hosts.enable(true).unwrap();
        Computer { hosts, app, lab, root }
    }

    /// Moves every clock of the test forward.
    fn advance(&self, ms: u64, computers: &[&Computer]) {
        self.clock.fetch_add(ms, Ordering::Relaxed);
        for computer in computers {
            if let Some(lab) = &computer.lab {
                lab.advance(ms);
            }
        }
    }
}

/// `a` links to `b`, at `B`, with a code `b`'s owner made for `most` and pull requests `pr`: the link's id at `a`.
fn link(a: &Computer, b: &Computer, most: Access, pr: Pr) -> String {
    let ticket = b.hosts.invite("Laptop", most, pr, false).unwrap();
    a.hosts.link(B, &ticket.code, Access::Full, Pr::Act, None).unwrap().id
}

/// The link from `a` as `b` keeps it.
fn inbound_of(b: &Computer) -> model::Inbound {
    b.hosts.store.lock().unwrap().stored.inbound.first().cloned().expect("a computer linked here")
}

/// Marks `session` of `b` as one the link started, as starting it there would.
fn started_there(b: &Computer, session: &str, limit: &str) {
    let id = inbound_of(b).id;
    b.hosts.touch_inbound(&id, Some(session));
    b.app.limits.lock().unwrap().insert(session.into(), limit.into());
}

#[test]
fn a_code_made_there_links_once_and_shows_under_its_authorized_clients_reading_only() {
    let world = World::new();
    let (a, b) = (world.computer("Laptop", None), world.computer("Studio", Some(B)));
    let ticket = b.hosts.invite("Laptop", Access::Ask, Pr::Off, false).unwrap();
    assert_eq!(ticket.addresses, [B]);
    let linked = a.hosts.link(B, &ticket.code, Access::Full, Pr::Off, None).unwrap();
    assert_eq!((linked.label.as_str(), linked.access, linked.renewed), ("Studio", Access::Ask, false), "no more than the code allows");
    let clients = b.lab().context.access.lock().unwrap().clients().to_vec();
    assert_eq!(clients.len(), 1);
    assert_eq!((clients[0].kind.as_str(), clients[0].label.as_str()), ("link", "Laptop"));
    assert_eq!(clients[0].scopes, ["orchestration:read"], "client access holds a client that reads alone");
    let inbound = b.hosts.view().inbound;
    assert_eq!((inbound.len(), inbound[0].label.as_str(), inbound[0].access, inbound[0].client.as_str()), (1, "Laptop", Access::Ask, clients[0].id.as_str()));
    assert!(b.hosts.view().invitations.is_empty(), "a code links once");
    let view = a.hosts.view();
    assert_eq!((view.links.len(), view.links[0].status, view.links[0].routes[0].origin.as_str()), (1, Status::Reachable, B));
    let c = world.computer("Desk", None);
    assert!(matches!(c.hosts.link(B, &ticket.code, Access::Ask, Pr::Off, None), Err(Failure::Code(_))), "a used code links nothing");
}

#[test]
fn the_links_key_is_kept_apart_and_opens_nothing_of_client_access() {
    let world = World::new();
    let (a, b) = (world.computer("Laptop", None), world.computer("Studio", Some(B)));
    let id = link(&a, &b, Access::Ask, Pr::Off);
    let token = a.token(&id);
    assert!(!a.file(model::FILE).contains(&token) && a.file(model::SECRETS).contains(&token), "the list holds no key");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        assert_eq!(std::fs::metadata(a.root.path().join(model::SECRETS)).unwrap().permissions().mode() & 0o777, 0o600);
    }
    let digest = super::secret::digest(&token);
    assert!(!b.file(model::FILE).contains(&token) && b.file(model::FILE).contains(&digest), "the other computer keeps a digest of it");
    for (method, params) in [("sessions", json!({})), ("start_session", json!({})), ("send_prompt", json!({"id": "open", "text": "hi"}))] {
        assert_eq!(b.lab().call(&token, method, params).0, 401, "{method}: a link's key is no client access token");
    }
    let client_token = b.hosts.store.lock().unwrap().secrets.inbound.values().next().cloned().unwrap();
    assert_eq!(b.lab().call(&client_token, "send_prompt", json!({"id": "open", "text": "hi"})).0, 403, "and the client it stands for reads only");
    assert!(world.net.heard.lock().unwrap().iter().all(|(_, path, _)| path.starts_with(super::peer::BASE)), "a link speaks only its own routes");
}

#[test]
fn only_a_code_made_for_a_link_links_and_guessing_is_slowed() {
    let world = World::new();
    let (a, b) = (world.computer("Laptop", None), world.computer("Studio", Some(B)));
    let device = b.lab().code(&[Scope::Read, Scope::Operate]);
    match a.hosts.link(B, &device, Access::Ask, Pr::Off, None) {
        Err(Failure::Code(message)) => assert!(message.contains("does not work"), "{message}"),
        other => panic!("a device's code linked: {other:?}"),
    }
    assert!(b.lab().context.access.lock().unwrap().clients().is_empty(), "and it paired nothing");
    let ticket = b.hosts.invite("Laptop", Access::Ask, Pr::Off, false).unwrap();
    for _ in 0..9 {
        assert!(matches!(a.hosts.link(B, WRONG, Access::Ask, Pr::Off, None), Err(Failure::Code(_))));
    }
    match a.hosts.link(B, &ticket.code, Access::Ask, Pr::Off, None) {
        Err(Failure::Code(message)) => assert!(message.contains("Too many"), "{message}"),
        other => panic!("ten wrong codes in a minute, and the next one was tried: {other:?}"),
    }
    world.advance(61_000, &[&b]);
    assert!(a.hosts.link(B, &ticket.code, Access::Ask, Pr::Off, None).is_ok(), "a minute later the right code works");
}

#[test]
fn it_is_off_until_turned_on_and_off_there_answers_nothing() {
    let root = tempfile::tempdir().unwrap();
    let fresh = Hosts::open(root.path(), Arc::new(Switchboard::default()), Arc::new(|| NOW), None);
    assert!(!fresh.view().enabled);
    assert!(fresh.link(B, WRONG, Access::Ask, Pr::Off, None).unwrap_err().message().contains("off"));
    assert!(fresh.invite("x", Access::Ask, Pr::Off, false).is_err());
    assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 0, "nothing is written while it is off");
    let world = World::new();
    let (a, b) = (world.computer("Laptop", None), world.computer("Studio", Some(B)));
    let id = link(&a, &b, Access::Ask, Pr::Off);
    b.hosts.enable(false).unwrap();
    let error = a.hosts.call(&id, "sessions", json!({})).unwrap_err();
    assert!(error.contains("does not take links now"), "{error}");
    assert_eq!(b.lab().send(request("GET", "/client/v1/x/links/hello")).0, 404);
    b.hosts.enable(true).unwrap();
    assert!(a.hosts.call(&id, "sessions", json!({})).is_ok(), "on again, the link works again");
    a.hosts.enable(false).unwrap();
    assert!(a.hosts.call(&id, "sessions", json!({})).unwrap_err().contains("off on this computer"));
}

#[test]
fn the_looks_wait_without_waking_while_it_is_off_or_nothing_is_linked_and_start_once_something_is() {
    let world = World::new();
    let (a, b) = (world.computer("Laptop", None), world.computer("Studio", Some(B)));
    // How many looks each computer linked from `computer` has had.
    let looks = |computer: &Computer| -> u32 { computer.hosts.store.lock().unwrap().stored.links.iter().flat_map(|link| link.presence.values()).map(|(looked, _)| *looked).sum() };
    let soon = |what: &str, done: &dyn Fn() -> bool| {
        let until = std::time::Instant::now() + Duration::from_secs(5);
        while !done() {
            assert!(std::time::Instant::now() < until, "{what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    let hosts = a.hosts.clone();
    std::thread::spawn(move || hosts.keep_looking(Duration::ZERO, Duration::from_millis(20)));
    soon("on with nothing linked, the looks wait", &|| a.hosts.idle.load(Ordering::SeqCst));
    assert!(!a.hosts.wants_looks());

    link(&a, &b, Access::Ask, Pr::Off);
    soon("a computer linked is looked at, and again", &|| looks(&a) >= 2);

    a.hosts.enable(false).unwrap();
    soon("off, the looks wait again", &|| a.hosts.idle.load(Ordering::SeqCst));
    let looked = looks(&a);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(looks(&a), looked, "no look while off");

    a.hosts.enable(true).unwrap();
    soon("on again, the looks start again", &|| looks(&a) > looked);
    // Left waiting, so nothing looks once the test is done.
    a.hosts.enable(false).unwrap();
    soon("off at the end", &|| a.hosts.idle.load(Ordering::SeqCst));
}

#[test]
fn the_policy_keeps_it_off() {
    let root = tempfile::tempdir().unwrap();
    let locked = Hosts::open(root.path(), Arc::new(Switchboard::default()), Arc::new(|| NOW), Some("The policy turns linked environments off.".into()));
    assert_eq!(locked.enable(true).unwrap_err(), "The policy turns linked environments off.");
    let view = locked.view();
    assert!(!view.enabled && view.locked.contains("policy"));
    assert!(locked.balance(true).is_err() && locked.weigh("local", model::PREFER).is_err());
}

#[test]
fn a_session_started_through_a_link_runs_in_no_more_than_the_link_and_the_session_that_asked() {
    for (access, caller, limit) in [(Access::Ask, "auto", "ask"), (Access::Auto, "acceptEdits", "accept-edits"), (Access::Auto, "", "ask"), (Access::Full, "bypassPermissions", "full-access")] {
        let world = World::new();
        let (a, b) = (world.computer("Laptop", None), world.computer("Studio", Some(B)));
        let id = link(&a, &b, access, Pr::Off);
        a.app.modes.lock().unwrap().insert("asking".into(), caller.into());
        let started = tools::call(&a.hosts, "asking", "environment_start", &json!({"environment": "Studio"})).unwrap();
        let session = started["session"].as_str().unwrap().to_string();
        assert_eq!((started["max_mode"].as_str(), b.app.limits.lock().unwrap().get(&session).map(String::as_str)), (Some(limit), Some(limit)), "{access:?} asked by {caller:?}");
        assert_eq!(started["sent"], false);
        assert_eq!(inbound_of(&b).started, std::slice::from_ref(&session));
        assert_eq!(a.hosts.view().links[0].started, 1, "this computer counts what it started there");
        // With a prompt: the lab's app keeps a new session private, so the prompt does not go, and the session is still
        // named, to be messaged again.
        let started = a.hosts.call(&id, "start", json!({"ceiling": caller, "prompt": "Run the tests."})).unwrap();
        assert_eq!((started["sent"].as_bool(), started["session"].as_str().is_some()), (Some(false), true), "{started}");
        assert!(!started["error"].as_str().unwrap().is_empty());
    }
}

#[test]
fn a_read_only_link_reads_and_starts_nothing() {
    let world = World::new();
    let (a, b) = (world.computer("Laptop", None), world.computer("Studio", Some(B)));
    let id = link(&a, &b, Access::ReadOnly, Pr::Off);
    let sessions = a.hosts.call(&id, "sessions", json!({})).unwrap();
    assert_eq!(sessions["started"], json!([]));
    assert_eq!(sessions["sessions"]["method"], "sessions", "the app's own list, through client access");
    let records = a.hosts.call(&id, "records", json!({"id": "open"})).unwrap();
    assert_eq!(records["method"], "session_records");
    assert!(a.hosts.call(&id, "records", json!({"id": "secret"})).is_err(), "a private session is not there");
    for (route, body) in [("start", json!({"ceiling": "full-access"})), ("send", json!({"id": "open", "text": "hi", "ceiling": "ask"})), ("stop", json!({"id": "open"}))] {
        let error = a.hosts.call(&id, route, body).unwrap_err();
        assert!(error.contains("reads only"), "{route}: {error}");
    }
    assert!(b.app.limits.lock().unwrap().is_empty() && inbound_of(&b).started.is_empty(), "nothing was started");
}

#[test]
fn a_link_that_may_work_there_has_a_recording_transcribed_there_and_a_reading_one_does_not() {
    use base64::Engine as _;
    let world = World::new();
    let (a, b) = (world.computer("Laptop", None), world.computer("Studio", Some(B)));
    let id = link(&a, &b, Access::Ask, Pr::Off);
    assert_eq!(a.hosts.places(), [(id.clone(), "Studio".to_string(), None)]);
    assert_eq!(a.hosts.call(&id, "voice", json!({})), Ok(json!({})));
    let audio = base64::engine::general_purpose::STANDARD.encode(b"RIFFdata");
    let text = a.hosts.call(&id, "transcribe", json!({"audio": audio, "language": "pl", "translate": true, "of_a_later_version": 1})).unwrap();
    assert_eq!(text, json!({"text": "fix the parser"}));
    assert_eq!(*b.app.heard.lock().unwrap(), [(b"RIFFdata".to_vec(), "pl".to_string(), true)]);
    assert!(a.hosts.call(&id, "transcribe", json!({"audio": "not base64!"})).unwrap_err().contains("does not read"));

    // Away: the error names the computer, and the recording went to its address once and to no other.
    world.net.down.lock().unwrap().insert(B.to_string());
    let before = world.net.heard.lock().unwrap().len();
    let error = a.hosts.call(&id, "transcribe", json!({"audio": audio})).unwrap_err();
    assert_eq!(error, format!("Studio did not answer at {B}."));
    assert!(world.net.heard.lock().unwrap()[before..].iter().all(|(at, _, _)| at == B));
    world.net.down.lock().unwrap().clear();

    let c = world.computer("Desk", None);
    let reading = link(&c, &b, Access::ReadOnly, Pr::Off);
    assert!(c.hosts.places()[0].2.as_deref().unwrap().contains("reads only"));
    for route in ["voice", "transcribe"] {
        assert!(c.hosts.call(&reading, route, json!({"audio": audio})).unwrap_err().contains("reads only"), "{route}");
    }
    assert_eq!(b.app.heard.lock().unwrap().len(), 1, "only the first link's recording was heard");
    c.hosts.enable(false).unwrap();
    assert!(c.hosts.places().is_empty(), "off lists nowhere to send a voice");
}

#[test]
fn below_full_access_a_link_changes_only_what_it_started_and_in_no_looser_mode() {
    let world = World::new();
    let (a, b) = (world.computer("Laptop", None), world.computer("Studio", Some(B)));
    let id = link(&a, &b, Access::Auto, Pr::Off);
    let error = a.hosts.call(&id, "send", json!({"id": "other", "text": "hi", "ceiling": "auto"})).unwrap_err();
    assert!(error.contains("only the sessions it started"), "{error}");
    assert!(a.hosts.call(&id, "stop", json!({"id": "other"})).unwrap_err().contains("only the sessions it started"));
    started_there(&b, "open", "auto");
    let error = a.hosts.call(&id, "send", json!({"id": "open", "text": "hi", "ceiling": "ask"})).unwrap_err();
    assert!(error.contains("more than ask"), "a session that may run in auto is not messaged for one in ask: {error}");
    a.hosts.call(&id, "send", json!({"id": "open", "text": "hi", "ceiling": "auto", "key": "prompt-0001"})).unwrap();
    a.hosts.call(&id, "stop", json!({"id": "open"})).unwrap();
    // A full access link reaches every session of that computer, each in its own mode.
    let full = world.computer("Desk", None);
    let id = link(&full, &b, Access::Full, Pr::Off);
    full.hosts.call(&id, "send", json!({"id": "other", "text": "also", "ceiling": "full-access"})).unwrap();
    full.hosts.call(&id, "stop", json!({"id": "other"})).unwrap();
}

#[test]
fn a_link_sends_the_agent_text_never_one_of_its_commands_or_a_shell_line() {
    let world = World::new();
    let (a, b) = (world.computer("Laptop", None), world.computer("Studio", Some(B)));
    let id = link(&a, &b, Access::Auto, Pr::Off);
    started_there(&b, "open", "auto");
    // The agent runs these itself, past what a link may do: a command of its own may allow tools without asking.
    for text in ["/compact", "  /review-pr 12", "/init\nthen fix the tests", "/plugin:task now", "/2fa", "!ls -la", "\n ! rm -rf build"] {
        let error = a.hosts.call(&id, "send", json!({"id": "open", "text": text, "ceiling": "auto"})).unwrap_err();
        assert!(error.contains("not a command"), "{text:?}: {error}");
        let error = a.hosts.call(&id, "start", json!({"ceiling": "auto", "prompt": text})).unwrap_err();
        assert!(error.contains("not a command"), "{text:?}: {error}");
    }
    assert_eq!(inbound_of(&b).started, ["open"], "a start refused for its prompt started nothing");
    assert_eq!(b.app.limits.lock().unwrap().len(), 1);
    for text in ["/Users/me/app/main.rs fails to build", "Run the tests, then /compact", "// TODO: explain", "/", "/ 2", "50 / 2", "Say !hi"] {
        a.hosts.call(&id, "send", json!({"id": "open", "text": text, "ceiling": "auto"})).unwrap_or_else(|error| panic!("{text:?}: {error}"));
    }
    // Full access too: client access refuses them to every client of another computer.
    let full = world.computer("Desk", None);
    let id = link(&full, &b, Access::Full, Pr::Off);
    let error = full.hosts.call(&id, "send", json!({"id": "open", "text": "/compact", "ceiling": "bypassPermissions"})).unwrap_err();
    assert!(error.contains("not a command"), "{error}");
    let error = full.hosts.call(&id, "start", json!({"ceiling": "bypassPermissions", "prompt": "!make release"})).unwrap_err();
    assert!(error.contains("not a command"), "{error}");
}

#[test]
fn revoking_there_ends_the_link_at_once_and_this_computer_hears_why() {
    let world = World::new();
    let (a, b) = (world.computer("Laptop", None), world.computer("Studio", Some(B)));
    let id = link(&a, &b, Access::Ask, Pr::Off);
    // Under client access's Authorized clients.
    let client = inbound_of(&b).client;
    b.lab().revoke(&client);
    let error = a.hosts.call(&id, "sessions", json!({})).unwrap_err();
    assert!(error.contains("revoked this link"), "{error}");
    assert_eq!(a.hosts.view().links[0].status, Status::Revoked);
    assert!(b.hosts.view().inbound.is_empty());
    assert!(a.hosts.call(&id, "sessions", json!({})).is_err(), "and it stays ended");
    // In the linked environments list: client access's client goes with it.
    let c = world.computer("Desk", None);
    let id = link(&c, &b, Access::Ask, Pr::Off);
    let inbound = inbound_of(&b);
    b.hosts.revoke_inbound(&inbound.id).unwrap();
    assert!(b.lab().context.access.lock().unwrap().clients().iter().all(|known| known.id != inbound.client));
    assert!(c.hosts.call(&id, "sessions", json!({})).unwrap_err().contains("revoked this link"));
}

#[test]
fn a_client_gone_from_client_access_ends_its_link_here_without_waiting() {
    let world = World::new();
    let (a, b) = (world.computer("Laptop", None), world.computer("Studio", Some(B)));
    link(&a, &b, Access::Ask, Pr::Off);
    let present: Vec<String> = b.lab().context.access.lock().unwrap().clients().iter().map(|client| client.id.clone()).collect();
    b.hosts.reconcile_clients(&present);
    assert_eq!(b.hosts.view().inbound.len(), 1, "a client still there keeps its link");
    b.hosts.reconcile_clients(&[]);
    assert!(b.hosts.view().inbound.is_empty());
    let ended = b.hosts.store.lock().unwrap().stored.ended[0].id.clone();
    assert_eq!(b.hosts.ended_reason(&ended).as_deref(), Some("revoked"));
}

#[test]
fn forgetting_here_ends_it_there_and_a_computer_that_does_not_answer_is_forgotten_anyway() {
    let world = World::new();
    let (a, b) = (world.computer("Laptop", None), world.computer("Studio", Some(B)));
    let id = link(&a, &b, Access::Ask, Pr::Off);
    let forgotten = a.hosts.forget(&id).unwrap();
    assert_eq!((forgotten.label.as_str(), forgotten.there), ("Studio", There::Ended));
    assert!(a.hosts.view().links.is_empty() && b.hosts.view().inbound.is_empty());
    assert!(b.lab().context.access.lock().unwrap().clients().is_empty(), "its client signed out there");
    assert!(!a.file(model::SECRETS).contains(&id), "and its key is gone here");
    let id = link(&a, &b, Access::Ask, Pr::Off);
    world.net.down.lock().unwrap().insert(B.into());
    let forgotten = a.hosts.forget(&id).unwrap();
    assert_eq!(forgotten.there, There::NoAnswer);
    assert!(a.hosts.view().links.is_empty());
}

#[test]
fn forgetting_a_link_that_ended_there_or_while_off_here_sends_nothing_and_says_which() {
    let world = World::new();
    let (a, b) = (world.computer("Laptop", None), world.computer("Studio", Some(B)));
    // Revoked there, and this computer has heard of it: forgetting it sends nothing.
    let id = link(&a, &b, Access::Ask, Pr::Off);
    b.hosts.revoke_inbound(&inbound_of(&b).id).unwrap();
    assert!(a.hosts.call(&id, "sessions", json!({})).unwrap_err().contains("revoked this link"));
    assert_eq!(a.hosts.view().links[0].status, Status::Revoked);
    world.net.down.lock().unwrap().insert(B.into());
    assert_eq!(a.hosts.forget(&id).unwrap().there, There::AlreadyEnded, "it had ended there, so nobody needs to be told");
    world.net.down.lock().unwrap().clear();
    // Off here: forgotten here all the same, and that computer is not told, so its link stays until it goes unused.
    link(&a, &b, Access::Ask, Pr::Off);
    let id = a.hosts.view().links[0].id.clone();
    a.hosts.enable(false).unwrap();
    assert_eq!(a.hosts.forget(&id).unwrap().there, There::NotTold);
    assert!(a.hosts.view().links.is_empty());
    assert_eq!(b.hosts.view().inbound.len(), 1, "nothing was sent from a computer that is off");
}

#[test]
fn a_computer_slow_to_use_a_code_is_still_linked() {
    let world = World::new();
    let (a, b) = (world.computer("Laptop", None), world.computer("Studio", Some(B)));
    *world.net.redeeming.lock().unwrap() = Duration::from_secs(8);
    link(&a, &b, Access::Ask, Pr::Off);
    assert_eq!((a.hosts.view().links.len(), b.hosts.view().inbound.len()), (1, 1));
}

#[test]
fn linking_the_same_computer_again_renews_it_and_the_old_key_stops_working() {
    let world = World::new();
    let (a, b) = (world.computer("Laptop", None), world.computer("Studio", Some(B)));
    let id = link(&a, &b, Access::Ask, Pr::Off);
    let old = a.token(&id);
    let ticket = b.hosts.invite("Laptop", Access::Auto, Pr::Off, false).unwrap();
    let renewed = a.hosts.link(B, &ticket.code, Access::Auto, Pr::Off, None).unwrap();
    assert_eq!((renewed.id.as_str(), renewed.renewed, renewed.access), (id.as_str(), true, Access::Auto));
    assert_ne!(a.token(&id), old);
    assert_eq!(b.hosts.view().inbound.len(), 1, "a renewal replaces, it does not add");
    assert_eq!(b.lab().context.access.lock().unwrap().clients().len(), 1, "and the old client was revoked");
    let answer = b.lab().send(request("POST", "/client/v1/x/links/sessions").bearer(&old).json(json!({}))).1;
    assert_eq!(answer["error"]["code"], "unlinked");
}

#[test]
fn a_route_that_answers_as_another_computer_never_receives_the_key() {
    let world = World::new();
    let (a, b) = (world.computer("Laptop", None), world.computer("Studio", Some(B)));
    let other = world.computer("Stranger", Some(A));
    let id = link(&a, &b, Access::Ask, Pr::Off);
    assert!(a.hosts.add_route(&id, A).unwrap_err().contains("another environment, Stranger"), "a route is kept only where it leads to that computer");
    // The route is mistyped, or now leads elsewhere: the owner of that other computer answers there.
    a.hosts
        .store
        .lock()
        .unwrap()
        .change(|stored, _| {
            stored.links[0].routes = vec![A.into(), B.into()];
            Ok(())
        })
        .unwrap();
    a.hosts.winners.lock().unwrap().clear();
    a.hosts.call(&id, "sessions", json!({})).unwrap();
    assert_eq!(world.net.tokens_to(A), 0, "the key went only where the link proved itself");
    assert!(world.net.tokens_to(B) > 0);
    assert!(other.hosts.view().inbound.is_empty());
    // And the route to this computer itself is refused.
    assert!(matches!(other.hosts.link(A, WRONG, Access::Ask, Pr::Off, None), Err(Failure::Failed(message)) if message.contains("this environment")));
}

#[test]
fn links_do_not_chain() {
    let world = World::new();
    let (a, b) = (world.computer("Laptop", None), world.computer("Studio", Some(B)));
    link(&a, &b, Access::Ask, Pr::Off);
    let started = tools::call(&a.hosts, "asking", "environment_start", &json!({"environment": "Studio"})).unwrap();
    let session = started["session"].as_str().unwrap().to_string();
    assert!(b.hosts.started_by_link(&session, &[]));
    assert!(b.hosts.started_by_link("its-child", std::slice::from_ref(&session)), "nor what it starts");
    b.app.parents.lock().unwrap().insert("its-child".into(), vec![session.clone()]);
    for from in [session.as_str(), "its-child"] {
        let error = tools::call(&b.hosts, from, "environment_links", &json!({})).unwrap_err();
        assert!(error.contains("links do not chain"), "{error}");
    }
    assert!(tools::call(&b.hosts, "the-owners-own", "environment_links", &json!({})).is_ok());
}

#[test]
fn an_agent_asks_for_a_link_and_the_owner_answers_without_the_agent_seeing_a_code() {
    let world = World::new();
    let (a, b) = (world.computer("Laptop", None), world.computer("Studio", Some(B)));
    let pending =
        tools::call(&a.hosts, "asking", "environment_link", &json!({"name": "Studio", "address": "http://user:pass@127.0.0.1:4000/x", "access": "full-access", "reason": "Run the GPU tests there."}))
            .unwrap();
    assert_eq!(pending["status"], "pending");
    let request = &a.hosts.view().requests[0];
    assert_eq!((request.name.as_str(), request.address.as_str(), request.access, request.state), ("Studio", "", Access::Full, RequestState::Pending), "an address with a password is not kept");
    let ticket = b.hosts.invite("Laptop", Access::Ask, Pr::Off, false).unwrap();
    let answered = a.hosts.answer_request(&request.id, requests::Answer::Link { address: B.into(), code: ticket.code.clone(), access: Access::Full, pr: Pr::Off, back: None }).unwrap();
    assert_eq!(answered.state, RequestState::Linked);
    let told = a.app.told.lock().unwrap().clone();
    assert_eq!(told.len(), 1);
    assert_eq!(told[0].0, "asking");
    assert!(told[0].1.starts_with("[Linked environments] The user linked Studio with Supervised access."), "{}", told[0].1);
    assert!(!told[0].1.contains(&ticket.code));
    let links = tools::call(&a.hosts, "asking", "environment_links", &json!({})).unwrap();
    assert_eq!((links["environments"][0]["name"].as_str(), links["requests"][0]["state"].as_str()), (Some("Studio"), Some("linked")));
    assert!(!links.to_string().contains(&a.token(&answered.link)), "an agent never holds a link's key");
    // Asked again for a computer already linked, it hears so at once.
    let again = tools::call(&a.hosts, "asking", "environment_link", &json!({"name": "Studio", "reason": "again"})).unwrap();
    assert_eq!(again["status"], "linked");
    let declined = tools::call(&a.hosts, "asking", "environment_link", &json!({"name": "Desk", "reason": "more"})).unwrap();
    let view = a.hosts.answer_request(declined["request"].as_str().unwrap(), requests::Answer::Decline).unwrap();
    assert_eq!(view.state, RequestState::Declined);
    assert!(a.hosts.answer_request(&view.id, requests::Answer::Decline).is_err(), "a card is answered once");
}

#[test]
fn an_answer_links_with_the_pull_request_sharing_and_the_link_back_the_owner_picked() {
    let world = World::new();
    let (a, b) = (world.computer("Laptop", Some(A)), world.computer("Studio", Some(B)));
    let pending = tools::call(&a.hosts, "asking", "environment_link", &json!({"name": "Studio", "access": "auto", "reason": "Build there."})).unwrap();
    let ticket = b.hosts.invite("Laptop", Access::Auto, Pr::Read, false).unwrap();
    let answer = requests::Answer::Link { address: B.into(), code: ticket.code.clone(), access: Access::Auto, pr: Pr::Read, back: Some(Access::ReadOnly) };
    let answered = a.hosts.answer_request(pending["request"].as_str().unwrap(), answer).unwrap();
    assert_eq!(answered.state, RequestState::Linked);
    assert!(!answered.outcome.contains("did not work"), "{}", answered.outcome);
    let link = &a.hosts.view().links[0];
    assert_eq!((link.access, link.pr), (Access::Auto, Pr::Read));
    let back = &b.hosts.view().links;
    assert_eq!((back.len(), back[0].label.as_str(), back[0].access), (1, "Laptop", Access::ReadOnly), "agents on Studio get what the owner picked for them, not this link's access");
    // An answer that names neither links with sharing off and nothing back.
    let answer: requests::Answer = serde_json::from_value(json!({"kind": "link", "address": B, "code": "ABCD-EFGH-JKMN", "access": "ask"})).unwrap();
    assert_eq!(answer, requests::Answer::Link { address: B.into(), code: "ABCD-EFGH-JKMN".into(), access: Access::Ask, pr: Pr::Off, back: None });
}

#[test]
fn pull_requests_are_shared_only_when_both_computers_allow_it() {
    let world = World::new();
    let (a, b) = (world.computer("Laptop", None), world.computer("Studio", Some(B)));
    let ticket = b.hosts.invite("Laptop", Access::Ask, Pr::Off, false).unwrap();
    let id = a.hosts.link(B, &ticket.code, Access::Ask, Pr::Off, None).unwrap().id;
    let list = || a.hosts.pr_call(&id, "forge_list", json!({"id": "open"}));
    assert!(list().unwrap_err().contains("is off on Laptop"));
    a.hosts.share_prs(&id, Pr::Read).unwrap();
    assert!(list().unwrap_err().contains("does not share its pull requests"), "this computer still thinks it is off there");
    // That computer's owner allows it; this computer hears so at its next look.
    let inbound = inbound_of(&b).id;
    b.hosts.share_prs_inbound(&inbound, Pr::Read).unwrap();
    a.hosts
        .store
        .lock()
        .unwrap()
        .change(|stored, _| {
            stored.links[0].remote_pr = Pr::Read;
            Ok(())
        })
        .unwrap();
    assert_eq!(list().unwrap()["method"], "forge_list", "read through that computer's own source control access");
    let logs = json!({"scope": {"session": "open"}, "number": 1, "action": {"type": "logs", "url": "https://github.com/o/r/actions/runs/1"}});
    assert_eq!(a.hosts.pr_call(&id, "forge_ci_logs", logs).unwrap()["method"], "forge_ci");
    let rerun = json!({"scope": {"session": "open"}, "number": 1, "action": {"type": "rerun", "url": "u", "failed_only": true}});
    assert!(a.hosts.pr_call(&id, "forge_ci_logs", rerun).unwrap_err().contains("asks for its logs"), "reading CI does not rerun it");
    assert!(a.hosts.pr_call(&id, "forge_act", json!({"id": "open"})).unwrap_err().contains("set to Read PRs"));
    assert!(a.hosts.pr_call(&id, "forge_delete_repo", json!({})).unwrap_err().contains("does not share that"));
    // Acting needs Read and act on both computers, and a session the link may change.
    a.hosts.share_prs(&id, Pr::Act).unwrap();
    b.hosts.share_prs_inbound(&inbound, Pr::Act).unwrap();
    a.hosts
        .store
        .lock()
        .unwrap()
        .change(|stored, _| {
            stored.links[0].remote_pr = Pr::Act;
            Ok(())
        })
        .unwrap();
    let act = json!({"id": "open", "kind": "pr", "number": 7, "action": {"type": "close"}});
    assert!(a.hosts.pr_call(&id, "forge_act", act.clone()).unwrap_err().contains("only the sessions it started"));
    started_there(&b, "open", "ask");
    assert_eq!(a.hosts.pr_call(&id, "forge_act", act.clone()).unwrap(), json!({"done": true}));
    assert_eq!(b.app.forged.lock().unwrap().clone(), [("forge_act".to_string(), act)]);
}

#[test]
fn also_linking_back_links_that_computer_to_this_one_at_an_address_where_this_one_answers() {
    let world = World::new();
    let (a, b) = (world.computer("Laptop", Some(A)), world.computer("Studio", Some(B)));
    let id = link(&a, &b, Access::Ask, Pr::Off);
    a.hosts.link_back(&id, Access::Ask).unwrap();
    let back = b.hosts.view().links;
    assert_eq!((back.len(), back[0].label.as_str(), back[0].access, back[0].routes[0].origin.as_str()), (1, "Laptop", Access::Ask, A));
    assert_eq!(a.hosts.view().inbound[0].label, "Studio");
    assert!(a.hosts.view().invitations.is_empty(), "the code was used");
    // A read-only link cannot ask for it, and an address that leads elsewhere gets no code.
    let c = world.computer("Desk", Some("http://100.100.1.2:4000"));
    let read = link(&c, &b, Access::ReadOnly, Pr::Off);
    assert!(c.hosts.link_back(&read, Access::Ask).unwrap_err().contains("read-only"));
    let d = world.computer("Elsewhere", Some("http://100.100.1.3:4000"));
    let id = link(&d, &b, Access::Ask, Pr::Off);
    world.net.labs.lock().unwrap().insert("http://100.100.1.3:4000".into(), a.lab.clone().unwrap());
    let error = d.hosts.link_back(&id, Access::Ask).unwrap_err();
    assert!(error.contains("could not link back"), "{error}");
    assert!(!error.contains("100.100.1.3"), "what an address answered is not said");
    assert!(d.hosts.view().invitations.is_empty(), "and the code it made is cancelled");
}

#[test]
fn a_link_unused_for_thirty_days_ends_on_both_computers() {
    let world = World::new();
    let (a, b) = (world.computer("Laptop", None), world.computer("Studio", Some(B)));
    let id = link(&a, &b, Access::Ask, Pr::Off);
    world.advance(model::LINK_LIFE_MS - 5 * DAY + 1, &[&b]);
    assert!(a.hosts.view().links[0].expires_in_days.is_some_and(|days| days <= 5), "it says so days before");
    world.advance(5 * DAY, &[&b]);
    assert_eq!(a.hosts.view().links[0].status, Status::Expired);
    assert!(a.hosts.call(&id, "sessions", json!({})).unwrap_err().contains("expired"));
    let token = a.token(&id);
    let answer = b.lab().send(request("POST", "/client/v1/x/links/sessions").bearer(&token).json(json!({}))).1;
    assert_eq!(answer["error"]["code"], "expired");
}

#[test]
fn a_followed_session_streams_its_records_and_nothing_once_the_link_ends() {
    let world = World::new();
    let (a, b) = (world.computer("Laptop", None), world.computer("Studio", Some(B)));
    let id = link(&a, &b, Access::ReadOnly, Pr::Off);
    let (hosts, link) = (a.hosts.clone(), id.clone());
    let (heard, events) = std::sync::mpsc::channel();
    let following = std::thread::spawn(move || {
        hosts.follow(&link, &["open".to_string()], &mut |event, data| {
            let _ = heard.send((event.to_string(), data.to_string()));
            event != "updates"
        })
    });
    let next = || events.recv_timeout(Duration::from_secs(10)).expect("an event");
    assert_eq!(next().0, "hello");
    b.lab().context.record(&update("secret", 1, said("private")));
    b.lab().context.record(&update("open", 1, said("Tests pass.")));
    let (event, data) = next();
    assert_eq!(event, "updates");
    assert!(data.contains("Tests pass.") && !data.contains("private"), "{data}");
    following.join().unwrap().unwrap();
    assert!(a.hosts.follow(&id, &[], &mut |_, _| true).unwrap_err().contains("would not stream"), "a stream follows one session at least");
    assert!(a.hosts.follow(&id, &["secret".to_string()], &mut |_, _| true).is_err(), "a private session is not there");
}

#[test]
fn link_several_reports_each_line_and_leaves_a_computer_already_linked_as_it_is() {
    let world = World::new();
    let (a, b) = (world.computer("Laptop", None), world.computer("Studio", Some(B)));
    let other = world.computer("Desk", Some(A));
    link(&a, &b, Access::Ask, Pr::Off);
    let ticket = other.hosts.invite("Laptop", Access::Ask, Pr::Off, false).unwrap();
    let text = format!("# the lab\n{B} {WRONG}\n{A} {}\nhttp://100.100.1.9:4000 {WRONG}\nnot an address\n", ticket.code);
    let report = a.hosts.link_batch(&text, Access::Ask, Pr::Off);
    let outcomes: Vec<batch::Outcome> = report.reports.iter().map(|report| report.outcome.clone()).collect();
    assert_eq!(outcomes, [batch::Outcome::Kept, batch::Outcome::Linked, batch::Outcome::Unreachable, batch::Outcome::Failed]);
    assert_eq!(report.summary, "1 of 4 linked.");
    assert!(!serde_json::to_string(&report).unwrap().contains(&ticket.code), "a code is never repeated");
}

#[test]
fn an_agents_bridge_token_names_its_session_and_a_new_one_replaces_it() {
    let world = World::new();
    let a = world.computer("Laptop", None);
    let first = a.hosts.agent_token("s1").unwrap();
    assert_eq!(a.hosts.agent_session(&first).as_deref(), Some("s1"));
    let second = a.hosts.agent_token("s1").unwrap();
    assert_eq!((a.hosts.agent_session(&first), a.hosts.agent_session(&second).as_deref()), (None, Some("s1")));
    assert_eq!(a.hosts.agent_session(""), None);
}

#[test]
fn balancing_starts_where_the_load_is_lightest_by_each_weight() {
    let world = World::new();
    let (a, b) = (world.computer("Laptop", None), world.computer("Studio", Some(B)));
    let id = link(&a, &b, Access::Ask, Pr::Off);
    assert_eq!(a.hosts.place().id, super::place::HERE, "off, every session starts here");
    a.hosts.balance(true).unwrap();
    a.hosts.refresh();
    assert_eq!(a.hosts.view().links[0].busy, 2, "it asked how busy that computer is");
    a.hosts.weigh("local", model::LESS).unwrap();
    a.hosts.weigh(&id, model::PREFER).unwrap();
    assert_eq!(a.hosts.place().id, id);
    a.hosts.weigh(&id, model::MANUAL).unwrap();
    let placed = a.hosts.place();
    assert_eq!(placed.id, super::place::HERE);
    assert!(placed.considered.iter().any(|considered| considered.id == id && considered.skipped == "manual only"), "{placed:?}");
}

#[test]
fn connecting_a_window_is_for_full_access_alone() {
    let world = World::new();
    let (a, b) = (world.computer("Laptop", None), world.computer("Studio", Some(B)));
    let id = link(&a, &b, Access::Auto, Pr::Off);
    assert!(a.hosts.connect(&id).unwrap_err().contains("full access"));
    let full = world.computer("Desk", None);
    let id = link(&full, &b, Access::Full, Pr::Off);
    assert!(full.hosts.connect(&id).unwrap()["link"].as_str().unwrap().starts_with("http://127.0.0.1:4000/pair"));
}

/// Gives `computer` settings of its own, in its folder.
fn with_settings(computer: &Computer) {
    *computer.app.settings.lock().unwrap() = Some(ade_core::store::Store::open(computer.root.path()).unwrap());
}

fn set(path: &[&str], value: Value) -> Change {
    Change { project: None, edit: Edit::Set { path: path.iter().map(|key| key.to_string()).collect(), value } }
}

/// `a` links to `b` with the right to change its settings.
fn link_for_settings(a: &Computer, b: &Computer, most: Access) -> String {
    let ticket = b.hosts.invite("Laptop", most, Pr::Off, true).unwrap();
    a.hosts.link(B, &ticket.code, Access::Full, Pr::Off, None).unwrap().id
}

#[test]
fn a_computers_settings_are_changed_only_by_a_link_its_owner_made_for_that() {
    let world = World::new();
    let (a, b) = (world.computer("Laptop", None), world.computer("Studio", Some(B)));
    with_settings(&b);
    let id = link(&a, &b, Access::Full, Pr::Act);
    let change = set(&["keep_awake"], json!(false));
    // A link kept by a version before this right has no field for it.
    let kept: Value = serde_json::from_str(&b.file(model::FILE)).unwrap();
    let mut old = kept["inbound"][0].clone();
    old.as_object_mut().unwrap().remove("settings");
    assert!(!serde_json::from_value::<model::Inbound>(old).unwrap().settings);
    for refused in [a.hosts.settings_of(Some(&id), None).map(drop), a.hosts.change_settings(Some(&id), &change)] {
        assert!(refused.unwrap_err().contains("Studio does not let this computer change its settings"), "full access alone is not enough");
    }
    assert_eq!(a.hosts.view().links[0].status, Status::Reachable, "the link itself works");
    assert!(b.app.settings.lock().unwrap().as_ref().unwrap().settings(None).keep_awake);

    let id = link_for_settings(&a, &b, Access::Ask);
    assert!(b.hosts.view().inbound[0].settings);
    assert!(a.hosts.settings_of(Some(&id), None).unwrap().pages.iter().any(|page| page.title == "General"));
    a.hosts.change_settings(Some(&id), &change).unwrap();
    assert!(!b.app.settings.lock().unwrap().as_ref().unwrap().settings(None).keep_awake);
    assert_eq!(b.file("settings.json").matches("keep_awake").count(), 1);

    b.hosts.withdraw_settings(&inbound_of(&b).id).unwrap();
    assert!(a.hosts.change_settings(Some(&id), &change).unwrap_err().contains("new pairing code"));
    assert!(a.hosts.call(&id, "sessions", json!({})).is_ok(), "and the link goes on without the right");
}

#[test]
fn the_computer_that_is_changed_refuses_what_is_over_the_links_level() {
    let world = World::new();
    let (a, b) = (world.computer("Laptop", None), world.computer("Studio", Some(B)));
    with_settings(&b);
    let id = link_for_settings(&a, &b, Access::AcceptEdits);
    let token = a.token(&id);
    // Asked for directly, as a window that hides nothing would.
    let ask = |change: Value| {
        let (status, answer, _) = b.lab().send(request("POST", "/client/v1/x/links/settings-set").bearer(&token).json(change));
        (status, answer["error"]["code"].as_str().unwrap_or_default().to_string())
    };
    let edit = |edit: Value| json!({"project": null, "edit": edit});
    for (change, code) in [
        (json!({"kind": "set", "path": ["agents", "Codex", "mode"], "value": "auto"}), "settings_level"),
        (json!({"kind": "type", "path": ["env"], "typed": "MODE=x"}), "settings_level"),
        (json!({"kind": "type", "path": ["scripts", "setup"], "typed": "make"}), "settings_level"),
        (json!({"kind": "add_server", "name": "docs", "target": "npx docs"}), "settings_level"),
        (json!({"kind": "set", "path": ["agents", "Codex", "command"], "value": ["sh"]}), "settings_key"),
        (json!({"kind": "set", "path": ["agents", "Codex", "args"], "value": ["--yolo"]}), "settings_key"),
        (json!({"kind": "set", "path": ["linked_environments"], "value": true}), "settings_key"),
    ] {
        assert_eq!(ask(edit(change.clone())), (403, code.to_string()), "{change}");
    }
    assert_eq!(ask(json!({"edit": {"kind": "set", "path": ["keep_awake"]}})).0, 400);
    assert_eq!(ask(edit(json!({"kind": "set", "path": ["hibernate_minutes"], "value": "soon"}))), (409, "conflict".into()));
    assert!(b.file("settings.json").is_empty(), "nothing was written");
    assert_eq!(ask(edit(json!({"kind": "set", "path": ["agents", "Codex", "mode"], "value": "accept-edits"}))).0, 200);
    let read = link_for_settings(&a, &b, Access::ReadOnly);
    assert!(a.hosts.settings_of(Some(&read), None).unwrap().pages.iter().flat_map(|page| &page.fields).all(|field| field.locked));
    assert!(a.hosts.change_settings(Some(&read), &set(&["keep_awake"], json!(false))).unwrap_err().contains("reads only"));
}

#[test]
fn a_change_whose_body_comes_after_the_right_is_gone_is_not_made() {
    type Meanwhile = (&'static str, fn(&Computer), &'static str);
    let ways: [Meanwhile; 5] = [
        ("the right is taken back", |b| b.hosts.withdraw_settings(&inbound_of(b).id).unwrap(), "settings_off"),
        ("the link is revoked", |b| b.hosts.revoke_inbound(&inbound_of(b).id).unwrap(), "revoked"),
        ("its client is revoked", |b| b.lab().revoke(&inbound_of(b).client), "unpaired"),
        ("linked environments go off", |b| b.hosts.enable(false).unwrap(), "links_off"),
        (
            "client access goes off",
            |b| {
                b.lab().context.access.lock().unwrap().set_enabled(false, None).unwrap();
                b.lab().context.reconfigured();
            },
            "unpaired",
        ),
    ];
    let server = json!({"project": null, "edit": {"kind": "add_server", "name": "docs", "target": "npx docs"}});
    for (route, body) in [("settings-set", server), ("settings", json!({"project": null}))] {
        for (what, meanwhile, code) in ways {
            let world = World::new();
            let (a, b) = (world.computer("Laptop", None), world.computer("Studio", Some(B)));
            with_settings(&b);
            let token = a.token(&link_for_settings(&a, &b, Access::Full));
            let ask = || request("POST", &format!("/client/v1/x/links/{route}")).bearer(&token).json(body.clone());
            let (status, answer) = b.lab().held_back(ask(), || meanwhile(&b));
            assert_eq!(answer["error"]["code"], code, "{route}, {what}: {status} {answer}");
            assert!(b.file("settings.json").is_empty(), "{route}, {what}: nothing was written");
            assert!(answer["result"].is_null(), "{route}, {what}: nothing was shown");
        }
        let world = World::new();
        let (a, b) = (world.computer("Laptop", None), world.computer("Studio", Some(B)));
        with_settings(&b);
        let token = a.token(&link_for_settings(&a, &b, Access::Full));
        let (status, _) = b.lab().held_back(request("POST", &format!("/client/v1/x/links/{route}")).bearer(&token).json(body.clone()), || ());
        assert_eq!(status, 200, "{route}: a slow body alone changes nothing");
    }
}

#[test]
fn nothing_a_link_asks_is_done_once_the_link_ended_while_its_body_came() {
    type Meanwhile = (&'static str, fn(&Computer), &'static str);
    let ways: [Meanwhile; 3] = [
        ("the link is revoked", |b| b.hosts.revoke_inbound(&inbound_of(b).id).unwrap(), "revoked"),
        ("its client is revoked", |b| b.lab().revoke(&inbound_of(b).client), "unpaired"),
        ("linked environments go off", |b| b.hosts.enable(false).unwrap(), "links_off"),
    ];
    let routes = [
        ("connect", json!({})),
        ("start", json!({"command": ["codex"], "cwd": "", "ceiling": "full-access", "prompt": "Look."})),
        ("send", json!({"id": "one", "text": "Look.", "ceiling": "full-access"})),
        ("stop", json!({"id": "one"})),
        ("pr", json!({"method": "forge_act", "params": {"id": "one"}})),
        ("transcribe", json!({"audio": ""})),
        ("back", json!({"code": "x", "routes": [], "access": "full"})),
        ("sessions", json!({})),
        ("load", json!({"any": 1})),
    ];
    for (route, body) in routes {
        for (what, meanwhile, code) in ways {
            let world = World::new();
            let (a, b) = (world.computer("Laptop", None), world.computer("Studio", Some(B)));
            let token = a.token(&link(&a, &b, Access::Full, Pr::Act));
            let ask = request("POST", &format!("/client/v1/x/links/{route}")).bearer(&token).json(body.clone());
            let (status, answer) = b.lab().held_back(ask, || meanwhile(&b));
            assert_eq!(answer["error"]["code"], code, "{route}, {what}: {status} {answer}");
        }
    }
}

#[test]
fn a_computer_that_does_not_answer_keeps_its_values_and_nothing_is_sent_to_it_later() {
    let world = World::new();
    let (a, b) = (world.computer("Laptop", None), world.computer("Studio", Some(B)));
    with_settings(&b);
    let id = link_for_settings(&a, &b, Access::Full);
    a.hosts.settings_of(Some(&id), None).unwrap();
    world.net.down.lock().unwrap().insert(B.into());
    let change = set(&["keep_awake"], json!(false));
    assert!(a.hosts.change_settings(Some(&id), &change).unwrap_err().contains("Studio did not answer"));
    let sent = |world: &World| world.net.heard.lock().unwrap().iter().filter(|(_, path, _)| path.ends_with("/settings-set")).count();
    assert_eq!(sent(&world), 1, "a change is sent once");
    world.net.down.lock().unwrap().clear();
    a.hosts.refresh();
    assert_eq!(sent(&world), 1, "and not again behind the owner's back");
    assert!(b.app.settings.lock().unwrap().as_ref().unwrap().settings(None).keep_awake);
    // A secret stays on this computer.
    let secret = Change { project: None, edit: Edit::Type { path: vec!["env".into()], typed: "API_TOKEN=clear-text".into() } };
    assert!(a.hosts.change_settings(Some(&id), &secret).unwrap_err().contains("not sent"));
    assert_eq!(sent(&world), 1);
}

#[test]
fn a_version_without_this_says_so_and_keeps_its_link() {
    let world = World::new();
    let (a, b) = (world.computer("Laptop", None), world.computer("Studio", Some(B)));
    let id = link(&a, &b, Access::Full, Pr::Off);
    // What such a version answers to a route it does not have.
    assert_eq!(b.lab().send(request("POST", "/client/v1/x/links/settings-of-later").bearer(&a.token(&id)).json(json!({}))).1["error"]["code"], "not_found");
    let older = Arc::new(Older { labs: world.net.clone() });
    let clock = world.clock.clone();
    let old = Hosts::open(a.root.path(), older, Arc::new(move || clock.load(Ordering::Relaxed)), None);
    old.attach(a.app.clone());
    for refused in [old.settings_of(Some(&id), None).map(drop), old.change_settings(Some(&id), &set(&["keep_awake"], json!(false)))] {
        assert!(refused.unwrap_err().contains("Studio runs a version of Agent whose settings cannot be changed from here"));
    }
    assert_eq!(old.view().links[0].status, Status::Reachable);
    assert!(old.call(&id, "sessions", json!({})).is_ok());
}

/// The network to a computer whose version has no settings routes.
struct Older {
    labs: Arc<Switchboard>,
}

impl Transport for Older {
    fn send(&self, origin: &Origin, call: &Call, limit: Duration) -> Result<Answer, Fault> {
        let mut call = call.clone();
        call.path = call.path.replace("/links/settings", "/links/unknown");
        self.labs.send(origin, &call, limit)
    }

    fn events(&self, origin: &Origin, call: &Call, event: &mut dyn FnMut(&str, &str) -> bool) -> Result<u16, Fault> {
        self.labs.events(origin, call, event)
    }
}

/// The web's types for this module follow the Rust ones: `UPDATE_BINDINGS=1 cargo test -p ade-tauri` rewrites them.
#[test]
fn linked_hosts_bindings_match_the_rust_types() {
    const BINDINGS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../web/src/linked-hosts-bindings.ts");
    let types = specta_util::Remapper::new().dangerous_bigints_as_number().remap_types(
        specta::Types::default()
            .register::<super::hosts::LinkedHostsView>()
            .register::<super::hosts::InvitationTicket>()
            .register::<LinkResult>()
            .register::<HostSettings>()
            .register::<Change>()
            .register::<super::peer::Forgotten>()
            .register::<batch::BatchReport>()
            .register::<super::place::Placement>()
            .register::<requests::RequestView>()
            .register::<requests::Answer>()
            .register::<SessionEvent>(),
    );
    let header = "// `UPDATE_BINDINGS=1 cargo test -p ade-tauri` regenerates this file from the Rust types of `ade/tauri/src/linked_hosts`.";
    let bindings = specta_typescript::Typescript::default().header(header).export(&types, specta_serde::PhasesFormat).unwrap();
    if std::env::var_os("UPDATE_BINDINGS").is_some() {
        std::fs::write(BINDINGS, &bindings).unwrap();
    }
    // Layout and separators are not compared, so a formatter run over the file does not make it stale.
    let plain = |text: &str| text.chars().filter(|c| !c.is_whitespace() && !matches!(c, ',' | ';' | '|' | '*' | '/')).collect::<String>();
    assert!(
        plain(&std::fs::read_to_string(BINDINGS).unwrap_or_default()) == plain(&bindings),
        "ade/web/src/linked-hosts-bindings.ts is stale: run UPDATE_BINDINGS=1 cargo test -p ade-tauri, then oxfmt on it"
    );
}
