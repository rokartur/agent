//! What the pages of scheduled tasks and workflows share: their questions to the host, their groups and rows
//! (`automations.css`), a list of runs and the question before a change that is hard to take back.

use std::future::Future;
use std::rc::Rc;
use std::time::Duration;

use ade_core::store::now_ms;
use ade_host::automations::model::{Definition, Run, RunStatus, View};
use ade_host::automations::{self as host_automations, EVENT};
use ade_host::shell::AppHandle;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Bounds, Context, Div, ElementId, Entity, Hsla, Pixels, Role, ScrollHandle, SharedString, Stateful, Task, Window, canvas, div, point, relative};

use super::model::{cause_label, format_when, run_detail, status_badge};
use crate::host;
use crate::look::page::{px, text};
use crate::look::{Look, look, radius};
use crate::query::{self, Held};
use crate::ui::kit::alert::{Alert, Tone};
use crate::ui::kit::badge::Badge;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::dialog::{Dialog, Handle, Header, body};
use crate::ui::kit::tooltip::tip;
use crate::ui::nav::{Go, go};
use crate::ui::projects::raw::{footer, heading, small_button};

/// What every key of these pages starts with.
pub const KEY: &str = "automations";

pub fn view(cx: &mut App) -> Held<View> {
    // Every page hears when the host says a task, a run or a setting changed.
    query::refresh_on(EVENT, KEY, cx);
    query::query(format!("{KEY}/view"), host_automations::automations_view, cx)
}

pub fn definitions(cx: &mut App) -> Held<Vec<Definition>> {
    query::query(format!("{KEY}/definitions"), host_automations::workflow_definitions, cx)
}

/// The runs of one task, or of every workflow.
pub fn runs(task: Option<&str>, cx: &mut App) -> Held<Vec<Run>> {
    let task = task.map(String::from);
    let key = format!("{KEY}/runs/{}", task.as_deref().unwrap_or("workflows"));
    query::query(key, move |app| host_automations::automation_runs(app, task.clone(), task.is_none()), cx)
}

/// Draws a view again twice a minute, so the times it tells stay true; it must be kept.
pub fn clock<V: 'static>(cx: &mut Context<V>) -> Task<()> {
    cx.spawn(async move |this, cx| {
        loop {
            cx.background_executor().timer(Duration::from_secs(30)).await;
            if this.update(cx, |_, cx| cx.notify()).is_err() {
                return;
            }
        }
    })
}

/// A page that says what became of the last change it made.
pub trait Fails: Sized + 'static {
    fn set_failure(&mut self, failure: Option<SharedString>);
}

/// Runs one change and reads everything again either way. What went wrong is shown on the page and handed back.
pub fn act<V: Fails, T: Send + 'static, F: Future<Output = Result<T, String>> + Send + 'static>(
    page: &Entity<V>,
    what: &'static str,
    call: impl FnOnce(AppHandle) -> F + Send + 'static,
    cx: &mut App,
) -> Task<Result<T, SharedString>> {
    let fail = |page: &Entity<V>, failure: Option<SharedString>, cx: &mut App| {
        page.update(cx, |page, cx| {
            page.set_failure(failure);
            cx.notify();
        });
    };
    fail(page, None, cx);
    let (page, doing) = (page.clone(), host::call(call, cx));
    cx.spawn(async move |cx| {
        let done = doing.await;
        cx.update(|cx| {
            query::invalidate(KEY, cx);
            done.map_err(|error| {
                fail(&page, Some(format!("{what} failed. {error}").into()), cx);
                SharedString::from(error)
            })
        })
    })
}

/// "Nothing was changed", with what went wrong.
pub fn failure_alert<V: Fails>(failure: Option<SharedString>, page: &Entity<V>) -> Option<AnyElement> {
    let page = page.clone();
    let dismiss = small_button("dismiss-failure", "Dismiss", Variant::Ghost).on_click(move |_, _, cx| {
        page.update(cx, |page, cx| {
            page.set_failure(None);
            cx.notify();
        });
    });
    Some(Alert::new("failure", Tone::Danger).title("Nothing was changed").description(div().child(failure?)).child(dismiss).into_any_element())
}

/// `.automations-section`.
pub fn section(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Stateful<Div> {
    div().id(id).role(Role::Region).aria_label(name).flex().flex_col().gap(px(12.))
}

/// The title of a section, what it is about, and its buttons.
pub fn head(title: Option<&str>, about: impl Into<SharedString>, buttons: Vec<Button>, cx: &App) -> Div {
    let secondary = look(cx).text_secondary;
    let title = title.map(|title| heading(2, title.to_string(), text(div(), 600, 16., 24.)));
    let words = div().flex_1().min_w_0().children(title).child(text(div(), 400, 12., 16.).max_w(gpui_kit::px(704.)).text_color(secondary).child(about.into()));
    div().flex().flex_wrap().items_start().gap_x(px(16.)).gap_y(px(8.)).child(words).children(buttons)
}

/// `.automations-group`: rows in a frame, with a hairline between them.
pub fn group(rows: impl IntoIterator<Item = AnyElement>, cx: &App) -> Div {
    let look = look(cx);
    let border = look.border;
    let rows = rows.into_iter().enumerate().map(move |(at, row)| div().when(at > 0, |line| line.border_t_1().border_color(border)).child(row));
    div().flex().flex_col().min_w_0().border_1().border_color(border).rounded(radius::XL).bg(look.surface_raised).overflow_hidden().children(rows)
}

/// `.automations-row`.
pub fn row() -> Div {
    div().flex().flex_col().gap(px(8.)).px(px(16.)).py(px(12.))
}

/// The words of a row beside its controls.
pub fn row_main(words: Div, controls: Option<AnyElement>) -> Div {
    div()
        .flex()
        .items_start()
        .gap(px(16.))
        .child(words.flex().flex_col().flex_1().min_w_0().gap(px(2.)))
        .children(controls.map(|controls| div().flex().flex_none().items_center().gap(px(4.)).child(controls)))
}

/// `h3` of a row.
pub fn row_title(title: impl Into<SharedString>) -> Stateful<Div> {
    heading(3, title, text(div(), 500, 14., 20.))
}

/// `.automations-quiet`, and the paragraphs of a row.
pub fn quiet(line: impl IntoElement, cx: &App) -> Div {
    text(div(), 400, 12., 16.).text_color(look(cx).text_secondary).child(line)
}

/// `.automations-status`: a quiet line, in a color when it matters.
pub fn told(line: impl IntoElement, color: Option<fn(&Look) -> Hsla>, cx: &App) -> Div {
    let color = color.map(|color| color(look(cx)));
    quiet(line, cx).when_some(color, |line, color| line.text_color(color))
}

/// `.automations-note`: what an empty group says.
pub fn empty_note(line: impl Into<SharedString>, cx: &App) -> AnyElement {
    text(div(), 400, 13., 18.).p(px(16.)).text_color(look(cx).text_secondary).child(line.into()).into_any_element()
}

/// Runs, newest first: what each became, why, and the session it ran in.
pub fn run_list(runs: &[Run], now: u64, name: impl Into<SharedString>, empty: &'static str, cancel: Rc<dyn Fn(&Run, &mut Window, &mut App)>, cx: &App) -> AnyElement {
    if runs.is_empty() {
        return empty_note(empty, cx);
    }
    let border = look(cx).border;
    let rows = runs.iter().enumerate().map(|(at, run)| {
        let (label, tone) = status_badge(run.status);
        let when = format_when(run.created_at);
        let attempt = if run.attempts > 1 { format!(" · attempt {}", run.attempts) } else { String::new() };
        let first = div().id(("when", at)).truncate().child(format!("{} · {when}{attempt}", cause_label(run.cause)));
        let open = run.session.clone().map(|session| small_button(("open", at), "Open session", Variant::Ghost).on_click(move |_, window, cx| go(Go::Session(session.clone()), window, cx)));
        let stop = (!run.status.ended()).then(|| {
            let (run, cancel) = (run.clone(), cancel.clone());
            let label = if matches!(run.status, RunStatus::Running | RunStatus::Waiting) { "Stop" } else { "Cancel" };
            small_button(("cancel", at), label, Variant::Ghost).on_click(move |_, window, cx| cancel(&run, window, cx))
        });
        text(div(), 400, 13., 18.)
            .id(("run", at))
            .role(Role::ListItem)
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(16.))
            .py(px(8.))
            .when(at > 0, |line| line.border_t_1().border_color(border))
            .child(Badge::new(("status", at), label).tone(tone).small())
            .child(div().flex_1().min_w_0().child(tip(first, when.into())).child(quiet(run_detail(run, now), cx)))
            .children(open)
            .children(stop)
    });
    div().id("runs").role(Role::List).aria_label(name).flex().flex_col().children(rows).into_any_element()
}

type Doing = Rc<dyn Fn(&mut Window, &mut App) -> Task<bool>>;

/// Asks before a change that is hard to take back; the question stays when the change fails.
pub fn confirm(
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    label: impl Into<SharedString>,
    act: impl Fn(&mut Window, &mut App) -> Task<bool> + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let (title, description): (SharedString, SharedString) = (title.into(), description.into());
    let view = cx.new(|_| Confirm { label: label.into(), act: Rc::new(act), working: false, handle: None });
    let (content, asked, name) = (view.clone(), view.clone(), title.clone());
    let handle = Dialog::new(move |handle, _, _| div().child(Header::new(handle).title(title.clone()).description(description.clone())).child(body().child(content.clone())))
        .name(name)
        .w(px(480.))
        .max_w(relative(0.96))
        .on_ask(move |_, _, cx| !asked.read(cx).working)
        .open(window, cx);
    view.update(cx, |view, _| view.handle = Some(handle));
}

struct Confirm {
    label: SharedString,
    act: Doing,
    working: bool,
    handle: Option<Handle>,
}

impl Confirm {
    fn close(&self, window: &mut Window, cx: &mut Context<Confirm>) {
        if let Some(handle) = self.handle.clone() {
            window.defer(cx, move |window, cx| handle.close(window, cx));
        }
    }

    fn run(&mut self, window: &mut Window, cx: &mut Context<Confirm>) {
        self.working = true;
        cx.notify();
        let doing = (self.act.clone())(window, cx);
        cx.spawn_in(window, async move |this, cx| {
            let is_done = doing.await;
            let _ = this.update_in(cx, |confirm, window, cx| {
                confirm.working = false;
                cx.notify();
                if is_done {
                    confirm.close(window, cx);
                }
            });
        })
        .detach();
    }
}

impl Render for Confirm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Confirm>) -> impl IntoElement {
        let cancel = Button::new("cancel").variant(Variant::Ghost).label("Cancel").disabled(self.working).on_click(cx.listener(|confirm, _, window, cx| confirm.close(window, cx)));
        let run = Button::new("confirm").variant(Variant::Danger).label(self.label.clone()).loading(self.working).on_click(cx.listener(|confirm, _, window, cx| confirm.run(window, cx)));
        footer().child(cancel).child(run)
    }
}

/// `.automations-code`: something to copy.
pub fn code_line(id: &'static str, code: String, cx: &App) -> Div {
    let look = look(cx);
    let copied = code.clone();
    let copy = Button::new(id).variant(Variant::Ghost).size_of(Size::Sm).label("Copy").on_click(move |_, _, cx| cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(copied.clone())));
    let words = text(div(), 400, 12., 16.).flex_1().min_w_0().font(look.mono.clone()).child(code);
    div().flex().items_center().gap(px(8.)).py(px(6.)).pl(px(10.)).pr(px(6.)).border_1().border_color(look.border).rounded(radius::LG).bg(look.surface_muted).child(words).child(copy)
}

/// Inside the element that has the selection: brings it into the scrolled view, by as little as it takes.
pub fn reveal(scroll: &ScrollHandle) -> impl IntoElement + use<> {
    let scroll = scroll.clone();
    let bring = move |bounds: Bounds<Pixels>, window: &mut Window, _: &mut App| {
        let view = scroll.bounds();
        let past = if bounds.top() < view.top() || bounds.size.height > view.size.height { view.top() - bounds.top() } else { (view.bottom() - bounds.bottom()).min(px(0.)) };
        if past != px(0.) {
            let offset = scroll.offset();
            scroll.set_offset(point(offset.x, offset.y + past));
            window.refresh();
        }
    };
    canvas(bring, |_, (), _, _| {}).absolute().inset_0()
}

/// What the pages read times from.
pub fn now() -> u64 {
    now_ms()
}
