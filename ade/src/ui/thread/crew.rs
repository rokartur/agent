//! The crew of a coordinator, in a pill over its conversation: the open question with its answers, else how far the tasks
//! are. Unfolded it lists the tasks, each a way to its session.

use std::collections::HashMap;

use ade_core::event::Event;
use ade_core::sidebar::{Status, View};
use ade_host::sidebar::Listing;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, Render, Role, SharedString, Subscription, Window, div, px};

use super::controls::plain_button;
use super::conversation::Conversation;
use crate::i18n::{tr, tr_with};
use crate::look::{look, page, radius};
use crate::query::{self, Held};
use crate::ui::composer::attachments::Attachment;
use crate::ui::composer::pill::Pill;
use crate::ui::composer::queue::{Queue, queue_of};
use crate::ui::composer::view;
use crate::ui::data;
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::nav::{self, Go};
use crate::ui::sidebar::marks::{status_glyph, status_label};

#[derive(Clone, Debug, PartialEq)]
struct Task {
    name: String,
    after: Vec<String>,
    /// The crew session it was given to.
    session: Option<String>,
    reported: bool,
}

/// A question to the user; `number` tells it from the ones before.
#[derive(Clone, Debug, PartialEq)]
struct Gate {
    number: usize,
    question: String,
    options: Vec<String>,
}

/// What a coordinator's records say of its crew.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Crew {
    tasks: Vec<Task>,
    gate: Option<Gate>,
    asked: usize,
}

impl Crew {
    pub fn apply(&mut self, event: &Event) {
        match event {
            Event::Task { name, after, .. } => self.tasks.push(Task { name: name.clone(), after: after.clone(), session: None, reported: false }),
            Event::Dispatched { task, session } => {
                if let Some(task) = self.tasks.iter_mut().find(|each| each.name == *task) {
                    task.session = Some(session.clone());
                }
            }
            Event::Report { session, .. } => {
                if let Some(task) = self.tasks.iter_mut().find(|each| each.session.as_ref() == Some(session)) {
                    task.reported = true;
                }
            }
            Event::Gate { question, options } => {
                self.asked += 1;
                self.gate = Some(Gate { number: self.asked, question: question.clone(), options: options.clone() });
            }
            Event::Decided => self.gate = None,
            _ => {}
        }
    }

    /// A question is open or a task has not reported yet.
    pub fn goes_on(&self) -> bool {
        self.gate.is_some() || self.tasks.iter().any(|task| !task.reported)
    }

    /// The tasks `task` still waits on.
    fn before<'a>(&self, task: &'a Task) -> Vec<&'a str> {
        let done = |name: &str| self.tasks.iter().any(|each| each.name == name && each.reported);
        task.after.iter().map(String::as_str).filter(|name| !done(name)).collect()
    }
}

/// Where a task stands: None while it has no session.
fn standing(task: &Task, sessions: &HashMap<&str, Status>) -> Option<Status> {
    let session = task.session.as_deref()?;
    Some(match sessions.get(session) {
        _ if task.reported => Status::Done,
        Some(status @ (Status::NeedsYou | Status::Failed | Status::Working | Status::Starting | Status::Waiting)) => *status,
        // It ended without a report: it was stopped, or is no longer listed.
        _ => Status::Idle,
    })
}

/// How many tasks stand where, what needs the user first; nothing of what no task is.
fn counts(standings: &[Option<Status>]) -> Vec<(&'static str, usize)> {
    let word = |standing: &Option<Status>| match standing {
        Some(Status::NeedsYou) => "{count} waiting for you",
        Some(Status::Failed) => "{count} failed",
        Some(Status::Working | Status::Starting | Status::Waiting) => "{count} working",
        Some(Status::Done) => "{count} done",
        Some(Status::Idle | Status::Asleep) => "{count} idle",
        None => "{count} queued",
    };
    let of = |wanted| standings.iter().filter(|standing| word(standing) == wanted).count();
    ["{count} waiting for you", "{count} failed", "{count} working", "{count} idle", "{count} queued", "{count} done"]
        .map(|word| (word, of(word)))
        .into_iter()
        .filter(|(_, count)| *count > 0)
        .collect()
}

pub struct CrewPill {
    conversation: Entity<Conversation>,
    queue: Entity<Queue<Attachment>>,
    listing: Held<Listing>,
    /// The number of the question that was open at the last look.
    gate: Option<usize>,
    open: bool,
    /// The question an answer is on its way to.
    answering: Option<usize>,
    _heard: [Subscription; 3],
}

impl CrewPill {
    pub fn new(conversation: Entity<Conversation>, cx: &mut Context<CrewPill>) -> CrewPill {
        let id = conversation.read(cx).id.clone();
        let queue = queue_of(&id, cx);
        // The sidebar's own list leaves out the crew that works quietly.
        let listing = data::sidebar(View { crew_shown: vec![id], show_hidden: true, ..View::default() }, cx);
        let heard = [
            cx.observe(&conversation, |this, _, cx| {
                this.follow(cx);
                cx.notify();
            }),
            cx.observe(&queue, |_, _, cx| cx.notify()),
            query::watch(&listing, cx),
        ];
        let mut pill = CrewPill { conversation, queue, listing, gate: None, open: false, answering: None, _heard: heard };
        pill.follow(cx);
        pill
    }

    fn crew<'a>(&self, cx: &'a App) -> &'a Crew {
        &self.conversation.read(cx).shown.thread.crew
    }

    /// A new question unfolds the pill, and its answer folds it again.
    fn follow(&mut self, cx: &App) {
        let gate = self.crew(cx).gate.as_ref().map(|gate| gate.number);
        if gate != self.gate {
            (self.gate, self.open) = (gate, gate.is_some());
        }
    }

    /// An answer is on its way, or waits for the turn to end.
    fn answered(&self, gate: &Gate, cx: &App) -> bool {
        self.answering == Some(gate.number) || self.queue.read(cx).entries.iter().any(|entry| gate.options.contains(&entry.text))
    }

    fn answer(&mut self, number: usize, option: String, window: &mut Window, cx: &mut Context<CrewPill>) {
        // The question may have been answered since the button was drawn.
        let Some(gate) = self.crew(cx).gate.clone().filter(|gate| gate.number == number) else { return };
        if self.answered(&gate, cx) {
            return;
        }
        let id = self.conversation.read(cx).id.clone();
        let Some(composer) = view::shown(&id, Some(window.window_handle().window_id()), cx) else { return };
        self.answering = Some(number);
        cx.notify();
        let this = cx.weak_entity();
        let taken = move |cx: &mut App| {
            let _ = this.update(cx, |this, cx| {
                this.answering = this.answering.filter(|answering| *answering != number);
                cx.notify();
            });
        };
        composer.update(cx, |composer, cx| composer.answer(option, taken, window, cx));
    }

    fn question(&self, gate: &Gate, cx: &mut Context<CrewPill>) -> AnyElement {
        let muted = look(cx).text_secondary;
        let words = page::text(div(), 400, 13., 20.).px(px(4.)).child(SharedString::from(gate.question.clone()));
        let words = ScrollArea::plain("crew-question", gpui_kit::base::ScrollbarAxis::Vertical).name(tr("Needs your decision", cx)).max_h(px(160.)).child(words);
        let answered = self.answered(gate, cx);
        let number = gate.number;
        let options = gate.options.iter().enumerate().map(|(at, option)| {
            let text = option.clone();
            let pick = cx.listener(move |this, _, window, cx| this.answer(number, text.clone(), window, cx));
            Button::new(("crew-option", at)).variant(Variant::Secondary).size_of(Size::Sm).label(option.clone()).disabled(answered).on_click(pick)
        });
        let options: Vec<_> = options.collect();
        let hint = options.is_empty().then(|| div().px(px(4.)).text_color(muted).child(tr("Answer in the message field.", cx)));
        let options = (!options.is_empty()).then(|| div().flex().flex_wrap().gap(px(4.)).children(options));
        div().id("crew-gate").role(Role::Group).aria_label(tr("Needs your decision", cx)).flex().flex_col().gap(px(8.)).child(words).children(options).children(hint).into_any_element()
    }

    fn tasks(&self, crew: &Crew, standings: &[Option<Status>], cx: &App) -> AnyElement {
        let look = look(cx);
        let (muted, over) = (look.text_secondary, look.surface);
        let rows = crew.tasks.iter().zip(standings).enumerate().map(|(at, (task, standing))| {
            let glyph = match standing {
                Some(status) => status_glyph(*status, cx).into_any_element(),
                None => div().flex_none().text_color(look.text_muted).child(icon("clock", 14.)).into_any_element(),
            };
            let before = crew.before(task);
            let note = match standing {
                Some(status) => tr(status_label(*status), cx),
                None if before.is_empty() => tr("Queued", cx),
                None => tr_with("After {tasks}", &[("tasks", &before.join(", "))], cx),
            };
            let name = SharedString::from(task.name.clone());
            let words = [div().min_w_0().flex_1().truncate().child(name.clone()), div().min_w_0().max_w(px(200.)).truncate().text_color(muted).child(note)];
            // A button's own line is as low as its letters, which would cut the ones that reach below it.
            let line = |line: gpui_kit::Div| page::text(line, 400, 12., 18.).flex().w_full().min_w_0().items_center().gap(px(9.)).h(px(28.)).px(px(4.));
            let Some(session) = task.session.clone() else { return line(div()).child(glyph).children(words).into_any_element() };
            plain_button(("crew-task", at), name)
                .w_full()
                .rounded(radius::MD)
                .hover(move |row| row.bg(over))
                .child(line(div()).child(glyph).children(words))
                .on_click(move |_, window, cx| nav::go(Go::Reveal(session.clone()), window, cx))
                .into_any_element()
        });
        ScrollArea::plain("crew-tasks", gpui_kit::base::ScrollbarAxis::Vertical).name(tr("Crew tasks", cx)).max_h(px(224.)).children(rows.collect::<Vec<_>>()).into_any_element()
    }
}

impl Render for CrewPill {
    fn render(&mut self, _: &mut Window, cx: &mut Context<CrewPill>) -> impl IntoElement {
        let place = div().flex().flex_none().flex_col().w_full();
        let crew = self.crew(cx).clone();
        if !crew.goes_on() {
            return place;
        }
        let standings: Vec<_> = {
            let rows = self.listing.data(cx).into_iter().flat_map(|listing| listing.groups.iter().flat_map(|group| &group.rows));
            let sessions = rows.map(|row| (row.id.as_str(), row.status)).collect();
            crew.tasks.iter().map(|task| standing(task, &sessions)).collect()
        };
        let counts = counts(&standings).into_iter().map(|(word, count)| tr_with(word, &[("count", &count)], cx).to_string()).collect::<Vec<_>>().join(" · ");
        let warning = look(cx).warning;
        let pill = match &crew.gate {
            Some(gate) => {
                // Folded, the question stands on the line itself.
                let line = gate.question.lines().find(|line| !line.trim().is_empty()).unwrap_or_default();
                let detail = if self.open { counts } else { line.trim().to_string() };
                Pill::new("crew", tr("Needs your decision", cx)).icon_in("triangle-alert", warning).detail(Some(detail).filter(|detail| !detail.is_empty()))
            }
            None => {
                let pill = Pill::new("crew", tr("Crew", cx)).detail(Some(counts));
                if standings.contains(&Some(Status::NeedsYou)) { pill.icon_in("circle-question-mark", warning) } else { pill.icon("users") }
            }
        };
        let question = crew.gate.as_ref().map(|gate| self.question(gate, cx));
        let tasks = (!crew.tasks.is_empty()).then(|| self.tasks(&crew, &standings, cx));
        let toggle = cx.weak_entity();
        let pill = pill.drops().wide().open(self.open).on_toggle(move |_, cx| {
            let _ = toggle.update(cx, |this, cx| {
                this.open = !this.open;
                cx.notify();
            });
        });
        let panel = div().flex().flex_col().gap(px(8.)).children(question).children(tasks);
        place.px(px(16.)).py(px(8.)).child(pill.child(panel))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::rows::tests::event;
    use super::*;

    fn crew(events: &[serde_json::Value]) -> Crew {
        let mut crew = Crew::default();
        events.iter().for_each(|value| crew.apply(&event(value.clone())));
        crew
    }

    fn task(name: &str, after: &[&str]) -> serde_json::Value {
        json!({"type": "task", "name": name, "after": after, "prompt": "Go."})
    }

    fn given(task: &str) -> serde_json::Value {
        json!({"type": "dispatched", "task": task, "session": format!("{task}-session")})
    }

    fn report(task: &str) -> serde_json::Value {
        json!({"type": "report", "session": format!("{task}-session"), "title": task, "text": "Done."})
    }

    #[test]
    fn a_task_stands_where_its_session_does_until_it_reports() {
        let crew = crew(&[task("api", &[]), task("ui", &[]), task("lost", &[]), task("docs", &["api", "ui"]), given("api"), given("ui"), given("lost"), report("api")]);
        // A session that just reported may still be shown at work.
        let sessions = HashMap::from([("api-session", Status::Working), ("ui-session", Status::NeedsYou)]);
        let standings: Vec<_> = crew.tasks.iter().map(|task| standing(task, &sessions)).collect();
        assert_eq!(standings, [Some(Status::Done), Some(Status::NeedsYou), Some(Status::Idle), None]);
        assert_eq!(counts(&standings), [("{count} waiting for you", 1), ("{count} idle", 1), ("{count} queued", 1), ("{count} done", 1)]);
        assert_eq!(crew.before(&crew.tasks[3]), ["ui"]);
    }

    #[test]
    fn a_crew_goes_on_until_every_task_reported_and_no_question_is_open() {
        assert!(!Crew::default().goes_on());
        assert!(crew(&[task("api", &[]), given("api")]).goes_on());
        assert!(!crew(&[task("api", &[]), given("api"), report("api")]).goes_on());
        let gate = json!({"type": "gate", "question": "Ship it?", "options": ["Ship", "Hold"]});
        let asked = crew(&[gate.clone(), json!({"type": "decided"}), gate]);
        assert_eq!(asked.gate, Some(Gate { number: 2, question: "Ship it?".into(), options: vec!["Ship".into(), "Hold".into()] }));
        assert!(asked.goes_on());
    }

    #[test]
    fn a_question_from_before_the_options_has_none() {
        assert!(crew(&[json!({"type": "gate", "question": "Ship it?"})]).gate.unwrap().options.is_empty());
    }
}
