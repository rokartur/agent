//! The tools an outside client gets. Each is one call, or a few, of client access's closed table, made as the client:
//! the gate checks the scope and the sessions named, and this module adds nothing the table lacks. A tool whose
//! method the table does not have is not offered, and three things a paired device may do are left out on purpose:
//! approving an agent's action, changing its permission mode, and sending a session command.
//!
//! The names are Agent's, as its own tools are named (`agent_thread_read`); a session is called a thread here because
//! that is the word the clients of T3 Code's tools already know.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use base64::Engine as _;
use serde_json::{Map, Value, json};

use super::access::Access;
use super::rpc::{self, Fail};
use super::state::{Shared, ToolView, plain};
use crate::client_access::{Client, Scope};
use crate::widgets::mcp as widgets;

type Args = Map<String, Value>;

const MAX_MESSAGE_CHARS: usize = 120_000;
const MAX_TITLE_CHARS: usize = 200;
const MAX_REQUEST_CHARS: usize = 200;
const LIST_DEFAULT: usize = 50;
const READ_DEFAULT: usize = 20;
const PAGE_MAX: usize = 100;
const ITEM_CHARS_DEFAULT: usize = 4000;
const ITEM_CHARS_MAX: usize = 20_000;
const WAIT_DEFAULT_MS: u64 = 30_000;
const WAIT_MAX_MS: u64 = 45_000;
/// Waits that run at once: each holds one of the listener's threads until its turn ends or its time is up.
const MAX_WAITS: u32 = 8;
const MAX_ATTACHMENTS: usize = 8;
/// More than an id of a widget is long. What an id looks like is the widget methods' to say.
const MAX_WIDGET_ID_CHARS: usize = 200;
const SEARCH_RESULTS: usize = 10;
/// A search answers within this, so a client with a small budget for one tool result reads it whole.
const SEARCH_BYTES: usize = 8000;
const SEARCH_QUERY_CHARS: usize = 500;
const STATUSES: [&str; 8] = ["needs_you", "failed", "done", "working", "waiting", "starting", "idle", "asleep"];
/// The whole of a file a client may send, as client access limits it.
const UPLOAD_BYTES: u64 = 100 * 1024 * 1024;
/// Past every `seq`: asks for a session's state without its records.
const NO_RECORDS: u64 = i64::MAX as u64;

pub struct Call<'a> {
    pub shared: &'a Arc<Shared>,
    pub access: &'a dyn Access,
    pub client: &'a Client,
}

pub struct Tool {
    pub name: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    /// What a client holds to see the tool.
    pub scope: Scope,
    pub read_only: bool,
    pub destructive: bool,
    /// The methods of client access's table it calls. Without one of them it is not offered.
    pub uses: &'static [&'static str],
    /// The methods only its acting half calls, which also asks for the permission to operate. Without one of them
    /// that half is refused and the reading works.
    pub acting: &'static [&'static str],
    /// Words a search finds it by, beside its name and what it says of itself.
    words: &'static str,
    schema: fn() -> Value,
    run: fn(&Call, &Args) -> Result<Value, Fail>,
}

const fn reads(
    name: &'static str,
    title: &'static str,
    description: &'static str,
    uses: &'static [&'static str],
    words: &'static str,
    schema: fn() -> Value,
    run: fn(&Call, &Args) -> Result<Value, Fail>,
) -> Tool {
    Tool { name, title, description, scope: Scope::Read, read_only: true, destructive: false, uses, acting: &[], words, schema, run }
}

const fn operates(
    name: &'static str,
    title: &'static str,
    description: &'static str,
    uses: &'static [&'static str],
    words: &'static str,
    schema: fn() -> Value,
    run: fn(&Call, &Args) -> Result<Value, Fail>,
) -> Tool {
    Tool { name, title, description, scope: Scope::Operate, read_only: false, destructive: false, uses, acting: &[], words, schema, run }
}

/// Every tool, in the order a client lists them.
pub const TOOLS: &[Tool] = &[
    reads(
        "agent_theme_read",
        "Read themes",
        "Read Agent's own themes, the sidebar row layout last set by an agent, and the guide to change them: color roles, CSS selectors. Call before agent_theme_set. What the person chose in a window stays private.",
        &["theme_read"],
        "t3_theme_read colors css background appearance sidebar rows layout",
        || object(json!({"themeId": {"type": "string", "description": "Also return this published theme's file."}}), &[]),
        |call, args| ask(call, "theme_read", Value::Object(args.clone())),
    ),
    operates(
        "agent_theme_set",
        "Restyle Agent",
        "Restyle Agent itself, only when the person asks. With theme, publish it as themeId (the same id updates it) and switch the windows of this computer to it. Without theme, switch to a built-in or published themeId. appearance sets light, dark or system mode. sidebarRowLayout arranges the sidebar rows. Use top, middle, bottom and hidden arrays. Place title, projectIcon, projectName, environment, branch, terminals, pullRequest, issues, agents, subagents and time once each. Keep title visible. Add up to six spacers named spacer. Use {} to reset.",
        &["theme_set"],
        "t3_theme_set colors css background appearance dark light sidebar rows layout",
        || {
            let properties = json!({
                "themeId": {"type": "string", "description": "Lowercase letters, digits and hyphens. A new theme cannot take a built-in name."},
                "theme": {"type": "object", "description": "The theme file; agent_theme_read's guide says what it holds."},
                "appearance": {"type": "string", "enum": ["light", "dark", "system"]},
                "sidebarRowLayout": {"type": "object", "additionalProperties": {"type": "array", "items": {"type": "string"}}}
            });
            object(properties, &[])
        },
        |call, args| ask(call, "theme_set", Value::Object(args.clone())),
    ),
    reads(
        "agent_thread_list",
        "List threads",
        "List the threads (agent sessions) of this computer, or of one project: id, title, status, agent and where each is filed. A page at a time.",
        &["sidebar"],
        "sessions sidebar status find",
        thread_list_schema,
        thread_list,
    ),
    reads(
        "agent_thread_read",
        "Read a thread",
        "Read a thread's conversation, newest first: what the user asked and what the agent answered. `view: activity` also lists tool calls, thoughts and turns, by name and status only. Long text is cut; ask for the rest with itemId and textOffset.",
        &["session_records", "sidebar"],
        "transcript conversation messages history session",
        thread_read_schema,
        thread_read,
    ),
    reads(
        "agent_thread_search",
        "Search threads",
        "Find threads by words in their conversations. Returns the thread and the line that matched.",
        &["search_sessions"],
        "find grep query session",
        thread_search_schema,
        thread_search,
    ),
    reads(
        "agent_thread_wait",
        "Wait for a thread",
        "Wait until a thread's turn ends, for 45 seconds at most, and say how it stands: idle, working, needs_input or failed. Call again to keep waiting.",
        &["session_records", "prompt_status"],
        "await finish done turn run session",
        thread_wait_schema,
        thread_wait,
    ),
    Tool {
        acting: &["answer"],
        read_only: false,
        ..reads(
            "agent_pending_request",
            "Answer an agent's question",
            "List, read or answer the questions a thread's agent is waiting on. A request to approve an action is not listed here: its owner answers that in Agent.",
            &["session_records"],
            "question input elicitation respond needs session",
            pending_request_schema,
            pending_request,
        )
    },
    Tool {
        acting: &["set_option"],
        read_only: false,
        ..reads(
            "agent_thread_configure",
            "Read or set a thread's options",
            "Read the options a thread's agent offers, such as its model, and set one. The permission mode is read only: its owner chooses it in Agent.",
            &["session_records"],
            "model effort settings options session",
            thread_configure_schema,
            thread_configure,
        )
    },
    reads(
        "agent_project_list",
        "List projects",
        "List the projects of this computer: the folders Agent works in. A project's id is its folder.",
        &["projects"],
        "folders repositories workspaces",
        project_list_schema,
        project_list,
    ),
    reads("agent_project_read", "Read a project", "Read one project of this computer by its id.", &["projects"], "folder repository workspace", project_read_schema, project_read),
    reads(
        "agent_environment_read",
        "Read this computer's setup",
        "Read what this computer offers: the agents installed, Agent's version, the permissions this client holds and the events it can follow.",
        &["agents_on_path"],
        "providers agents version capabilities scopes",
        environment_read_schema,
        environment_read,
    ),
    operates(
        "agent_thread_launch",
        "Start a thread",
        "Start a new thread in a project, or in a scratch folder of its own, with a title and optionally a first message for its agent. The same clientRequestId starts one thread however often it is sent.",
        &["projects", "agents_on_path", "start_session", "rename_session", "send_prompt"],
        "create new session start spawn",
        thread_launch_schema,
        thread_launch,
    ),
    operates(
        "agent_thread_send",
        "Send a message to a thread",
        "Send a message to a thread's agent. It starts a turn; if one is running it steers that turn, or with `mode: queue` waits for it to end. The same clientRequestId is one message however often it is sent.",
        &["send_prompt", "session_action"],
        "prompt message steer queue continue session",
        thread_send_schema,
        thread_send,
    ),
    operates(
        "agent_thread_interrupt",
        "Stop a thread's turn",
        "Stop the turn a thread's agent is running. A thread with no turn running is left as it is.",
        &["session_records", "cancel_turn"],
        "cancel stop abort session",
        thread_only_schema,
        thread_interrupt,
    ),
    operates("agent_thread_update", "Rename a thread", "Give a thread a new title.", &["rename_session"], "rename title session", thread_update_schema, thread_update),
    operates(
        "agent_thread_organize",
        "File a thread",
        "Pin, settle, snooze or archive a thread, undo any of those, or mark it unread.",
        &["file_sessions", "set_unread"],
        "pin archive settle snooze unread section session",
        thread_organize_schema,
        thread_organize,
    ),
    operates(
        "agent_attachment_prepare_upload",
        "Prepare a file for a thread",
        "Say where and how to send a file for a thread. The file goes to this computer's upload address with this client's own token; the answer there is the path to give agent_thread_send_attachments.",
        // It calls nothing. It is of use only with the tool that sends what it prepared, so it goes where that one goes.
        &["send_prompt"],
        "file image upload attach",
        attachment_prepare_schema,
        attachment_prepare,
    ),
    operates(
        "agent_thread_send_attachments",
        "Send files to a thread",
        "Send files this client uploaded to a thread's agent, with an optional message. It starts a turn.",
        &["send_prompt"],
        "file image upload attach prompt session",
        send_attachments_schema,
        send_attachments,
    ),
    operates("agent_project_create", "Add a project", "Add a folder of this computer to Agent's projects.", &["add_project"], "folder repository workspace new", project_create_schema, project_create),
    operates("agent_project_update", "Change a project", "Pin or hide a project in Agent's list.", &["set_project"], "folder pin hide", project_update_schema, project_update),
    Tool {
        destructive: true,
        ..operates(
            "agent_project_delete",
            "Remove a project",
            "Take a project off Agent's list. Its folder and its threads stay.",
            &["remove_project"],
            "folder remove forget",
            project_only_schema,
            project_delete,
        )
    },
    operates(
        "agent_project_clone",
        "Clone a repository",
        "Clone a repository into a folder of this computer and add it to Agent's projects.",
        &["project_clone_start"],
        "git repository checkout download",
        project_clone_schema,
        project_clone,
    ),
    // Home Screen widgets: their words and schemas are the widget module's, and so are the three methods, which
    // client access has for an outside app only while the owner's `home_widgets` flag is on. An app sets widgets of
    // its own: the method takes whose widget it is from the paired client the gate hands it.
    reads("agent_widget_list", widgets::LIST_TITLE, widgets::LIST_DESCRIPTION, &["widgets_list"], "home screen widget phone tablet card", widgets::list_schema, widget_list),
    operates("agent_widget_set", widgets::SET_TITLE, widgets::SET_DESCRIPTION, &["widget_set"], "home screen widget phone tablet card create update", widgets::set_schema, widget_set),
    Tool {
        destructive: true,
        ..operates("agent_widget_delete", widgets::DELETE_TITLE, widgets::DELETE_DESCRIPTION, &["widget_delete"], "home screen widget phone tablet remove", widgets::delete_schema, widget_delete)
    },
];

const SEARCH: &str = "tool_search";
const PROXY: &str = "tool_call";

/// A tool as `tools/list` and a search give it.
struct Shown {
    name: String,
    title: String,
    description: String,
    schema: Value,
    read_only: bool,
    destructive: bool,
}

impl Shown {
    fn of(tool: &Tool) -> Shown {
        Shown { name: tool.name.into(), title: tool.title.into(), description: tool.description.into(), schema: (tool.schema)(), read_only: tool.read_only, destructive: tool.destructive }
    }

    fn listed(&self) -> Value {
        json!({
            "name": self.name,
            "title": self.title,
            "description": self.description,
            "inputSchema": self.schema,
            "annotations": {"title": self.title, "readOnlyHint": self.read_only, "destructiveHint": self.destructive, "idempotentHint": self.read_only, "openWorldHint": false},
        })
    }
}

fn object(properties: Value, required: &[&str]) -> Value {
    json!({"type": "object", "additionalProperties": false, "properties": properties, "required": required})
}

fn proxies() -> [Shown; 2] {
    [
        Shown {
            name: SEARCH.into(),
            title: "Find a tool".into(),
            description: "Find the tools of this computer by what they do. Returns up to ten, each with the schema of its arguments, ready for tool_call.".into(),
            schema: object(json!({"query": {"type": "string", "maxLength": SEARCH_QUERY_CHARS, "description": "What the tool should do, or its name."}}), &["query"]),
            read_only: true,
            destructive: false,
        },
        Shown {
            name: PROXY.into(),
            title: "Call a tool".into(),
            description: "Call a tool tool_search found, by its name, with its arguments. It is that tool's own call: the same permissions, the same answer.".into(),
            schema: object(
                json!({"name": {"type": "string", "description": "The tool's name, from tool_search."}, "arguments": {"type": "object", "description": "The tool's arguments, as its schema describes them."}}),
                &["name"],
            ),
            read_only: false,
            destructive: false,
        },
    ]
}

/// Whether client access has every method `tool` calls.
fn offered(access: &dyn Access, tool: &Tool) -> bool {
    tool.uses.iter().all(|method| access.offers(method))
}

/// Every method of client access's table a tool here may call.
#[cfg(test)]
fn methods() -> Vec<&'static str> {
    let mut all: Vec<&'static str> = TOOLS.iter().flat_map(|tool| tool.uses.iter().chain(tool.acting)).copied().collect();
    all.sort_unstable();
    all.dedup();
    all
}

/// Refuses an action whose method client access keeps from this kind of client, before the app hears of it.
fn needs(call: &Call, method: &str) -> Result<(), Fail> {
    if call.access.offers(method) {
        return Ok(());
    }
    Err(Fail::tool("capability_denied", "This computer does not let an outside app do that. It is done in Agent, by the person at the computer."))
}

/// The argument that names the thread a report is about, beside the arguments of the app's feedback tool.
const THREAD: &str = "threadId";
/// What a client holds to send feedback. A report makes something in the app, a card for its owner or a saved
/// report, so it asks for the permission to operate, as sending a message does. No permission was made for it.
const FEEDBACK_SCOPE: Scope = Scope::Operate;

/// The app's own feedback tool as a client sees it: the app's name, words and schema, and beside its arguments the
/// thread a report is about. An app that has none offers none, and neither does one whose schema is not a closed
/// object or whose name is taken here.
fn feedback_shown(access: &dyn Access) -> Option<Shown> {
    let tool = access.feedback_tool()?;
    let mut schema = tool.schema;
    if schema["type"] != "object" || schema["additionalProperties"] != false || tool.name == SEARCH || tool.name == PROXY || TOOLS.iter().any(|known| known.name == tool.name) {
        return None;
    }
    let about = json!({"type": "string", "description": "The thread the report is about, from agent_thread_list. Leave it out when the report is about none."});
    schema.get_mut("properties")?.as_object_mut()?.insert(THREAD.into(), about);
    Some(Shown { name: tool.name, title: "Report a problem with Agent".into(), description: tool.description, schema, read_only: false, destructive: false })
}

/// The tools `client` may call, as it holds the scope of each: this endpoint's own, then the app's.
fn callable(access: &dyn Access, client: &Client) -> Vec<Shown> {
    let mut shown: Vec<Shown> = TOOLS.iter().filter(|tool| client.allows(tool.scope) && offered(access, tool)).map(Shown::of).collect();
    if client.allows(FEEDBACK_SCOPE) {
        shown.extend(feedback_shown(access));
    }
    shown
}

/// The tools as Settings lists them: what an outside client could get, by the permission it is paired with.
pub fn views(offers: &dyn Fn(&str) -> bool) -> Vec<ToolView> {
    TOOLS
        .iter()
        .map(|tool| ToolView {
            name: tool.name.into(),
            title: tool.title.into(),
            scope: tool.scope.name().into(),
            read_only: tool.read_only,
            offered: tool.uses.iter().all(|method| offers(method)),
            limited: !tool.acting.iter().all(|method| offers(method)),
        })
        .collect()
}

/// `tools/list`. A client that says it defers its tools gets the two that find and call the rest.
pub fn list(access: &dyn Access, client: &Client, exposure: Option<&str>) -> Value {
    let shown: Vec<Shown> = if exposure.map(str::trim) == Some("deferred-proxy") { proxies().into() } else { callable(access, client) };
    json!({"tools": shown.iter().map(Shown::listed).collect::<Vec<_>>()})
}

fn done(value: &Value, failed: bool) -> Value {
    json!({"content": [{"type": "text", "text": value.to_string()}], "structuredContent": value, "isError": failed})
}

/// `tools/call`.
pub fn call(shared: &Arc<Shared>, access: &dyn Access, client: &Client, params: &Value) -> Result<Value, Fail> {
    let name = params.get("name").and_then(Value::as_str).ok_or_else(|| Fail::params("name is the tool to call"))?;
    let none = Args::new();
    let arguments = match params.get("arguments") {
        None | Some(Value::Null) => &none,
        Some(Value::Object(arguments)) => arguments,
        Some(_) => return Err(Fail::params("arguments is an object")),
    };
    match run(&Call { shared, access, client }, name, arguments, true) {
        Ok(value) => Ok(done(&value, false)),
        Err(Fail::Tool { code, message }) => Ok(done(&json!({"code": code, "message": message}), true)),
        Err(other) => Err(other),
    }
}

fn unknown() -> Fail {
    Fail::params("This endpoint has no such tool. tools/list names the ones this client may call.")
}

fn run(call: &Call, name: &str, arguments: &Args, direct: bool) -> Result<Value, Fail> {
    if direct && name == SEARCH {
        check(&proxies()[0].schema, arguments)?;
        return search(call, text(arguments, "query")?);
    }
    if direct && name == PROXY {
        // The tool named is called as itself. Neither of these two is: a call does not go round.
        let inner = arguments.get("name").and_then(Value::as_str).ok_or_else(unknown)?;
        let none = Args::new();
        let passed = match arguments.get("arguments") {
            None | Some(Value::Null) => &none,
            Some(Value::Object(passed)) => passed,
            Some(_) => return Err(Fail::params("arguments is an object")),
        };
        return run(call, inner, passed, false);
    }
    let name = match name {
        "t3_theme_read" => "agent_theme_read",
        "t3_theme_set" => "agent_theme_set",
        other => other,
    };
    let Some(tool) = TOOLS.iter().find(|tool| tool.name == name && offered(call.access, tool)) else {
        return match feedback_shown(call.access).filter(|shown| shown.name == name) {
            Some(shown) => feedback(call, &shown, arguments),
            None => Err(unknown()),
        };
    };
    // Before the arguments are read and before the app hears anything.
    require(call.client, tool.scope)?;
    check(&(tool.schema)(), arguments)?;
    (tool.run)(call, arguments)
}

/// The app's feedback tool, called as `client`. The app is handed the report only after the gate said the client may
/// see the thread it is about: a private session, and one that is not there, are not found, and the app's own
/// refusal of a private session is never an answer to "does this id exist". What becomes of the report is the app's
/// to decide (feedback may be off, or wait for its owner), and it refuses in its own words.
fn feedback(call: &Call, shown: &Shown, arguments: &Args) -> Result<Value, Fail> {
    require(call.client, FEEDBACK_SCOPE)?;
    check(&shown.schema, arguments)?;
    let thread = match given(arguments, THREAD) {
        None => None,
        Some(_) => Some(session(arguments, THREAD)?),
    };
    if let Some(id) = thread {
        ask(call, "session_records", json!({"id": id, "after": NO_RECORDS}))?;
    }
    let mut report = arguments.clone();
    report.remove(THREAD);
    let names: Vec<String> = callable(call.access, call.client).into_iter().map(|tool| tool.name).collect();
    call.access.feedback(call.client, thread, Value::Object(report), &names).map_err(|reason| Fail::tool("feedback_refused", reason))
}

fn require(client: &Client, scope: Scope) -> Result<(), Fail> {
    if client.allows(scope) {
        return Ok(());
    }
    Err(Fail::tool("capability_denied", format!("This client was paired without the permission \"{}\". Its owner pairs it again from Agent with that permission.", scope.title())))
}

fn bad(message: impl Into<String>) -> Fail {
    Fail::tool("invalid_request", message)
}

/// Refuses an argument the tool does not read, and a missing one it needs: nothing is dropped in silence.
fn check(schema: &Value, arguments: &Args) -> Result<(), Fail> {
    let properties = schema["properties"].as_object();
    if let Some(key) = arguments.keys().find(|key| !properties.is_some_and(|known| known.contains_key(*key))) {
        return Err(bad(format!("This tool takes no `{}`.", plain(key, 40))));
    }
    match schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str).find(|key| given(arguments, key).is_none()) {
        Some(key) => Err(bad(format!("`{key}` is required."))),
        None => Ok(()),
    }
}

fn given<'a>(arguments: &'a Args, key: &str) -> Option<&'a Value> {
    arguments.get(key).filter(|value| !value.is_null())
}

fn opt_text<'a>(arguments: &'a Args, key: &str) -> Result<Option<&'a str>, Fail> {
    match given(arguments, key) {
        None => Ok(None),
        Some(Value::String(text)) => Ok(Some(text)),
        Some(_) => Err(bad(format!("`{key}` is text."))),
    }
}

fn text<'a>(arguments: &'a Args, key: &str) -> Result<&'a str, Fail> {
    opt_text(arguments, key)?.ok_or_else(|| bad(format!("`{key}` is required.")))
}

/// Text of 1 to `max` characters that is not only spaces.
fn bounded<'a>(arguments: &'a Args, key: &str, max: usize) -> Result<Option<&'a str>, Fail> {
    match opt_text(arguments, key)? {
        Some(text) if text.trim().is_empty() || text.chars().count() > max => Err(bad(format!("`{key}` holds 1 to {max} characters."))),
        other => Ok(other),
    }
}

fn opt_bool(arguments: &Args, key: &str) -> Result<Option<bool>, Fail> {
    match given(arguments, key) {
        None => Ok(None),
        Some(Value::Bool(value)) => Ok(Some(*value)),
        Some(_) => Err(bad(format!("`{key}` is true or false."))),
    }
}

fn opt_whole(arguments: &Args, key: &str) -> Result<Option<u64>, Fail> {
    match given(arguments, key) {
        None => Ok(None),
        Some(value) => value.as_u64().map(Some).ok_or_else(|| bad(format!("`{key}` is a whole number, 0 or more."))),
    }
}

/// How many to return: 1 or more, and no more than a page holds.
fn limit_of(arguments: &Args, default: usize) -> Result<usize, Fail> {
    match opt_whole(arguments, "limit")? {
        None => Ok(default),
        Some(0) => Err(bad(format!("`limit` is 1 to {PAGE_MAX}."))),
        Some(limit) => Ok((limit.min(PAGE_MAX as u64)) as usize),
    }
}

/// A session's id as the app makes them. Anything else names no session, and is not passed on to look.
fn session<'a>(arguments: &'a Args, key: &str) -> Result<&'a str, Fail> {
    let id = text(arguments, key)?;
    if id.is_empty() || id.len() > 128 || !id.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_') {
        return Err(bad(format!("`{key}` is a thread's id, from agent_thread_list.")));
    }
    Ok(id)
}

fn ask(call: &Call, method: &str, params: Value) -> Result<Value, Fail> {
    rpc::gate(call.access, call.client, method, params).map_err(rpc::Refused::for_tool)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The name a prompt or a new session goes to client access under. One made of the client's own request id is the
/// same each time, so the gate takes a repeat for the same request; without one it is new.
fn request_key(call: &Call, arguments: &Args, parts: &[&str]) -> Result<String, Fail> {
    match bounded(arguments, "clientRequestId", MAX_REQUEST_CHARS)? {
        Some(request) => Ok(key_of(request, parts)),
        None => Ok(format!("mcp-{}", hex(&call.shared.random(20).map_err(|reason| Fail::tool("orchestration_error", reason))?))),
    }
}

fn key_of(request: &str, parts: &[&str]) -> String {
    let named = std::iter::once(request).chain(parts.iter().copied()).collect::<Vec<_>>().join("\0");
    format!("mcp-{}", &hex(ring::digest::digest(&ring::digest::SHA256, named.as_bytes()).as_ref())[..40])
}

fn thread_property() -> Value {
    json!({"type": "string", "description": "The thread's id, from agent_thread_list."})
}

fn request_property() -> Value {
    json!({"type": "string", "maxLength": MAX_REQUEST_CHARS, "description": "Your own id for this request. Sent again with the same id, it happens once."})
}

fn thread_only_schema() -> Value {
    object(json!({"threadId": thread_property()}), &["threadId"])
}

fn thread_list_schema() -> Value {
    object(
        json!({
            "projectId": {"type": "string", "description": "Only the threads of this project."},
            "statuses": {"type": "array", "items": {"type": "string", "enum": STATUSES}, "description": "Only threads in one of these states."},
            "titleContains": {"type": "string", "description": "Only threads whose title has this text."},
            "settled": {"type": "boolean", "description": "true: only settled threads. false: none of them."},
            "snoozed": {"type": "boolean", "description": "true: only snoozed threads. false: none of them."},
            "archived": {"type": "boolean", "description": "true: the archived threads instead of the others."},
            "includeSubagents": {"type": "boolean", "description": "Also the threads another thread started."},
            "clientRequestId": {"type": "string", "description": "Only the thread agent_thread_launch started under this id."},
            "cursor": {"type": "integer", "minimum": 0, "description": "nextCursor of the page before."},
            "limit": {"type": "integer", "minimum": 1, "maximum": PAGE_MAX, "description": "Threads in a page; 50 unless given."},
        }),
        &[],
    )
}

fn thread_of(row: &Value) -> Value {
    json!({
        "threadId": row["id"],
        "projectId": row["project"],
        "title": row["title"],
        "status": row["status"],
        "state": row["state"],
        "agent": row["agent"],
        "section": row["section"],
        "archived": row["archived"],
        "updated": row["ago"],
        "isSubagent": row["nested"],
        "childCount": row["children"],
    })
}

fn thread_list(call: &Call, arguments: &Args) -> Result<Value, Fail> {
    let (limit, cursor) = (limit_of(arguments, LIST_DEFAULT)?, opt_whole(arguments, "cursor")?.unwrap_or(0) as usize);
    let statuses = match given(arguments, "statuses") {
        None => None,
        Some(value) => Some(
            value
                .as_array()
                .and_then(|items| items.iter().map(|item| item.as_str().filter(|status| STATUSES.contains(status))).collect::<Option<Vec<&str>>>())
                .ok_or_else(|| bad(format!("`statuses` lists states of: {}.", STATUSES.join(", "))))?,
        ),
    };
    let (project, query) = (opt_text(arguments, "projectId")?, opt_text(arguments, "titleContains")?);
    let (settled, snoozed, archived) = (opt_bool(arguments, "settled")?, opt_bool(arguments, "snoozed")?, opt_bool(arguments, "archived")? == Some(true));
    let crew = opt_bool(arguments, "includeSubagents")? == Some(true);
    let empty = || json!({"projectId": project, "threads": [], "nextCursor": null, "total": 0});
    let launched = match bounded(arguments, "clientRequestId", MAX_REQUEST_CHARS)? {
        None => None,
        Some(request) => match call.shared.launch_of(&call.client.id, &key_of(request, &["launch"])) {
            Some(session) => Some(session),
            None => return Ok(empty()),
        },
    };
    let mut view = json!({"show_archived": archived});
    if let Some(project) = project {
        view["project"] = json!(project);
    }
    if let Some(query) = query {
        view["query"] = json!(query);
    }
    let rows = rpc::rows(call.access, call.client, view, crew).map_err(rpc::Refused::for_tool)?;
    let section = |row: &Value, name: &str, wanted: Option<bool>| wanted.is_none_or(|wanted| (row["section"] == name) == wanted);
    let threads: Vec<Value> = rows
        .iter()
        .filter(|row| crew || row["nested"] != true)
        .filter(|row| (row["archived"] == true) == archived)
        .filter(|row| statuses.as_ref().is_none_or(|statuses| row["status"].as_str().is_some_and(|status| statuses.contains(&status))))
        .filter(|row| section(row, "settled", settled) && section(row, "snoozed", snoozed))
        .filter(|row| launched.as_ref().is_none_or(|session| row["id"] == json!(session)))
        .map(thread_of)
        .collect();
    let total = threads.len();
    let page: Vec<Value> = threads.into_iter().skip(cursor).take(limit).collect();
    let next = (cursor + page.len() < total).then_some(cursor + page.len());
    Ok(json!({"projectId": project, "threads": page, "nextCursor": next, "total": total}))
}

fn thread_read_schema() -> Value {
    object(
        json!({
            "threadId": thread_property(),
            "view": {"type": "string", "enum": ["messages", "activity"], "description": "messages: what was asked and answered. activity: also tool calls, thoughts and turns."},
            "afterPosition": {"type": "integer", "minimum": -1, "description": "Oldest first, from the item after this position; -1 reads from the start."},
            "beforePosition": {"type": "integer", "minimum": 0, "description": "Newest first, from the item before this position."},
            "limit": {"type": "integer", "minimum": 1, "maximum": PAGE_MAX, "description": "Items in a page; 20 unless given."},
            "maxCharsPerItem": {"type": "integer", "minimum": 1, "maximum": ITEM_CHARS_MAX, "description": "Characters of text in an item; 4000 unless given."},
            "itemId": {"type": "string", "description": "Only this item."},
            "textOffset": {"type": "integer", "minimum": 0, "description": "With itemId: its text from this character on."},
        }),
        &["threadId"],
    )
}

/// One thing that happened in a session, as a client reads it.
struct Item {
    position: u64,
    at: u64,
    kind: &'static str,
    text: Option<String>,
    more: Map<String, Value>,
    /// The tool call it is, for the update that follows.
    tool: String,
}

fn request_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// The file an attachment is, without where this computer keeps it.
fn file_name(path: &str) -> String {
    path.rsplit(['/', '\\']).next().unwrap_or(path).to_string()
}

fn fields(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

/// What happened in a session, in order. A tool call is its title, kind and status: never what it read or wrote.
/// Text the agent sent in pieces is one item, at the place of its last piece.
fn items_of(records: &Value) -> Vec<Item> {
    let mut items: Vec<Item> = Vec::new();
    for record in records.as_array().into_iter().flatten() {
        let (position, at, event) = (record["seq"].as_u64().unwrap_or(0), record["at"].as_u64().unwrap_or(0), &record["event"]);
        let said = |key: &str| event[key].as_str().unwrap_or_default().to_string();
        let piece = |kind: &'static str, items: &mut Vec<Item>| match items.last_mut().filter(|last| last.kind == kind) {
            Some(last) => {
                last.text.get_or_insert_with(String::new).push_str(&said("text"));
                (last.position, last.at) = (position, at);
            }
            None => items.push(Item { position, at, kind, text: Some(said("text")), more: Map::new(), tool: String::new() }),
        };
        let whole = |kind: &'static str, text: Option<String>, more: Value| Item { position, at, kind, text, more: fields(more), tool: String::new() };
        match event["type"].as_str().unwrap_or_default() {
            "agent_text" => piece("assistant", &mut items),
            "thought" => piece("thought", &mut items),
            "user" => {
                let names: Vec<String> = event["attachments"].as_array().into_iter().flatten().filter_map(Value::as_str).map(file_name).collect();
                items.push(whole("user", Some(said("text")), if names.is_empty() { json!({}) } else { json!({"attachments": names}) }));
            }
            "tool_call" => items.push(Item { tool: said("id"), ..whole("tool_call", None, json!({"title": said("title"), "kind": said("kind"), "status": said("status")})) }),
            "tool_update" => {
                // Only what the agent sent: the call it belongs to takes its new status and title.
                if let Some(call) = items.iter_mut().rev().find(|item| item.kind == "tool_call" && item.tool == said("id")) {
                    for key in ["status", "title"] {
                        if let Some(value) = event[key].as_str() {
                            call.more.insert(key.into(), json!(value));
                        }
                    }
                }
            }
            "plan" => {
                let lines: Vec<String> = event["entries"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|entry| format!("[{}] {}", entry["status"].as_str().unwrap_or_default(), entry["content"].as_str().unwrap_or_default()))
                    .collect();
                items.push(whole("plan", Some(lines.join("\n")), json!({})));
            }
            "permission" => items.push(whole("approval_request", Some(said("title")), json!({"requestId": request_text(&event["request"])}))),
            "question" => items.push(whole("question", Some(said("message")), json!({"requestId": request_text(&event["request"])}))),
            "answered" => items.push(whole("answered", None, json!({"requestId": request_text(&event["request"]), "cancelled": event["answer"].is_null()}))),
            "title" => items.push(whole("title", Some(said("title")), json!({}))),
            "notice" => items.push(whole("notice", Some(said("text")), json!({}))),
            "error" => items.push(whole("error", Some(said("text")), json!({}))),
            "report" => items.push(whole("report", Some(said("text")), json!({"title": said("title"), "threadId": said("session")}))),
            "turn_start" => items.push(whole("turn_start", None, json!({}))),
            "turn_end" => items.push(whole("turn_end", None, json!({"stopReason": said("stop_reason")}))),
            "compacted" => items.push(whole("compacted", None, json!({}))),
            // Usage, limits, the agent's commands and options, and what a later version adds: not part of the story.
            _ => {}
        }
    }
    items
}

/// An item with at most `max` characters of its text from `offset` on.
fn shown(item: &Item, offset: usize, max: usize) -> Value {
    let mut value = json!({"position": item.position, "itemId": item.position.to_string(), "type": item.kind, "at": item.at, "text": null, "textTruncated": false});
    if let Some(fields) = value.as_object_mut() {
        fields.extend(item.more.clone());
    }
    if let Some(text) = &item.text {
        let total = text.chars().count();
        value["text"] = json!(text.chars().skip(offset).take(max).collect::<String>());
        if offset.saturating_add(max) < total {
            value["textTruncated"] = json!(true);
            value["nextTextOffset"] = json!(offset + max);
        }
    }
    value
}

fn thread_read(call: &Call, arguments: &Args) -> Result<Value, Fail> {
    let id = session(arguments, "threadId")?;
    let messages = match opt_text(arguments, "view")? {
        None | Some("messages") => true,
        Some("activity") => false,
        Some(_) => return Err(bad("`view` is messages or activity.")),
    };
    let after = match given(arguments, "afterPosition") {
        None => None,
        Some(value) => Some(value.as_i64().filter(|after| *after >= -1).ok_or_else(|| bad("`afterPosition` is a position, or -1 for the start."))?),
    };
    let before = opt_whole(arguments, "beforePosition")?;
    if after.is_some() && before.is_some() {
        return Err(bad("Give `afterPosition` to read forward or `beforePosition` to read back, not both."));
    }
    let limit = limit_of(arguments, READ_DEFAULT)?;
    let chars = match opt_whole(arguments, "maxCharsPerItem")? {
        None => ITEM_CHARS_DEFAULT,
        Some(0) => return Err(bad(format!("`maxCharsPerItem` is 1 to {ITEM_CHARS_MAX}."))),
        Some(chars) => chars.min(ITEM_CHARS_MAX as u64) as usize,
    };
    let one = match opt_text(arguments, "itemId")? {
        None => None,
        Some(item) => Some(item.parse::<u64>().ok().filter(|_| item.bytes().all(|byte| byte.is_ascii_digit())).ok_or_else(|| bad("`itemId` is the itemId of an item read before."))?),
    };
    let offset = opt_whole(arguments, "textOffset")?.unwrap_or(0) as usize;
    if one.is_none() && offset > 0 {
        return Err(bad("`textOffset` continues the text of one item: give its `itemId`."));
    }
    let transcript = ask(call, "session_records", json!({"id": id}))?;
    let row = rpc::rows(call.access, call.client, json!({"show_archived": true}), true).map_err(rpc::Refused::for_tool)?.into_iter().find(|row| row["id"] == json!(id)).unwrap_or(Value::Null);
    let all = items_of(&transcript["records"]);
    let listed: Vec<&Item> = all.iter().filter(|item| !messages || matches!(item.kind, "user" | "assistant")).collect();
    let thread = json!({"threadId": id, "projectId": row["project"], "title": row["title"], "status": row["status"], "working": transcript["working"] == true, "agent": row["agent"], "itemCount": listed.len()});
    if let Some(position) = one {
        let item = all.iter().find(|item| item.position == position).ok_or_else(|| bad("This thread has no item with that `itemId`."))?;
        return Ok(json!({"thread": thread, "items": [shown(item, offset, chars)], "hasMore": false, "nextPosition": null, "earlierPosition": null}));
    }
    let (page, more, next, earlier): (Vec<&Item>, bool, Option<u64>, Option<u64>) = match after {
        Some(after) => {
            let rest: Vec<&Item> = listed.into_iter().filter(|item| after < 0 || item.position > after as u64).collect();
            let page: Vec<&Item> = rest.iter().take(limit).copied().collect();
            let next = page.last().map(|item| item.position).or(u64::try_from(after).ok());
            (page, rest.len() > limit, next, None)
        }
        None => {
            let rest: Vec<&Item> = listed.into_iter().rev().filter(|item| before.is_none_or(|before| item.position < before)).collect();
            let page: Vec<&Item> = rest.iter().take(limit).copied().collect();
            let more = rest.len() > limit;
            let (next, earlier) = (page.first().map(|item| item.position), page.last().map(|item| item.position).filter(|_| more));
            (page, more, next, earlier)
        }
    };
    let items: Vec<Value> = page.into_iter().map(|item| shown(item, 0, chars)).collect();
    Ok(json!({"thread": thread, "items": items, "hasMore": more, "nextPosition": next, "earlierPosition": earlier}))
}

fn thread_search_schema() -> Value {
    object(
        json!({"query": {"type": "string", "description": "Words to look for."}, "limit": {"type": "integer", "minimum": 1, "maximum": PAGE_MAX, "description": "Matches to return; 20 unless given."}}),
        &["query"],
    )
}

fn thread_search(call: &Call, arguments: &Args) -> Result<Value, Fail> {
    let query = bounded(arguments, "query", SEARCH_QUERY_CHARS)?.ok_or_else(|| bad("`query` is required."))?;
    let limit = limit_of(arguments, READ_DEFAULT)?;
    let found = ask(call, "search_sessions", json!({"query": query}))?;
    let hits = found.as_array().cloned().unwrap_or_default();
    let matches: Vec<Value> = hits.iter().take(limit).map(|hit| json!({"threadId": hit["id"], "snippet": hit["line"]})).collect();
    Ok(json!({"matches": matches, "total": hits.len()}))
}

fn thread_wait_schema() -> Value {
    object(
        json!({
            "threadId": thread_property(),
            "runId": {"type": "string", "description": "The runId agent_thread_send or agent_thread_launch returned: waits for that message's turn."},
            "timeoutMs": {"type": "integer", "minimum": 0, "maximum": WAIT_MAX_MS, "description": "How long to wait; 30000 unless given, 45000 at most."},
        }),
        &["threadId"],
    )
}

/// What a wait has seen of a session so far.
#[derive(Default)]
struct Seen {
    last: Option<u64>,
    questions: Vec<String>,
    approvals: Vec<String>,
    stop: Option<String>,
}

impl Seen {
    fn take(&mut self, records: &Value) {
        for record in records.as_array().into_iter().flatten() {
            let (seq, event) = (record["seq"].as_u64().unwrap_or(0), &record["event"]);
            if self.last.is_some_and(|last| seq <= last) {
                continue;
            }
            self.last = Some(seq);
            let request = request_text(&event["request"]);
            match event["type"].as_str().unwrap_or_default() {
                "question" => self.questions.push(request),
                "permission" => self.approvals.push(request),
                "answered" => {
                    self.questions.retain(|known| *known != request);
                    self.approvals.retain(|known| *known != request);
                }
                "turn_start" => self.stop = None,
                "turn_end" => self.stop = Some(event["stop_reason"].as_str().unwrap_or_default().to_string()),
                _ => {}
            }
        }
    }

    fn result(&self, id: &str, run: Option<&str>, status: &str, timed_out: bool) -> Value {
        let mut result = json!({"threadId": id, "runId": run, "status": status, "timedOut": timed_out});
        if let Some(stop) = &self.stop {
            result["stopReason"] = json!(stop);
        }
        if !self.questions.is_empty() {
            result["pendingQuestionRequestIds"] = json!(self.questions);
        }
        result
    }
}

/// One of the waits that may run at once.
struct Waiting<'a>(&'a Shared);

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        self.0.waits.fetch_sub(1, Ordering::SeqCst);
    }
}

fn thread_wait(call: &Call, arguments: &Args) -> Result<Value, Fail> {
    let id = session(arguments, "threadId")?;
    let run = opt_text(arguments, "runId")?;
    if run.is_some_and(|run| run.is_empty() || run.len() > 64 || !run.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')) {
        return Err(bad("`runId` is the runId a send or a launch returned."));
    }
    let timeout = opt_whole(arguments, "timeoutMs")?.unwrap_or(WAIT_DEFAULT_MS).min(WAIT_MAX_MS);
    if call.shared.waits.try_update(Ordering::SeqCst, Ordering::SeqCst, |waits| (waits < MAX_WAITS).then_some(waits + 1)).is_err() {
        return Err(Fail::tool("orchestration_error", "This computer already waits on as many threads as it does at once. Try again shortly, or follow events instead."));
    }
    let _waiting = Waiting(call.shared);
    let (started, mut seen) = (call.shared.now(), Seen::default());
    loop {
        let mut running = false;
        if let Some(run) = run {
            let status = ask(call, "prompt_status", json!({"key": run}))?;
            match status["state"].as_str() {
                Some("done") => {
                    seen.stop = status["stop_reason"].as_str().map(str::to_string);
                    return Ok(seen.result(id, Some(run), "idle", false));
                }
                Some("failed") => {
                    let mut result = seen.result(id, Some(run), "failed", false);
                    result["message"] = status["message"].clone();
                    return Ok(result);
                }
                Some("running") => running = true,
                // A prompt this computer no longer remembers: the session itself says how it stands.
                _ => {}
            }
        }
        let mut asked = json!({"id": id});
        if let Some(last) = seen.last {
            asked["after"] = json!(last);
        }
        let transcript = ask(call, "session_records", asked)?;
        seen.take(&transcript["records"]);
        if !running && transcript["working"] != true {
            let status = if seen.stop.as_deref() == Some("aborted") { "failed" } else { "idle" };
            return Ok(seen.result(id, run, status, false));
        }
        if call.shared.now().saturating_sub(started) >= timeout || call.shared.stopped() {
            let status = if seen.questions.is_empty() && seen.approvals.is_empty() { "working" } else { "needs_input" };
            return Ok(seen.result(id, run, status, true));
        }
        std::thread::sleep(call.shared.wait_step);
    }
}

fn pending_request_schema() -> Value {
    object(
        json!({
            "threadId": thread_property(),
            "action": {"type": "string", "enum": ["list", "read", "respond"], "description": "list the open questions, read one, or respond to one."},
            "requestId": {"type": "string", "description": "The question, for read and respond."},
            "answers": {"type": "object", "description": "For respond: the answer, as the question's schema describes it."},
        }),
        &["threadId", "action"],
    )
}

/// The questions of a session nobody answered yet: id, the id as the app holds it, the question and its schema.
/// A request to approve an action is not one of them.
fn open_questions(records: &Value) -> Vec<(String, Value, Value, Value)> {
    let mut open: Vec<(String, Value, Value, Value)> = Vec::new();
    for record in records.as_array().into_iter().flatten() {
        let event = &record["event"];
        match event["type"].as_str().unwrap_or_default() {
            "question" => open.push((request_text(&event["request"]), event["request"].clone(), event["message"].clone(), event["schema"].clone())),
            "answered" => open.retain(|(id, ..)| *id != request_text(&event["request"])),
            _ => {}
        }
    }
    open
}

fn pending_request(call: &Call, arguments: &Args) -> Result<Value, Fail> {
    let id = session(arguments, "threadId")?;
    let action = text(arguments, "action")?;
    if !matches!(action, "list" | "read" | "respond") {
        return Err(bad("`action` is list, read or respond."));
    }
    if action == "respond" {
        require(call.client, Scope::Operate)?;
        needs(call, "answer")?;
    }
    let asked = opt_text(arguments, "requestId")?;
    let answers = given(arguments, "answers");
    if answers.is_some_and(|answers| !answers.is_object()) {
        return Err(bad("`answers` is an object."));
    }
    let transcript = ask(call, "session_records", json!({"id": id}))?;
    let open = open_questions(&transcript["records"]);
    if action == "list" {
        return Ok(json!({"requestIds": open.iter().map(|(id, ..)| id).collect::<Vec<_>>()}));
    }
    let asked = asked.ok_or_else(|| bad("`requestId` names the question."))?;
    // One answer for an approval, an answered question and an id nobody gave: none of them is an open question.
    let (request, raw, message, schema) =
        open.iter().find(|(id, ..)| id == asked).ok_or_else(|| bad("No open question of this thread has that `requestId`. A request to approve an action is answered in Agent, by its owner."))?;
    if action == "read" {
        return Ok(json!({"requestId": request, "message": message, "schema": schema}));
    }
    let answers = answers.ok_or_else(|| bad("`answers` holds the answer, as the question's schema describes it."))?;
    ask(call, "answer", json!({"id": id, "request": raw, "answer": answers}))?;
    Ok(json!({"requestId": request, "status": "answered"}))
}

fn thread_configure_schema() -> Value {
    object(
        json!({
            "threadId": thread_property(),
            "option": {
                "type": "object",
                "additionalProperties": false,
                "properties": {"id": {"type": "string"}, "value": {"type": "string"}},
                "required": ["id", "value"],
                "description": "Leave out to read the options. To set one: its id and one of its choices.",
            },
        }),
        &["threadId"],
    )
}

fn thread_configure(call: &Call, arguments: &Args) -> Result<Value, Fail> {
    let id = session(arguments, "threadId")?;
    let wanted = match given(arguments, "option") {
        None => None,
        Some(option) => {
            let read = |key: &str| option.get(key).and_then(Value::as_str);
            let pair = read("id").zip(read("value")).filter(|_| option.as_object().is_some_and(|fields| fields.len() == 2));
            Some(pair.ok_or_else(|| bad("`option` is the option's id and the value to set: {id, value}."))?)
        }
    };
    if wanted.is_some() {
        require(call.client, Scope::Operate)?;
        needs(call, "set_option")?;
    }
    let transcript = ask(call, "session_records", json!({"id": id}))?;
    // The latest list the agent reported.
    let options: Vec<Value> = transcript["records"]
        .as_array()
        .into_iter()
        .flatten()
        .rev()
        .find(|record| record["event"]["type"] == "config")
        .and_then(|record| record["event"]["options"].as_array().cloned())
        .unwrap_or_default();
    let settable = |option: &Value| option["category"] != "mode" && option["via_mode"] != true;
    let choices = |option: &Value| option["choices"].as_array().into_iter().flatten().filter_map(|choice| choice["id"].as_str()).map(str::to_string).collect::<Vec<_>>();
    let Some((wanted, value)) = wanted else {
        let described: Vec<Value> = options
            .iter()
            .map(|option| json!({"id": option["id"], "name": option["name"], "category": option["category"], "current": option["current"], "choices": choices(option), "settable": settable(option)}))
            .collect();
        return Ok(json!({"command": transcript["command"], "options": described}));
    };
    let option = options.iter().find(|option| option["id"] == json!(wanted)).ok_or_else(|| bad("This thread's agent offers no such option. Read the options first."))?;
    if !settable(option) {
        return Err(bad("The permission mode is its owner's to choose, in Agent. It is not set from outside."));
    }
    if !choices(option).iter().any(|choice| choice == value) {
        return Err(bad("That is not a value this setting takes. Read its choices first."));
    }
    // Nothing is confirmed on the owner's behalf: what the app asks its user to confirm, it refuses here.
    ask(call, "set_option", json!({"id": id, "option": option, "value": value}))?;
    Ok(json!({"threadId": id, "option": {"id": wanted, "value": value}, "status": "requested"}))
}

fn project_list_schema() -> Value {
    object(
        json!({"cursor": {"type": "integer", "minimum": 0, "description": "nextCursor of the page before."}, "limit": {"type": "integer", "minimum": 1, "maximum": PAGE_MAX, "description": "Projects in a page; 50 unless given."}}),
        &[],
    )
}

fn project_property() -> Value {
    json!({"type": "string", "description": "The project's id, from agent_project_list."})
}

fn project_only_schema() -> Value {
    object(json!({"projectId": project_property()}), &["projectId"])
}

fn project_read_schema() -> Value {
    project_only_schema()
}

fn projects(call: &Call) -> Result<Vec<Value>, Fail> {
    let listed = ask(call, "projects", json!({}))?;
    Ok(listed
        .as_array()
        .into_iter()
        .flatten()
        .filter(|project| project["path"].is_string())
        .map(|project| json!({"projectId": project["path"], "title": project["name"], "workspaceRoot": project["path"]}))
        .collect())
}

fn no_project() -> Fail {
    bad("No project of this computer has that `projectId`. agent_project_list names them.")
}

fn project_list(call: &Call, arguments: &Args) -> Result<Value, Fail> {
    let (limit, cursor) = (limit_of(arguments, LIST_DEFAULT)?, opt_whole(arguments, "cursor")?.unwrap_or(0) as usize);
    let all = projects(call)?;
    let page: Vec<Value> = all.iter().skip(cursor).take(limit).cloned().collect();
    let next = (cursor + page.len() < all.len()).then_some(cursor + page.len());
    Ok(json!({"projects": page, "nextCursor": next}))
}

fn project_read(call: &Call, arguments: &Args) -> Result<Value, Fail> {
    let id = text(arguments, "projectId")?;
    projects(call)?.into_iter().find(|project| project["projectId"] == json!(id)).ok_or_else(no_project)
}

fn environment_read_schema() -> Value {
    object(json!({}), &[])
}

fn environment_read(call: &Call, _arguments: &Args) -> Result<Value, Fail> {
    let agents = ask(call, "agents_on_path", json!({}))?;
    // Which agents are installed, not the command line each is started with.
    let names: Vec<&str> = agents.as_array().into_iter().flatten().filter_map(|agent| agent["name"].as_str()).collect();
    Ok(json!({
        "serverVersion": env!("CARGO_PKG_VERSION"),
        "platform": std::env::consts::OS,
        "agents": names,
        "scopes": call.client.scopes,
        "protocolVersions": rpc::VERSIONS,
        "events": {"names": super::events::NAMES, "delivery": if call.shared.webhooks_enabled() { vec!["poll", "push", "webhook"] } else { vec!["poll", "push"] }},
    }))
}

fn thread_launch_schema() -> Value {
    object(
        json!({
            "projectId": {"type": "string", "description": "The project to work in, from agent_project_list. Or give scratch."},
            "scratch": {"type": "boolean", "description": "true: a new folder of the thread's own, in no project."},
            "title": {"type": "string", "maxLength": MAX_TITLE_CHARS, "description": "The thread's title."},
            "message": {"type": "string", "maxLength": MAX_MESSAGE_CHARS, "description": "The first message for the agent. Without it the thread waits."},
            "agent": {"type": "string", "description": "An agent of agent_environment_read. Without it, the one this computer starts by default."},
            "clientRequestId": request_property(),
        }),
        &["title"],
    )
}

fn thread_launch(call: &Call, arguments: &Args) -> Result<Value, Fail> {
    let title = bounded(arguments, "title", MAX_TITLE_CHARS)?.ok_or_else(|| bad("`title` is required."))?.trim();
    let (project, scratch) = (opt_text(arguments, "projectId")?, opt_bool(arguments, "scratch")? == Some(true));
    let message = bounded(arguments, "message", MAX_MESSAGE_CHARS)?;
    let agent = opt_text(arguments, "agent")?;
    let key = request_key(call, arguments, &["launch"])?;
    match (project, scratch) {
        (Some(_), true) => return Err(bad("Give `projectId` or `scratch`, not both.")),
        (None, false) => return Err(Fail::tool("target_required", "Say where the thread works: `projectId` for a project of agent_project_list, or `scratch: true` for a folder of its own.")),
        _ => {}
    }
    // The gate refuses a folder that is no project and a command that is no agent's. Asking first says which it was.
    if let Some(project) = project
        && !projects(call)?.iter().any(|known| known["projectId"] == json!(project))
    {
        return Err(no_project());
    }
    let command = match agent {
        None => json!([]),
        Some(name) => {
            let agents = ask(call, "agents_on_path", json!({}))?;
            let found = agents.as_array().into_iter().flatten().find(|agent| agent["name"] == json!(name)).map(|agent| agent["command"].clone());
            found.ok_or_else(|| Fail::tool("provider_unavailable", "No agent of that name is installed on this computer. agent_environment_read names the ones that are."))?
        }
    };
    let started = ask(call, "start_session", json!({"command": command, "cwd": project.unwrap_or_default(), "requestId": key}))?;
    let id = started.as_str().ok_or_else(|| Fail::tool("orchestration_error", "This computer did not say which thread it started."))?;
    call.shared.launched(&call.client.id, &key, id);
    ask(call, "rename_session", json!({"id": id, "title": title}))?;
    let run = match message {
        Some(message) => {
            ask(call, "send_prompt", json!({"id": id, "text": message, "key": key}))?;
            Some(key)
        }
        None => None,
    };
    Ok(json!({"threadId": id, "projectId": project, "status": if run.is_some() { "running" } else { "idle" }, "runId": run}))
}

fn thread_send_schema() -> Value {
    object(
        json!({
            "threadId": thread_property(),
            "message": {"type": "string", "maxLength": MAX_MESSAGE_CHARS, "description": "What to tell the agent."},
            "mode": {"type": "string", "enum": ["auto", "queue", "steer"], "description": "auto: start a turn, or steer the one running. queue: after the turn that runs. steer: into the turn that runs."},
            "clientRequestId": request_property(),
        }),
        &["threadId", "message"],
    )
}

/// Sends `text` to a session: a new turn, into the running one, or after it.
fn deliver(call: &Call, id: &str, text: &str, attachments: Option<&[&str]>, mode: &str, key: String) -> Result<Value, Fail> {
    let act = |action: &str| ask(call, "session_action", json!({"id": id, "action": action, "text": text}));
    let (delivery, run) = match mode {
        "queue" => (act("queue").map(|_| "queued")?, None),
        "steer" => (act("steer").map(|_| "steered")?, None),
        _ => {
            let mut prompt = json!({"id": id, "text": text, "key": key});
            if let Some(attachments) = attachments {
                prompt["attachments"] = json!(attachments);
            }
            match rpc::gate(call.access, call.client, "send_prompt", prompt) {
                Ok(_) => ("started", Some(key)),
                // A turn runs: the message joins it, as it does when typed into the app.
                Err(refused) if refused.status == 409 && refused.code == "busy" && attachments.is_none() => (act("steer").map(|_| "steered")?, None),
                Err(refused) => return Err(refused.for_tool()),
            }
        }
    };
    Ok(json!({"threadId": id, "runId": run, "delivery": delivery, "status": "running"}))
}

fn thread_send(call: &Call, arguments: &Args) -> Result<Value, Fail> {
    let id = session(arguments, "threadId")?;
    let message = bounded(arguments, "message", MAX_MESSAGE_CHARS)?.ok_or_else(|| bad("`message` is required."))?;
    let mode = match opt_text(arguments, "mode")? {
        None => "auto",
        Some(mode @ ("auto" | "queue" | "steer")) => mode,
        Some(_) => return Err(bad("`mode` is auto, queue or steer.")),
    };
    let key = request_key(call, arguments, &["send", id])?;
    deliver(call, id, message, None, mode, key)
}

fn thread_interrupt(call: &Call, arguments: &Args) -> Result<Value, Fail> {
    let id = session(arguments, "threadId")?;
    let state = ask(call, "session_records", json!({"id": id, "after": NO_RECORDS}))?;
    if state["working"] != true {
        return Ok(json!({"threadId": id, "status": "no_active_run"}));
    }
    ask(call, "cancel_turn", json!({"id": id}))?;
    Ok(json!({"threadId": id, "status": "interrupt_requested"}))
}

fn thread_update_schema() -> Value {
    object(
        json!({"threadId": thread_property(), "action": {"type": "string", "enum": ["rename"]}, "title": {"type": "string", "maxLength": MAX_TITLE_CHARS, "description": "The new title."}}),
        &["threadId", "action", "title"],
    )
}

fn thread_update(call: &Call, arguments: &Args) -> Result<Value, Fail> {
    let id = session(arguments, "threadId")?;
    if text(arguments, "action")? != "rename" {
        return Err(bad("`action` is rename."));
    }
    let title = bounded(arguments, "title", MAX_TITLE_CHARS)?.ok_or_else(|| bad("`title` is required."))?.trim();
    ask(call, "rename_session", json!({"id": id, "title": title}))?;
    Ok(json!({"threadId": id, "title": title}))
}

const FILINGS: [&str; 10] = ["pin", "unpin", "settle", "unsettle", "snooze", "unsnooze", "archive", "unarchive", "mark_unread", "mark_read"];

fn thread_organize_schema() -> Value {
    object(json!({"threadId": thread_property(), "action": {"type": "string", "enum": FILINGS, "description": "Where to file the thread, or whether it shows as unread."}}), &["threadId", "action"])
}

fn thread_organize(call: &Call, arguments: &Args) -> Result<Value, Fail> {
    let id = session(arguments, "threadId")?;
    let action = text(arguments, "action")?;
    let filed = |section: Value, archived: bool| ask(call, "file_sessions", json!({"ids": [id], "section": section, "archived": archived}));
    match action {
        "pin" => filed(json!("pinned"), false)?,
        "unpin" | "unsettle" | "unsnooze" => filed(json!("active"), false)?,
        "settle" => filed(json!("settled"), false)?,
        "snooze" => filed(json!("snoozed"), false)?,
        "archive" => filed(Value::Null, true)?,
        "unarchive" => filed(Value::Null, false)?,
        "mark_unread" | "mark_read" => ask(call, "set_unread", json!({"ids": [id], "unread": action == "mark_unread"}))?,
        _ => return Err(bad(format!("`action` is one of: {}.", FILINGS.join(", ")))),
    };
    Ok(json!({"threadId": id, "action": action, "status": "done"}))
}

fn attachment_prepare_schema() -> Value {
    object(json!({"threadId": thread_property(), "name": {"type": "string", "maxLength": 255, "description": "The file's name, without a folder."}}), &["threadId", "name"])
}

fn attachment_prepare(call: &Call, arguments: &Args) -> Result<Value, Fail> {
    let id = session(arguments, "threadId")?;
    let name = text(arguments, "name")?;
    if name.is_empty() || name.len() > 255 || name.starts_with('.') || name.contains(['/', '\\', ':']) || name.chars().any(char::is_control) {
        return Err(bad("`name` is a plain file name: no folder, no colon, not hidden."));
    }
    // Nothing is uploaded here and the token is not repeated: the client sends the file itself, to the address
    // client access serves, where the same scope and the same session rules are checked.
    Ok(json!({
        "uploadUrl": format!("{}/client/v1/attachments", call.access.origin()),
        "method": "POST",
        "headers": {"X-Agent-Session": id, "X-Name-Base64": base64::engine::general_purpose::STANDARD.encode(name)},
        "authorization": "Send this client's own token as `Authorization: Bearer`, and the file's bytes as the body.",
        "maxBytes": UPLOAD_BYTES,
        "next": "The answer is {\"result\": path}. Give that path to agent_thread_send_attachments.",
    }))
}

fn send_attachments_schema() -> Value {
    object(
        json!({
            "threadId": thread_property(),
            "attachments": {"type": "array", "items": {"type": "string"}, "minItems": 1, "maxItems": MAX_ATTACHMENTS, "description": "The paths the uploads answered with."},
            "message": {"type": "string", "maxLength": MAX_MESSAGE_CHARS, "description": "What to tell the agent about them."},
            "clientRequestId": request_property(),
        }),
        &["threadId", "attachments"],
    )
}

fn send_attachments(call: &Call, arguments: &Args) -> Result<Value, Fail> {
    let id = session(arguments, "threadId")?;
    let refused = || bad(format!("`attachments` lists 1 to {MAX_ATTACHMENTS} paths the uploads answered with."));
    let listed = given(arguments, "attachments").and_then(Value::as_array).filter(|paths| (1..=MAX_ATTACHMENTS).contains(&paths.len())).ok_or_else(refused)?;
    let paths: Vec<&str> = listed.iter().map(|path| path.as_str().filter(|path| !path.is_empty() && path.len() <= 4096)).collect::<Option<_>>().ok_or_else(refused)?;
    let message = bounded(arguments, "message", MAX_MESSAGE_CHARS)?.unwrap_or_default();
    let key = request_key(call, arguments, &["send", id])?;
    deliver(call, id, message, Some(&paths), "auto", key)
}

fn project_create_schema() -> Value {
    object(json!({"workspaceRoot": {"type": "string", "description": "The folder on this computer, as a full path."}}), &["workspaceRoot"])
}

fn project_create(call: &Call, arguments: &Args) -> Result<Value, Fail> {
    let root = bounded(arguments, "workspaceRoot", 4096)?.ok_or_else(|| bad("`workspaceRoot` is required."))?;
    let added = ask(call, "add_project", json!({"path": root}))?;
    Ok(json!({"projectId": added.as_str().unwrap_or(root), "workspaceRoot": added.as_str().unwrap_or(root)}))
}

fn project_update_schema() -> Value {
    object(json!({"projectId": project_property(), "pinned": {"type": "boolean"}, "hidden": {"type": "boolean"}}), &["projectId"])
}

fn project_update(call: &Call, arguments: &Args) -> Result<Value, Fail> {
    let id = text(arguments, "projectId")?;
    let mut change = json!({"path": id});
    for key in ["pinned", "hidden"] {
        if let Some(value) = opt_bool(arguments, key)? {
            change[key] = json!(value);
        }
    }
    if change.as_object().is_some_and(|fields| fields.len() == 1) {
        return Err(bad("Say what to change: `pinned` or `hidden`."));
    }
    ask(call, "set_project", change)?;
    Ok(json!({"projectId": id, "status": "done"}))
}

fn project_delete(call: &Call, arguments: &Args) -> Result<Value, Fail> {
    let id = text(arguments, "projectId")?;
    ask(call, "remove_project", json!({"path": id}))?;
    Ok(json!({"projectId": id, "status": "removed"}))
}

fn project_clone_schema() -> Value {
    object(
        json!({"remoteUrl": {"type": "string", "description": "The repository's address."}, "destination": {"type": "string", "description": "The folder to clone into, as a full path."}}),
        &["remoteUrl", "destination"],
    )
}

fn project_clone(call: &Call, arguments: &Args) -> Result<Value, Fail> {
    let (remote, destination) =
        (bounded(arguments, "remoteUrl", 2048)?.ok_or_else(|| bad("`remoteUrl` is required."))?, bounded(arguments, "destination", 4096)?.ok_or_else(|| bad("`destination` is required."))?);
    let started = ask(call, "project_clone_start", json!({"remote_url": remote, "destination": destination}))?;
    Ok(json!({"destination": destination, "status": "started", "clone": started}))
}

fn widget_list(call: &Call, _: &Args) -> Result<Value, Fail> {
    ask(call, "widgets_list", json!({}))
}

/// The method checks the content again, a button that opens anything but a page included, and says whose widget it
/// is from the client the gate hands it. It is passed the title, the elements and the id, and nothing beside them.
fn widget_set(call: &Call, arguments: &Args) -> Result<Value, Fail> {
    let title = text(arguments, "title")?;
    if title.trim().is_empty() {
        return Err(bad("`title` is text, not only spaces."));
    }
    let Some(elements @ Value::Array(_)) = given(arguments, "elements") else {
        return Err(bad("`elements` is a list of the widget's elements."));
    };
    let mut widget = Args::new();
    if let Some(id) = bounded(arguments, "id", MAX_WIDGET_ID_CHARS)? {
        widget.insert("id".into(), json!(id));
    }
    widget.insert("title".into(), json!(title));
    widget.insert("elements".into(), elements.clone());
    ask(call, "widget_set", Value::Object(widget))
}

fn widget_delete(call: &Call, arguments: &Args) -> Result<Value, Fail> {
    let id = bounded(arguments, "id", MAX_WIDGET_ID_CHARS)?.ok_or_else(|| bad("`id` is required."))?;
    ask(call, "widget_delete", json!({"id": id}))
}

/// The words of `text` a search compares: lower case, without the plural's `s` and the words that say nothing.
fn words(text: &str) -> Vec<String> {
    const SILENT: [&str; 14] = ["a", "an", "the", "of", "to", "in", "on", "for", "and", "or", "with", "by", "its", "agent"];
    text.split(|c: char| !c.is_ascii_alphanumeric())
        .map(str::to_ascii_lowercase)
        .filter(|word| word.len() > 1 && !SILENT.contains(&word.as_str()))
        .map(|word| if word.len() > 3 && word.ends_with('s') && !word.ends_with("ss") { word[..word.len() - 1].to_string() } else { word })
        .collect()
}

/// `tool_search`: the tools this client may call that match `query`, best first, each with its schema.
fn search(call: &Call, query: &str) -> Result<Value, Fail> {
    if query.chars().count() > SEARCH_QUERY_CHARS {
        return Err(bad(format!("`query` holds up to {SEARCH_QUERY_CHARS} characters.")));
    }
    let asked = words(query);
    let mut candidates: Vec<(Shown, &str)> = TOOLS.iter().filter(|tool| call.client.allows(tool.scope) && offered(call.access, tool)).map(|tool| (Shown::of(tool), tool.words)).collect();
    if call.client.allows(FEEDBACK_SCOPE) {
        candidates.extend(feedback_shown(call.access).map(|shown| (shown, "feedback report bug problem")));
    }
    let mut scored: Vec<(usize, Shown)> = candidates
        .into_iter()
        .map(|(tool, more)| {
            let (name, close, far) = (words(&tool.name), words(&format!("{} {more}", tool.title)), words(&tool.description));
            let matched: usize = asked
                .iter()
                .map(|word| {
                    if name.contains(word) {
                        6
                    } else if close.contains(word) {
                        3
                    } else if far.contains(word) {
                        1
                    } else {
                        0
                    }
                })
                .sum();
            (matched + if query.trim() == tool.name { 1000 } else { 0 }, tool)
        })
        .filter(|(score, _)| *score > 0)
        .collect();
    // Stable: tools that match alike keep the order they are listed in.
    scored.sort_by(|(a, _), (b, _)| b.cmp(a));
    let mut found: Vec<Value> = Vec::new();
    for (_, tool) in scored.into_iter().take(SEARCH_RESULTS) {
        found.push(json!({"name": tool.name, "description": tool.description, "inputSchema": tool.schema}));
        if json!({"tools": found}).to_string().len() > SEARCH_BYTES {
            found.pop();
            break;
        }
    }
    Ok(json!({"tools": found}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tool_has_one_name_a_closed_schema_and_says_what_it_calls() {
        let mut names: Vec<&str> = TOOLS.iter().map(|tool| tool.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), TOOLS.len(), "no two tools share a name");
        for tool in TOOLS {
            let schema = (tool.schema)();
            assert!(tool.name.starts_with("agent_") && tool.name.len() <= 64 && tool.name.bytes().all(|byte| byte.is_ascii_lowercase() || byte == b'_'), "{}", tool.name);
            assert_eq!((schema["type"].as_str(), schema["additionalProperties"].as_bool()), (Some("object"), Some(false)), "{}", tool.name);
            for required in schema["required"].as_array().unwrap() {
                assert!(schema["properties"].get(required.as_str().unwrap()).is_some(), "{} requires {required}", tool.name);
            }
            // Negative: a tool that only reads asks for the permission to read and calls nothing that changes a session.
            if tool.read_only {
                assert!(tool.scope == Scope::Read && tool.acting.is_empty(), "{}", tool.name);
            }
            assert!(tool.scope == Scope::Read || tool.scope == Scope::Operate, "{}: no tool reads usage or files", tool.name);
            assert!(tool.acting.is_empty() || (tool.scope == Scope::Read && !tool.read_only), "{}: only a tool that reads has an acting half apart", tool.name);
        }
        assert!(!TOOLS.iter().any(|tool| tool.name == SEARCH || tool.name == PROXY));
    }

    #[test]
    fn the_tools_call_these_methods_of_the_table_and_no_other() {
        // What client access has to let a client of kind `agent` call for every tool here to be offered. A tool that
        // calls a new method changes this list, and with it what is asked of client access.
        assert_eq!(
            methods(),
            [
                "add_project",
                "agents_on_path",
                "answer",
                "cancel_turn",
                "file_sessions",
                "project_clone_start",
                "projects",
                "prompt_status",
                "remove_project",
                "rename_session",
                "search_sessions",
                "send_prompt",
                "session_action",
                "session_records",
                "set_option",
                "set_project",
                "set_unread",
                "sidebar",
                "start_session",
                "theme_read",
                "theme_set",
                "widget_delete",
                "widget_set",
                "widgets_list",
            ]
        );
        // Negative: nothing here approves an action, changes a permission mode's owner, reads a file or runs a command.
        for forbidden in ["approve", "decide", "set_mode", "read_file", "files", "usage", "terminal", "run", "exec", "shell", "forge", "git"] {
            assert!(!methods().iter().any(|method| method.contains(forbidden)), "{forbidden}");
        }
    }

    #[test]
    fn a_key_made_of_a_request_id_is_the_same_each_time_and_fits_the_gate() {
        let key = key_of("launch-2026-12-20/1 with spaces and żółć", &["launch"]);
        assert_eq!(key, key_of("launch-2026-12-20/1 with spaces and żółć", &["launch"]));
        assert!(key.len() == 44 && key.starts_with("mcp-") && key.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-'));
        // Negative: another request, another kind of request, and the same id for another thread are other keys.
        assert_ne!(key, key_of("launch-2026-12-20/2", &["launch"]));
        assert_ne!(key_of("a", &["launch"]), key_of("a", &["send", "s1"]));
        assert_ne!(key_of("a", &["send", "s1"]), key_of("a", &["send", "s2"]));
        assert_ne!(key_of("a\0send", &["s1"]), key_of("a", &["send", "s1x"]));
    }

    #[test]
    fn a_tool_call_is_shown_without_what_it_read_or_wrote() {
        let records = json!([
            {"seq": 1, "at": 5, "event": {"type": "tool_call", "id": "t1", "title": "Read .env", "kind": "read", "status": "pending", "input": {"path": "/secret/.env"}, "content": [{"text": "TOKEN=abc"}]}},
            {"seq": 2, "at": 6, "event": {"type": "usage", "used": 10, "size": 100}},
            {"seq": 3, "at": 7, "event": {"type": "tool_update", "id": "t1", "status": "completed", "output": {"text": "TOKEN=abc"}}},
            {"seq": 4, "at": 8, "event": {"type": "agent_text", "text": "Done"}},
            {"seq": 5, "at": 9, "event": {"type": "agent_text", "text": "."}},
            {"seq": 6, "at": 9, "event": {"type": "something_new", "text": "later"}},
        ]);
        let items = items_of(&records);
        assert_eq!(items.len(), 2);
        let call = shown(&items[0], 0, 100);
        assert_eq!(call, json!({"position": 1, "itemId": "1", "type": "tool_call", "at": 5, "title": "Read .env", "kind": "read", "status": "completed", "text": null, "textTruncated": false}));
        assert!(!call.to_string().contains("TOKEN") && !call.to_string().contains("/secret"));
        assert_eq!(shown(&items[1], 0, 100)["text"], "Done.");
        assert_eq!(
            (shown(&items[1], 0, 3)["text"].as_str(), shown(&items[1], 0, 3)["nextTextOffset"].as_u64(), shown(&items[1], 3, 3)["textTruncated"].as_bool()),
            (Some("Don"), Some(3), Some(false))
        );
        assert_eq!(words("List the Threads of a project's sessions"), ["list", "thread", "project", "session"]);
    }
}
