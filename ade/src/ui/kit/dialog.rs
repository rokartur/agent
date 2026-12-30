//! `@rokartur/ui/dialog`: a window over the dimmed rest, opened from anywhere; one opened from another stacks over it.
//!
//! ```ignore
//! Dialog::new(|dialog, _, _| {
//!     div().child(Header::new(dialog).title("Rename session")).child(body().child(…))
//! })
//! .w(px(480.))
//! .open(window, cx);
//! ```
//!
//! The content is built in every frame; what it remembers lives in an entity it shows.

use std::rc::Rc;
use std::time::Duration;

use gpui_kit::base::{self, Root, RootPlugin};
use gpui_kit::prelude::*;
use gpui_kit::{
    AbsoluteLength, AnyElement, App, BorderStyle, Context, DefiniteLength, Div, ElementId, Entity, FocusHandle, Length, Pixels, PressPace, Role, ScrollHandle, SharedString, Size, StyleRefinement,
    Subscription, WeakEntity, Window, canvas, div, px, quad, transparent_black,
};

use super::label::Label;
pub use super::markdown::prose;
pub use super::overlay::Initial;
use super::overlay::{CONTEXT, Close, GROW, Kind, Layer, Motion, Pose, Reason, give_back, listen, lost_in, returning};
use super::{focus_ring, focus_visible};
use crate::look::elements::Asks;
use crate::look::page::length;
use crate::look::{duration, fade, floating, look, radius, text};
use crate::ui::icons::icon;
use crate::ui::popup;

type Content = Rc<dyn Fn(&Handle, &mut Window, &mut App) -> AnyElement>;
type Closed = Rc<dyn Fn(&mut Window, &mut App)>;
type Named = Rc<dyn Fn(&App) -> SharedString>;
type Asked = Rc<dyn Fn(Reason, &mut Window, &mut App) -> bool>;

/// A dialog to open. The style methods write over its panel: 440 px wide, as high as its content up to the window.
pub struct Dialog {
    content: Content,
    alert: bool,
    name: Option<SharedString>,
    names: Option<Named>,
    widths: Option<Rc<dyn Fn(&App) -> Pixels>>,
    initial: Initial,
    own: Option<FocusHandle>,
    returns: Option<FocusHandle>,
    asked: Option<Asked>,
    closed: Option<Closed>,
    fades: bool,
    style: StyleRefinement,
}

impl Dialog {
    pub fn new<E: IntoElement>(content: impl Fn(&Handle, &mut Window, &mut App) -> E + 'static) -> Dialog {
        Dialog {
            content: Rc::new(move |dialog, window, cx| content(dialog, window, cx).into_any_element()),
            alert: false,
            name: None,
            names: None,
            widths: None,
            initial: Initial::default(),
            own: None,
            returns: None,
            asked: None,
            closed: None,
            fades: false,
            style: StyleRefinement::default(),
        }
    }

    /// A dialog whose content `view` builds, drawn again whenever the view changes: the engine redraws for what a frame
    /// read, and an update alone is no read.
    pub fn of<V: 'static, E: IntoElement>(view: &Entity<V>, content: impl Fn(&mut V, &Handle, &mut Window, &mut Context<V>) -> E + 'static) -> Dialog {
        let view = view.clone();
        Dialog::new(move |dialog, window, cx| {
            let _ = view.read(cx);
            view.update(cx, |view, cx| content(view, dialog, window, cx).into_any_element())
        })
    }

    /// A decision to make: a press beside it does not close it, `AlertDialog`.
    pub fn alert(mut self) -> Dialog {
        self.alert = true;
        self
    }

    /// It fades out once it closes. Most go at once: whatever asked for them takes them away with their question.
    pub fn fades(mut self) -> Dialog {
        self.fades = true;
        self
    }

    /// Its name for a screen reader; the title it shows, as a rule.
    pub fn name(mut self, name: impl Into<SharedString>) -> Dialog {
        self.name = Some(name.into());
        self
    }

    /// Its name where the title changes while it is open.
    pub fn names(mut self, names: impl Fn(&App) -> SharedString + 'static) -> Dialog {
        self.names = Some(Rc::new(names));
        self
    }

    /// Its width where that changes while it is open.
    pub fn widths(mut self, widths: impl Fn(&App) -> Pixels + 'static) -> Dialog {
        self.widths = Some(Rc::new(widths));
        self
    }

    pub fn initial_focus(mut self, initial: Initial) -> Dialog {
        self.initial = initial;
        self
    }

    /// The dialog itself has the keyboard, as `focus`, when it opens and while no control in it has. Its content hears the
    /// keys then, Escape too: `Handle::escape`.
    pub fn holds_focus(mut self, focus: &FocusHandle) -> Dialog {
        self.own = Some(focus.clone());
        self.initial = Initial::This(focus.clone());
        self
    }

    /// Asked before Escape, a press beside it or its close button closes it; false keeps it open.
    pub fn on_ask(mut self, asked: impl Fn(Reason, &mut Window, &mut App) -> bool + 'static) -> Dialog {
        self.asked = Some(Rc::new(asked));
        self
    }

    /// Called once it closed, however it did.
    pub fn on_close(mut self, closed: impl Fn(&mut Window, &mut App) + 'static) -> Dialog {
        self.closed = Some(Rc::new(closed));
        self
    }

    pub fn open(self, window: &mut Window, cx: &mut App) -> Handle {
        let host = Root::read(window, cx).plugin::<Dialogs>().expect("kit::install ran before the window opened");
        let returns = self.returns.clone().or_else(|| returning(window, cx));
        let (weak, focus) = (host.downgrade(), self.own.clone().unwrap_or_else(|| cx.focus_handle()));
        let id = host.update(cx, |host, _| {
            host.last += 1;
            host.last
        });
        let handle = Handle { id, host: weak };
        let closes = handle.clone();
        let close = Box::new(move |reason, window: &mut Window, cx: &mut App| closes.ask(reason, window, cx));
        let layer = Layer::open(Kind::Dialog, &focus, returns, close, window, cx);
        // What is typed before its first frame belongs to its field already.
        if let Initial::This(field) = &self.initial {
            field.focus(window, cx);
        }
        host.update(cx, |host, cx| {
            let initial = Some(self.initial.clone());
            let name = self.name.clone();
            host.stack.push(Shown { id, name, title: None, dialog: Rc::new(self), layer: Some(layer), focus, panel: cx.focus_handle(), scroll: ScrollHandle::new(), initial });
            cx.notify();
        });
        handle
    }
}

impl Styled for Dialog {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// An open dialog.
#[derive(Clone)]
pub struct Handle {
    id: usize,
    host: WeakEntity<Dialogs>,
}

impl Handle {
    /// Closes it without asking.
    pub fn close(&self, window: &mut Window, cx: &mut App) {
        let Some(host) = self.host.upgrade() else { return };
        let closing = host.update(cx, |host, cx| {
            let at = host.stack.iter().position(|shown| shown.id == self.id)?;
            let shown = &mut host.stack[at];
            let layer = shown.layer.take()?;
            let closing = (layer, shown.focus.clone(), shown.dialog.closed.clone());
            if !shown.dialog.fades {
                host.stack.remove(at);
            }
            cx.notify();
            Some(closing)
        });
        if let Some((layer, focus, closed)) = closing {
            give_back(&focus, layer.returns.clone(), window, cx);
            if let Some(closed) = closed {
                closed(window, cx);
            }
        }
    }

    /// Its name for a screen reader, once its title says something else.
    pub fn rename(&self, name: &'static str, cx: &mut App) {
        let Some(host) = self.host.upgrade() else { return };
        host.update(cx, |host, cx| {
            if let Some(shown) = host.stack.iter_mut().find(|shown| shown.id == self.id) {
                shown.name = Some(name.into());
                cx.notify();
            }
        });
    }

    /// The title it shows names it where nothing else does, as `aria-labelledby` did.
    fn titled(&self, title: &SharedString, window: &mut Window, cx: &mut App) {
        let (Some(host), id, title) = (self.host.upgrade(), self.id, title.clone()) else { return };
        let same = |shown: &Shown| shown.id != id || shown.title.as_ref() == Some(&title);
        if host.read(cx).stack.iter().all(same) {
            return;
        }
        window.defer(cx, move |_, cx| {
            host.update(cx, |host, cx| {
                if let Some(shown) = host.stack.iter_mut().find(|shown| shown.id == id) {
                    shown.title = Some(title);
                    cx.notify();
                }
            });
        });
    }

    pub fn is_open(&self, cx: &App) -> bool {
        self.host.upgrade().is_some_and(|host| host.read(cx).stack.iter().any(|shown| shown.id == self.id && shown.layer.is_some()))
    }

    /// Whether something in it has the focus, its close button too.
    pub fn contains_focused(&self, window: &Window, cx: &App) -> bool {
        let Some(host) = self.host.upgrade() else { return false };
        host.read(cx).stack.iter().find(|shown| shown.id == self.id && shown.layer.is_some()).is_some_and(|shown| shown.focus.contains_focused(window, cx))
    }

    /// What Escape does in it: it asks and closes.
    pub fn escape(&self, window: &mut Window, cx: &mut App) {
        self.ask(Reason::Escape, window, cx);
    }

    fn ask(&self, reason: Reason, window: &mut Window, cx: &mut App) {
        let dialog = self.host.upgrade().and_then(|host| host.read(cx).stack.iter().find(|shown| shown.id == self.id).map(|shown| shown.dialog.clone()));
        let Some(dialog) = dialog.filter(|dialog| !(dialog.alert && reason == Reason::Outside)) else { return };
        if dialog.asked.clone().is_none_or(|asked| asked(reason, window, cx)) {
            self.close(window, cx);
        }
    }
}

struct Shown {
    id: usize,
    name: Option<SharedString>,
    title: Option<SharedString>,
    dialog: Rc<Dialog>,
    /// Gone once it closes; one that fades stays in the stack until it has.
    layer: Option<Rc<Layer>>,
    focus: FocusHandle,
    panel: FocusHandle,
    scroll: ScrollHandle,
    initial: Option<Initial>,
}

/// The dialogs of a window, from the first opened to the topmost.
pub struct Dialogs {
    stack: Vec<Shown>,
    last: usize,
    _lost: Subscription,
}

pub fn install(cx: &mut App) {
    Root::register_plugin(cx, |window, cx: &mut Context<Dialogs>| {
        // A control that goes while it has the focus leaves it to its dialog, which hears the keys and gives the focus
        // back when it closes. What closes or opens now moves the focus in the same step, which may come after this frame.
        let lost = cx.on_focus_lost(window, |dialogs, window, cx| {
            if let Some(panel) = dialogs.panel().filter(|panel| lost_in(panel, window, cx)) {
                return panel.focus(window, cx);
            }
            let lost = window.focused(cx);
            cx.defer_in(window, move |dialogs, window, cx| {
                if let Some(panel) = dialogs.panel().filter(|_| window.focused(cx) == lost) {
                    panel.focus(window, cx);
                }
            });
        });
        Dialogs { stack: Vec::new(), last: 0, _lost: lost }
    });
}

/// Whether a dialog covers the window, whose own shortcuts rest then.
pub fn any_open(window: &Window, cx: &App) -> bool {
    Root::read(window, cx).plugin::<Dialogs>().is_some_and(|host| host.read(cx).stack.iter().any(|shown| shown.layer.is_some()))
}

impl Dialogs {
    /// What has the focus in the topmost dialog when none of its controls does.
    fn panel(&self) -> Option<FocusHandle> {
        let top = self.stack.iter().rfind(|shown| shown.layer.is_some())?;
        Some(if top.dialog.own.is_some() { top.focus.clone() } else { top.panel.clone() })
    }
}

impl RootPlugin for Dialogs {
    fn has_open_layers(&self, _: &App) -> bool {
        !self.stack.is_empty()
    }
}

const PANEL: Motion = Motion { enter: duration::FAST, exit: duration::FAST, slide: duration::CONSIDERED, from: 8., to: 4., grow: GROW, small: 0.96, shrunk: 0.98 };
const BACKDROP: Motion = Motion { enter: duration::STANDARD, exit: duration::FAST, slide: Duration::ZERO, from: 0., to: 0., grow: Duration::ZERO, small: 1., shrunk: 1. };

impl Render for Dialogs {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Dialogs>) -> impl IntoElement {
        let top = self.stack.iter().rposition(|shown| shown.layer.is_some());
        let mut gone = Vec::new();
        let host = cx.entity();
        let mut drawn = Vec::new();
        for (index, shown) in self.stack.iter().enumerate() {
            let open = shown.layer.is_some();
            let panel = PANEL.sample(&ElementId::from(("dialog", shown.id)), open, window, cx);
            let backdrop = BACKDROP.sample(&ElementId::from(("backdrop", shown.id)), open, window, cx);
            let Some(pose) = panel else {
                gone.push(shown.id);
                continue;
            };
            drawn.push(draw(shown, index, top == Some(index), pose, backdrop.map_or(0., |pose| pose.opacity), &host, window, cx));
        }
        if !gone.is_empty() {
            cx.defer(move |cx| host.update(cx, |host, _| host.stack.retain(|shown| !gone.contains(&shown.id))));
        }
        div().children(drawn).children(top.map(|_| Asks))
    }
}

/// Room left free around a dialog.
const BESIDE: Pixels = px(16.);

/// Keeps the sizes `style` asks for, and the margin over it, within a window of `viewport`.
fn within(style: &mut StyleRefinement, viewport: Size<Pixels>) {
    let least = |length: Option<Length>, room: Pixels| match length {
        Some(Length::Definite(DefiniteLength::Absolute(AbsoluteLength::Pixels(asked)))) => Some(asked.min(room).into()),
        // A share of the window is inside it.
        other => other,
    };
    let above = match style.margin.top {
        Some(Length::Definite(DefiniteLength::Absolute(AbsoluteLength::Pixels(above)))) => above,
        _ => px(0.),
    };
    let (wide, high) = (viewport.width - BESIDE * 2., (viewport.height - BESIDE - above.max(BESIDE)).max(px(0.)));
    style.max_size.width = least(style.max_size.width, wide);
    style.max_size.height = least(style.max_size.height, high);
    style.min_size.width = least(style.min_size.width, wide);
    style.min_size.height = least(style.min_size.height, high);
}

#[allow(clippy::too_many_arguments)]
fn draw(shown: &Shown, index: usize, top: bool, Pose { opacity, shift, scale }: Pose, dim: f32, host: &Entity<Dialogs>, window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
    let handle = Handle { id: shown.id, host: host.downgrade() };
    let look = look(cx);
    let viewport = window.viewport_size();
    let (escape, beside) = (handle.clone(), handle.clone());
    let name = shown.dialog.names.as_ref().map(|names| names(cx)).or_else(|| shown.name.clone().or(shown.title.clone()));
    let panel = text(popup(cx), 400, 14., 20.)
        .id("dialog")
        .when(shown.dialog.alert, |panel| panel.role(Role::AlertDialog).when_some(name.clone(), |panel, name| panel.aria_label(name)))
        .key_context(CONTEXT)
        .when(shown.dialog.own.is_none(), |panel| panel.track_focus(&shown.panel))
        .on_action(move |_: &Close, window, cx| escape.ask(Reason::Escape, window, cx))
        .occlude()
        .relative()
        .translate(px(0.), px(shift))
        .w(px(440.))
        .max_w(viewport.width - BESIDE * 2.)
        .max_h(viewport.height - BESIDE * 2.)
        .overflow_y_scroll()
        .track_scroll(&shown.scroll)
        .rounded(radius::SURFACE)
        .border_1()
        .border_color(look.border)
        // One that asks is solid.
        .map(|panel| if shown.dialog.alert { panel.bg(look.surface_raised) } else { crate::look::glass(panel, cx) })
        .shadow(floating())
        .fade(opacity)
        .scale(scale);
    let mut panel = super::scroll_area::by_keys(panel, &shown.panel, &shown.scroll, None);
    let ground = fade(look.background, 0.46);
    panel.style().refine(&shown.dialog.style);
    if let Some(widths) = &shown.dialog.widths {
        panel = panel.w(widths(cx));
    }
    // What a dialog asked for was measured in the window it was opened in: in one that got smaller it stays inside.
    within(panel.style(), viewport);
    // The first frame that shows it knows where it stands and what in it can have the focus. It stands before the content:
    // the press that opens a list in the dialog must reach the dialog first, or it would close the list again.
    let (host, id, scroll) = (host.clone(), shown.id, shown.scroll.clone());
    let marks = canvas(
        |_, _, _| {},
        move |_, (), window, cx| {
            let initial = host.update(cx, |host, _| {
                let shown = host.stack.iter_mut().find(|shown| shown.id == id)?;
                *shown.layer.as_ref()?.bounds.borrow_mut() = vec![scroll.bounds()];
                Some((shown.initial.take(), shown.panel.clone()))
            });
            let Some((initial, panel)) = initial else { return };
            listen(window);
            if let Some(initial) = initial {
                window.defer(cx, move |window, cx| initial.take(&panel, window, cx));
            }
        },
    );
    // The ring of a dialog that has the keyboard itself. The panel clips what is in it, so it is painted beside it.
    let ring = shown.dialog.own.as_ref().filter(|own| shown.layer.is_some() && focus_visible(own, window)).map(|_| {
        let (scroll, color, width) = (shown.scroll.clone(), look.focus_outline, if look.choice.high_contrast { 3. } else { 2. });
        let ring = move |window: &mut Window| {
            let out = 1. + width;
            let corners = Pixels::from(radius::SURFACE) + px(out);
            window.paint_quad(quad(scroll.bounds().dilate(px(out)), corners, transparent_black(), px(width), color, BorderStyle::default()));
        };
        canvas(|_, _, _| {}, move |_, (), window, _| ring(window)).absolute().size_0()
    });
    let mut layer = base::Dialog::new(cx).stacked_layer(shown.id, index, top).focus_handle(shown.focus.clone()).close_on_escape(false).close_on_backdrop_press(false);
    if let Some(name) = name {
        layer = layer.accessibility_label(name);
    }
    layer
        .backdrop(
            div()
                .id("backdrop")
                .when(!shown.layer.is_some(), |backdrop| backdrop.data("closing", ""))
                .absolute()
                .inset_0()
                .occlude()
                .bg(ground)
                .backdrop_blur(px(7.), 1.)
                .opacity(dim)
                .on_click(move |_, window, cx| beside.ask(Reason::Outside, window, cx)),
        )
        .popup(panel.child(marks.absolute().size_0()).child(Inside { content: shown.dialog.content.clone(), handle }))
        .children(ring)
}

/// Builds the content outside the host's own update, so the content may ask its handle.
#[derive(IntoElement)]
struct Inside {
    content: Content,
    handle: Handle,
}

impl RenderOnce for Inside {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        (self.content)(&self.handle, window, cx)
    }
}

/// `DialogHeader`: the title, a description and the close button. Children stand in place of the first two.
#[derive(IntoElement)]
pub struct Header {
    dialog: Handle,
    title: Option<SharedString>,
    description: Option<SharedString>,
    children: Vec<AnyElement>,
}

impl Header {
    pub fn new(dialog: &Handle) -> Header {
        Header { dialog: dialog.clone(), title: None, description: None, children: Vec::new() }
    }

    pub fn title(mut self, title: impl Into<SharedString>) -> Header {
        self.title = Some(title.into());
        self
    }

    pub fn description(mut self, description: impl Into<SharedString>) -> Header {
        self.description = Some(description.into()).filter(|text: &SharedString| !text.is_empty());
        self
    }
}

impl ParentElement for Header {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for Header {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        if let Some(title) = &self.title {
            self.dialog.titled(title, window, cx);
        }
        let look = look(cx);
        div()
            .flex()
            .flex_none()
            .items_start()
            .justify_between()
            .gap(px(14.))
            .border_b_1()
            .border_color(look.border)
            .p(px(16.))
            .child(
                div().min_w_0().children(self.title.map(title)).children(self.description.map(|line| div().mt(px(4.)).child(prose(line, 14., 20., look.text_muted).pretty()))).children(self.children),
            )
            .child(Dismiss(self.dialog))
    }
}

/// `DialogTitle`, its lines of an even length.
pub fn title(title: impl Into<SharedString>) -> Div {
    text(div(), 500, 16., 24.).child(Label::new(title).balance())
}

/// `DialogBody`.
pub fn body() -> Div {
    text(div(), 400, 14., 20.).p(px(16.))
}

/// `DialogDismiss`: the round close button.
#[derive(IntoElement)]
pub struct Dismiss(pub Handle);

impl RenderOnce for Dismiss {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = window.use_keyed_state("dismiss-focus", cx, |_, cx| cx.focus_handle()).read(cx).clone();
        let ring = focus_visible(&focus, window).then(|| focus_ring(radius::CONTROL, 1., 1., cx));
        let look = look(cx);
        let (hover, foreground) = (look.surface_pressed, look.foreground);
        // The margin stands it in the middle of the title's first line.
        base::Button::new("dismiss")
            .track_focus(&focus)
            .accessibility_label("Close dialog")
            .relative()
            .flex()
            .flex_none()
            .size(px(28.))
            .my(px(-2.))
            .items_center()
            .justify_center()
            .rounded(radius::CONTROL)
            .border_1()
            .border_color(transparent_black())
            .bg(look.surface_muted)
            .text_color(look.text_secondary)
            .cursor_pointer()
            .transition_colors(duration::FAST)
            .hover(move |style| style.bg(hover).text_color(foreground))
            .press_pace(PressPace::Eased { down: Duration::from_millis(85), colors: None })
            .active(|style| style.scale(0.96))
            .on_click(move |_, window, cx| self.0.ask(Reason::Asked, window, cx))
            .child(icon("x", length(16.)))
            .children(ring)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use gpui_kit::TestAppContext;
    use gpui_kit::test::TestWindowExt as _;

    use super::*;
    use crate::ui::kit::button::Button;
    use crate::ui::stage;

    #[test]
    fn a_dialog_stays_within_its_window() {
        let limits = |ask: &dyn Fn(gpui_kit::Div) -> gpui_kit::Div, wide: f32, high: f32| {
            let mut panel = ask(div());
            within(panel.style(), gpui_kit::size(px(wide), px(high)));
            let shown = |length: Option<Length>| match length {
                Some(Length::Definite(DefiniteLength::Absolute(AbsoluteLength::Pixels(length)))) => f32::from(length),
                _ => -1.,
            };
            let style = panel.style();
            (shown(style.max_size.width), shown(style.max_size.height), shown(style.min_size.height))
        };
        // Sizes taken from a large window, once it is small, and in one that has the room.
        let asked = |panel: gpui_kit::Div| panel.max_w(px(900.)).max_h(px(800.)).min_h(px(600.));
        assert_eq!(limits(&asked, 400., 360.), (368., 328., 328.));
        assert_eq!(limits(&asked, 1400., 1000.), (900., 800., 600.));
        // One that hangs from the top ends above the bottom.
        assert_eq!(limits(&|panel| panel.mt(px(100.)).max_h(px(480.)), 1000., 460.), (-1., 344., -1.));
    }

    struct Nothing;

    impl Render for Nothing {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
        }
    }

    #[gpui_kit::test]
    fn the_dialog_has_the_keys_as_soon_as_its_control_is_gone(cx: &mut TestAppContext) {
        let (_home, _view, cx) = stage::open(cx, |_, cx| cx.new(|_| Nothing));
        let shown = Rc::new(Cell::new(true));
        let button = shown.clone();
        let dialog = cx.update(|window, cx| Dialog::new(move |_, _, _| div().children(button.get().then(|| Button::new("goes").child("Goes")))).open(window, cx));
        for _ in 0..2 {
            cx.run_until_parked();
            cx.update(|window, cx| window.render_frame(cx));
        }
        cx.update(|window, cx| {
            let on = window.focused(cx);
            shown.set(false);
            window.refresh();
            // Escape may come right after this frame.
            window.render_frame(cx);
            assert_ne!(window.focused(cx), on);
            assert!(dialog.contains_focused(window, cx));
        });
    }
}
