//! Meta's Model API (`api.meta.ai`) behind the `meta` custom provider preset, on its OpenAI Responses surface.
use serde_json::{Value, json};

use super::models::Model;

pub const PRESET: &str = "meta";
const CONTEXT_WINDOW: u64 = 1_048_576;

/// The reasoning models of `GET /models`, sized from Meta's docs: the list names no sizes, and its image, speech and
/// segmentation models take no chat.
pub fn parse_models(body: &Value) -> Vec<Model> {
    let mut models = Vec::new();
    for listed in body["data"].as_array().into_iter().flatten() {
        let Some(id) = listed["id"].as_str() else { continue };
        if !["muse-wonder", "muse-spark", "muse-ember"].iter().any(|family| id.starts_with(family)) {
            continue;
        }
        // Meta's reasoning models refuse `none` (400), and Muse Spark 1.1, 1.2 and the Contributor variants refuse `max`.
        let mut efforts: Vec<String> = ["minimal", "low", "medium", "high", "xhigh"].map(String::from).into();
        if !id.ends_with("-contributor") && !id.starts_with("muse-spark-1.1") && !id.starts_with("muse-spark-1.2") {
            efforts.push("max".into());
        }
        models.push(Model {
            provider: PRESET.into(),
            id: format!("{PRESET}/{id}"),
            name: id.into(),
            context_window: CONTEXT_WINDOW,
            max_tokens: if id.starts_with("muse-ember") { 524_288 } else { 131_072 },
            accounts: Vec::new(),
            price: None,
            async_tools: false,
            default_effort: None,
            efforts,
        });
    }
    models
}

/// Fits a Responses body to what Meta checks and OpenAI lets pass (each a 400): text before a tool call must be tagged
/// commentary, and reasoning must be followed by an assistant message or a tool call before the next user message.
pub fn conform(body: &mut Value) {
    let input = body["input"].as_array_mut().expect("a Responses body has an input");
    let answered = |rest: &[Value]| rest.iter().find(|item| item["type"] != "reasoning").is_some_and(|item| item["type"] == "function_call" || item["role"] == "assistant");
    for index in 0..input.len() {
        let before_call = input[index + 1..].iter().find(|item| item["type"] != "reasoning").is_some_and(|item| item["type"] == "function_call");
        if input[index]["role"] == "assistant" && before_call {
            input[index]["phase"] = json!("commentary");
        }
    }
    // A reply cut off after its reasoning leaves it unanswered; Meta allows dropping a reasoning item.
    let mut index = 0;
    while index < input.len() {
        if input[index]["type"] == "reasoning" && !answered(&input[index + 1..]) {
            input.remove(index);
        } else {
            index += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_reasoning_models_are_listed_with_the_efforts_they_take() {
        let body = json!({"data": [{"id": "muse-spark-1.3"}, {"id": "muse-spark-1.2"}, {"id": "muse-image-1.0"}, {"id": "sam-3.1"}, {"id": "muse-ember-1.1"}]});
        let models = parse_models(&body);
        let ids: Vec<&str> = models.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["meta/muse-spark-1.3", "meta/muse-spark-1.2", "meta/muse-ember-1.1"]);
        assert_eq!((models[0].context_window, models[0].efforts.last().map(String::as_str)), (CONTEXT_WINDOW, Some("max")));
        assert_eq!(models[1].efforts.last().map(String::as_str), Some("xhigh"));
        assert!(!models[0].efforts.contains(&"none".to_string()));
        assert_eq!(models[2].max_tokens, 524_288);
    }

    #[test]
    fn text_before_a_call_is_commentary_and_unanswered_reasoning_is_dropped() {
        let mut body = json!({"input": [
            {"role": "user", "content": []},
            {"type": "reasoning", "encrypted_content": "a"},
            {"type": "message", "role": "assistant", "content": []},
            {"type": "reasoning", "encrypted_content": "b"},
            {"type": "function_call", "call_id": "c"},
            {"type": "function_call_output", "call_id": "c"},
            {"type": "message", "role": "assistant", "content": []},
            {"role": "user", "content": []},
            {"type": "reasoning", "encrypted_content": "cut off"},
            {"role": "user", "content": []},
        ]});
        conform(&mut body);
        let input = body["input"].as_array().unwrap();
        assert_eq!(input.len(), 9);
        assert_eq!((&input[2]["phase"], &input[6]["phase"]), (&json!("commentary"), &Value::Null), "only text a call follows");
        assert_eq!(input[1]["encrypted_content"], "a", "reasoning before its own text stays");
        assert!(input.iter().all(|item| item["encrypted_content"] != "cut off"));
    }
}
