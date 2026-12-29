//! The sidebar's foot: Settings and the pages the user keeps there, the undo of the last action, keep awake, warnings,
//! the update pill, the bell and Projects. The list's own switches stand in a line over it (`sidebar.tsx`, `background-awake.tsx`, `bell.tsx`).

use std::time::Duration;

use ade_core::activity::{Entry, Kind};
use ade_core::sidebar::Status;
use ade_host::background::{self, Awake, BackgroundState, Pause, Schedule};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, FocusHandle, Role, SharedString, Stateful, Subscription, Task, Toggled, Window, base, div};

use super::Sidebar;
use super::facts::has_filter;
use super::header::{command_button, icon_button};
use super::marks::status_glyph;
use super::pill::Pill;
use super::prefs;
use crate::host;
use crate::i18n::{tr, tr_with};
use crate::look::page::{px, text};
use crate::look::{fade, look, radius};
use crate::query::{self, Held};
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::overlay::Popup;
use crate::ui::kit::popover::Popover;
use crate::ui::kit::{focus_ring, focus_visible, tooltip};
use crate::ui::nav::{self, Forge, Go, Page};
use crate::ui::workspace::controls::Tool;
use crate::ui::{data, diagnostics};

/// A turn's end reaches the window about when the app lets the computer sleep again, so it is asked once more after
/// this long.
const SETTLES: Duration = Duration::from_millis(1000);

const AWAKE: &str = "background-state";
const SCHEDULE: &str = "background-schedule";

pub struct Footer {
    awake: Held<BackgroundState>,
    awake_failure: Option<SharedString>,
    settles: Option<Task<()>>,
    bell: bool,
    activity: Held<Vec<Entry>>,
    pub pill: Pill,
    _heard: [Subscription; 2],
}

impl Footer {
    pub fn new(_: &mut Window, cx: &mut Context<Sidebar>) -> Footer {
        query::refresh_on("background-state", AWAKE, cx);
        let awake = query::blocking(AWAKE, |app| Ok(background::background_state(app)), cx);
        let activity = data::activity(cx);
        let heard = [query::watch(&awake, cx), query::watch(&activity, cx)];
        Footer { awake, awake_failure: None, settles: None, bell: false, activity, pill: Pill::new(cx), _heard: heard }
    }
}

/// Whether the background profile holds its probes off now, as on battery. It is read again for the next time.
pub fn background_paused(cx: &mut App) -> bool {
    let schedule: Held<Schedule> = query::query(SCHEDULE, background::background_schedule, cx);
    let paused = schedule.data(cx).is_some_and(|schedule| schedule.paused != Pause::No);
    schedule.update(cx, |query, cx| query.refetch(cx));
    paused
}

/// The ring of a button that is built where no window is at hand.
#[derive(IntoElement)]
pub struct Ring(pub FocusHandle);

impl RenderOnce for Ring {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let shown = focus_visible(&self.0, window);
        div().absolute().inset_0().children(shown.then(|| focus_ring(radius::MD, 0., 1., cx)))
    }
}

/// What the keep awake button does now, and what a click does.
fn awake_title(awake: &Awake) -> &'static str {
    match awake {
        Awake { locked: true, enabled: true, .. } => "Keeps the computer awake while agents work. The machine's policy sets this, so it cannot be changed here.",
        Awake { locked: true, .. } => "The computer may sleep while agents work. The machine's policy sets this, so it cannot be changed here.",
        Awake { enabled: false, .. } => "The computer may sleep while agents work. Click to keep it awake.",
        Awake { held: true, .. } => "Keeping the computer awake while agents work. Click to let it sleep.",
        Awake { running: 1.., .. } => "Agent could not keep the computer awake. Its log says why. Click to turn this off.",
        _ => "Keeps the computer awake while agents work. Click to let it sleep.",
    }
}

/// What the bell lists: what needs the user, then the other news.
fn waiting(entries: &[Entry]) -> Vec<Entry> {
    let unread = || entries.iter().filter(|entry| entry.unread);
    unread().filter(|entry| entry.kind == Kind::NeedsYou).chain(unread().filter(|entry| entry.kind != Kind::NeedsYou)).cloned().collect()
}

impl Sidebar {
    /// The list's own switches.
    pub fn switches(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let view = &self.view;
        let chips = self.chips || has_filter(view);
        let (by_project, archived, hidden) = (view.by_project, view.show_archived, view.show_hidden);
        let schedules = |_: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut App| nav::go(Go::Page(Page::Settings(Some("Scheduled tasks".into()))), window, cx);
        let history = |_: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut App| nav::go(Go::Page(Page::Settings(Some("/settings/projects#import-projects".into()))), window, cx);
        let buttons = [
            icon_button("by-project", if by_project { "Sort by attention" } else { "Group by project" }, "folder", by_project, window, cx)
                .on_click(cx.listener(|sidebar, _, window, cx| sidebar.show(|view| view.by_project = !view.by_project, window, cx))),
            command_button("schedules", "Show schedules", "calendar", "ade::ShowSchedules", window, cx).on_click(schedules),
            command_button("history", "Import Claude Code or Codex history", "clock", "ade::ShowHistory", window, cx).on_click(history),
            icon_button("filters", "Filters", "funnel", chips, window, cx).on_click(cx.listener(|sidebar, _, _, cx| {
                sidebar.chips = !sidebar.chips;
                cx.notify();
            })),
            icon_button("archived", if archived { "Hide archived" } else { "Show archived" }, "archive", archived, window, cx)
                .on_click(cx.listener(|sidebar, _, window, cx| sidebar.show(|view| view.show_archived = !view.show_archived, window, cx))),
            icon_button("hidden-projects", if hidden { "Hide hidden projects" } else { "Show hidden projects" }, "eye-off", hidden, window, cx)
                .on_click(cx.listener(|sidebar, _, window, cx| sidebar.show(|view| view.show_hidden = !view.show_hidden, window, cx))),
        ];
        div().id("switches").flex().flex_none().items_center().self_end().gap(px(2.)).pr(px(10.)).children(buttons)
    }

    pub fn foot(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let color = fade(look(cx).text_muted, 0.8);
        let settings = Tool::new("Settings", "settings").command("ade::OpenSettings").large().on_click(|_, window, cx| nav::go(Go::Page(Page::Settings(None)), window, cx));
        let pages: Vec<Tool> = (self.facts.prefs.navigation())
            .map(|entry| {
                let (glyph, page, command) = match entry {
                    prefs::Entry::PullRequests => ("git-pull-request-arrow", Page::Forge(Forge::PullRequests, None), "ade::ShowPullRequests"),
                    prefs::Entry::Issues => ("circle-dot", Page::Forge(Forge::Issues, None), "ade::ShowIssues"),
                    prefs::Entry::Usage => ("chart-no-axes-column", Page::Usage, "ade::ShowUsage"),
                };
                Tool::new(entry.label(), glyph).command(command).large().on_click(move |_, window, cx| nav::go(Go::Page(page.clone()), window, cx))
            })
            .collect();
        let apart = self.undo_has_line();
        let notice = self.undo_notice(window, cx);
        let (first, beside) = if apart { (notice, None) } else { (None, Some(notice.unwrap_or_else(|| div().id("no-undo").flex_1()))) };
        let actions = self.session_actions(window, cx);
        div()
            .id("sidebar-tools")
            .data("tag", "footer")
            .data("class", "sidebar-tools")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.))
            .pt(px(4.))
            .px(px(8.))
            .pb(px(8.))
            // A warning, an update or a narrow sidebar leaves no room for all of them in one line.
            .flex_wrap()
            .text_color(color)
            .children(first)
            .child(settings)
            .children(pages)
            .children(beside)
            // Their pads reach over the line, which is as high as the links.
            .child(actions.ml_auto().when(!apart, |actions| actions.h(px(32.))))
    }

    fn session_actions(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let news = waiting(self.footer.activity.data(cx).map_or(&[][..], |entries| entries));
        let awake = self.keep_awake(window, cx);
        let this = cx.weak_entity();
        let stop: diagnostics::Stop = std::rc::Rc::new(move |id, turn, window, cx| {
            let _ = this.update(cx, |sidebar, cx| {
                let title = sidebar.facts.thread(&id).map(|thread| thread.row.title.clone()).unwrap_or_default();
                sidebar.force_stop(id, &title, Some(turn), window, cx);
            });
        });
        let facts = self.facts.clone();
        let warnings = diagnostics::host_warnings(&|id| Some(facts.thread(id)?.row.title.clone()), stop, window, cx);
        let pill = self.update_pill(cx);
        let bell = self.bell(news, cx);
        let projects = command_button("projects-page", "Projects", "folder-open", "ade::ShowProjects", window, cx).on_click(|_, window, cx| nav::go(Go::Page(Page::Projects), window, cx));
        div().flex().flex_none().items_center().gap(px(2.)).children(awake).children(warnings).children(pill).child(bell).child(projects)
    }

    /// The turns that run are others now: the hold on the computer's wake is asked for now and once they settled.
    pub fn look_at_awake(&mut self, cx: &mut Context<Self>) {
        self.footer.awake.update(cx, |query, cx| query.refetch(cx));
        self.footer.settles = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SETTLES).await;
            let _ = this.update(cx, |sidebar, cx| sidebar.footer.awake.update(cx, |query, cx| query.refetch(cx)));
        }));
    }

    /// Nothing to press before the app says what the setting is.
    fn keep_awake(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let awake = self.footer.awake.data(cx)?.awake.clone();
        let failure = self.footer.awake_failure.clone();
        let title = failure.clone().unwrap_or_else(|| {
            let says = tr(awake_title(&awake), cx);
            let owner = awake.locked.then(|| ade_host::settings::managed_policy(host::state(cx))).flatten().map(|policy| policy.owner);
            owner.map_or(says.clone(), |owner| format!("{says} {}", tr_with("Managed by {organization}.", &[("organization", &owner)], cx)).into())
        });
        let focus = window.use_keyed_state("awake-focus", cx, |_, cx| cx.focus_handle()).read(cx).clone();
        let look = look(cx);
        let (over, foreground, warning, danger) = (look.surface_muted, look.foreground, look.warning, look.danger);
        let rest = if awake.enabled { foreground } else { look.text_secondary };
        let tone = failure.as_ref().map(|_| danger).or(awake.held.then_some(warning));
        let (enabled, locked) = (awake.enabled, awake.locked);
        let button = base::Button::new("keep-awake")
            .data("held", awake.held)
            .track_focus(&focus)
            .accessibility_label(tr("Keep awake while agents work", cx))
            .aria_toggled(if enabled { Toggled::True } else { Toggled::False })
            .relative()
            .flex()
            .flex_none()
            .items_start()
            .h(px(36.))
            .px(px(6.))
            .pt(px(8.))
            .rounded(radius::MD)
            .text_color(tone.unwrap_or(rest))
            .when(!enabled, |button| button.opacity(0.5))
            .when(locked, |button| button.cursor_not_allowed())
            .hover(move |button| button.bg(over).text_color(tone.unwrap_or(foreground)))
            // It keeps the focus and its tooltip, which says that the policy sets it.
            .when(!locked, |button| button.on_click(cx.listener(move |sidebar, _, _, cx| sidebar.set_awake(!enabled, cx))))
            .child(icon("sun", 16.))
            .child(Ring(focus));
        let alert = failure.map(|says| div().id("awake-failure").role(Role::Alert).aria_label(says).absolute().size_0());
        let look_again = cx.listener(|sidebar, over: &bool, _, cx| {
            if *over {
                sidebar.footer.awake.update(cx, |query, cx| query.refetch(cx));
            }
        });
        Some(div().id("awake").relative().flex_none().on_hover(look_again).child(tooltip::tip(button, title)).children(alert).into_any_element())
    }

    fn set_awake(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.footer.awake_failure = None;
        let set = host::blocking(move |app| background::background_set_keep_awake(app, enabled), cx);
        cx.spawn(async move |this, cx| {
            let set = set.await;
            let _ = this.update(cx, |sidebar, cx| {
                match set {
                    Ok(state) => query::set(AWAKE, state, cx),
                    Err(error) => sidebar.footer.awake_failure = Some(error.into()),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn bell(&self, waiting: Vec<Entry>, cx: &mut Context<Self>) -> AnyElement {
        let look = look(cx);
        let (over, foreground, color) = (look.surface_muted, look.foreground, look.text_secondary);
        let count = waiting.len();
        let name = if count == 0 { tr("Notifications", cx) } else { tr_with("Notifications, {count} waiting", &[("count", &count.to_string())], cx) };
        let title = tr("Notifications", cx);
        let shown = (count > 0).then(|| if count > 9 { "9+".to_string() } else { count.to_string() });
        let (this, panel) = (cx.weak_entity(), cx.entity());
        Popover::new("bell")
            .trigger(move |trigger| {
                let button = text(base::Button::new("notifications"), 400, 12., 16.)
                    .track_focus(&trigger.focus)
                    .accessibility_label(name)
                    .aria_expanded(trigger.open)
                    .relative()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(2.))
                    .p(px(6.))
                    .rounded(radius::MD)
                    .text_color(color)
                    .hover(move |button| button.bg(over).text_color(foreground))
                    .child(icon("bell", 16.))
                    .children(shown)
                    .child(Ring(trigger.focus));
                tooltip::tip(button, title)
            })
            .content(move |popup, window, cx| {
                let popup = popup.clone();
                panel.update(cx, |sidebar, cx| sidebar.bell_panel(&waiting, &popup, window, cx))
            })
            .name(tr("Notifications", cx))
            .open(self.footer.bell)
            .on_change(move |open, _, cx| {
                let _ = this.update(cx, |sidebar, cx| {
                    sidebar.footer.bell = open;
                    cx.notify();
                });
            })
            .into_any_element()
    }

    fn bell_panel(&self, waiting: &[Entry], popup: &gpui_kit::Entity<Popup>, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let (secondary, over) = (look(cx).text_secondary, look(cx).surface_muted);
        let lines: Vec<_> = (waiting.iter())
            .map(|entry| {
                let focus = window.use_keyed_state(SharedString::from(format!("news:{}", entry.id)), cx, |_, cx| cx.focus_handle()).read(cx).clone();
                let status = match entry.kind {
                    Kind::NeedsYou => Some(Status::NeedsYou),
                    Kind::Failed => Some(Status::Failed),
                    Kind::Finished => Some(Status::Done),
                    Kind::NewWorktree => None,
                };
                let says = tr(entry.kind.label(), cx);
                let (id, popup) = (entry.id.clone(), popup.clone());
                base::Button::new(SharedString::from(entry.id.clone()))
                    .track_focus(&focus)
                    .accessibility_label(format!("{} {says}", entry.title))
                    .relative()
                    .flex()
                    .flex_col()
                    .items_start()
                    .w_full()
                    .px(px(8.))
                    .py(px(4.))
                    .rounded(radius::MD)
                    .hover(move |line| line.bg(over))
                    .on_click(cx.listener(move |sidebar, _, window, cx| {
                        let popup = popup.clone();
                        window.defer(cx, move |window, cx| Popup::close(&popup, window, cx));
                        sidebar.open(&id, window, cx);
                    }))
                    .child(text(div(), 400, 14., 20.).w_full().truncate().child(entry.title.clone()))
                    .child(text(div(), 400, 12., 16.).flex().items_center().gap(px(4.)).text_color(secondary).children(status.map(|status| status_glyph(status, cx))).child(says))
                    .child(Ring(focus))
            })
            .collect();
        let finished: Vec<String> = waiting.iter().filter(|entry| entry.kind != Kind::NeedsYou).map(|entry| entry.id.clone()).collect();
        let (closes, leaves) = (popup.clone(), popup.clone());
        let read = Button::new("read").variant(Variant::Ghost).disabled(finished.is_empty()).label(tr("Mark all read", cx)).on_click(cx.listener(move |sidebar, _, window, cx| {
            let popup = closes.clone();
            window.defer(cx, move |window, cx| Popup::close(&popup, window, cx));
            sidebar.mark_all_read(finished.clone(), window, cx);
        }));
        let activity = Button::new("activity").variant(Variant::Ghost).label(tr("Show activity", cx)).on_click(move |_, window, cx| {
            Popup::close(&leaves, window, cx);
            nav::go(Go::Page(Page::Activity), window, cx);
        });
        let list = div().id("waiting").role(Role::List).aria_label(tr("Waiting sessions", cx)).flex().flex_col().gap(px(2.)).max_h(px(360.)).overflow_y_scroll().children(lines);
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .w(px(280.))
            .children(waiting.is_empty().then(|| div().p(px(8.)).text_color(secondary).child(tr("Nothing waits on you.", cx))))
            .child(list)
            .child(div().flex().gap(px(4.)).pt(px(4.)).child(read).child(div().flex_1()).child(activity))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bell_lists_what_needs_the_user_first_and_nothing_that_was_read() {
        let entry = |id: &str, kind, unread| Entry { id: id.into(), title: id.into(), project: String::new(), kind, at: 0, ago: String::new(), unread, reply: String::new() };
        let entries = [entry("done", Kind::Finished, true), entry("read", Kind::NeedsYou, false), entry("asks", Kind::NeedsYou, true), entry("failed", Kind::Failed, true)];
        assert_eq!(waiting(&entries).iter().map(|entry| entry.id.as_str()).collect::<Vec<_>>(), ["asks", "done", "failed"]);
    }

    #[test]
    fn keep_awake_says_what_it_does_and_what_a_click_does() {
        let awake = Awake { enabled: true, held: false, running: 0, locked: false };
        assert_eq!(awake_title(&awake), "Keeps the computer awake while agents work. Click to let it sleep.");
        assert!(awake_title(&Awake { held: true, running: 1, ..awake.clone() }).starts_with("Keeping the computer awake"));
        assert!(awake_title(&Awake { running: 1, ..awake.clone() }).contains("could not keep"));
        assert!(awake_title(&Awake { enabled: false, ..awake.clone() }).ends_with("Click to keep it awake."));
        assert!(awake_title(&Awake { locked: true, ..awake }).contains("policy sets this"));
    }
}
