//! What the calls of a transcript left for the user, read from the call alone: a page the agent sent (`page-view.ts`), a
//! Home Screen widget it set (`widgets-call.ts`), a session it started on a linked computer (`linked-hosts-call.ts`).

use serde_json::Value;

use super::rows::{Call, starts_word};

/// The CLI's Page tool (ADR 0003): HTML the agent writes, served by the session's server and opened in the browser tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub title: String,
    /// The page's address on the session's server, once the call reports it.
    pub url: Option<String>,
    /// Where the session keeps the page's HTML.
    pub saved: Option<String>,
    /// The names of the mocks, when the page asks the user to pick one.
    pub mocks: Vec<String>,
    /// The agent waits for the page to answer.
    pub waiting: bool,
    /// What the page or the user answered.
    pub answer: Option<String>,
    pub failed: Option<String>,
}

/// The texts of a call's content, each block bare or in a `content` of its own.
fn texts(call: &Call) -> Vec<&str> {
    call.content.iter().filter_map(text_of).collect()
}

fn text_of(item: &Value) -> Option<&str> {
    let block = if item["content"].is_object() { &item["content"] } else { item };
    block["text"].as_str().filter(|_| block["type"] == "text")
}

fn web_url(url: &str) -> Option<String> {
    let lower = url.to_ascii_lowercase();
    let host = lower.strip_prefix("http://").or_else(|| lower.strip_prefix("https://"))?;
    host.find('/').filter(|end| *end > 0).map(|_| url.to_string())
}

/// The page a `Page` call sent, None for any other call.
pub fn page(call: &Call) -> Option<Page> {
    if !(call.title == "Page" || call.title.starts_with("Page ")) {
        return None;
    }
    let title = call.input["title"].as_str()?.to_string();
    if !call.input["html"].is_string() && !call.input["mocks"].is_array() {
        return None;
    }
    let mocks = call.input["mocks"].as_array().into_iter().flatten().filter_map(|mock| mock["name"].as_str()).map(String::from).collect();
    let mut texts = texts(call);
    texts.extend(call.output.as_str());
    let said = texts.join("\n");
    let trimmed = |text: &str| Some(text.trim().to_string()).filter(|text| !text.is_empty());
    let (mut url, mut saved, mut answer) = (None, None, None);
    let mut rest = said.as_str();
    while !rest.is_empty() {
        let (line, after) = rest.split_once('\n').unwrap_or((rest, ""));
        let sent = line.strip_prefix("Sent ").and_then(|line| line.strip_suffix('.')?.split_once(" to the user's browser, saved as "));
        if let Some((address, path)) = sent.filter(|(address, path)| !address.contains(char::is_whitespace) && !path.is_empty()) {
            (url, saved, answer) = (web_url(address), Some(path.to_string()), trimmed(after));
            break;
        }
        if let Some(address) = line.strip_prefix("waiting for ").and_then(|line| line.strip_suffix(", Esc cancels")) {
            url = web_url(address);
        }
        rest = after;
    }
    let failed = call.failed().then(|| trimmed(&said).unwrap_or_else(|| "The page could not be sent.".into()));
    let waiting = !call.completed() && !call.failed() && call.input["wait"] == true;
    Some(Page { title, url, saved, mocks, waiting, answer: answer.filter(|_| failed.is_none()), failed })
}

/// The widget a call saved: its id, and its title when the answer gave one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Widget {
    pub id: String,
    pub title: String,
}

/// How long an id may be to be one; T3 bounds the ids it reads from a tool's answer too.
const MAX_ID: usize = 200;

/// The tool a title names, without the `mcp__<server>__` an MCP client puts before it, and that server.
fn mcp_tool(first: &str) -> (Option<&str>, &str) {
    let named = first.strip_prefix("mcp__").and_then(|rest| {
        // A server's name has one character at least.
        let skip = rest.chars().next()?.len_utf8();
        let at = skip + rest[skip..].find("__")?;
        Some((&rest[..at], &rest[at + 2..])).filter(|(_, tool)| !tool.is_empty())
    });
    named.map_or((None, first), |(server, tool)| (Some(server), tool))
}

/// The widget a finished `WidgetSet` call of the CLI, or `agent_widget_set` of Agent's MCP server, saved. None for any
/// other call, a failed or running one, or one that saved none.
pub fn widget(call: &Call) -> Option<Widget> {
    let (_, tool) = mcp_tool(call.title.split(' ').next()?);
    if !matches!(tool, "WidgetSet" | "agent_widget_set") || !call.completed() {
        return None;
    }
    let output = call.output.is_object().then(|| call.output.clone());
    let answers = output.into_iter().chain(call.output.as_str().into_iter().chain(texts(call)).filter_map(|text| serde_json::from_str(text).ok()));
    answers.into_iter().find_map(|answer: Value| {
        let widget = &answer["widget"];
        let id = widget["id"].as_str()?.trim();
        (!id.is_empty() && id.encode_utf16().count() <= MAX_ID).then(|| Widget { id: id.into(), title: widget["title"].as_str().unwrap_or_default().trim().into() })
    })
}

/// The MCP server the app gives an agent session for linked environments (`linked_hosts/tools.rs`, `SERVER_NAME`).
const LINKS_SERVER: &str = "ade-links";

/// A session on a linked computer that a call started.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkedSession {
    /// The linked computer as the agent named it: its name here, the name it gives itself, or its id.
    pub environment: String,
    pub session: String,
}

/// The linked environments' tool of a call's title: its first word, without the server an MCP client names before it,
/// `mcp__ade-links__` as Claude and the agent CLI write it or `ade-links.` as Codex does. A tool of the same name on
/// another server is none of these.
fn links_tool(title: &str) -> Option<&str> {
    let first = title.split_whitespace().next()?;
    let (server, tool) = match mcp_tool(first) {
        (None, first) => first.split_once('.').filter(|(server, tool)| !server.is_empty() && !tool.is_empty()).map_or((None, first), |(server, tool)| (Some(server), tool)),
        named => named,
    };
    server.is_none_or(|server| server == LINKS_SERVER).then_some(tool)
}

/// The object a call answered with: the structured content of its MCP result, its raw output, or the first of its texts
/// that is a JSON object. None for a result the server marked an error.
fn result_of(call: &Call) -> Option<Value> {
    let output = &call.output;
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
    let more = output["content"].as_array().into_iter().flatten().filter_map(text_of);
    texts(call).into_iter().chain(more).chain(output.as_str()).filter_map(|text| serde_json::from_str::<Value>(text).ok()).find(Value::is_object)
}

/// The session an `environment_start` call started on a linked computer, None for any other call, one that failed, or one
/// still running.
pub fn linked_session(call: &Call) -> Option<LinkedSession> {
    if links_tool(&call.title) != Some("environment_start") || !call.completed() {
        return None;
    }
    let trimmed = |value: &Value| value.as_str().map(|text| text.trim().to_string()).filter(|text| !text.is_empty());
    Some(LinkedSession { environment: trimmed(&call.input["environment"])?, session: trimmed(&result_of(call)?["session"])? })
}

/// Whether the call is Agent's own question, which its form shows.
pub fn is_question(call: &Call) -> bool {
    starts_word(&call.title, "AskUserQuestion")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn text(value: &str) -> Value {
        json!({"type": "content", "content": {"type": "text", "text": value}})
    }

    fn sent(url: &str, saved: &str, answer: &str) -> Value {
        let answer = if answer.is_empty() { String::new() } else { format!("\n{answer}") };
        text(&format!("Sent {url} to the user's browser, saved as {saved}.{answer}"))
    }

    fn page_call(status: &str, input: Value, content: Vec<Value>) -> Call {
        Call { id: "t1".into(), title: "Page {\"title\":\"Plan\",\"html\":\"<p>hi</p>\"}".into(), kind: "other".into(), status: status.into(), input, content, ..Call::default() }
    }

    #[test]
    fn a_page_reads_where_it_is_and_where_it_is_saved() {
        let saved = "/home/me/.agents/sessions/s/pages/1.html";
        let page = page(&page_call("completed", json!({"title": "Plan", "html": "<p>hi</p>"}), vec![sent("http://127.0.0.1:41000/9f8e7d/1", saved, "")])).unwrap();
        assert_eq!(page, Page { title: "Plan".into(), url: Some("http://127.0.0.1:41000/9f8e7d/1".into()), saved: Some(saved.into()), mocks: Vec::new(), waiting: false, answer: None, failed: None });
    }

    #[test]
    fn a_waiting_page_shows_the_answer_it_returned() {
        let input = json!({"title": "Which?", "wait": true, "mocks": [{"name": "Dense", "html": "a"}, {"name": "Roomy", "html": "b"}]});
        let running = page(&page_call("in_progress", input.clone(), vec![text("waiting for http://100.64.0.2:41000/ab/2, Esc cancels")])).unwrap();
        assert_eq!((running.url.as_deref(), running.waiting, running.mocks), (Some("http://100.64.0.2:41000/ab/2"), true, vec!["Dense".to_string(), "Roomy".into()]));
        let done = page(&page_call("completed", input, vec![sent("http://100.64.0.2:41000/ab/2", "/tmp/p/2.html", "The user picked mock B: Roomy.")])).unwrap();
        assert_eq!((done.waiting, done.answer.as_deref()), (false, Some("The user picked mock B: Roomy.")));
    }

    #[test]
    fn a_failed_page_says_why_and_other_calls_are_none() {
        let input = json!({"title": "Plan", "html": "<p>hi</p>"});
        let failed = page(&page_call("failed", input.clone(), vec![text("Pass exactly one of html and mocks.")])).unwrap();
        assert_eq!((failed.failed.as_deref(), failed.url), (Some("Pass exactly one of html and mocks."), None));
        assert_eq!(page(&Call { title: "Read /tmp/a".into(), ..page_call("completed", input.clone(), Vec::new()) }), None);
        assert_eq!(page(&page_call("completed", json!({"html": "x"}), Vec::new())), None);
        assert_eq!(page(&page_call("completed", input, vec![sent("file:///etc/passwd", "/x", "")])).unwrap().url, None);
    }

    fn widget_call(title: &str, status: &str, answer: &str) -> Call {
        Call { title: title.into(), status: status.into(), content: vec![text(answer)], ..Call::default() }
    }

    #[test]
    fn a_widget_comes_from_a_finished_call_whose_answer_names_it_and_from_nothing_else() {
        let answer = json!({"widget": {"id": "home-widget:1", "title": "Release", "elements": []}}).to_string();
        let saved = Some(Widget { id: "home-widget:1".into(), title: "Release".into() });
        for title in ["WidgetSet {title: Release, elements: [{type: text, text: x}]}", "WidgetSet", "mcp__agent__agent_widget_set {title: Release}"] {
            assert_eq!(widget(&widget_call(title, "completed", &answer)), saved);
        }
        let output = Call { content: Vec::new(), output: serde_json::from_str(&answer).unwrap(), ..widget_call("agent_widget_set", "completed", "") };
        assert_eq!(widget(&output), saved);
        for (title, status) in [("WidgetSet", "failed"), ("WidgetSet", "in_progress"), ("WidgetSetter", "completed"), ("t3_widget_set", "completed")] {
            assert_eq!(widget(&widget_call(title, status, &answer)), None);
        }
        for answer in ["A private session (--no-session) has no Home Screen widgets.".to_string(), json!({"widget": {"id": " "}}).to_string(), json!({"widget": {"id": "x".repeat(201)}}).to_string()] {
            assert_eq!(widget(&widget_call("WidgetSet", "completed", &answer)), None);
        }
    }

    #[test]
    fn a_linked_session_comes_from_a_start_on_the_links_server_alone() {
        let call = |title: &str| Call {
            title: title.into(),
            status: "completed".into(),
            input: json!({"environment": " Studio "}),
            content: vec![text("note"), text("{\"session\":\"s1\"}")],
            ..Call::default()
        };
        let started = Some(LinkedSession { environment: "Studio".into(), session: "s1".into() });
        for title in ["mcp__ade-links__environment_start {}", "ade-links.environment_start", "environment_start"] {
            assert_eq!(linked_session(&call(title)), started);
        }
        assert_eq!(linked_session(&call("mcp__other__environment_start")), None);
        assert_eq!(linked_session(&Call { output: json!({"isError": true}), ..call("environment_start") }), None);
    }
}
