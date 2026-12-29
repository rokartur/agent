//! The sidebar's dialogs: the questions before an unpin, an archive, a delete or a forced stop, the custom snooze, a
//! thread group, the move to another project and a worktree's setup script (`sidebar-dialogs.tsx`).

use std::rc::Rc;

use ade_host::worktrees::finish::Removal;
use gpui_kit::component::input::{self as kit_input, InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, BoxShadow, Context, Div, Entity, Focusable as _, Hsla, KeyDownEvent, Render, Role, SharedString, Stateful, Subscription, Toggled, Window, base, div, px, relative};
use jiff::{Span, Zoned, civil};
use serde::Deserialize;
use serde_json::Map;

use super::marks::{GROUP_COLORS, group_color};
use super::prefs::ThreadGroup;
use super::snooze::{self, Custom, Unit};
use crate::i18n::tr;
use crate::look::{fade, look, mono_family, radius, text};
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Variant};
use crate::ui::kit::date_field::{self, DateEvent, DateState};
use crate::ui::kit::dialog::{self, Dialog, Handle, Header};
use crate::ui::kit::select::{Choice, Select};
use crate::ui::kit::{focus_ring, focus_visible, tabular};
use crate::ui::nav::{self, Go, Page};

/// A worktree a delete takes with it, as the host sent it for the user to confirm.
#[derive(Clone, Deserialize)]
struct Tree {
    path: String,
    branch: String,
    #[serde(default)]
    risk: Vec<String>,
    #[serde(default)]
    ignored: Vec<String>,
    cleanup: Option<String>,
}

/// What is asked before it happens.
pub struct Question {
    title: String,
    says: &'static str,
    action: &'static str,
    danger: bool,
    trees: Vec<Tree>,
}

impl Question {
    fn new(title: String, says: &'static str, action: &'static str, danger: bool) -> Question {
        Question { title, says, action, danger, trees: Vec::new() }
    }

    /// The question for one thread by its title, or for several by their number.
    fn threads(action: &'static str, titles: &[String], says: [&'static str; 2], danger: bool) -> Question {
        match titles {
            [title] => Question::new(format!("{action} thread \"{title}\"?"), says[0], action, danger),
            _ => Question::new(format!("{action} {} threads?", titles.len()), says[1], action, danger),
        }
    }

    pub fn unpin(titles: &[String]) -> Question {
        Question::threads("Unpin", titles, ["This will move the thread out of your pinned section.", "This will move these threads out of your pinned section."], false)
    }

    pub fn unpin_group(name: &str) -> Question {
        Question::new(format!("Unpin group \"{name}\"?"), "This will move the group's threads out of your pinned section.", "Unpin", false)
    }

    pub fn archive(titles: &[String]) -> Question {
        Question::threads("Archive", titles, ["Archived threads leave the sidebar and search. Unarchive brings them back."; 2], false)
    }

    pub fn delete(titles: &[String], trees: &[Removal]) -> Question {
        let says = ["This permanently clears conversation history for this thread.", "This permanently clears conversation history for these threads."];
        let mut question = Question::threads("Delete", titles, says, true);
        question.trees = trees.iter().filter_map(|tree| serde_json::to_value(tree).ok()).filter_map(|tree| serde_json::from_value(tree).ok()).collect();
        question.action = match trees.len() {
            0 => question.action,
            1 => "Remove worktree and delete",
            _ => "Remove worktrees and delete",
        };
        question
    }

    pub fn force_stop(title: &str) -> Question {
        let says = "This ends the agent process and its child processes. Messages received so far stay in the thread. Queued messages will wait for you to resume.";
        Question::new(format!("Force stop the agent in “{title}”?"), says, "Force stop", true)
    }
}

/// `.sb-dialog-footer`: the buttons at a dialog's end.
fn footer() -> Div {
    div().flex().items_center().justify_end().gap(px(8.)).mt(px(16.))
}

fn cancel(dialog: &Handle, cx: &App) -> Button {
    let dialog = dialog.clone();
    Button::new("cancel").variant(Variant::Ghost).label(tr("Cancel", cx)).on_click(move |_, window, cx| dialog.close(window, cx))
}

/// Text as a program wrote it.
fn verbatim(text: String, cx: &App) -> Div {
    div().font_family(mono_family(cx)).child(text)
}

fn error(says: Option<&'static str>, cx: &App) -> Option<Stateful<Div>> {
    let line = text(div(), 400, 12., LINE).id("error").role(Role::Alert).text_color(look(cx).danger);
    says.map(|says| line.child(tr(says, cx)))
}

/// An alert dialog: the question waits for an answer, and a press outside does not dismiss it.
pub fn ask(question: Question, on_yes: impl Fn(&mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) {
    let on_yes = Rc::new(on_yes);
    Dialog::new(move |dialog, window, cx| {
        let (closing, on_yes) = (dialog.clone(), on_yes.clone());
        let answer = Button::new("answer").variant(if question.danger { Variant::Danger } else { Variant::Primary }).label(tr(question.action, cx)).on_click(move |_, window, cx| {
            closing.close(window, cx);
            on_yes(window, cx);
        });
        let trees = (!question.trees.is_empty()).then(|| trees(&question.trees, window, cx));
        let body = dialog::body().children(trees).child(footer().child(cancel(dialog, cx)).child(answer));
        div().child(Header::new(dialog).title(question.title.clone()).description(tr(question.says, cx))).child(body)
    })
    .alert()
    .open(window, cx);
}

fn trees(trees: &[Tree], window: &Window, cx: &App) -> impl IntoElement + use<> {
    let border = look(cx).border;
    let says = |text: &'static str| div().child(tr(text, cx));
    let tree = |tree: &Tree| {
        div()
            .my(px(8.))
            .rounded(radius::MD)
            .border_1()
            .border_color(border)
            .p(px(8.))
            .child(div().font_weight(gpui_kit::FontWeight::BOLD).child(tree.branch.clone()))
            .child(div().child(tree.path.clone()))
            .when(!tree.risk.is_empty(), |section| section.child(says("Uncommitted files and unmerged commits")).child(verbatim(tree.risk.join("\n"), cx)))
            .when(!tree.ignored.is_empty(), |section| section.child(says("Ignored files and folders")).child(verbatim(tree.ignored.join("\n"), cx)))
            .when_some(tree.cleanup.clone().filter(|script| !script.is_empty()), |section, script| section.child(says("Approve and run this cleanup script")).child(verbatim(script, cx)))
    };
    div()
        .id("trees")
        .max_h(window.viewport_size().height * 0.45)
        .overflow_y_scroll()
        .child(says("This also removes the following worktrees and branches. Local changes and ignored files will be lost."))
        .children(trees.iter().map(tree))
}

/// Asks whether a new worktree runs its project's setup script; Cancel makes none.
pub fn ask_setup(file: String, script: String, on: impl Fn(bool, &mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) {
    let on = Rc::new(on);
    Dialog::new(move |dialog, _, cx| {
        let answer = |runs: bool| {
            let (dialog, on) = (dialog.clone(), on.clone());
            move |_: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut App| {
                dialog.close(window, cx);
                on(runs, window, cx);
            }
        };
        let buttons = div()
            .flex()
            .justify_end()
            .gap(px(8.))
            .mt(px(16.))
            .child(cancel(dialog, cx))
            .child(Button::new("skip").variant(Variant::Secondary).label(tr("Skip setup", cx)).on_click(answer(false)))
            .child(Button::new("run").label(tr("Run setup", cx)).on_click(answer(true)));
        let shown = div().id("script").max_h(px(256.)).overflow_y_scroll().child(verbatim(script.clone(), cx));
        div().child(Header::new(dialog).title(tr("Run the worktree setup script?", cx)).description(file.clone())).child(dialog::body().child(shown).child(buttons))
    })
    .open(window, cx);
}

/// `.sb-input`: a field of 32 px in the sidebar's own dress.
pub fn field(state: &Entity<InputState>, name: &'static str, window: &Window, cx: &App) -> Stateful<Div> {
    dressed(name, state.focus_handle(cx).is_focused(window), letters(state, name, cx), cx)
}

fn letters(state: &Entity<InputState>, name: &'static str, cx: &App) -> kit_input::Input {
    kit_input::Input::new(state).appearance(false).bordered(false).focus_bordered(false).aria_label(tr(name, cx)).p_0().h(px(20.)).text_size(px(13.)).line_height(px(20.))
}

/// The same dress for a day or a time, with its letters `size` high.
pub fn date_field(state: &Entity<DateState>, name: &'static str, size: f32, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    let inside = date_field::inside(state, false, size, window, cx).aria_label(tr(name, cx)).text_size(px(size)).line_height(px(20.));
    dressed(name, state.read(cx).is_focused(window, cx), inside, cx).data("field", "").data("value", state.read(cx).value())
}

/// The two fields a custom snooze has for a moment.
pub fn day_and_time(date: &Entity<DateState>, time: &Entity<DateState>, window: &mut Window, cx: &mut App) -> Div {
    let (date, time) = (date_field(date, "Date", 13., window, cx), date_field(time, "Time", 13., window, cx));
    row().child(labelled("Date", date, cx)).child(labelled("Time", time, cx))
}

fn row() -> Div {
    div().flex().items_end().gap(px(8.))
}

fn dressed(name: &'static str, focused: bool, inside: impl IntoElement, cx: &App) -> Stateful<Div> {
    let look = look(cx);
    let line = BoxShadow { color: look.border_strong, offset: Default::default(), blur_radius: px(0.), spread_radius: px(1.), inset: false };
    div()
        .id(name)
        .relative()
        .flex()
        .items_center()
        .h(px(32.))
        .min_w_0()
        .px(px(8.))
        .rounded(radius::MD)
        .border_1()
        .border_color(if focused { look.border_strong } else { look.border })
        .when(focused, |field| field.shadow(vec![line]))
        .text_color(look.foreground)
        .child(inside)
        // A field has the ring however it was reached: `:focus-visible` holds for all that is typed in.
        .children(focused.then(|| focus_ring(radius::MD, 1., 1., cx)))
}

/// The line of small words in a dialog, which keep the ratio of the 14 px words around them.
const LINE: f32 = 12. * 20. / 14.;

/// A field with its label over it, `.sb-field`.
fn labelled(label: &'static str, field: impl IntoElement, cx: &App) -> Div {
    text(div(), 400, 12., LINE).flex().flex_1().flex_col().gap(px(4.)).min_w_0().child(tr(label, cx)).child(field)
}

fn body() -> Div {
    div().flex().flex_col().gap(px(12.))
}

/// Up and Down in a field, as a number of the web steps with them.
fn steps(event: &KeyDownEvent) -> Option<i64> {
    match event.keystroke.key.as_str() {
        _ if event.keystroke.modifiers.modified() => None,
        "up" => Some(1),
        "down" => Some(-1),
        _ => None,
    }
}

/// What is typed in the custom snooze.
struct SnoozeForm {
    dialog: Option<Handle>,
    timed: bool,
    date: Entity<DateState>,
    time: Entity<DateState>,
    amount: Entity<InputState>,
    unit: Unit,
    error: Option<&'static str>,
    on: Rc<dyn Fn(String, &mut Window, &mut App)>,
    _heard: Vec<Subscription>,
}

/// Asks for a wake time: tomorrow at nine, or two hours from now, until the user says another.
pub fn ask_snooze(on: impl Fn(String, &mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) {
    let form = cx.new(|cx| SnoozeForm::new(Rc::new(on), window, cx));
    let shown = form.clone();
    let dialog = Dialog::new(move |_, _, _| shown.clone()).open(window, cx);
    form.update(cx, |form, _| form.dialog = Some(dialog));
}

impl SnoozeForm {
    fn new(on: Rc<dyn Fn(String, &mut Window, &mut App)>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let tomorrow = Zoned::now().date().checked_add(Span::new().days(1)).unwrap_or(civil::Date::MAX);
        let date = cx.new(|cx| DateState::new(date_field::Kind::Date, &tomorrow.to_string(), cx));
        let time = cx.new(|cx| DateState::new(date_field::Kind::Time, "09:00", cx));
        let amount = cx.new(|cx| InputState::new(window, cx).default_value("2"));
        let mut heard = vec![cx.subscribe_in(&amount, window, |form, _, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { .. } => form.submit(window, cx),
            InputEvent::Change => {
                form.error = None;
                cx.notify();
            }
            _ => cx.notify(),
        })];
        for field in [&date, &time] {
            heard.push(cx.observe(field, |_, _, cx| cx.notify()));
            heard.push(cx.subscribe_in(field, window, |form, _, event: &DateEvent, window, cx| match event {
                DateEvent::Enter => form.submit(window, cx),
                DateEvent::Change => {
                    form.error = None;
                    cx.notify();
                }
            }));
        }
        SnoozeForm { dialog: None, timed: false, date, time, amount, unit: Unit::Hours, error: None, on, _heard: heard }
    }

    fn choice(&self, cx: &App) -> Custom {
        if self.timed {
            Custom::Duration { amount: self.amount.read(cx).value().trim().parse().unwrap_or(f64::NAN), unit: self.unit }
        } else {
            Custom::Date { date: self.date.read(cx).value(), time: self.time.read(cx).value() }
        }
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match snooze::custom_until(&self.choice(cx), &Zoned::now()) {
            Ok(until) => {
                let (dialog, on) = (self.dialog.clone(), self.on.clone());
                window.defer(cx, move |window, cx| {
                    if let Some(dialog) = dialog {
                        dialog.close(window, cx);
                    }
                    on(until, window, cx);
                });
            }
            Err(error) => self.error = Some(error),
        }
        cx.notify();
    }

    fn step(&mut self, by: i64, window: &mut Window, cx: &mut Context<Self>) {
        if let Ok(amount) = self.amount.read(cx).value().trim().parse::<f64>() {
            self.amount.update(cx, |field, cx| field.set_value((amount + by as f64).max(1.).to_string(), window, cx));
            self.error = None;
            cx.notify();
        }
    }

    /// One of the two ways to say when, `.sb-toggle`.
    fn toggle(&self, timed: bool, label: &'static str, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let focus = window.use_keyed_state(label, cx, |_, cx| cx.focus_handle()).read(cx).clone();
        let ring = focus_visible(&focus, window).then(|| focus_ring(radius::SM, 0., 1., cx));
        let look = look(cx);
        let raised = BoxShadow { color: fade(gpui_kit::black(), 0.12), offset: gpui_kit::point(px(0.), px(1.)), blur_radius: px(2.), spread_radius: px(0.), inset: false };
        text(base::Button::new(label), 400, 13., 20.)
            .track_focus(&focus)
            .accessibility_label(tr(label, cx))
            .aria_toggled(if self.timed == timed { Toggled::True } else { Toggled::False })
            .relative()
            .flex()
            .items_center()
            .h(px(28.))
            .px(px(12.))
            .rounded(radius::SM)
            .text_color(look.foreground)
            .when(self.timed == timed, |toggle| toggle.bg(look.surface).shadow(vec![raised]))
            .on_click(cx.listener(move |form, _, _, cx| {
                (form.timed, form.error) = (timed, None);
                cx.notify();
            }))
            .child(tr(label, cx))
            .children(ring)
    }
}

impl Render for SnoozeForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(dialog) = self.dialog.clone() else { return div() };
        let modes = div()
            .id("modes")
            .role(Role::Group)
            .aria_label(tr("Schedule type", cx))
            .flex()
            .self_start()
            .p(px(2.))
            .rounded(radius::MD)
            .bg(look(cx).surface_muted)
            .child(self.toggle(false, "Date and time", window, cx))
            .child(self.toggle(true, "Duration", window, cx));
        let row = if self.timed {
            let form = cx.weak_entity();
            let unit = self.unit.name();
            let units = Select::new("unit", tr("Unit", cx), unit)
                .options([Choice::new("minutes", tr("Minutes", cx)), Choice::new("hours", tr("Hours", cx)), Choice::new("days", tr("Days", cx))])
                .on_change(move |value, _, cx| {
                    let _ = form.update(cx, |form, cx| {
                        form.unit = Unit::named(value);
                        form.error = None;
                        cx.notify();
                    });
                });
            let amount = field(&self.amount, "Snooze for", window, cx).w(px(80.)).font_features(tabular()).capture_key_down(cx.listener(|form, event, window, cx| {
                if let Some(by) = steps(event) {
                    cx.stop_propagation();
                    form.step(by, window, cx);
                }
            }));
            row().child(labelled("Snooze for", amount, cx)).child(div().flex_1().min_w_0().child(units))
        } else {
            day_and_time(&self.date, &self.time, window, cx)
        };
        let options = dialog.clone();
        let buttons = footer()
            .child(div().mr_auto().child(Button::new("options").variant(Variant::Ghost).icon("settings-2", 16.).label(tr("Edit snooze options", cx)).on_click(move |_, window, cx| {
                options.close(window, cx);
                nav::go(Go::Page(Page::Settings(None)), window, cx);
            })))
            .child(cancel(&dialog, cx))
            .child(Button::new("snooze").label(tr("Snooze", cx)).on_click(cx.listener(|form, _, window, cx| form.submit(window, cx))));
        let fields = body().child(modes).child(row).children(error(self.error, cx));
        div().child(Header::new(&dialog).title(tr("Custom snooze", cx)).description(tr("Choose when snoozed threads return to your inbox.", cx))).child(dialog::body().child(fields).child(buttons))
    }
}

/// A thread group as it is written, new or known.
struct GroupForm {
    dialog: Option<Handle>,
    edited: Option<ThreadGroup>,
    groups: Vec<ThreadGroup>,
    name: Entity<InputState>,
    icon: Entity<InputState>,
    color: Option<String>,
    error: Option<&'static str>,
    on: Rc<dyn Fn(ThreadGroup, &mut Window, &mut App)>,
    _heard: Vec<Subscription>,
}

/// Makes a group, picks one of `groups` to join, or edits one; an empty name is refused.
pub fn ask_group(edited: Option<ThreadGroup>, groups: Vec<ThreadGroup>, on: impl Fn(ThreadGroup, &mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) {
    let form = cx.new(|cx| GroupForm::new(edited, groups, Rc::new(on), window, cx));
    let shown = form.clone();
    let dialog = Dialog::new(move |_, _, _| shown.clone()).open(window, cx);
    form.update(cx, |form, _| form.dialog = Some(dialog));
}

impl GroupForm {
    fn new(edited: Option<ThreadGroup>, groups: Vec<ThreadGroup>, on: Rc<dyn Fn(ThreadGroup, &mut Window, &mut App)>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let known = edited.as_ref();
        let (name, glyph) = (known.map(|group| group.name.clone()).unwrap_or_default(), known.and_then(|group| group.icon.clone()).unwrap_or_default());
        let placeholder = tr("Group name", cx);
        let name = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder).default_value(name));
        // Eight units of the web's text, enough for a joined emoji.
        let icon = cx.new(|cx| InputState::new(window, cx).placeholder("🙂").default_value(glyph).validate(|text, _| text.encode_utf16().count() <= 8));
        let heard = [&name, &icon]
            .map(|field| {
                cx.subscribe_in(field, window, |form, _, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { .. } => form.submit(window, cx),
                    InputEvent::Change => {
                        form.error = None;
                        cx.notify();
                    }
                    _ => cx.notify(),
                })
            })
            .into();
        let color = known.and_then(|group| group.color.clone());
        GroupForm { dialog: None, edited, groups, name, icon, color, error: None, on, _heard: heard }
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let said = |field: &Entity<InputState>| field.read(cx).value().trim().to_string();
        let (name, icon) = (said(&self.name), Some(said(&self.icon)).filter(|icon| !icon.is_empty()));
        if name.is_empty() {
            self.error = Some("Name the group.");
            return cx.notify();
        }
        let group = match self.edited.clone() {
            Some(known) => ThreadGroup { name, icon, color: self.color.clone(), ..known },
            None => ThreadGroup { id: ade_host::ipc::new_id(), name, icon, color: self.color.clone(), collapsed: false, extra: Map::new() },
        };
        self.answer(group, window, cx);
    }

    fn answer(&self, group: ThreadGroup, window: &mut Window, cx: &mut Context<Self>) {
        let (dialog, on) = (self.dialog.clone(), self.on.clone());
        window.defer(cx, move |window, cx| {
            if let Some(dialog) = dialog {
                dialog.close(window, cx);
            }
            on(group, window, cx);
        });
    }

    fn color_choice(&self, name: &'static str, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let focus = window.use_keyed_state(name, cx, |_, cx| cx.focus_handle()).read(cx).clone();
        let on = self.color.as_deref() == Some(name);
        let look = look(cx);
        let around = |color: Hsla, spread: f32, inset| BoxShadow { color, offset: Default::default(), blur_radius: px(0.), spread_radius: px(spread), inset };
        let rings = if on { vec![around(look.system_accent, 4., false), around(look.background, 2., false)] } else { vec![around(look.border, 1., true)] };
        let ring = focus_visible(&focus, window).then(|| focus_ring(px(12.), 0., 1., cx));
        div()
            .id(name)
            .data("color", name)
            .role(Role::RadioButton)
            .aria_label(name)
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .track_focus(&focus.tab_stop(true))
            .relative()
            .size(px(24.))
            .rounded_full()
            .bg(group_color(name).unwrap_or_default())
            .shadow(rings)
            .on_click(cx.listener(move |form, _, _, cx| {
                form.color = if form.color.as_deref() == Some(name) { None } else { Some(name.into()) };
                form.error = None;
                cx.notify();
            }))
            .children(ring)
    }
}

/// `.sb-pick`: one line of a list to choose from.
fn pick(id: usize, name: String, window: &mut Window, cx: &mut App) -> base::Button {
    let focus = window.use_keyed_state(("pick-focus", id), cx, |_, cx| cx.focus_handle()).read(cx).clone();
    let ring = focus_visible(&focus, window).then(|| focus_ring(radius::MD, 0., -2., cx));
    let over = super::marks::tones(cx).hover;
    text(base::Button::new(("pick", id)), 400, 13., 20.)
        .track_focus(&focus)
        .accessibility_label(name)
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(8.))
        .w_full()
        .min_h(px(32.))
        .px(px(8.))
        .py(px(4.))
        .rounded(radius::MD)
        .text_color(look(cx).foreground)
        .hover(move |pick| pick.bg(over))
        .children(ring)
}

fn picks(id: &'static str, role: Role, name: SharedString, picks: Vec<AnyElement>) -> Stateful<Div> {
    div().id(id).role(role).aria_label(name).flex().flex_col().gap(px(2.)).max_h(px(256.)).overflow_y_scroll().children(picks)
}

impl Render for GroupForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(dialog) = self.dialog.clone() else { return div() };
        let edits = self.edited.is_some();
        let known: Vec<AnyElement> = (self.groups.clone().into_iter().enumerate())
            .map(|(index, group)| {
                let glyph = group.icon.clone().map_or_else(|| icon("layers", 14.).into_any_element(), IntoElement::into_any_element);
                let line = pick(index, group.name.clone(), window, cx).child(div().child(glyph)).child(group.name.clone());
                line.on_click(cx.listener(move |form, _, window, cx| form.answer(group.clone(), window, cx))).into_any_element()
            })
            .collect();
        let groups = (!known.is_empty()).then(|| picks("groups", Role::Group, tr("Groups", cx), known));
        let glyph = dressed("Group icon", self.icon.focus_handle(cx).is_focused(window), letters(&self.icon, "Group icon", cx).text_center(), cx);
        let names = div().flex().items_end().gap(px(8.)).child(glyph.w(px(48.))).child(field(&self.name, "Group name", window, cx).flex_1());
        let colors = GROUP_COLORS.map(|(name, _)| self.color_choice(name, window, cx));
        let colors = div().id("colors").role(Role::RadioGroup).aria_label(tr("Group color", cx)).flex().flex_wrap().gap(px(6.)).children(colors);
        let (title, says, does) = if edits { ("Edit group", "Change the group's name, icon, and color.", "Save") } else { ("Add to group", "Threads stay in their current lists.", "Create group") };
        let buttons = footer().child(cancel(&dialog, cx)).child(Button::new("save").label(tr(does, cx)).on_click(cx.listener(|form, _, window, cx| form.submit(window, cx))));
        let fields = body().children(groups).child(names).child(colors).children(error(self.error, cx));
        div().child(Header::new(&dialog).title(tr(title, cx)).description(tr(says, cx))).child(dialog::body().child(fields).child(buttons))
    }
}

/// The projects a thread can move to, by name and path.
struct MoveForm {
    dialog: Option<Handle>,
    choices: Vec<(String, String)>,
    picked: Option<String>,
    on: Rc<dyn Fn(String, &mut Window, &mut App)>,
}

pub fn choose_project(choices: Vec<(String, String)>, to: Option<String>, on_move: impl Fn(String, &mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) {
    let form = cx.new(|_| MoveForm { dialog: None, choices, picked: to, on: Rc::new(on_move) });
    let shown = form.clone();
    let dialog = Dialog::new(move |_, _, _| shown.clone()).open(window, cx);
    form.update(cx, |form, _| form.dialog = Some(dialog));
}

impl MoveForm {
    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(project) = self.picked.clone() else { return };
        let (dialog, on) = (self.dialog.clone(), self.on.clone());
        window.defer(cx, move |window, cx| {
            if let Some(dialog) = dialog {
                dialog.close(window, cx);
            }
            on(project, window, cx);
        });
    }
}

impl Render for MoveForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(dialog) = self.dialog.clone() else { return div() };
        let (muted, on) = (look(cx).text_muted, super::marks::tones(cx).active);
        let choices: Vec<AnyElement> = (self.choices.clone().into_iter().enumerate())
            .map(|(index, (name, path))| {
                let chosen = self.picked.as_ref() == Some(&path);
                let folder = text(div(), 400, 12., 16.).min_w_0().truncate().text_color(muted).child(path.clone());
                pick(index, format!("{name} {path}"), window, cx)
                    .role(Role::RadioButton)
                    .aria_toggled(if chosen { Toggled::True } else { Toggled::False })
                    .when(chosen, |line| line.bg(on))
                    .child(div().flex_none().font_weight(gpui_kit::FontWeight::MEDIUM).child(name))
                    .child(folder)
                    .on_click(cx.listener(move |form, _, _, cx| {
                        form.picked = Some(path.clone());
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect();
        let list = if choices.is_empty() {
            text(div(), 400, 12., 16.).line_height(relative(1.5)).text_color(muted).child(tr("Add another project first.", cx)).into_any_element()
        } else {
            picks("projects", Role::RadioGroup, tr("Projects", cx), choices).into_any_element()
        };
        let buttons =
            footer().child(cancel(&dialog, cx)).child(Button::new("move").disabled(self.picked.is_none()).label(tr("Move", cx)).on_click(cx.listener(|form, _, window, cx| form.submit(window, cx))));
        div()
            .child(Header::new(&dialog).title(tr("Move to project", cx)).description(tr("The thread keeps its history and runs its next turn in the project you pick.", cx)))
            .child(dialog::body().child(body().child(list)).child(buttons))
    }
}
