//! Another computer working on this one, through client access (`client_access::mount`), under
//! `/client/v1/x/links/`. Admission by address is client access's; then:
//!
//! - `GET hello` says which environment this is. `POST redeem` trades an invitation's code, made here by the owner,
//!   for a link: client access redeems the code as a client of kind `link`, and the other computer gets a token of
//!   this module's, never the client access token. So it reaches this computer only through these routes, which
//!   apply what the owner allowed the link, and never through client access's own calls.
//! - `POST prove` answers a challenge with a proof only the two computers can make, so the other computer sends its
//!   token only to a route that leads here.
//! - Everything else carries the link's token. It works while the client access client it stands for does:
//!   revoking that client, under Authorized clients or in the linked environments list, ends the link at once.
//!
//! Below full access a link changes only the sessions it started here. A session it starts runs with `max_mode` set
//! to the tighter of the link's access and the mode of the session that asked, which the app enforces for every
//! prompt and change of mode; and what it sends is text for the agent, never one of the agent's commands. A link
//! never answers what an agent asks (a permission, a question): there is no route for it. And a session a link started
//! gets no link tools itself, so links do not chain.

use std::io::Read;
use std::sync::Arc;
use std::sync::mpsc::RecvTimeoutError;
use std::time::Duration;

use base64::Engine as _;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

use crate::client_access::{Client, Follow, Gate, Head, Item, Outcome, Reply, Response, Routes, Scope, write_event};

use super::access::{self, Access};
use super::hosts::Hosts;
use super::model::{self, Inbound, Pr};
use super::peer::{BASE, PROTOCOL};
use super::settings::{self, Change};
use super::{agent_updates, devices, pr, secret};

/// A prompt may be long; nothing else comes near this.
const MAX_BODY: usize = 1024 * 1024;
const MAX_SMALL: usize = 16 * 1024;
/// A recording, five minutes and a little of 16 kHz speech in base64.
const MAX_RECORDING: usize = 16 * 1024 * 1024;
/// A quiet stream is written to this often.
const PING: Duration = Duration::from_secs(15);
/// How many sessions one stream follows.
const MAX_FOLLOWED: usize = 32;
/// How long linking back may take, every address tried; the asking computer waits for the answer.
const BACK_TIME: Duration = Duration::from_secs(30);

pub struct Links {
    hosts: Arc<Hosts>,
}

impl Links {
    pub fn new(hosts: Arc<Hosts>) -> Links {
        Links { hosts }
    }
}

fn answer(response: Response) -> Outcome {
    Outcome::Answer(response)
}

fn not_found() -> Response {
    Response::error(404, "not_found", "There is nothing at this address.")
}

/// Off here, or kept off by the policy: nothing is read, and the other computer hears why, to say so.
fn links_off() -> Response {
    Response::error(404, "links_off", "Linked environments are off on this computer.")
}

fn not_allowed(allow: &'static str) -> Outcome {
    answer(Response::error(405, "method_not_allowed", "This address does not take that kind of request.").with("Allow", allow))
}

/// Why a token does not work, as the other computer hears it and keeps it.
fn unauthorized(reason: &str) -> Response {
    let (code, message) = match reason {
        "revoked" => ("revoked", "This computer's owner revoked the link. Link again with a new pairing code from this computer."),
        "expired" => ("expired", "The link was not used for 30 days, so it ended. Link again with a new pairing code from this computer."),
        "unlinked" => ("unlinked", "This link was replaced or removed on this computer. Link again with a new pairing code from it."),
        _ => ("unknown", "This computer does not know this link."),
    };
    Response::error(401, code, message).with("WWW-Authenticate", "Bearer")
}

fn forbidden(code: &str, message: &str) -> Response {
    Response::error(403, code, message)
}

fn read<T: DeserializeOwned>(head: &mut Head, body: &mut dyn Read, limit: usize) -> Result<T, Response> {
    parse(&head.body(body, limit)?)
}

fn parse<T: DeserializeOwned>(body: &[u8]) -> Result<T, Response> {
    let value = crate::client_access::http::object(body)?;
    serde_json::from_value(value).map_err(|error| Response::error(400, "invalid", &format!("The parameters do not read: {error}.")))
}

fn replied(reply: Result<Reply, Response>) -> Result<Value, Response> {
    match reply? {
        Reply::Json(value) => Ok(value),
        Reply::Bytes(_) => Err(Response::error(500, "failed", "This computer answered with a file where it should not.")),
    }
}

fn result(value: Result<Value, Response>) -> Outcome {
    answer(value.map_or_else(|refused| refused, |value| Response::result(&value)))
}

/// The link's client with operating added for one call, after this module's own checks. The client stored in
/// client access reads only, so its token alone could never operate.
fn operator(client: &Client) -> Client {
    let mut client = client.clone();
    if !client.allows(Scope::Operate) {
        client.scopes.push(Scope::Operate.name().to_string());
    }
    client
}

/// An item of a stream other than a burst of records.
fn write_item(out: &mut dyn std::io::Write, item: Item) -> std::io::Result<()> {
    match item {
        Item::Record(record) => write_event(out, "updates", &format!("[{record}]")),
        Item::Sessions => write_event(out, "sessions", "{}"),
        Item::Prompt(outcome) => write_event(out, "prompt", &outcome),
    }
}

fn is_environment(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

/// A session's mode picker as the app holds it now, from its records: the last configuration's, with the modes the
/// agent switched to since. None when its agent reported none.
fn mode_option(records: &[Value]) -> Option<Value> {
    let mut option: Option<Value> = None;
    for record in records {
        let event = &record["event"];
        match event["type"].as_str().unwrap_or_default() {
            "replay" | "handoff" => option = None,
            "config" => option = event["options"].as_array().and_then(|options| options.iter().find(|option| option["category"] == "mode")).cloned(),
            "mode" => {
                if let (Some(option), Some(id)) = (option.as_mut(), event["id"].as_str()) {
                    option["current"] = json!(id);
                }
            }
            _ => {}
        }
    }
    option
}

/// A link sends the agent text, never one of the agent's own commands or a line for its shell (`access::is_command`):
/// a link never answers or acts in a session, and a command of its own may allow tools without asking.
fn commands_refused(text: &str, done: &str) -> Result<(), Response> {
    if access::is_command(text) {
        return Err(forbidden("command", &format!("A link sends the agent text, not a command (a message that starts with /name or !): a command may do more than the link allows. {done}")));
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Redeem {
    code: String,
    environment: String,
    name: String,
    #[serde(default)]
    access: Option<Access>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Prove {
    link: String,
    nonce: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Records {
    id: String,
    #[serde(default)]
    after: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Start {
    /// An agent's command line as this computer knows it; empty for its default.
    #[serde(default)]
    command: Vec<String>,
    /// A project of this computer, or empty for a scratch folder.
    #[serde(default)]
    cwd: String,
    /// The mode of the session that asked, on the other computer.
    ceiling: String,
    #[serde(default, rename = "requestId")]
    request_id: Option<String>,
    #[serde(default)]
    prompt: String,
    #[serde(default)]
    key: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Message {
    id: String,
    text: String,
    ceiling: String,
    #[serde(default)]
    key: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Session {
    id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Followed {
    sessions: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Back {
    code: String,
    routes: Vec<String>,
    access: Access,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Revoked {
    client: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    #[serde(default)]
    project: Option<String>,
}

fn yes() -> bool {
    true
}

/// A recording to transcribe. What a later version adds is passed over, not refused.
#[derive(Deserialize)]
struct Recording {
    /// The WAV file in base64.
    audio: String,
    #[serde(default)]
    language: String,
    #[serde(default)]
    translate: bool,
    #[serde(default = "yes")]
    silence_filtering: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PrCall {
    method: String,
    #[serde(default)]
    params: Value,
}

impl Routes for Links {
    fn kind(&self) -> &'static str {
        "link"
    }

    fn owns(&self, path: &str) -> bool {
        path.starts_with(BASE)
    }

    fn handle(&self, gate: &Gate<'_>, head: &mut Head, body: &mut dyn Read) -> Outcome {
        if self.hosts.active().is_err() {
            return answer(links_off());
        }
        let name = head.path.strip_prefix(BASE).unwrap_or_default().to_string();
        match (head.method.as_str(), name.as_str()) {
            ("GET" | "HEAD", "hello") => answer(Response::result(&json!({"environment": self.hosts.environment(), "name": self.hosts.name(), "protocol": PROTOCOL}))),
            (_, "hello") => not_allowed("GET"),
            ("POST", "redeem") => answer(self.redeem(gate, head, body)),
            ("POST", "prove") => answer(self.prove(head, body)),
            ("POST", _) => self.authorized(gate, head, body, &name),
            _ => not_allowed("POST"),
        }
    }
}

impl Links {
    fn redeem(&self, gate: &Gate<'_>, head: &mut Head, body: &mut dyn Read) -> Response {
        let request: Redeem = match read(head, body, MAX_SMALL) {
            Ok(request) => request,
            Err(refused) => return refused,
        };
        if self.hosts.active().is_err() {
            return links_off();
        }
        let now = gate.now();
        if let Err(seconds) = self.hosts.attempt(now) {
            return Response::error(429, "rate_limited", "Too many wrong codes. Wait a moment, then try again.").with("Retry-After", seconds.to_string());
        }
        if !is_environment(&request.environment) {
            return Response::error(400, "invalid", "The environment id does not read.");
        }
        if request.environment == self.hosts.environment() {
            return Response::error(409, "self", "That address is this environment.");
        }
        let Some(invitation) = self.hosts.invitation_of(&request.code, now) else {
            self.hosts.wrong_code(now);
            return forbidden("invalid_code", "This code does not work. A code links one computer, once, within five minutes. Make a new one in Settings → Linked environments on this computer.");
        };
        let name = model::plain(&request.name);
        let (client, client_token) = match gate.redeem(&request.code, &name, "link") {
            Ok(paired) => paired,
            Err(refused) => {
                if refused.status == 403 {
                    self.hosts.take_invitation(&invitation.id);
                }
                return refused;
            }
        };
        self.hosts.take_invitation(&invitation.id);
        let access = access::granted(request.access.unwrap_or(invitation.access), invitation.access);
        let made = secret::token().and_then(|token| Ok((token, secret::id()?)));
        let (token, id) = match made {
            Ok(made) => made,
            Err(reason) => {
                let _ = gate.sign_out(&client);
                return Response::error(500, "failed", &reason);
            }
        };
        let label = if name.is_empty() { client.label.clone() } else { name };
        let inbound = Inbound {
            id,
            client: client.id.clone(),
            environment: request.environment,
            label,
            access,
            pr: invitation.pr,
            settings: invitation.settings,
            token_sha256: token.digest(),
            created: now,
            used: now,
            started: Vec::new(),
            extra: Map::new(),
        };
        if let Err(reason) = self.hosts.add_inbound(inbound.clone(), &client_token) {
            let _ = gate.sign_out(&client);
            return Response::error(500, "failed", &ade_core::log::redact(&reason));
        }
        Response::result(&json!({
            "link": inbound.id,
            "token": token.expose(),
            "environment": self.hosts.environment(),
            "name": self.hosts.name(),
            "access": access,
            "pr": invitation.pr,
            "expires": now + model::LINK_LIFE_MS,
        }))
    }

    fn prove(&self, head: &mut Head, body: &mut dyn Read) -> Response {
        let request: Prove = match read(head, body, MAX_SMALL) {
            Ok(request) => request,
            Err(refused) => return refused,
        };
        if !(16..=128).contains(&request.nonce.len()) || !request.nonce.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
            return Response::error(400, "invalid", "A challenge is 16 to 128 letters and digits.");
        }
        match self.hosts.inbound_by_id(&request.link) {
            Some(inbound) => Response::result(&json!({"environment": self.hosts.environment(), "name": self.hosts.name(), "proof": secret::proof(&inbound.token_sha256, &request.nonce)})),
            None => match self.hosts.ended_reason(&request.link) {
                Some(reason) => unauthorized(&reason),
                None => Response::error(404, "not_found", "This computer has no such link."),
            },
        }
    }

    fn authorized(&self, gate: &Gate<'_>, head: &mut Head, body: &mut dyn Read, name: &str) -> Outcome {
        let Some(token) = head.bearer().and_then(secret::Token::presented) else { return answer(unauthorized("unknown")) };
        let (inbound, client_token) = match self.hosts.inbound_of(token.expose()) {
            Ok(found) => found,
            Err(reason) => return answer(unauthorized(reason)),
        };
        // The client access client it stands for: revoked or expired there, the link ends here too.
        let client = match gate.client_of(&client_token) {
            Ok(client) => client,
            Err(refused) => {
                let code = serde_json::from_slice::<Value>(&refused.body).ok().and_then(|body| body["error"]["code"].as_str().map(str::to_string)).unwrap_or_default();
                let reason = if code == "expired" { "expired" } else { "revoked" };
                self.hosts.end_inbound(&inbound.id, reason);
                return answer(unauthorized(reason));
            }
        };
        self.hosts.touch_inbound(&inbound.id, None);
        // Refused before its recording is read: a link that may not, sends none.
        if name == "transcribe"
            && let Err(refused) = self.voice(&inbound)
        {
            return answer(refused);
        }
        let limit = match name {
            "transcribe" => MAX_RECORDING,
            "start" | "send" | "pr" | settings::CHANGE => MAX_BODY,
            _ => MAX_SMALL,
        };
        // The whole body first, then the link as it is now: what follows acts on what the owner allows after the wait.
        let (body, inbound) = match head.body(body, limit).and_then(|body| Ok((body, self.still(gate, &client, &inbound.id)?))) {
            Ok(admitted) => admitted,
            Err(refused) => return answer(refused),
        };
        match name {
            "me" | "load" => {
                let mut status = self.me(&inbound, gate.now());
                if name == "load"
                    && let Ok(app) = self.hosts.app()
                {
                    status["pressure"] = app.pressure();
                }
                answer(Response::result(&status))
            }
            "sessions" => result(parse::<Map<String, Value>>(&body).and_then(|_| replied(gate.call(&client, "sessions", json!({})))).map(|mut sessions| {
                if inbound.pr == Pr::Off {
                    for session in sessions.as_array_mut().into_iter().flatten().filter_map(Value::as_object_mut) {
                        session.remove("pull_requests");
                    }
                }
                json!({"sessions": sessions, "started": inbound.started})
            })),
            "projects" => result(parse::<Map<String, Value>>(&body).and_then(|_| replied(gate.call(&client, "projects", json!({}))))),
            "records" => result(parse::<Records>(&body).and_then(|records| replied(gate.call(&client, "session_records", json!({"id": records.id, "after": records.after}))))),
            "start" => result(parse::<Start>(&body).and_then(|start| self.start(gate, &client, &inbound, start))),
            "send" => result(parse::<Message>(&body).and_then(|message| self.send(gate, &client, &inbound, message))),
            "stop" => result(parse::<Session>(&body).and_then(|session| {
                self.fence(&inbound, &session.id)?;
                replied(gate.call(&operator(&client), "cancel_turn", json!({"id": session.id})))
            })),
            "events" => match parse::<Followed>(&body) {
                Ok(followed) => self.events(gate, &client, &inbound, followed),
                Err(refused) => answer(refused),
            },
            "pr" => result(parse::<PrCall>(&body).and_then(|call| self.pr(gate, &client, &inbound, call))),
            "voice" => result(parse::<Map<String, Value>>(&body).and_then(|_| self.voice(&inbound).map(|app| app.voice()))),
            "transcribe" => result(self.voice(&inbound).cloned().and_then(|app| {
                let sent: Recording = parse(&body)?;
                let wav = base64::engine::general_purpose::STANDARD.decode(&sent.audio).map_err(|_| Response::error(400, "invalid", "The recording does not read."))?;
                Ok(app.transcribe(&wav, &sent.language, sent.translate, sent.silence_filtering))
            })),
            settings::READ => result(self.settings(&inbound).cloned().and_then(|app| {
                let asked: Settings = parse(&body)?;
                let shown = app.settings(asked.project.as_deref()).map_err(|reason| Response::error(409, "conflict", &ade_core::log::redact(&reason)))?;
                serde_json::to_value(settings::limited(shown, inbound.access)).map_err(|error| Response::error(500, "failed", &error.to_string()))
            })),
            settings::CHANGE => result(self.settings(&inbound).cloned().and_then(|app| {
                let change: Change = parse(&body)?;
                let mut refused = None;
                let mut still = || {
                    let allowed = self
                        .still(gate, &client, &inbound.id)
                        .and_then(|inbound| self.settings(&inbound).map(|_| inbound))
                        .and_then(|inbound| settings::allowed(inbound.access, &change).map_err(|refused| forbidden(refused.code, &refused.message)));
                    allowed.map_err(|response| {
                        refused = Some(response);
                        String::new()
                    })
                };
                let made = app.change_settings(&change, &mut still);
                if let Some(refused) = refused {
                    return Err(refused);
                }
                made.map(|()| json!({})).map_err(|reason| Response::error(409, "conflict", &ade_core::log::redact(&reason)))
            })),
            agent_updates::READ | agent_updates::CHANGE => result(self.settings(&inbound).and_then(|app| {
                let request = Value::Object(parse::<Map<String, Value>>(&body)?);
                if let Some((code, message)) = agent_updates::refused(name, inbound.access, &request) {
                    return Err(forbidden(code, message));
                }
                let mut told = app.agent_updates(&request).map_err(|reason| Response::error(409, "conflict", &ade_core::log::redact(&reason)))?;
                if request["action"] == "read" {
                    told["may"] = json!(agent_updates::may(inbound.access));
                }
                Ok(told)
            })),
            devices::READ => result(
                parse::<Map<String, Value>>(&body)
                    .and_then(|_| self.settings(&inbound))
                    .and_then(|app| serde_json::to_value(devices::listed(app.as_ref(), &inbound)).map_err(|error| Response::error(500, "failed", &error.to_string()))),
            ),
            devices::REVOKE => result(parse::<Revoked>(&body).and_then(|revoked| {
                let app = self.settings(&inbound)?;
                if let Some((code, message)) = devices::refused(&inbound, &revoked.client) {
                    return Err(forbidden(code, message));
                }
                app.revoke_client(&revoked.client).map(|()| json!({})).map_err(|reason| Response::error(409, "conflict", &ade_core::log::redact(&reason)))
            })),
            "connect" => result(parse::<Map<String, Value>>(&body).and_then(|_| self.connect(gate, &inbound))),
            "back" => result(parse::<Back>(&body).and_then(|back| self.back(gate, &inbound, back))),
            "unlink" => {
                let _ = gate.sign_out(&client);
                self.hosts.end_inbound(&inbound.id, "unlinked");
                answer(Response::empty())
            }
            _ => answer(not_found()),
        }
    }

    fn me(&self, inbound: &Inbound, now: u64) -> Value {
        let working = self.hosts.app().map_or(0, |app| app.working());
        json!({
            "link": inbound.id,
            "environment": self.hosts.environment(),
            "name": self.hosts.name(),
            "access": inbound.access,
            "pr": inbound.pr,
            "expires": now + model::LINK_LIFE_MS,
            "working": working,
        })
    }

    /// Below full access a link changes only the sessions it started here.
    fn fence(&self, inbound: &Inbound, session: &str) -> Result<(), Response> {
        if !inbound.access.operates() {
            return Err(forbidden("read_only", "This link reads only. It starts and changes nothing on this computer."));
        }
        if inbound.access != Access::Full && !inbound.started.iter().any(|started| started == session) {
            return Err(forbidden("fence", "Below full access, a link changes only the threads it started on this computer."));
        }
        Ok(())
    }

    fn start(&self, gate: &Gate<'_>, client: &Client, inbound: &Inbound, start: Start) -> Result<Value, Response> {
        let limit = access::ceiling(inbound.access, &start.ceiling).ok_or_else(|| forbidden("read_only", "This link reads only. It starts and changes nothing on this computer."))?;
        commands_refused(&start.prompt, "Nothing was started.")?;
        let app = self.hosts.app().map_err(|reason| Response::error(503, "unavailable", &reason))?.clone();
        // The limit goes with the start: a worktree's setup and an agent that starts at once already run within it.
        let mut params = json!({"command": start.command, "cwd": start.cwd, "max_mode": limit});
        if let Some(request) = &start.request_id {
            params["requestId"] = json!(request);
        }
        let operator = operator(client);
        let session = replied(gate.call(&operator, "start_session", params))?;
        let id = session.as_str().ok_or_else(|| Response::error(500, "failed", "The thread did not start."))?.to_string();
        // Before anything runs in it: its agent starts with the first prompt, and reads this limit as it starts.
        app.limit(&id, limit)
            .map_err(|reason| Response::error(500, "failed", &format!("The thread was made but could not be limited, so the link will not use it: {}", ade_core::log::redact(&reason))))?;
        self.hosts.touch_inbound(&inbound.id, Some(&id));
        if start.prompt.trim().is_empty() {
            return Ok(json!({"session": id, "max_mode": limit, "sent": false}));
        }
        // The session exists now: a prompt that does not go is said with its id, so it can be sent again.
        let sent = self.comply(gate, &operator, &id, &app.limit_of(&id).unwrap_or_else(|| limit.to_string())).and_then(|()| {
            let mut params = json!({"id": id, "text": start.prompt});
            if let Some(key) = &start.key {
                params["key"] = json!(key);
            }
            replied(gate.call(&operator, "send_prompt", params))
        });
        Ok(match sent {
            Ok(_) => json!({"session": id, "max_mode": limit, "sent": true}),
            Err(refused) => {
                let message = serde_json::from_slice::<Value>(&refused.body).ok().and_then(|body| body["error"]["message"].as_str().map(str::to_string)).unwrap_or_default();
                json!({"session": id, "max_mode": limit, "sent": false, "error": message})
            }
        })
    }

    fn send(&self, gate: &Gate<'_>, client: &Client, inbound: &Inbound, send: Message) -> Result<Value, Response> {
        self.fence(inbound, &send.id)?;
        let ceiling = access::ceiling(inbound.access, &send.ceiling).unwrap_or("plan");
        commands_refused(&send.text, "Nothing was sent.")?;
        let app = self.hosts.app().map_err(|reason| Response::error(503, "unavailable", &reason))?.clone();
        let limit = app.limit_of(&send.id).unwrap_or_default();
        // The session runs in no more than the link's access and the asking session's mode, or it is not messaged.
        if ceiling != "full-access" && (limit.is_empty() || !ade_core::event::mode_within(&limit, ceiling)) {
            let shown = if limit.is_empty() { "any mode".to_string() } else { limit };
            return Err(forbidden("mode", &format!("That thread may run in {shown}, more than {ceiling}, which this link allows the thread that asked. Start a thread through the link instead.")));
        }
        let operator = operator(client);
        if !limit.is_empty() {
            self.comply(gate, &operator, &send.id, &limit)?;
        }
        let mut params = json!({"id": send.id, "text": send.text});
        if let Some(key) = send.key {
            params["key"] = json!(key);
        }
        replied(gate.call(&operator, "send_prompt", params))
    }

    /// Brings a session's mode within `limit` before a link's prompt. An agent may start, or switch itself, in a
    /// looser mode than its session allows, and the app then refuses the prompt; a link cannot pick a mode, so the
    /// session is set to the loosest one its agent offers within the limit, which asks no less than the link allows.
    fn comply(&self, gate: &Gate<'_>, operator: &Client, id: &str, limit: &str) -> Result<(), Response> {
        if limit.is_empty() || limit == "full-access" {
            return Ok(());
        }
        replied(gate.call(operator, "warm_session", json!({"id": id})))?;
        let transcript = replied(gate.call(operator, "session_records", json!({"id": id})))?;
        let records = transcript["records"].as_array().map(Vec::as_slice).unwrap_or_default();
        let Some(option) = mode_option(records) else {
            // No mode picker: the app's own check decides, and says why when it refuses.
            return Ok(());
        };
        let current = option["current"].as_str().unwrap_or_default();
        if ade_core::event::mode_within(current, limit) {
            return Ok(());
        }
        let choices: Vec<&str> = option["choices"].as_array().map(|choices| choices.iter().filter_map(|choice| choice["value"].as_str()).collect()).unwrap_or_default();
        let Some(choice) = access::loosest(&choices, limit) else {
            return Err(forbidden("mode", &format!("This computer's agent offers no mode within {limit}, which the link allows. Nothing was sent.")));
        };
        replied(gate.call(operator, "set_option", json!({"id": id, "option": option, "value": choice})))?;
        Ok(())
    }

    fn events(&self, gate: &Gate<'_>, client: &Client, inbound: &Inbound, followed: Followed) -> Outcome {
        if followed.sessions.is_empty() || followed.sessions.len() > MAX_FOLLOWED {
            return answer(Response::error(400, "invalid", &format!("A stream follows 1 to {MAX_FOLLOWED} threads, named by their ids.")));
        }
        for session in &followed.sessions {
            if let Err(refused) = gate.shared(session) {
                return answer(refused);
            }
        }
        let stream = match gate.follow(client, Follow::Sessions(followed.sessions.into_iter().collect()), false) {
            Ok(stream) => stream,
            Err(refused) => return answer(refused),
        };
        let (hosts, link) = (self.hosts.clone(), inbound.id.clone());
        Outcome::stream("text/event-stream", Vec::new(), move |out| {
            if write_event(out, "hello", "{}").is_err() {
                return;
            }
            loop {
                // Looked at before each write: nothing goes out after the link ended or linked environments went off.
                if stream.ended().is_some() || hosts.active().is_err() || hosts.inbound_by_id(&link).is_none() {
                    let _ = write_event(out, "bye", "{}");
                    return;
                }
                let written = match stream.items.recv_timeout(PING) {
                    Ok(Item::Record(record)) => {
                        // A burst of records goes out as one event; what follows it, after.
                        let (mut records, mut next) = (vec![record], None);
                        while records.len() < 512 {
                            match stream.items.try_recv() {
                                Ok(Item::Record(more)) => records.push(more),
                                Ok(item) => {
                                    next = Some(item);
                                    break;
                                }
                                Err(_) => break,
                            }
                        }
                        write_event(out, "updates", &format!("[{}]", records.join(","))).and_then(|()| next.map_or(Ok(()), |item| write_item(out, item)))
                    }
                    Ok(item) => write_item(out, item),
                    Err(RecvTimeoutError::Timeout) => write_event(out, "ping", "{}"),
                    Err(RecvTimeoutError::Disconnected) => return,
                };
                if written.is_err() {
                    return;
                }
            }
        })
    }

    fn pr(&self, gate: &Gate<'_>, client: &Client, inbound: &Inbound, call: PrCall) -> Result<Value, Response> {
        let writes = pr::writes(&call.method).ok_or_else(|| Response::error(404, "unknown_method", "This computer does not share that through a link."))?;
        let needed = if writes { Pr::Act } else { Pr::Read };
        if inbound.pr < needed {
            return Err(forbidden(
                "pr_off",
                &format!(
                    "This computer does not share its pull requests {}with {}. Its owner can allow it in Settings → Linked environments.",
                    if writes { "for changes " } else { "" },
                    inbound.label
                ),
            ));
        }
        if !call.params.is_object() {
            return Err(Response::error(400, "invalid", "The parameters are a JSON object."));
        }
        match call.method.as_str() {
            "forge_ci_logs" if pr::logs_only(&call.params) => replied(gate.call(client, "forge_ci", call.params)),
            "forge_ci_logs" => Err(Response::error(400, "invalid", "Reading CI asks for its logs.")),
            method if !writes => replied(gate.call(client, method, call.params)),
            method => {
                // A change goes to a session this link may change, by the same fence as a prompt.
                let session = call.params.get("id").or_else(|| call.params.get("scope").and_then(|scope| scope.get("session"))).and_then(Value::as_str).unwrap_or_default().to_string();
                if session.is_empty() {
                    return Err(Response::error(400, "invalid", "A change names the thread whose pull request it is."));
                }
                gate.shared(&session)?;
                self.fence(inbound, &session)?;
                let app = self.hosts.app().map_err(|reason| Response::error(503, "unavailable", &reason))?;
                app.forge(method, call.params).map_err(|reason| Response::error(409, "conflict", &ade_core::log::redact(&reason)))
            }
        }
    }

    /// Links this computer back to the one that asked, at one of the addresses it gave, where it answers as itself.
    /// The code goes to no other computer: a route that answers as another environment is passed over. What did not
    /// answer, or answered as something else, is not said: the link must not turn this computer into a probe of the
    /// addresses it reaches. A loopback address is taken only from a computer that came over loopback, the same one.
    fn back(&self, gate: &Gate<'_>, inbound: &Inbound, back: Back) -> Result<Value, Response> {
        if !inbound.access.operates() {
            return Err(forbidden("read_only", "This link reads only. It starts and changes nothing on this computer."));
        }
        let now = gate.now();
        if let Err(seconds) = self.hosts.attempt(now) {
            return Err(Response::error(429, "rate_limited", "Too many tries. Wait a moment, then try again.").with("Retry-After", seconds.to_string()));
        }
        let started = std::time::Instant::now();
        for route in back.routes.iter().take(model::MAX_ROUTES) {
            if started.elapsed() >= BACK_TIME {
                break;
            }
            match super::address::parse(route) {
                Ok(origin) if origin.loopback() && !gate.loopback() => continue,
                Ok(_) => {}
                Err(_) => continue,
            }
            match self.hosts.link(route, &back.code, back.access, Pr::Off, Some(&inbound.environment)) {
                Ok(linked) => return Ok(json!({"linked": linked.label, "access": linked.access})),
                // Refused after it answered as that computer: what it said is its own.
                Err(super::peer::Failure::Code(reason)) => {
                    self.hosts.wrong_code(now);
                    return Err(Response::error(409, "code", &reason));
                }
                Err(_) => {}
            }
        }
        self.hosts.wrong_code(now);
        Err(Response::error(409, "unreachable", &format!("This computer could not link back to {} at the addresses given.", inbound.label)))
    }

    /// The app, for a link that may put this computer to work: transcribing takes its processor.
    fn voice(&self, inbound: &Inbound) -> Result<&Arc<dyn super::hosts::App>, Response> {
        if !inbound.access.operates() {
            return Err(forbidden("read_only", "This link reads only. It starts and changes nothing on this computer."));
        }
        self.hosts.app().map_err(|reason| Response::error(503, "unavailable", &reason))
    }

    /// The app, for a link whose owner let it change this computer's settings when linking.
    fn settings(&self, inbound: &Inbound) -> Result<&Arc<dyn super::hosts::App>, Response> {
        if !inbound.settings {
            return Err(forbidden("settings_off", &format!("{} does not let this computer change its settings. Its owner can allow it with a new pairing code.", self.hosts.name())));
        }
        self.hosts.app().map_err(|reason| Response::error(503, "unavailable", &reason))
    }

    /// The link `id` as it is now, if it still works. A body can take as long as its sender likes, and the owner may have
    /// taken a right, the link or either switch back since its head was let in.
    fn still(&self, gate: &Gate<'_>, client: &Client, id: &str) -> Result<Inbound, Response> {
        if self.hosts.active().is_err() {
            return Err(links_off());
        }
        let inbound = self.hosts.inbound_by_id(id).ok_or_else(|| unauthorized(&self.hosts.ended_reason(id).unwrap_or_default()))?;
        gate.require(client, Scope::Read)?;
        Ok(inbound)
    }

    fn connect(&self, gate: &Gate<'_>, inbound: &Inbound) -> Result<Value, Response> {
        if inbound.access != Access::Full {
            return Err(forbidden("connect", "Only a link with full access connects a window in one step. Make a pairing code on this computer instead."));
        }
        let app = self.hosts.app().map_err(|reason| Response::error(503, "unavailable", &reason))?;
        let (link, expires) = app.pair_device(&format!("{} window", inbound.label), gate.origin()).map_err(|reason| Response::error(409, "conflict", &reason))?;
        Ok(json!({"link": link, "expires": expires}))
    }
}
