//! What reaches the app from outside: `agent://` links and web pages, folders of a launch, `agent app [path]` and clicks
//! on notifications (`desktop-shell.tsx`). All of it waits in the host until the main window takes it. Links are opened
//! one at a time in the order they arrived; a link that asks something holds the ones behind it.

use std::time::Duration;

use ade_host::desktop::{ControlCode, ControlReply, ControlRequest, desktop_control_reply, desktop_take_control, desktop_take_links};
use ade_host::forge::{self, ForgeKind, ForgeScope};
use ade_host::linked_hosts::{self, Access, Pr};
use ade_host::os::{Opened, take_opened};
use ade_host::shell::AppHandle;
use ade_host::window::SessionInfo;
use ade_host::{environments as computers, ipc, project_sources, providers};
use gpui_kit::prelude::*;
use gpui_kit::{App, AsyncWindowContext, Context, SharedString, WeakEntity, Window, div, px};

use super::linked::{self, PendingPrompt};
use super::links::{self, Decision, LINK_FAILED, LinkProject, LinkSession, PROMPT_FAILED, Pairing, ReadLink, WebPullRequest, World};
use super::prompt_link::{LinkedPrompt, NewThreadLink, PullRequest, Repository, repository_name};
use super::{Desktop, notifications};
use crate::i18n::{tr, tr_with};
use crate::ui::environments::data as environments;
use crate::ui::environments::model::name_problem;
use crate::ui::environments::parts::{footer, wide};
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::dialog::{Dialog, Handle, Header, body};
use crate::ui::kit::toast_stack::{Toast, show};
use crate::ui::nav::{self, Forge, Go, Page};
use crate::ui::navigation::is_scratch;
use crate::ui::projects::{sources, toasts};
use crate::ui::data;
use crate::{host, query};

/// The error of a call whose window went away meanwhile; nobody is left to read it.
fn gone(error: impl std::fmt::Display) -> String {
    error.to_string()
}

fn tell(toast: Toast, cx: &mut AsyncWindowContext) {
    let _ = cx.update(|window, cx| show(toast, window, cx));
}

fn go(to: Go, cx: &mut AsyncWindowContext) {
    let _ = cx.update(|window, cx| nav::go(to, window, cx));
}

/// Runs a host call from a task of the window.
async fn call<T: Send + 'static, F: Future<Output = Result<T, String>> + Send + 'static>(work: impl FnOnce(AppHandle) -> F + Send + 'static, cx: &mut AsyncWindowContext) -> Result<T, String> {
    cx.update(|_, cx| host::call(work, cx)).map_err(gone)?.await
}

/// What a link may ask the person before it opens anything.
#[derive(Clone, Debug, PartialEq)]
pub enum Question {
    MissingRepository { repository: Repository, destination: String },
    PullRequest { project: LinkProject, pull_request: PullRequest },
    Pair { origin: String, machine: String },
    /// `off`: linked environments are off here, and a yes turns them on.
    Link { origin: String, off: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Yes,
    /// A repository that is not here is not cloned: the session starts without a project.
    Without,
}

/// What a link's dialog says and offers.
#[derive(Clone, Debug, PartialEq)]
pub struct Asked {
    title: SharedString,
    body: SharedString,
    /// The first is the one the link is about.
    actions: Vec<(SharedString, Answer)>,
}

pub fn asked(question: &Question, cx: &App) -> Asked {
    let one = |label: SharedString| vec![(label, Answer::Yes)];
    match question {
        Question::MissingRepository { repository, destination } => {
            let name = repository_name(repository);
            Asked {
                title: format!("You don't have {name}").into(),
                body: format!("Clone it to {destination} to work on it here, or start without a project.").into(),
                actions: vec![(format!("Clone {name}").into(), Answer::Yes), ("Use without project".into(), Answer::Without)],
            }
        }
        Question::PullRequest { project, pull_request } => Asked {
            title: format!("Work on {}?", links::pull_request_name(pull_request)).into(),
            body: format!(
                "This starts a new session in {}, linked to the pull request, with the link's prompt and the pull request's address in its draft. Nothing is sent. Agent does not check out the pull request's branch: the session works in the project's folder as it is.",
                project.name
            )
            .into(),
            actions: one("Start session".into()),
        },
        Question::Pair { origin, machine } => Asked {
            title: format!("Add the computer at {origin}?").into(),
            body: format!("Agent adds {machine} to your environments by its Tailscale machine name and reaches it over your tailnet. The rest of the link's address is not used.").into(),
            actions: one("Add computer".into()),
        },
        Question::Link { origin, off } => {
            let warns = tr("Agents here can then start sessions there, which ask before commands and file changes. The link's code works once: continue only if you trust whoever made it.", cx);
            let turns_on = off.then(|| tr("Linked environments are off on this computer. Continuing turns them on.", cx));
            Asked {
                title: tr_with("Link the computer at {origin}?", &[("origin", origin)], cx),
                body: std::iter::once(warns).chain(turns_on).collect::<Vec<_>>().join(" ").into(),
                actions: one(tr("Link computer", cx)),
            }
        }
    }
}

/// Shows the dialog of `question`; `answered` hears the action the person chose, or None when they backed out.
pub fn open_question(question: &Question, answered: impl Fn(Option<Answer>) + Clone + 'static, window: &mut Window, cx: &mut App) -> Handle {
    let Asked { title, body: words, actions } = asked(question, cx);
    let (name, backed_out) = (title.clone(), answered.clone());
    let content = move |dialog: &Handle, _: &mut Window, _: &mut App| {
        let cancel = dialog.clone();
        let buttons = actions.iter().enumerate().map(|(at, (label, answer))| {
            let (dialog, answered, answer) = (dialog.clone(), answered.clone(), *answer);
            Button::new(("answer", at)).variant(if at == 0 { Variant::Primary } else { Variant::Secondary }).size_of(Size::Sm).label(label.clone()).on_click(move |_, window, cx| {
                answered(Some(answer));
                dialog.close(window, cx);
            })
        });
        div().child(Header::new(dialog).title(title.clone())).child(
            body().child(
                div().flex().flex_col().gap(px(12.)).child(div().child(words.clone())).child(
                    footer()
                        .flex_wrap()
                        .child(Button::new("cancel").variant(Variant::Ghost).size_of(Size::Sm).label("Cancel").on_click(move |_, window, cx| cancel.close(window, cx)))
                        .children(buttons),
                ),
            ),
        )
    };
    wide(Dialog::new(content), 30., window).name(name).on_close(move |_, _| backed_out(None)).open(window, cx)
}

/// Asks and waits for the answer.
async fn ask(question: Question, cx: &mut AsyncWindowContext) -> Option<Answer> {
    // The first word counts: closing after an answer says None too.
    let (says, answer) = async_channel::bounded(1);
    cx.update(|window, cx| open_question(&question, move |answer| drop(says.try_send(answer)), window, cx)).ok()?;
    answer.recv().await.ok().flatten()
}

/// What the links ask of this computer.
struct Here {
    app: AppHandle,
    sessions: Vec<LinkSession>,
    current: Option<String>,
}

impl World for Here {
    fn sessions(&self) -> &[LinkSession] {
        &self.sessions
    }

    fn current_project(&self) -> Option<&str> {
        self.current.as_deref()
    }

    async fn projects(&self) -> Result<Vec<LinkProject>, String> {
        let list = ade_host::projects::projects(self.app.state(), None);
        Ok(list.into_iter().map(|project| LinkProject { name: project.name, path: project.path }).collect())
    }

    async fn remote_of(&self, project: &str) -> Result<Option<ade_host::forge::host::Remote>, String> {
        Ok(forge::forge_repo(self.app.state(), ForgeScope::Project(project.into())).await?.remote)
    }

    async fn pull_requests_of(&self, session: &str) -> Result<Vec<u64>, String> {
        let links = forge::forge_links(self.app.state(), session.into()).await?;
        Ok(links.into_iter().filter(|link| link.kind == "pr").map(|link| link.number).collect())
    }
}

fn known_sessions(cx: &mut App) -> Vec<SessionInfo> {
    data::sessions(cx).data(cx).map(|list| list.as_ref().clone()).unwrap_or_default()
}

/// The session in front.
fn front(window: &Window, cx: &mut App) -> Option<SessionInfo> {
    let id = nav::shown(window, cx).read(cx).session.clone()?;
    data::session(&id, cx)
}

/// Runs `work` over the sessions and projects of this computer, off the main thread.
async fn over_here<T: Send + 'static, F: Future<Output = Result<T, String>> + Send + 'static>(work: impl FnOnce(Here) -> F + Send + 'static, cx: &mut AsyncWindowContext) -> Result<T, String> {
    let task = cx.update(|window, cx| {
        let sessions = known_sessions(cx).into_iter().map(|session| LinkSession { id: session.id, project: session.project }).collect();
        let current = front(window, cx).map(|session| session.project).filter(|project| !is_scratch(project));
        host::call(move |app| work(Here { app, sessions, current }), cx)
    });
    task.map_err(gone)?.await
}

/// Starts a session in `project`, an empty one for none, and brings it to the front. A link cannot be asked again, so it
/// waits for the session that is starting.
pub(super) async fn start_session(project: String, command: Option<Vec<String>>, cx: &mut AsyncWindowContext) -> Result<String, String> {
    loop {
        let start = data::Start::In { project: project.clone(), command: command.clone() };
        if let Some(id) = cx.update(|_, cx| data::start(start, cx)).map_err(gone)?.await? {
            go(Go::Session(id.clone()), cx);
            return Ok(id);
        }
        cx.background_executor().timer(Duration::from_millis(50)).await;
    }
}

/// The agent a link names, among the enabled, installed ones, as the composer's picker lists them.
fn startable(view: &providers::ProvidersView, project: &str, named: &str) -> Option<(String, Vec<String>)> {
    let mut listed = view.providers.iter().filter(|entry| entry.offered && entry.path.is_some() && entry.project_enabled.get(project).copied().unwrap_or(entry.enabled));
    listed.find(|entry| entry.name.eq_ignore_ascii_case(named)).map(|entry| (entry.name.clone(), entry.command.clone()))
}

async fn agent_for(named: String, project: String, cx: &mut AsyncWindowContext) -> Option<(String, Vec<String>)> {
    let found = call(
        move |app| async move {
            if let Ok(view) = providers::providers_view(app.state()) {
                return Ok(startable(&view, &project, &named));
            }
            // An installation that only finds agents on PATH.
            let agents = ipc::agents_on_path(app.state()).await?;
            Ok(agents.into_iter().find(|agent| agent.name.eq_ignore_ascii_case(&named)).map(|agent| (agent.name, agent.command)))
        },
        cx,
    );
    found.await.ok().flatten()
}

fn put(session: &str, prompt: PendingPrompt, cx: &mut AsyncWindowContext) {
    let _ = cx.update(|_, cx| linked::put(session, prompt, cx));
}

fn put_prompt(session: &str, prompt: LinkedPrompt, cx: &mut AsyncWindowContext) {
    put(session, PendingPrompt { prompt, ..PendingPrompt::default() }, cx);
}

/// A new session with the link's draft waiting for its composer. Nothing is sent.
async fn start_draft(project: &str, link: &NewThreadLink, with_pull_request_url: bool, cx: &mut AsyncWindowContext) -> Option<String> {
    let (mut command, mut provider, mut notes, mut model) = (Vec::new(), None, Vec::new(), None);
    if let NewThreadLink::New { provider: Some(named), model: asked, .. } = link {
        match agent_for(named.clone(), project.into(), cx).await {
            Some((name, line)) => (command, provider, model) = (line, Some(name), asked.clone()),
            None => notes.push(links::provider_note(named)),
        }
    }
    let id = match start_session(project.into(), Some(command), cx).await {
        Ok(id) => id,
        Err(error) => {
            tell(Toast::error(LINK_FAILED).description(format!("Agent could not open a new session: {error} Nothing else was changed.")), cx);
            return None;
        }
    };
    if let Some(prompt) = links::draft_of(link, with_pull_request_url) {
        put(&id, PendingPrompt { prompt, model, provider, notes }, cx);
    }
    Some(id)
}

/// Where a clone of `repository` goes, as the palette's own field would have it.
fn clone_destination(info: &project_sources::SourcesInfo, repository: &Repository) -> String {
    let typed = sources::clone_destination(&sources::initial_query(info.add_project_base_directory.as_deref()), &sources::clone_path(&repository.url, info.ghq_clone_layout, None));
    sources::resolve_path(&typed, None, &info.platform)
}

async fn open_new(link: NewThreadLink, cx: &mut AsyncWindowContext) -> Result<(), String> {
    let asked = link.clone();
    let decision = over_here(move |here| async move { links::decide(&asked, &here).await }, cx).await?;
    let repository = match decision {
        Decision::Session(id) => {
            go(Go::Session(id.clone()), cx);
            if let Some(prompt) = link.prompt() {
                put_prompt(&id, prompt.clone(), cx);
            }
            return Ok(());
        }
        Decision::Scratch => return Ok(drop(start_draft("", &link, false, cx).await)),
        Decision::Draft(project) => return Ok(drop(start_draft(&project.path, &link, false, cx).await)),
        Decision::PullRequest { project, pull_request } => {
            if ask(Question::PullRequest { project: project.clone(), pull_request: pull_request.clone() }, cx).await.is_none() {
                return Ok(());
            }
            let Some(id) = start_draft(&project.path, &link, true, cx).await else { return Ok(()) };
            let linked = call(move |app| async move { forge::link_session(app.state(), id, ForgeKind::PullRequests, pull_request.number) }, cx).await;
            if let Err(error) = linked {
                let words = format!("{error} The session and its draft are there; link it from the session's pull requests.");
                tell(Toast::warning("The session is not linked to the pull request").description(words), cx);
            }
            return Ok(());
        }
        Decision::MissingRepository(repository) => repository,
    };
    let info = call(|app| async move { Ok(project_sources::project_sources_info(app.state())) }, cx).await?;
    let destination = clone_destination(&info, &repository);
    match ask(Question::MissingRepository { repository: repository.clone(), destination: destination.clone() }, cx).await {
        None => return Ok(()),
        Some(Answer::Without) => return Ok(drop(start_draft("", &link, true, cx).await)),
        Some(Answer::Yes) => {}
    }
    let url = repository.url.clone();
    let cloned = match call(move |app| project_sources::project_clone_start(app, url, destination, None, None), cx).await {
        Ok(clone) => clone.path,
        Err(error) => {
            tell(Toast::error("Clone failed").description(format!("{error} Nothing was added; the link opened nothing.")), cx);
            return Ok(());
        }
    };
    let _ = cx.update(|_, cx| [toasts::CLONES, data::PROJECTS, data::SIDEBAR].map(|key| query::invalidate(key, cx)));
    if matches!(link, NewThreadLink::PullRequest { .. }) {
        tell(Toast::info(format!("Cloning {}", repository_name(&repository))).description("Open this link again when the clone finishes."), cx);
        return Ok(());
    }
    start_draft(&cloned, &link, false, cx).await;
    Ok(())
}

/// A page the system handed over: a connected project's pull request goes to its own view, unless the settings say not
/// to.
async fn open_web(url: String, pull_request: Option<WebPullRequest>, cx: &mut AsyncWindowContext) -> Result<(), String> {
    if let Some(WebPullRequest { host, path, number }) = pull_request {
        let work = move |here: Here| async move {
            let in_app = forge::forge_settings(here.app.state())?.pr_links_open_in_app;
            Ok(if in_app { links::projects_of(&host, &path, &here).await?.into_iter().next() } else { None })
        };
        if let Some(project) = over_here(work, cx).await? {
            return open_pull_request(project.path, number, cx).await;
        }
    }
    go(Go::WebPage(url), cx);
    Ok(())
}

/// Shows a pull request of the project at `path` in the pull requests view, beside a session of the project.
async fn open_pull_request(path: String, number: u64, cx: &mut AsyncWindowContext) -> Result<(), String> {
    let known = cx.update(|window, cx| {
        let local = |session: &SessionInfo| session.project == path && data::is_local_project(session);
        front(window, cx).filter(local).or_else(|| known_sessions(cx).into_iter().find(local)).map(|session| session.id)
    });
    let session = match known.map_err(gone)? {
        Some(session) => session,
        None => start_session(path.clone(), Some(Vec::new()), cx).await?,
    };
    go(Go::Page(Page::Forge(Forge::PullRequests, Some(nav::PullRequest { session, project: path, number }))), cx);
    Ok(())
}

/// Links the computer the link names. Any page can open a link, so its code is spent only after a yes; true once spent.
async fn link_computer(origin: String, code: String, cx: &mut AsyncWindowContext) -> bool {
    let linked = async {
        let view = call(|app| async move { linked_hosts::linked_hosts_view(app.state()).await }, cx).await?;
        if !view.locked.is_empty() {
            return Err(view.locked);
        }
        if ask(Question::Link { origin: origin.clone(), off: !view.enabled }, cx).await.is_none() {
            return Ok(None);
        }
        let work = move |app: AppHandle| async move {
            if !view.enabled {
                linked_hosts::linked_hosts_enable(app.state(), true).await?;
            }
            linked_hosts::linked_hosts_link(app.state(), origin, code, Access::default(), Pr::Off, None).await
        };
        Ok(Some(call(work, cx).await?.linked.label))
    };
    let linked = linked.await;
    let _ = cx.update(|window, cx| {
        let toast = match &linked {
            Ok(None) => return,
            Ok(Some(name)) => Toast::success(tr("Computer linked", cx)).description(tr_with("{name} is in Settings → Environments → Linked environments.", &[("name", name)], cx)),
            Err(error) => Toast::error(tr("Could not link the computer", cx)).description(error.clone()),
        };
        show(toast, window, cx);
    });
    matches!(linked, Ok(Some(_)))
}

/// Acts on a pairing link; true when a second click on it must do nothing.
async fn pair(url: &str, cx: &mut AsyncWindowContext) -> Result<bool, String> {
    const FAILED: &str = "Could not add the computer";
    let (origin, machine) = match links::read_pairing(url, name_problem) {
        Err(problem) => {
            let _ = cx.update(|window, cx| show(Toast::error(FAILED).description(tr(&problem, cx)), window, cx));
            return Ok(false);
        }
        Ok(Pairing::Code { origin, code }) => return Ok(link_computer(origin, code, cx).await),
        Ok(Pairing::Machine { origin, machine }) => (origin, machine),
    };
    let listed = call(|app| async move { computers::environments_view(app.state(), app.state()) }, cx).await?;
    if listed.hosts.iter().any(|host| host.id.eq_ignore_ascii_case(&machine)) {
        tell(Toast::info(format!("{machine} is already in your environments")), cx);
        return Ok(true);
    }
    if ask(Question::Pair { origin, machine: machine.clone() }, cx).await.is_none() {
        return Ok(false);
    }
    let name = machine.clone();
    match call(move |app| async move { computers::environment_save(app.state(), app.state(), name) }, cx).await {
        Ok(view) => {
            let _ = cx.update(|_, cx| environments::show(view, cx));
            tell(Toast::success("Computer added").description(format!("{machine} is saved and will reconnect when Agent starts.")), cx);
            Ok(true)
        }
        Err(error) => {
            tell(Toast::error(FAILED).description(format!("{error} Nothing was added.")), cx);
            Ok(false)
        }
    }
}

async fn open_link(this: &WeakEntity<Desktop>, raw: String, cx: &mut AsyncWindowContext) {
    let opened = async {
        let link = this.update(cx, |_, cx| {
            let sessions: Vec<LinkSession> = known_sessions(cx).into_iter().map(|session| LinkSession { id: session.id, project: session.project }).collect();
            links::read_link(&raw, &sessions)
        });
        match link.map_err(gone)? {
            ReadLink::Problem { title, message } => tell(Toast::error(title).description(message), cx),
            ReadLink::Web { url, pull_request } => return open_web(url, pull_request, cx).await,
            ReadLink::Pair(url) => {
                if !this.read_with(cx, |desktop, _| desktop.paired.contains(&url)).map_err(gone)? && pair(&url, cx).await? {
                    let _ = this.update(cx, |desktop, _| desktop.paired.insert(url));
                }
            }
            ReadLink::New(link) => return open_new(link, cx).await,
            ReadLink::Thread { session, prompt, prompt_problem } => {
                go(Go::Session(session.clone()), cx);
                if let Some(problem) = prompt_problem {
                    tell(Toast::error(PROMPT_FAILED).description(problem), cx);
                } else if let Some(prompt) = prompt {
                    put_prompt(&session, prompt, cx);
                }
            }
        }
        Ok::<(), String>(())
    };
    if let Err(error) = opened.await {
        tell(Toast::error(LINK_FAILED).description(format!("{error} Your draft and the open session are as they were.")), cx);
    }
}

/// Adds `dir` as a project when it is none yet, opens it, and says which session shows it.
async fn open_folder(dir: String, cx: &mut AsyncWindowContext) -> Result<(String, Option<String>), String> {
    let project = call(move |app| project_sources::project_add_folder(app, dir, None, false), cx).await?.path;
    let _ = cx.update(|_, cx| [data::PROJECTS, data::SESSIONS, data::SIDEBAR].map(|key| query::invalidate(key, cx)));
    let listed = call(|app| async { Ok(ade_host::window::sessions(app).await) }, cx).await?;
    if let Some(session) = listed.into_iter().find(|session| session.project == project && !is_scratch(&session.project)) {
        go(Go::Session(session.id.clone()), cx);
        return Ok((project, Some(session.id)));
    }
    match start_session(project.clone(), None, cx).await {
        Ok(session) => Ok((project, Some(session))),
        Err(error) => {
            go(Go::Problem(error.into()), cx);
            Ok((project, None))
        }
    }
}

/// `agent app [path]`: each request is answered, so the command in the terminal can say what happened.
async fn answer_control(request: ControlRequest, cx: &mut AsyncWindowContext) {
    let ControlRequest { request_id, workspace_root } = request;
    let mut reply = ControlReply { request_id, project: None, session: None, code: None, message: None };
    match open_folder(workspace_root, cx).await {
        Err(error) => (reply.code, reply.message) = (Some(ControlCode::ProjectCreateFailed), Some(format!("Agent could not open the folder: {error}"))),
        Ok((_, None)) => {
            let words = "Agent opened the folder but no session shows it. Open it from the sidebar.";
            (reply.code, reply.message) = (Some(ControlCode::ThreadOpenFailed), Some(words.into()));
        }
        Ok((project, session)) => (reply.project, reply.session) = (Some(project), session),
    }
    let _ = cx.update(|_, cx| desktop_control_reply(host::state(cx), reply));
}

async fn open(opened: Opened, cx: &mut AsyncWindowContext) {
    match opened {
        Opened::Project { dir } => {
            if let Err(error) = open_folder(dir.clone(), cx).await {
                tell(Toast::error(format!("Could not open {dir}")).description(format!("{error} Nothing was changed.")), cx);
            }
        }
        Opened::Session { session: id } | Opened::Thread { id } => {
            let _ = cx.update(|window, cx| notifications::open(id, window, cx));
        }
    }
}

impl Desktop {
    /// Takes the links that wait, and opens them after the ones before.
    pub(super) fn take_links(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.links.extend(desktop_take_links(host::state(cx)));
        if self.opening || self.links.is_empty() {
            return;
        }
        self.opening = true;
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(Some(raw)) = this.update(cx, |desktop, _| {
                let next = desktop.links.pop_front();
                desktop.opening = next.is_some();
                next
            }) {
                open_link(&this, raw, cx).await;
            }
        })
        .detach();
    }

    /// Takes the folders of launches and the clicks on notifications.
    pub(super) fn take_opened(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let waits = take_opened(host::state(cx));
        cx.spawn_in(window, async move |_, cx| {
            for item in waits {
                open(item, cx).await;
            }
        })
        .detach();
    }

    pub(super) fn take_control(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let page = self.page.clone();
        cx.spawn_in(window, async move |_, cx| {
            while let Ok(Some(request)) = cx.update(|_, cx| desktop_take_control(host::state(cx), page.clone())) {
                answer_control(request, cx).await;
            }
        })
        .detach();
    }
}
