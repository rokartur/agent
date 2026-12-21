//! Plugs the widget methods into client access (`client_access::extend`): their rows, the `widgets` event, and each
//! call, made as the paired client the gate let through. What a caller may do is decided in `methods`.

use std::path::PathBuf;
use std::sync::Mutex;

use serde_json::{Value, json};
use tauri::{AppHandle, Manager};

use super::methods::{self, Fail, Kind};
use super::store;
use crate::client_access::{self, Caller, Failure, Kinds, Methods, Names, Reply, Row, Scope};

pub struct Widgets {
    app: AppHandle,
    path: PathBuf,
    /// `AGENT_FEATURE_FLAGS=home_widgets`: apps outside Agent may set, list and delete widgets.
    flag: bool,
}

impl Widgets {
    pub fn new(app: &AppHandle, path: PathBuf, flag: bool) -> Self {
        Self { app: app.clone(), path, flag }
    }

    /// The window's sessions that ran an agent, as (window id, the agent's own session id).
    fn sessions(&self) -> Vec<(String, String)> {
        let sessions = self.app.state::<Mutex<ade_core::store::Store>>().lock().unwrap().sessions();
        sessions.into_iter().filter(|meta| !meta.agent_session.is_empty()).map(|meta| (meta.id, meta.agent_session)).collect()
    }
}

impl Methods for Widgets {
    fn rows(&self) -> Vec<Row> {
        let row = |row: methods::Row| Row {
            name: row.name,
            scope: if row.operate { Scope::Operate } else { Scope::Read },
            names: Names::None,
            kinds: match (row.device, row.agent) {
                (true, true) => Kinds::DEVICE_AND_AGENT,
                (true, false) => Kinds::DEVICE,
                _ => Kinds::AGENT,
            },
        };
        methods::rows(self.flag).into_iter().map(row).collect()
    }

    fn events(&self) -> Vec<(&'static str, Scope)> {
        vec![(methods::EVENT, Scope::Read)]
    }

    fn call(&self, caller: &Caller<'_>, method: &str, params: Value) -> Result<Reply, Failure> {
        let kind = match caller.kind() {
            "" => Kind::Device,
            "agent" => Kind::App,
            _ => return Err(Failure::Params(format!("{method} is not a widget method this client may call."))),
        };
        let sessions = self.sessions();
        let link = |cli: &str| methods::link_of(sessions.iter().map(|(window, agent)| (window.as_str(), agent.as_str())), cli, |window| caller.shared(window));
        let who = methods::Caller { kind, client: &caller.client().id };
        let answer = methods::call(&self.path, method, &params, &who, &link, store::now_ms()).map_err(|fail| match fail {
            Fail::Params(message) => Failure::Params(message),
            Fail::Refused(message) => Failure::Refused(message),
        })?;
        if methods::changed(method, &answer) {
            client_access::emit(&self.app, methods::EVENT, json!({}));
        }
        Ok(Reply::Json(answer))
    }
}
