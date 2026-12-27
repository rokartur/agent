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

/// Its made-up computers are what the pieces draw too.
#[cfg(any(test, feature = "driver"))]
#[cfg_attr(not(test), allow(dead_code, unused_imports))]
pub mod tests {
    use ade_host::client_access::AddressView;
    use ade_host::external_mcp::WebhooksView;
    use ade_host::linked_hosts::Access;

    use super::*;
    use crate::ui::environments::client_access::tests::{MINUTE, NOW, access, device, scopes};

    const LOCAL: &str = "http://127.0.0.1:41234";
    const ROUTED: &str = "https://studio.example.ts.net";
    const PLAIN: &str = "http://studio.example.lan:41234";
    /// Ids with the shape of a sign-in's, 22 characters of base64url, that no computer made.
    pub const REQUEST: &str = "test-request-0000-aaaa";

    pub fn tool(name: &str, title: &str, scope: &str) -> ToolView {
        ToolView { name: name.into(), title: title.into(), scope: scope.into(), full: false, read_only: scope == READ, offered: true, limited: false }
    }

    pub fn pending() -> PendingView {
        PendingView {
            id: REQUEST.into(),
            app: "Example Assistant".into(),
            redirect: "127.0.0.1:53111".into(),
            loopback: true,
            asked: vec![READ.into(), OPERATE.into()],
            created: NOW - MINUTE,
            expires: NOW + 9 * MINUTE,
        }
    }

    pub fn subscription() -> SubscriptionView {
        SubscriptionView {
            id: "s1".into(),
            client: "c9".into(),
            event: "thread.run_settled".into(),
            url: "https://hooks.example.com/agent".into(),
            expires: NOW + 40 * MINUTE,
            last_delivery: 0,
            last_error: String::new(),
        }
    }

    /// The endpoint with six of its tools and the five levels, nothing waiting and webhooks off.
    pub fn mcp() -> ExternalMcpView {
        let level = |level, title: &str, scopes: &[&str]| LevelView {
            level,
            title: title.into(),
            description: format!("What {title} lets an app do."),
            scopes: scopes.iter().map(|scope| scope.to_string()).collect(),
            full: level == Access::Full,
        };
        let both = [READ, OPERATE];
        ExternalMcpView {
            webhooks: WebhooksView { lease_minutes: 60, ..WebhooksView::default() },
            tools: vec![
                tool("agent_thread_list", "List threads", READ),
                tool("agent_thread_read", "Read a thread", READ),
                tool("agent_pending_request", "Answer an agent's question", READ),
                tool("agent_thread_launch", "Start a thread", OPERATE),
                tool("agent_thread_send", "Send a message to a thread", OPERATE),
                ToolView { full: true, ..tool("agent_project_create", "Add a project", OPERATE) },
            ],
            scopes: both.map(String::from).to_vec(),
            levels: vec![
                level(Access::ReadOnly, "Read only", &[READ]),
                level(Access::Ask, "Supervised", &both),
                level(Access::AcceptEdits, "Auto-accept edits", &both),
                level(Access::Auto, "Auto", &both),
                level(Access::Full, "Full access", &both),
            ],
            events: ["thread.run_settled", "thread.needs_input", "thread.input_resolved"].map(String::from).to_vec(),
            pending_minutes: 10,
            now: NOW,
            ..ExternalMcpView::default()
        }
    }

    fn app(id: &str) -> &'static McpApp {
        APPS.iter().find(|app| app.id == id).unwrap()
    }

    fn at(origin: &str, https: bool) -> ClientAccessView {
        ClientAccessView { addresses: vec![AddressView { origin: origin.into(), https }], ..access() }
    }

    #[test]
    fn the_gate_is_open_only_while_client_access_runs_and_the_settings_can_be_used() {
        assert_eq!(gate(&access(), &mcp()), Gate::Open);
        let Gate::Closed { off, title, lines } = gate(&ClientAccessView { enabled: false, running: false, ..access() }, &mcp()) else { panic!("open") };
        assert!(off && title == "Turn on client access first" && lines[1].contains("Turning it on connects nothing"));
        let stopped = ClientAccessView { running: false, problem: "Port 41234 is taken.".into(), ..access() };
        assert_eq!(gate(&stopped, &mcp()), Gate::Closed { off: false, title: "Client access is not running", lines: vec!["Port 41234 is taken.".into()] });
        let locked = ClientAccessView { locked: true, problem: "from a newer Agent".into(), ..access() };
        assert_eq!(gate(&locked, &mcp()), Gate::Closed { off: false, title: "The client access settings cannot be used", lines: vec!["from a newer Agent".into()] });
        let own = ExternalMcpView { problem: "external-mcp.json cannot be read.".into(), ..mcp() };
        assert_eq!(gate(&locked, &own), Gate::Closed { off: false, title: "Agent cannot use its MCP settings", lines: vec!["external-mcp.json cannot be read.".into()] });
    }

    #[test]
    fn this_computers_own_address_comes_first_and_a_plain_one_beyond_it_cannot_be_used() {
        assert_eq!([mcp_url(LOCAL), mcp_url(&format!("{ROUTED}/"))], [format!("{LOCAL}/mcp"), format!("{ROUTED}/mcp")]);
        let list = reaches(&at(ROUTED, true));
        assert_eq!(
            list.iter().map(|reach| (reach.url.as_str(), reach.local, reach.usable)).collect::<Vec<_>>(),
            [("http://127.0.0.1:41234/mcp", true, true), ("https://studio.example.ts.net/mcp", false, true)]
        );
        let plain = &reaches(&at(PLAIN, false))[1];
        assert!(!plain.usable && plain.note.contains("Not encrypted"));
        assert!(reaches(&ClientAccessView { local: String::new(), ..access() }).is_empty());
    }

    #[test]
    fn an_app_starts_on_an_address_it_can_use() {
        let list = reaches(&at(ROUTED, true));
        let start = |list: &[Reach], id: Option<&str>| starting_reach(list, id.map(app)).map(|reach| reach.origin.clone());
        assert_eq!([start(&list, Some("openclaw")), start(&list, None), start(&list, Some("claude"))], [Some(LOCAL.into()), Some(LOCAL.into()), Some(ROUTED.into())]);
        let own = reaches(&access());
        assert!(reach_problem(Some(app("claude")), starting_reach(&own, Some(app("claude")))).contains("Claude runs in the cloud"));
        let plain = reaches(&ClientAccessView { local: String::new(), ..at(PLAIN, false) });
        assert_eq!([start(&plain, Some("claude")), start(&plain, None)], [None, None]);
        assert_eq!(start(&reaches(&at(PLAIN, false)), Some("claude")), Some(LOCAL.into()));
    }

    #[test]
    fn it_says_why_an_app_cannot_be_handed_an_address() {
        let (list, plain) = (reaches(&at(ROUTED, true)), reaches(&at(PLAIN, false)));
        assert!(reach_problem(Some(app("claude")), None).contains("No address an app can sign in through"));
        assert!(reach_problem(Some(app("claude")), plain.get(1)).contains("Not encrypted"));
        let cloud = reach_problem(Some(app("chatgpt")), list.first());
        assert!(cloud.contains("ChatGPT runs in the cloud, so it cannot reach 127.0.0.1") && cloud.contains("Agent starts no tunnel for you."));
        assert_eq!([reach_problem(Some(app("chatgpt")), list.get(1)), reach_problem(Some(app("hermes-agent")), list.first()), reach_problem(None, list.first())], ["", "", ""]);
    }

    #[test]
    fn every_page_an_app_is_opened_on_is_https_and_carries_no_code() {
        let url = format!("{ROUTED}/mcp");
        for (at, app) in APPS.iter().enumerate() {
            assert!(!app.steps.is_empty() && !APPS[..at].iter().any(|other| other.id == app.id), "{}", app.id);
            let action = handoff_action(app, &url);
            assert_eq!(action.is_none(), !app.cloud(), "{}", app.id);
            assert!(action.as_ref().is_none_or(|action| action.link.starts_with("https://")) && (app.docs.is_empty() || app.docs.starts_with("https://")), "{}", app.id);
            let handed = format!("{action:?}{:?}", app.commands(&url)).to_lowercase();
            assert!(!["code=", "token", "secret", "password", "bearer"].iter().any(|word| handed.contains(word)), "{handed}");
        }
        assert_eq!(APPS.iter().filter(|app| !app.cloud()).map(|app| app.id).collect::<Vec<_>>(), ["openclaw", "hermes-agent"]);
    }

    #[test]
    fn an_app_is_handed_the_address_in_its_own_way() {
        let url = format!("{ROUTED}/mcp");
        let action = |id| handoff_action(app(id), &url).unwrap();
        let claude = action("claude");
        assert_eq!((claude.label.as_str(), claude.copy), ("Open in Claude", None));
        assert!(claude.link.ends_with("&connectorName=Agent&connectorUrl=https%3A%2F%2Fstudio.example.ts.net%2Fmcp"));
        assert_eq!(action("poke").link, "https://poke.com/integrations/new?name=Agent&url=https%3A%2F%2Fstudio.example.ts.net%2Fmcp");
        assert_eq!(action("chatgpt"), Action { label: "Copy URL and open ChatGPT".into(), link: "https://chatgpt.com/plugins".into(), copy: Some(url.clone()) });
        assert_eq!(action("grok-bot"), Action { label: "Copy message and open Grok Bot".into(), link: "https://x.ai/bot".into(), copy: Some(format!("Add the MCP server {url} and connect it.")) });
    }

    #[test]
    fn commands_name_the_address_and_only_the_apps_own_tool() {
        for (id, binary) in [("openclaw", "openclaw "), ("hermes-agent", "hermes ")] {
            let commands = app(id).commands(&format!("{LOCAL}/mcp"));
            assert!(commands.iter().any(|command| command.contains("--url http://127.0.0.1:41234/mcp ")));
            assert!(commands.iter().all(|command| command.starts_with(binary) && !command.contains([';', '&', '|', '`', '$', '<', '>'])), "{commands:?}");
        }
    }

    #[test]
    fn a_codes_time_left_counts_down_and_stops_at_zero() {
        assert_eq!([NOW + 4 * MINUTE, NOW + 61_000, NOW + 999, NOW - MINUTE].map(|at| clock(at, NOW)), ["4:00", "1:01", "0:00", "0:00"]);
    }

    #[test]
    fn a_sign_in_says_what_it_asked_for_where_its_access_goes_and_how_long_it_waits() {
        let asks = |asked: &[&str]| asked_for(&PendingView { asked: asked.iter().map(|scope| scope.to_string()).collect(), ..pending() });
        assert_eq!([asks(&[READ, OPERATE]), asks(&[READ]), asks(&[]), asks(&["filesystem:read"])], ["Read and act on threads", "Read threads", "", ""]);
        assert_eq!(goes_note(&pending()), "on the computer whose browser opened the sign-in");
        assert_eq!(goes_note(&PendingView { loopback: false, ..pending() }), "· whoever runs it gets this access");
        assert_eq!(pending_line(&pending(), NOW), "Asked 1 minute ago · stops waiting in 9 minutes");
        assert_eq!(pending_line(&PendingView { created: NOW - 1000, expires: NOW - 1, ..pending() }, NOW), "Asked just now · stops waiting now");
        assert_eq!([notice_line(&[]), notice_line(&[pending()]), notice_line(&[pending(), pending()])], ["", "“Example Assistant” asks to connect to Agent.", "2 apps ask to connect to Agent."]);
    }

    #[test]
    fn tools_are_listed_by_the_permission_that_gives_them() {
        let names = |view: &ExternalMcpView, options: &[ScopeOption]| {
            tool_groups(view, options).into_iter().map(|(title, tools)| (title, tools.iter().map(|tool| tool.name.clone()).collect::<Vec<_>>().join(" "))).collect::<Vec<_>>()
        };
        assert_eq!(
            names(&mcp(), &scopes()),
            [
                ("View environment".to_string(), "agent_thread_list agent_thread_read agent_pending_request".to_string()),
                ("Operate tasks".to_string(), "agent_thread_launch agent_thread_send agent_project_create".to_string()),
            ]
        );
        let odd = ExternalMcpView { tools: vec![tool("agent_thread_list", "List threads", READ), tool("agent_files", "Files", "filesystem:read")], ..mcp() };
        assert_eq!(names(&odd, &[]), [(READ.to_string(), "agent_thread_list".to_string())]);
    }

    #[test]
    fn a_tool_kept_from_outside_apps_says_so_and_is_not_counted() {
        let listed = || tool("agent_thread_send", "Send", OPERATE);
        assert_eq!(tool_note(&listed()), "");
        assert!(tool_note(&ToolView { offered: false, limited: true, full: true, ..listed() }).starts_with("Not offered"));
        assert!(tool_note(&ToolView { limited: true, full: true, ..listed() }).starts_with("Reads only"));
        assert_eq!(tool_note(&ToolView { full: true, ..listed() }), "Full access only");
        let count = |view: &ExternalMcpView, level: usize| tool_count(view, &view.levels[level]);
        assert_eq!([0, 1, 4].map(|level| count(&mcp(), level)), [3, 5, 6], "what changes projects comes with full access alone");
        let kept = ExternalMcpView { tools: vec![tool("agent_thread_list", "List", READ), ToolView { offered: false, ..listed() }], ..mcp() };
        assert_eq!([count(&kept, 0), count(&kept, 1)], [1, 1]);
        assert_eq!([tools(1), tools(3)], ["1 tool", "3 tools"]);
    }

    #[test]
    fn a_subscription_says_when_it_ends_how_it_went_and_whose_it_is() {
        let line = |last_delivery, last_error: &str| subscription_line(&SubscriptionView { last_delivery, last_error: last_error.into(), ..subscription() }, NOW);
        assert_eq!(line(0, ""), "Ends in 40 minutes unless the app renews it · nothing delivered yet");
        assert_eq!(line(NOW - 5 * MINUTE, ""), "Ends in 40 minutes unless the app renews it · last delivered 5 minutes ago");
        assert!(line(0, "http_5xx").ends_with("· last try failed: the receiver failed") && line(0, "something_new").ends_with("· last try failed: something_new"));
        let owner = |label: &str, name: &str| {
            let client = ClientView { id: "c9".into(), label: label.into(), device: name.into(), kind: "agent".into(), ..device() };
            subscription_owner(&subscription(), &ClientAccessView { clients: vec![client], ..access() })
        };
        assert_eq!([owner("Example Assistant", "x"), owner("", "example-cli"), owner("", "")], ["Example Assistant", "example-cli", "Unnamed app"]);
        assert_eq!(subscription_owner(&subscription(), &access()), "A revoked app");
    }

    #[test]
    fn turning_webhooks_on_says_what_leaves_this_computer_and_off_what_ends() {
        let on = webhook_note(&mcp(), true);
        assert!(["the only connection it opens outwards for an app", "only to the receivers you list here", "never what was said", "lasts 60 minutes"].iter().all(|said| on.contains(said)));
        let off = |held: usize| webhook_note(&ExternalMcpView { webhooks: WebhooksView { subscriptions: vec![subscription(); held], ..mcp().webhooks }, ..mcp() }, false);
        assert!(off(0).contains("No subscription is held now.") && off(1).contains("1 subscription ends now.") && off(3).contains("3 subscriptions end now."));
    }

    #[test]
    fn only_clients_paired_as_an_outside_app_count_as_apps() {
        let known = |id: &str, kind: &str| ClientView { id: id.into(), kind: kind.into(), ..device() };
        let view = ClientAccessView { clients: vec![device(), known("c2", "agent"), known("c3", "link")], ..access() };
        assert_eq!(paired_apps(&view).map(|client| client.id.as_str()).collect::<Vec<_>>(), ["c2"]);
    }
}
