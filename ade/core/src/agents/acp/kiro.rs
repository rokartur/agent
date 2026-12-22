//! Kiro V3's mode is an agent, not a permission setting. Autopilot starts
//! enabled upstream, so explicitly switch it off before accepting a prompt.
use super::{Choice, ConfigOption, Event, Rpc, Value, json, rpc};
use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};

#[derive(Default)]
pub(super) struct Kiro {
    model: Mutex<Option<String>>,
    autopilot: AtomicBool,
    message: Mutex<Option<String>>,
}
pub(super) async fn write(rpc: &Rpc, session: &str, id: &str, value: &str) -> Result<Value, String> {
    rpc::result(rpc.request("session/set_config_option", json!({"sessionId":session,"configId":id,"value":value}))).await
}
impl Kiro {
    pub(super) fn observe(&self, update: &Value) {
        let kiro = &update["_meta"]["kiro"];
        if update["sessionUpdate"] == "session_info_update"
            && kiro["kind"] == "user_message_id_assigned"
            && let Some(id) = kiro["userMessageId"].as_str().filter(|s| !s.is_empty() && s.len() <= 256 && !s.chars().any(char::is_control))
        {
            self.message.lock().unwrap().get_or_insert_with(|| id.to_owned());
        }
    }
    pub(super) fn take_message(&self) -> Option<String> {
        self.message.lock().unwrap().take()
    }
    pub(super) fn options(&self, options: &mut Vec<ConfigOption>) {
        options.retain(|o| !matches!(o.id.as_str(), "autopilot" | "ade.kiro.mode"));
        for o in options.iter_mut() {
            match o.id.as_str() {
                "mode" => {
                    o.category = "agent".into();
                    o.name = "Agent".into();
                    o.via_mode = false;
                }
                "model" => {
                    o.category = "model".into();
                    if !o.current.is_empty() {
                        self.model.lock().unwrap().get_or_insert_with(|| o.current.clone());
                    }
                }
                "effortLevel" => {
                    o.category = "thought_level".into();
                    o.name = "Reasoning".into();
                }
                _ => {}
            }
        }
        let full = self.autopilot.load(Ordering::Acquire);
        options.push(ConfigOption {
            id: "ade.kiro.mode".into(),
            category: "mode".into(),
            name: "Mode".into(),
            current: if full { "full-access" } else { "ask" }.into(),
            choices: [("ask", "Supervised"), ("full-access", "Full access")]
                .into_iter()
                .map(|(value, name)| Choice { value: value.into(), name: name.into(), description: String::new(), audio_input: None })
                .collect(),
            via_mode: false,
            mode_revision: None,
        });
    }
    pub(super) fn handle(&self, rpc: &Rpc, event: &mut Event) -> bool {
        match event {
            Event::Config { options } => self.options(options),
            Event::Permission { request, options, .. } => {
                if let Some(once) = options.iter().find(|o| o.kind == "allow_once" && !o.id.is_empty()) {
                    if self.autopilot.load(Ordering::Acquire) && rpc.respond(request, Ok(json!({"outcome":{"outcome":"selected","optionId":once.id}}))).is_ok() {
                        return true;
                    }
                    options.retain(|o| o.kind != "allow_always");
                }
            }
            _ => {}
        }
        false
    }
    pub(super) async fn set(&self, rpc: &Rpc, session: &str, id: &str, value: &str) -> Result<Vec<ConfigOption>, String> {
        let mut result = match id {
            "autopilot" => return Err("Use the confirmed Kiro permission selector.".into()),
            "ade.kiro.mode" => {
                let full = value == "full-access";
                let result = write(rpc, session, "autopilot", if full { "on" } else { "off" }).await?;
                self.autopilot.store(full, Ordering::Release);
                result
            }
            "mode" => {
                let model = self.model.lock().unwrap().clone().unwrap_or_else(|| "auto".into());
                write(rpc, session, "mode", value).await?;
                write(rpc, session, "model", &model).await?
            }
            _ => write(rpc, session, id, value).await?,
        };
        if id == "model" {
            *self.model.lock().unwrap() = Some(value.into());
        }
        if result["configOptions"].is_null() {
            result["configOptions"] = json!([]);
        }
        let mut options = super::config_options(&result);
        self.options(&mut options);
        Ok(options)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn kiro_agent_is_not_a_permission_and_supervised_starts_off() {
        let state = Kiro::default();
        let mut options = super::super::config_options(
            &json!({"configOptions":[{"type":"select","id":"mode","category":"mode","currentValue":"plan"},{"type":"select","id":"autopilot","currentValue":"on"},{"type":"select","id":"effortLevel"}]}),
        );
        state.options(&mut options);
        assert_eq!(options.iter().filter(|o| o.category == "mode").count(), 1);
        assert_eq!(options[0].category, "agent");
        assert_eq!(options[1].category, "thought_level");
        assert_eq!(options[2].current, "ask");
    }
}
