//! Events by webhook: the one place this module opens a connection out. It is off until the owner turns it on, and
//! then a subscription may only name a receiver whose origin the owner listed: `https://` anywhere, `http://` on this
//! computer alone. A receiver proves itself by echoing a challenge before it is sent anything. A delivery is signed
//! as Standard Webhooks sign (HMAC-SHA256 of `id.timestamp.body` with the subscriber's own secret), a redirect is
//! never followed, and a subscription ends with its lease, its client, its origin's place on the list or the switch.

use std::io::{Read as _, Write as _};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::shell::Url;
use base64::Engine as _;
use serde_json::{Value, json};

use super::access::Access;
use super::events::{self, Asked, Feed, Feeds, Filter, Kept, Position};
use super::rpc::{self, Fail};
use super::state::{Shared, SubscriptionView, iso};
use crate::client_access::{Client, End};

/// Origins the owner may list.
pub const MAX_ORIGINS: usize = 16;
/// A subscription lasts this long at most before its client renews it.
pub const MAX_TTL_MS: u64 = 60 * 60_000;
const MIN_TTL_MS: u64 = 60_000;
const DEFAULT_TTL_MS: u64 = 15 * 60_000;
/// T3 Code allows a hundred to a principal. A paired client here is one program of the owner's: eight is plenty, and
/// each one is a thread and a place calls go to.
const MAX_PER_CLIENT: usize = 8;
const MAX_SUBSCRIPTIONS: usize = 32;
const ATTEMPTS: u32 = 5;
/// The wait before the second attempt, from the start of the first. It doubles with each attempt.
const FIRST_RETRY_MS: u64 = 30_000;
const POST_LIMIT: Duration = Duration::from_secs(10);
/// A receiver that failed its challenge is not asked again for this long.
const FAILED_FOR_MS: u64 = 5 * 60_000;
const MAX_FAILED: usize = 64;
const MAX_URL_BYTES: usize = 2048;
/// More of a receiver's answer than this is not read.
const MAX_ANSWER_BYTES: usize = 64 * 1024;
const SECRET_PREFIX: &str = "whsec_";
const SECRET_BYTES: std::ops::RangeInclusive<usize> = 24..=64;

/// What a receiver answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Posted {
    pub status: u16,
    pub body: Vec<u8>,
}

/// Why a receiver gave no answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unreached {
    /// Nothing listens there, or its name does not resolve.
    Refused,
    Timeout,
    Tls,
}

/// Sends one POST and reads its answer. A redirect is an answer, never followed.
pub trait Transport: Send + Sync {
    fn post(&self, url: &str, headers: &[(String, String)], body: &str, limit: Duration) -> Result<Posted, Unreached>;
}

/// The system's `curl`, as the update check uses it: no TLS code of this app's own.
pub struct Curl;

/// The arguments of one POST. `-q` comes first so no `.curlrc` changes them, the address comes last behind `--` so
/// nothing in it reads as an option, and the scheme a redirect or a typo could switch to is ruled out.
fn curl_arguments(url: &str, headers: &[(String, String)], limit: Duration) -> Vec<String> {
    let plain = url.starts_with("http://");
    let mut arguments: Vec<String> = ["-q", "-sS", "--max-redirs", "0", "--max-filesize"].map(String::from).to_vec();
    arguments.push(MAX_ANSWER_BYTES.to_string());
    arguments.extend(["--max-time".to_string(), limit.as_secs().max(1).to_string(), "--proto".to_string(), if plain { "=http" } else { "=https" }.to_string()]);
    if plain {
        // A plain address is this computer's own: no proxy of the environment stands between.
        arguments.extend(["--noproxy".to_string(), "*".to_string()]);
    }
    for (name, value) in headers {
        let value: String = value.chars().filter(|c| !c.is_control()).collect();
        arguments.extend(["-H".to_string(), format!("{name}: {value}")]);
    }
    arguments.extend(["-X", "POST", "--data-binary", "@-", "-o", "-", "-w", "\n%{http_code}", "--"].map(String::from));
    arguments.push(url.to_string());
    arguments
}

/// curl's exit code as the reason a receiver gave no answer.
fn unreached(code: Option<i32>) -> Unreached {
    match code {
        Some(28) => Unreached::Timeout,
        Some(35 | 51 | 53 | 54 | 58 | 59 | 60 | 64 | 66 | 77 | 80 | 82 | 83 | 90 | 91) => Unreached::Tls,
        _ => Unreached::Refused,
    }
}

impl Transport for Curl {
    fn post(&self, url: &str, headers: &[(String, String)], body: &str, limit: Duration) -> Result<Posted, Unreached> {
        if !(url.starts_with("https://") || url.starts_with("http://")) {
            return Err(Unreached::Refused);
        }
        let mut child = Command::new("curl").args(curl_arguments(url, headers, limit)).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|_| Unreached::Refused)?;
        if let Some(mut input) = child.stdin.take() {
            // curl reads all of it before it connects; a write that fails shows in its exit code.
            let _ = input.write_all(body.as_bytes());
        }
        let mut answer = Vec::new();
        if let Some(output) = child.stdout.take() {
            let _ = output.take(MAX_ANSWER_BYTES as u64 + 16).read_to_end(&mut answer);
        }
        // Past the limit curl is still writing: nothing more is read, so it is stopped.
        let _ = child.kill();
        let status = child.wait().map_err(|_| Unreached::Refused)?;
        // The answer ends with the line `-w` wrote: the status.
        let cut = answer.iter().rposition(|byte| *byte == b'\n');
        let code = cut.and_then(|cut| std::str::from_utf8(&answer[cut + 1..]).ok()).and_then(|text| text.trim().parse::<u16>().ok()).filter(|code| *code >= 100);
        match (code, cut) {
            (Some(code), Some(cut)) => {
                answer.truncate(cut);
                Ok(Posted { status: code, body: answer })
            }
            _ => Err(unreached(status.code())),
        }
    }
}

/// A transport for a test that sends nothing.
#[cfg(test)]
pub struct NoTransport;

#[cfg(test)]
impl Transport for NoTransport {
    fn post(&self, _url: &str, _headers: &[(String, String)], _body: &str, _limit: Duration) -> Result<Posted, Unreached> {
        Err(Unreached::Refused)
    }
}

/// The origin of an address a webhook may go to: `https://host[:port]`, or `http://` under this computer's own name.
fn origin_of(url: &Url) -> Option<String> {
    let host = url.host_str()?;
    let local = matches!(host, "127.0.0.1" | "localhost" | "[::1]");
    if !(url.scheme() == "https" || (url.scheme() == "http" && local)) || !url.username().is_empty() || url.password().is_some() {
        return None;
    }
    Some(match url.port() {
        Some(port) => format!("{}://{host}:{port}", url.scheme()),
        None => format!("{}://{host}", url.scheme()),
    })
}

/// An origin as the owner lists it.
pub fn origin_of_setting(text: &str) -> Result<String, String> {
    let refused = || "A webhook receiver is listed by its origin, such as https://hooks.example.com: https, or http on this computer, with no path. Nothing was changed.".to_string();
    let text = text.trim();
    if text.is_empty() || text.len() > MAX_URL_BYTES {
        return Err(refused());
    }
    let url = Url::parse(text).map_err(|_| refused())?;
    if !matches!(url.path(), "" | "/") || url.query().is_some() || url.fragment().is_some() {
        return Err(refused());
    }
    origin_of(&url).ok_or_else(refused)
}

/// The address a subscription names, as it is called, with its origin.
fn receiver(text: &str) -> Option<(String, String)> {
    if text.len() > MAX_URL_BYTES || text.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    let url = Url::parse(text).ok()?;
    if url.fragment().is_some() {
        return None;
    }
    let origin = origin_of(&url)?;
    Some((url.as_str().to_string(), origin))
}

/// The key of a Standard Webhooks secret: `whsec_` and the base64 of 24 to 64 bytes.
fn secret_key(value: Option<&Value>) -> Result<Vec<u8>, Fail> {
    let refused = || Fail::params("delivery.secret is `whsec_` followed by the base64 of 24 to 64 random bytes");
    let text = value.and_then(Value::as_str).and_then(|text| text.strip_prefix(SECRET_PREFIX)).ok_or_else(refused)?;
    base64::engine::general_purpose::STANDARD.decode(text).ok().filter(|bytes| SECRET_BYTES.contains(&bytes.len())).ok_or_else(refused)
}

fn sha256_base64url(text: &str) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(ring::digest::digest(&ring::digest::SHA256, text.as_bytes()))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The same subscription asked for twice is one: its id is made of who asked, where it goes and what it is for.
fn subscription_id(client: &str, url: &str, name: &str, filter: &Filter) -> String {
    let canonical = json!([client, url, name, filter.canonical()]).to_string();
    format!("sub_{}", &hex(ring::digest::digest(&ring::digest::SHA256, canonical.as_bytes()).as_ref())[..32])
}

struct Lease {
    key: Vec<u8>,
    expires: u64,
    last_delivery: u64,
    last_error: String,
}

pub struct Subscription {
    id: String,
    client: String,
    event: usize,
    url: String,
    origin: String,
    filter: Filter,
    feed: Arc<Feed>,
    lease: Mutex<Lease>,
    ended: AtomicBool,
}

impl Subscription {
    fn live(&self, now: u64) -> bool {
        !self.ended.load(Ordering::SeqCst) && self.lease.lock().unwrap().expires > now
    }

    fn end(&self) {
        self.ended.store(true, Ordering::SeqCst);
    }

    fn status(&self) -> Value {
        let lease = self.lease.lock().unwrap();
        json!({
            "active": true,
            "lastDeliveryAt": (lease.last_delivery > 0).then(|| iso(lease.last_delivery)),
            "lastError": (!lease.last_error.is_empty()).then(|| lease.last_error.clone()),
        })
    }
}

struct Failed {
    client: String,
    url: String,
    until: u64,
    reason: &'static str,
}

/// The webhook subscriptions, and the receivers that lately failed their challenge.
#[derive(Default)]
pub struct Hooks {
    live: Mutex<Vec<Arc<Subscription>>>,
    failed: Mutex<Vec<Failed>>,
}

impl Hooks {
    /// The subscriptions still held, after those past their lease are ended.
    fn held(&self, now: u64) -> Vec<Arc<Subscription>> {
        let mut live = self.live.lock().unwrap();
        live.retain(|subscription| {
            let held = subscription.live(now);
            if !held {
                subscription.end();
            }
            held
        });
        live.clone()
    }

    /// Ends one subscription. False when there is none of that id.
    pub fn remove(&self, id: &str) -> bool {
        let mut live = self.live.lock().unwrap();
        let before = live.len();
        live.retain(|subscription| {
            if subscription.id == id {
                subscription.end();
            }
            subscription.id != id
        });
        live.len() != before
    }

    /// Ends every subscription, with no last call to its receiver.
    pub fn clear(&self) {
        for subscription in self.live.lock().unwrap().drain(..) {
            subscription.end();
        }
    }

    /// Ends the subscriptions that deliver to `origin`.
    pub fn drop_origin(&self, origin: &str) {
        self.live.lock().unwrap().retain(|subscription| {
            if subscription.origin == origin {
                subscription.end();
            }
            subscription.origin != origin
        });
    }

    pub fn views(&self, now: u64) -> Vec<SubscriptionView> {
        self.held(now)
            .iter()
            .map(|subscription| {
                let lease = subscription.lease.lock().unwrap();
                SubscriptionView {
                    id: subscription.id.clone(),
                    client: subscription.client.clone(),
                    event: events::NAMES[subscription.event].to_string(),
                    url: subscription.url.clone(),
                    expires: lease.expires,
                    last_delivery: lease.last_delivery,
                    last_error: lease.last_error.clone(),
                }
            })
            .collect()
    }

    fn failure(&self, client: &str, url: &str, now: u64) -> Option<&'static str> {
        let mut failed = self.failed.lock().unwrap();
        failed.retain(|entry| entry.until > now);
        failed.iter().find(|entry| entry.client == client && entry.url == url).map(|entry| entry.reason)
    }

    fn failed(&self, client: &str, url: &str, now: u64, reason: &'static str) {
        let mut failed = self.failed.lock().unwrap();
        failed.retain(|entry| entry.until > now && !(entry.client == client && entry.url == url));
        if failed.len() >= MAX_FAILED {
            failed.remove(0);
        }
        failed.push(Failed { client: client.into(), url: url.into(), until: now + FAILED_FOR_MS, reason });
    }
}

/// What a receiver's answer means for the call that got it: nothing, or the reason it failed.
fn judged(posted: &Result<Posted, Unreached>) -> Result<(), &'static str> {
    match posted {
        Ok(Posted { status: 200..=299, .. }) => Ok(()),
        Ok(Posted { status: 500.., .. }) => Err("http_5xx"),
        // A redirect is not followed, so to the caller it is an address that does not take the call.
        Ok(_) => Err("http_4xx"),
        Err(Unreached::Refused) => Err("connection_refused"),
        Err(Unreached::Timeout) => Err("timeout"),
        Err(Unreached::Tls) => Err("tls_error"),
    }
}

/// Sends `body` to a subscription's receiver, signed with its key.
fn send(shared: &Shared, url: &str, key: &[u8], subscription: &str, message: &str, body: &str) -> Result<Posted, Unreached> {
    let timestamp = (shared.now() / 1000).to_string();
    let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, key);
    let tag = ring::hmac::sign(&key, format!("{message}.{timestamp}.{body}").as_bytes());
    let headers = [
        ("content-type", "application/json".to_string()),
        ("user-agent", concat!("Agent/", env!("CARGO_PKG_VERSION")).to_string()),
        ("webhook-id", message.to_string()),
        ("webhook-timestamp", timestamp),
        ("webhook-signature", format!("v1,{}", base64::engine::general_purpose::STANDARD.encode(tag.as_ref()))),
        ("x-mcp-subscription-id", subscription.to_string()),
    ]
    .map(|(name, value)| (name.to_string(), value));
    shared.transport.post(url, &headers, body, POST_LIMIT)
}

fn callback_failed(reason: &'static str) -> Fail {
    Fail::rpc_with(rpc::CALLBACK_ENDPOINT, "The webhook receiver did not pass its check, so nothing is subscribed.", json!({"reason": reason}))
}

/// What `events/subscribe` and `events/unsubscribe` say of the receiver.
fn delivery_of(params: &Value) -> Result<&serde_json::Map<String, Value>, Fail> {
    let delivery = params.get("delivery").and_then(Value::as_object).ok_or_else(|| Fail::params("delivery says where events go: {mode, url, secret}"))?;
    match delivery.get("mode").and_then(Value::as_str) {
        Some("webhook") => Ok(delivery),
        _ => Err(Fail::params("delivery.mode is \"webhook\": this server delivers a subscription no other way")),
    }
}

/// `events/subscribe`: a new subscription once its receiver echoed a challenge, or more time for one already held.
pub fn subscribe(shared: &Arc<Shared>, access: &dyn Access, client: &Client, params: &Value) -> Result<Value, Fail> {
    let delivery = delivery_of(params)?;
    if !shared.webhooks_enabled() {
        return Err(Fail::rpc_with(rpc::UNSUPPORTED, "Webhook delivery is off on this computer. Its owner turns it on in Agent.", json!({"feature": "deliveryMode", "value": "webhook"})));
    }
    events::readable(client)?;
    let asked = Asked::read(params, true)?;
    let ttl = match params.get("ttlMs") {
        None | Some(Value::Null) => DEFAULT_TTL_MS,
        Some(value) => value.as_u64().ok_or_else(|| Fail::params("ttlMs is a whole number of milliseconds"))?.clamp(MIN_TTL_MS, MAX_TTL_MS),
    };
    let key = secret_key(delivery.get("secret"))?;
    let origins = shared.webhook_origins();
    let (url, origin) = delivery.get("url").and_then(Value::as_str).and_then(receiver).filter(|(_, origin)| origins.contains(origin)).ok_or_else(|| Fail::params("delivery.url is not allowed"))?;
    let filter = asked.filter(access, client)?;
    let now = shared.now();
    let id = subscription_id(&client.id, &url, events::NAMES[asked.name], &filter);
    let held = shared.hooks.held(now);
    if let Some(subscription) = held.iter().find(|subscription| subscription.id == id) {
        // The same subscription again: more time, perhaps a new secret, and how its deliveries go.
        {
            let mut lease = subscription.lease.lock().unwrap();
            lease.key = key;
            lease.expires = now + ttl;
        }
        shared.changed();
        let cursor = subscription.feed.cursor(subscription.feed.head());
        return Ok(json!({"id": id, "refreshBefore": iso(now + ttl), "cursor": cursor, "truncated": false, "deliveryStatus": subscription.status(), "resultType": "complete"}));
    }
    if held.iter().filter(|subscription| subscription.client == client.id).count() >= MAX_PER_CLIENT {
        return Err(Fail::rpc_with(rpc::EXHAUSTED, "This client holds as many webhook subscriptions as it may. Unsubscribe one first.", json!({"limit": "subscriptions", "max": MAX_PER_CLIENT})));
    }
    if held.len() >= MAX_SUBSCRIPTIONS {
        return Err(Fail::rpc_with(rpc::EXHAUSTED, "This computer holds as many webhook subscriptions as it may.", json!({"limit": "subscriptions", "max": MAX_SUBSCRIPTIONS})));
    }
    if let Some(reason) = shared.hooks.failure(&client.id, &url, now) {
        return Err(callback_failed(reason));
    }
    // The receiver proves it reads this address before anything about a session is sent to it.
    let challenge = shared.secret(32).map_err(Fail::internal)?;
    let message = format!("msg_verification_{}", shared.secret(12).map_err(Fail::internal)?);
    let posted = send(shared, &url, &key, &id, &message, &json!({"type": "verification", "challenge": challenge}).to_string());
    let echoed = |posted: &Posted| serde_json::from_slice::<Value>(&posted.body).ok().is_some_and(|answer| answer["challenge"] == json!(challenge));
    let checked = judged(&posted).and_then(|()| if posted.as_ref().is_ok_and(echoed) { Ok(()) } else { Err("challenge_failed") });
    if let Err(reason) = checked {
        shared.hooks.failed(&client.id, &url, shared.now(), reason);
        return Err(callback_failed(reason));
    }
    let feed = Feeds::ensure(shared, access, client)?;
    let from = feed.position(asked.cursor.as_deref());
    let (start, truncated) = match from {
        Position::Seq(seq) => (seq, feed.missed(seq, asked.name)),
        Position::Stale => (0, true),
    };
    let now = shared.now();
    let subscription = Arc::new(Subscription {
        id: id.clone(),
        client: client.id.clone(),
        event: asked.name,
        url,
        origin,
        filter,
        feed: feed.clone(),
        lease: Mutex::new(Lease { key, expires: now + ttl, last_delivery: 0, last_error: String::new() }),
        ended: AtomicBool::new(false),
    });
    // The owner may have turned webhooks off, or taken the origin away, while the receiver was asked.
    if !shared.webhooks_enabled() || !shared.webhook_origins().contains(&subscription.origin) {
        return Err(Fail::params("delivery.url is not allowed"));
    }
    feed.pin();
    shared.hooks.live.lock().unwrap().push(subscription.clone());
    let worker = (shared.clone(), subscription.clone());
    let spawned = std::thread::Builder::new().name("external-mcp-webhook".into()).spawn(move || {
        deliver(&worker.0, &worker.1, start);
        worker.1.feed.unpin();
        worker.0.changed();
    });
    if spawned.is_err() {
        shared.hooks.remove(&id);
        feed.unpin();
        return Err(Fail::internal("This computer could not start the delivery. Nothing is subscribed."));
    }
    shared.changed();
    Ok(json!({"id": id, "refreshBefore": iso(now + ttl), "cursor": feed.cursor(start), "truncated": truncated, "resultType": "complete"}))
}

/// `events/unsubscribe`: the subscription the same client made for the same receiver, event and arguments.
pub fn unsubscribe(shared: &Arc<Shared>, access: &dyn Access, client: &Client, params: &Value) -> Result<Value, Fail> {
    let delivery = delivery_of(params)?;
    let asked = Asked::read(params, true)?;
    let filter = asked.filter(access, client)?;
    let found =
        delivery.get("url").and_then(Value::as_str).and_then(receiver).map(|(url, _)| subscription_id(&client.id, &url, events::NAMES[asked.name], &filter)).is_some_and(|id| shared.hooks.remove(&id));
    if !found {
        return Err(Fail::rpc_with(rpc::NOT_FOUND, "This client holds no such subscription.", json!({"kind": "subscription"})));
    }
    shared.changed();
    Ok(json!({"resultType": "complete"}))
}

/// A message about the subscription itself, sent once.
fn control(shared: &Shared, subscription: &Subscription, kind: &str, body: &Value) {
    let Ok(nonce) = shared.secret(12) else { return };
    let key = subscription.lease.lock().unwrap().key.clone();
    let _ = send(shared, &subscription.url, &key, &subscription.id, &format!("msg_{kind}_{nonce}"), &body.to_string());
}

/// Sends the events of a subscription in order, from the event after `position`, until the subscription ends.
fn deliver(shared: &Arc<Shared>, subscription: &Arc<Subscription>, mut position: u64) {
    let gone = |now: u64| shared.stopped() || !subscription.live(now);
    loop {
        if gone(shared.now()) {
            break;
        }
        let scan = subscription.feed.scan(Position::Seq(position), subscription.event, &subscription.filter, None, 1);
        if scan.truncated {
            // More happened than the feed keeps while a delivery was held up: the receiver is told there is a gap.
            control(shared, subscription, "gap", &json!({"type": "gap", "cursor": subscription.feed.cursor(scan.position)}));
        }
        if let Some(kept) = scan.events.first() {
            event(shared, subscription, kept, &gone);
            position = kept.seq;
            continue;
        }
        position = scan.position;
        if let Some(end) = subscription.feed.ended() {
            if !gone(shared.now()) && end != End::Stopped {
                let message = match end {
                    End::Revoked => "Access revoked",
                    End::Expired => "Access expired",
                    _ => "The event feed fell behind. Subscribe again.",
                };
                let code = if end == End::Lagged { rpc::INTERNAL } else { rpc::FORBIDDEN };
                control(shared, subscription, "terminated", &json!({"type": "terminated", "error": {"code": code, "message": message}}));
            }
            break;
        }
        subscription.feed.wait(shared.tick);
    }
    shared.hooks.remove(&subscription.id);
}

/// Delivers one event: up to five attempts, each later than the last, and none after the receiver says it is gone
/// or that the body is too large.
fn event(shared: &Arc<Shared>, subscription: &Subscription, kept: &Kept, gone: &dyn Fn(u64) -> bool) {
    let sent = events::event_json(&subscription.feed, kept, subscription.filter.project(&kept.session));
    let delivery = format!("evt_{}", &sha256_base64url(&format!("{}\0{}", subscription.id, sent["eventId"].as_str().unwrap_or_default()))[..22]);
    let body = json!({"eventId": delivery, "name": sent["name"], "timestamp": sent["timestamp"], "data": sent["data"], "cursor": sent["cursor"]}).to_string();
    let mut wait = FIRST_RETRY_MS;
    for attempt in 1..=ATTEMPTS {
        let started = shared.now();
        if gone(started) {
            return;
        }
        let key = subscription.lease.lock().unwrap().key.clone();
        let posted = send(shared, &subscription.url, &key, &subscription.id, &delivery, &body);
        let failed = judged(&posted);
        {
            let mut lease = subscription.lease.lock().unwrap();
            match failed {
                Ok(()) => (lease.last_delivery, lease.last_error) = (started, String::new()),
                Err(reason) => lease.last_error = reason.to_string(),
            }
        }
        shared.changed();
        let kept_by_receiver = matches!(posted, Ok(Posted { status: 410 | 413, .. }));
        if failed.is_ok() || kept_by_receiver || attempt == ATTEMPTS {
            return;
        }
        while shared.now() < started + wait {
            if gone(shared.now()) {
                return;
            }
            std::thread::sleep(shared.tick);
        }
        wait *= 2;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curl_is_told_one_scheme_no_redirect_and_the_address_last() {
        let headers = [("webhook-id".to_string(), "evt_1\r\nx-injected: 1".to_string())];
        let arguments = curl_arguments("https://hooks.example.test/in?-o=/tmp/x", &headers, Duration::from_secs(10));
        assert_eq!(arguments[0], "-q", "no .curlrc changes what is sent");
        let at = |flag: &str| arguments.iter().position(|argument| argument == flag).unwrap_or_else(|| panic!("no {flag}"));
        assert_eq!(arguments[at("--proto") + 1], "=https");
        assert_eq!(arguments[at("--max-redirs") + 1], "0");
        assert_eq!(arguments[at("--max-time") + 1], "10");
        assert!(!arguments.iter().any(|argument| argument == "-L" || argument == "--location" || argument == "-k" || argument == "--insecure"));
        assert_eq!(arguments[arguments.len() - 2..], ["--".to_string(), "https://hooks.example.test/in?-o=/tmp/x".to_string()], "nothing in the address reads as an option");
        assert_eq!(arguments[at("-H") + 1], "webhook-id: evt_1x-injected: 1", "a header is one line");
        assert!(!arguments.iter().any(|argument| argument == "--noproxy"));
        // A plain address is this computer's, reached directly.
        let local = curl_arguments("http://127.0.0.1:8787/in", &[], Duration::from_millis(1));
        assert_eq!((local[local.iter().position(|argument| argument == "--proto").unwrap() + 1].as_str(), local.contains(&"--noproxy".to_string())), ("=http", true));
        assert_eq!(
            (unreached(Some(7)), unreached(Some(6)), unreached(Some(28)), unreached(Some(60)), unreached(None)),
            (Unreached::Refused, Unreached::Refused, Unreached::Timeout, Unreached::Tls, Unreached::Refused)
        );
        // Negative: an address that is neither scheme is not handed to curl at all.
        assert_eq!(Curl.post("file:///etc/passwd", &[], "{}", Duration::from_secs(1)), Err(Unreached::Refused));
        assert_eq!(Curl.post("-o/tmp/x", &[], "{}", Duration::from_secs(1)), Err(Unreached::Refused));
    }

    #[test]
    fn a_receiver_is_an_https_address_or_this_computer_without_credentials() {
        assert_eq!(receiver("https://Hooks.Example.test:443/in?a=1"), Some(("https://hooks.example.test/in?a=1".to_string(), "https://hooks.example.test".to_string())));
        assert_eq!(receiver("http://localhost:8787/in").unwrap().1, "http://localhost:8787");
        assert_eq!(receiver("http://[::1]:8787/in").unwrap().1, "http://[::1]:8787");
        // Negative: a plain address elsewhere, credentials, a fragment, another scheme, a line break, a name that
        // only starts like this computer's.
        for bad in [
            "http://hooks.example.test/in",
            "https://user:pw@hooks.example.test/in",
            "https://user@hooks.example.test/in",
            "https://hooks.example.test/in#x",
            "ftp://hooks.example.test/in",
            "https://hooks.example.test/in\nx",
            "http://localhost.example.test/in",
            "http://127.0.0.1.example.test/in",
            "",
        ] {
            assert_eq!(receiver(bad), None, "{bad}");
        }
        assert_eq!(origin_of_setting(" https://hooks.example.test/ ").unwrap(), "https://hooks.example.test");
        assert!(origin_of_setting("https://hooks.example.test/?x=1").is_err() && origin_of_setting("https://hooks.example.test/#x").is_err());
    }

    #[test]
    fn a_subscription_is_named_by_who_asked_where_it_goes_and_what_for() {
        let all = Filter::default();
        let id = subscription_id("client-1", "https://hooks.example.test/in", "thread.run_settled", &all);
        assert!(id.starts_with("sub_") && id.len() == 36 && id[4..].bytes().all(|byte| byte.is_ascii_hexdigit()));
        assert_eq!(id, subscription_id("client-1", "https://hooks.example.test/in", "thread.run_settled", &all));
        for other in [
            subscription_id("client-2", "https://hooks.example.test/in", "thread.run_settled", &all),
            subscription_id("client-1", "https://hooks.example.test/other", "thread.run_settled", &all),
            subscription_id("client-1", "https://hooks.example.test/in", "thread.needs_input", &all),
        ] {
            assert_ne!(id, other);
        }
        assert!(secret_key(Some(&json!(format!("whsec_{}", base64::engine::general_purpose::STANDARD.encode([1u8; 24]))))).is_ok());
        assert!(
            secret_key(Some(&json!(format!("whsec_{}", base64::engine::general_purpose::STANDARD.encode([1u8; 65]))))).is_err()
                && secret_key(Some(&json!("whsec_not base64"))).is_err()
                && secret_key(None).is_err()
        );
    }
}
