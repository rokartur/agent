//! The Overview tab of the right panel: the thread's relatives, a coordinator's tasks and reports, its subagents, and
//! the timeline of a subagent the thread opened.

use std::path::PathBuf;

use gpui_kit::component::{ActiveTheme as _, IconName, StyledExt as _, h_flex, v_flex};
use gpui_kit::*;

use crate::event::Event;
use crate::store::SessionMeta;
use crate::ui::arc::{self, TEXT};
use crate::ui::sidebar::title;
use crate::ui::thread::ThreadView;

pub struct Overview {
    thread: Entity<ThreadView>,
    /// The subagent call whose timeline shows.
    subagent: Option<String>,
    _thread: Subscription,
}

pub enum OverviewEvent {
    OpenSession(String),
}

impl EventEmitter<OverviewEvent> for Overview {}

/// What the Overview lists for one session, from the index and the session's log.
#[derive(Debug, Default, PartialEq)]
pub struct Details {
    /// Session id and title.
    pub parent: Option<(String, String)>,
    pub children: Vec<(String, String)>,
    pub forks: Vec<(String, String)>,
    /// A coordinator's task and where it stands.
    pub tasks: Vec<(String, String)>,
}

/// The relatives of `meta` among `sessions`, and the tasks its log holds.
pub fn details(meta: &SessionMeta, sessions: &[SessionMeta], events: &[&Event]) -> Details {
    let entry = |meta: &SessionMeta| (meta.id.clone(), title(meta));
    let parent = sessions.iter().find(|other| other.id == meta.parent).map(entry);
    let children = sessions.iter().filter(|other| other.parent == meta.id).map(entry).collect();
    let forks = sessions.iter().filter(|other| other.forked_from == meta.id).map(entry).collect();
    let mut tasks = Vec::new();
    for event in events {
        let Event::Task { name, after, .. } = event else { continue };
        let session = events.iter().find_map(|event| match event {
            Event::Dispatched { task, session } if task == name => Some(session),
            _ => None,
        });
        let reported = session.is_some_and(|session| events.iter().any(|event| matches!(event, Event::Report { session: from, .. } if from == session)));
        let state = match session {
            _ if reported => "reported".to_string(),
            Some(_) => "running".to_string(),
            None => format!("waits on {}", after.join(", ")),
        };
        tasks.push((name.clone(), state));
    }
    Details { parent, children, forks, tasks }
}

impl Overview {
    pub fn new(thread: Entity<ThreadView>, cx: &mut Context<Overview>) -> Overview {
        let observed = cx.observe(&thread, |_, _, cx| cx.notify());
        Overview { thread, subagent: None, _thread: observed }
    }

    /// Follows the thread a surface shows, its subagent closed.
    pub fn set_thread(&mut self, thread: Entity<ThreadView>, cx: &mut Context<Overview>) {
        self._thread = cx.observe(&thread, |_, _, cx| cx.notify());
        (self.thread, self.subagent) = (thread, None);
        cx.notify();
    }

    pub fn show_subagent(&mut self, thread: Entity<ThreadView>, id: String, cx: &mut Context<Overview>) {
        self.set_thread(thread, cx);
        self.subagent = Some(id);
    }

    #[cfg(test)]
    pub fn subagent(&self) -> Option<&str> {
        self.subagent.as_deref()
    }

    /// The session's lists, each under its heading, an entry opening what it names.
    fn render_details(&self, cx: &mut Context<Overview>) -> AnyElement {
        let thread = self.thread.read(cx);
        let session = thread.session.read(cx);
        let store = session.store();
        let details = details(&session.meta, &store.borrow().sessions(), &session.records.iter().map(|record| &record.event).collect::<Vec<_>>());
        let reports = if session.meta.coordinator { report_files(store.borrow().coordinator_dir(&session.meta.id).join("reports")) } else { Vec::new() };
        let subagents = thread.subagents();
        let Details { parent, children, forks, tasks } = details;
        if parent.is_none() && children.is_empty() && forks.is_empty() && tasks.is_empty() && reports.is_empty() && subagents.is_empty() {
            return arc::EmptyState::new("overview-empty", IconName::Bot, "Nothing to show yet").description("Child sessions, forks, tasks and subagents of this thread show here.").into_any_element();
        }
        let muted = cx.theme().muted_foreground;
        let open = |list: &'static str, entries: Vec<(String, String)>, cx: &mut Context<Overview>| -> Vec<AnyElement> {
            let row = |(ix, (id, title)): (usize, (String, String))| {
                div()
                    .id((list, ix))
                    .text_size(TEXT)
                    .truncate()
                    .cursor_pointer()
                    .child(title)
                    .on_click(cx.listener(move |_, _, _, cx| cx.emit(OverviewEvent::OpenSession(id.clone()))))
                    .into_any_element()
            };
            entries.into_iter().enumerate().map(row).collect()
        };
        let subagent_rows: Vec<AnyElement> = subagents
            .into_iter()
            .enumerate()
            .map(|(ix, (id, title))| {
                div()
                    .id(("subagent", ix))
                    .text_size(TEXT)
                    .truncate()
                    .cursor_pointer()
                    .child(title)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.subagent = Some(id.clone());
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect();
        let task_rows: Vec<AnyElement> = tasks
            .into_iter()
            .map(|(name, state)| h_flex().gap_2().text_size(TEXT).child(div().flex_1().min_w_0().truncate().child(name)).child(div().text_color(muted).child(state)).into_any_element())
            .collect();
        let report_rows: Vec<AnyElement> = reports.into_iter().map(|name| div().text_size(TEXT).truncate().child(name).into_any_element()).collect();
        let sections = [
            ("Parent", open("parent", parent.into_iter().collect(), cx)),
            ("Child sessions", open("child", children, cx)),
            ("Forks and side chats", open("fork", forks, cx)),
            ("Tasks", task_rows),
            ("Reports", report_rows),
            ("Subagents", subagent_rows),
        ];
        let sections =
            sections.into_iter().filter(|(_, rows)| !rows.is_empty()).map(|(heading, rows)| v_flex().gap_1().child(div().text_xs().font_semibold().text_color(muted).child(heading)).children(rows));
        v_flex().gap_4().p_3().children(sections).into_any_element()
    }
}

/// The file names in a coordinator's `reports/`, sorted: its artifacts.
fn report_files(dir: PathBuf) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir).into_iter().flatten().filter_map(|entry| entry.ok()?.file_name().into_string().ok()).collect();
    names.sort();
    names
}

impl Render for Overview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Overview>) -> impl IntoElement {
        let timeline = self.subagent.as_deref().and_then(|id| self.thread.read(cx).render_timeline(id, cx));
        let content = timeline.unwrap_or_else(|| self.render_details(cx));
        div().id("overview").size_full().overflow_y_scroll().bg(cx.theme().background).child(content)
    }
}

#[cfg(test)]
mod tests {
    use super::{Details, details};
    use crate::event::Event;
    use crate::store::SessionMeta;

    fn session(id: &str, change: impl FnOnce(&mut SessionMeta)) -> SessionMeta {
        let mut meta = SessionMeta { id: id.into(), title: id.into(), ..Default::default() };
        change(&mut meta);
        meta
    }

    #[test]
    fn a_session_lists_its_child_and_its_fork_and_its_tasks() {
        let sessions = [session("main", |_| {}), session("kid", |meta| meta.parent = "main".into()), session("copy", |meta| meta.forked_from = "main".into()), session("other", |_| {})];
        let events = [
            Event::Task { name: "schema".into(), after: Vec::new(), prompt: String::new() },
            Event::Task { name: "api".into(), after: vec!["schema".into()], prompt: String::new() },
            Event::Dispatched { task: "schema".into(), session: "kid".into() },
        ];
        let listed = details(&sessions[0], &sessions, &events.iter().collect::<Vec<_>>());
        let entry = |id: &str| (id.to_string(), id.to_string());
        assert_eq!(
            listed,
            Details { parent: None, children: vec![entry("kid")], forks: vec![entry("copy")], tasks: vec![("schema".into(), "running".into()), ("api".into(), "waits on schema".into())] }
        );
        assert_eq!(details(&sessions[1], &sessions, &[]).parent, Some(entry("main")));
    }
}
