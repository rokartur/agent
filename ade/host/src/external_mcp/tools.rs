//! The tools an outside client gets. Each is one call, or a few, of client access's closed table, made as the client:
//! the gate checks the scope and the sessions named, and this module adds nothing the table lacks. A tool whose
//! method the table does not have is not offered, and three things a paired device may do are left out on purpose:
//! approving an agent's action, changing its permission mode, and sending a session command. What changes the
//! computer's projects or Agent's defaults is offered only to an app with full access (`Access::full`).
//!
//! The names are Agent's, as its own tools are named (`agent_thread_read`); a session is called a thread here because
//! that is the word the clients of T3 Code's tools already know.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use base64::Engine as _;
use serde_json::{Map, Value, json};

use super::access::Access;
use super::mcp_servers;
use super::rpc::{self, Fail};
use super::state::{Shared, ToolView, plain};
use super::tasks;
use crate::client_access::{Client, FULL, Scope, asks_first};
use crate::linked_hosts::access::is_command;
use crate::widgets::mcp as widgets;

pub(super) type Args = Map<String, Value>;

pub(super) const MAX_MESSAGE_CHARS: usize = 120_000;
pub(super) const MAX_TITLE_CHARS: usize = 200;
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
/// Characters of a waiting message in a list, and when it is read.
const QUEUE_LIST_CHARS: usize = 500;
const QUEUE_READ_CHARS: usize = 16_000;
const MAX_OPTIONS: usize = 16;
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
        &["sidebar", "prompt_status"],
        "sessions sidebar status find",
        thread_list_schema,
        thread_list,
    ),
    reads(
        "agent_thread_read",
        "Read a thread",
        "Read a thread's conversation, newest first: what was asked and what the agent answered. A message another thread sent has `createdBy: agent` and that thread's `senderThreadId`. `view: activity` also lists tool calls, thoughts and turns, by name and status only. Long text is cut; ask for the rest with itemId and textOffset.",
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
        acting: &["agents_on_path", "set_option", "switch_agent", "warm_session"],
        read_only: false,
        ..reads(
            "agent_thread_configure",
            "Read or set a thread's agent and options",
            "Read a thread's agent and the options it offers, such as its model, or set them. The agent changes only between turns. The permission mode is read only: its owner chooses it in Agent.",
            &["session_records"],
            "model effort settings options session provider switch",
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
    reads(
        "agent_project_read",
        "Read a project",
        "Read one project of this computer by its id, and how its clone stands while its repository is being fetched.",
        &["projects", "project_clones"],
        "folder repository workspace clone progress",
        project_read_schema,
        project_read,
    ),
    reads(
        "agent_worktree_list",
        "List a project's worktrees",
        "List the worktrees of a project's repository and the branches a new one can start from.",
        &["worktrees"],
        "git branch ref checkout",
        worktree_list_schema,
        worktree_list,
    ),
    Tool {
        acting: &["queue_edit", "queue_cancel", "queue_move", "queue_send"],
        read_only: false,
        destructive: true,
        ..reads(
            "agent_queue",
            "Manage a thread's queue",
            "The messages that wait for a thread's turn to end. list: in the order they go. read: one, up to 16,000 characters. edit: replace its text. cancel. reorder: before beforeRunId, or last without it. promote_to_steer: send it now, into the turn that runs. A change fails once the message has left the queue.",
            &["queue_list"],
            "queued waiting message steer cancel edit reorder session",
            queue_schema,
            queue,
        )
    },
    Tool {
        acting: &["fork_session"],
        read_only: false,
        ..reads(
            "agent_thread_transfer",
            "Fork a thread",
            "fork: copy a thread's conversation into a new thread with the same agent and folder; no turn runs yet. status: the threads this one was copied from and to.",
            &["session_relations"],
            "copy branch context session",
            thread_transfer_schema,
            thread_transfer,
        )
    },
    reads(
        "agent_environment_read",
        "Read this computer's setup",
        "Read what this computer offers: the agents installed, Agent's version and its defaults for new threads, the permissions this client holds and the events it can follow.",
        &["agents_on_path", "preferences_read"],
        "providers agents version capabilities scopes preferences",
        environment_read_schema,
        environment_read,
    ),
    operates(
        "agent_thread_launch",
        "Start a thread",
        "Start a new thread in a project, or in a scratch folder of its own, with a title and optionally a first message for its agent, its model and the worktree it works in. The same clientRequestId starts one thread and sends its message once, however often it is sent.",
        &["projects", "agents_on_path", "start_session", "prompt_status", "session_records", "warm_session", "set_option", "send_prompt"],
        "create new session start spawn",
        thread_launch_schema,
        thread_launch,
    ),
    operates(
        "agent_thread_send",
        "Send a message to a thread",
        "Send a message to a thread's agent. It starts a turn. If one is running it goes into that turn, or waits for it to end when the agent takes no message then; `mode: queue` always waits. The same clientRequestId is one message however often it is sent.",
        &["send_prompt", "session_action", "queue_add"],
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
    Tool {
        destructive: true,
        ..operates(
            "agent_thread_force_stop",
            "Force stop a thread's turn",
            "End a turn that ignored agent_thread_interrupt, with its agent's process. Only when the user asks to force a stop. Without runId it stops nothing and names the turn that runs; give that name to stop it. It works for an agent this computer runs for the thread alone; a thread of Agent CLI runs in a session server other windows may share, so there only agent_thread_interrupt stops a turn.",
            &["force_stop"],
            "kill hang stuck abort session",
            force_stop_schema,
            force_stop,
        )
    },
    operates("agent_thread_update", "Rename a thread", "Give a thread a new title.", &["rename_session"], "rename title session", thread_update_schema, thread_update),
    operates(
        "agent_thread_organize",
        "File a thread",
        "Pin, settle, snooze or archive a thread, undo any of those, or mark it unread. group puts it in a group of the sidebar and ungroup takes it out: reuse a group of agent_thread_list by its id, or give a new one a short topic name, an icon that fits the work and a color other groups do not use. A thread in another group needs ungroup first.",
        &["file_sessions", "set_unread"],
        "pin archive settle snooze unread section session group ungroup topic t3_thread_group",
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
    Tool {
        destructive: true,
        ..operates(
            "agent_attachment_discard",
            "Discard an uploaded file",
            "Delete a file this client uploaded and has not sent.",
            &["discard_attachment"],
            "file image upload attach delete remove",
            attachment_discard_schema,
            attachment_discard,
        )
    },
    operates(
        "agent_project_create",
        "Add a project",
        "Add a folder of this computer to Agent's projects, or with only a title make a new folder and Git repository for it.",
        &["add_project", "create_project"],
        "folder repository workspace new",
        project_create_schema,
        project_create,
    ),
    operates("agent_project_update", "Change a project", "Rename, pin or hide a project in Agent's list.", &["set_project"], "folder title rename pin hide", project_update_schema, project_update),
    Tool {
        destructive: true,
        ..operates(
            "agent_project_delete",
            "Remove a project",
            "Take a project off Agent's list. Its folder and its threads stay. One that has threads needs force.",
            &["remove_project"],
            "folder remove forget",
            project_delete_schema,
            project_delete,
        )
    },
    operates(
        "agent_project_clone",
        "Clone a repository",
        "Clone a repository into a folder of this computer and add it to Agent's projects. It answers at once; agent_project_read says how the clone stands.",
        &["project_clone_start"],
        "git repository checkout download",
        project_clone_schema,
        project_clone,
    ),
    operates(
        "agent_environment_preferences_update",
        "Change Agent's defaults",
        "Change Agent's defaults on this computer: where new threads work, where new worktrees start, background activity, and how commits and pull requests are written. What is left out stays.",
        &["preferences_set"],
        "settings worktree background commit writing style",
        preferences_schema,
        preferences_update,
    ),
    Tool {
        destructive: true,
        ..operates(
            "agent_schedule_task",
            "Schedule a task",
            tasks::SAVE,
            &["tasks", "task_save"],
            "schedule_task scheduled automation cron daily recurring remind later webhook pause resume",
            tasks::save_schema,
            tasks::save,
        )
    },
    reads("agent_list_scheduled_tasks", "List scheduled tasks", tasks::LIST, &["tasks"], "list_scheduled_tasks schedule automation cron next run webhook", tasks::list_schema, tasks::list),
    Tool {
        destructive: true,
        ..operates(
            "agent_delete_scheduled_task",
            "Delete a scheduled task",
            tasks::DELETE,
            &["task_delete"],
            "delete_scheduled_task schedule automation remove cancel",
            tasks::one_schema,
            tasks::delete,
        )
    },
    Tool {
        destructive: true,
        ..operates("agent_run_scheduled_task_now", "Run a scheduled task now", tasks::RUN, &["task_run"], "run_scheduled_task_now schedule automation start", tasks::run_schema, tasks::run)
    },
    reads(
        "agent_mcp_servers_read",
        "List MCP servers",
        "List this computer's MCP servers, or with `projectId` that project's own. A secret shows as `{ stored: true }`. `approved: false` marks a server of a project the person has to approve in Settings > Tools before it runs.",
        &["mcp_servers_read"],
        "t3_mcp_servers_read mcp server tools settings configuration",
        mcp_servers::read_schema,
        |call, args| ask(call, "mcp_servers_read", Value::Object(args.clone())),
    ),
    Tool {
        destructive: true,
        ..operates(
            "agent_mcp_server_update",
            "Change an MCP server",
            "Add, replace or remove (`server: null`) an MCP server, only when the person asks. Below full access the person is asked first. `command` (+ `args`, `cwd`, `env`) or `url` (+ `headers`, `oauth` for a client the person registered). A secret is `${ENV_VAR}`, `{ secretRef, prefix? }` with the file request_secret returned, or `{ stored: true }` to keep one where it was. What is left out is dropped. With `projectId`, that project's server; `{ enabled }` alone switches a server on or off there. New threads use the change.",
            &["mcp_server_update"],
            "t3_mcp_server_update mcp server add install remove configure settings tools",
            mcp_servers::update_schema,
            |call, args| {
                if !args.contains_key("server") {
                    return Err(bad("`server` is required; null removes the server."));
                }
                ask(call, "mcp_server_update", Value::Object(args.clone()))
            },
        )
    },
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

pub(super) fn object(properties: Value, required: &[&str]) -> Value {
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

/// Whether only an app with full access may call `tool`: it changes this computer's projects or Agent's defaults.
fn full(tool: &Tool) -> bool {
    tool.uses.iter().any(|method| FULL.contains(method))
}

/// Whether `client` is given `tool`: it holds the scope, its level reaches it, and client access has its methods.
fn given_to(access: &dyn Access, client: &Client, tool: &Tool) -> bool {
    client.allows(tool.scope) && offered(access, tool) && (!full(tool) || access.full(client))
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
    let mut shown: Vec<Shown> = TOOLS.iter().filter(|tool| given_to(access, client, tool)).map(Shown::of).collect();
    if client.allows(FEEDBACK_SCOPE) {
        shown.extend(feedback_shown(access));
    }
    shown
}

/// The tools an agent of this computer gets in its own thread, as MCP lists them. Its widgets it has already, and a
/// file goes up with a client's token, which a thread has none of.
pub fn for_threads() -> Vec<Value> {
    TOOLS.iter().filter(|tool| !["agent_widget_", "agent_attachment_", "agent_thread_send_attachments"].iter().any(|kept| tool.name.starts_with(kept))).map(|tool| Shown::of(tool).listed()).collect()
}

/// The tools as Settings lists them: what an outside client could get, by the permission it is paired with.
pub fn views(offers: &dyn Fn(&str) -> bool) -> Vec<ToolView> {
    TOOLS
        .iter()
        .map(|tool| ToolView {
            name: tool.name.into(),
            title: tool.title.into(),
            scope: tool.scope.name().into(),
            full: full(tool),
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
        "t3_mcp_servers_read" => "agent_mcp_servers_read",
        "t3_mcp_server_update" => "agent_mcp_server_update",
        "schedule_task" => "agent_schedule_task",
        "list_scheduled_tasks" => "agent_list_scheduled_tasks",
        "delete_scheduled_task" => "agent_delete_scheduled_task",
        "run_scheduled_task_now" => "agent_run_scheduled_task_now",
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
    if full(tool) && !call.access.full(call.client) && !tool.uses.iter().all(|method| asks_first(call.client, method)) {
        return Err(Fail::tool("capability_denied", "Only an app with Full access changes projects or Agent's defaults. The person at the computer can connect this app again with more access."));
    }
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

pub(super) fn bad(message: impl Into<String>) -> Fail {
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

pub(super) fn given<'a>(arguments: &'a Args, key: &str) -> Option<&'a Value> {
    arguments.get(key).filter(|value| !value.is_null())
}

pub(super) fn opt_text<'a>(arguments: &'a Args, key: &str) -> Result<Option<&'a str>, Fail> {
    match given(arguments, key) {
        None => Ok(None),
        Some(Value::String(text)) => Ok(Some(text)),
        Some(_) => Err(bad(format!("`{key}` is text."))),
    }
}

pub(super) fn text<'a>(arguments: &'a Args, key: &str) -> Result<&'a str, Fail> {
    opt_text(arguments, key)?.ok_or_else(|| bad(format!("`{key}` is required.")))
}

/// Text of 1 to `max` characters that is not only spaces.
pub(super) fn bounded<'a>(arguments: &'a Args, key: &str, max: usize) -> Result<Option<&'a str>, Fail> {
    match opt_text(arguments, key)? {
        Some(text) if text.trim().is_empty() || text.chars().count() > max => Err(bad(format!("`{key}` holds 1 to {max} characters."))),
        other => Ok(other),
    }
}

pub(super) fn opt_bool(arguments: &Args, key: &str) -> Result<Option<bool>, Fail> {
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

pub(super) fn ask(call: &Call, method: &str, params: Value) -> Result<Value, Fail> {
    rpc::gate(call.access, call.client, method, params).map_err(rpc::Refused::for_tool)
}

/// What a call that acts on a thread reads of it. For a client that may operate the app attaches to the session first,
/// so a turn or a question left open before the app started is there.
fn current(call: &Call, id: &str) -> Value {
    json!({"id": id, "current": call.client.allows(Scope::Operate)})
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The name a prompt or a new session goes to client access under. One made of the client's own request id is the
/// same each time, so the gate takes a repeat for the same request, and no other client's; without one it is new.
pub(super) fn request_key(call: &Call, arguments: &Args, parts: &[&str]) -> Result<String, Fail> {
    match bounded(arguments, "clientRequestId", MAX_REQUEST_CHARS)? {
        Some(request) => Ok(key_of(call.client, request, parts)),
        None => Ok(format!("mcp-{}", hex(&call.shared.random(20).map_err(|reason| Fail::tool("orchestration_error", reason))?))),
    }
}

fn key_of(client: &Client, request: &str, parts: &[&str]) -> String {
    let named = [client.id.as_str(), request].into_iter().chain(parts.iter().copied()).collect::<Vec<_>>().join("\0");
    format!("mcp-{}", &hex(ring::digest::digest(&ring::digest::SHA256, named.as_bytes()).as_ref())[..40])
}

fn thread_property() -> Value {
    json!({"type": "string", "description": "The thread's id, from agent_thread_list."})
}

pub(super) fn request_property() -> Value {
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

/// The sidebar's groups and who is in them. None while the user has groups off.
fn groups(call: &Call) -> Result<Option<Value>, Fail> {
    if !call.access.offers("thread_groups") {
        return Ok(None);
    }
    Ok(Some(ask(call, "thread_groups", json!({}))?).filter(|groups| groups["enabled"] == true))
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
        Some(request) => match ask(call, "prompt_status", json!({"key": key_of(call.client, request, &["launch"])}))?["session"].as_str() {
            Some(session) => Some(session.to_string()),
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
    let mut page: Vec<Value> = threads.into_iter().skip(cursor).take(limit).collect();
    let next = (cursor + page.len() < total).then_some(cursor + page.len());
    let Some(groups) = groups(call)? else { return Ok(json!({"projectId": project, "threads": page, "nextCursor": next, "total": total})) };
    for thread in &mut page {
        let named = thread["threadId"].as_str().map_or(&Value::Null, |id| &groups["threads"][id]);
        thread["group"] = groups["groups"].as_array().into_iter().flatten().find(|group| group["id"] == *named).cloned().unwrap_or_default();
    }
    Ok(json!({"projectId": project, "threads": page, "nextCursor": next, "total": total, "groups": groups["groups"]}))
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
                let text = said("text");
                let sender = crate::ipc::sender_of(&text);
                let mut more = json!({"createdBy": if sender.is_some() { "agent" } else { "user" }, "senderThreadId": sender.and_then(|(thread, _)| thread)});
                if !names.is_empty() {
                    more["attachments"] = json!(names);
                }
                items.push(whole("user", Some(sender.map_or(text.as_str(), |(_, message)| message).to_string()), more));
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
    let transcript = ask(call, "session_records", json!({"id": id, "saved": true}))?;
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
            "runId": {"type": "string", "description": "The runId agent_thread_send or agent_thread_launch returned: waits for that message's turn, and returns the `output` it was asked for."},
            "untilOutput": {"type": "boolean", "description": "With runId: also wait for the `output` the run was asked for, which a later turn may submit."},
            "timeoutMs": {"type": "integer", "minimum": 0, "maximum": WAIT_MAX_MS, "description": "How long to wait; 30000 unless given, 45000 at most."},
        }),
        &["threadId"],
    )
}

const NO_OUTPUT: &str = "The turn ended without the result it was asked for.";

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
                "turn_end" => {
                    self.stop = Some(event["stop_reason"].as_str().unwrap_or_default().to_string());
                    self.questions.clear();
                    self.approvals.clear();
                }
                _ => {}
            }
        }
    }

    /// `prompt` is what the gate says of the message waited for.
    fn result(&self, id: &str, run: Option<&str>, prompt: &Value, status: &str, timed_out: bool) -> Value {
        let mut result = json!({"threadId": id, "runId": run, "status": status, "timedOut": timed_out});
        if let Some(output) = prompt.get("output") {
            result["output"] = output.clone();
        } else if prompt["output_owed"].is_boolean() && status == "idle" {
            result["message"] = json!(NO_OUTPUT);
        }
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
    let until_output = opt_bool(arguments, "untilOutput")? == Some(true);
    if until_output && run.is_none() {
        return Err(bad("`untilOutput` needs the `runId` that was asked for a result."));
    }
    let timeout = opt_whole(arguments, "timeoutMs")?.unwrap_or(WAIT_DEFAULT_MS).min(WAIT_MAX_MS);
    if call.shared.waits.try_update(Ordering::SeqCst, Ordering::SeqCst, |waits| (waits < MAX_WAITS).then_some(waits + 1)).is_err() {
        return Err(Fail::tool("orchestration_error", "This computer already waits on as many threads as it does at once. Try again shortly, or follow events instead."));
    }
    let _waiting = Waiting(call.shared);
    let (started, mut seen) = (call.shared.now(), Seen::default());
    loop {
        let (mut running, mut status) = (false, Value::Null);
        if let Some(run) = run {
            status = ask(call, "prompt_status", json!({"key": run}))?;
            match status["state"].as_str() {
                // A later turn of the thread may still hand the result in.
                Some("done") if until_output && status["output_owed"] == true => {}
                Some("done") => {
                    seen.stop = status["stop_reason"].as_str().map(str::to_string);
                    return Ok(seen.result(id, Some(run), &status, "idle", false));
                }
                Some("failed") => {
                    let mut result = seen.result(id, Some(run), &status, "failed", false);
                    result["message"] = status["message"].clone();
                    return Ok(result);
                }
                Some("running") => running = true,
                // It stopped waiting for a turn: someone sends it on, or it stays.
                Some("queued") if status["held"] == true => {
                    let mut result = seen.result(id, Some(run), &status, "queued", false);
                    result["held"] = json!(true);
                    return Ok(result);
                }
                Some("queued") => running = true,
                // A prompt this computer no longer remembers: the session itself says how it stands.
                _ => {}
            }
        }
        let mut asked = current(call, id);
        if let Some(last) = seen.last {
            asked["after"] = json!(last);
        }
        let transcript = ask(call, "session_records", asked)?;
        seen.take(&transcript["records"]);
        let idle = !running && transcript["working"] != true;
        if idle && !(until_output && status["output_owed"] == true) {
            let state = if seen.stop.as_deref() == Some("aborted") { "failed" } else { "idle" };
            return Ok(seen.result(id, run, &status, state, false));
        }
        if call.shared.now().saturating_sub(started) >= timeout || call.shared.stopped() {
            let state = match seen.questions.is_empty() && seen.approvals.is_empty() {
                false => "needs_input",
                true if idle => "idle",
                true => "working",
            };
            return Ok(seen.result(id, run, &status, state, true));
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
            // Nobody listens for the answer to a question of a turn that is over.
            "turn_end" => open.clear(),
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
    let transcript = ask(call, "session_records", current(call, id))?;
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

/// Several options of an agent, each by its id with one of its choices.
fn options_property(description: &str) -> Value {
    json!({
        "type": "array",
        "maxItems": MAX_OPTIONS,
        "items": option_property("The option's id and one of its choices."),
        "description": description,
    })
}

fn option_property(description: &str) -> Value {
    json!({"type": "object", "additionalProperties": false, "properties": {"id": {"type": "string"}, "value": {"type": "string"}}, "required": ["id", "value"], "description": description})
}

fn thread_configure_schema() -> Value {
    object(
        json!({
            "threadId": thread_property(),
            "agent": {"type": "string", "description": "Another agent for the thread, from agent_environment_read. It reads the conversation so far. Refused while a turn runs."},
            "model": {"type": "string", "description": "The model to use: one of the choices of the option whose category is model."},
            "option": option_property("One option to set. Leave everything out to read the options."),
            "options": options_property("Several options to set, in order."),
        }),
        &["threadId"],
    )
}

/// What a call asks an agent to be set to: a model, and options by id.
#[derive(Default)]
struct Setup<'a> {
    model: Option<&'a str>,
    options: Vec<(&'a str, &'a str)>,
}

impl Setup<'_> {
    fn of(arguments: &Args) -> Result<Setup<'_>, Fail> {
        fn pair(option: &Value) -> Result<(&str, &str), Fail> {
            let read = |key: &str| option.get(key).and_then(Value::as_str);
            read("id").zip(read("value")).filter(|_| option.as_object().is_some_and(|fields| fields.len() == 2)).ok_or_else(|| bad("An option is its id and the value to set: {id, value}."))
        }
        let mut options = Vec::new();
        if let Some(option) = given(arguments, "option") {
            options.push(pair(option)?);
        }
        if let Some(several) = given(arguments, "options") {
            for option in several.as_array().filter(|several| several.len() <= MAX_OPTIONS).ok_or_else(|| bad(format!("`options` lists up to {MAX_OPTIONS} options.")))? {
                options.push(pair(option)?);
            }
        }
        if let Some((id, _)) = options.iter().enumerate().find(|(at, (id, _))| options[..*at].iter().any(|(known, _)| known == id)).map(|(_, option)| option) {
            return Err(bad(format!("The option `{}` is given more than once.", plain(id, 40))));
        }
        Ok(Setup { model: opt_text(arguments, "model")?, options })
    }

    fn is_empty(&self) -> bool {
        self.model.is_none() && self.options.is_empty()
    }
}

/// How long an agent that has just started, or just changed, is given to name the option asked for: two seconds.
const OPTION_TRIES: u32 = 40;
const OPTION_STEP: Duration = Duration::from_millis(50);

/// The latest options the thread's present agent reported; none before it ran.
fn options_of(transcript: &Value) -> Vec<Value> {
    transcript["records"]
        .as_array()
        .into_iter()
        .flatten()
        .rev()
        .take_while(|record| record["event"]["type"] != "handoff")
        .find(|record| record["event"]["type"] == "config")
        .and_then(|record| record["event"]["options"].as_array().cloned())
        .unwrap_or_default()
}

/// An option that is not the permission mode, which is its owner's to choose.
fn settable(option: &Value) -> bool {
    option["category"] != "mode" && option["via_mode"] != true
}

fn choices(option: &Value) -> Vec<&str> {
    option["choices"].as_array().into_iter().flatten().filter_map(|choice| choice["value"].as_str()).collect()
}

/// Sets what `setup` asks for. An agent names its options once it runs, and a model may bring options of its own, so
/// the model goes first and the options are read again after it. What a start or a change brought is on record a moment
/// later, so an option not there yet is looked for again; an agent that has been running offers what it offers.
fn set_up(call: &Call, id: &str, setup: &Setup) -> Result<Vec<Value>, Fail> {
    let mut wanted: Vec<(Option<&str>, &str)> = setup.model.map(|model| (None, model)).into_iter().collect();
    wanted.extend(setup.options.iter().map(|(option, value)| (Some(*option), *value)));
    let read = || Ok(options_of(&ask(call, "session_records", current(call, id))?));
    let mut options: Vec<Value> = read()?;
    let mut changed = options.is_empty();
    if changed {
        ask(call, "warm_session", json!({"id": id}))?;
        options = read()?;
    }
    let mut set = Vec::new();
    for (named, value) in wanted {
        let asked = |option: &&Value| named.map_or_else(|| option["category"] == "model", |named| option["id"] == json!(named));
        for _ in 0..if changed { OPTION_TRIES } else { 0 } {
            if options.iter().any(|option| asked(&option)) {
                break;
            }
            std::thread::sleep(OPTION_STEP);
            options = read()?;
        }
        let option = options.iter().find(asked).ok_or_else(|| {
            bad(match named {
                Some(named) => format!("This thread's agent offers no option `{}`. Read the options first.", plain(named, 40)),
                None => "This thread's agent offers no choice of a model.".into(),
            })
        })?;
        if !settable(option) {
            return Err(bad("The permission mode is its owner's to choose, in Agent. It is not set from outside."));
        }
        let known = choices(option);
        if !known.contains(&value) {
            let listed = known.iter().take(20).copied().collect::<Vec<_>>().join(", ");
            return Err(bad(format!("`{}` is not a value of `{}`. It takes: {listed}.", plain(value, 60), option["id"].as_str().unwrap_or_default())));
        }
        set.push(json!({"id": option["id"], "value": value}));
        if option["current"] == json!(value) {
            continue;
        }
        // Nothing is confirmed on the owner's behalf: what the app asks its user to confirm, it refuses here.
        ask(call, "set_option", json!({"id": id, "option": option, "value": value}))?;
        options = read()?;
        changed = true;
    }
    Ok(set)
}

/// The command line of an agent of this computer, by its name.
fn agent_command(call: &Call, name: &str) -> Result<Value, Fail> {
    let agents = ask(call, "agents_on_path", json!({}))?;
    let found = agents.as_array().into_iter().flatten().find(|agent| agent["name"].as_str().is_some_and(|known| known.eq_ignore_ascii_case(name))).map(|agent| agent["command"].clone());
    found.ok_or_else(|| Fail::tool("provider_unavailable", "No agent of that name is installed on this computer. agent_environment_read names the ones that are."))
}

/// The options of a thread whose agent has not run since Agent started: the agent is started to name them, as opening
/// the thread does. Without options, why there are none.
fn offered_options(call: &Call, id: &str) -> Result<(Vec<Value>, Option<String>), Fail> {
    if !call.client.allows(Scope::Operate) || needs(call, "warm_session").is_err() {
        return Ok((Vec::new(), Some("The thread's agent is not running, and this client may not start it. Open the thread in Agent to see its options.".into())));
    }
    if let Err(refused) = rpc::gate(call.access, call.client, "warm_session", json!({"id": id})) {
        return match refused.for_tool() {
            Fail::Tool { message, .. } => Ok((Vec::new(), Some(message))),
            other => Err(other),
        };
    }
    for _ in 0..OPTION_TRIES {
        let options = options_of(&ask(call, "session_records", current(call, id))?);
        if !options.is_empty() {
            return Ok((options, None));
        }
        std::thread::sleep(OPTION_STEP);
    }
    Ok((Vec::new(), Some("The thread's agent named no options.".into())))
}

fn thread_configure(call: &Call, arguments: &Args) -> Result<Value, Fail> {
    let id = session(arguments, "threadId")?;
    let (agent, setup) = (opt_text(arguments, "agent")?, Setup::of(arguments)?);
    if agent.is_some() || !setup.is_empty() {
        require(call.client, Scope::Operate)?;
        for method in ["agents_on_path", "set_option", "switch_agent", "warm_session"] {
            needs(call, method)?;
        }
    }
    let transcript = ask(call, "session_records", current(call, id))?;
    if agent.is_none() && setup.is_empty() {
        let (options, unavailable) = match options_of(&transcript) {
            none if none.is_empty() => offered_options(call, id)?,
            known => (known, None),
        };
        let described: Vec<Value> = options
            .iter()
            .map(|option| json!({"id": option["id"], "name": option["name"], "category": option["category"], "current": option["current"], "choices": choices(option), "settable": settable(option)}))
            .collect();
        let mut read = json!({"command": transcript["command"], "options": described});
        if let Some(reason) = unavailable {
            read["unavailable"] = json!(reason);
        }
        return Ok(read);
    }
    let mut fresh = false;
    if let Some(name) = agent {
        let command = agent_command(call, name)?;
        if command != transcript["command"] {
            if transcript["working"] == true {
                return Err(Fail::tool("thread_busy", "A turn is running in this thread. Its agent can be changed once the turn ends. Nothing was changed."));
            }
            ask(call, "switch_agent", json!({"id": id, "command": command}))?;
            fresh = true;
        }
    }
    if fresh && !setup.is_empty() {
        ask(call, "warm_session", json!({"id": id}))?;
    }
    let set = if setup.is_empty() { Vec::new() } else { set_up(call, id, &setup)? };
    Ok(json!({"threadId": id, "agent": agent, "options": set, "status": "requested"}))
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

pub(super) fn projects(call: &Call) -> Result<Vec<Value>, Fail> {
    let listed = ask(call, "projects", json!({}))?;
    Ok(listed
        .as_array()
        .into_iter()
        .flatten()
        .filter(|project| project["path"].is_string())
        .map(|project| json!({"projectId": project["path"], "title": project["name"], "workspaceRoot": project["path"]}))
        .collect())
}

pub(super) fn no_project() -> Fail {
    bad("No project of this computer has that `projectId`. agent_project_list names them.")
}

fn project_list(call: &Call, arguments: &Args) -> Result<Value, Fail> {
    let (limit, cursor) = (limit_of(arguments, LIST_DEFAULT)?, opt_whole(arguments, "cursor")?.unwrap_or(0) as usize);
    let all = projects(call)?;
    let page: Vec<Value> = all.iter().skip(cursor).take(limit).cloned().collect();
    let next = (cursor + page.len() < all.len()).then_some(cursor + page.len());
    Ok(json!({"projects": page, "nextCursor": next}))
}

/// A clone as a client reads it: how far it is, and why it failed.
fn clone_state(clone: &Value) -> Value {
    json!({"status": clone["phase"], "stage": clone["stage"], "percent": clone["percent"], "error": clone["error"], "remoteUrl": clone["remote_url"]})
}

fn project_read(call: &Call, arguments: &Args) -> Result<Value, Fail> {
    let id = text(arguments, "projectId")?;
    let mut project = projects(call)?.into_iter().find(|project| project["projectId"] == json!(id)).ok_or_else(no_project)?;
    let clones = ask(call, "project_clones", json!({}))?;
    if let Some(clone) = clones.as_array().into_iter().flatten().find(|clone| clone["path"] == json!(id)) {
        project["clone"] = clone_state(clone);
    }
    Ok(project)
}

fn worktree_list_schema() -> Value {
    object(
        json!({
            "projectId": project_property(),
            "query": {"type": "string", "description": "Only branches whose name has this text."},
            "limit": {"type": "integer", "minimum": 1, "maximum": PAGE_MAX, "description": "Branches to return; 50 unless given."},
        }),
        &["projectId"],
    )
}

fn worktree_list(call: &Call, arguments: &Args) -> Result<Value, Fail> {
    let (id, query, limit) = (text(arguments, "projectId")?, opt_text(arguments, "query")?.unwrap_or_default().to_lowercase(), limit_of(arguments, LIST_DEFAULT)?);
    if !projects(call)?.iter().any(|project| project["projectId"] == json!(id)) {
        return Err(no_project());
    }
    let found = ask(call, "worktrees", json!({"project": id}))?;
    let refs: Vec<&Value> = found["refs"].as_array().into_iter().flatten().filter(|branch| branch["name"].as_str().is_some_and(|name| name.to_lowercase().contains(&query))).collect();
    let worktrees: Vec<Value> = found["worktrees"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|tree| json!({"path": tree["path"], "branch": tree["branch"], "madeByAgent": tree["made_by_agent"], "changedFiles": tree["dirty"], "inUse": tree["in_use"], "missing": tree["prunable"]}))
        .collect();
    Ok(json!({
        "projectId": id,
        "repository": found["repository"],
        "unavailable": found["unavailable"],
        "defaultBaseRef": found["start_from"],
        "worktrees": worktrees,
        "refs": refs.iter().take(limit).collect::<Vec<_>>(),
        "totalRefs": refs.len(),
    }))
}

const PREFERENCES: [(&str, &str); 4] = [
    ("defaultThreadEnvMode", "default_thread_env_mode"),
    ("newWorktreesStartFromOrigin", "new_worktrees_start_from_origin"),
    ("backgroundActivity", "background_activity"),
    ("sourceControlWritingStyle", "writing_style"),
];

fn preferences_schema() -> Value {
    object(
        json!({
            "defaultThreadEnvMode": {"type": "string", "enum": ["local", "worktree"], "description": "Where a new thread works unless told: the project's folder, or a new worktree."},
            "newWorktreesStartFromOrigin": {"type": "boolean", "description": "New worktrees start from the remote's branch instead of the local one."},
            "backgroundActivity": {"type": "string", "enum": ["balanced", "performance", "battery-saver"]},
            "sourceControlWritingStyle": {"type": "string", "enum": ["repo_conventions", "conventional_commits"], "description": "How Agent writes commit messages and pull requests."},
        }),
        &[],
    )
}

fn preferences(read: &Value) -> Value {
    Value::Object(PREFERENCES.iter().map(|(name, key)| (name.to_string(), read[key].clone())).collect())
}

fn preferences_update(call: &Call, arguments: &Args) -> Result<Value, Fail> {
    let change: Args = PREFERENCES.iter().filter_map(|(name, key)| given(arguments, name).map(|value| (key.to_string(), value.clone()))).collect();
    if change.is_empty() {
        return Err(bad("Say what to change."));
    }
    Ok(preferences(&ask(call, "preferences_set", Value::Object(change))?))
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
        "access": call.client.level(),
        "preferences": preferences(&ask(call, "preferences_read", json!({}))?),
        "protocolVersions": rpc::VERSIONS,
        "events": {"names": super::events::NAMES, "delivery": if call.shared.webhooks_enabled() { vec!["poll", "push", "webhook"] } else { vec!["poll", "push"] }},
    }))
}

fn thread_launch_schema() -> Value {
    object(
        json!({
            "projectId": {"type": "string", "description": "The project to work in, from agent_project_list. Or give scratch."},
            "scratch": {"type": "boolean", "description": "true: a new folder of the thread's own, in no project."},
            "workspaceStrategy": {
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "type": {"type": "string", "enum": ["root", "existing_worktree", "create_worktree"]},
                    "worktreePath": {"type": "string", "description": "For existing_worktree: its folder, from agent_worktree_list."},
                    "baseRef": {"type": "string", "description": "For create_worktree: the branch it starts from; the project's default unless given."},
                },
                "required": ["type"],
                "description": "Where in the project the thread works: its folder, a worktree that is there, or a new one. Without it, as Agent's defaults say.",
            },
            "title": {"type": "string", "maxLength": MAX_TITLE_CHARS, "description": "The thread's title."},
            "message": {"type": "string", "maxLength": MAX_MESSAGE_CHARS, "description": "The first message for the agent. Without it the thread waits."},
            "outputSchema": {"type": "object", "description": "As in `agent_thread_send`. Needs `message`."},
            "agent": {"type": "string", "description": "An agent of agent_environment_read. Without it, the one this computer starts by default."},
            "model": {"type": "string", "description": "The model to use, by the value its agent gives it."},
            "options": options_property("Other options of the agent, such as its effort."),
            "clientRequestId": request_property(),
        }),
        &["title"],
    )
}

/// The JSON Schema of the result the turn of `message` returns. What the gate would refuse once the thread is there is
/// refused here, before it is.
fn output_schema<'a>(arguments: &'a Args, message: Option<&str>) -> Result<Option<&'a Value>, Fail> {
    let Some(schema) = given(arguments, "outputSchema") else { return Ok(None) };
    let message = message.ok_or_else(|| bad("`outputSchema` needs a `message` that asks for the result."))?;
    if is_command(message) {
        return Err(bad("A command cannot be asked for a result. Ask for it in a message."));
    }
    match ade_core::json_schema::problem(schema) {
        Some(problem) => Err(bad(problem)),
        None => Ok(Some(schema)),
    }
}

/// `workspaceStrategy` as the gate's `start_session` takes it.
fn workspace_of(arguments: &Args) -> Result<Option<Value>, Fail> {
    let Some(strategy) = given(arguments, "workspaceStrategy") else { return Ok(None) };
    let wrong = || bad("`workspaceStrategy` is {type: root}, {type: existing_worktree, worktreePath} or {type: create_worktree, baseRef}.");
    let fields = strategy.as_object().ok_or_else(wrong)?;
    let more: Vec<&str> = fields.iter().filter(|(key, value)| *key != "type" && !value.is_null()).map(|(key, _)| key.as_str()).collect();
    let (path, base) = (opt_text(fields, "worktreePath")?, opt_text(fields, "baseRef")?);
    match (opt_text(fields, "type")?, more.as_slice(), path, base) {
        (Some("root"), [], ..) => Ok(Some(json!({"mode": "root"}))),
        (Some("existing_worktree"), ["worktreePath"], Some(path), _) => Ok(Some(json!({"mode": "existing", "path": path}))),
        (Some("create_worktree"), [] | ["baseRef"], _, base) => Ok(Some(json!({"mode": "new", "start_from": base}))),
        _ => Err(wrong()),
    }
}

fn thread_launch(call: &Call, arguments: &Args) -> Result<Value, Fail> {
    let title = bounded(arguments, "title", MAX_TITLE_CHARS)?.ok_or_else(|| bad("`title` is required."))?.trim();
    let (project, scratch) = (opt_text(arguments, "projectId")?, opt_bool(arguments, "scratch")? == Some(true));
    let message = bounded(arguments, "message", MAX_MESSAGE_CHARS)?;
    let schema = output_schema(arguments, message)?;
    let (agent, setup, workspace) = (opt_text(arguments, "agent")?, Setup::of(arguments)?, workspace_of(arguments)?);
    let key = request_key(call, arguments, &["launch"])?;
    match (project, scratch) {
        (Some(_), true) => return Err(bad("Give `projectId` or `scratch`, not both.")),
        (None, false) => return Err(Fail::tool("target_required", "Say where the thread works: `projectId` for a project of agent_project_list, or `scratch: true` for a folder of its own.")),
        (None, true) if workspace.is_some() => return Err(bad("`workspaceStrategy` is a choice of a project: a scratch folder has no worktrees.")),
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
        Some(name) => agent_command(call, name)?,
    };
    let mut start = json!({"command": command, "cwd": project.unwrap_or_default(), "requestId": key, "title": title});
    if let Some(workspace) = workspace {
        start["workspace"] = workspace;
    }
    let started = ask(call, "start_session", start)?;
    let id = started.as_str().ok_or_else(|| Fail::tool("orchestration_error", "This computer did not say which thread it started."))?;
    let answer = |working: bool, run: Option<&String>| json!({"threadId": id, "projectId": project, "status": if working { "running" } else { "idle" }, "runId": run});
    // The same request again: the thread is there, and its message is not sent a second time. The message is known by
    // its name, also after Agent restarted; a session's records are not here before the app is attached to it.
    let sent = ask(call, "prompt_status", json!({"key": key}))?["state"].as_str().is_some_and(|state| !matches!(state, "unknown" | "started"));
    let transcript = ask(call, "session_records", json!({"id": id, "saved": true}))?;
    if sent || transcript["records"].as_array().into_iter().flatten().any(|record| record["event"]["type"] == "user") {
        return Ok(answer(transcript["working"] == true, message.is_some().then_some(&key)));
    }
    // From here on the thread is there whatever happens next, and the same request goes on where this one stopped.
    let there = |fail: Fail| match fail {
        Fail::Tool { code, message } => Fail::Tool { code, message: format!("{message} The thread {id} was started and has no message yet.") },
        other => other,
    };
    if !setup.is_empty() {
        set_up(call, id, &setup).map_err(there)?;
    }
    if let Some(message) = message {
        let mut prompt = json!({"id": id, "text": message, "key": key});
        if let Some(schema) = schema {
            prompt["outputSchema"] = schema.clone();
        }
        ask(call, "send_prompt", prompt).map_err(there)?;
        return Ok(answer(true, Some(&key)));
    }
    Ok(answer(false, None))
}

fn thread_send_schema() -> Value {
    object(
        json!({
            "threadId": thread_property(),
            "message": {"type": "string", "maxLength": MAX_MESSAGE_CHARS, "description": "What to tell the agent."},
            "mode": {"type": "string", "enum": ["auto", "queue", "steer"], "description": "auto: start a turn, or join the one running. queue: after the turn that runs. steer: into the turn that runs."},
            "outputSchema": {"type": "object", "description": "JSON Schema for a result the turn must return as data, read back as `output` from `agent_thread_wait`. Never steers."},
            "clientRequestId": request_property(),
        }),
        &["threadId", "message"],
    )
}

fn sent(id: &str, delivery: &str, status: &str, run: Option<&str>) -> Result<Value, Fail> {
    Ok(json!({"threadId": id, "runId": run, "delivery": delivery, "status": status}))
}

/// Sends `text` once no turn runs. The queue is the computer's own: the message goes when the turn ends, whether or not
/// anyone watches.
fn enqueue(call: &Call, id: &str, text: &str, schema: Option<&Value>, key: &str) -> Result<Value, Fail> {
    let mut entry = json!({"id": id, "message": key, "text": text});
    if let Some(schema) = schema {
        entry["outputSchema"] = schema.clone();
    }
    let queued = ask(call, "queue_add", entry)?;
    if queued["state"] == "queued" { sent(id, "queued", "queued", Some(key)) } else { sent(id, "started", "running", Some(key)) }
}

/// Sends `text` to a session: a new turn, into the running one, or after it.
fn deliver(call: &Call, id: &str, text: &str, attachments: Option<&[&str]>, mode: &str, key: String) -> Result<Value, Fail> {
    let steer = || rpc::gate(call.access, call.client, "session_action", json!({"id": id, "action": "steer", "text": text, "key": key}));
    match mode {
        "queue" => return enqueue(call, id, text, None, &key),
        "steer" => {
            steer().map_err(rpc::Refused::for_tool)?;
            return sent(id, "steered", "running", None);
        }
        _ => {}
    }
    let mut prompt = json!({"id": id, "text": text, "key": key});
    if let Some(attachments) = attachments {
        prompt["attachments"] = json!(attachments);
    }
    match rpc::gate(call.access, call.client, "send_prompt", prompt) {
        Ok(_) => sent(id, "started", "running", Some(&key)),
        // A turn runs: the message joins it, as it does when typed into the app. An agent that takes none while it
        // works gets it after the turn.
        Err(refused) if refused.status == 409 && refused.code == "busy" && attachments.is_none() => match steer() {
            Ok(_) => sent(id, "steered", "running", None),
            Err(refused) if refused.status == 409 => enqueue(call, id, text, None, &key),
            Err(refused) => Err(refused.for_tool()),
        },
        Err(refused) => Err(refused.for_tool()),
    }
}

fn queue_schema() -> Value {
    object(
        json!({
            "threadId": thread_property(),
            "action": {"type": "string", "enum": ["list", "read", "edit", "cancel", "reorder", "promote_to_steer"]},
            "queuedRunId": {"type": "string", "description": "The message: the runId agent_thread_send returned, or one the list names. For everything but list."},
            "text": {"type": "string", "maxLength": MAX_MESSAGE_CHARS, "description": "For edit: the new text."},
            "beforeRunId": {"type": "string", "description": "For reorder: the message it goes before. Without it, it goes last."},
            "cursor": {"type": "integer", "minimum": 0, "description": "For list: nextCursor of the page before."},
            "limit": {"type": "integer", "minimum": 1, "maximum": PAGE_MAX, "description": "For list: messages in a page; 20 unless given."},
        }),
        &["threadId", "action"],
    )
}

fn waiting(entry: &Value, chars: usize) -> Value {
    let text = entry["text"].as_str().unwrap_or_default();
    json!({"queuedRunId": entry["id"], "text": text.chars().take(chars).collect::<String>(), "truncated": text.chars().count() > chars, "held": entry["held"], "error": entry["error"]})
}

fn queue(call: &Call, arguments: &Args) -> Result<Value, Fail> {
    let (id, action) = (session(arguments, "threadId")?, text(arguments, "action")?);
    let method = match action {
        "list" | "read" => None,
        "edit" => Some("queue_edit"),
        "cancel" => Some("queue_cancel"),
        "reorder" => Some("queue_move"),
        "promote_to_steer" => Some("queue_send"),
        _ => return Err(bad("`action` is list, read, edit, cancel, reorder or promote_to_steer.")),
    };
    let Some(method) = method else {
        let entries = ask(call, "queue_list", json!({"id": id}))?.as_array().cloned().unwrap_or_default();
        if action == "read" {
            let wanted = text(arguments, "queuedRunId")?;
            let entry = entries.iter().find(|entry| entry["id"] == json!(wanted)).ok_or_else(|| Fail::tool("conflict", "That message is no longer in this thread's queue."))?;
            return Ok(waiting(entry, QUEUE_READ_CHARS));
        }
        let (limit, cursor) = (limit_of(arguments, READ_DEFAULT)?, opt_whole(arguments, "cursor")?.unwrap_or(0) as usize);
        let page: Vec<Value> = entries.iter().skip(cursor).take(limit).map(|entry| waiting(entry, QUEUE_LIST_CHARS)).collect();
        let next = (cursor + page.len() < entries.len()).then_some(cursor + page.len());
        return Ok(json!({"items": page, "nextCursor": next}));
    };
    require(call.client, Scope::Operate)?;
    needs(call, method)?;
    let message = text(arguments, "queuedRunId")?;
    let mut change = json!({"id": id, "message": message});
    match action {
        "edit" => change["text"] = json!(bounded(arguments, "text", MAX_MESSAGE_CHARS)?.ok_or_else(|| bad("`text` is the message's new text."))?),
        "reorder" => change["before"] = json!(opt_text(arguments, "beforeRunId")?),
        _ => {}
    }
    let answer = ask(call, method, change)?;
    let status = match action {
        "promote_to_steer" if answer["steered"] == true => "steered",
        "promote_to_steer" => "sent",
        _ => "done",
    };
    Ok(json!({"threadId": id, "queuedRunId": message, "action": action, "status": status}))
}

fn thread_transfer_schema() -> Value {
    object(
        json!({
            "threadId": thread_property(),
            "action": {"type": "string", "enum": ["fork", "status"]},
            "turns": {"type": "integer", "minimum": 1, "description": "For fork: copy only this many turns from the start; all of them unless given."},
            "title": {"type": "string", "maxLength": MAX_TITLE_CHARS, "description": "For fork: the new thread's title."},
        }),
        &["threadId", "action"],
    )
}

fn thread_transfer(call: &Call, arguments: &Args) -> Result<Value, Fail> {
    let (id, action) = (session(arguments, "threadId")?, text(arguments, "action")?);
    match action {
        "status" => {
            let related = ask(call, "session_relations", json!({"id": id}))?;
            let named = |thread: &Value, source: Value, target: Value| json!({"sourceThreadId": source, "targetThreadId": target, "kind": thread["kind"], "title": thread["title"], "archived": thread["archived"], "missing": thread["missing"]});
            let mut transfers: Vec<Value> = Some(&related["context"]).filter(|from| from["id"].is_string()).map(|from| named(from, from["id"].clone(), json!(id))).into_iter().collect();
            for list in ["forks", "side_chats"] {
                transfers.extend(related[list].as_array().into_iter().flatten().filter(|thread| thread["id"].is_string()).map(|thread| named(thread, json!(id), thread["id"].clone())));
            }
            Ok(json!({"transfers": transfers}))
        }
        "fork" => {
            require(call.client, Scope::Operate)?;
            needs(call, "fork_session")?;
            let turns = match opt_whole(arguments, "turns")? {
                Some(turns) => Some(u32::try_from(turns).ok().filter(|turns| *turns > 0).ok_or_else(|| bad("`turns` is 1 or more."))?),
                None => None,
            };
            let fork = ask(call, "fork_session", json!({"id": id, "turns": turns, "title": bounded(arguments, "title", MAX_TITLE_CHARS)?}))?;
            Ok(json!({"sourceThreadId": id, "targetThreadId": fork["id"], "title": fork["title"], "turns": fork["turns"], "worktreePath": fork["worktree"], "note": fork["note"], "status": "idle"}))
        }
        _ => Err(bad("`action` is fork or status.")),
    }
}

fn force_stop_schema() -> Value {
    object(json!({"threadId": thread_property(), "runId": {"type": "string", "maxLength": 128, "description": "The turn to stop, as a call without it names the one that runs."}}), &["threadId"])
}

fn force_stop(call: &Call, arguments: &Args) -> Result<Value, Fail> {
    let (id, run) = (session(arguments, "threadId")?, bounded(arguments, "runId", 128)?);
    let stopped = ask(call, "force_stop", json!({"id": id, "turn": run}))?;
    Ok(json!({"threadId": id, "runId": stopped["turn"], "status": if run.is_some() { "stopped" } else { "running" }}))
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
    if let Some(schema) = output_schema(arguments, Some(message))? {
        if mode == "steer" {
            return Err(bad("A message that asks for a result can't steer the current turn."));
        }
        return enqueue(call, id, message, Some(schema), &key);
    }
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

const FILINGS: [&str; 12] = ["pin", "unpin", "settle", "unsettle", "snooze", "unsnooze", "archive", "unarchive", "mark_unread", "mark_read", "group", "ungroup"];

fn thread_organize_schema() -> Value {
    object(
        json!({
            "threadId": thread_property(),
            "action": {"type": "string", "enum": FILINGS, "description": "Where to file the thread, or whether it shows as unread."},
            "group": {
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "id": {"type": "string", "maxLength": 64, "description": "A group of agent_thread_list."},
                    "name": {"type": "string", "maxLength": 80, "description": "Without an id: the group of this name, made when there is none. With one: its new name."},
                    "icon": {"type": "string", "description": "An emoji, one or two letters, or iconly:<name>, such as iconly:rocket, iconly:bot or iconly:flask-conical."},
                    "color": {"type": "string", "description": "A name such as blue, teal or amber, or #rrggbb."},
                },
                "description": "With group: the group to put the thread in.",
            },
        }),
        &["threadId", "action"],
    )
}

fn thread_organize(call: &Call, arguments: &Args) -> Result<Value, Fail> {
    let id = session(arguments, "threadId")?;
    let action = text(arguments, "action")?;
    let group = given(arguments, "group");
    if group.is_some() != (action == "group") {
        return Err(bad("`group` names the group by its `id` or `name`, and goes with the action group alone."));
    }
    if matches!(action, "group" | "ungroup") {
        needs(call, "group_session")?;
        let placed = ask(call, "group_session", json!({"id": id, "group": group}))?;
        return Ok(json!({"threadId": id, "action": action, "status": "done", "group": placed["group"]}));
    }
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

fn attachment_discard_schema() -> Value {
    object(json!({"attachment": {"type": "string", "description": "The path the upload answered with."}}), &["attachment"])
}

fn attachment_discard(call: &Call, arguments: &Args) -> Result<Value, Fail> {
    let path = bounded(arguments, "attachment", 4096)?.ok_or_else(|| bad("`attachment` is required."))?;
    ask(call, "discard_attachment", json!({"path": path}))?;
    Ok(json!({"attachment": path, "status": "discarded"}))
}

fn project_create_schema() -> Value {
    object(
        json!({
            "workspaceRoot": {"type": "string", "description": "The folder on this computer, as a full path. Without it a new one is made from the title."},
            "createWorkspaceRootIfMissing": {"type": "boolean", "description": "Make workspaceRoot when it is not there."},
            "title": {"type": "string", "maxLength": MAX_TITLE_CHARS, "description": "The project's title; the folder's name unless given."},
        }),
        &[],
    )
}

fn project_create(call: &Call, arguments: &Args) -> Result<Value, Fail> {
    let title = bounded(arguments, "title", MAX_TITLE_CHARS)?.map(str::trim);
    let create = opt_bool(arguments, "createWorkspaceRootIfMissing")? == Some(true);
    let Some(root) = bounded(arguments, "workspaceRoot", 4096)? else {
        let title = title.ok_or_else(|| bad("Give `workspaceRoot` for a folder that is there, or `title` for a new one."))?;
        let made = ask(call, "create_project", json!({"title": title}))?;
        return Ok(json!({"projectId": made["path"], "workspaceRoot": made["path"], "created": true, "commitError": made["commit_error"]}));
    };
    let added = ask(call, "add_project", json!({"path": root, "create": create, "title": title}))?;
    Ok(json!({"projectId": added["path"], "workspaceRoot": added["path"], "created": added["created"]}))
}

fn project_update_schema() -> Value {
    object(
        json!({"projectId": project_property(), "title": {"type": "string", "maxLength": MAX_TITLE_CHARS, "description": "The new title. The folder keeps its name."}, "pinned": {"type": "boolean"}, "hidden": {"type": "boolean"}}),
        &["projectId"],
    )
}

fn project_update(call: &Call, arguments: &Args) -> Result<Value, Fail> {
    let id = text(arguments, "projectId")?;
    let mut change = json!({"path": id});
    if let Some(title) = bounded(arguments, "title", MAX_TITLE_CHARS)? {
        change["title"] = json!(title.trim());
    }
    for key in ["pinned", "hidden"] {
        if let Some(value) = opt_bool(arguments, key)? {
            change[key] = json!(value);
        }
    }
    if change.as_object().is_some_and(|fields| fields.len() == 1) {
        return Err(bad("Say what to change: `title`, `pinned` or `hidden`."));
    }
    rpc::gate(call.access, call.client, "set_project", change).map_err(project_refused)?;
    Ok(json!({"projectId": id, "status": "done"}))
}

/// A refusal about a project: the gate's 404 is about its id, not about a thread's.
fn project_refused(refused: rpc::Refused) -> Fail {
    if refused.status == 404 && refused.code == "not_found" { no_project() } else { refused.for_tool() }
}

fn project_delete_schema() -> Value {
    object(json!({"projectId": project_property(), "force": {"type": "boolean", "description": "Also when it has threads. They stay."}}), &["projectId"])
}

fn project_delete(call: &Call, arguments: &Args) -> Result<Value, Fail> {
    let (id, force) = (text(arguments, "projectId")?, opt_bool(arguments, "force")? == Some(true));
    rpc::gate(call.access, call.client, "remove_project", json!({"path": id, "force": force})).map_err(project_refused)?;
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
    Ok(json!({"projectId": started["path"], "workspaceRoot": started["path"], "clone": clone_state(&started)}))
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
    let mut candidates: Vec<(Shown, &str)> = TOOLS.iter().filter(|tool| given_to(call.access, call.client, tool)).map(|tool| (Shown::of(tool), tool.words)).collect();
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
