//! The welcome page (`onboarding-page.tsx`): the agents, then, once one is ready, the projects found in the agents'
//! session history, and Start. Every part is optional but one ready agent, and Start without an agent enters the app at
//! once. Phone pairing opens its settings after setup and never enables access on its own.

use std::rc::Rc;

use ade_host::folder_dialog;
use ade_host::onboarding::{self as host_side, OnboardingState};
use gpui_kit::component::scroll::ScrollbarAxis;
use gpui_kit::prelude::*;
use gpui_kit::{App, ClickEvent, Context, Entity, FocusHandle, Focusable, KeyDownEvent, Role, SharedString, Subscription, Window, div, px};

use super::agents::{Agents, inline_button, section};
use super::model::{import_sources, imported_title, says_something, start_label};
use super::projects::{Imported, Projects};
use super::{Exit, ONBOARDING};
use crate::host;
use crate::look::{fade, look, text};
use crate::query;
use crate::ui::environments::parts::sm;
use crate::ui::kit::button::Button;
use crate::ui::kit::checkbox::Checkbox;
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::toast_stack::{self, Stays, Toast};

const FINISH_ERROR: &str = "welcome-finish-error";

type Leave = Rc<dyn Fn(Option<Exit>, &mut Window, &mut App)>;

pub struct Welcome {
    focus: FocusHandle,
    /// Settings opened the page to import projects: Back leaves it without finishing setup.
    review: bool,
    agents: Entity<Agents>,
    projects: Entity<Projects>,
    pair_phone: bool,
    /// Runs until the landing: nothing can be changed or left before it.
    pub(super) importing: bool,
    /// Kept picks stay for later: Start came before the project list was read, or while it is hidden.
    keep_choices: bool,
    leave: Leave,
    _hears: [Subscription; 3],
}

type Cx<'a> = Context<'a, Welcome>;

impl Welcome {
    /// `setup` is an agent to set up at once; `leave` is told where the workspace lands.
    pub fn new(stored: &OnboardingState, review: bool, setup: Option<String>, leave: impl Fn(Option<Exit>, &mut Window, &mut App) + 'static, window: &mut Window, cx: &mut Cx) -> Welcome {
        let selection = stored.selection.clone().filter(says_something);
        let agents = cx.new(|cx| Agents::new(setup, window, cx));
        let projects = cx.new(|cx| Projects::new(selection, review, cx));
        let setup = agents.read(cx).setup.clone();
        let hears = [
            cx.observe(&setup, |welcome, _, cx| welcome.sync(cx)),
            cx.observe(&projects, |_, _, cx| cx.notify()),
            cx.subscribe_in(&projects, window, |welcome, projects, _: &Imported, window, cx| {
                let (project, warning, imported) = projects.read(cx).outcome();
                welcome.finish(project, warning, imported, window, cx);
            }),
        ];
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let mut welcome = Welcome { focus, review, agents, projects, pair_phone: false, importing: false, keep_choices: false, leave: Rc::new(leave), _hears: hears };
        welcome.sync(cx);
        welcome
    }

    fn sync(&mut self, cx: &mut Cx) {
        let sources = import_sources(self.agents.read(cx).setup.read(cx).entries(cx));
        self.projects.update(cx, |projects, cx| projects.read(sources, cx));
        cx.notify();
    }

    fn ready(&self, cx: &App) -> bool {
        self.agents.read(cx).setup.read(cx).groups(cx).ready > 0
    }

    fn work(&mut self, on: bool, cx: &mut Cx) {
        self.importing = on;
        self.projects.update(cx, |projects, cx| {
            projects.busy = on;
            cx.notify();
        });
        cx.notify();
    }

    /// Records the page as done and leaves it. Busy until that is saved, so Start cannot run the import again meanwhile.
    fn finish(&mut self, project: Option<String>, warning: String, imported: usize, window: &mut Window, cx: &mut Cx) {
        self.work(true, cx);
        toast_stack::dismiss(FINISH_ERROR, window, cx);
        let (keep, leave) = (self.keep_choices, self.leave.clone());
        let exit = (project.is_some() || self.pair_phone).then_some(Exit::Land { project, pair_phone: self.pair_phone });
        let completed = host::blocking(move |app| host_side::onboarding_complete(app, Some(keep)), cx);
        cx.spawn_in(window, async move |this, cx| {
            let completed = completed.await;
            let _ = this.update_in(cx, |welcome, window, cx| match completed {
                Ok(state) => {
                    query::set(ONBOARDING, state, cx);
                    if !warning.is_empty() {
                        toast_stack::show(Toast::warning("Some history was not imported").description(warning).stays(Stays::UntilClosed), window, cx);
                    } else if imported > 0 {
                        toast_stack::show(Toast::success(imported_title(imported)), window, cx);
                    }
                    window.defer(cx, move |window, cx| leave(exit, window, cx));
                }
                Err(error) => {
                    welcome.work(false, cx);
                    let said = if error.is_empty() { "Your settings could not be saved. Try again.".into() } else { error };
                    toast_stack::show(Toast::error("Could not finish setup").id(FINISH_ERROR).description(said), window, cx);
                }
            });
        })
        .detach();
    }

    fn choose_folder(&mut self, window: &mut Window, cx: &mut Cx) {
        self.work(true, cx);
        let caller = host::caller(window, cx);
        let picked = host::call(move |_| folder_dialog::project_pick_folder(caller, None), cx);
        cx.spawn_in(window, async move |this, cx| {
            let picked = picked.await;
            let _ = this.update_in(cx, |welcome, window, cx| match picked {
                Ok(Some(folder)) => {
                    welcome.keep_choices = true;
                    welcome.finish(Some(folder), String::new(), 0, window, cx);
                }
                Ok(None) => welcome.work(false, cx),
                Err(error) => {
                    welcome.work(false, cx);
                    toast_stack::show(Toast::error("Could not choose a folder").description(error), window, cx);
                }
            });
        })
        .detach();
    }

    fn start(&mut self, window: &mut Window, cx: &mut Cx) {
        let open = self.ready(cx) || self.review;
        let projects = self.projects.read(cx);
        let picked = projects.picked(cx).0;
        self.keep_choices = projects.scanning(cx) || !open && picked > 0;
        // While the projects are hidden, starting skips them.
        if open && picked > 0 {
            self.work(true, cx);
            self.projects.update(cx, |projects, cx| projects.import(cx));
        } else {
            let (project, warning, imported) = projects.outcome();
            self.finish(project, warning, imported, window, cx);
        }
    }

    fn back(&self, window: &mut Window, cx: &mut Cx) {
        if self.review && !self.importing {
            let leave = self.leave.clone();
            window.defer(cx, move |window, cx| leave(Some(Exit::Projects), window, cx));
        }
    }
}

impl Focusable for Welcome {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Welcome {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Welcome>) -> impl IntoElement {
        let (ready, review, importing) = (self.ready(cx), self.review, self.importing);
        let open = ready || review;
        let (selected, new) = if open { self.projects.read(cx).picked(cx) } else { (0, 0) };
        let secondary = look(cx).text_secondary;

        let phone = (ade_host::features::phones() && !review).then(|| {
            let pair = Checkbox::new("pair-phone", self.pair_phone).label("Open Sharing & access after setup to pair a phone").disabled(importing).on_change(cx.processor(|welcome, on, _, cx| {
                welcome.pair_phone = on;
                cx.notify();
            }));
            let about = sm().mt(px(4.)).pl(px(24.)).text_color(secondary).child("Pair directly with a code or QR code. Access stays off until you turn it on.");
            section("Phone", window, cx).child(pair).child(about)
        });
        let back = review.then(|| {
            let back = cx.listener(|welcome, _: &ClickEvent, window, cx| welcome.back(window, cx));
            inline_button("back", "Back", importing, back, window, cx)
        });
        let folder = (!review && selected == 0).then(|| {
            let choose = cx.listener(|welcome, _: &ClickEvent, window, cx| welcome.choose_folder(window, cx));
            inline_button("choose-folder", "Choose folder…", importing, choose, window, cx)
        });
        let without = (!ready).then(|| {
            let start = cx.listener(|welcome, _: &ClickEvent, window, cx| welcome.start(window, cx));
            inline_button("start-without", "Start without an agent", importing, start, window, cx)
        });
        let start = Button::new("start").label(start_label(importing, selected, new)).disabled(!ready || importing).on_click(cx.listener(|welcome, _, window, cx| welcome.start(window, cx)));
        let later = if open { div() } else { sm().text_color(fade(secondary, 0.6)).child("Projects · after your first agent is ready") };
        let foot = div()
            .mt(px(24.))
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .child(later)
            .child(div().flex().items_center().gap(px(12.)).children(back).children(folder).children(without).child(start));
        let top = if f32::from(window.viewport_size().width) >= 640. { 80. } else { 48. };
        let page = div()
            .mx_auto()
            .flex()
            .flex_col()
            .w_full()
            .max_w(px(768.))
            .px(px(24.))
            .pt(px(top))
            .pb(px(32.))
            .child(self.agents.clone())
            .when(open, |page| page.child(self.projects.clone()))
            .children(phone)
            .child(foot);
        div()
            .id("welcome")
            .role(Role::Main)
            .aria_label("Welcome")
            .font(look(cx).popup.clone())
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|welcome, event: &KeyDownEvent, window, cx| {
                // Dialogs and the sign-in terminal handle Escape themselves and go first.
                if event.keystroke.key == "escape" {
                    welcome.back(window, cx);
                }
            }))
            .size_full()
            .flex()
            .flex_col()
            .child(super::strip())
            .child(ScrollArea::plain("page", ScrollbarAxis::Vertical).flex_1().min_h_0().child(page))
    }
}

/// The page of a welcome state that could not be read, which locks nobody out.
pub fn unread(error: SharedString, retry: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static, open: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static, cx: &App) -> impl IntoElement {
    use crate::ui::environments::parts::{small, words};
    use crate::ui::kit::button::Variant;
    let said = sm().id("error").role(Role::Alert).text_center().text_color(look(cx).text_secondary).child(words("words", error, cx));
    let buttons = div().flex().gap(px(8.)).child(small("retry", Variant::Secondary, "Retry").on_click(retry)).child(small("open", Variant::Ghost, "Open the app").on_click(open));
    let title = text(div(), 500, 18., 28.).id("title").role(Role::Heading).aria_level(1).child("Could not read the welcome state");
    let inside = div().mx_auto().flex().flex_1().flex_col().max_w(px(384.)).items_center().justify_center().gap(px(12.)).px(px(24.)).child(title).child(said).child(buttons);
    div().id("welcome").role(Role::Main).aria_label("Welcome").font(look(cx).popup.clone()).size_full().flex().flex_col().child(super::strip()).child(inside)
}
