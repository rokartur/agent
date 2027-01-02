//! This computer working on a linked one: the other end of `inbound.rs`. A link's token goes only to a route that
//! first proved it is the linked computer (`prove`), so a route the user typed wrong, or one that now leads
//! somewhere else, never receives it. Each call through a route that answers moves the link's 30 days forward.

use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::access::Access;
use super::address::{self, Origin};
use super::agent_updates;
use super::batch::{self, BatchReport, Outcome, Report};
use super::devices;
use super::hosts::{Hosts, ROUTE_KEPT_MS, unusable};
use super::model::{self, Link, Pr};
use super::race;
use super::secret::{self, Token};
use super::settings;
use super::wire::{self, Answer, Call};

/// Where the routes of linked environments are, on every computer's client access listener.
pub const BASE: &str = "/client/v1/x/links/";
/// The protocol both ends speak; a computer that answers with another says so.
pub const PROTOCOL: u64 = 1;
/// The pause before a route that did not answer is tried once more.
const PAUSE: Duration = Duration::from_secs(1);
/// What another computer says is shown at most this long, as one line.
const SAID_MAX: usize = 500;
/// How long a call that makes the other computer work may take to answer: starting a session there waits for its
/// agent to start, as that computer's own window does.
const WORK_TIMEOUT: Duration = Duration::from_secs(200);
/// The same for a recording: a model there gets a minute to load and ten to answer (speech/transcriber.rs), and may be
/// at work on another one first.
const TRANSCRIBE_TIMEOUT: Duration = Duration::from_secs(25 * 60);

/// Routes that change nothing there, so a second try after a lost answer does no harm. Any other is sent once: a
/// prompt sent twice would run twice.
fn repeatable(name: &str) -> bool {
    matches!(name, "me" | "load" | "sessions" | "projects" | "records" | "voice" | settings::READ | devices::READ | agent_updates::READ)
}

pub fn path(name: &str) -> String {
    format!("{BASE}{name}")
}

/// Text another computer sent, made safe to show and to give an agent: one line, no control characters, bounded.
pub fn said(text: &str) -> String {
    let line: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let line = line.trim();
    if line.chars().count() > SAID_MAX { format!("{}…", line.chars().take(SAID_MAX).collect::<String>()) } else { line.to_string() }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Hello {
    pub environment: String,
    pub name: String,
    #[serde(default)]
    pub protocol: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
struct Redeemed {
    link: String,
    token: String,
    environment: String,
    name: String,
    access: Access,
    #[serde(default)]
    pr: Pr,
    #[serde(default)]
    expires: u64,
}

/// Why linking with one computer did not work, by kind, for "Link several…".
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    Unreachable(String),
    Code(String),
    Wrong(String),
    Failed(String),
}

impl Failure {
    pub fn message(&self) -> &str {
        match self {
            Failure::Unreachable(message) | Failure::Code(message) | Failure::Wrong(message) | Failure::Failed(message) => message,
        }
    }
}

/// A link made or renewed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct Linked {
    pub id: String,
    pub label: String,
    pub access: Access,
    /// It was linked before: the new token replaced the old one, which no longer works.
    pub renewed: bool,
}

/// What became of a forgotten link on the other computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum There {
    /// It heard of it and ended the link there too.
    Ended,
    /// The link had already ended there: revoked there, or expired. Nothing was sent.
    AlreadyEnded,
    /// Linked environments are off here, so nothing was sent.
    NotTold,
    /// No route to it answered.
    NoAnswer,
}

/// What forgetting a link did.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct Forgotten {
    pub label: String,
    pub there: There,
}

/// What a computer refused, in its words.
fn refusal(origin: &Origin, answer: &Answer) -> String {
    let (_, message) = answer.error();
    if message.is_empty() { format!("{} answered {} without saying why.", origin.origin(), answer.status) } else { said(&message) }
}

/// What the computer at `origin` says it is.
pub fn hello(hosts: &Hosts, origin: &Origin) -> Result<Hello, Failure> {
    let answer = wire::send_retrying(&*hosts.net, origin, &Call::get(&path("hello")), origin.timeout(), PAUSE).map_err(|fault| Failure::Unreachable(fault.message().to_string()))?;
    match answer.status {
        200 => {
            let hello = serde_json::from_value::<Hello>(answer.result()).ok().filter(|hello| !hello.environment.is_empty() && hello.environment.len() <= 64);
            let hello = hello.ok_or_else(|| Failure::Failed(format!("{} answered, but not as Agent with linked environments.", origin.origin())))?;
            if hello.protocol != PROTOCOL {
                return Err(Failure::Failed(format!("{} runs a version of Agent whose links work differently. Update Agent on both computers.", origin.origin())));
            }
            Ok(Hello { name: model::plain(&hello.name), ..hello })
        }
        421 => Err(Failure::Failed(format!("{} is not one of that computer's client access addresses. Add it there, in Settings → Client access.", origin.origin()))),
        404 => Err(Failure::Failed(format!("{} does not take links. On that computer, turn on client access and Linked environments.", origin.origin()))),
        _ => Err(Failure::Failed(refusal(origin, &answer))),
    }
}

type RouteResult<T> = Result<(String, T), Vec<(String, String)>>;

impl Hosts {
    /// The link an agent or a command names: its id here, the other computer's environment id, or its name.
    pub fn resolve(&self, named: &str) -> Option<String> {
        let store = self.store.lock().unwrap();
        let links = &store.stored.links;
        links
            .iter()
            .find(|link| link.id == named || link.environment == named)
            .or_else(|| links.iter().find(|link| link.shown().eq_ignore_ascii_case(named.trim()) || link.label.eq_ignore_ascii_case(named.trim())))
            .map(|link| link.id.clone())
    }

    /// A link that may be used now, and its token.
    pub(super) fn usable(&self, named: &str) -> Result<(Link, Token), String> {
        let id = self.resolve(named).ok_or_else(|| format!("This computer is not linked to {}. environment_links lists the linked ones.", said(named)))?;
        let store = self.store.lock().unwrap();
        let link = store.link(&id).cloned().ok_or("This linked environment is no longer in the list.")?;
        if let Some(reason) = unusable(&link, self.now()) {
            return Err(reason);
        }
        let token = store.token(&id).ok_or_else(|| format!("The link to {} lost its key. Link it again with a new pairing code from {}.", link.shown(), link.shown()))?;
        Ok((link, token))
    }

    /// Links this computer to the one at `route` with a pairing code made there, for `access`. A computer linked
    /// before is renewed: the new token replaces the old one, which that computer revokes. With `expect`, only that
    /// environment may answer.
    pub fn link(&self, route: &str, code: &str, access: Access, pr: Pr, expect: Option<&str>) -> Result<Linked, Failure> {
        self.active().map_err(Failure::Failed)?;
        let origin = address::parse(route).map_err(Failure::Failed)?;
        let hello = hello(self, &origin)?;
        let mine = self.environment();
        if hello.environment == mine {
            return Err(Failure::Failed("That address is this environment.".into()));
        }
        if let Some(expected) = expect
            && hello.environment != expected
        {
            return Err(Failure::Wrong(format!("{} answered as another environment, {}.", origin.origin(), hello.name)));
        }
        if secret::code_digest(code).is_none() {
            return Err(Failure::Code("That is not a pairing code. A code reads like ABCD-EFGH-JKMN.".into()));
        }
        let body = json!({"code": code.trim(), "environment": mine, "name": self.name(), "access": access});
        // Sent once: a code works once, and a second try after a lost answer would only be refused. Even over loopback it
        // gets the longer wait: the computer there writes its files to disk before it answers.
        let answer = self.net.send(&origin, &Call::post(&path("redeem"), body), address::REMOTE_TIMEOUT).map_err(|fault| Failure::Unreachable(fault.message().to_string()))?;
        let redeemed = match answer.status {
            200 => serde_json::from_value::<Redeemed>(answer.result()).map_err(|_| Failure::Failed(format!("{} answered, but not with a link.", origin.origin())))?,
            403 | 429 => return Err(Failure::Code(format!("{} refused the code: {}", origin.origin(), refusal(&origin, &answer)))),
            _ => return Err(Failure::Failed(refusal(&origin, &answer))),
        };
        let token = Token::presented(&redeemed.token).ok_or_else(|| Failure::Failed(format!("{} answered with a key this version does not take.", origin.origin())))?;
        if redeemed.environment != hello.environment || redeemed.link.is_empty() || redeemed.link.len() > 64 {
            return Err(Failure::Wrong(format!("{} answered as another environment.", origin.origin())));
        }
        let now = self.now();
        let route = origin.origin();
        let name = model::plain(&redeemed.name);
        let made = self.store.lock().unwrap().change(|stored, secrets| {
            let renewed = stored.links.iter().any(|link| link.environment == redeemed.environment);
            if !renewed && stored.links.len() >= model::MAX_LINKS {
                return Err(format!("Agent keeps up to {} linked environments. Forget one first.", model::MAX_LINKS));
            }
            if !renewed {
                stored.links.push(Link { id: secret::id()?, environment: redeemed.environment.clone(), weight: model::NORMAL, created: now, routes: vec![route.clone()], pr, ..Link::default() });
            }
            let link = stored.links.iter_mut().find(|link| link.environment == redeemed.environment).ok_or("The link was not kept.")?;
            link.remote = redeemed.link.clone();
            link.label = name.clone();
            link.access = redeemed.access;
            link.remote_pr = redeemed.pr;
            link.reached = now;
            link.failed = 0;
            link.expires = if redeemed.expires > now { redeemed.expires.min(now + model::LINK_LIFE_MS) } else { now + model::LINK_LIFE_MS };
            link.error.clear();
            link.ended.clear();
            link.refused.retain(|refused| *refused != route);
            if !link.routes.contains(&route) && link.routes.len() < model::MAX_ROUTES {
                link.routes.push(route.clone());
            }
            link.route = route.clone();
            secrets.links.insert(link.id.clone(), token.expose().to_string());
            Ok(Linked { id: link.id.clone(), label: link.shown().to_string(), access: link.access, renewed })
        });
        let made = made.map_err(Failure::Failed)?;
        self.winners.lock().unwrap().insert(made.id.clone(), (route, now));
        self.wake();
        self.changed();
        Ok(made)
    }

    /// "Link several…": every line's computer, four at a time. A computer already linked is left as it is.
    pub fn link_batch(&self, text: &str, access: Access, pr: Pr) -> BatchReport {
        let (entries, mut reports) = batch::parse(text);
        for chunk in entries.chunks(batch::CONCURRENCY) {
            let done: Vec<Report> = std::thread::scope(|scope| {
                let running: Vec<_> = chunk.iter().map(|entry| (entry, scope.spawn(move || self.batch_one(entry, access, pr)))).collect();
                running
                    .into_iter()
                    .map(|(entry, running)| {
                        running.join().unwrap_or_else(|_| Report {
                            line: entry.line as u32,
                            origin: entry.origin.clone(),
                            outcome: Outcome::Failed,
                            message: format!("{} could not be linked.", entry.origin),
                        })
                    })
                    .collect()
            });
            reports.extend(done);
        }
        reports.sort_by_key(|report| report.line);
        BatchReport { summary: batch::summary(&reports), reports }
    }

    fn batch_one(&self, entry: &batch::Entry, access: Access, pr: Pr) -> Report {
        let report = |outcome, message: String| Report { line: entry.line as u32, origin: entry.origin.clone(), outcome, message };
        let origin = match address::parse(&entry.origin) {
            Ok(origin) => origin,
            Err(reason) => return report(Outcome::Failed, reason),
        };
        match hello(self, &origin) {
            Err(Failure::Unreachable(_)) => return report(Outcome::Unreachable, format!("{} did not answer.", entry.origin)),
            Err(failure) => return report(Outcome::Failed, failure.message().to_string()),
            Ok(hello) => {
                if let Some(id) = self.resolve(&hello.environment) {
                    let name = self.store.lock().unwrap().link(&id).map(|link| link.shown().to_string()).unwrap_or_default();
                    return report(Outcome::Kept, format!("{} is already linked as {name}, left as it is.", entry.origin));
                }
            }
        }
        match self.link(&entry.origin, &entry.code, access, pr, None) {
            Ok(linked) => report(Outcome::Linked, format!("{} linked as {}.", entry.origin, linked.label)),
            Err(Failure::Unreachable(_)) => report(Outcome::Unreachable, format!("{} did not answer.", entry.origin)),
            Err(Failure::Code(_)) => report(Outcome::CodeRefused, format!("{} refused the code. Make a new one on that computer.", entry.origin)),
            Err(Failure::Wrong(message)) => report(Outcome::WrongEnvironment, message),
            Err(Failure::Failed(message)) => report(Outcome::Failed, message),
        }
    }

    /// Checks `link`'s routes and returns the first that proves it is the linked computer, raced as T3 Code does.
    fn prove_routes(&self, link: &Link, token: &Token) -> RouteResult<Origin> {
        self.prove_identity(link, token).map(|(route, (origin, _))| (route, origin))
    }

    fn prove_identity(&self, link: &Link, token: &Token) -> RouteResult<(Origin, String)> {
        let (net, remote, environment, digest) = (self.net.clone(), link.remote.clone(), link.environment.clone(), token.digest());
        let check: race::Check<(Origin, String)> = Arc::new(move |route: &str| {
            let origin = address::parse(route)?;
            let nonce = secret::nonce()?;
            let answer =
                net.send(&origin, &Call::post(&path("prove"), json!({"link": remote, "nonce": nonce})), race::CHECK_TIMEOUT.min(origin.timeout())).map_err(|fault| fault.message().to_string())?;
            match answer.status {
                200 => {
                    let result = answer.result();
                    let proof = result["proof"].as_str().unwrap_or_default();
                    if result["environment"].as_str() == Some(environment.as_str()) && secret::same(proof, &secret::proof(&digest, &nonce)) {
                        Ok((origin, model::plain(result["name"].as_str().unwrap_or_default())))
                    } else {
                        Err(format!("{} answered as another environment.", origin.origin()))
                    }
                }
                401 => Err(format!("ended:{}", answer.error().0)),
                _ => Err(format!("{} does not take this link: {}", origin.origin(), refusal(&origin, &answer))),
            }
        });
        race::race(&link.routes, race::HEAD_START, check)
    }

    /// The route to use for `link`: the last that proved itself within a minute, or the winner of a new race.
    fn route(&self, link: &Link, token: &Token) -> Result<Origin, String> {
        let now = self.now();
        let kept = self.winners.lock().unwrap().get(&link.id).cloned();
        if let Some((route, at)) = kept
            && at + ROUTE_KEPT_MS > now
            && link.routes.contains(&route)
            && let Ok(origin) = address::parse(&route)
        {
            return Ok(origin);
        }
        match self.prove_routes(link, token) {
            Ok((route, origin)) => {
                self.winners.lock().unwrap().insert(link.id.clone(), (route, now));
                Ok(origin)
            }
            Err(failures) => Err(self.unreached(link, &failures)),
        }
    }

    /// Notes that no route answered, or that the link ended there, and says so.
    fn unreached(&self, link: &Link, failures: &[(String, String)]) -> String {
        self.winners.lock().unwrap().remove(&link.id);
        let now = self.now();
        if let Some(reason) = failures.iter().find_map(|(_, failure)| failure.strip_prefix("ended:")) {
            let reason = if matches!(reason, "revoked" | "expired" | "unlinked") { reason } else { "revoked" };
            self.end_link(&link.id, reason);
            let ended = self.store.lock().unwrap().link(&link.id).cloned();
            return ended.and_then(|link| unusable(&link, now)).unwrap_or_else(|| format!("{} ended this link.", link.shown()));
        }
        let message = format!("{} did not answer at {}.", link.shown(), link.routes.join(", "));
        let first = failures.iter().map(|(_, failure)| failure.as_str()).find(|failure| !failure.is_empty()).unwrap_or_default().to_string();
        let _ = self.store.lock().unwrap().change(|stored, _| {
            if let Some(link) = stored.links.iter_mut().find(|known| known.id == link.id) {
                link.failed = now;
                link.error = if first.is_empty() { message.clone() } else { said(&first) };
            }
            Ok(())
        });
        self.changed();
        message
    }

    fn end_link(&self, id: &str, reason: &str) {
        let _ = self.store.lock().unwrap().change(|stored, _| {
            if let Some(link) = stored.links.iter_mut().find(|link| link.id == id) {
                link.ended = reason.to_string();
            }
            Ok(())
        });
        self.changed();
    }

    /// Calls the route `name` of the linked computer `named` with `body`, and returns its result.
    pub fn call(&self, named: &str, name: &str, body: Value) -> Result<Value, String> {
        self.active()?;
        let (link, token) = self.usable(named)?;
        let origin = self.route(&link, &token)?;
        let call = Call::post(&path(name), body).with_token(token.expose());
        let patience = if name == "transcribe" { TRANSCRIBE_TIMEOUT } else { WORK_TIMEOUT };
        let sent = if repeatable(name) { wire::send_retrying(&*self.net, &origin, &call, origin.timeout(), PAUSE) } else { self.net.send(&origin, &call, patience) };
        let answer = match sent {
            Ok(answer) => answer,
            Err(fault) => return Err(self.unreached(&link, &[(origin.origin(), fault.message().to_string())])),
        };
        let result = self.answered(&link, &origin, &answer);
        if matches!(name, settings::READ | settings::CHANGE | agent_updates::READ | agent_updates::CHANGE) && answer.status == 404 && answer.error().0 == "not_found" {
            // It took the link and has no such route: a version before this one.
            return Err(format!("{} runs a version of Agent whose settings cannot be changed from here. Update Agent on it.", link.shown()));
        }
        if matches!(name, devices::READ | devices::REVOKE) && answer.status == 404 && answer.error().0 == "not_found" {
            return Err(format!("{} runs a version of Agent whose devices cannot be seen from here. Update Agent on it.", link.shown()));
        }
        result
    }

    /// Takes what a linked computer answered: the link is renewed by an answer, ended by its refusal.
    fn answered(&self, link: &Link, origin: &Origin, answer: &Answer) -> Result<Value, String> {
        let now = self.now();
        let route = origin.origin();
        if answer.status == 401 {
            let code = answer.error().0;
            if matches!(code.as_str(), "revoked" | "expired" | "unlinked") {
                self.end_link(&link.id, &code);
                let ended = self.store.lock().unwrap().link(&link.id).cloned();
                return Err(ended.and_then(|link| unusable(&link, now)).unwrap_or_else(|| refusal(origin, answer)));
            }
            let _ = self.store.lock().unwrap().change(|stored, _| {
                if let Some(link) = stored.links.iter_mut().find(|known| known.id == link.id)
                    && !link.refused.contains(&route)
                {
                    link.refused.push(route.clone());
                }
                Ok(())
            });
            self.winners.lock().unwrap().remove(&link.id);
            self.changed();
            return Err(format!("{} refused this link at {route}. Link it again with a new pairing code from {}.", link.shown(), link.shown()));
        }
        if answer.status == 404 && answer.error().0 == "links_off" {
            // Linked environments, or client access, went off there: it answers as nothing, which renews nothing.
            let message = format!("{} does not take links now. On that computer, turn on client access and Linked environments.", link.shown());
            let _ = self.store.lock().unwrap().change(|stored, _| {
                if let Some(known) = stored.links.iter_mut().find(|known| known.id == link.id) {
                    known.error = message.clone();
                }
                Ok(())
            });
            self.winners.lock().unwrap().remove(&link.id);
            self.changed();
            return Err(message);
        }
        // A setting it does not let this computer change is said on the settings page: the link itself works.
        let failing = answer.status >= 500 || (answer.status == 403 && !answer.error().0.starts_with(settings::REFUSED));
        let ok = answer.ok();
        let changed = self.store.lock().unwrap().change(|stored, _| {
            let Some(known) = stored.links.iter_mut().find(|known| known.id == link.id) else { return Ok(false) };
            let before = known.clone();
            if ok || !failing {
                // The computer answered as itself: the link is in use.
                if known.reached + 60_000 <= now || known.failed > known.reached {
                    known.reached = now;
                    known.expires = now + model::LINK_LIFE_MS;
                }
                known.failed = 0;
                known.route = route.clone();
                known.refused.retain(|refused| *refused != route);
            }
            if ok {
                known.error.clear();
            } else if failing {
                known.error = refusal(origin, answer);
            }
            Ok(*known != before)
        });
        if changed.unwrap_or(false) {
            self.changed();
        }
        if ok { Ok(answer.result()) } else { Err(refusal(origin, answer)) }
    }

    /// Removes a link here, then tells the other computer, at a route that proves it is that computer, so the link
    /// ends there too. When none answers, the link is gone here all the same, and the owner is told to revoke it there.
    pub fn forget(&self, id: &str) -> Result<Forgotten, String> {
        if let Some(reason) = self.store.lock().unwrap().broken.clone() {
            return Err(reason);
        }
        let (link, token) = {
            let mut store = self.store.lock().unwrap();
            let link = store.link(id).cloned().ok_or("This linked environment is no longer in the list.")?;
            let token = store.token(id);
            store.change(|stored, _| {
                stored.links.retain(|known| known.id != id);
                Ok(())
            })?;
            (link, token)
        };
        self.winners.lock().unwrap().remove(id);
        self.changed();
        let there = if !link.ended.is_empty() || unusable(&link, self.now()).is_some() {
            There::AlreadyEnded
        } else if self.active().is_err() {
            There::NotTold
        } else if token.is_some_and(|token| match self.prove_routes(&link, &token) {
            Ok((_, origin)) => self.net.send(&origin, &Call::post(&path("unlink"), json!({})).with_token(token.expose()), origin.timeout()).is_ok_and(|answer| answer.ok() || answer.status == 401),
            Err(_) => false,
        }) {
            There::Ended
        } else {
            There::NoAnswer
        };
        Ok(Forgotten { label: link.shown().to_string(), there })
    }

    /// Adds a route to a link. It is kept only once it proves it leads to that computer.
    pub fn add_route(&self, id: &str, route: &str) -> Result<(), String> {
        self.active()?;
        let origin = address::parse(route)?;
        let (link, token) = self.usable(id)?;
        let route = origin.origin();
        if link.routes.contains(&route) {
            return Err("That route is already in the list.".into());
        }
        if link.routes.len() >= model::MAX_ROUTES {
            return Err(format!("A linked environment has up to {} routes. Remove one first.", model::MAX_ROUTES));
        }
        match hello(self, &origin) {
            Ok(hello) if hello.environment == self.environment() => return Err(format!("{route} is this machine, not {}.", link.shown())),
            Ok(hello) if hello.environment != link.environment => return Err(format!("{route} answered as another environment, {}.", hello.name)),
            Ok(_) => {}
            Err(failure) => return Err(failure.message().to_string()),
        }
        let alone = Link { routes: vec![route.clone()], ..link.clone() };
        if let Err(failures) = self.prove_routes(&alone, &token) {
            return Err(failures.first().map(|(_, failure)| failure.strip_prefix("ended:").map_or_else(|| said(failure), |_| format!("{} ended this link.", link.shown()))).unwrap_or_default());
        }
        let now = self.now();
        self.store.lock().unwrap().change(|stored, _| {
            if let Some(link) = stored.links.iter_mut().find(|known| known.id == link.id)
                && !link.routes.contains(&route)
            {
                link.routes.push(route.clone());
                link.reached = now;
            }
            Ok(())
        })?;
        self.changed();
        Ok(())
    }

    /// Looks at every linked computer once: which route answers, whether it is there today, and how busy it is.
    /// Nothing is asked while linked environments are off.
    pub fn refresh(&self) {
        if self.active().is_err() {
            return;
        }
        let now = self.now();
        let links: Vec<(Link, Token)> = {
            let store = self.store.lock().unwrap();
            store.stored.links.iter().filter(|link| unusable(link, now).is_none()).filter_map(|link| store.token(&link.id).map(|token| (link.clone(), token))).collect()
        };
        for chunk in links.chunks(batch::CONCURRENCY) {
            std::thread::scope(|scope| {
                for (link, token) in chunk {
                    scope.spawn(move || self.look(link, token));
                }
            });
        }
    }

    fn look(&self, link: &Link, token: &Token) {
        let now = self.now();
        let found = self.prove_identity(link, token);
        let online = found.is_ok();
        let _ = self.store.lock().unwrap().change(|stored, _| {
            if let Some(known) = stored.links.iter_mut().find(|known| known.id == link.id) {
                model::sample(&mut known.presence, now, online);
                // Old peers omit the name. Never overwrite this computer's alias.
                if let Ok((_, (_, name))) = &found
                    && !name.is_empty()
                {
                    known.label.clone_from(name);
                }
            }
            Ok(())
        });
        // How busy it is matters to balancing, and whether it shares pull requests to sharing; a link used for
        // neither is only proved, so a look alone keeps no link alive past its 30 days.
        let wanted = self.store.lock().unwrap().stored.balancing || link.pr != Pr::Off;
        match found {
            Ok((route, _)) => {
                self.winners.lock().unwrap().insert(link.id.clone(), (route, now));
                if wanted && let Ok(load) = self.call(&link.id, "load", json!({})) {
                    let busy = load["working"].as_u64().unwrap_or(0).min(10_000) as u32;
                    let remote_pr = serde_json::from_value::<Pr>(load["pr"].clone()).unwrap_or_default();
                    let _ = self.store.lock().unwrap().change(|stored, _| {
                        if let Some(known) = stored.links.iter_mut().find(|known| known.id == link.id) {
                            known.busy = busy;
                            known.remote_pr = remote_pr;
                        }
                        Ok(())
                    });
                }
            }
            Err(failures) => {
                self.unreached(link, &failures);
            }
        }
        self.changed();
    }

    /// Follows sessions of a linked computer as they change, giving each event to `event` until it returns false or
    /// the stream ends.
    pub fn follow(&self, named: &str, sessions: &[String], event: &mut dyn FnMut(&str, &str) -> bool) -> Result<(), String> {
        self.active()?;
        let (link, token) = self.usable(named)?;
        let origin = self.route(&link, &token)?;
        let call = Call::post(&path("events"), json!({"sessions": sessions})).with_token(token.expose());
        match self.net.events(&origin, &call, event) {
            Ok(200) => Ok(()),
            Ok(401) => Err(format!("{} ended this link.", link.shown())),
            Ok(status) => Err(format!("{} would not stream these threads ({status}).", link.shown())),
            Err(fault) => Err(fault.message().to_string()),
        }
    }

    /// Reads or changes pull requests through a linked computer's source control access, when both computers allow
    /// it for this link.
    pub fn pr_call(&self, named: &str, method: &str, params: Value) -> Result<Value, String> {
        let writes = super::pr::writes(method).ok_or("Agent does not share that through a linked environment.")?;
        let (link, _) = self.usable(named)?;
        super::pr::allowed(link.pr, link.remote_pr, writes, &self.name(), link.shown())?;
        self.call(named, "pr", json!({"method": method, "params": params}))
    }

    /// Links the computer of `id` back to this one, as T3 Code's "Also link … back": an invitation here, for the
    /// access given, whose code goes to that computer through the link, which links itself to one of this computer's
    /// client access addresses. That computer redeems it only where this computer answers as itself.
    pub fn link_back(&self, id: &str, access: Access) -> Result<(), String> {
        let (link, _) = self.usable(id)?;
        if !link.access.operates() {
            return Err(format!("A read-only link cannot ask {} to link back. Link {} to this computer there instead.", link.shown(), link.shown()));
        }
        let invitation = self.invite(&format!("{} (link back)", link.shown()), access, Pr::Off, false)?;
        if invitation.addresses.is_empty() {
            self.cancel_invite(&invitation.id);
            return Err(format!("{} reaches this computer through an address of its client access: add one in Settings → Client access first.", link.shown()));
        }
        let asked = self.call(id, "back", json!({"code": invitation.code, "routes": invitation.addresses, "access": access}));
        if asked.is_err() {
            self.cancel_invite(&invitation.id);
        }
        asked.map(|_| ())
    }

    /// A one-time pairing link for this computer's window to work on a linked computer's sessions directly, as a
    /// device paired there. Only a link with full access gets one this way; otherwise the owner of that computer
    /// makes a code there.
    pub fn connect(&self, named: &str) -> Result<Value, String> {
        let (link, _) = self.usable(named)?;
        if link.access != Access::Full {
            return Err(format!("Only a link with full access connects in one step. Make a pairing code in {}'s Settings → Client access, and enter it here.", link.shown()));
        }
        self.call(named, "connect", json!({}))
    }
}
