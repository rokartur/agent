use super::*;
use crate::process::Shell;

/// The tools nearly every coding turn calls. Anthropic's tool search loads any other when the model asks for it,
/// so their definitions stay out of the context until then: about 6.5k tokens for the built-in ones alone.
/// `Code` is in the list only once the user turned Code mode on, and a model that cannot read its description never writes a script.
const CORE_TOOLS: [&str; 14] = ["Read", "Bash", "PowerShell", "Cmd", "Write", "ReplaceLines", "Edit", "InsertLines", "Grep", "Glob", "Code", "wait", "web_search", "WebFetch"];

/// Anthropic server-side web tool tier: newest dynamic-filtering versions first, downgrading to basic or local on refusal.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum AnthropicWebTools {
    #[default]
    Latest,
    Basic,
    Local,
}

/// Names the shell tool after `shell`, in the tool list and in the history's calls: a session keeps them as `Bash` whatever shell ran them,
/// so one saved under another shell or on another computer stays valid.
pub(super) fn offer_shell(request: &mut Value, shell: Shell) {
    rename(request.get_mut("tools"), |name| shell.offered(name));
    for message in request.get_mut("messages").and_then(Value::as_array_mut).into_iter().flatten() {
        rename(message.get_mut("content"), |name| shell.offered(name));
    }
}

/// The calls of a reply to an `offer_shell` request, under the names the agent runs and saves.
pub(super) fn own_calls(message: &mut Value, shell: Shell) {
    rename(message.get_mut("content"), |name| shell.own(name));
}

/// Renames the tools or `tool_use` blocks in `items`.
fn rename(items: Option<&mut Value>, to: impl Fn(&str) -> &str) {
    for item in items.and_then(Value::as_array_mut).into_iter().flatten() {
        if let Some(name) = item.get_mut("name")
            && let Some(renamed) = name.as_str().map(|name| to(name).to_string())
        {
            *name = renamed.into();
        }
    }
}

/// Only isolated search requests use the lowercase server tool. The main
/// conversation must call WebSearch locally so every invocation is metered.
/// WebFetch stays local: server web_fetch refuses a URL not already in the context (url_not_in_prior_context).
pub(super) fn use_anthropic_web_tools(body: &mut Value, mode: AnthropicWebTools, limit: Option<u64>) {
    let search_type = match mode {
        AnthropicWebTools::Latest => "web_search_20260209",
        AnthropicWebTools::Basic => "web_search_20250305",
        AnthropicWebTools::Local => return,
    };
    let Some(tools) = body.get_mut("tools").and_then(Value::as_array_mut) else { return };
    for tool in tools.iter_mut().filter(|tool| tool["name"] == "web_search" && tool["type"] == "web_search_20250305") {
        let mut next = json!({"type": search_type, "name": "web_search", "max_uses": limit.unwrap_or(8)});
        if let Some(cache_control) = tool.get("cache_control").cloned() {
            next["cache_control"] = cache_control;
        }
        *tool = next;
    }
}

/// The tool an async-tools model calls to wait for a late result, for as long as TaskOutput's `block` may.
pub fn wait_tool() -> Value {
    json!({"type": "wait_20261101", "name": "wait", "max_wait_seconds": crate::tools::bg::BLOCK_AT_MOST.as_secs()})
}

/// `request` for a model without async tools: no wait tool, a running first result is an ordinary one, and a late
/// result (one not right after its call) becomes text at the end of its message, as finished background work was before.
pub(super) fn without_async_tools(request: &Value) -> Value {
    let mut request = request.clone();
    if let Some(tools) = request.get_mut("tools").and_then(Value::as_array_mut) {
        tools.retain(|tool| tool["type"] != "wait_20261101");
    }
    let Some(messages) = request.get_mut("messages").and_then(Value::as_array_mut) else { return request };
    let mut previous_calls = Vec::new();
    for message in messages.iter_mut() {
        let calls: Vec<Value> = message["content"].as_array().into_iter().flatten().filter(|block| block["type"] == "tool_use").map(|block| block["id"].clone()).collect();
        let user = message["role"] == "user";
        if let Some(content) = message["content"].as_array_mut().filter(|_| user) {
            let mut late = Vec::new();
            for block in std::mem::take(content) {
                if block["type"] != "tool_result" {
                    content.push(block);
                } else if !previous_calls.contains(&block["tool_use_id"]) {
                    late.extend(result_blocks(&block["content"]));
                    // `request` put the last message's cache breakpoint on this result.
                    if let (Some(cache_control), Some(last)) = (block.get("cache_control"), late.last_mut()) {
                        last["cache_control"] = cache_control.clone();
                    }
                } else {
                    let mut block = block;
                    let fields = block.as_object_mut().expect("a block is an object");
                    if let Some(status) = fields.remove("status") {
                        fields.insert("is_error".into(), json!(status == "failed"));
                    }
                    content.push(block);
                }
            }
            content.extend(late);
        }
        previous_calls = calls;
    }
    request
}

/// A tool result's `content`, a string or a list of blocks, as message blocks.
pub fn result_blocks(content: &Value) -> Vec<Value> {
    match content {
        Value::String(text) => vec![json!({"type": "text", "text": text})],
        Value::Array(blocks) => blocks.clone(),
        _ => Vec::new(),
    }
}

pub(super) fn defer_rare_tools(body: &mut Value) {
    // `body["tools"]` would insert `"tools": null` into a plain request, which the API rejects.
    let Some(tools) = body.get_mut("tools").and_then(Value::as_array_mut) else { return };
    if tools.iter().all(|tool| CORE_TOOLS.contains(&tool["name"].as_str().unwrap_or_default())) {
        return;
    }
    // A deferred tool cannot carry cache_control, so the breakpoint moves to the last tool still loaded.
    let cache_control = tools.last_mut().and_then(|tool| tool.as_object_mut()?.remove("cache_control"));
    let mut deferred = Vec::new();
    for tool in tools.iter_mut().filter(|tool| !CORE_TOOLS.contains(&tool["name"].as_str().unwrap_or_default())) {
        tool["defer_loading"] = json!(true);
        deferred.push(tool["name"].as_str().unwrap_or_default().to_string());
    }
    tools.insert(0, json!({"type": "tool_search_tool_bm25_20251119", "name": "tool_search_tool_bm25"}));
    if let Some(cache_control) = cache_control {
        let loaded = tools.iter_mut().rev().find(|tool| tool.get("defer_loading").is_none()).expect("the tool search tool is loaded");
        loaded["cache_control"] = cache_control;
    }
    // The model sees nothing of a deferred tool, not even its name, so without this list it never searches for one.
    let names = format!("Load these tools with tool_search_tool_bm25, searching by name, before their first call: {}.", deferred.join(", "));
    body["system"].as_array_mut().expect("a request with tools has a system array").push(json!({"type": "text", "text": names}));
}

/// Builds a Messages request with cache breakpoints on the system prompt, the last tool, and the last message.
/// `cache_ttl` is "5m" or "1h"; all three breakpoints share it, since a 1h one after a 5m one is a 400.
/// `per_session_system` follows the cached system block, so a value that differs per session does not rewrite it.
/// `thinking` is pi's level; "off" sends no thinking config and "minimal" maps to the lowest effort.
#[allow(clippy::too_many_arguments)]
pub fn request(model: &str, max_tokens: u64, thinking: &str, cache_ttl: &str, system: &str, per_session_system: &str, tools: &Value, messages: &[Value]) -> Value {
    // Without ttl the API caches for 5 minutes.
    let cache_control = if cache_ttl == "1h" { json!({"type": "ephemeral", "ttl": "1h"}) } else { json!({"type": "ephemeral"}) };
    let mut tools = tools.clone();
    if let Some(last) = tools.as_array_mut().and_then(|t| t.last_mut()) {
        last["cache_control"] = cache_control.clone();
    }
    let mut messages = messages.to_vec();
    if let Some(block) = messages.last_mut().and_then(|m| m["content"].as_array_mut()).and_then(|c| c.last_mut()) {
        block["cache_control"] = cache_control.clone();
    }
    let mut request = json!({
        "model": model,
        "max_tokens": max_tokens,
        "stream": true,
        "system": [{"type": "text", "text": system, "cache_control": cache_control}],
        "tools": tools,
        "messages": messages,
    });
    if !per_session_system.is_empty() {
        request["system"].as_array_mut().unwrap().push(json!({"type": "text", "text": per_session_system}));
    }
    if thinking != "off" {
        let effort = match thinking {
            "minimal" => "low",
            // The most reasoning, with work given to subagents on top, which is the prompt's to ask for.
            "ultra" => "max",
            thinking => thinking,
        };
        // Same as pi: thinking that no longer matches the history after compaction is dropped instead of failing with 400.
        request["thinking"] = json!({"type": "adaptive", "display": "summarized", "block_binding": {"prefix_mismatch_behavior": "drop_block"}});
        request["output_config"] = json!({"effort": effort});
    }
    request
}

/// Results under 500 chars stay: 37% of results in a week of sessions, 2.5% of result text, and the ids a rerun cannot bring back.
const SHORT_RESULT_CHARS: usize = 500;

/// Applies the request's clearing edit, for every provider: the results of all but the newest `keep` tool uses become a note.
/// Anthropic's own `clear_tool_uses` cleared a set that moved between requests and rewrote the cache (`docs/condense-upstream.md`).
pub(super) fn clear_tool_uses(request: &Value) -> Value {
    let mut request = request.clone();
    let Some(edits) = request.as_object_mut().expect("a request is an object").remove("context_management") else { return request };
    let edit = &edits["edits"][0];
    let excluded = edit["exclude_tools"].as_array().cloned().unwrap_or_default();
    let messages = request["messages"].as_array().map_or(&[][..], Vec::as_slice);
    let blocks = messages.iter().flat_map(|message| message["content"].as_array().into_iter().flatten());
    let clearable: Vec<String> = blocks.filter(|block| block["type"] == "tool_use" && !excluded.contains(&block["name"])).filter_map(|block| block["id"].as_str().map(String::from)).collect();
    let keep = edit["keep"]["value"].as_u64().unwrap_or(0) as usize;
    let cleared = &clearable[..clearable.len().saturating_sub(keep)];
    for message in request["messages"].as_array_mut().into_iter().flatten() {
        for block in message["content"].as_array_mut().into_iter().flatten() {
            let short = block["content"].to_string().len() < SHORT_RESULT_CHARS;
            if block["type"] == "tool_result" && !short && cleared.iter().any(|id| block["tool_use_id"] == id.as_str()) {
                block["content"] = json!("[Old tool result cleared to save context; run the call again if you need it.]");
            }
        }
    }
    request
}

/// A one-shot request without tools or thinking, used for compaction summaries.
pub fn plain_request(model: &str, system: &str, prompt: &str, max_tokens: u64) -> Value {
    json!({
        "model": model,
        "max_tokens": max_tokens,
        "stream": true,
        "system": [{"type": "text", "text": system}],
        "messages": [{"role": "user", "content": [{"type": "text", "text": prompt}]}],
    })
}
