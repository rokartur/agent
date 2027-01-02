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

use crate::client_access::testing::{Lab, NOW, request};
use crate::client_access::{End, Outcome, Scope};

use super::access::Access;
use super::address::Origin;
use super::batch;
use super::devices::{Device, Devices};
use super::hosts::{App, Hosts, LinkResult, SessionEvent, Sharing, Ticket};
use super::inbound::Links;
use super::model::{self, Pr};
use super::peer::Failure;
use super::requests;
use super::settings::{self, Change, HostSettings};
use super::wire::{self, Answer, Call, Fault, Transport};

mod agent_updates;
mod owner;

/// B, the computer worked on: client access's own address in the lab.
const B: &str = "http://127.0.0.1:4000";
/// A, when it is worked on too: a tailnet address it declared.
const A: &str = "http://100.100.1.1:4000";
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
    /// What it was asked about its agents' CLIs.
    updates: Mutex<Vec<Value>>,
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

    fn devices(&self) -> Devices {
        let access = &self.lab.as_ref().expect("a computer with client access").context.access;
        let device = |client: &crate::client_access::Client| Device {
            id: client.id.clone(),
            label: client.label.clone(),
            device: client.device.clone(),
            kind: client.kind.clone(),
            created: client.created,
            last_seen: client.last_seen,
            connected: 0,
        };
        Devices { now: NOW, devices: access.lock().unwrap().clients().iter().map(device).collect() }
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

    fn agent_updates(&self, request: &Value) -> Result<Value, String> {
        self.updates.lock().unwrap().push(request.clone());
        Ok(match request["action"].as_str() {
            Some("read") => json!({"checks": true, "automatic": false, "seconds": 0, "skip": [], "locked": false}),
            Some("rows") => json!({"busy": false, "problem": "", "rows": [{"id": "codex", "current": "0.9.0", "source": "npm", "updated": true}, {"id": "pi", "current": "1.0.0"}]}),
            _ => json!({}),
        })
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

/// Pairs a device with `computer` and returns its client id and token.
fn paired(computer: &Computer) -> (String, String) {
    let before: Vec<String> = computer.app.devices().devices.into_iter().map(|device| device.id).collect();
    let token = computer.lab().paired(&[Scope::Read, Scope::Operate]);
    let id = computer.app.devices().devices.into_iter().map(|device| device.id).find(|id| !before.contains(id)).expect("the device just paired");
    (id, token)
}

#[test]
fn a_lost_device_is_revoked_from_a_linked_computer_with_that_right() {
    let world = World::new();
    let (a, b) = (world.computer("Laptop", None), world.computer("Studio", Some(B)));
    let ticket = b.hosts.invite("Laptop", Access::Full, Pr::Off, true).unwrap();
    let id = a.hosts.link(B, &ticket.code, Access::Full, Pr::Off, None).unwrap().id;
    let (phone, token) = paired(&b);
    assert_eq!(b.lab().call(&token, "sessions", json!({})).0, 200);

    let told = a.hosts.devices_of(&id).unwrap();
    assert_eq!(told.devices.iter().map(|device| device.id.as_str()).collect::<Vec<_>>(), [phone.as_str()], "the link itself is not one of them");
    assert!(!serde_json::to_string(&told).unwrap().contains(&token), "no token is told");
    let own = inbound_of(&b).client;
    assert!(a.hosts.revoke_device(&id, &own).unwrap_err().contains("Unlink it instead"));

    a.hosts.revoke_device(&id, &phone).unwrap();
    assert_eq!(b.lab().call(&token, "sessions", json!({})).0, 401, "the device is cut off");
    assert!(a.hosts.devices_of(&id).unwrap().devices.is_empty(), "and the link still works");

    world.net.down.lock().unwrap().insert(B.into());
    a.hosts.winners.lock().unwrap().clear();
    assert!(a.hosts.revoke_device(&id, &phone).is_err(), "a computer that does not answer is never said to be done");
}

#[test]
fn a_link_without_the_right_sees_no_device_and_one_below_full_access_revokes_none() {
    let world = World::new();
    let (a, b) = (world.computer("Laptop", None), world.computer("Studio", Some(B)));
    let (phone, token) = paired(&b);
    let id = link(&a, &b, Access::Full, Pr::Off);
    assert!(a.hosts.devices_of(&id).unwrap_err().contains("does not let this computer"));
    assert!(a.hosts.revoke_device(&id, &phone).is_err());

    let limited = world.computer("Desk", None);
    let ticket = b.hosts.invite("Desk", Access::Auto, Pr::Off, true).unwrap();
    let id = limited.hosts.link(B, &ticket.code, Access::Full, Pr::Off, None).unwrap().id;
    assert_eq!(limited.hosts.devices_of(&id).unwrap().devices.iter().filter(|device| device.id == phone).count(), 1);
    assert!(limited.hosts.revoke_device(&id, &phone).unwrap_err().contains("full access"));
    assert_eq!(b.lab().call(&token, "sessions", json!({})).0, 200, "the phone still works");
}

/// The web's types for this module follow the Rust ones: `UPDATE_BINDINGS=1 cargo test -p ade-host` rewrites them.
#[test]
fn linked_hosts_bindings_match_the_rust_types() {
    const BINDINGS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../web/src/linked-hosts-bindings.ts");
    let types = specta_util::Remapper::new().dangerous_bigints_as_number().remap_types(
        specta::Types::default()
            .register::<super::hosts::LinkedHostsView>()
            .register::<super::hosts::InvitationTicket>()
            .register::<LinkResult>()
            .register::<HostSettings>()
            .register::<Devices>()
            .register::<Change>()
            .register::<super::peer::Forgotten>()
            .register::<batch::BatchReport>()
            .register::<super::place::Placement>()
            .register::<requests::RequestView>()
            .register::<requests::Answer>()
            .register::<SessionEvent>(),
    );
    let header = "// `UPDATE_BINDINGS=1 cargo test -p ade-host` regenerates this file from the Rust types of `ade/host/src/linked_hosts`.";
    let bindings = specta_typescript::Typescript::default().header(header).export(&types, specta_serde::PhasesFormat).unwrap();
    if std::env::var_os("UPDATE_BINDINGS").is_some() {
        std::fs::write(BINDINGS, &bindings).unwrap();
    }
    // Layout and separators are not compared, so a formatter run over the file does not make it stale.
    let plain = |text: &str| text.chars().filter(|c| !c.is_whitespace() && !matches!(c, ',' | ';' | '|' | '*' | '/')).collect::<String>();
    assert!(
        plain(&std::fs::read_to_string(BINDINGS).unwrap_or_default()) == plain(&bindings),
        "ade/web/src/linked-hosts-bindings.ts is stale: run UPDATE_BINDINGS=1 cargo test -p ade-host, then oxfmt on it"
    );
}
