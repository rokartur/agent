//! What the command palette lists (`palette.tsx`): the commands of the keymap, the project's scripts, the projects, the
//! settings, the themes, forwarded ports and local servers, in their groups. What cannot be done now says why.

use ade_core::workspace::plan::Action;
use ade_host::browser::LocalServer;
use ade_host::projects::ProjectEntry;
use ade_host::window::SessionInfo;
use gpui_kit::{App, SharedString};

use super::model::{ACTIONS, Act, Entry, GLOBAL, PROJECT, SESSION, action_group};
use super::triage;
use crate::i18n::tr;
use crate::ui::files::Ports;
use crate::ui::nav::{self, BotPlace, Go, Page, go};
use crate::ui::navigation::is_scratch;
use crate::ui::settings::sections;
use crate::ui::{appearance, bots, composer, environments, files, keys, projects};

const FIRST_PROJECT: &str = "Open a project first.";

/// Where the palette was opened, and what the host said of it.
#[derive(Default)]
pub struct Here<'a> {
    /// The session in the chat.
    pub chat: Option<&'a SessionInfo>,
    pub projects: &'a [ProjectEntry],
    /// The scripts of the chat's project.
    pub actions: &'a [Action],
    pub servers: &'a [LocalServer],
    pub ports: Option<&'a Ports>,
    /// The ports could not be read.
    pub no_ports: bool,
    /// The sidebar's preferences: whether it groups by project. None until they are read.
    pub boring: Option<bool>,
    pub unread: bool,
    pub can_mark: bool,
    /// The chat's composer can start its agent again.
    pub restarts: bool,
    /// The title of the command for a window of the thread's own; None while it is off.
    pub pop_out: Option<&'static str>,
}

impl<'a> Here<'a> {
    /// The chat's session when its folder is on this computer and belongs to a project.
    pub fn local(chat: Option<&'a SessionInfo>) -> Option<&'a SessionInfo> {
        chat.filter(|chat| !is_scratch(&chat.project) && chat.remote_host.is_none())
    }

    pub fn remote(chat: Option<&'a SessionInfo>) -> Option<&'a str> {
        chat?.remote_host.as_deref()
    }
}

fn command(id: &str, title: SharedString, group: &'static str) -> Entry {
    Entry::new(id, group, title, Act::Command(id.to_string().into())).icon(glyph(id))
}

/// The icon of a command.
fn glyph(id: &str) -> &'static str {
    match id {
        "ade::NewSession" | "ade::NewLocalSession" | "ade::NewScratchSession" => "square-pen",
        "ade::OpenSettings" => "settings",
        "ade::Providers" | "ade::PickModel" => "cpu",
        "ade::PickEffort" | "ade::IncreaseEffort" | "ade::DecreaseEffort" => "gauge",
        "ade::JumpPalette" | "ade::SearchSessions" | "ade::FindInThread" => "message-square-text",
        "ade::ShowShortcuts" => "keyboard",
        "ade::QuickOpen" | "ade::ShowFiles" => "file-text",
        "ade::SearchFiles" => "search",
        "ade::OpenBrowser" => "globe",
        "ade::ShowProjects" => "folder",
        "ade::AddProject" => "folder-plus",
        "ade::ShowPullRequests" => "git-pull-request",
        "ade::ShowIssues" => "circle-dot",
        "ade::ReviewChanges" => "diff",
        "ade::ShowUsage" => "chart-no-axes-column",
        "ade::ShowActivity" => "activity",
        "ade::Appearance" => "palette",
        "ade::Tools" => "wrench",
        "ade::Environments" | "ade::EnvironmentPicker" | "ade::CycleHost" | "ade::Handoff" => "monitor",
        "ade::ShowSchedules" | "ade::ScheduledTasks" => "calendar-clock",
        "ade::ShowHistory" => "archive",
        "ade::OpenCliSession" => "square-terminal",
        "ade::ForkThread" => "git-fork",
        "ade::ChooseWorkspace" | "ade::CycleWorkspace" | "ade::PreviousWorktree" => "folder-tree",
        "ade::BaseBranch" => "git-branch",
        "ade::PinThread" => "pin",
        "ade::PopOutTab" => "app-window",
        "ade::SideChat" => "message-square",
        "ade::ToggleSidebar" => "panel-left",
        "ade::TogglePanel" | "ade::MaximizePanel" | "ade::ThreadDetails" | "ade::NewPanelTab" => "panel-right",
        "ade::GoBack" | "ade::PreviousTab" | "ade::PreviousThread" | "ade::PreviousTurn" => "arrow-left",
        "ade::GoForward" | "ade::NextTab" | "ade::NextThread" | "ade::NextTurn" => "arrow-right",
        "desktop::Reload" => "rotate-cw",
        _ if id.starts_with("script.") => "play",
        _ => "command",
    }
}

/// What starts a session in any of the projects.
const NEW_IN: &str = "action:new-session-in";

/// What the palette offers before anything is typed, and in this order. What cannot be done now is found by typing,
/// with the reason.
const FIRST: &[&str] = &[
    "ade::NewSession",
    NEW_IN,
    "ade::NewScratchSession",
    "action:triage",
    "ade::FindInThread",
    "ade::QuickOpen",
    "ade::SearchFiles",
    "ade::SearchSessions",
    "ade::AddProject",
    "theme-picker",
    "ade::ShowPullRequests",
    "ade::ShowIssues",
    "ade::ShowUsage",
    "ade::OpenSettings",
    "ade::ShowShortcuts",
];

/// The first of `all`, under one heading.
pub fn actions(here: &Here, all: &[Entry], cx: &App) -> Vec<Entry> {
    let own = Here::local(here.chat).map(|chat| (chat, here.projects.iter().find(|project| project.path == chat.project)));
    let first = FIRST.iter().filter_map(|id| all.iter().find(|entry| entry.id == *id)).filter(|entry| entry.reason.is_none()).cloned();
    let first = first.map(|entry| match own {
        Some((chat, project)) if entry.id == "ade::NewSession" => {
            let name = project.map(|project| project.name.as_str()).filter(|name| !name.is_empty()).unwrap_or_else(|| folder_name(&chat.project));
            Entry { label: format!("{} {name}", tr("New session in", cx)).into(), ..entry }
        }
        _ => entry,
    });
    first.map(|entry| Entry { group: ACTIONS.into(), ..entry }).collect()
}

fn folder_name(path: &str) -> &str {
    path.split(['/', '\\']).rfind(|part| !part.is_empty()).unwrap_or(path)
}

/// The three things to do with a project.
fn project_menu(path: &str, group: SharedString, opens: bool) -> Vec<Entry> {
    let does = |id: &str, label: &'static str, act: fn(String, &mut gpui_kit::Window, &mut App)| {
        let path = path.to_string();
        Entry::does(id, group.clone(), label, move |window, cx| act(path.clone(), window, cx))
    };
    let open = opens.then(|| does("open", "Open project", |path, window, cx| go(Go::Project(path), window, cx)));
    let new = does("new", "New session in project", |path, window, cx| go(Go::New { project: Some(path), command: None }, window, cx));
    let settings = does("settings", "Project settings", |path, window, cx| projects::settings(path, None, window, cx));
    open.map(|open| open.icon("folder")).into_iter().chain([new.icon("square-pen"), settings.icon("settings")]).collect()
}

fn page(address: String) -> impl Fn(&mut gpui_kit::Window, &mut App) + 'static {
    move |window, cx| go(Go::Browser { url: Some(address.clone()), remember: false }, window, cx)
}

/// Every entry but the sessions a query finds.
pub fn entries(here: &Here, cx: &mut App) -> Vec<Entry> {
    let (chat, local, remote) = (here.chat, Here::local(here.chat), Here::remote(here.chat));
    let project_reason = local.is_none().then_some(if remote.is_some() { "Choose a local project first." } else { FIRST_PROJECT });
    let mut all: Vec<Entry> = Vec::new();

    for spec in keys::commands(cx).iter().filter(|spec| !spec.id.as_ref().starts_with("modelPicker.")) {
        let id = spec.id.as_ref();
        let group = action_group(id);
        let reason = match id {
            "ade::ToggleThreadRead" if chat.is_some() && !here.unread && !here.can_mark => Some("This session has no messages to mark unread."),
            "ade::PopOutTab" if chat.is_some() && here.pop_out.is_none() => Some("Enable separate thread windows in Settings."),
            _ if group == SESSION && chat.is_none() => Some("Open a session first."),
            _ if group == PROJECT => project_reason,
            _ => None,
        };
        let title = here.pop_out.filter(|_| id == "ade::PopOutTab").map_or_else(|| spec.title.clone(), SharedString::new_static);
        all.push(Entry { shortcut: keys::hint(id, cx), ..command(id, title, group).reason(reason) });
    }

    let asked = chat.map(|chat| chat.command.clone()).unwrap_or_default();
    let words = ["triage", "bug", "issue", "report", "broken", "debug", "help", "support"];
    all.push(Entry::does("action:triage", GLOBAL, tr("Triage an issue", cx), move |window, cx| triage::start(asked.clone(), window, cx)).keywords(&words).icon("flask-conical"));
    let mcp = Entry::does("connect-agent-mcp", GLOBAL, tr("Use Agent in another app (MCP)", cx), environments::use_in_another_app);
    all.push(mcp.keywords(&["OAuth", "MCP", "endpoint"]).icon("plug"));

    let source = chat.filter(|chat| chat.private != Some(true) && chat.remote_host.is_none()).map(|chat| chat.id.clone());
    let reason = source.is_none().then_some("Open a local, non-private session first.");
    let coordinator = Entry::does("action:new-coordinator-session", SESSION, tr("New coordinator session", cx), move |window, cx| {
        if let Some(source) = source.clone() {
            super::start_coordinator(source, window, cx);
        }
    });
    all.push(coordinator.keywords(&["crew", "tasks", "agents"]).reason(reason).icon("users"));

    let mine = chat.filter(|_| here.restarts).map(|chat| chat.id.clone());
    let reason = mine.is_none().then_some("Connect an Agent session first.");
    let again = Entry::does("action:restart-agent-session", SESSION, tr("Restart agent session", cx), move |window, cx| {
        if let Some(id) = &mine {
            composer::restart(id, window, cx);
        }
    });
    all.push(again.keywords(&["reload", "restart", "skills", "MCP", "plugins"]).reason(reason).icon("rotate-cw"));

    let boring = here.boring.unwrap_or_default();
    let title = tr(if boring { "Turn off boring sidebar" } else { "Turn on boring sidebar" }, cx);
    let mut folders = Entry::does("action:toggle-boring-sidebar", GLOBAL, title, move |window, cx| super::set_boring(!boring, window, cx))
        .keywords(&["toggle boring sidebar", "project folders", "group by project"])
        .reason(here.boring.is_none().then_some("Wait for the sidebar to load."))
        .icon("folder-tree");
    folders.keywords.push(tr("Boring sidebar (group by project)", cx));
    all.push(folders);

    // A script that runs on its own is not run by hand.
    for action in here.actions.iter().filter(|action| !action.run_on_worktree_create && !action.run_on_settle) {
        all.push(command(&format!("script.{}.run", action.id), format!("Run {}", action.name).into(), PROJECT).description(action.command.clone()));
    }

    let named = |project: &ProjectEntry| if project.name.is_empty() { project.path.clone() } else { project.name.clone() };
    let new = here.projects.iter().map(|project| {
        let path = project.path.clone();
        let start = move |window: &mut gpui_kit::Window, cx: &mut App| go(Go::New { project: Some(path.clone()), command: None }, window, cx);
        Entry::does(format!("new-in:{}", project.path), "Projects", named(project), start).description(project.path.clone()).icon("folder")
    });
    let reason = here.projects.is_empty().then_some("Add a project first.");
    all.push(Entry::new(NEW_IN, GLOBAL, tr("New session in...", cx), Act::List(new.collect())).reason(reason).icon("square-pen"));
    for project in here.projects {
        let menu = project_menu(&project.path, project.name.clone().into(), true);
        all.push(Entry::new(format!("project:{}", project.path), "Projects", named(project), Act::List(menu)).description(project.path.clone()).icon("folder"));
    }
    let menu = project_menu(local.map(|chat| chat.project.as_str()).unwrap_or_default(), "Current project".into(), false);
    all.push(Entry::new("current-project", PROJECT, "Current project", Act::List(menu)).reason(project_reason).icon("folder"));

    let themes: Vec<Entry> = appearance::choices(cx)
        .into_iter()
        .map(|(theme, name, dark)| {
            let mode = if dark { "dark" } else { "light" };
            Entry::does(format!("theme:{mode}:{theme}"), "Themes", format!("{name} ({mode})"), move |_, cx| appearance::choose(&theme, dark, cx)).icon(if dark { "moon" } else { "sun" })
        })
        .collect();
    all.push(Entry::new("theme-picker", "Settings", "Choose a theme", Act::List(themes.clone())).icon("palette"));
    all.extend(sections::built_in(ade_host::features::phones()).into_iter().map(|section| {
        let id = section.id.to_string();
        Entry::does(format!("settings:{id}"), "Settings", tr(&section.title, cx), move |window, cx| go(Go::Page(Page::Settings(Some(id.clone()))), window, cx)).icon("settings")
    }));
    all.extend(themes);

    let ports = "Forwarded ports";
    let reason: Option<SharedString> = match (remote, here.ports.and_then(|ports| ports.reason.clone())) {
        (None, _) => Some("Open a session on a remote computer first.".into()),
        (_, Some(reason)) => Some(reason.into()),
        _ => here.no_ports.then(|| "Forwarding is unavailable on this device.".into()),
    };
    let there = chat.map(|chat| chat.id.clone()).zip(remote.map(str::to_string));
    let forward = Entry::does("ports", ports, ports, move |window, cx| {
        // Another session came to the front meanwhile: the ports of this one are not what it says.
        if let Some((session, host)) = there.clone().filter(|(session, _)| nav::shown(window, cx).read(cx).session.as_ref() == Some(session)) {
            files::forward_ports(session, &host, None, |url, window, cx| page(url)(window, cx), window, cx);
        }
    });
    all.push(forward.keywords(&["preview tunnel", "remote localhost"]).reason(reason).icon("network"));
    for port in here.ports.iter().flat_map(|ports| &ports.items) {
        all.push(
            Entry::does(format!("forward:{}", port.port), ports, format!("Open localhost:{}", port.port), page(files::ports::local(None, port.port, port.local)))
                .description(remote.unwrap_or_default())
                .icon("network"),
        );
    }
    for server in here.servers {
        let name = format!("localhost:{}", server.port);
        all.push(Entry::does(format!("local:{}", server.port), "Local servers", name.clone(), page(format!("http://{name}"))).description(server.command.clone()).icon("globe"));
    }
    for (place, name, line) in bots::by_name(cx) {
        let room = matches!(place, BotPlace::Room(_));
        let id = format!("bot:{}", if let BotPlace::Bot(id, _) | BotPlace::Room(id) = &place { id } else { "" });
        let entry = Entry::does(id, if room { "Group conversations" } else { "Bots" }, name, move |window, cx| go(Go::Page(Page::Bots(place.clone())), window, cx));
        all.push(entry.description(line).icon(if room { "users" } else { "bot" }));
    }
    all
}

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;

    use super::*;
    use crate::ui::navigation::tests::session;

    fn reason(all: &[Entry], id: &str) -> String {
        all.iter().find(|entry| entry.id == id).unwrap_or_else(|| panic!("no {id}")).reason.clone().unwrap_or_default().to_string()
    }

    #[gpui_kit::test]
    fn what_cannot_be_done_without_a_session_says_why(cx: &mut TestAppContext) {
        crate::host::tests::host(cx, |_| {});
        cx.update(|cx| {
            let all = entries(&Here::default(), cx);
            let reasons =
                ["ade::QuickOpen", "ade::ForkThread", "current-project", "ports", "action:toggle-boring-sidebar", "action:new-coordinator-session", "action:restart-agent-session", "ade::Quit"];
            assert_eq!(
                reasons.map(|id| reason(&all, id)),
                [
                    FIRST_PROJECT,
                    "Open a session first.",
                    FIRST_PROJECT,
                    "Open a session on a remote computer first.",
                    "Wait for the sidebar to load.",
                    "Open a local, non-private session first.",
                    "Connect an Agent session first.",
                    ""
                ]
            );
            assert!(!all.iter().any(|entry| entry.id.starts_with("modelPicker.")));
        });
    }

    #[gpui_kit::test]
    fn what_can_be_done_now_stands_first_under_one_heading(cx: &mut TestAppContext) {
        crate::host::tests::host(cx, |_| {});
        cx.update(|cx| {
            let first = |here: &Here, cx: &mut App| {
                let all = entries(here, cx);
                let first = actions(here, &all, cx);
                assert!(first.iter().all(|entry| entry.group == ACTIONS && entry.reason.is_none()));
                first.into_iter().map(|entry| entry.label.to_string()).collect::<Vec<_>>()
            };
            let alone = first(&Here::default(), cx);
            assert_eq!(alone[..2], ["New session", "New session without a project"]);
            assert!(!alone.iter().any(|label| label == "Open a file" || label == "New session in..."));
            let chat = SessionInfo { project: "/work/agent".into(), ..session("one") };
            let projects = [ProjectEntry { name: "agent".into(), path: "/work/agent".into(), pinned: false }];
            let there = first(&Here { chat: Some(&chat), projects: &projects, ..Here::default() }, cx);
            assert_eq!(there[..2], ["New session in agent", "New session in..."]);
            assert!(there.iter().any(|label| label == "Open a file"));
        });
    }

    #[gpui_kit::test]
    fn a_session_on_another_computer_has_its_ports_and_no_project_here(cx: &mut TestAppContext) {
        crate::host::tests::host(cx, |_| {});
        cx.update(|cx| {
            let chat = SessionInfo { remote_host: Some("box".into()), project: "/work/agent".into(), ..session("one") };
            let ports = Ports { reason: None, items: vec![crate::ui::files::ports_view::Port { port: 3000, local: 5123 }] };
            let all = entries(&Here { chat: Some(&chat), ports: Some(&ports), ..Here::default() }, cx);
            assert_eq!(
                ["ade::QuickOpen", "ports", "ade::PopOutTab", "ade::ToggleThreadRead"].map(|id| reason(&all, id)),
                ["Choose a local project first.", "", "Enable separate thread windows in Settings.", "This session has no messages to mark unread."]
            );
            let forward = all.iter().find(|entry| entry.id == "forward:3000").unwrap();
            assert_eq!((forward.label.as_ref(), forward.description.as_deref()), ("Open localhost:3000", Some("box")));
        });
    }

    #[gpui_kit::test]
    fn the_scripts_run_by_hand_and_the_projects_are_listed(cx: &mut TestAppContext) {
        crate::host::tests::host(cx, |_| {});
        cx.update(|cx| {
            let chat = SessionInfo { project: "/work/agent".into(), ..session("one") };
            let action = |id: &str, settles| Action {
                id: id.into(),
                name: "Test".into(),
                command: "cargo test".into(),
                icon: "test".into(),
                run_on_worktree_create: false,
                wait_for_setup: false,
                run_on_settle: settles,
                stop_on_settle: false,
                preview_url: None,
                auto_open_preview: false,
                source: "agent.json".into(),
            };
            let projects = [ProjectEntry { name: "agent".into(), path: "/work/agent".into(), pinned: false }];
            let all = entries(&Here { chat: Some(&chat), actions: &[action("test", false), action("tidy", true)], projects: &projects, pop_out: Some("Return to main window"), ..Here::default() }, cx);
            assert_eq!(all.iter().find(|entry| entry.id == "script.test.run").map(|entry| entry.label.as_ref()), Some("Run Test"));
            assert!(!all.iter().any(|entry| entry.id == "script.tidy.run"));
            assert_eq!(all.iter().find(|entry| entry.id == "ade::PopOutTab").map(|entry| entry.label.as_ref()), Some("Return to main window"));
            let menu = |id: &str| all.iter().find(|entry| entry.id == id).unwrap().children().iter().map(|entry| entry.label.to_string()).collect::<Vec<_>>();
            assert_eq!(menu("project:/work/agent"), ["Open project", "New session in project", "Project settings"]);
            assert_eq!(menu("current-project"), ["New session in project", "Project settings"]);
        });
    }
}
