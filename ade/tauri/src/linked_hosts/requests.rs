//! An agent asking to link this computer to another (HOST-11, T3 Code's `t3_environment_link`): the agent never sees
//! or asks for a pairing code. Its request is a card in its session; the user links a computer there, picks one
//! already linked, or declines, and the agent hears the outcome as a message after its turn.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::access::Access;
use super::address;
use super::hosts::Hosts;
use super::model::{self, Pr};
use super::peer::said;
use super::secret;

/// A request waits at most this long for the user.
pub const REQUEST_LIFE_MS: u64 = 24 * 60 * 60 * 1000;
const MAX_WAITING: usize = 16;
const MAX_PER_SESSION: usize = 3;
const REASON_MAX: usize = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum RequestState {
    Pending,
    Linked,
    Declined,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub id: String,
    /// The session whose agent asked.
    pub session: String,
    /// The computer it named, in its words.
    pub name: String,
    /// An address it suggested, as an origin; empty when none read.
    pub address: String,
    pub access: Access,
    pub reason: String,
    pub created: u64,
    pub state: RequestState,
    /// What the agent was told.
    pub outcome: String,
    /// The link the user chose or made.
    pub link: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct RequestView {
    pub id: String,
    pub session: String,
    pub name: String,
    pub address: String,
    pub access: Access,
    pub reason: String,
    pub created: u64,
    pub state: RequestState,
    pub outcome: String,
    pub link: String,
}

impl Request {
    pub fn view(&self) -> RequestView {
        RequestView {
            id: self.id.clone(),
            session: self.session.clone(),
            name: self.name.clone(),
            address: self.address.clone(),
            access: self.access,
            reason: self.reason.clone(),
            created: self.created,
            state: self.state,
            outcome: self.outcome.clone(),
            link: self.link.clone(),
        }
    }
}

/// What the user did with a card.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Answer {
    /// Link the computer at `address` with a pairing code made there, as the Link dialog does.
    Link {
        address: String,
        code: String,
        access: Access,
        /// Pull request sharing with it; off unless the owner picks it.
        #[serde(default)]
        pr: Pr,
        /// Link that computer back to this one too, with this access: what agents there may do here.
        #[serde(default)]
        back: Option<Access>,
    },
    /// Use a computer already linked.
    Existing {
        link: String,
    },
    Decline,
}

impl Hosts {
    /// An agent's request to link a computer: a card in its session, and `pending` for the agent.
    pub fn request_link(&self, session: &str, name: &str, address: &str, access: Option<Access>, reason: &str) -> Result<Value, String> {
        self.active()?;
        let name = model::plain(name);
        if let Some(id) = (!name.is_empty()).then(|| self.resolve(&name)).flatten() {
            let link = self.store.lock().unwrap().link(&id).cloned();
            if let Some(link) = link {
                return Ok(json!({"status": "linked", "environment": link.id, "name": link.shown(), "access": link.access}));
            }
        }
        // An address the agent made up is shown only as an origin, and only if it reads as one.
        let address = address::normalize(address).unwrap_or_default();
        let now = self.now();
        let mut requests = self.requests.lock().unwrap();
        requests.retain(|request| request.created + REQUEST_LIFE_MS > now);
        let waiting = requests.iter().filter(|request| request.state == RequestState::Pending);
        if waiting.clone().count() >= MAX_WAITING || waiting.filter(|request| request.session == session).count() >= MAX_PER_SESSION {
            return Err("Several link requests already wait for the user. Wait for them to be answered.".into());
        }
        let reason: String = said(reason).chars().take(REASON_MAX).collect();
        let request = Request {
            id: secret::id()?,
            session: session.to_string(),
            name,
            address,
            access: access.filter(|access| access.operates()).unwrap_or_default(),
            reason,
            created: now,
            state: RequestState::Pending,
            outcome: String::new(),
            link: String::new(),
        };
        let view = request.view();
        requests.push(request);
        drop(requests);
        self.emit(super::REQUEST, serde_json::to_value(&view).unwrap_or_default());
        self.changed();
        Ok(json!({
            "status": "pending",
            "request": view.id,
            "message": "The user sees a card in this session to link the computer. Do not ask for a pairing code. The outcome arrives as a message; environment_links lists it once linked.",
        }))
    }

    /// The user's answer to a card. The agent is told the outcome after its turn, and only that: never a code.
    pub fn answer_request(&self, id: &str, answer: Answer) -> Result<RequestView, String> {
        let request = self.requests.lock().unwrap().iter().find(|request| request.id == id && request.state == RequestState::Pending).cloned().ok_or("This request was answered or expired.")?;
        let (state, link, outcome) = match answer {
            Answer::Decline => {
                (RequestState::Declined, String::new(), format!("The user declined to link {}. Do not ask again in this turn.", if request.name.is_empty() { "a computer" } else { &request.name }))
            }
            Answer::Existing { link } => {
                let (link, _) = self.usable(&link)?;
                (
                    RequestState::Linked,
                    link.id.clone(),
                    format!("The user chose {}, already linked with {} access. Use environment {} with the environment tools.", link.shown(), link.access.title(), link.id),
                )
            }
            Answer::Link { address, code, access, pr, back } => {
                let linked = self.link(&address, &code, access, pr, None).map_err(|failure| failure.message().to_string())?;
                let back = back.and_then(|back| self.link_back(&linked.id, back).err()).map(|reason| format!(" Linking back did not work: {reason}")).unwrap_or_default();
                (
                    RequestState::Linked,
                    linked.id.clone(),
                    format!("The user linked {} with {} access. Use environment {} with the environment tools.{back}", linked.label, linked.access.title(), linked.id),
                )
            }
        };
        let view = {
            let mut requests = self.requests.lock().unwrap();
            let request = requests.iter_mut().find(|known| known.id == id).ok_or("This request was answered or expired.")?;
            request.state = state;
            request.link = link;
            request.outcome = outcome.clone();
            request.view()
        };
        // Best effort: the card says the outcome too, and environment_links lists a new link.
        if let Ok(app) = self.app() {
            let _ = app.tell(&request.session, &format!("[Linked environments] {outcome}"));
        }
        self.emit(super::REQUEST, serde_json::to_value(&view).unwrap_or_default());
        self.changed();
        Ok(view)
    }

    /// The requests of one session, newest last.
    pub fn requests_of(&self, session: &str) -> Vec<RequestView> {
        let now = self.now();
        let mut requests = self.requests.lock().unwrap();
        requests.retain(|request| request.created + REQUEST_LIFE_MS > now);
        requests.iter().filter(|request| request.session == session).map(Request::view).collect()
    }
}
