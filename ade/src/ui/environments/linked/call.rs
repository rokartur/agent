//! The session an agent started on a linked computer, in this computer's transcript (`linked-hosts-call.ts`,
//! `linked-hosts-call-card.tsx`): which call did, which link the agent meant, and the card under the call that opens
//! the session read only.

use ade_host::linked_hosts::LinkView;
use gpui_kit::prelude::*;
use gpui_kit::{App, Div, FontWeight, Role, SharedString, Stateful, div, px};
use serde_json::Value;

use super::session::watch;
use crate::look::look;
use crate::ui::environments::parts::{sm, small, truncated};
use crate::ui::icons::icon;
use crate::ui::kit::button::Variant;

/// The MCP server the app gives an agent's session for linked environments (`tools.rs`, `SERVER_NAME`).
const SERVER: &str = "ade-links";

/// A session on a linked computer that a call started.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkedCall {
    /// The computer as the agent named it: its name here, the name it gives itself, or its id.
    pub environment: String,
    pub session: String,
}

/// The tool a call's title names: its first word, without the server a client writes before it, `mcp__ade-links__` as
/// Claude and the agent CLI do or `ade-links.` as Codex does. A tool of the same name on another server is none.
fn tool_of(title: &str) -> Option<&str> {
    let first = title.split_whitespace().next()?;
    // Both parts have at least a letter.
    let of_mcp = first.strip_prefix("mcp__").and_then(|rest| {
        let at = rest.get(1..)?.find("__")? + 1;
        (rest.len() > at + 2).then(|| (&rest[..at], &rest[at + 2..]))
    });
    let named = of_mcp.or_else(|| first.split_once('.').filter(|(server, tool)| !server.is_empty() && !tool.is_empty()));
    match named {
        Some((server, tool)) => (server == SERVER).then_some(tool),
        None => Some(first),
    }
}

/// The object a call answered with: the structured content of its MCP result, its raw output, or the first of its
/// texts that is a JSON object. None for a result the server marked an error.
fn result_of(content: &[Value], output: &Value) -> Option<Value> {
    if output.is_object() {
        if output["isError"] == true {
            return None;
        }
        if output["structuredContent"].is_object() {
            return Some(output["structuredContent"].clone());
        }
        if !output["content"].is_array() {
            return Some(output.clone());
        }
    }
    let blocks = content.iter().chain(output["content"].as_array().into_iter().flatten());
    let texts = blocks.filter_map(|item| {
        let block = if item["content"].is_object() { &item["content"] } else { item };
        (block["type"] == "text").then(|| block["text"].as_str())?
    });
    texts.chain(output.as_str()).filter_map(|text| serde_json::from_str::<Value>(text).ok()).find(Value::is_object)
}

/// The session a completed `environment_start` started, None for any other call.
pub fn linked_session_of_call(title: &str, completed: bool, input: &Value, content: &[Value], output: &Value) -> Option<LinkedCall> {
    if !completed || tool_of(title) != Some("environment_start") {
        return None;
    }
    let environment = input["environment"].as_str()?.trim().to_string();
    let result = result_of(content, output)?;
    let session = result["session"].as_str()?.trim().to_string();
    (!environment.is_empty() && !session.is_empty()).then_some(LinkedCall { environment, session })
}

/// The link the agent meant, as the host resolves it: an id exactly, else a name in any ASCII case.
pub fn link_named<'a>(links: &'a [LinkView], named: &str) -> Option<&'a LinkView> {
    let wanted = named.trim();
    if wanted.is_empty() {
        return None;
    }
    let by_id = links.iter().find(|link| link.id == named || link.environment == named);
    by_id.or_else(|| links.iter().find(|link| link.label.eq_ignore_ascii_case(wanted) || link.own_label.eq_ignore_ascii_case(wanted)))
}

/// The card under the call that started `started`.
pub fn linked_session_card(started: LinkedCall, cx: &App) -> Stateful<Div> {
    let look = look(cx);
    let name: SharedString = started.environment.clone().into();
    // The computer's name is its own element, so it alone is of a medium weight in the line.
    let words = sm().flex_1().min_w_0().flex().child(div().flex_none().whitespace_nowrap().child("Started a session on\u{a0}")).child(truncated(name.clone()).font_weight(FontWeight::MEDIUM));
    sm().id("linked-session")
        .role(Role::Region)
        .aria_label(format!("Linked session: {name}"))
        .my(px(8.))
        .flex()
        .items_center()
        .gap(px(8.))
        .rounded(px(8.))
        .border_1()
        .border_color(look.border)
        .px(px(12.))
        .py(px(8.))
        .child(icon("hard-drive", 16.).text_color(look.text_secondary))
        .child(words)
        .child(small("watch", Variant::Secondary, "Watch").on_click(move |_, window, cx| watch(started.clone(), window, cx)))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::model::tests::link;
    use super::*;

    fn started(title: &str, input: Value, content: Value, output: Value) -> Option<LinkedCall> {
        linked_session_of_call(title, true, &input, content.as_array().unwrap(), &output)
    }

    /// The session of a call to the right tool that answered with this.
    fn answered(content: Value, output: Value) -> Option<String> {
        let started = started("mcp__ade-links__environment_start {\"environment\":\"Studio\"}", json!({"environment": " Studio "}), content, output)?;
        assert_eq!(started.environment, "Studio");
        Some(started.session)
    }

    #[test]
    fn the_tool_of_a_call_from_this_server_only_as_each_agent_names_it() {
        for title in ["mcp__ade-links__environment_start", "mcp__ade-links__environment_start {\"environment\":\"Studio\"}", "ade-links.environment_start", "  environment_start"] {
            assert_eq!(tool_of(title), Some("environment_start"), "{title}");
        }
        for title in ["mcp__other__environment_start", "other.environment_start", "mcp__ade-links-2__environment_start", ""] {
            assert_eq!(tool_of(title), None, "{title}");
        }
    }

    #[test]
    fn its_session_is_read_from_each_agents_way_to_show_a_result() {
        let text = |text: &str| json!({"type": "text", "text": text});
        let wrapped = json!([{"type": "content", "content": text(r#"{"session":"s-1","title":"Fix CI"}"#)}]);
        assert_eq!(answered(wrapped, Value::Null).as_deref(), Some("s-1"));
        assert_eq!(answered(json!([text("Started."), text(r#"{"session":"  s-2  "}"#)]), Value::Null).as_deref(), Some("s-2"));
        let mcp = json!({"content": [text(r#"{"session":"from-text"}"#)], "structuredContent": {"session": "s-3"}, "isError": false});
        assert_eq!(answered(json!([]), mcp).as_deref(), Some("s-3"));
        assert_eq!(answered(json!([]), json!({"content": [text(r#"{"session":"s-4"}"#)]})).as_deref(), Some("s-4"));
        assert_eq!(answered(json!([]), json!({"session": "s-5"})).as_deref(), Some("s-5"));
        assert_eq!(answered(json!([]), json!(r#"{"session":"s-6"}"#)).as_deref(), Some("s-6"));
    }

    #[test]
    fn no_session_of_a_call_that_runs_failed_or_says_none() {
        let (input, output) = (json!({"environment": "Studio"}), json!({"session": "s-1"}));
        assert!(linked_session_of_call("ade-links.environment_start", false, &input, &[], &output).is_none());
        assert!(started("mcp__ade-links__environment_sessions", input.clone(), json!([]), output.clone()).is_none());
        for input in [json!({}), json!({"environment": "   "}), Value::Null] {
            assert!(started("ade-links.environment_start", input, json!([]), output.clone()).is_none());
        }
        assert_eq!(answered(json!([]), json!({"content": [{"type": "text", "text": r#"{"session":"s-1"}"#}], "isError": true})), None);
        for text in ["Linked environments are off", r#"{"session":7}"#, r#"{"session":""}"#, r#"["s-1"]"#] {
            assert_eq!(answered(json!([{"type": "text", "text": text}]), Value::Null), None, "{text}");
        }
    }

    #[test]
    fn the_link_the_agent_meant() {
        let named = |id: &str, environment: &str, label: &str, own: &str| LinkView { id: id.into(), environment: environment.into(), label: label.into(), own_label: own.into(), ..link() };
        let links = [named("l1", "env-studio", "Studio", "Mac Studio"), named("l2", "env-build", "Build box", "ci-runner"), named("l3", "env-l1", "l1", ""), named("l9", "env-x", "Łódź", "")];
        let found = |name| link_named(&links, name).map(|link| link.id.as_str());
        assert_eq!([found("l2"), found("env-studio"), found("l1"), found("L2")], [Some("l2"), Some("l1"), Some("l1"), None], "an id wins over a name");
        assert_eq!([found("build BOX"), found(" mac studio "), found("CI-RUNNER"), found("Laptop"), found("")], [Some("l2"), Some("l1"), Some("l2"), None, None]);
        assert_eq!([found("Łódź"), found("łódź")], [Some("l9"), None], "letters outside ASCII match only as written");
    }
}
