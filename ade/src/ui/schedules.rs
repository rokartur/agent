//! The schedules page: each schedule with its cron fields, next run and switches, and the form that adds one. The
//! schedules live in the store (`schedules.json`); the window's timer runs them.

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::base::Disableable as _;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{ActiveTheme as _, IconName, Sizable as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::*;

use crate::store::{Store, now_ms};
use crate::ui::arc::{self, TEXT, Variant};
use crate::wake::{Cron, Schedule};

pub enum SchedulesEvent {
    RunNow(String),
    Close,
}

impl EventEmitter<SchedulesEvent> for SchedulesPage {}

pub struct SchedulesPage {
    store: Rc<RefCell<Store>>,
    name: Entity<InputState>,
    cron: Entity<InputState>,
    prompt: Entity<InputState>,
    precheck: Entity<InputState>,
    /// The folder a new schedule runs in, and the agent it runs: the shown session's.
    project: String,
    command: Vec<String>,
    reuse: bool,
    coordinator: bool,
    error: Option<SharedString>,
}

impl SchedulesPage {
    pub fn new(store: Rc<RefCell<Store>>, project: String, command: Vec<String>, window: &mut Window, cx: &mut Context<SchedulesPage>) -> SchedulesPage {
        let mut input = |placeholder: &'static str, cx: &mut Context<SchedulesPage>| cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        SchedulesPage {
            name: input("Name, such as Nightly triage", cx),
            cron: input("Cron fields, such as 0 9 * * 1-5", cx),
            prompt: input("Prompt for each run", cx),
            precheck: input("Precheck command (optional): a run waits for it to exit 0", cx),
            store,
            project,
            command,
            reuse: false,
            coordinator: false,
            error: None,
        }
    }

    /// Adds the schedule the form describes; a cron line that does not parse is named instead.
    pub fn add(&mut self, window: &mut Window, cx: &mut Context<SchedulesPage>) {
        let value = |input: &Entity<InputState>, cx: &App| input.read(cx).value().trim().to_string();
        let (name, cron, prompt, precheck) = (value(&self.name, cx), value(&self.cron, cx), value(&self.prompt, cx), value(&self.precheck, cx));
        if let Err(error) = Cron::parse(&cron) {
            self.error = Some(error.into());
            return cx.notify();
        }
        if prompt.is_empty() {
            self.error = Some("Write the prompt each run sends.".into());
            return cx.notify();
        }
        let now = now_ms();
        let schedule = Schedule {
            id: format!("{now:x}"),
            name: if name.is_empty() { prompt.lines().next().unwrap_or("").chars().take(40).collect() } else { name },
            cron,
            prompt,
            project: self.project.clone(),
            command: self.command.clone(),
            precheck,
            reuse: self.reuse,
            coordinator: self.coordinator,
            session: String::new(),
            enabled: true,
            created: now,
            ran: 0,
        };
        let mut schedules = self.store.borrow().schedules().to_vec();
        schedules.push(schedule);
        self.save(schedules, cx);
        for input in [&self.name, &self.cron, &self.prompt, &self.precheck] {
            input.update(cx, |input, cx| input.set_value("", window, cx));
        }
    }

    fn change(&mut self, id: &str, change: impl FnOnce(&mut Vec<Schedule>, usize), cx: &mut Context<SchedulesPage>) {
        let mut schedules = self.store.borrow().schedules().to_vec();
        let Some(at) = schedules.iter().position(|schedule| schedule.id == id) else { return };
        change(&mut schedules, at);
        self.save(schedules, cx);
    }

    fn save(&mut self, schedules: Vec<Schedule>, cx: &mut Context<SchedulesPage>) {
        self.error = self.store.borrow_mut().save_schedules(schedules).err().map(SharedString::from);
        cx.notify();
    }

    fn render_row(&self, schedule: &Schedule, cx: &mut Context<SchedulesPage>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let next = Cron::parse(&schedule.cron).ok().and_then(|cron| cron.next_after(now_ms().max(schedule.ran)));
        let when = match (schedule.enabled, next) {
            (false, _) => "Off".to_string(),
            (true, Some(next)) => format!("Next in {}", until(next)),
            (true, None) => "Never due".to_string(),
        };
        let last = if schedule.ran == 0 { "Not run yet".to_string() } else { format!("Last ran {} ago", crate::ui::sidebar::ago(schedule.ran)) };
        let kind = match (schedule.reuse, schedule.coordinator) {
            (true, _) => "Loop: one session",
            (false, true) => "Coordinator each run",
            (false, false) => "New session each run",
        };
        let project = crate::ui::projects::label_of(&schedule.project, &self.store.borrow().root);
        let (toggle, run, delete) = (schedule.id.clone(), schedule.id.clone(), schedule.id.clone());
        arc::card(cx)
            .p_3()
            .gap_1()
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        Checkbox::new(SharedString::from(format!("schedule-on-{}", schedule.id)))
                            .checked(schedule.enabled)
                            .accessibility_label(format!("Run {}", schedule.name))
                            .on_click(cx.listener(move |this, _, _, cx| this.change(&toggle, |schedules, at| schedules[at].enabled ^= true, cx))),
                    )
                    .child(div().flex_1().min_w_0().truncate().font_medium().text_size(TEXT).child(schedule.name.clone()))
                    .child(
                        arc::button(SharedString::from(format!("schedule-run-{}", schedule.id)), Variant::Secondary, "Run now")
                            .on_click(cx.listener(move |_, _, _, cx| cx.emit(SchedulesEvent::RunNow(run.clone())))),
                    )
                    .child(
                        arc::icon_button(SharedString::from(format!("schedule-delete-{}", schedule.id)), Variant::Ghost, IconName::Delete, "Delete")
                            .on_click(cx.listener(move |this, _, _, cx| this.change(&delete, |schedules, at| drop(schedules.remove(at)), cx))),
                    ),
            )
            .child(div().text_xs().text_color(theme.muted_foreground).child(format!("{} in {project}, {kind}. {when}. {last}.", schedule.cron)))
            .child(div().text_xs().truncate().text_color(theme.muted_foreground).child(schedule.prompt.clone()))
    }
}

/// `5m`, `3h`, `2d` until `at`.
fn until(at: u64) -> String {
    let minutes = at.saturating_sub(now_ms()).div_ceil(60_000);
    match minutes {
        m if m < 60 => format!("{m}m"),
        m if m < 60 * 24 => format!("{}h", m / 60),
        m => format!("{}d", m / 60 / 24),
    }
}

impl Render for SchedulesPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<SchedulesPage>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let schedules = self.store.borrow().schedules().to_vec();
        let rows: Vec<_> = schedules.iter().map(|schedule| self.render_row(schedule, cx)).collect();
        let (store, page) = (self.store.clone(), cx.entity().downgrade());
        let project = arc::button("schedule-project", Variant::Ghost, crate::ui::projects::label_of(&self.project, &self.store.borrow().root)).dropdown_menu(move |mut menu, _, _| {
            for (name, path) in crate::ui::projects::named(&store.borrow()) {
                let page = page.clone();
                menu = menu.item(PopupMenuItem::new(name).on_click(move |_, _, cx| {
                    let _ = page.update(cx, |page, cx| {
                        page.project = path.clone();
                        cx.notify();
                    });
                }));
            }
            menu
        });
        let form = arc::card(cx)
            .p_3()
            .gap_2()
            .child(div().font_medium().text_size(TEXT).child("New schedule"))
            .child(Input::new(&self.name).small())
            .child(h_flex().gap_2().child(div().w(px(220.)).child(Input::new(&self.cron).small())).child(div().text_xs().text_color(theme.muted_foreground).child("in")).child(project))
            .child(Input::new(&self.prompt).small())
            .child(Input::new(&self.precheck).small())
            .child(
                h_flex()
                    .gap_4()
                    .child(Checkbox::new("schedule-reuse").label("Reuse one session (a loop or a heartbeat)").checked(self.reuse).on_click(cx.listener(|this, _, _, cx| {
                        this.reuse ^= true;
                        cx.notify();
                    })))
                    .child(Checkbox::new("schedule-coordinator").label("Run as a coordinator (a bot with a persona)").checked(self.coordinator).on_click(cx.listener(|this, _, _, cx| {
                        this.coordinator ^= true;
                        cx.notify();
                    }))),
            )
            .child(h_flex().child(arc::button("schedule-add", Variant::Primary, "Add schedule").disabled(self.project.is_empty()).on_click(cx.listener(|this, _, window, cx| this.add(window, cx)))));
        let header = h_flex()
            .gap_2()
            .child(div().flex_1().text_lg().font_semibold().child("Schedules"))
            .child(div().text_xs().text_color(theme.muted_foreground).child("Run while ADE is open; a run missed while it was closed runs once at the next start."))
            .child(arc::button("close-schedules", Variant::Ghost, "Done").on_click(cx.listener(|_, _, _, cx| cx.emit(SchedulesEvent::Close))));
        v_flex()
            .id("schedules-page")
            .size_full()
            .p_4()
            .gap_3()
            .overflow_y_scroll()
            .child(header)
            .child(form)
            .children(self.error.clone().map(|error| div().text_size(TEXT).text_color(theme.danger).child(error)))
            .children(rows)
    }
}
