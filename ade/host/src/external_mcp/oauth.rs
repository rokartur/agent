//! Sign-in for an outside MCP client: OAuth 2.1's authorization code with PKCE (S256), for public clients alone.
//! What it hands out is a client of client access, nothing of its own: the owner's one-time pairing code decides
//! the scopes, the token is that client's token, and revoking the client in Settings ends it.
//!
//! A registration is not stored. The client id is what was registered, signed with a key of this installation
//! (HMAC-SHA256 of `ring`), so a client id nobody here signed names no redirect address. No client gets a secret, and
//! there is no refresh token: an app token expires 30 days after sign-in, even while in use.
//!
//! The person at the browser decides, on a page of this computer (`page`), with a code they read in Agent or with
//! one click in Agent's own window. Nothing is paired before that, and nothing is sent to an address a request
//! named unless the registration this installation signed names it too.

use std::sync::Mutex;

use crate::shell::Url;
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::access::{Access, Request, form};
use super::page;
use super::state::{PendingView, Shared, plain};
use crate::client_access::{Response, Scope};
use crate::linked_hosts::Access as Level;

/// A sign-in waits for the owner this long.
pub const PENDING_LIFE_MS: u64 = 10 * 60_000;
/// Sign-ins that wait at once. Asking costs nothing, so the oldest makes room.
const MAX_PENDING: usize = 16;
/// An authorization code is traded within this, or the client made for it is unpaired.
const GRANT_LIFE_MS: u64 = 60_000;
const MAX_GRANTS: usize = 32;
/// A token unused this long stops working: client access's own rule for a paired device.
const TOKEN_LIFE_S: u64 = 30 * 24 * 60 * 60;
const MAX_REDIRECTS: usize = 8;
const MAX_REDIRECT_BYTES: usize = 256;
const MAX_STATE_BYTES: usize = 512;
const MAX_NAME_CHARS: usize = 80;
const MAX_CLIENT_ID_BYTES: usize = 4096;
const MAX_REGISTRATION_BYTES: usize = 64 * 1024;
const MAX_SMALL_BYTES: usize = 16 * 1024;
/// The names a browser reaches the computer it runs on by.
const LOOPBACK: [&str; 3] = ["127.0.0.1", "localhost", "[::1]"];
/// A pairing code as client access makes one: 12 of these, shown as `XXXX-XXXX-XXXX`.
const CODE_ALPHABET: &[u8] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ";
const CODE_LENGTH: usize = 12;

fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

fn unb64(text: &str) -> Option<Vec<u8>> {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(text).ok()
}

fn sha256(text: &str) -> Vec<u8> {
    ring::digest::digest(&ring::digest::SHA256, text.as_bytes()).as_ref().to_vec()
}

/// What a client registered, as its client id carries it.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Registered {
    v: u8,
    /// The name the client gave itself.
    n: String,
    /// Where it may be sent back to.
    r: Vec<String>,
}

fn client_id(key: &ring::hmac::Key, registered: &Registered) -> Result<String, String> {
    let payload = b64(&serde_json::to_vec(registered).map_err(|error| error.to_string())?);
    let signature = ring::hmac::sign(key, payload.as_bytes());
    Ok(format!("{payload}.{}", b64(signature.as_ref())))
}

/// The registration `client_id` carries, when this installation signed it.
fn registered(shared: &Shared, client_id: &str) -> Option<Registered> {
    if client_id.len() > MAX_CLIENT_ID_BYTES {
        return None;
    }
    let (payload, signature) = client_id.split_once('.')?;
    let key = shared.known_client_key()?;
    ring::hmac::verify(&key, payload.as_bytes(), &unb64(signature)?).ok()?;
    let registered: Registered = serde_json::from_slice(&unb64(payload)?).ok()?;
    (registered.v == 1).then_some(registered)
}

/// An address a client may be sent back to: `https://` anywhere, or `http://` on the computer the browser runs on.
/// No credentials in it and no fragment. Another scheme would hand the code to whatever app claimed that scheme.
fn redirect(text: &str) -> Option<Url> {
    if text.is_empty() || text.len() > MAX_REDIRECT_BYTES || text.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    let url = Url::parse(text).ok()?;
    if !url.username().is_empty() || url.password().is_some() || url.fragment().is_some() {
        return None;
    }
    let host = url.host_str()?;
    match url.scheme() {
        "https" => Some(url),
        "http" if LOOPBACK.contains(&host) => Some(url),
        _ => None,
    }
}

fn loopback(url: &Url) -> bool {
    url.host_str().is_some_and(|host| LOOPBACK.contains(&host))
}

/// Whether `asked` is the registered address `known`. A loopback address matches on any port (RFC 8252, section
/// 7.3): the client listens where the system lets it.
fn same_redirect(known: &str, asked: &str) -> bool {
    if known == asked {
        return true;
    }
    let (Some(known), Some(asked)) = (redirect(known), redirect(asked)) else { return false };
    known.scheme() == "http" && asked.scheme() == "http" && loopback(&known) && known.host_str() == asked.host_str() && known.path() == asked.path() && known.query() == asked.query()
}

/// The host, and port, a person is shown for an address.
fn shown(url: &Url) -> String {
    let host = url.host_str().unwrap_or_default();
    match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_string(),
    }
}

/// What a person typed as a pairing code, as client access compares it; None when it cannot be one.
fn typed_code(text: &str) -> Option<String> {
    let code: String = text.chars().filter(|c| !c.is_whitespace() && *c != '-').map(|c| c.to_ascii_uppercase()).collect();
    (code.len() == CODE_LENGTH && code.bytes().all(|byte| CODE_ALPHABET.contains(&byte))).then_some(code)
}

enum Decided {
    Waiting,
    /// The owner approved in Agent's window, with this pairing code made for it.
    Approved(String),
    Denied,
}

struct Pending {
    id: String,
    client_id: String,
    app: String,
    /// As the client sent it: the token request repeats it exactly.
    redirect_uri: String,
    host: String,
    loopback: bool,
    asked: Vec<String>,
    state: Option<String>,
    challenge: String,
    created: u64,
    expires: u64,
    decided: Decided,
    /// A decision is being carried out: a second one waits its turn.
    busy: bool,
}

impl Pending {
    fn view(&self) -> PendingView {
        PendingView { id: self.id.clone(), app: self.app.clone(), redirect: self.host.clone(), loopback: self.loopback, asked: self.asked.clone(), created: self.created, expires: self.expires }
    }

    /// Where the browser goes with the answer. `iss` says who answered (RFC 9207).
    fn back(&self, origin: &str, answer: (&str, &str)) -> Option<String> {
        let mut url = Url::parse(&self.redirect_uri).ok()?;
        {
            let mut query = url.query_pairs_mut();
            query.append_pair(answer.0, answer.1);
            if let Some(state) = &self.state {
                query.append_pair("state", state);
            }
            query.append_pair("iss", origin);
        }
        Some(url.to_string())
    }
}

/// An authorization code that was handed out, and the client it stands for.
struct Grant {
    /// SHA-256 of the code: the code itself is not kept.
    code: Vec<u8>,
    client_id: String,
    redirect_uri: String,
    challenge: String,
    /// The paired client's token, held until the code is traded or its minute is over.
    token: String,
    scope: String,
    expires: u64,
}

/// The sign-ins under way. All of it is in memory: a restart ends them, and the app asks again.
#[derive(Default)]
pub struct Flows {
    pending: Mutex<Vec<Pending>>,
    grants: Mutex<Vec<Grant>>,
}

const OVER: &str = "This sign-in is over or has expired. Start it again in the app that asked. Nothing was changed.";

impl Flows {
    fn live(pending: &mut Vec<Pending>, now: u64) {
        pending.retain(|request| now < request.expires);
    }

    /// The sign-ins the owner has not decided, oldest first.
    pub fn waiting(&self, now: u64) -> Vec<PendingView> {
        let mut pending = self.pending.lock().unwrap();
        Self::live(&mut pending, now);
        pending.iter().filter(|request| matches!(request.decided, Decided::Waiting)).map(Pending::view).collect()
    }

    fn decide(&self, request: &str, now: u64, decided: Decided) -> Result<(), String> {
        let mut pending = self.pending.lock().unwrap();
        Self::live(&mut pending, now);
        let found = pending.iter_mut().find(|known| known.id == request && matches!(known.decided, Decided::Waiting) && !known.busy).ok_or(OVER)?;
        found.decided = decided;
        Ok(())
    }

    /// The owner approved `request` in Agent's window with a pairing `code`. The browser that asked trades it.
    pub fn approve(&self, request: &str, code: &str, now: u64) -> Result<(), String> {
        let code = typed_code(code).ok_or("That is not a pairing code. Nothing was approved.")?;
        self.decide(request, now, Decided::Approved(code))
    }

    pub fn deny(&self, request: &str, now: u64) -> Result<(), String> {
        self.decide(request, now, Decided::Denied)
    }

    fn keep(&self, request: Pending, now: u64) {
        let mut pending = self.pending.lock().unwrap();
        Self::live(&mut pending, now);
        while pending.len() >= MAX_PENDING {
            pending.remove(0);
        }
        pending.push(request);
    }

    /// Takes the grants past their minute, and those over the count, out of the list.
    fn outdated(&self, now: u64) -> Vec<Grant> {
        let mut grants = self.grants.lock().unwrap();
        let (kept, mut gone): (Vec<Grant>, Vec<Grant>) = std::mem::take(&mut *grants).into_iter().partition(|grant| now < grant.expires);
        *grants = kept;
        while grants.len() > MAX_GRANTS {
            gone.push(grants.remove(0));
        }
        gone
    }

    fn take_grant(&self, code: &str) -> Option<Grant> {
        let digest = sha256(code);
        let mut grants = self.grants.lock().unwrap();
        let at = grants.iter().position(|grant| grant.code == digest)?;
        Some(grants.remove(at))
    }
}

/// Unpairs the client a grant stood for: nobody was given its token.
fn unpair(access: &dyn Access, grant: &Grant) {
    if let Ok(client) = access.client_of(&grant.token) {
        let _ = access.sign_out(&client);
    }
}

/// Ends what nobody finished: a code that was not traded within its minute leaves no paired client behind.
pub fn sweep(shared: &Shared, access: &dyn Access) {
    for grant in shared.flows.outdated(access.now()) {
        unpair(access, &grant);
    }
}

/// An OAuth error, as RFC 6749 writes one.
fn refuse(error: &str, description: &str) -> Response {
    Response::json(400, &json!({"error": error, "error_description": description}))
}

/// The answer to anything but `/mcp` that came over a connection a token must not cross.
pub fn insecure() -> Response {
    refuse("invalid_request", "Sign-in and tokens need an encrypted connection. Use an address of this computer that starts with https://, or http://127.0.0.1 on the computer itself.")
}

fn only(request: &Request, method: &'static str) -> Result<(), Response> {
    if request.method == method {
        return Ok(());
    }
    Err(Response::error(405, "method_not_allowed", "This address does not take that method.").with("Allow", method))
}

/// What an outside app may be given: reading, and operating. No tool here uses any other scope of client access, so
/// no other is handed to one.
pub const GRANTABLE: [Scope; 2] = [Scope::Read, Scope::Operate];

fn scopes() -> Vec<&'static str> {
    GRANTABLE.iter().map(|scope| scope.name()).collect()
}

fn is_grantable(name: &str) -> bool {
    GRANTABLE.iter().any(|scope| scope.name() == name)
}

/// What the owner may let an outside app do, as the approval and the wizard offer it.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct LevelView {
    pub level: Level,
    pub title: String,
    pub description: String,
    /// The scopes a client paired at this level holds: which tools it gets.
    pub scopes: Vec<String>,
    /// It is the most this computer gives, so the tools that change projects and Agent's defaults come with it.
    pub full: bool,
}

fn described(level: Level) -> &'static str {
    match level {
        Level::ReadOnly => "Read projects and threads. Start, message and change nothing.",
        Level::Ask => "Start, message and stop threads. They ask before commands and file changes.",
        Level::AcceptEdits => "Start, message and stop threads. File changes need no approval, commands do.",
        Level::Auto => "Start, message and stop threads that work without asking, within the agent's own safety checks.",
        Level::Full => "Act on any thread, one with full access included, send an agent's commands, and change projects and Agent's defaults.",
    }
}

/// The levels the owner may choose from, the least first: none looser than `max_mode`, the managed policy's limit, or
/// all when it is empty. Under a policy tighter than Supervised that level stays, and its threads get the policy's.
pub fn levels(max_mode: &str) -> Vec<LevelView> {
    Level::ALL
        .into_iter()
        .filter(|level| *level <= Level::Ask || max_mode.is_empty() || level.mode().is_some_and(|mode| ade_core::event::mode_within(mode, max_mode)))
        .map(|level| LevelView {
            level,
            title: level.title().into(),
            description: described(level).into(),
            scopes: GRANTABLE.iter().filter(|scope| **scope == Scope::Read || level.operates()).map(|scope| scope.name().to_string()).collect(),
            full: level == Level::Full || (!max_mode.is_empty() && level.mode().is_some_and(|mode| ade_core::event::mode_within(max_mode, mode))),
        })
        .collect()
}

/// `/.well-known/oauth-protected-resource`: where the endpoint is and who signs clients in to it (RFC 9728).
pub fn resource(access: &dyn Access, request: &Request) -> Response {
    if let Err(refused) = only(request, "GET") {
        return refused;
    }
    let origin = access.origin();
    Response::json(
        200,
        &json!({"resource": format!("{origin}/mcp"), "authorization_servers": [origin], "bearer_methods_supported": ["header"], "resource_name": "Agent", "scopes_supported": scopes()}),
    )
}

/// `/.well-known/oauth-authorization-server` (RFC 8414): public clients, the authorization code, S256, nothing else.
pub fn server(access: &dyn Access, request: &Request) -> Response {
    if let Err(refused) = only(request, "GET") {
        return refused;
    }
    let origin = access.origin();
    Response::json(
        200,
        &json!({
            "issuer": origin,
            "authorization_endpoint": format!("{origin}/oauth/mcp/authorize"),
            "token_endpoint": format!("{origin}/oauth/mcp/token"),
            "registration_endpoint": format!("{origin}/oauth/mcp/register"),
            "revocation_endpoint": format!("{origin}/oauth/mcp/revoke"),
            "response_types_supported": ["code"],
            "grant_types_supported": ["authorization_code"],
            "code_challenge_methods_supported": ["S256"],
            "token_endpoint_auth_methods_supported": ["none"],
            "revocation_endpoint_auth_methods_supported": ["none"],
            "scopes_supported": scopes(),
            "authorization_response_iss_parameter_supported": true,
        }),
    )
}

/// `POST /oauth/mcp/register` (RFC 7591): signs what the client says of itself. Nothing is stored and no secret made.
pub fn register(shared: &Shared, access: &dyn Access, request: &Request) -> Response {
    if let Err(refused) = only(request, "POST") {
        return refused;
    }
    let body = match request.body(MAX_REGISTRATION_BYTES) {
        Ok(body) => body,
        Err(refused) => return refused,
    };
    let Some(asked) = serde_json::from_slice::<Value>(&body).ok().filter(Value::is_object) else {
        return refuse("invalid_client_metadata", "A registration is a JSON object.");
    };
    const REDIRECTS: &str = "redirect_uris lists 1 to 8 addresses of up to 256 characters: https:// ones, or http:// on 127.0.0.1, localhost or [::1]. No credentials, no fragment, no other scheme.";
    let Some(listed) = asked["redirect_uris"].as_array().filter(|listed| (1..=MAX_REDIRECTS).contains(&listed.len())) else {
        return refuse("invalid_redirect_uri", REDIRECTS);
    };
    let Some(redirects) = listed.iter().map(|uri| uri.as_str().filter(|uri| redirect(uri).is_some()).map(str::to_string)).collect::<Option<Vec<String>>>() else {
        return refuse("invalid_redirect_uri", REDIRECTS);
    };
    if asked.get("token_endpoint_auth_method").is_some_and(|method| method != "none") {
        return refuse("invalid_client_metadata", "This server signs in public clients only: token_endpoint_auth_method is \"none\". It makes no client secret.");
    }
    let lists = |key: &str, wanted: &str| asked.get(key).is_none_or(|listed| listed.as_array().is_some_and(|listed| listed.iter().any(|item| item == wanted)));
    if !lists("grant_types", "authorization_code") || !lists("response_types", "code") {
        return refuse("invalid_client_metadata", "This server gives the authorization code grant alone: grant_types has \"authorization_code\" and response_types has \"code\".");
    }
    let name = match asked.get("client_name") {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(name)) => plain(name, MAX_NAME_CHARS),
        Some(_) => return refuse("invalid_client_metadata", "client_name is text."),
    };
    let name = if name.is_empty() { "MCP client".to_string() } else { name };
    let registered = Registered { v: 1, n: name, r: redirects };
    let id = match shared.client_key().and_then(|key| client_id(&key, &registered)) {
        Ok(id) => id,
        Err(reason) => return Response::json(500, &json!({"error": "server_error", "error_description": reason})),
    };
    // What this server keeps of the request, which is less than it may have asked for: no secret, one grant.
    Response::json(
        201,
        &json!({
            "client_id": id,
            "client_name": registered.n,
            "redirect_uris": registered.r,
            "token_endpoint_auth_method": "none",
            "grant_types": ["authorization_code"],
            "response_types": ["code"],
            "client_id_issued_at": access.now() / 1000,
        }),
    )
}

/// `GET /oauth/mcp/authorize`: keeps the sign-in for the owner and sends the browser to the consent page. A request
/// that cannot be shown is answered with a page here, never by sending the browser to an address the request named.
pub fn authorize(shared: &Shared, access: &dyn Access, request: &Request) -> Response {
    if let Err(refused) = only(request, "GET") {
        return refused;
    }
    let Some(pairs) = form(request.query) else {
        return page::refusal("The address of this sign-in is damaged. Start the sign-in again in the app.");
    };
    let value = |name: &str| pairs.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str()).filter(|value| !value.is_empty());
    let Some(client) = value("client_id").and_then(|id| registered(shared, id)) else {
        return page::refusal("The app is not registered with this computer (client_id), or it registered with another installation of Agent. Remove this computer from the app and add it again.");
    };
    let Some(asked) = value("redirect_uri").filter(|asked| redirect(asked).is_some() && client.r.iter().any(|known| same_redirect(known, asked))) else {
        return page::refusal("The app asked to be sent back to an address it did not register (redirect_uri). Nothing was sent there.");
    };
    if value("response_type") != Some("code") {
        return page::refusal("The app asked for a kind of sign-in this computer does not give (response_type). It gives the authorization code alone.");
    }
    let challenge = value("code_challenge").filter(|challenge| challenge.len() == 43 && challenge.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_'));
    let Some(challenge) = challenge else {
        return page::refusal("The app did not send a proof key (code_challenge): the SHA-256 of its verifier, in base64url. This computer signs nobody in without one.");
    };
    if value("code_challenge_method") != Some("S256") {
        return page::refusal("The app's proof key must be hashed: code_challenge_method is S256. A plain one is not accepted.");
    }
    if value("resource").is_some_and(|resource| resource != format!("{}/mcp", access.origin())) {
        return page::refusal("The app asked for access to another address than this computer's endpoint (resource).");
    }
    if value("state").is_some_and(|state| state.len() > MAX_STATE_BYTES) {
        return page::refusal("The app sent more with the request than this computer carries back (state is up to 512 bytes).");
    }
    let Some(target) = redirect(asked) else {
        return page::refusal("The app asked to be sent back to an address it did not register (redirect_uri). Nothing was sent there.");
    };
    let known: Vec<&str> = scopes();
    let wanted: Vec<String> = value("scope").unwrap_or_default().split_whitespace().filter(|scope| known.contains(scope)).fold(Vec::new(), |mut wanted, scope| {
        if !wanted.iter().any(|kept| kept == scope) {
            wanted.push(scope.to_string());
        }
        wanted
    });
    let id = match shared.secret(16) {
        Ok(id) => id,
        Err(reason) => return page::refusal(&reason),
    };
    let now = access.now();
    shared.flows.keep(
        Pending {
            id: id.clone(),
            client_id: value("client_id").unwrap_or_default().to_string(),
            app: client.n,
            redirect_uri: asked.to_string(),
            host: shown(&target),
            loopback: loopback(&target),
            asked: wanted,
            state: value("state").map(str::to_string),
            challenge: challenge.to_string(),
            created: now,
            expires: now + PENDING_LIFE_MS,
            decided: Decided::Waiting,
            busy: false,
        },
        now,
    );
    shared.changed();
    Response::empty().status(302).with("Location", format!("/connect-agent?request={id}")).with("Cache-Control", "no-store")
}

fn not_found() -> Response {
    Response::error(404, "not_found", "This sign-in is over or has expired. Start it again in the app that asked.")
}

/// `GET /oauth/mcp/approval?request=`: what the consent page shows, and whether the owner decided in Agent's window.
pub fn approval(shared: &Shared, access: &dyn Access, request: &Request) -> Response {
    if let Err(refused) = only(request, "GET") {
        return refused;
    }
    let (asked, now) = (request.param("request").unwrap_or_default(), access.now());
    let mut pending = shared.flows.pending.lock().unwrap();
    Flows::live(&mut pending, now);
    let Some(found) = pending.iter().find(|known| known.id == asked) else { return not_found() };
    let state = match found.decided {
        Decided::Waiting => "pending",
        Decided::Approved(_) => "approved",
        Decided::Denied => "denied",
    };
    Response::result(&json!({
        "state": state,
        "app": {"name": found.app, "redirect": found.host, "loopback": found.loopback},
        "asked": found.asked,
        "expires_in": found.expires.saturating_sub(now) / 1000,
    }))
}

#[derive(Deserialize)]
struct Decision {
    request: String,
    decision: String,
    #[serde(default)]
    code: Value,
}

/// What a decision does next, read under the lock and carried out outside it.
enum Next {
    Redeem(String),
    Denied,
}

/// `POST /oauth/mcp/decision`: the consent page's approve (with the owner's code), deny, or continue after the owner
/// decided in Agent's window. Only that page can send it: a header no form can add, and a browser's own word that
/// the request comes from this origin.
pub fn decision(shared: &Shared, access: &dyn Access, request: &Request) -> Response {
    if let Err(refused) = only(request, "POST") {
        return refused;
    }
    let foreign = request.header("sec-fetch-site").is_some_and(|site| site != "same-origin") || request.header("origin").is_some_and(|origin| origin != access.origin());
    if request.header("x-agent-client") != Some("1") || foreign {
        return Response::error(403, "origin", "A sign-in is decided on this computer's own page, or in Agent.");
    }
    let invalid = || Response::error(400, "invalid", "A decision names the sign-in and says approve, deny or continue. Approving takes the code Agent shows.");
    let sent = match request.body(MAX_SMALL_BYTES) {
        Ok(body) => match serde_json::from_slice::<Decision>(&body) {
            Ok(sent) => sent,
            Err(_) => return invalid(),
        },
        Err(refused) => return refused,
    };
    if !matches!(sent.decision.as_str(), "approve" | "deny" | "continue") {
        return invalid();
    }
    let now = access.now();
    let next = {
        let mut pending = shared.flows.pending.lock().unwrap();
        Flows::live(&mut pending, now);
        let Some(found) = pending.iter_mut().find(|known| known.id == sent.request) else { return not_found() };
        if found.busy {
            return Response::error(409, "busy", "This sign-in is being decided. Wait a moment.");
        }
        let next = match (sent.decision.as_str(), &found.decided) {
            ("approve", Decided::Waiting) => match sent.code.as_str().and_then(typed_code) {
                Some(code) => Next::Redeem(code),
                None => return Response::error(400, "invalid", "That is not a pairing code. It is 12 letters and digits, shown in Agent as XXXX-XXXX-XXXX."),
            },
            // The person at the browser may always say no, whatever was decided in Agent's window.
            ("deny", _) | ("continue", Decided::Denied) => Next::Denied,
            ("continue", Decided::Approved(code)) => Next::Redeem(code.clone()),
            ("continue", Decided::Waiting) => return Response::error(409, "conflict", "Nobody has approved this sign-in yet."),
            _ => return Response::error(409, "conflict", "This sign-in was already decided in Agent. Continue from there."),
        };
        found.busy = true;
        next
    };
    // The request stays in the list, marked busy, while the code is traded: nothing else can decide it meanwhile.
    let taken = |shared: &Shared| -> Option<Pending> {
        let mut pending = shared.flows.pending.lock().unwrap();
        let at = pending.iter().position(|known| known.id == sent.request)?;
        Some(pending.remove(at))
    };
    let origin = access.origin();
    let failed = || Response::error(500, "failed", "This computer could not finish the sign-in. Start it again in the app.");
    let code = match next {
        Next::Denied => {
            let back = taken(shared).and_then(|found| found.back(origin, ("error", "access_denied")));
            shared.changed();
            return back.map_or_else(failed, |redirect| Response::result(&json!({"redirect": redirect})));
        }
        Next::Redeem(code) => code,
    };
    let app = shared.flows.pending.lock().unwrap().iter().find(|known| known.id == sent.request).map(|known| known.app.clone()).unwrap_or_default();
    let (client, token) = match access.redeem(&code, &app) {
        Ok(paired) => paired,
        Err(refused) => {
            // The person may type the code again; a code Agent's window made and that no longer works is forgotten.
            if let Some(found) = shared.flows.pending.lock().unwrap().iter_mut().find(|known| known.id == sent.request) {
                found.busy = false;
                found.decided = Decided::Waiting;
            }
            shared.changed();
            return refused;
        }
    };
    // An outside app holds what `GRANTABLE` names and no more, whatever its code was made with and by whom.
    if client.scopes.iter().any(|name| !is_grantable(name)) {
        let _ = access.sign_out(&client);
        if let Some(found) = shared.flows.pending.lock().unwrap().iter_mut().find(|known| known.id == sent.request) {
            found.busy = false;
            found.decided = Decided::Waiting;
        }
        shared.changed();
        return Response::error(
            403,
            "scope",
            "This code carries permissions an outside app is not given, so nothing was signed in. Make a code in Agent: Settings, then “Use Agent in another app (MCP)”.",
        );
    }
    let made = shared.secret(32).ok().zip(taken(shared)).and_then(|(code, found)| {
        let back = found.back(origin, ("code", code.as_str()))?;
        Some((
            Grant {
                code: sha256(&code),
                client_id: found.client_id,
                redirect_uri: found.redirect_uri,
                challenge: found.challenge,
                token,
                scope: client.scopes.join(" "),
                expires: now + GRANT_LIFE_MS,
            },
            back,
        ))
    });
    shared.changed();
    let Some((grant, back)) = made else {
        // Nobody can be handed this client's token: it is not left paired.
        let _ = access.sign_out(&client);
        return failed();
    };
    shared.flows.grants.lock().unwrap().push(grant);
    for grant in shared.flows.outdated(now) {
        unpair(access, &grant);
    }
    Response::result(&json!({"redirect": back}))
}

/// `POST /oauth/mcp/token`: trades an authorization code and its PKCE verifier for the paired client's token. A code
/// works once, whatever comes with it: a wrong verifier, client or address spends it and unpairs its client.
pub fn token(shared: &Shared, access: &dyn Access, request: &Request) -> Response {
    if let Err(refused) = only(request, "POST") {
        return refused;
    }
    let body = match request.body(MAX_SMALL_BYTES) {
        Ok(body) => body,
        Err(refused) => return refused,
    };
    let Some(pairs) = std::str::from_utf8(&body).ok().and_then(form) else {
        return refuse("invalid_request", "The body is a form: application/x-www-form-urlencoded.");
    };
    let value = |name: &str| pairs.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str()).filter(|value| !value.is_empty());
    match value("grant_type") {
        Some("authorization_code") => {}
        Some(_) => return refuse("unsupported_grant_type", "This server gives the authorization code grant alone. It has no refresh token: sign in again when the token stops working."),
        None => return refuse("invalid_request", "grant_type is authorization_code."),
    }
    let (Some(code), Some(verifier), Some(client), Some(redirect_uri)) = (value("code"), value("code_verifier"), value("client_id"), value("redirect_uri")) else {
        return refuse("invalid_request", "A token request has code, code_verifier, client_id and redirect_uri.");
    };
    if !(43..=128).contains(&verifier.len()) || !verifier.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~')) {
        return refuse("invalid_request", "code_verifier is 43 to 128 characters of A-Z, a-z, 0-9, \"-\", \".\", \"_\" and \"~\".");
    }
    let invalid = || refuse("invalid_grant", "This code does not work: it was used, it is over a minute old, or it was made for another client, address or verifier. Sign in again.");
    let Some(grant) = shared.flows.take_grant(code) else { return invalid() };
    let proven = unb64(&grant.challenge).is_some_and(|challenge| challenge == sha256(verifier));
    if access.now() >= grant.expires || grant.client_id != client || grant.redirect_uri != redirect_uri || !proven {
        unpair(access, &grant);
        return invalid();
    }
    Response::json(200, &json!({"access_token": grant.token, "token_type": "Bearer", "expires_in": TOKEN_LIFE_S, "scope": grant.scope})).with("Pragma", "no-cache")
}

/// `POST /oauth/mcp/revoke` (RFC 7009): a client gives its token back. The answer is the same for a token that was
/// never one.
pub fn revoke(access: &dyn Access, request: &Request) -> Response {
    if let Err(refused) = only(request, "POST") {
        return refused;
    }
    let body = match request.body(MAX_SMALL_BYTES) {
        Ok(body) => body,
        Err(refused) => return refused,
    };
    let token = std::str::from_utf8(&body).ok().and_then(form).and_then(|pairs| pairs.into_iter().find(|(key, value)| key == "token" && !value.is_empty()).map(|(_, value)| value));
    let Some(token) = token else { return refuse("invalid_request", "token is the token to give back.") };
    if let Ok(client) = access.client_of(&token) {
        let _ = access.sign_out(&client);
    }
    Response::json(200, &json!({}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_owner_chooses_from_five_levels_and_the_policy_takes_the_looser_ones_away() {
        let titles = |max_mode: &str| levels(max_mode).into_iter().map(|level| level.title).collect::<Vec<_>>();
        assert_eq!(titles(""), ["Read only", "Supervised", "Auto-accept edits", "Auto", "Full access"]);
        assert_eq!(titles("full-access").len(), 5);
        assert_eq!(titles("acceptEdits"), ["Read only", "Supervised", "Auto-accept edits"]);
        assert_eq!(titles("ask"), ["Read only", "Supervised"]);
        assert_eq!(titles("plan"), ["Read only", "Supervised"], "its threads are kept to the policy's mode, not refused");
        let full = |max_mode: &str| levels(max_mode).into_iter().filter(|level| level.full).map(|level| level.title).collect::<Vec<_>>();
        assert_eq!(
            (full(""), full("auto"), full("plan")),
            (vec!["Full access".to_string()], vec!["Auto".to_string()], vec!["Supervised".to_string()]),
            "the most there is comes with the tools for projects"
        );
        for level in levels("") {
            let scopes = if level.level == Level::ReadOnly { vec!["orchestration:read"] } else { vec!["orchestration:read", "orchestration:operate"] };
            assert_eq!(level.scopes, scopes, "no level gives a scope beyond these two");
            assert!(level.description.ends_with('.'));
        }
    }

    #[test]
    fn a_redirect_is_https_or_this_computer_and_carries_no_credentials() {
        for good in [
            "https://app.example.test/cb",
            "https://app.example.test:8443/cb?x=1",
            "http://127.0.0.1/cb",
            "http://127.0.0.1:5000/cb",
            "http://localhost/cb",
            "http://[::1]:7/cb",
            "http://LOCALHOST/cb",
        ] {
            assert!(redirect(good).is_some(), "{good}");
        }
        // Negative: plain http to another computer, a name that only starts like this one, credentials, a fragment,
        // another scheme, text with a line break, and an address too long to show.
        let long = format!("https://app.example.test/{}", "a".repeat(MAX_REDIRECT_BYTES));
        for bad in [
            "http://example.test/cb",
            "http://127.0.0.1.example.test/cb",
            "http://localhost.example.test/cb",
            "http://192.168.1.20/cb",
            "https://user@app.example.test/cb",
            "https://user:pw@app.example.test/cb",
            "https://app.example.test/cb#f",
            "https://app.example.test/cb#",
            "javascript:alert(1)",
            "data:text/html,x",
            "cursor://callback",
            "file:///etc/passwd",
            "/relative",
            "",
            "https://app.example.test/cb\nLocation: https://evil.example.test",
            "https://app.example.test/c b",
            long.as_str(),
        ] {
            assert!(redirect(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn a_loopback_redirect_matches_on_any_port_and_nothing_else_is_loose() {
        assert!(same_redirect("http://127.0.0.1/callback", "http://127.0.0.1:53123/callback"));
        assert!(same_redirect("http://localhost:1/cb?x=1", "http://localhost:2/cb?x=1"));
        assert!(same_redirect("https://app.example.test/cb", "https://app.example.test/cb"));
        // Negative: another path, another query, another loopback name, and any difference at all outside loopback.
        assert!(!same_redirect("http://127.0.0.1/callback", "http://127.0.0.1:53123/other"));
        assert!(!same_redirect("http://127.0.0.1/cb?x=1", "http://127.0.0.1:9/cb?x=2"));
        assert!(!same_redirect("http://127.0.0.1/cb", "http://localhost:9/cb"));
        assert!(!same_redirect("https://app.example.test/cb", "https://app.example.test:8443/cb"));
        assert!(!same_redirect("https://app.example.test/cb", "https://app.example.test/cb?x=1"));
        assert!(!same_redirect("https://app.example.test/cb", "http://127.0.0.1/cb"));
        assert_eq!(shown(&redirect("http://[::1]:7/cb").unwrap()), "[::1]:7");
        assert_eq!(shown(&redirect("https://app.example.test/cb").unwrap()), "app.example.test");
    }

    #[test]
    fn a_pairing_code_is_twelve_symbols_however_it_is_typed() {
        assert_eq!(typed_code("abcd-efgh-2zzy").as_deref(), Some("ABCDEFGH2ZZY"));
        assert_eq!(typed_code(" ABCD EFGH 2ZZY\n").as_deref(), Some("ABCDEFGH2ZZY"));
        // Negative: a symbol the alphabet leaves out because it reads like another, too few, too many, nothing.
        for bad in ["ABCD-EFGH-2ZZ0", "ABCD-EFGH-2ZZ1", "ABCD-EFGH-2ZZI", "ABCD-EFGH-2ZZO", "ABCD-EFGH-2ZZ", "ABCD-EFGH-2ZZYY", "", "hello", "ABCD-EFGH-2ZZ\u{e9}"] {
            assert!(typed_code(bad).is_none(), "{bad}");
        }
    }
}
