//! View → Use Custom Frontend…, after T3 Code's `DesktopFrontendPicker.ts` and `DesktopFrontendPages.ts` at 3f4e5a2: a
//! build folder with `index.html` or a running development server, used once the person trusts it and until they
//! restore the bundled one (`desktop-frontend.tsx`).
//!
//! T3 Code replaces the window's page with the custom frontend and gives it the full bridge. Agent keeps its interface
//! and lays the frontend over it in a web view that has no way to call the app. So the texts here say what is true for
//! Agent, and the bar with "Use bundled frontend" stays on screen whatever the page draws.

use std::sync::Arc;
use std::time::Duration;

use ade_host::desktop::frontend::{FrontendState, Selection, Trust};
use ade_host::desktop::{Desktop, desktop_frontend_check, desktop_frontend_restore, desktop_frontend_retry, desktop_frontend_state, desktop_frontend_use};
use ade_host::shell::Url;
use ade_host::view::{Frame, Heard, Rect, Spec, View};
use gpui_kit::component::input::InputEvent;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, FocusHandle, Focusable as _, HighlightStyle, Role, SharedString, StyledText, Subscription, Task, Window, div, px, relative};
use serde_json::Value;

use crate::i18n::tr;
use crate::look::{look, mono_family, radius, text};
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::dialog::{self, Dialog, Handle, Header, Initial, body};
use crate::ui::kit::input::{Input, InputState};
use crate::ui::kit::toast_stack::{Toast, show};
use crate::ui::kit::tooltip::tip;
use crate::ui::workspace::controls::drags_window;
use crate::ui::workspace::title::INSET;
use crate::{host, pages};

/// The address Agent's own development server prints (`bun run dev` in `ade/web`).
const SERVER_PLACEHOLDER: &str = "http://127.0.0.1:5173";
const FIELD: &str = "Development server URL or build folder";
/// What the person reads before trusting a frontend: true for Agent, where T3 Code's frontend gets the full bridge.
const TRUST_WARNING: &str = "This frontend and future edits to it are drawn in a sandboxed frame of this window. It cannot read your sessions, files or settings and cannot run commands; like any web page, it can reach the network.";
/// A page can stall before its server sees a request; it stays, so a late answer still loads.
const SLOW: Duration = Duration::from_secs(8);

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Loading,
    Slow,
    Loaded,
}

/// The web view of one load. It closes with this.
struct Loaded {
    /// The address and the generation: each generation is a fresh load of the same address.
    key: (String, u32),
    label: String,
    view: Option<View>,
    phase: Phase,
    _work: [Task<()>; 2],
}

impl Drop for Loaded {
    fn drop(&mut self) {
        if let Some(view) = &self.view {
            let _ = view.close();
        }
    }
}

/// The custom frontend over the window, while one is in use; nothing while the bundled one is.
pub struct Layer {
    state: FrontendState,
    problem: SharedString,
    busy: bool,
    page: Option<Loaded>,
    _changes: Option<Subscription>,
}

fn known(cx: &App) -> bool {
    host::app(cx).try_state::<Desktop>().is_some()
}

impl Layer {
    pub fn new(window: &mut Window, cx: &mut Context<Layer>) -> Layer {
        let heard = known(cx).then(|| host::on_in("desktop-frontend", window, cx, |layer: &mut Layer, _: Value, window, cx| {
            // The View menu names the saved frontend.
            host::set_menu(cx);
            layer.read(window, cx);
        }));
        let mut layer = Layer { state: FrontendState::default(), problem: SharedString::default(), busy: false, page: None, _changes: heard };
        layer.read(window, cx);
        layer
    }

    pub fn saved(&self) -> Option<&Selection> {
        self.state.saved.as_ref()
    }

    /// Whether it lies over the window.
    pub fn is_shown(&self) -> bool {
        self.state.saved.is_some() && (self.state.url.is_some() || self.state.unavailable)
    }

    fn read(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !known(cx) {
            return;
        }
        self.state = desktop_frontend_state(host::state(cx));
        let wanted = self.state.url.clone().filter(|_| self.is_shown() && !self.state.unavailable).map(|url| (url, self.state.generation));
        if self.page.as_ref().map(|page| &page.key) != wanted.as_ref() {
            self.page = wanted.and_then(|key| self.load(key, window, cx));
        }
        cx.notify();
    }

    fn load(&mut self, key: (String, u32), window: &mut Window, cx: &mut Context<Self>) -> Option<Loaded> {
        let url = Url::parse(&key.0).ok()?;
        let (app, label) = (host::app(cx), format!("custom-frontend-{}", key.1));
        let (tell, heard) = async_channel::unbounded();
        let spec = Spec {
            label: label.clone(),
            window: host::label(window, cx),
            url,
            bounds: Rect { x: -2., y: -2., width: 1., height: 1. },
            hidden: false,
            profile: None,
            allows: Arc::new(|url| matches!(url.scheme(), "http" | "https")),
            heard: Arc::new(move |heard| {
                if let Heard::Frame(Frame::LoadingStateChanged { is_loading: false }) = heard {
                    let _ = tell.try_send(());
                }
            }),
        };
        let of = key.clone();
        let opening = cx.spawn_in(window, async move |this, cx| {
            let opened = View::open(&app, spec).await;
            let there = this.update(cx, |layer, cx| {
                let page = layer.page.as_mut().filter(|page| page.key == of);
                match (page, opened) {
                    (Some(page), Ok(view)) => page.view = Some(view),
                    // Another load took its place meanwhile.
                    (None, Ok(view)) => drop(view.close()),
                    (_, Err(error)) => layer.problem = error.into(),
                }
                cx.notify();
            });
            while there.is_ok() && heard.recv().await.is_ok() {
                // A page that says it failed has loaded too: the host knows which it was.
                let _ = this.update_in(cx, |layer, window, cx| {
                    if let Some(page) = &mut layer.page {
                        page.phase = Phase::Loaded;
                    }
                    layer.read(window, cx);
                });
            }
        });
        let slow = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SLOW).await;
            let _ = this.update(cx, |layer, cx| {
                if let Some(page) = layer.page.as_mut().filter(|page| page.phase == Phase::Loading) {
                    page.phase = Phase::Slow;
                    cx.notify();
                }
            });
        });
        Some(Loaded { key, label, view: None, phase: Phase::Loading, _work: [opening, slow] })
    }

    fn settle(&mut self, work: Task<Result<FrontendState, String>>, window: &mut Window, cx: &mut Context<Self>) {
        self.busy = true;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let done = work.await;
            let _ = this.update_in(cx, |layer, window, cx| {
                layer.busy = false;
                layer.problem = done.err().unwrap_or_default().into();
                layer.read(window, cx);
            });
        })
        .detach();
    }

    fn restore(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let work = host::call(desktop_frontend_restore, cx);
        self.settle(work, window, cx);
    }

    fn retry(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let work = host::call(desktop_frontend_retry, cx);
        self.settle(work, window, cx);
    }

    fn back(&self, id: &'static str, cx: &mut Context<Self>) -> Button {
        let label = tr("Use bundled frontend", cx);
        Button::new(id).variant(Variant::Secondary).size_of(Size::Sm).label(label).disabled(self.busy).on_click(cx.listener(|layer, _, window, cx| layer.restore(window, cx)))
    }

    fn again(&self, variant: Variant, cx: &mut Context<Self>) -> Button {
        let label = tr("Try again", cx);
        Button::new("try-again").variant(variant).size_of(Size::Sm).label(label).disabled(self.busy).on_click(cx.listener(|layer, _, window, cx| layer.retry(window, cx)))
    }

    /// What is loaded, and the way back, whatever the page draws.
    fn bar(&self, saved: &Selection, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let back = self.back("use-bundled", cx);
        let look = look(cx);
        let line = match &self.state.fingerprint {
            Some(fingerprint) => format!("{} · {fingerprint}", saved.label()),
            None => saved.label().to_string(),
        };
        let problem = (!self.problem.is_empty()).then(|| {
            let line = div().id("frontend-problem").role(Role::Alert).min_w_0().truncate().text_color(look.danger).child(self.problem.clone());
            tip(line, self.problem.clone())
        });
        text(drags_window(div().id("custom-frontend-bar")), 400, 12., 16.)
            .data("tag", "header")
            .flex()
            .flex_none()
            .h(px(40.))
            .items_center()
            .gap(px(12.))
            .border_b_1()
            .border_color(look.border)
            .bg(look.surface)
            .pl(px(INSET))
            .pr(px(12.))
            .child(div().flex_none().font_weight(gpui_kit::FontWeight(500.)).child("Custom frontend"))
            .child(div().flex_1().min_w_0().truncate().font_family(mono_family(cx)).child(line))
            .children(problem)
            .child(back)
    }

    /// T3 Code's page for a frontend that did not load.
    fn unavailable(&self, saved: &Selection, cx: &mut Context<Self>) -> AnyElement {
        let (again, back) = (self.again(Variant::Primary, cx), self.back("use-bundled-instead", cx));
        let about = match saved {
            Selection::Server { .. } => "Check the dev server, then try again.",
            Selection::Directory { .. } => "Build the web app into this folder. The window reloads when index.html appears.",
        };
        let page = text(div().id("custom-frontend-unavailable"), 400, 14., 20.)
            .role(Role::Alert)
            .flex()
            .flex_col()
            .gap(px(12.))
            .max_w(px(512.))
            .p(px(24.))
            .child(text(div().id("heading").role(Role::Heading).aria_level(1), 500, 18., 28.).child("Custom frontend unavailable"))
            .child(div().child(about))
            .child(div().font_family(mono_family(cx)).child(saved.label().to_string()))
            .child(div().flex().gap(px(8.)).child(again).child(back));
        div().flex().flex_1().min_h_0().items_center().justify_center().child(page).into_any_element()
    }

    fn frame(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(page) = &self.page else { return div().flex_1().into_any_element() };
        let slow = (page.phase == Phase::Slow).then(|| {
            let again = self.again(Variant::Secondary, cx);
            let (words, look) = (tr("Still waiting for the custom frontend to load.", cx), look(cx));
            text(div().id("custom-frontend-slow"), 400, 14., 20.)
                .role(Role::Status)
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .gap(px(12.))
                .border_b_1()
                .border_color(look.border)
                .bg(look.surface)
                .px(px(12.))
                .py(px(8.))
                .child(words)
                .child(again)
        });
        // On Windows a native view draws above the window's own dialogs.
        let under = cfg!(windows) && dialog::any_open(window, cx);
        let view = pages::view(&page.label, cx).filter(|_| !under);
        pages::show(&page.label, view.is_some(), cx);
        let frame = div().id("custom-frontend-frame").data("tag", "iframe").data("title", "Custom frontend").data("src", page.key.0.clone());
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .children(slow)
            .child(frame.relative().flex_1().min_h_0().w_full().children(view.map(|view| div().absolute().inset_0().child(view))))
            .into_any_element()
    }
}

impl Render for Layer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Layer>) -> impl IntoElement {
        let Some(saved) = self.state.saved.clone().filter(|_| self.is_shown()) else { return div().into_any_element() };
        let bar = self.bar(&saved, cx);
        let page = if self.state.unavailable || self.state.url.is_none() { self.unavailable(&saved, cx) } else { self.frame(window, cx) };
        let look = look(cx);
        div()
            .id("custom-frontend")
            .role(Role::Region)
            .aria_label("Custom frontend")
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .flex_col()
            .bg(look.background)
            .text_color(look.foreground)
            .child(bar)
            .child(page)
            .into_any_element()
    }
}

/// `desktop::RestoreFrontend`; the `desktop-frontend` event carries the new state to the window.
pub fn restore(window: &mut Window, cx: &mut App) {
    if desktop_frontend_state(host::state(cx)).saved.is_none() {
        show(Toast::info("The bundled frontend is already in use"), window, cx);
        return;
    }
    let work = host::call(desktop_frontend_restore, cx);
    window
        .spawn(cx, async move |cx| {
            if let Err(error) = work.await {
                let _ = cx.update(|window, cx| show(Toast::error("Could not restore the bundled frontend").description(error), window, cx));
            }
        })
        .detach();
}

/// The picker and, when the server must be compared first, its identity. Closes once the frontend is in use.
struct Picker {
    source: Entity<InputState>,
    error: Option<SharedString>,
    busy: bool,
    asking: Option<(Selection, Trust)>,
    cancel: FocusHandle,
    handle: Option<Handle>,
    _typed: Subscription,
}

fn trust_title(trust: &Trust) -> &'static str {
    if trust.changed { "The frontend server identity has changed" } else { "Trust this frontend server?" }
}

pub fn pick(saved: Option<Selection>, window: &mut Window, cx: &mut App) {
    let saved = saved.map(|saved| saved.label().to_string()).unwrap_or_default();
    let picker = cx.new(|cx| {
        let source = cx.new(|cx| InputState::new(window, cx).placeholder(SERVER_PLACEHOLDER).default_value(saved));
        let _typed = cx.subscribe_in(&source, window, |picker: &mut Picker, _, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { .. } => picker.check(window, cx),
            InputEvent::Change => {
                picker.error = None;
                cx.notify();
            }
            _ => {}
        });
        Picker { source, error: None, busy: false, asking: None, cancel: cx.focus_handle(), handle: None, _typed }
    });
    let field = picker.read(cx).source.focus_handle(cx);
    let (view, asked) = (picker.clone(), picker.clone());
    let handle = Dialog::new(move |handle, _, cx| {
        let title = view.read(cx).asking.as_ref().map_or("Custom frontend", |(_, trust)| trust_title(trust));
        div().child(Header::new(handle).title(title)).child(body().child(view.clone()))
    })
    .w(px(544.))
    .max_w(relative(0.94))
    .initial_focus(Initial::This(field))
    .on_ask(move |_, _, cx| !asked.read(cx).busy)
    .open(window, cx);
    picker.update(cx, |picker, _| picker.handle = Some(handle));
}

impl Picker {
    /// The address takes the keyboard after each answer, for the correction.
    fn refuse(&mut self, error: String, window: &mut Window, cx: &mut Context<Self>) {
        (self.busy, self.error) = (false, Some(error.into()));
        if self.asking.is_none() {
            window.focus(&self.source.focus_handle(cx), cx);
        }
        cx.notify();
    }

    fn check(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = self.source.read(cx).value().trim().to_string();
        if self.busy || input.is_empty() {
            return;
        }
        self.busy = true;
        cx.notify();
        let checked = host::call(move |app| desktop_frontend_check(app, input), cx);
        cx.spawn_in(window, async move |this, cx| {
            let checked = checked.await;
            let _ = this.update_in(cx, |picker, window, cx| match checked {
                Ok(candidate) => {
                    (picker.busy, picker.error) = (false, None);
                    match candidate.trust {
                        Some(trust) => {
                            picker.asking = Some((candidate.selection, trust));
                            // T3 Code's message box answers Cancel by default: Enter must not trust.
                            window.focus(&picker.cancel, cx);
                            cx.notify();
                        }
                        None => picker.take(candidate.selection, window, cx),
                    }
                }
                Err(error) => picker.refuse(error, window, cx),
            });
        })
        .detach();
    }

    fn take(&mut self, selection: Selection, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        cx.notify();
        let used = host::call(move |app| desktop_frontend_use(app, selection), cx);
        cx.spawn_in(window, async move |this, cx| {
            let used = used.await;
            let _ = this.update_in(cx, |picker, window, cx| match used {
                Ok(_) => picker.close(window, cx),
                Err(error) => picker.refuse(error, window, cx),
            });
        })
        .detach();
    }

    fn browse(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.busy = true;
        cx.notify();
        let caller = host::caller(window, cx);
        let picked = host::call(move |_| ade_host::folder_dialog::project_pick_folder(caller, None), cx);
        cx.spawn_in(window, async move |this, cx| {
            let picked = picked.await;
            let _ = this.update_in(cx, |picker, window, cx| match picked {
                Ok(folder) => {
                    picker.busy = false;
                    if let Some(folder) = folder {
                        picker.source.update(cx, |source, cx| source.set_value(folder, window, cx));
                        picker.error = None;
                    }
                    window.focus(&picker.source.focus_handle(cx), cx);
                    cx.notify();
                }
                Err(error) => picker.refuse(error, window, cx),
            });
        })
        .detach();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.busy = false;
        if let Some(handle) = self.handle.clone() {
            window.defer(cx, move |window, cx| handle.close(window, cx));
        }
    }

    fn choose(&self, cx: &mut Context<Self>) -> AnyElement {
        let empty = self.source.read(cx).value().trim().is_empty();
        let browse = Button::new("browse").variant(Variant::Secondary).size_of(Size::Sm).label("Browse…").disabled(self.busy).on_click(cx.listener(|picker, _, window, cx| picker.browse(window, cx)));
        let cancel = Button::new("cancel").variant(Variant::Ghost).size_of(Size::Sm).label("Cancel").disabled(self.busy).on_click(cx.listener(|picker, _, window, cx| picker.close(window, cx)));
        let trust = Button::new("trust").size_of(Size::Sm).label("Trust and Use").disabled(self.busy || empty).on_click(cx.listener(|picker, _, window, cx| picker.check(window, cx)));
        let (quiet, mono) = (look(cx).text_secondary, HighlightStyle::default());
        let hint = "For a development server, run bun run dev in ade/web and enter the address it prints. For a build, enter the folder that holds index.html.";
        let family = mono_family(cx);
        let code = ["bun run dev", "ade/web", "index.html"].map(|code| {
            let at = hint.find(code).unwrap_or_default();
            (at..at + code.len(), mono)
        });
        let hint = StyledText::new(hint).with_highlights(code).with_font_family_overrides(["bun run dev", "ade/web", "index.html"].map(|code| {
            let at = hint.find(code).unwrap_or_default();
            (at..at + code.len(), family.clone())
        }));
        let look = look(cx);
        let note = text(div().id("trust-note"), 400, 12., 16.)
            .role(Role::Note)
            .flex()
            .flex_col()
            .gap(px(4.))
            .rounded(radius::CONTROL)
            .border_1()
            .border_color(look.border)
            .bg(look.surface_muted)
            .p(px(12.))
            .child(div().font_weight(gpui_kit::FontWeight(500.)).child("Only use code you trust."))
            .child(div().child(TRUST_WARNING));
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(div().text_color(quiet).child("Agent will load this frontend at startup. Switch back anytime from View."))
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap(px(8.))
                    .child(div().flex_1().min_w_0().child(Input::new(&self.source, FIELD).labelled().error(self.error.clone())))
                    .child(browse),
            )
            .child(text(div(), 400, 12., 16.).text_color(quiet).child(hint))
            .child(note)
            .child(div().flex().justify_end().gap(px(8.)).child(cancel).child(trust))
            .into_any_element()
    }

    /// The server's identity, for the person to compare with what its terminal printed.
    fn identity(&self, selection: &Selection, trust: &Trust, cx: &mut Context<Self>) -> AnyElement {
        let cancel = Button::new("cancel").variant(Variant::Ghost).size_of(Size::Sm).label("Cancel").track_focus(&self.cancel).disabled(self.busy);
        let cancel = cancel.on_click(cx.listener(|picker, _, window, cx| {
            (picker.asking, picker.error) = (None, None);
            window.focus(&picker.source.focus_handle(cx), cx);
            cx.notify();
        }));
        let of = selection.clone();
        let take = Button::new("trust").size_of(Size::Sm).label("Trust and Use").disabled(self.busy).on_click(cx.listener(move |picker, _, window, cx| picker.take(of.clone(), window, cx)));
        let (family, danger) = (mono_family(cx), look(cx).danger);
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(div().font_family(family.clone()).child(trust.server.clone()))
            .when(trust.plain_http, |body| body.child(div().child("Plain HTTP can expose your code and hot reload traffic to others on this network. Use Tailscale on shared networks.")))
            .child(div().child("Compare this fingerprint with the one printed in the server terminal. Only continue if they match and you trust the network."))
            .child(div().id("fingerprint").data("tag", "code").role(Role::Code).aria_label("Fingerprint").font_family(family).child(trust.fingerprint.clone()))
            .children(self.error.clone().map(|error| div().id("trust-error").role(Role::Alert).text_color(danger).child(error)))
            .child(div().flex().justify_end().gap(px(8.)).child(cancel).child(take))
            .into_any_element()
    }
}

impl Render for Picker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Picker>) -> impl IntoElement {
        match self.asking.clone() {
            Some((selection, trust)) => self.identity(&selection, &trust, cx),
            None => self.choose(cx),
        }
    }
}
