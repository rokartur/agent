//! fx owns the shared login. Only session config writes may switch its backend.
use super::{Choice, ConfigOption, Event, Rpc, Value, json, rpc};
use crate::agents::FxSession;
use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};

pub(super) struct Fx {
    profile: FxSession,
    options: Mutex<Vec<ConfigOption>>,
    pub(super) reloading: AtomicBool,
    pub(super) unsafe_mode: AtomicBool,
    cwd: String,
    templates: Vec<Value>,
    runtime: Vec<Value>,
}
impl Fx {
    pub(super) fn new(profile: FxSession, cwd: &str, launch: &super::Launch) -> Self {
        Self {
            profile,
            templates: launch.mcp_templates.clone(),
            runtime: launch.mcp_servers.clone(),
            cwd: cwd.into(),
            options: Mutex::default(),
            reloading: AtomicBool::new(false),
            unsafe_mode: AtomicBool::new(false),
        }
    }
    pub(super) fn handle(&self, event: &mut Event) {
        match event {
            Event::Config { options } => self.present(options),
            Event::Commands { commands, .. } => {
                for command in &self.profile.commands {
                    if !commands.iter().any(|c| c.name == command.name) {
                        commands.push(command.clone());
                    }
                }
            }
            Event::Mode { id } if id == "code" => *id = "auto".into(),
            _ => {}
        }
    }
    pub(super) fn present(&self, options: &mut Vec<ConfigOption>) {
        *self.options.lock().unwrap() = options.clone();
        let provider = options.iter().find(|o| o.id == "provider").cloned();
        for o in options.iter_mut() {
            match o.id.as_str() {
                "model" => {
                    o.category = "model".into();
                    if let Some(p) = &provider {
                        let mut list = self.profile.choices.iter().filter(|c| c.value.split_once(':').is_some_and(|(key, _)| p.choices.iter().any(|b| b.value == key))).cloned().collect::<Vec<_>>();
                        if !list.is_empty() {
                            let group = p.choices.iter().find(|b| b.value == p.current).map_or(&p.current, |b| &b.name);
                            for c in &o.choices {
                                let key = format!("{}:{}", p.current, c.value);
                                if !list.iter().any(|item| item.value == key) {
                                    list.push(Choice { value: key, description: group.clone(), ..c.clone() });
                                }
                            }
                            o.current = format!("{}:{}", p.current, o.current);
                            o.choices = list;
                            o.id = "ade.fx.model".into();
                        }
                    }
                }
                "effort" => o.category = "thought_level".into(),
                "mode" => {
                    o.category = "mode".into();
                    o.via_mode = false;
                    if o.current == "code" {
                        o.current = "auto".into();
                    }
                    let has_auto = o.choices.iter().any(|c| c.value == "auto");
                    o.choices.retain(|c| matches!(c.value.as_str(), "ask" | "auto") || (c.value == "code" && !has_auto) || (c.value == "full-access" && self.profile.full));
                    for c in &mut o.choices {
                        match c.value.as_str() {
                            "code" => {
                                c.name = "Auto".into();
                                c.value = "auto".into();
                            }
                            "ask" => c.name = "Supervised".into(),
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
        if options.iter().any(|o| o.id == "ade.fx.model") {
            options.retain(|o| o.id != "provider");
        }
    }
    pub(super) async fn set(&self, rpc: &Rpc, session: &str, id: &str, value: &str, capabilities: &Value) -> Result<Vec<ConfigOption>, String> {
        let previous = self.options.lock().unwrap().clone();
        let option = |id: &str| previous.iter().find(|o| o.id == id).ok_or("fx settings changed. Refresh the session.");
        let write = |id: &str, value: &str| rpc::result(rpc.request("session/set_config_option", json!({"sessionId":session,"configId":id,"value":value})));
        let result = match id {
            "ade.fx.model" => {
                let (target, model) = value.split_once(':').ok_or("Choose a model under an fx backend.")?;
                let original = &option("provider")?.current;
                let current = &option("model")?.current;
                let change = target != original;
                if change {
                    write("provider", target).await?;
                }
                match write("model", model).await {
                    Ok(reply) => reply,
                    Err(error) => {
                        if change {
                            write("provider", original).await?;
                            write("model", current).await?;
                        }
                        return Err(error);
                    }
                }
            }
            "mode" => {
                let mode = option("mode")?;
                let value = if value == "auto" && !mode.choices.iter().any(|c| c.value == "auto") { "code" } else { value };
                if !mode.choices.iter().any(|c| c.value == value) || (value == "full-access" && !self.profile.full) {
                    return Err("This fx version does not support that mode.".into());
                }
                let method = if super::supports(capabilities, "session/resume") {
                    "session/resume"
                } else if super::supports(capabilities, "session/load") {
                    "session/load"
                } else {
                    return Err("This fx version cannot reload the session.".into());
                };
                if self.reloading.swap(true, Ordering::AcqRel) {
                    return Err("Wait for fx to finish reloading.".into());
                }
                self.unsafe_mode.store(true, Ordering::Release);
                let reload = rpc::result(rpc.request(
                    method,
                    json!({"sessionId":session,"cwd":self.cwd,"mcpServers":super::session_servers(&self.templates,&self.runtime,capabilities),"_meta":{"fx":{"profileMcpServers":true}}}),
                ))
                .await;
                self.reloading.store(false, Ordering::Release);
                let loaded = reload?;
                if loaded["sessionId"].as_str().is_some_and(|id| id != session) {
                    return Err("fx returned a different session. Reopen this thread.".into());
                }
                let reply = write("mode", value).await?;
                self.unsafe_mode.store(false, Ordering::Release);
                reply
            }
            _ => write(id, value).await?,
        };
        let mut options = super::config_options(&result);
        if options.is_empty() {
            return Ok(vec![]);
        }
        self.present(&mut options);
        Ok(options)
    }
}
