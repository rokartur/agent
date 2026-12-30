//! What "Use Agent in another app (MCP)" says and offers, apart from how it draws it (`external-mcp-model.ts`): why the
//! wizard cannot run yet, the addresses an app can reach the endpoint under, what an app may be given, the apps with a
//! known way in, and the words for a sign-in that waits, a tool and a webhook subscription.
//!
//! The steps, the app list and their wording are adapted from T3 Code, apps/web/src/components/mcp/mcpApps.ts,
//! apps/web/src/components/mcp/UseInAnotherAppDialog.tsx and apps/web/src/components/auth/ConnectAgentSurface.tsx at
//! 3f4e5a218213c8885d9fe10f2c4478829385e5fc, without T3 Connect: Agent opens no tunnel, so an app reaches this
//! computer under its own address or one the owner routed to it.
//! Copyright (c) 2026 T3 Tools Inc. MIT license in ade/web/public/licenses/t3-code-MIT.txt.

use std::time::Duration;

use ade_host::client_access::{ClientAccessView, ClientView, ScopeOption};
use ade_host::external_mcp::{ExternalMcpView, LevelView, PendingView, SubscriptionView, ToolView};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};

use crate::ui::environments::client_access::{since, until};
use crate::ui::environments::linked::plural;

const READ: &str = "orchestration:read";
const OPERATE: &str = "orchestration:operate";
/// How long Approve stays unarmed after a sign-in is shown, so a page that pops up under a click is not approved.
pub const ARM_DELAY: Duration = Duration::from_millis(700);

/// Why the wizard cannot make an address or a code yet.
#[derive(Debug, PartialEq)]
pub enum Gate {
    Open,
    Closed { off: bool, title: &'static str, lines: Vec<String> },
}

pub fn gate(access: &ClientAccessView, mcp: &ExternalMcpView) -> Gate {
    let closed = |title, line: &str| Gate::Closed { off: false, title, lines: vec![line.into()] };
    if !mcp.problem.is_empty() {
        closed("Agent cannot use its MCP settings", &mcp.problem)
    } else if access.locked {
        closed("The client access settings cannot be used", &access.problem)
    } else if !access.enabled {
        let lines = vec![
            "An app reaches Agent through client access: a server on this computer only (127.0.0.1). It is off, so nothing listens.".into(),
            "Turning it on connects nothing. Each app still needs a code from you, or your approval in Agent.".into(),
        ];
        Gate::Closed { off: true, title: "Turn on client access first", lines }
    } else if !access.running {
        closed("Client access is not running", &access.problem)
    } else {
        Gate::Open
    }
}

/// An address an app can reach the endpoint under.
#[derive(Clone, Debug, PartialEq)]
pub struct Reach {
    /// The origin, as client access declares it; also what a code is made for.
    pub origin: String,
    /// The MCP URL an app is given.
    pub url: String,
    pub label: String,
    /// This computer's own address: only an app that runs here reaches it.
    pub local: bool,
    /// An app can sign in through it. Plain `http://` beyond this computer is refused by the endpoint.
    pub usable: bool,
    pub note: &'static str,
}

/// The endpoint's address under `origin`.
pub fn mcp_url(origin: &str) -> String {
    format!("{}/mcp", origin.trim_end_matches('/'))
}

/// The addresses the endpoint answers under: this computer's own first, then the ones the owner declared.
pub fn reaches(access: &ClientAccessView) -> Vec<Reach> {
    let own = (!access.local.is_empty()).then(|| Reach {
        origin: access.local.clone(),
        url: mcp_url(&access.local),
        label: format!("This computer only ({})", access.local),
        local: true,
        usable: true,
        note: "For an app that runs on this computer.",
    });
    let declared = access.addresses.iter().map(|address| Reach {
        origin: address.origin.clone(),
        url: mcp_url(&address.origin),
        label: address.origin.clone(),
        local: false,
        usable: address.https,
        note: if address.https { "For an app that can reach this address." } else { "Not encrypted, so an app cannot sign in through it. Route an https:// address instead." },
    });
    own.into_iter().chain(declared).collect()
}

/// The address the Connect step starts on: the first an app of this kind can use, else the first usable one.
pub fn starting_reach<'a>(list: &'a [Reach], app: Option<&McpApp>) -> Option<&'a Reach> {
    let usable = || list.iter().filter(|reach| reach.usable);
    let routed = app.filter(|app| app.cloud()).and_then(|_| usable().find(|reach| !reach.local));
    routed.or_else(|| usable().next())
}

/// What an app asked for, in the words of its permissions; empty when it named none this computer gives. The level is
/// the owner's to choose: a scope says which tools an app wants, never how far its threads may go.
pub fn asked_for(pending: &PendingView) -> &'static str {
    let asked = |scope: &str| pending.asked.iter().any(|asked| asked == scope);
    if asked(OPERATE) {
        "Read and act on threads"
    } else if asked(READ) {
        "Read threads"
    } else {
        ""
    }
}

/// How an app is handed the endpoint's address. Every link is https.
#[derive(Debug, PartialEq)]
pub enum Handoff {
    /// Opens the app's add form, which takes the address at the end of this link, with Agent filled in.
    Open(&'static str),
    /// Copies the URL, then opens the page it goes on.
    CopyUrl(&'static str),
    /// Copies a message for the app's chat, the URL between its two parts, then opens the app.
    CopyMessage { link: &'static str, message: (&'static str, &'static str) },
    /// Commands to run where the app runs; `{url}` is the address.
    Commands(&'static [&'static str]),
}

#[derive(Debug, PartialEq)]
pub struct McpApp {
    pub id: &'static str,
    pub name: &'static str,
    /// Its mark under `assets/brands`, when Agent has one.
    pub brand: Option<&'static str>,
    pub handoff: Handoff,
    /// "Set up another way", next to the URL.
    pub steps: &'static [&'static str],
    /// One line under the primary action.
    pub note: &'static str,
    pub docs: &'static str,
}

impl McpApp {
    /// A cloud app comes from the internet: it needs an `https://` address open to it. The others run where their
    /// commands are run.
    pub fn cloud(&self) -> bool {
        !matches!(self.handoff, Handoff::Commands(_))
    }

    pub fn commands(&self, url: &str) -> Vec<String> {
        match self.handoff {
            Handoff::Commands(commands) => commands.iter().map(|command| command.replace("{url}", url)).collect(),
            _ => Vec::new(),
        }
    }

    /// The message for the app's chat, for an app that takes one.
    pub fn message(&self, url: &str) -> Option<String> {
        match self.handoff {
            Handoff::CopyMessage { message: (before, after), .. } => Some(format!("{before}{url}{after}")),
            _ => None,
        }
    }
}

pub static APPS: [McpApp; 8] = [
    McpApp {
        id: "poke",
        name: "Poke",
        brand: None,
        handoff: Handoff::Open("https://poke.com/integrations/new?name=Agent&url="),
        steps: &["Open poke.com/integrations/new.", "Paste the URL and add the integration."],
        note: "",
        docs: "https://poke.com/docs/mcp-servers",
    },
    McpApp {
        id: "claude",
        name: "Claude",
        brand: Some("claude"),
        handoff: Handoff::Open("https://claude.ai/customize/connectors?modal=add-custom-connector&connectorName=Agent&connectorUrl="),
        steps: &["In Claude, open Customize, then Connectors.", "Choose Add custom connector and paste the URL.", "The Free plan allows one custom connector."],
        note: "",
        docs: "https://claude.com/docs/connectors/building/directory-vs-custom",
    },
    McpApp {
        id: "chatgpt",
        name: "ChatGPT",
        brand: Some("openai"),
        handoff: Handoff::CopyUrl("https://chatgpt.com/plugins"),
        steps: &["Open chatgpt.com/plugins on the web, then + and Add custom MCP server.", "Paste the URL. Choose OAuth.", "Create it as a plugin, then install it."],
        note: "",
        docs: "https://developers.openai.com/api/docs/guides/custom-mcp-server",
    },
    McpApp {
        id: "grok-bot",
        name: "Grok Bot",
        brand: Some("grok"),
        handoff: Handoff::CopyMessage { link: "https://x.ai/bot", message: ("Add the MCP server ", " and connect it.") },
        steps: &["Send this message to any of your Grok Bots."],
        note: "Shared with all your Grok Bots.",
        docs: "https://docs.x.ai/grok-bot/computer-and-apps",
    },
    McpApp {
        id: "muse",
        name: "Muse",
        brand: None,
        handoff: Handoff::CopyMessage { link: "https://muse.ai", message: ("Create a custom connector for the MCP server ", ".") },
        steps: &["Send this message to Muse."],
        note: "",
        docs: "https://www.meta.com/help/artificial-intelligence/1687253048996149/",
    },
    McpApp {
        id: "instinct",
        name: "Instinct",
        brand: None,
        handoff: Handoff::CopyMessage { link: "https://app.instinct.com", message: ("Connect the MCP server ", ".") },
        steps: &["In Instinct, open Settings, then MCP connections, if your account has it."],
        note: "",
        docs: "",
    },
    McpApp {
        id: "openclaw",
        name: "OpenClaw",
        brand: None,
        handoff: Handoff::Commands(&[
            // Its MCP commands refuse to write while the Gateway runs.
            "openclaw gateway stop",
            "openclaw mcp add agent --url {url} --transport streamable-http --auth oauth",
            "openclaw mcp login agent",
            "openclaw gateway start",
        ]),
        steps: &["Open the Control UI, then + and Plugins, and choose Add MCP server.", "Paste the URL, and choose Streamable HTTP and OAuth.", "Select Sign in for it under Settings → MCP."],
        note: "",
        docs: "https://docs.openclaw.ai/tools/mcp",
    },
    McpApp {
        id: "hermes-agent",
        name: "Hermes Agent",
        brand: None,
        // `add` signs in on its first connection, 30 s by default: too short to get a code.
        handoff: Handoff::Commands(&["hermes mcp add agent --url {url} --auth oauth --connect-timeout 315"]),
        steps: &["Add agent under mcp_servers in ~/.hermes/config.yaml, with the URL and auth: oauth.", "Run hermes mcp login agent."],
        note: "On a remote host, paste the final URL back when asked.",
        docs: "https://hermes-agent.nousresearch.com/docs/user-guide/features/mcp",
    },
];

/// The steps of "Something else…": the URL and general steps only.
pub const OTHER_STEPS: &[&str] = &["Add a remote MCP server with OAuth."];

/// The primary button for an app: its label, the https page it opens, and what it copies first.
#[derive(Clone, Debug, PartialEq)]
pub struct Action {
    pub label: String,
    pub link: String,
    pub copy: Option<String>,
}

/// None for an app set up with commands. It never copies a code.
pub fn handoff_action(app: &McpApp, url: &str) -> Option<Action> {
    // What `encodeURIComponent` leaves as it is.
    const COMPONENT: &AsciiSet = &NON_ALPHANUMERIC.remove(b'-').remove(b'_').remove(b'.').remove(b'!').remove(b'~').remove(b'*').remove(b'\'').remove(b'(').remove(b')');
    let name = app.name;
    match app.handoff {
        Handoff::Open(link) => Some(Action { label: format!("Open in {name}"), link: format!("{link}{}", utf8_percent_encode(url, COMPONENT)), copy: None }),
        Handoff::CopyUrl(link) => Some(Action { label: format!("Copy URL and open {name}"), link: link.into(), copy: Some(url.into()) }),
        Handoff::CopyMessage { link, .. } => Some(Action { label: format!("Copy message and open {name}"), link: link.into(), copy: app.message(url) }),
        Handoff::Commands(_) => None,
    }
}

/// Why `app` cannot be handed `reach`, in words for the owner; empty when it can.
pub fn reach_problem(app: Option<&McpApp>, reach: Option<&Reach>) -> String {
    let Some(reach) = reach else { return "No address an app can sign in through. Turn on client access, or add an https:// address.".into() };
    match app {
        _ if !reach.usable => reach.note.into(),
        Some(app) if app.cloud() && reach.local => format!(
            "{} runs in the cloud, so it cannot reach 127.0.0.1 on this computer. Route an https:// address it can reach to this computer, add it under “Reachable at”, and choose it here. Agent starts no tunnel for you.",
            app.name
        ),
        _ => String::new(),
    }
}

/// The time left until `expires` as `m:ss`; `0:00` once it is over.
pub fn clock(expires: u64, now: u64) -> String {
    let left = expires.saturating_sub(now) / 1000;
    format!("{}:{:02}", left / 60, left % 60)
}

/// What is said of the host a sign-in's access goes to.
pub fn goes_note(pending: &PendingView) -> &'static str {
    if pending.loopback { "on the computer whose browser opened the sign-in" } else { "· whoever runs it gets this access" }
}

/// When a sign-in stops waiting.
pub fn pending_line(pending: &PendingView, now: u64) -> String {
    format!("Asked {} · stops waiting {}", since(pending.created, now), until(pending.expires, now))
}

/// What the window says while sign-ins wait; empty when none does. An app's name is the app's own word for itself.
pub fn notice_line(pending: &[PendingView]) -> String {
    match pending {
        [] => String::new(),
        [one] => format!("“{}” asks to connect to Agent.", one.app),
        several => format!("{} apps ask to connect to Agent.", several.len()),
    }
}

/// The tools as the owner reads them: by the permission that gives them, in the order an app lists them.
pub fn tool_groups<'a>(mcp: &'a ExternalMcpView, options: &[ScopeOption]) -> Vec<(String, Vec<&'a ToolView>)> {
    let group = |scope: &String| {
        let title = options.iter().find(|option| option.scope.name() == scope).map_or_else(|| scope.clone(), |option| option.title.clone());
        (title, mcp.tools.iter().filter(|tool| tool.scope == *scope).collect::<Vec<_>>())
    };
    mcp.scopes.iter().map(group).filter(|(_, tools)| !tools.is_empty()).collect()
}

/// What is different about a tool on this computer; empty when an app gets all of it.
pub fn tool_note(tool: &ToolView) -> &'static str {
    match tool {
        ToolView { offered: false, .. } => "Not offered: this computer keeps it from outside apps",
        ToolView { limited: true, .. } => "Reads only: this computer keeps its action from outside apps",
        ToolView { full: true, .. } => "Full access only",
        _ => "",
    }
}

/// How many tools an app paired at `level` is offered.
pub fn tool_count(mcp: &ExternalMcpView, level: &LevelView) -> usize {
    mcp.tools.iter().filter(|tool| tool.offered && level.scopes.contains(&tool.scope) && (level.full || !tool.full)).count()
}

/// How a webhook subscription stands.
pub fn subscription_line(subscription: &SubscriptionView, now: u64) -> String {
    let delivered = if subscription.last_delivery > 0 { format!("last delivered {}", since(subscription.last_delivery, now)) } else { "nothing delivered yet".into() };
    let failed = match subscription.last_error.as_str() {
        "" => String::new(),
        error => {
            let why = match error {
                "http_4xx" => "the receiver refused it",
                "http_5xx" => "the receiver failed",
                "connection_refused" => "nothing answered at the address",
                "timeout" => "the receiver took too long",
                "tls_error" => "the receiver's certificate was not accepted",
                other => other,
            };
            format!(" · last try failed: {why}")
        }
    };
    format!("Ends {} unless the app renews it · {delivered}{failed}", until(subscription.expires, now))
}

/// What turning webhook delivery on or off does, for the dialog that asks first.
pub fn webhook_note(mcp: &ExternalMcpView, enable: bool) -> String {
    if enable {
        return format!(
            "Agent will send an event to an address a paired app names, the only connection it opens outwards for an app. It sends only to the receivers you list here, signed, and only that a thread finished, needs input or got its answer: never what was said. A subscription lasts {} minutes unless the app renews it.",
            mcp.webhooks.lease_minutes
        );
    }
    let ends = match mcp.webhooks.subscriptions.len() {
        0 => "No subscription is held now.".into(),
        1 => "1 subscription ends now.".into(),
        held => format!("{held} subscriptions end now."),
    };
    format!("Agent stops sending events to receivers. {ends} Apps can still poll or stream events over their own connection.")
}

/// The name of the client a subscription belongs to, as client access lists it.
pub fn subscription_owner(subscription: &SubscriptionView, access: &ClientAccessView) -> String {
    match access.clients.iter().find(|client| client.id == subscription.client) {
        Some(client) => [&client.label, &client.device].into_iter().find(|name| !name.is_empty()).cloned().unwrap_or("Unnamed app".into()),
        None => "A revoked app".into(),
    }
}

/// The apps paired through the endpoint, as client access lists them.
pub fn paired_apps(access: &ClientAccessView) -> impl Iterator<Item = &ClientView> {
    access.clients.iter().filter(|client| client.kind == "agent")
}

pub fn tools(count: usize) -> String {
    plural(count as u64, "tool")
}
