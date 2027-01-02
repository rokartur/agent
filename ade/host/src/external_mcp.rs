//! Agent for an outside app that speaks MCP (EXT-01, EXT-02, EXT-03, EXT-05 and EXT-06 in `plans/ade-t3-parity.md`),
//! without T3 Connect and without a tunnel: an MCP endpoint at `/mcp`, the OAuth sign-in a person approves, tools
//! made of client access's closed table, and milestone events by poll, stream or webhook.
//!
//! It has no listener of its own. Its addresses are routes of client access's listener (`client_access::mount`), so
//! it is off whenever client access is off, it is reached only under an address the owner declared, and an outside
//! app is a paired client like any other: the owner's one-time code decides its scopes, it shows in the owner's list,
//! and revoking it there ends it with the call. It pairs as kind `agent`, and calls only what client access lets
//! that kind call (`gate`). This is not the session socket of `agent serve` (ADR 0002), and nothing here runs a
//! command of the app or of a shell for the client.
//!
//! A token, a code and a sign-in cross only `https://`, or `http://127.0.0.1` on the computer itself (`routes`).
//! The one connection this module opens outwards is a webhook delivery, off until the owner turns it on and then
//! only to the origins the owner listed (`webhooks`). Its cryptography is `ring`'s: HMAC-SHA256 signs a client's
//! registration and a webhook delivery, SHA-256 checks PKCE, and the system's random numbers make every code and id.
//!
//! Everything but this file is written against `access::Access` and knows nothing of the app, so its rules are
//! tested without one (`tests`). This file is the part that knows the app: the state the window reads, the
//! commands the settings and the approval page call, and the wiring of the app's feedback tool.

mod access;
pub(crate) mod background;
mod events;
mod gate;
pub(crate) mod mcp_servers;
mod oauth;
mod page;
mod routes;
mod rpc;
mod state;
pub(crate) mod tasks;
#[cfg(test)]
mod tests;
mod tools;
pub mod webhooks;
pub(crate) mod worktree;

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::shell::{AppHandle, State};
use ade_core::store::Store;
use serde_json::Value;

pub use oauth::LevelView;
pub use state::{ExternalMcpView, PendingView, SubscriptionView, ToolView, WebhooksView};

use crate::client_access::{self, ClientAccess, PairingTicket};
use crate::diagnostics::{self, Diagnostics};
use crate::linked_hosts::Access as Level;

/// The window event that says the settings' view changed: a sign-in waits or is over, a subscription came or went.
pub const CHANGED: &str = "external-mcp";
/// How often a feed, an event stream and a webhook delivery look at the clock and at whether they should end.
const TICK: Duration = Duration::from_millis(250);
/// How often `agent_thread_wait` looks at its thread.
const WAIT_STEP: Duration = Duration::from_millis(400);

pub struct ExternalMcp {
    shared: Arc<state::Shared>,
}

impl ExternalMcp {
    /// Reads the settings under `root`, the app's own folder. Nothing is served and nothing is written.
    pub fn open(root: &Path) -> ExternalMcp {
        let options = state::Options {
            disk: state::Disk::new(ade_core::store::read_json::<Value>, ade_core::store::write_json),
            clock: Arc::new(ade_core::store::now_ms),
            transport: Arc::new(webhooks::Curl),
            tick: TICK,
            wait_step: WAIT_STEP,
        };
        ExternalMcp { shared: state::Shared::open(root, options) }
    }

    /// What Settings shows. Which tools an outside app is let to call is client access's to say: its table, the
    /// owner's settings and the policy, the same three that refuse the call itself.
    fn view(&self, app: &AppHandle) -> ExternalMcpView {
        self.shared.view_with(ade_core::store::now_ms(), &|method| client_access::offers_as(app, gate::KIND, method), &policy_limit(app))
    }
}

/// The managed policy's `max_mode`; empty for none.
fn policy_limit(app: &AppHandle) -> String {
    app.state::<Mutex<Store>>().lock().unwrap().policy.max_mode.clone()
}

/// A code for `level`, unless the policy keeps this computer's sessions tighter than it.
fn code_for(app: &AppHandle, label: &str, level: Level, address: Option<String>) -> Result<PairingTicket, String> {
    if !oauth::levels(&policy_limit(app)).iter().any(|offered| offered.level == level) {
        return Err(format!("The managed policy of this computer does not allow {}. Choose a level below it. Nothing was made.", level.title()));
    }
    client_access::pair_app(app, label, level, address)
}

/// The app's own feedback tool for an outside client, when the app's diagnostics run. The call is diagnostics' own:
/// it refuses a private session and feedback that is off, and decides what becomes of a report.
fn feedback(app: &AppHandle) -> Option<gate::Feedback> {
    app.try_state::<Diagnostics>()?;
    let app = app.clone();
    Some(gate::Feedback {
        tool: access::AppTool { name: diagnostics::feedback::TOOL.into(), description: diagnostics::feedback::TOOL_DESCRIPTION.into(), schema: diagnostics::feedback::tool_schema() },
        send: Box::new(move |session, arguments, tools| {
            let Some(running) = app.try_state::<Diagnostics>() else { return Err("Agent's diagnostics are not running, so it takes no feedback now.".to_string()) };
            running.feedback_tool(&app, &diagnostics::ToolCall { session, id: None, arguments, tools })
        }),
    })
}

/// Puts this module's addresses under client access's listener. Called once, at setup, after client access started
/// and the app's diagnostics were made. Nothing is opened: without client access turned on, nothing answers.
pub fn start(app: &AppHandle) {
    let Some(state) = app.try_state::<ExternalMcp>() else { return };
    let window = app.clone();
    state.shared.on_change(move || {
        let _ = window.emit(CHANGED, ());
    });
    client_access::mount(app, Arc::new(gate::Mounted::new(state.shared.clone(), feedback(app))));
}

/// Calls a tool as this computer's own command line, which works with client access off: `{"result"}`, or `{"error"}`
/// with the tool's own code and words.
pub fn owner_tool(app: &AppHandle, name: &str, arguments: &Value) -> Result<Value, String> {
    let shared = app.try_state::<ExternalMcp>().ok_or("Agent is still starting. Try again shortly.")?.shared.clone();
    client_access::as_owner(app, |gate, client| gate::owner_call(&shared, gate, client, name, arguments))
}

pub use tools::for_threads as thread_tools;

/// Calls one of `thread_tools` as the thread `session`, within the mode that thread runs in.
pub fn thread_tool(app: &AppHandle, session: &str, name: &str, arguments: &Value) -> Result<Value, String> {
    let shared = app.try_state::<ExternalMcp>().ok_or("Agent is still starting. Try again shortly.")?.shared.clone();
    let mut answer = client_access::as_thread(app, session, |gate, client| gate::owner_call(&shared, gate, client, name, arguments))??;
    match answer["error"]["message"].as_str() {
        Some(message) => Err(message.to_string()),
        None => Ok(answer["result"].take()),
    }
}

/// Ends the feeds, the event streams and the webhook deliveries as the app quits.
pub fn stop(app: &AppHandle) {
    if let Some(state) = app.try_state::<ExternalMcp>() {
        state.shared.stop();
    }
}

#[tauri::command]
pub async fn external_mcp_view(app: AppHandle, state: State<'_, ExternalMcp>) -> Result<ExternalMcpView, String> {
    Ok(state.view(&app))
}

/// Makes a one-time pairing code for an outside app at `level`, for the person to type on the sign-in page. It is
/// a code of kind `agent`: a code made for a device does not sign an app in, and this one pairs no device.
#[tauri::command]
pub async fn external_mcp_pair(app: AppHandle, label: String, level: Level, address: Option<String>) -> Result<PairingTicket, String> {
    code_for(&app, &label, level, address)
}

/// The owner approves sign-in `request` in Agent's own window, with the `level` they chose. A pairing code is made
/// for exactly this and kept here; nothing is paired until the browser that asked comes back for it.
#[tauri::command]
pub async fn external_mcp_approve(app: AppHandle, state: State<'_, ExternalMcp>, request: String, level: Level) -> Result<ExternalMcpView, String> {
    let now = ade_core::store::now_ms();
    let Some(pending) = state.shared.pending(now).into_iter().find(|pending| pending.id == request) else {
        return Err("This sign-in is over or has expired. Start it again in the app that asked. Nothing was approved.".into());
    };
    let ticket = code_for(&app, &pending.app, level, None)?;
    if let Err(reason) = state.shared.approve(&request, &ticket.code, now) {
        // The sign-in ended meanwhile: the code made for it does not stay behind.
        let _ = client_access::client_access_cancel_pairing(app.clone(), app.state::<ClientAccess>(), ticket.id).await;
        return Err(reason);
    }
    Ok(state.view(&app))
}

/// The owner refuses sign-in `request`. The browser that asked is sent back to the app with the refusal.
#[tauri::command]
pub async fn external_mcp_deny(app: AppHandle, state: State<'_, ExternalMcp>, request: String) -> Result<ExternalMcpView, String> {
    state.shared.deny(&request, ade_core::store::now_ms())?;
    Ok(state.view(&app))
}

/// Turns webhook delivery on or off. Off ends every subscription with this call.
#[tauri::command]
pub async fn external_mcp_set_webhooks(app: AppHandle, state: State<'_, ExternalMcp>, enabled: bool) -> Result<ExternalMcpView, String> {
    state.shared.set_webhooks(enabled)?;
    Ok(state.view(&app))
}

/// Lets a subscription deliver to the origin of `url`: `https://` anywhere, or `http://` on this computer.
#[tauri::command]
pub async fn external_mcp_allow_webhook_origin(app: AppHandle, state: State<'_, ExternalMcp>, url: String) -> Result<ExternalMcpView, String> {
    state.shared.allow_webhook_origin(&url)?;
    Ok(state.view(&app))
}

/// Takes an origin off the list: its subscriptions end with this call.
#[tauri::command]
pub async fn external_mcp_forget_webhook_origin(app: AppHandle, state: State<'_, ExternalMcp>, url: String) -> Result<ExternalMcpView, String> {
    state.shared.forget_webhook_origin(&url)?;
    Ok(state.view(&app))
}

/// Ends one webhook subscription.
#[tauri::command]
pub async fn external_mcp_end_subscription(app: AppHandle, state: State<'_, ExternalMcp>, id: String) -> Result<ExternalMcpView, String> {
    state.shared.end_subscription(&id)?;
    Ok(state.view(&app))
}
