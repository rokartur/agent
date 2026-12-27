//! Optional, statically linked parts of client access. Neither method names nor grants arrive from a client.
//! A module is installed as a whole before the listener starts. Dispatch still goes through the ordinary gate.

use std::collections::{BTreeMap, HashSet};
use std::sync::{Arc, RwLock};

use serde_json::Value;

use super::address::Via;
use super::api::{Context, METHODS, Names};
use super::backend::{Failure, Reply};
use super::model::Client;
use super::scope::Scope;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Kinds(u8);

impl Kinds {
    pub const DEVICE: Kinds = Kinds(1);
    pub const AGENT: Kinds = Kinds(2);
    pub const DEVICE_AND_AGENT: Kinds = Kinds(3);

    fn accepts(self, kind: &str) -> bool {
        match kind {
            "" => self.0 & Self::DEVICE.0 != 0,
            "agent" => self.0 & Self::AGENT.0 != 0,
            _ => false,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Row {
    pub name: &'static str,
    pub scope: Scope,
    pub names: Names,
    pub kinds: Kinds,
}

impl Row {
    /// Adding a method to a module alone cannot widen the remote API.
    fn known(self) -> bool {
        matches!(
            (self.name, self.scope, self.names, self.kinds),
            ("widgets_list", Scope::Read, Names::None, Kinds::DEVICE | Kinds::DEVICE_AND_AGENT)
                | ("widget_apply_edits", Scope::Operate, Names::None, Kinds::DEVICE)
                | ("widget_delete", Scope::Operate, Names::None, Kinds::DEVICE | Kinds::DEVICE_AND_AGENT)
                | ("widget_set", Scope::Operate, Names::None, Kinds::AGENT)
                | ("terminal_list" | "terminal_open", Scope::Terminal, Names::Id, Kinds::DEVICE)
                | ("terminal_write" | "terminal_resize" | "terminal_clear" | "terminal_close", Scope::Terminal, Names::None, Kinds::DEVICE)
        )
    }
}

pub enum Lost<'a> {
    Client { id: &'a str },
    Access,
    Scope(Scope),
}

pub trait Methods: Send + Sync + 'static {
    fn rows(&self) -> Vec<Row>;
    fn events(&self) -> Vec<(&'static str, Scope)> {
        Vec::new()
    }
    fn call(&self, caller: &Caller<'_>, method: &str, params: Value) -> Result<Reply, Failure>;
    fn lost(&self, _what: &Lost<'_>) {}
}

pub struct Caller<'a> {
    pub(super) context: &'a Context,
    pub(super) client: &'a Client,
    pub(super) via: &'a Via,
}

impl Caller<'_> {
    pub fn client(&self) -> &Client {
        self.client
    }

    pub fn kind(&self) -> &str {
        &self.client.kind
    }

    pub fn shared(&self, session: &str) -> bool {
        self.context.shared(session).is_ok()
    }

    pub fn encrypted(&self) -> bool {
        matches!(self.via, Via::Declared(origin) if origin.starts_with("https://"))
    }

    pub fn loopback(&self) -> bool {
        self.via == &Via::Loopback
    }
}

#[derive(Default)]
struct Table {
    modules: Vec<Arc<dyn Methods>>,
    rows: BTreeMap<&'static str, (Row, Arc<dyn Methods>)>,
    events: BTreeMap<&'static str, Scope>,
}

#[derive(Default)]
pub(super) struct Registry {
    table: RwLock<Table>,
    // A revocation waits for a concurrent terminal open to finish before ending its terminals.
    // The access file's mutex is never held while calling module code.
    pub(super) operations: RwLock<()>,
}

impl Registry {
    pub(super) fn extend(&self, module: Arc<dyn Methods>) -> Result<(), String> {
        let rows = module.rows();
        let events = module.events();
        let mut table = self.table.write().unwrap();
        let mut seen = HashSet::new();
        if rows.is_empty() || rows.iter().any(|row| !row.known() || !seen.insert(row.name) || table.rows.contains_key(row.name) || METHODS.iter().any(|item| item.name == row.name)) {
            return Err("A client method is unknown, has the wrong permission, or was registered twice.".into());
        }
        for &(name, scope) in &events {
            if (name, scope) != ("widgets", Scope::Read) || !seen.contains("widgets_list") || !seen.insert(name) || table.events.contains_key(name) {
                return Err("A client event is unknown, has the wrong permission, or was registered twice.".into());
            }
        }
        table.rows.extend(rows.into_iter().map(|row| (row.name, (row, module.clone()))));
        table.events.extend(events);
        table.modules.push(module);
        Ok(())
    }

    pub(super) fn offered(&self, kind: &str, name: &str) -> Option<(Row, Arc<dyn Methods>)> {
        self.table.read().unwrap().rows.get(name).filter(|(row, _)| row.kinds.accepts(kind)).cloned()
    }

    pub(super) fn methods(&self, client: &Client) -> Vec<&'static str> {
        self.table.read().unwrap().rows.values().filter(|(row, _)| row.kinds.accepts(&client.kind) && client.allows(row.scope)).map(|(row, _)| row.name).collect()
    }

    pub(super) fn event(&self, name: &str) -> Option<(&'static str, Scope)> {
        self.table.read().unwrap().events.get_key_value(name).map(|(&name, &scope)| (name, scope))
    }

    pub(super) fn lost(&self, what: Lost<'_>) {
        let modules = self.table.read().unwrap().modules.clone();
        let _closed = self.operations.write().unwrap();
        for module in modules {
            module.lost(&what);
        }
    }
}
