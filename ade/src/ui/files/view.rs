//! What the previews share: their notes, the small buttons of a toolbar, the find field (`find-bar.tsx`) and reading a
//! file for one.

use std::future::Future as _;
use std::pin::pin;
use std::rc::Rc;
use std::task::Poll;
use std::time::Duration;

use ade_host::file_preview::{PreviewStat, preview_read};
use gpui_kit::component::input as kit;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, AnyView, App, AsyncApp, ClickEvent, Context, Div, Entity, FocusHandle, Focusable as _, KeyDownEvent, Role, SharedString, Stateful, Subscription, Task, Window, base, div, px};

use super::{binary, find};
use crate::i18n::tr;
use crate::look::{duration, fade, look, radius, text};
use crate::ui::icons::icon;
use crate::ui::kit::input::InputState;
use crate::ui::kit::selectable::Texts;
use crate::ui::kit::{focus_ring, focus_visible, tooltip};
use crate::ui::nav::OpenFile;

/// The most one read asks for.
const READ: u64 = 16 << 20;

/// Shows another file of the workspace: what a link in a preview leads to.
pub type OpenPath = Rc<dyn Fn(OpenFile, &mut Window, &mut App)>;

/// A file as its preview gets it.
#[derive(Clone)]
pub struct Source {
    pub session: String,
    pub stat: Rc<PreviewStat>,
    pub open: OpenPath,
    /// The surface of the preview, which takes the keyboard when the file opens.
    pub focus: FocusHandle,
}

impl Source {
    /// The folder of the session, as the host names it.
    pub fn folder(&self) -> String {
        let absolute = self.stat.absolute.replace('\\', "/");
        absolute.strip_suffix(self.path()).unwrap_or(&absolute).to_string()
    }

    pub fn path(&self) -> &str {
        &self.stat.path
    }

    pub fn name(&self) -> &str {
        self.stat.path.rsplit('/').next().unwrap_or_default()
    }
}

/// A preview in the Files tab.
pub trait Preview: Render {
    /// The file changed on disk; what shows stays until the new content is there.
    fn reload(&mut self, stat: Rc<PreviewStat>, window: &mut Window, cx: &mut Context<Self>);
}

/// An open preview, whatever its view is.
pub trait Handle {
    fn view(&self) -> AnyView;
    fn reload(&self, stat: Rc<PreviewStat>, window: &mut Window, cx: &mut App);
}

impl<V: Preview> Handle for Entity<V> {
    fn view(&self) -> AnyView {
        self.clone().into()
    }

    fn reload(&self, stat: Rc<PreviewStat>, window: &mut Window, cx: &mut App) {
        self.update(cx, |view, cx| view.reload(stat, window, cx));
    }
}

pub enum Load<T> {
    /// What the wait says: "Loading…" or how far it is.
    Wait(SharedString),
    Failed(SharedString),
    Ready(T),
}

impl<T> Load<T> {
    pub fn new(cx: &App) -> Load<T> {
        Load::Wait(tr("Loading…", cx))
    }

    /// What was read, or the note that stands for it.
    pub fn show(&self, cx: &App) -> Result<&T, AnyElement> {
        match self {
            Load::Wait(line) => Err(waiting(line.clone(), cx)),
            Load::Failed(error) => Err(failure(error.clone(), cx)),
            Load::Ready(content) => Ok(content),
        }
    }
}

pub fn waiting(line: SharedString, cx: &App) -> AnyElement {
    text(div(), 400, 14., 20.).id("loading").role(Role::Status).aria_label(line.clone()).p(px(16.)).text_color(look(cx).text_secondary).child(line).into_any_element()
}

pub fn failure(line: impl Into<SharedString>, cx: &App) -> AnyElement {
    let line = line.into();
    text(div(), 400, 14., 20.).id("failure").role(Role::Alert).aria_label(line.clone()).p(px(16.)).text_color(look(cx).danger).child(line).into_any_element()
}

/// The first `size` bytes of a file; `read` hears how many are there. A file that shrank meanwhile ends early.
pub async fn read(session: &str, path: &str, size: u64, mut read: impl FnMut(u64, &mut AsyncApp), cx: &mut AsyncApp) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::with_capacity(size as usize);
    while (bytes.len() as u64) < size {
        let (id, file, at) = (session.to_string(), path.to_string(), bytes.len() as u64);
        let length = (size - at).min(READ) as u32;
        let part = cx.update(|cx| crate::host::call(move |app| async move { preview_read(app.state(), id, file, at, length).await }, cx)).await?;
        if part.is_empty() {
            break;
        }
        bytes.extend(part);
        read(bytes.len() as u64, cx);
    }
    bytes.truncate(size as usize);
    Ok(bytes)
}

/// Reads the whole file, makes the content of it off the main thread and puts it where `place` says.
pub fn load<V: 'static, T: Send + 'static>(
    file: &Source,
    max: u64,
    make: impl FnOnce(Vec<u8>) -> Result<T, String> + Send + 'static,
    place: impl Fn(&mut V, Load<T>, &mut Context<V>) + 'static,
    cx: &mut Context<V>,
) -> Task<()> {
    let (session, path, size) = (file.session.clone(), file.stat.path.clone(), file.stat.size);
    cx.spawn(async move |this, cx| {
        let made = if size > max {
            Err(format!("{path} is {}, over the {} this preview loads. Reveal it or open it in another app.", binary::format_bytes(size), binary::format_bytes(max)))
        } else {
            match read(&session, &path, size, |_, _| (), cx).await {
                Ok(bytes) => cx.background_spawn(async move { make(bytes) }).await,
                Err(error) => Err(error),
            }
        };
        let _ = this.update(cx, |view, cx| {
            place(view, made.map_or_else(|error| Load::Failed(error.into()), Load::Ready), cx);
            cx.notify();
        });
    })
}

/// Runs `work` off the main thread and puts its answer where `place` says; None once `limit` is over, when nobody waits
/// for it any more.
pub fn limited<V: 'static, T: Send + 'static>(
    limit: Duration,
    work: impl FnOnce() -> T + Send + 'static,
    place: impl FnOnce(&mut V, Option<T>, &mut Context<V>) + 'static,
    cx: &mut Context<V>,
) -> Task<()> {
    let working = cx.background_spawn(async move { work() });
    let over = cx.background_executor().timer(limit);
    cx.spawn(async move |this, cx| {
        let (mut working, mut over) = (pin!(working), pin!(over));
        let done = std::future::poll_fn(|context| match working.as_mut().poll(context) {
            Poll::Ready(done) => Poll::Ready(Some(done)),
            Poll::Pending => over.as_mut().poll(context).map(|()| None),
        });
        let done = done.await;
        let _ = this.update(cx, |view, cx| {
            place(view, done, cx);
            cx.notify();
        });
    })
}

type Click = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// A glyph of 16 px that is a button (`IconButton`): 28 px wide, 24 in a file's toolbar.
#[derive(IntoElement)]
pub struct Tool {
    id: &'static str,
    icon: &'static str,
    label: SharedString,
    size: f32,
    pressed: Option<bool>,
    disabled: bool,
    click: Option<Click>,
}

impl Tool {
    /// `label` is an English text of the catalog, which may change with what the button does next; `id` stays.
    pub fn new(id: &'static str, icon: &'static str, label: &str, cx: &App) -> Tool {
        Tool { id, icon, label: tr(label, cx), size: 28., pressed: None, disabled: false, click: None }
    }

    pub fn small(mut self) -> Tool {
        self.size = 24.;
        self
    }

    pub fn pressed(mut self, pressed: bool) -> Tool {
        self.pressed = Some(pressed);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Tool {
        self.disabled = disabled;
        self
    }

    pub fn on_click(mut self, click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Tool {
        self.click = Some(Rc::new(click));
        self
    }
}

impl RenderOnce for Tool {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = window.use_keyed_state(self.id, cx, |_, cx| cx.focus_handle()).read(cx).clone();
        let ring = focus_visible(&focus, window).then(|| focus_ring(radius::MD, 0., 1., cx));
        let look = look(cx);
        let (over, strong) = (look.surface_muted, look.foreground);
        let button = base::Button::new(self.id)
            .track_focus(&focus)
            .accessibility_label(self.label.clone())
            .disabled(self.disabled)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(self.size))
            .rounded(radius::MD)
            .text_color(if self.pressed == Some(true) { strong } else { look.text_secondary })
            .when_some(self.pressed, |button, pressed| button.aria_toggled(if pressed { gpui_kit::Toggled::True } else { gpui_kit::Toggled::False }))
            .when(self.disabled, |button| button.opacity(0.5))
            .when(!self.disabled, |button| button.hover(move |style| style.bg(over).text_color(strong)))
            .when_some(self.click.filter(|_| !self.disabled), |button, click| button.on_click(move |event, window, cx| click(event, window, cx)))
            .child(icon(self.icon, 16.))
            .children(ring);
        tooltip::tip(button, self.label)
    }
}

/// What a preview hears from its find field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Found {
    /// Another query, or none once the field is closed.
    Query,
    /// Another match is the active one.
    Step,
}

/// The find field over a view, with what it looks for and which match is active.
pub struct Find {
    input: Entity<InputState>,
    label: &'static str,
    pub open: bool,
    pub query: String,
    pub count: usize,
    pub active: Option<usize>,
    /// Where the keyboard goes when the field closes.
    back: FocusHandle,
    _typed: Subscription,
}

impl gpui_kit::EventEmitter<Found> for Find {}

impl Find {
    pub fn new(label: &'static str, back: &FocusHandle, window: &mut Window, cx: &mut Context<Find>) -> Find {
        let placeholder = tr(label, cx);
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let typed = cx.subscribe_in(&input, window, |this, input, event: &kit::InputEvent, _, cx| {
            if matches!(event, kit::InputEvent::Change) {
                let query = input.read(cx).value().to_string();
                if query != this.query {
                    (this.query, this.active, this.count) = (query, None, 0);
                    cx.emit(Found::Query);
                    cx.notify();
                }
            }
        });
        Find { input, label, open: false, query: String::new(), count: 0, active: None, back: back.clone(), _typed: typed }
    }

    pub fn show(&mut self, window: &mut Window, cx: &mut Context<Find>) {
        self.open = true;
        self.input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        cx.notify();
    }

    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Find>) {
        self.open = false;
        (self.query, self.active, self.count) = (String::new(), None, 0);
        self.input.update(cx, |input, cx| input.set_value("", window, cx));
        self.back.focus(window, cx);
        cx.emit(Found::Query);
        cx.notify();
    }

    fn step(&mut self, forward: bool, cx: &mut Context<Find>) {
        self.active = find::step(self.active, forward, self.count);
        cx.emit(Found::Step);
        cx.notify();
    }

    /// What the search found; the first match becomes active when none is.
    pub fn found(&mut self, count: usize, cx: &mut Context<Find>) {
        let active = if count == 0 { None } else { Some(self.active.unwrap_or(0).min(count - 1)) };
        if (self.count, self.active) != (count, active) {
            (self.count, self.active) = (count, active);
            cx.notify();
        }
    }

    /// mod+F in a preview opens the field: for the capture of its keys.
    pub fn key(this: &Entity<Find>, event: &KeyDownEvent, window: &mut Window, cx: &mut App) {
        let keys = &event.keystroke;
        if keys.key == "f" && keys.modifiers.secondary(cx) && !keys.modifiers.alt && !keys.modifiers.shift {
            cx.stop_propagation();
            window.prevent_default();
            this.update(cx, |find, cx| find.show(window, cx));
        }
    }

    /// The strip of a preview that holds the field, None while it is closed.
    pub fn strip(this: &Entity<Find>, cx: &App) -> Option<Div> {
        this.read(cx).open.then(|| div().relative().flex_none().h(px(44.)).border_b_1().border_color(look(cx).border_subtle).child(this.clone()))
    }
}

impl Render for Find {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Find>) -> impl IntoElement {
        if !self.open {
            return div().into_any_element();
        }
        let count = SharedString::from(find::count(&self.query, self.count, self.active));
        let field = kit::Input::new(&self.input).appearance(false).bordered(false).focus_bordered(false).aria_label(tr(self.label, cx)).h_auto().py_0().px(px(8.)).text_size(px(13.)).line_height(px(19.5));
        let (previous, next, close) = (Tool::new("previous", "chevron-up", "Previous match", cx), Tool::new("next", "chevron-down", "Next match", cx), Tool::new("close", "close", "Close find", cx));
        let look = look(cx);
        div()
            .id("find")
            .role(Role::Search)
            .absolute()
            .top(px(8.))
            .right(px(16.))
            .flex()
            .items_center()
            .gap(px(4.))
            .p(px(4.))
            .rounded(radius::LG)
            .border_1()
            .border_color(look.border)
            .bg(look.surface)
            .shadow(crate::look::raised())
            .occlude()
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                match event.keystroke.key.as_str() {
                    "escape" => this.close(window, cx),
                    "enter" if !event.keystroke.modifiers.secondary(cx) => this.step(!event.keystroke.modifiers.shift, cx),
                    _ => return,
                }
                cx.stop_propagation();
                window.prevent_default();
            }))
            .child(div().w(px(200.)).child(field))
            .child(text(div().id("find-count"), 400, 12., 16.).role(Role::Status).aria_label(count.clone()).w(px(72.)).text_color(look.text_secondary).child(count))
            .child(previous.on_click(cx.listener(|this, _, _, cx| this.step(false, cx))))
            .child(next.on_click(cx.listener(|this, _, _, cx| this.step(true, cx))))
            .child(close.on_click(cx.listener(|this, _, window, cx| this.close(window, cx))))
            .into_any_element()
    }
}

/// The colors of a match and of the active one.
pub fn marks(cx: &App) -> (gpui_kit::Hsla, gpui_kit::Hsla) {
    let warning = look(cx).warning;
    (fade(warning, 0.35), fade(warning, 0.8))
}

/// Marks what `find` looks for in the texts of a document, tells it how many there are, and scrolls to the active one
/// when `reveal` was set by a step or another query.
pub fn mark(find: &Entity<Find>, texts: &Texts, scroll: &gpui_kit::ScrollHandle, reveal: &Rc<std::cell::Cell<bool>>, window: &mut Window, cx: &mut App) {
    let (query, active) = (find.read(cx).query.clone(), find.read(cx).active);
    let Some(pattern) = find::Pattern::new(&query) else { return };
    let whole = texts.whole();
    let places: Vec<_> = pattern.matches(&whole).collect();
    let active = if places.is_empty() { None } else { Some(active.unwrap_or(0).min(places.len() - 1)) };
    let (found, current) = marks(cx);
    let view = scroll.bounds();
    for (nth, place) in places.iter().enumerate() {
        let boxes = texts.boxes(place.clone());
        if active == Some(nth)
            && let Some(first) = boxes.first()
            && reveal.replace(false)
            && (first.top() < view.top() || first.bottom() > view.bottom())
        {
            let mut offset = scroll.offset();
            offset.y = (offset.y - (first.center().y - view.center().y)).clamp(-scroll.max_offset().y, px(0.));
            scroll.set_offset(offset);
            window.refresh();
        }
        for bounds in boxes.into_iter().filter(|bounds| bounds.intersects(&view)) {
            window.paint_quad(gpui_kit::fill(bounds, if active == Some(nth) { current } else { found }));
        }
    }
    let (find, count) = (find.clone(), places.len());
    if find.read(cx).count != count || find.read(cx).active != active {
        // A view may not change while it draws.
        window.on_next_frame(move |_, cx| find.update(cx, |find, cx| find.found(count, cx)));
    }
}

/// The frame of a preview: its strip of finding on top, its keys, and `content` below.
/// `strip` puts the field first; a view with lines of its own over it puts it where it belongs.
pub fn frame(name: &'static str, find: &Entity<Find>, strip: bool, cx: &App) -> Stateful<Div> {
    let keys = find.clone();
    div()
        .id(name)
        .key_context("Preview")
        .relative()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .min_w_0()
        .capture_key_down(move |event, window, cx| Find::key(&keys, event, window, cx))
        .children(if strip { Find::strip(find, cx) } else { None })
}

/// A small line over a preview: the size of a binary file, what is left out.
pub fn strip(line: impl Into<SharedString>, muted: bool, cx: &App) -> Div {
    let look = look(cx);
    text(div(), 400, 12., 16.).flex_none().border_b_1().border_color(look.border_subtle).px(px(12.)).py(px(6.)).text_color(look.text_secondary).when(muted, |line| line.bg(look.surface_muted)).child(line.into())
}

/// The hover of a plain row or link: the muted surface, at once.
pub fn hovered(el: Stateful<Div>, cx: &App) -> Stateful<Div> {
    let (over, strong) = (look(cx).surface_muted, look(cx).foreground);
    el.hover(move |style| style.bg(over).text_color(strong)).transition_colors(duration::FAST)
}
