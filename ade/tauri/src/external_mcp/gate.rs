//! Where this module meets client access: its routes under client access's listener, and client access's `Gate`
//! as the `Access` everything else here is written against. A request arrives already admitted by its `Host` and
//! `Origin`; every call into the app from here goes through the gate that came with it, as a client of kind
//! `agent`, so what client access allows that kind is what an outside app gets and nothing more.

use std::collections::HashSet;
use std::io::Read;
use std::sync::Arc;
use std::sync::mpsc::RecvTimeoutError;
use std::time::Duration;

use serde_json::{Value, json};

use super::access::{Access, Answer, AppTool, Request, Source, Step};
use super::routes;
use super::rpc::Fail;
use super::state::Shared;
use crate::client_access::{Client, End, Follow, Gate, Head, Item, Outcome, Reply, Response, Routes, Stream};

/// What a client that signs in here is to client access: an outside app, not one of the owner's devices. A pairing
/// code made for this kind is the only one a sign-in here takes.
pub const KIND: &str = "agent";

/// Hands the app a report: the session it is about, the tool's arguments and the names of the tools the client has.
pub type Report = dyn Fn(Option<&str>, Value, &[String]) -> Result<Value, String> + Send + Sync;

/// The app's own feedback tool, handed over by the part of this module that knows the app.
pub struct Feedback {
    pub tool: AppTool,
    pub send: Box<Report>,
}

/// This module as routes of client access's listener.
pub struct Mounted {
    shared: Arc<Shared>,
    feedback: Option<Feedback>,
}

impl Mounted {
    pub fn new(shared: Arc<Shared>, feedback: Option<Feedback>) -> Mounted {
        Mounted { shared, feedback }
    }
}

/// The gate of one request.
struct Door<'a, 'g> {
    gate: &'a Gate<'g>,
    feedback: Option<&'a Feedback>,
}

/// A milestone stream of the hub, read a step at a time. Dropping it leaves the hub.
struct Feed(Stream);

impl Source for Feed {
    fn next(&mut self, wait: Duration) -> Step {
        match self.0.items.recv_timeout(wait) {
            Ok(Item::Record(record)) => Step::Record(record.to_string()),
            // The list changed: the records that changed it arrive as records. Nothing here reads the list itself.
            Ok(Item::Sessions) => {
                self.0.listed();
                Step::Idle
            }
            Ok(Item::Prompt(_)) => Step::Idle,
            Err(RecvTimeoutError::Timeout) => self.0.ended().map_or(Step::Idle, Step::Ended),
            Err(RecvTimeoutError::Disconnected) => Step::Ended(self.0.ended().unwrap_or(End::Stopped)),
        }
    }
}

impl Access for Door<'_, '_> {
    fn origin(&self) -> &str {
        self.gate.origin()
    }

    fn loopback(&self) -> bool {
        self.gate.loopback()
    }

    fn encrypted(&self) -> bool {
        self.gate.encrypted()
    }

    fn now(&self) -> u64 {
        self.gate.now()
    }

    fn client_of(&self, token: &str) -> Result<Client, Response> {
        self.gate.client_of(token)
    }

    fn redeem(&self, code: &str, label: &str) -> Result<(Client, String), Response> {
        self.gate.redeem(code, label, KIND)
    }

    fn offers(&self, method: &str) -> bool {
        self.gate.offers_as(KIND, method)
    }

    fn call(&self, client: &Client, method: &str, params: Value) -> Result<Reply, Response> {
        self.gate.call(client, method, params)
    }

    fn full(&self, client: &Client) -> bool {
        self.gate.unlimited(client)
    }

    fn milestones(&self, client: &Client) -> Result<Box<dyn Source>, Response> {
        // No session is followed for its every record: only what changes the list, of the sessions the client may see.
        let stream = self.gate.follow(client, Follow::Sessions(HashSet::new()), true)?;
        Ok(Box::new(Feed(stream)))
    }

    fn sign_out(&self, client: &Client) -> Result<(), Response> {
        self.gate.sign_out(client)
    }

    fn feedback_tool(&self) -> Option<AppTool> {
        self.feedback.map(|feedback| feedback.tool.clone())
    }

    fn feedback(&self, _client: &Client, session: Option<&str>, arguments: Value, tools: &[String]) -> Result<Value, String> {
        match self.feedback {
            Some(feedback) => (feedback.send)(session, arguments, tools),
            None => Err("This computer takes no feedback from outside.".into()),
        }
    }
}

/// A tool called as `client` through `gate`, outside a request: its value, or its code and words.
pub fn owner_call(shared: &Arc<Shared>, gate: &Gate<'_>, client: &Client, name: &str, arguments: &Value) -> Result<Value, String> {
    let door = Door { gate, feedback: None };
    match super::tools::call(shared, &door, client, &json!({"name": name, "arguments": arguments})) {
        Ok(answer) if answer["isError"] == true => Ok(json!({"error": answer["structuredContent"]})),
        Ok(answer) => Ok(json!({"result": answer["structuredContent"]})),
        Err(Fail::Rpc { message, .. } | Fail::Tool { message, .. }) => Err(message),
        Err(Fail::Http(_)) => Err("Agent did not take the command.".into()),
    }
}

impl Routes for Mounted {
    fn kind(&self) -> &'static str {
        KIND
    }

    fn owns(&self, path: &str) -> bool {
        routes::owns(path)
    }

    fn handle(&self, gate: &Gate<'_>, head: &mut Head, body: &mut dyn Read) -> Outcome {
        let door = Door { gate, feedback: self.feedback.as_ref() };
        let (method, path, query, headers) = (head.method.clone(), head.path.clone(), head.query.clone(), head.headers.clone());
        // The body is read only by the route that takes one, up to that route's own limit.
        let request = Request::new(&method, &path, &query, &headers, Box::new(move |limit| head.body(body, limit)));
        match routes::handle(&self.shared, &door, &request) {
            Answer::Now(response) => Outcome::Answer(response),
            Answer::Stream { content_type, headers, write } => Outcome::Stream { content_type, headers, write },
        }
    }
}
