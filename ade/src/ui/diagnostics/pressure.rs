//! What this computer, and the linked ones whose sessions are open, run short of: a warning in the sidebar that says
//! what to do about it, offers to stop an agent that takes much, and can be put away for a while.

use std::collections::HashMap;
use std::rc::{Rc, Weak};
use std::time::Duration;

use ade_host::diagnostics::pressure::{HostPressure, PressureAgent, PressureKind, host_pressure};
use ade_host::linked_hosts::{Status, linked_hosts_view};
use gpui_kit::component::scroll::ScrollbarAxis;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, Entity, Global, Role, SharedString, Subscription, Task, WeakEntity, Window, div, px};

use super::parts::now;
use super::pressure_model::{self as model, Hidden, Hiding, Warning};
use crate::i18n::tr;
use crate::look::{look, page_px, radius, text};
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::overlay::Popup;
use crate::ui::kit::popover::Popover;
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::tooltip::Tooltip;
use crate::ui::settings::layout::press;
use crate::{host, storage};

const BEAT: Duration = Duration::from_secs(5);

/// What this computer is short of, read every five seconds while anyone holds it.
pub struct Local {
    pub pressure: Option<Rc<HostPressure>>,
    _beat: Task<()>,
}

#[derive(Default)]
struct Kept {
    local: Option<WeakEntity<Local>>,
    /// The linked computers whose sessions are open.
    watched: Vec<(String, Weak<()>)>,
}

impl Global for Kept {}

pub fn local(cx: &mut App) -> Entity<Local> {
    if let Some(local) = cx.default_global::<Kept>().local.as_ref().and_then(WeakEntity::upgrade) {
        return local;
    }
    let local = cx.new(|cx| {
        let _beat = cx.spawn(async move |local: WeakEntity<Local>, cx| {
            loop {
                let Ok(asked) = local.update(cx, |_, cx| host::call(|app| host_pressure(app, None), cx)) else { return };
                let answer = asked.await.ok().map(Rc::new);
                let _ = local.update(cx, |local, cx| {
                    local.pressure = answer;
                    cx.notify();
                });
                cx.background_executor().timer(BEAT).await;
            }
        });
        Local { pressure: None, _beat }
    });
    cx.default_global::<Kept>().local = Some(local.downgrade());
    local
}

/// Reads the load of a linked computer too for as long as the answer is held. Only its open sessions do this: reading
/// the load of an idle link would renew its 30-day lease.
pub fn watch(link: &str, cx: &mut App) -> Rc<()> {
    let held = Rc::new(());
    cx.default_global::<Kept>().watched.push((link.into(), Rc::downgrade(&held)));
    held
}

fn watched(cx: &mut App) -> Vec<String> {
    let kept = cx.default_global::<Kept>();
    kept.watched.retain(|(_, held)| held.strong_count() > 0);
    let mut links: Vec<String> = kept.watched.iter().map(|(link, _)| link.clone()).collect();
    links.sort_unstable();
    links.dedup();
    links
}

fn title(kind: PressureKind) -> &'static str {
    match kind {
        PressureKind::Memory => "Low on memory",
        PressureKind::Disk => "Almost out of disk space",
        PressureKind::Cpu => "Machine overloaded",
        PressureKind::Io => "Disk I/O waits",
    }
}

fn explain(kind: PressureKind) -> &'static str {
    match kind {
        PressureKind::Memory => "Close unused applications or stop an agent to free memory.",
        PressureKind::Disk => "Free up space on the volume holding Agent data or worktrees.",
        PressureKind::Cpu => "Tasks are waiting for CPU time. Consider moving work to another computer.",
        PressureKind::Io => "Tasks are waiting for disk reads or writes.",
    }
}

/// Force stops the turn, the second, of a session; whoever shows the warnings asks first.
pub type Stop = Rc<dyn Fn(String, String, &mut Window, &mut App)>;

/// The sessions on this computer whose agents use much of it.
pub fn pressed_sessions(cx: &App) -> Vec<String> {
    let local = cx.try_global::<Kept>().and_then(|kept| kept.local.as_ref()?.upgrade());
    local.and_then(|local| local.read(cx).pressure.clone()).map(|pressure| pressure.agents.iter().map(|agent| agent.session.clone()).collect()).unwrap_or_default()
}

/// The sign that this computer or a linked one runs low, with what helps; None while all is well. `titles` names the
/// sessions the caller knows.
pub fn host_warnings(titles: &dyn Fn(&str) -> Option<String>, stop: Stop, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let warnings = window.use_keyed_state("host warnings", cx, |_, cx| HostWarnings::new(cx));
    let known = warnings.read(cx).local.read(cx).pressure.clone();
    let titles = known.iter().flat_map(|pressure| &pressure.agents).filter_map(|agent| Some((agent.session.clone(), titles(&agent.session)?.into()))).collect();
    let any = warnings.update(cx, |warnings, cx| {
        (warnings.titles, warnings.stop) = (titles, Some(stop));
        warnings.read(cx)
    });
    any.then(|| warnings.into_any_element())
}

/// The warning's button in the sidebar. Nothing shows while nothing is short.
struct HostWarnings {
    local: Entity<Local>,
    linked: Vec<Warning>,
    hidden: Vec<Hidden>,
    /// Those neither well nor put away.
    shown: Vec<Warning>,
    open: bool,
    titles: HashMap<String, SharedString>,
    stop: Option<Stop>,
    /// Draws again when a hidden notice is due.
    due: Option<(u64, Task<()>)>,
    _beat: Task<()>,
    _changes: [Subscription; 2],
}

fn stored(cx: &App) -> Vec<Hidden> {
    model::read(&storage::get(model::KEY, cx).unwrap_or_default())
}

impl HostWarnings {
    fn new(cx: &mut Context<HostWarnings>) -> HostWarnings {
        let local = local(cx);
        let _changes = [
            cx.observe(&local, |_, _, cx| cx.notify()),
            storage::observe(model::KEY, cx, |warnings: &mut HostWarnings, _, cx| {
                warnings.hidden = stored(cx);
                cx.notify();
            }),
        ];
        let _beat = cx.spawn(async move |warnings, cx| {
            loop {
                let Ok(asked) = warnings.update(cx, |_, cx| linked(cx)) else { return };
                let linked = asked.await;
                let _ = warnings.update(cx, |warnings: &mut HostWarnings, cx| {
                    if !(warnings.linked.is_empty() && linked.is_empty()) {
                        warnings.linked = linked;
                        cx.notify();
                    }
                });
                cx.background_executor().timer(BEAT).await;
            }
        });
        HostWarnings { local, linked: Vec::new(), hidden: stored(cx), shown: Vec::new(), open: false, titles: HashMap::new(), stop: None, due: None, _beat, _changes }
    }

    /// Looks at what is short now, and says whether there is anything to show.
    fn read(&mut self, cx: &mut Context<HostWarnings>) -> bool {
        let here = self.local.read(cx).pressure.as_ref().map(|pressure| Warning { host: "local".into(), label: tr("This computer", cx).into(), pressure: pressure.as_ref().clone() });
        let reports: Vec<Warning> = here.into_iter().chain(self.linked.iter().cloned()).collect();
        let at = now();
        self.shown = model::visible(&reports, &self.hidden, at);
        self.wait(at, cx);
        self.open &= !self.shown.is_empty();
        !self.shown.is_empty()
    }

    fn hide(&mut self, shown: &[Warning], choice: Hiding, cx: &mut Context<HostWarnings>) {
        self.hidden = model::dismiss(std::mem::take(&mut self.hidden), shown, choice, now(), model::tomorrow(jiff::Zoned::now()));
        self.open = false;
        storage::save(model::KEY, &self.hidden, cx);
        cx.notify();
    }

    fn wait(&mut self, now: u64, cx: &mut Context<HostWarnings>) {
        let next = model::next(&self.hidden, now);
        if self.due.as_ref().map(|(at, _)| *at) == next {
            return;
        }
        self.due = next.map(|at| {
            let task = cx.spawn(async move |warnings, cx| {
                cx.background_executor().timer(Duration::from_millis(at - now + 1)).await;
                let _ = warnings.update(cx, |_, cx| cx.notify());
            });
            (at, task)
        });
    }
}

/// What the linked computers with open sessions are short of.
fn linked(cx: &mut App) -> Task<Vec<Warning>> {
    let watched = watched(cx);
    if watched.is_empty() {
        return Task::ready(Vec::new());
    }
    host::call(
        move |app| async move {
            let Ok(hosts) = linked_hosts_view(app.state()).await else { return Vec::new() };
            let mut warnings = Vec::new();
            if !hosts.enabled || !hosts.locked.is_empty() {
                return warnings;
            }
            for link in hosts.links.into_iter().filter(|link| link.status == Status::Reachable && watched.contains(&link.id)) {
                if let Ok(pressure) = host_pressure(app.clone(), Some(link.id)).await {
                    // Its agents belong to its own window.
                    warnings.push(Warning { host: link.environment, label: link.label, pressure: HostPressure { agents: Vec::new(), ..pressure } });
                }
            }
            warnings
        },
        cx,
    )
}

fn agent(at: usize, agent: PressureAgent, name: SharedString, warnings: WeakEntity<HostWarnings>, cx: &App) -> Div {
    let look = look(cx);
    let (secondary, danger) = (look.text_secondary, look.danger);
    let mebibytes = (agent.bytes as f64 / 1_048_576.).round();
    let uses = format!("{mebibytes} MiB · {}% CPU", agent.cpu.round());
    let words = div().flex().flex_col().min_w_0().flex_1().child(div().truncate().child(name)).child(text(div(), 400, 12., 16.).text_color(secondary).child(uses));
    let stop = Button::new(("force-stop", at)).size_of(Size::Sm).variant(Variant::Ghost).label(tr("Force stop", cx)).text_color(danger).on_click(move |_, window, cx| {
        let Ok(stop) = warnings.update(cx, |warnings, cx| {
            warnings.open = false;
            cx.notify();
            warnings.stop.clone()
        }) else {
            return;
        };
        if let Some(stop) = stop {
            stop(agent.session.clone(), agent.turn.clone(), window, cx);
        }
    });
    div().flex().items_center().gap(px(8.)).child(words).child(stop)
}

fn report(warning: &Warning, titles: &HashMap<String, SharedString>, warnings: &WeakEntity<HostWarnings>, cx: &mut App) -> AnyElement {
    let secondary = look(cx).text_secondary;
    let notices = warning.pressure.notices.iter().map(|notice| {
        let words = text(div(), 400, 12., 16.).text_color(secondary).child(tr(explain(notice.kind), cx));
        div().child(text(div(), 500, 14., 20.).child(tr(title(notice.kind), cx))).child(words)
    });
    let notices: Vec<Div> = notices.collect();
    // Stopping an agent helps with memory and the processor alone.
    let helps = warning.pressure.notices.iter().any(|notice| matches!(notice.kind, PressureKind::Memory | PressureKind::Cpu));
    let mut agents = Vec::new();
    for (at, of) in warning.pressure.agents.iter().enumerate().filter(|_| helps) {
        if let Some(title) = titles.get(&of.session) {
            agents.push(agent(at, of.clone(), title.clone(), warnings.clone(), cx));
        }
    }
    let name = text(div(), 400, 12., 16.).truncate().text_color(secondary).child(warning.label.clone());
    let id = SharedString::from(warning.host.clone());
    div().id(id).role(Role::Group).aria_label(warning.label.clone()).flex().flex_col().gap(px(8.)).child(name).children(notices).children(agents).into_any_element()
}

impl Render for HostWarnings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<HostWarnings>) -> impl IntoElement {
        let shown = self.shown.clone();
        let label = shown.iter().map(|warning| {
            let kinds: Vec<SharedString> = warning.pressure.notices.iter().map(|notice| tr(title(notice.kind), cx)).collect();
            format!("{} · {}", warning.label, kinds.join(", "))
        });
        let label: SharedString = label.collect::<Vec<_>>().join(" · ").into();
        let (warning, over) = (look(cx).warning, look(cx).surface_muted);
        let trigger = press("host-pressure", label.clone(), radius::LG, 1., window, cx).flex().items_center().justify_center().size(page_px(28., cx));
        let trigger = trigger.text_color(warning).hover(move |style| style.bg(over)).child(icon("triangle-alert", 16.));
        let (page, change) = (cx.weak_entity(), cx.weak_entity());
        let titles = self.titles.clone();
        let popover = Popover::new("host-warnings")
            .open(self.open)
            .on_change(move |open, _, cx| {
                let _ = change.update(cx, |warnings, cx| {
                    warnings.open = open;
                    cx.notify();
                });
            })
            .trigger(move |at| Tooltip::text(label).on(trigger.track_focus(&at.focus)))
            .content(move |_: &Entity<Popup>, window, cx| {
                let reports: Vec<AnyElement> = shown.iter().map(|warning| report(warning, &titles, &page, cx)).collect();
                let choices = [(Hiding::UntilClear, "clear", "Until it clears"), (Hiding::Hour, "hour", "For 1 hour"), (Hiding::Tomorrow, "tomorrow", "Until tomorrow")];
                let lasting = model::can_hide_until_clear(&shown);
                let choices = choices.into_iter().filter(|(choice, ..)| lasting || *choice != Hiding::UntilClear).map(|(choice, id, label)| {
                    let (page, shown) = (page.clone(), shown.clone());
                    Button::new(id).variant(Variant::Ghost).size_of(Size::Sm).label(tr(label, cx)).w_full().on_click(move |_, _, cx| {
                        let _ = page.update(cx, |warnings, cx| warnings.hide(&shown, choice, cx));
                    })
                });
                let choices: Vec<Button> = choices.collect();
                let line = look(cx).border;
                let hide = div().id("dismiss").role(Role::Group).aria_label(tr("Dismiss notice", cx)).flex().flex_col().gap(px(4.)).border_t_1().border_color(line).pt(px(8.)).children(choices);
                let highest = f32::from(window.viewport_size().height) * 0.7;
                let body = text(div(), 400, 14., 20.).flex().flex_col().gap(px(12.)).p(px(8.)).children(reports).child(hide);
                ScrollArea::plain("reports", ScrollbarAxis::Vertical).w(px(288.)).max_h(px(highest)).child(body)
            });
        div().child(popover)
    }
}
