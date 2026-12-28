//! The parts every settings section is drawn with: a titled section, a rounded group of rows, a row with its title,
//! description, reset and control, a control that is read-only at this scope, and the Advanced fold. A row or a section
//! with an id can be shown from a link or the search (`SettingsPage::reveal`).
//! Adapted from T3 Code, apps/web/src/components/settings/settingsLayout.tsx, SettingsGroup.tsx and
//! AdvancedSettings.tsx at 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
//! Copyright (c) 2026 T3 Tools Inc. MIT license in ade/web/public/licenses/t3-code-MIT.txt.

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::base::motion::{Transition, transition};
use gpui_kit::base::{self, ElementExt as _, Placement};
use gpui_kit::component::input::{InputEvent, MoveDown, MoveUp};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, BoxShadow, Div, Element, ElementId, Entity, FocusHandle, Global, GlobalElementId, InspectorElementId, LayoutId, Pixels, Role, ScrollHandle, SharedString, Stateful,
    Subscription, Task, Transformation, Window, WindowId, div, percentage, px,
};

use super::policy;
use crate::i18n::tr;
use crate::look::{duration, fade, grown, look, mix_srgb, page, page_width, radius, shadow, text};
use crate::query::{self, Held};
use crate::ui::icons::icon;
use crate::ui::kit::input::{Input, InputState};
use crate::ui::kit::markdown::prose;
use crate::ui::kit::select::{Choice, Select};
use crate::ui::kit::tooltip::Tooltip;
use crate::ui::kit::{focus_ring, focus_visible, motion, part};
use crate::ui::nav;

/// The measures that depend on how wide the page is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    /// The page, beside the sidebar.
    pub page: f32,
    /// The navigation is a rail of icons.
    pub narrow: bool,
    /// The padding of a row's sides.
    pub inset: f32,
    /// The padding of the column's sides.
    pub gutter: f32,
    /// A row has its control beside its text.
    pub beside: bool,
}

/// Under this width of the page the navigation is an icon rail.
const NARROW: f32 = 752.;
pub const NAVIGATION: f32 = 240.;
pub const RAIL: f32 = 56.;
/// The widest the column is.
pub const COLUMN: f32 = 896.;

impl Frame {
    pub fn of(window: &Window, cx: &mut App) -> Frame {
        let whole = f32::from(window.viewport_size().width);
        let (seen, grown) = (page_width(window, cx), grown(cx));
        let shown = nav::shown(window, cx).read(cx);
        let sidebar = if shown.sidebar && !shown.compact { (shown.sidebar_width + 1.) / grown } else { 0. };
        let less = LESS.get();
        Frame::new(seen, whole - sidebar, less)
    }

    /// `less` is how much narrower than the column the rows are.
    pub fn new(window: f32, page: f32, less: f32) -> Frame {
        let narrow = page < NARROW;
        let (inset, gutter) = if window >= 640. { (16., 24.) } else { (12., 20.) };
        let main = page - if narrow { RAIL } else { NAVIGATION };
        let row = main.min(COLUMN) - 2. * gutter - 2. - 2. * inset - less;
        Frame { page, narrow, inset, gutter, beside: row >= 512. }
    }
}

thread_local! {
    /// How much narrower than the column the rows laid out now are. No global of the app: a view would follow that.
    static LESS: Cell<f32> = const { Cell::new(0.) };
}

/// What `child` holds measures itself for a place `less` px narrower than the column.
pub fn narrower(less: f32, child: impl IntoElement) -> Narrower {
    Narrower { less, child: child.into_any_element() }
}

pub struct Narrower {
    less: f32,
    child: AnyElement,
}

impl Element for Narrower {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        // Components render as their layout is asked for.
        let before = LESS.replace(self.less);
        let layout = self.child.request_layout(window, cx);
        LESS.set(before);
        (layout, ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) {
        self.child.prepaint(window, cx);
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), _: &mut (), window: &mut Window, cx: &mut App) {
        self.child.paint(window, cx);
    }
}

/// `color-mix(var(--border) 50%)`, between rows.
pub fn hairline(cx: &App) -> gpui_kit::Hsla {
    fade(look(cx).border, 0.5)
}

struct Anchor {
    bounds: Bounds<Pixels>,
    /// Of a section its title is brought to the middle, as it may be taller than the view.
    section: bool,
    /// What the scrollers around it leave of the window.
    seen: Bounds<Pixels>,
    focus: FocusHandle,
    /// The frame it was last laid out in.
    drawn: Instant,
}

/// What a press does.
pub(super) type Press = Rc<dyn Fn(&mut Window, &mut App)>;
/// What is done with a value that was chosen or typed.
pub(super) type Then<T> = Rc<dyn Fn(T, &mut Window, &mut App)>;
/// Keeps a value.
pub(super) type Save<T> = Rc<dyn Fn(T, &mut App)>;
/// Takes a typed text, or says that it cannot be used.
type Take = Rc<dyn Fn(&str, &mut Window, &mut App) -> bool>;

/// What a page has on screen that a link can name.
#[derive(Default)]
struct Page {
    anchors: HashMap<SharedString, Anchor>,
    scrolls: Vec<ScrollHandle>,
    /// A part of the page is being read, which moves the rows under it when it arrives.
    waiting: Option<Instant>,
    pulse: Option<(SharedString, Instant)>,
    /// The row a link asks for, until it is shown.
    wanted: SharedString,
}

#[derive(Default)]
struct Pages(HashMap<WindowId, Page>);

impl Global for Pages {}

fn page<'a>(window: &Window, cx: &'a mut App) -> &'a mut Page {
    let id = window.window_handle().window_id();
    cx.default_global::<Pages>().0.entry(id).or_default()
}

/// Forgets the rows of the section shown before.
pub(super) fn clear(window: &Window, cx: &mut App) {
    *page(window, cx) = Page::default();
}

pub(super) fn want(id: SharedString, window: &Window, cx: &mut App) {
    page(window, cx).wanted = id;
}

/// The row or anchor a link or a search result asked for, without `#`; empty once the page has shown it.
pub fn wanted(window: &Window, cx: &mut App) -> SharedString {
    page(window, cx).wanted.clone()
}

/// A section that scrolls its own content says with what, so a row of it can be brought into view.
pub fn scrolls(handle: &ScrollHandle, window: &Window, cx: &mut App) {
    let page = page(window, cx);
    page.scrolls.push(handle.clone());
    let extra = page.scrolls.len().saturating_sub(4);
    page.scrolls.drain(..extra);
}

/// Scrolls the page until `bounds` stand at its top, or as far as it goes (`scrollIntoView`).
pub fn scroll_to_top(bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let scroll = page(window, cx).scrolls.iter().rev().find(|scroll| scroll.bounds().left() <= bounds.left() && scroll.bounds().right() >= bounds.right()).cloned();
    if let Some(scroll) = scroll {
        let to = (scroll.offset().y + scroll.bounds().top() - bounds.top()).clamp(-scroll.max_offset().y, px(0.));
        scroll.set_offset(gpui_kit::point(scroll.offset().x, to));
        window.refresh();
    }
}

pub(super) struct Found {
    pub scroll: Option<ScrollHandle>,
    pub bounds: Bounds<Pixels>,
    pub focus: FocusHandle,
}

/// Where the row `id` is, once it is drawn and nothing over it is still being read, or `last` says not to wait for that.
pub(super) fn find(id: &str, since: Instant, last: bool, window: &Window, cx: &mut App) -> Option<Found> {
    let page = page(window, cx);
    if !last && page.waiting.is_some_and(|at| at >= since) {
        return None;
    }
    let anchor = page.anchors.get(id).filter(|anchor| anchor.drawn >= since)?;
    let scroll = page.scrolls.iter().rev().find(|scroll| {
        let view = scroll.bounds();
        anchor.seen.left() >= view.left() - px(1.) && anchor.seen.right() <= view.right() + px(1.) && anchor.seen.top() >= view.top() - px(1.) && anchor.seen.bottom() <= view.bottom() + px(1.)
    });
    let mut bounds = anchor.bounds;
    if anchor.section {
        bounds.size.height = bounds.size.height.min(px(28.));
    }
    Some(Found { scroll: scroll.cloned(), bounds, focus: anchor.focus.clone() })
}

/// The row the focus is in, for the way back to it.
pub(super) fn focused_row(window: &Window, cx: &mut App) -> Option<SharedString> {
    let anchors: Vec<_> = page(window, cx).anchors.iter().map(|(id, anchor)| (id.clone(), anchor.focus.clone(), anchor.bounds.size.height)).collect();
    // The innermost: a row lies in its section, which has an anchor too.
    anchors.into_iter().filter(|(_, focus, _)| focus.contains_focused(window, cx)).min_by(|a, b| a.2.partial_cmp(&b.2).unwrap_or(std::cmp::Ordering::Equal)).map(|(id, ..)| id)
}

/// How long the outline of a row that was asked for lasts: it comes and goes twice.
const PULSE: Duration = Duration::from_millis(650);

pub(super) fn pulse(id: SharedString, window: &Window, cx: &mut App) {
    let now = cx.background_executor().now();
    page(window, cx).pulse = Some((id, now));
}

/// The outline of a row that was asked for, or an empty box once it has lit: the row is marked until the focus leaves it.
fn pulsing(id: &SharedString, focus: &FocusHandle, window: &mut Window, cx: &mut App) -> Option<Div> {
    let since = page(window, cx).pulse.as_ref().filter(|(of, _)| of == id).map(|(_, since)| *since)?;
    let elapsed = cx.background_executor().now().saturating_duration_since(since);
    if !focus.is_focused(window) {
        page(window, cx).pulse = None;
        return None;
    }
    if elapsed >= PULSE * 2 {
        return Some(div());
    }
    window.request_animation_frame();
    let turn = (elapsed.as_secs_f32() / PULSE.as_secs_f32()).fract();
    let half = motion::easing([0.42, 0., 0.58, 1.]).sample(if turn < 0.5 { turn * 2. } else { 2. - turn * 2. });
    let ring = BoxShadow { color: fade(look(cx).window_primary, 0.7 * half), offset: Default::default(), blur_radius: px(0.), spread_radius: px(2. * half), inset: true };
    Some(div().absolute().inset_0().rounded(radius::XL).shadow(vec![ring]))
}

/// `element` as the place a link names `id`: it can hold the focus, is scrolled to, and lights up when it is shown.
pub fn anchor(element: Div, id: impl Into<SharedString>, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    let id = id.into();
    let focus = window.use_keyed_state(ElementId::Name(format!("{id} focus").into()), cx, |_, cx| cx.focus_handle()).read(cx).clone();
    anchored(element, id, &focus, false, true, window, cx)
}

/// The same for a section, whose title comes to the middle of the page.
pub fn section_anchor(element: Div, id: impl Into<SharedString>, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    let id = id.into();
    let focus = window.use_keyed_state(ElementId::Name(format!("{id} focus").into()), cx, |_, cx| cx.focus_handle()).read(cx).clone();
    anchored(element, id, &focus, true, true, window, cx)
}

fn anchored(element: Div, id: SharedString, focus: &FocusHandle, section: bool, lights: bool, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    let light = if lights { pulsing(&id, focus, window, cx) } else { None };
    let (name, handle) = (id.clone(), focus.clone());
    let lit = light.is_some();
    element.id(ElementId::Name(id)).when(lit, |element| element.data("class", "settings-search-target-pulse")).relative().track_focus(focus).children(light).on_prepaint(move |bounds, window, cx| {
        let (seen, drawn) = (window.content_mask().bounds, cx.background_executor().now());
        page(window, cx).anchors.insert(name, Anchor { bounds, section, seen, focus: handle, drawn });
    })
}

/// What the page shows while a part of it is read.
pub fn waiting(words: impl Into<SharedString>, window: &Window, cx: &mut App) -> AnyElement {
    let frame = Frame::of(window, cx);
    let muted = look(cx).text_muted;
    let words = text(div(), 400, 14., 20.).id("waiting").role(Role::Status).px(px(frame.inset)).text_color(muted).child(words.into());
    words.on_prepaint(|_, window, cx| page(window, cx).waiting = Some(cx.background_executor().now())).into_any_element()
}

/// A line in place of a list or a page with nothing in it.
pub fn note(words: impl Into<SharedString>, window: &Window, cx: &mut App) -> Div {
    let frame = Frame::of(window, cx);
    text(div(), 400, 14., 20.).px(px(frame.inset)).text_color(look(cx).text_muted).child(words.into())
}

/// What went wrong, said at once.
pub fn problem(words: impl Into<SharedString>, cx: &App) -> Stateful<Div> {
    let words = words.into();
    text(div(), 400, 14., 20.).id("problem").role(Role::Alert).aria_label(words.clone()).text_color(look(cx).danger).child(words)
}

#[derive(IntoElement)]
pub struct Section {
    id: Option<SharedString>,
    title: SharedString,
    icon: Option<&'static str>,
    hidden: bool,
    region: bool,
    fixed: bool,
    description: Option<AnyElement>,
    action: Option<AnyElement>,
    children: Vec<AnyElement>,
}

impl Section {
    pub fn new(title: impl Into<SharedString>) -> Section {
        Section { id: None, title: title.into(), icon: None, hidden: false, region: false, fixed: false, description: None, action: None, children: Vec::new() }
    }

    pub fn id(mut self, id: impl Into<SharedString>) -> Section {
        self.id = Some(id.into());
        self
    }

    /// What stands before the title.
    pub fn icon(mut self, icon: &'static str) -> Section {
        self.icon = Some(icon);
        self
    }

    /// Only a screen reader hears the title: the page's header names the section already.
    pub fn hidden(mut self) -> Section {
        self.hidden = true;
        self
    }

    /// A screen reader lists it among the places of the window.
    pub fn region(mut self) -> Section {
        self.region = true;
        self
    }

    /// Its measures are the page's own px: they do not grow with the interface's text.
    pub fn fixed(mut self) -> Section {
        self.fixed = true;
        self
    }

    pub fn description(mut self, description: impl IntoElement) -> Section {
        self.description = Some(description.into_any_element());
        self
    }

    /// What stands at the end of the title's line.
    pub fn action(mut self, action: impl IntoElement) -> Section {
        self.action = Some(action.into_any_element());
        self
    }
}

impl ParentElement for Section {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for Section {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let frame = Frame::of(window, cx);
        let muted = look(cx).text_muted;
        let fixed = self.fixed;
        let length = move |length: f32| if fixed { page::length(length) } else { length };
        let px = move |size: f32| gpui_kit::px(length(size));
        // A hidden title with nothing beside it leaves no gap over the group.
        let bare = self.hidden && self.description.is_none() && self.action.is_none();
        let name = self.id.clone().unwrap_or_else(|| self.title.clone());
        let focus = window.use_keyed_state(ElementId::Name(format!("{name} focus").into()), cx, |_, cx| cx.focus_handle()).read(cx).clone();
        let light = self.id.as_ref().and_then(|id| pulsing(id, &focus, window, cx));
        let head = (!bare).then(|| {
            div()
                .relative()
                .flex()
                .flex_wrap()
                .min_h(px(28.))
                .items_start()
                .justify_between()
                .gap_x(px(16.))
                .gap_y(px(4.))
                .px(px(frame.inset))
                .child(
                    text(div(), 600, length(16.), length(24.))
                        .id("title")
                        .role(Role::Heading)
                        .aria_level(2)
                        .aria_label(self.title.clone())
                        .flex()
                        .min_h(px(28.))
                        .items_center()
                        .gap(px(8.))
                        .when(!self.hidden, |line| line.children(self.icon.map(|glyph| div().text_color(muted).child(icon(glyph, 16.)))).child(self.title.clone())),
                )
                .children(self.action.map(|action| div().flex().min_w(px(28.)).min_h(px(28.)).items_center().justify_end().child(action)))
                .children(self.description.map(|line| text(div(), 400, length(12.), length(16.)).w_full().text_color(muted).child(line)))
                .children(light)
        });
        let body = div().flex().flex_col().gap(px(10.)).children(head).children(self.children);
        match self.id {
            Some(id) => anchored(body, id, &focus, true, false, window, cx),
            None => body.id(ElementId::Name(name)),
        }
        .role(if self.region { Role::Region } else { Role::Group })
        .aria_label(self.title)
        .data("tag", "section")
        .data("aria-labelledby", "title")
    }
}

/// Rows in one frame, a hairline between them.
#[derive(IntoElement, Default)]
pub struct Group {
    id: Option<SharedString>,
    children: Vec<AnyElement>,
}

impl Group {
    pub fn new() -> Group {
        Group::default()
    }

    pub fn id(mut self, id: impl Into<SharedString>) -> Group {
        self.id = Some(id.into());
        self
    }
}

impl ParentElement for Group {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

/// `children` one under the other, a hairline over each but the first.
pub fn ruled(children: impl IntoIterator<Item = AnyElement>, cx: &App) -> Div {
    let line = hairline(cx);
    let row = move |(at, child): (usize, AnyElement)| div().when(at > 0, |row| row.border_t_1().border_color(line)).child(child);
    div().flex().flex_col().children(children.into_iter().enumerate().map(row))
}

impl RenderOnce for Group {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = look(cx);
        // Mixed with the ground, since a shadow would show through a surface that lets light through.
        let (border, back) = (mix_srgb(look.border, 0.6, look.background), mix_srgb(look.surface_raised, 0.4, look.background));
        let group = ruled(self.children, cx).rounded(radius::XL).border_1().border_color(border).bg(back).shadow(vec![shadow(0.05, 1., 2., 0.)]);
        match self.id {
            Some(id) => anchor(group, id, window, cx).into_any_element(),
            None => group.into_any_element(),
        }
    }
}

/// The group a row's hover shows things in.
pub fn hover_group(row: &str) -> SharedString {
    format!("settings row {row}").into()
}

type Reset = (SharedString, Press);

/// Told whether the panel of a button is open.
pub type OnOpen = Rc<dyn Fn(bool, &mut App)>;
type Inherited = Box<dyn FnOnce(OnOpen) -> AnyElement>;

#[derive(IntoElement)]
pub struct Row {
    id: SharedString,
    linked: bool,
    title: SharedString,
    badge: Option<AnyElement>,
    description: Option<SharedString>,
    status: Option<AnyElement>,
    says: Option<SharedString>,
    managed: bool,
    reset: Option<Reset>,
    inheritance: Option<Inherited>,
    quiet: bool,
    beside: bool,
    control: Option<AnyElement>,
    roomy: bool,
    children: Vec<AnyElement>,
}

impl Row {
    /// A row nothing links to.
    pub fn new(title: impl Into<SharedString>) -> Row {
        let title = title.into();
        Row {
            id: title.clone(),
            linked: false,
            title,
            badge: None,
            description: None,
            status: None,
            says: None,
            managed: false,
            reset: None,
            inheritance: None,
            quiet: false,
            beside: false,
            control: None,
            roomy: false,
            children: Vec::new(),
        }
    }

    /// The name a link and the search have for it.
    pub fn id(mut self, id: impl Into<SharedString>) -> Row {
        (self.id, self.linked) = (id.into(), true);
        self
    }

    pub fn description(mut self, description: impl Into<SharedString>) -> Row {
        self.description = Some(description.into());
        self
    }

    /// Where the value comes from, or what state the row is in.
    pub fn status(mut self, status: Option<impl IntoElement>) -> Row {
        self.status = status.map(IntoElement::into_any_element);
        self
    }

    /// The status as a screen reader hears it with the row, where its control cannot say it.
    pub fn says(mut self, status: Option<SharedString>) -> Row {
        self.says = status;
        self
    }

    /// A managed policy locks the row: its status says who set it.
    pub fn managed(mut self, managed: bool) -> Row {
        self.managed = managed;
        self
    }

    /// A button beside the title that puts the default back; `label` says what it resets.
    pub fn reset(mut self, label: impl Into<SharedString>, reset: impl Fn(&mut Window, &mut App) + 'static) -> Row {
        self.reset = Some((label.into(), Rc::new(reset)));
        self
    }

    /// The button that shows where the value comes from; a `quiet` one only while the row is hovered or has the focus.
    /// `button` gets what to call when its panel opens and closes: it stays meanwhile.
    pub fn inheritance<E: IntoElement>(mut self, button: impl FnOnce(OnOpen) -> E + 'static, quiet: bool) -> Row {
        self.inheritance = Some(Box::new(|open| button(open).into_any_element()));
        self.quiet = quiet;
        self
    }

    /// Keeps the control beside the text on a narrow page too, as the sidebar's rows do.
    pub fn beside(mut self) -> Row {
        self.beside = true;
        self
    }

    pub fn control(mut self, control: impl IntoElement) -> Row {
        self.control = Some(control.into_any_element());
        self
    }

    /// Keeps the room for what stands under the row while there is nothing, as the web's generated rows do.
    pub fn roomy(mut self) -> Row {
        self.roomy = true;
        self
    }
}

impl ParentElement for Row {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

/// The line under a row's title.
pub fn described(line: impl Into<SharedString>, cx: &App) -> Div {
    div().max_w(px(672.)).child(prose(line, 12., 18., look(cx).text_muted).pretty())
}

impl RenderOnce for Row {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let mut frame = Frame::of(window, cx);
        frame.beside |= self.beside;
        let muted = look(cx).text_muted;
        let focus = window.use_keyed_state(ElementId::Name(format!("{} focus", self.id).into()), cx, |_, cx| cx.focus_handle()).read(cx).clone();
        let hover = hover_group(&self.id);
        let slot = || div().flex().size(px(20.)).flex_none().items_center().justify_center();
        let back = focus.clone();
        let reset = self.reset.map(|(label, reset)| {
            slot().child(micro("reset", "undo-2", label, window, cx).on_click(move |_, window, cx| {
                cx.stop_propagation();
                // The button goes away, the row stays.
                back.focus(window, cx);
                reset(window, cx);
            }))
        });
        let open = window.use_keyed_state(ElementId::Name(format!("{} layers", self.id).into()), cx, |_, _| false);
        let shown = !self.quiet || *open.read(cx) || (window.focus_is_visible() && focus.contains_focused(window, cx) && !focus.is_focused(window));
        let inheritance = self.inheritance.map(|button| {
            let quiet = |slot: Stateful<Div>| slot.transition_colors(duration::FAST).when(!shown, |slot| slot.opacity(0.).group_hover(hover.clone(), |style| style.opacity(1.)));
            let change: OnOpen = Rc::new(move |is, cx| {
                open.update(cx, |open, cx| {
                    *open = is;
                    cx.notify();
                })
            });
            slot().id("inheritance").when(self.quiet, quiet).child(button(change))
        });
        let managed = if self.managed { policy::managed_by(window, cx) } else { None };
        let status = (self.status.is_some() || managed.is_some()).then(|| text(div(), 400, 12., 16.).mt(px(4.)).pt(px(2.)).text_color(muted).children(self.status).children(managed));
        // The room of the control's column stays when there is none.
        let room = if self.control.is_some() || !frame.beside {
            0.
        } else if self.beside {
            24.
        } else {
            32.
        };
        let words = div()
            .min_w_0()
            .flex_1()
            .pr(px(room))
            .child(
                div()
                    .flex()
                    .min_h(px(20.))
                    .items_center()
                    .gap(px(6.))
                    .child(text(div(), 500, 14., 20.).flex().min_w_0().items_center().gap(px(8.)).child(self.title.clone()).children(self.badge))
                    .children(reset)
                    .children(inheritance),
            )
            .children(self.description.map(|line| described(line, cx).mt(px(4.))))
            .children(status);
        let control =
            self.control.map(|control| div().flex().min_w_0().flex_none().items_center().gap(px(8.)).map(|slot| if frame.beside { slot.justify_end() } else { slot.w_full() }).child(control));
        let main = div().flex().map(|main| if frame.beside { main.items_center().gap(px(32.)) } else { main.flex_col().gap(px(12.)) }).child(words).children(control);
        let more = self.roomy || !self.children.is_empty();
        let row = div().group(hover).px(px(frame.inset)).pt(px(12.)).pb(px(if more { 4. } else { 12. })).child(main).when(more, |row| row.child(div().pt(px(12.)).pb(px(8.)).children(self.children)));
        let row = if self.linked { anchored(row, self.id, &focus, false, true, window, cx) } else { row.id(ElementId::Name(self.id)).track_focus(&focus) };
        let row = row.data("slot", "settings-row").role(Role::Group);
        // The control has the title for its name: a group of the same name would only say it twice.
        match self.says {
            Some(says) => row.aria_description(says),
            None => row,
        }
    }
}

/// A button without a look of its own: it has the pointer, the keyboard and the ring, 1 px off its edge unless
/// `offset` says otherwise.
pub fn press(id: impl Into<ElementId>, name: impl Into<SharedString>, corners: impl Into<Pixels>, offset: f32, window: &mut Window, cx: &mut App) -> base::Button {
    let (id, corners) = (id.into(), corners.into());
    let focus = window.use_keyed_state(part(&id, "focus"), cx, |_, cx| cx.focus_handle()).read(cx).clone();
    let ring = focus_visible(&focus, window).then(|| focus_ring(corners, 0., offset, cx));
    base::Button::new(id).track_focus(&focus).accessibility_label(name).relative().rounded(corners).cursor_pointer().children(ring)
}

/// A 20 px icon button with its name as a tooltip.
pub fn micro(id: impl Into<ElementId>, glyph: &str, label: impl Into<SharedString>, window: &mut Window, cx: &mut App) -> base::Button {
    let label = label.into();
    let button = glyph_button(id, glyph, 12., label.clone(), window, cx);
    Tooltip::text(label).on(button)
}

/// A 20 px button with a glyph of `size` on it.
pub fn glyph_button(id: impl Into<ElementId>, glyph: &str, size: f32, label: impl Into<SharedString>, window: &mut Window, cx: &mut App) -> base::Button {
    let button = press(id, label, radius::SM, 1., window, cx);
    let look = look(cx);
    let (over, strong) = (look.surface_muted, look.foreground);
    button.size(px(20.)).flex_none().text_color(look.text_muted).hover(move |style| style.bg(over).text_color(strong)).child(icon(glyph, size))
}

/// Small words that do something, with an icon before them.
pub fn text_button(id: impl Into<ElementId>, glyph: &str, label: impl Into<SharedString>, disabled: bool, window: &mut Window, cx: &mut App) -> base::Button {
    let label = label.into();
    let button = press(id, label.clone(), radius::SM, 1., window, cx);
    let (muted, strong) = (look(cx).text_muted, look(cx).foreground);
    let button = text(button, 500, 12., 16.).gap(px(4.)).text_color(muted).disabled(disabled).child(icon(glyph, 14.)).child(label);
    if disabled { button.opacity(0.5) } else { button.hover(move |style| style.text_color(strong)) }
}

/// A select in a row: at least 160 px wide beside the row's text, and as wide as its words under it.
#[derive(IntoElement)]
pub struct Combo(pub Select);

impl RenderOnce for Combo {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let beside = Frame::of(window, cx).beside;
        self.0.when(beside, |select| select.min_w(px(160.))).w_auto()
    }
}

/// The padding of a block that stands in a group as a row does.
pub fn block() -> Div {
    div().flex().flex_col().min_w_0().p(px(12.))
}

/// A change on its way: its controls wait, and what went wrong stays until the next one.
#[derive(Default)]
pub struct Work {
    pub busy: bool,
    pub error: SharedString,
}

impl Work {
    pub fn of(id: &'static str, window: &mut Window, cx: &mut App) -> Entity<Work> {
        window.use_keyed_state(id, cx, |_, _| Work::default())
    }

    /// Waits for `change`, unless another one is on its way; `done` gets what it answered.
    pub fn run<T: 'static>(work: &Entity<Work>, change: impl FnOnce(&mut App) -> Task<Result<T, String>>, done: impl FnOnce(T, &mut App) + 'static, cx: &mut App) {
        if work.read(cx).busy {
            return;
        }
        work.update(cx, |work, cx| {
            *work = Work { busy: true, error: SharedString::default() };
            cx.notify();
        });
        let (work, change) = (work.clone(), change(cx));
        cx.spawn(async move |cx| {
            let answer = change.await;
            cx.update(|cx| {
                let error = match answer {
                    Ok(answer) => {
                        done(answer, cx);
                        String::new()
                    }
                    Err(error) => error,
                };
                work.update(cx, |work, cx| {
                    *work = Work { busy: false, error: error.into() };
                    cx.notify();
                });
            });
        })
        .detach();
    }

    pub fn problem(&self, cx: &App) -> Option<AnyElement> {
        (!self.error.is_empty()).then(|| problem(self.error.clone(), cx).into_any_element())
    }
}

/// Draws the page again whenever the answer changes, for as long as the caller is drawn.
pub fn follow<T: Send + 'static>(held: &Held<T>, window: &mut Window, cx: &mut App) {
    let query = held.clone();
    window.use_keyed_state(("follows", held.entity_id()), cx, move |_, cx| {
        query::reopened(&query, cx);
        let changes = query::watch(&query, cx);
        (query, changes)
    });
}

/// A number field as the web's: a value outside `range` is not taken, and leaving the field shows what is kept.
pub fn number_field(
    id: &'static str,
    name: SharedString,
    value: i64,
    range: std::ops::RangeInclusive<i64>,
    change: impl Fn(i64, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    struct Number {
        input: Entity<InputState>,
        value: i64,
        range: std::ops::RangeInclusive<i64>,
        change: Then<i64>,
        _typed: Subscription,
    }
    let change: Then<i64> = Rc::new(change);
    let kept = window.use_keyed_state(id, cx, |window, cx| {
        let input = cx.new(|cx| InputState::new(window, cx).default_value(value.to_string()));
        let typed = cx.subscribe_in(&input, window, |this: &mut Number, input, event: &InputEvent, window, cx| match event {
            InputEvent::Change => {
                let typed = input.read(cx).value().trim().parse::<f64>().ok().map(|typed| typed.round() as i64);
                if let Some(typed) = typed.filter(|typed| this.range.contains(typed) && *typed != this.value) {
                    this.value = typed;
                    let change = this.change.clone();
                    window.defer(cx, move |window, cx| change(typed, window, cx));
                }
            }
            InputEvent::Blur => {
                let value = this.value.to_string();
                input.update(cx, |input, cx| input.set_value(value, window, cx));
            }
            _ => {}
        });
        Number { input, value, range: range.clone(), change: change.clone(), _typed: typed }
    });
    let input = kept.read(cx).input.clone();
    if kept.read(cx).value != value {
        input.update(cx, |input, cx| input.set_value(value.to_string(), window, cx));
    }
    kept.update(cx, |kept, _| (kept.value, kept.range, kept.change) = (value, range, change));
    let step = move |by: i64| {
        let kept = kept.clone();
        move |window: &mut Window, cx: &mut App| {
            let (next, change) = (kept.read(cx).value + by, kept.read(cx).change.clone());
            if kept.read(cx).range.contains(&next) {
                change(next, window, cx);
            }
        }
    };
    let (up, down) = (step(1), step(-1));
    let border = look(cx).border;
    div()
        .w(px(80.))
        .flex_none()
        .on_action(move |_: &MoveUp, window, cx| up(window, cx))
        .on_action(move |_: &MoveDown, window, cx| down(window, cx))
        .child(Input::new(&input, name).w_full().px(px(8.)).rounded(radius::LG).border_color(border).bg(gpui_kit::transparent_black()))
        .into_any_element()
}

/// Words underlined like a link, that do something here.
pub fn link(id: impl Into<ElementId>, label: impl Into<SharedString>, window: &mut Window, cx: &mut App) -> base::Button {
    let label = label.into();
    let button = press(id, label.clone(), radius::MD, 1., window, cx);
    let strong = look(cx).foreground;
    button
        .flex_none()
        .text_color(strong)
        .font_weight(gpui_kit::FontWeight::MEDIUM)
        .line_height(gpui_kit::relative(1.43))
        .underline()
        .text_decoration_color(fade(strong, 0.35))
        .hover(move |style| style.text_decoration_color(strong))
        .child(label)
}

/// `control`, which this scope cannot change: it shows its value, takes no input and says why.
pub fn inert(id: impl Into<ElementId>, reason: SharedString, name: SharedString, control: impl IntoElement, window: &mut Window, cx: &mut App) -> impl IntoElement {
    let id = id.into();
    let focus = window.use_keyed_state(part(&id, "focus"), cx, |_, cx| cx.focus_handle()).read(cx).clone();
    let ring = focus_visible(&focus, window).then(|| focus_ring(radius::MD, 0., 1., cx));
    let shell = div()
        .id(id)
        .track_focus(&focus.clone().tab_stop(true))
        .role(Role::Group)
        .aria_label(format!("{name}. {reason}"))
        .aria_disabled(true)
        .relative()
        .flex()
        .items_center()
        .rounded(radius::MD)
        .child(div().flex().items_center().gap(px(8.)).fade(0.5).child(control))
        // Over the control, so a press does not reach it.
        .child(div().absolute().inset_0().occlude().cursor_not_allowed())
        .children(ring);
    Tooltip::text(reason).side(Placement::Top).focus(&focus).on(shell)
}

/// The fold at the foot of a group; a link or a search result for one of `targets` opens it.
pub fn advanced(targets: &[SharedString], rows: impl FnOnce(&mut Window, &mut App) -> Vec<AnyElement>, window: &mut Window, cx: &mut App) -> AnyElement {
    let wanted = wanted(window, cx);
    let open = window.use_keyed_state("advanced open", cx, |_, _| false);
    if !*open.read(cx) && targets.contains(&wanted) {
        open.update(cx, |open, _| *open = true);
    }
    let shown = *open.read(cx);
    let turn = transition("advanced turn", if shown { 0.25 } else { 0. }, Transition::new(Duration::from_millis(150)).easing(motion::easing([0.2, 0., 0., 1.])), window, cx);
    let label = tr("Advanced", cx);
    let button = press("advanced", label.clone(), radius::XL, 1., window, cx);
    let (muted, strong) = (look(cx).text_muted, look(cx).foreground);
    let button = text(button, 500, 12., 16.)
        .w_full()
        // With the line over it, which a border in the web's 40 px was.
        .min_h(px(39.))
        .justify_start()
        .gap(px(6.))
        .px(px(12.))
        .text_color(muted)
        .hover(move |style| style.text_color(strong))
        .aria_expanded(shown)
        .on_click(move |_, _, cx| {
            open.update(cx, |open, cx| {
                *open = !*open;
                cx.notify();
            })
        })
        .child(icon("chevron-right", 14.).transform(Transformation::rotate(percentage(turn))))
        .child(label);
    let line = hairline(cx);
    let rows = if shown { rows(window, cx) } else { Vec::new() };
    div().child(button).when(shown, |fold| fold.child(div().border_t_1().border_color(line).child(ruled(rows, cx)))).into_any_element()
}

/// A text field that keeps what `take` accepts, when it is left or Enter is pressed; anything else goes back.
pub fn text_field(
    id: &'static str,
    name: SharedString,
    value: SharedString,
    width: f32,
    take: impl Fn(&str, &mut Window, &mut App) -> bool + 'static,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    struct Typed {
        input: Entity<InputState>,
        value: SharedString,
        take: Take,
        _typed: Subscription,
    }
    let take: Take = Rc::new(take);
    let kept = window.use_keyed_state(id, cx, |window, cx| {
        let input = cx.new(|cx| InputState::new(window, cx).default_value(value.clone()));
        let typed = cx.subscribe_in(&input, window, |this: &mut Typed, input, event: &InputEvent, window, cx| {
            if !matches!(event, InputEvent::Blur | InputEvent::PressEnter { .. }) {
                return;
            }
            let (typed, value, take, input) = (input.read(cx).value(), this.value.clone(), this.take.clone(), input.clone());
            if typed != value {
                window.defer(cx, move |window, cx| {
                    if !take(&typed, window, cx) {
                        input.update(cx, |input, cx| input.set_value(value, window, cx));
                    }
                });
            }
        });
        Typed { input, value: value.clone(), take: take.clone(), _typed: typed }
    });
    let input = kept.read(cx).input.clone();
    if kept.read(cx).value != value {
        input.update(cx, |input, cx| input.set_value(value.clone(), window, cx));
    }
    kept.update(cx, |kept, _| (kept.value, kept.take) = (value, take));
    let border = look(cx).border;
    div().w(px(width)).flex_none().child(Input::new(&input, name).w_full().px(px(8.)).rounded(radius::LG).border_color(border).bg(gpui_kit::transparent_black())).into_any_element()
}

/// A section another area draws whole.
pub fn embedded(title: SharedString, body: impl IntoElement) -> AnyElement {
    Section::new(title).hidden().child(div().flex().min_w_0().flex_col().gap(px(16.)).child(body)).into_any_element()
}

/// A `<select>` of the system in the web's page: a bordered control as wide as what it shows.
pub fn native_select(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    value: impl Into<SharedString>,
    choices: Vec<Choice>,
    change: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
) -> Select {
    // Its words stand half a pixel lower there than in the middle.
    Select::new(id, name, value).options(choices).on_change(change).native().pt(px(1.))
}
