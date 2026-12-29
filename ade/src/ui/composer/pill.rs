//! One thing that goes on in the thread, over the message field (`activity-pill.tsx`, `activity-pill.css`): a label, a
//! detail beside it, and content that unfolds above the label, which so stays where it was. After refurnish's
//! `ComposerActivityPill` (MIT, ade/web/public/licenses/refurnish-MIT.txt).

use std::rc::Rc;
use std::time::Duration;

use gpui_kit::prelude::*;
use gpui_kit::{Animation, AnimationExt as _, AnyElement, App, Div, ElementId, Hsla, SharedString, Stateful, Window, div, relative};

use crate::look::page::{px, text};
use crate::look::{fade, look, mix_srgb, radius, shadow};
use crate::ui::icons::icon;
use crate::ui::kit::{focus_ring, focus_visible, motion, tabular};

type Toggle = Rc<dyn Fn(&mut Window, &mut App)>;

pub fn ground(cx: &App) -> Hsla {
    let look = look(cx);
    mix_srgb(look.foreground, 0.046, look.background)
}

/// The surface of a pill and of a note: it has its outline inside its edge.
fn surface(id: ElementId, corners: gpui_kit::Pixels, cx: &App) -> Stateful<Div> {
    let mut outline = shadow(0.1, 0., 0., 1.);
    (outline.color, outline.inset) = (fade(look(cx).foreground, 0.1), true);
    text(div(), 400, 12., 18.).id(id).min_w_0().max_w(gpui_kit::px(576.)).self_center().rounded(corners).bg(ground(cx)).text_color(look(cx).foreground).shadow(vec![outline, shadow(0.07, 2., 8., 0.)])
}

/// Comes in from 3 px under its place.
fn enters(pill: Stateful<Div>, id: &'static str, cx: &App) -> AnyElement {
    if look(cx).reduced_motion {
        return pill.into_any_element();
    }
    const LASTS: Duration = Duration::from_millis(260);
    let come = motion::easing([0.2, 0.8, 0.2, 1.]);
    let moved = move |pill: Stateful<Div>, at: f32| {
        let (seen, come) = (motion::along(LASTS.mul_f32(at), Duration::from_millis(150), motion::EASE), come.sample(at));
        pill.fade(seen).scale(0.96 + 0.04 * come).translate(px(0.), px(3. * (1. - come)))
    };
    pill.with_animation(id, Animation::new(LASTS), moved).into_any_element()
}

/// A sentence about the last action, as wide as its words (`.activity-note`).
pub fn note(id: impl Into<ElementId>, words: impl Into<SharedString>, danger: bool, cx: &App) -> AnyElement {
    let note = surface(id.into(), radius::XL2.into(), cx).px(px(13.)).py(px(7.));
    let (role, danger_color) = (if danger { gpui_kit::Role::Alert } else { gpui_kit::Role::Status }, look(cx).danger);
    enters(note.role(role).when(danger, |note| note.text_color(danger_color)).child(words.into()), "note", cx)
}

/// What a pill shows on its line and in its panel.
#[derive(IntoElement)]
pub struct Pill {
    id: ElementId,
    icon: Option<(&'static str, Option<Hsla>)>,
    label: SharedString,
    detail: Option<SharedString>,
    /// Beside the detail: a count.
    count: Option<SharedString>,
    panel: Vec<AnyElement>,
    open: bool,
    wide: bool,
    drops: bool,
    toggle: Option<Toggle>,
    tip: Option<SharedString>,
}

impl Pill {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Pill {
        Pill { id: id.into(), icon: None, label: label.into(), detail: None, count: None, panel: Vec::new(), open: false, wide: false, drops: false, toggle: None, tip: None }
    }

    pub fn icon(mut self, name: &'static str) -> Pill {
        self.icon = Some((name, None));
        self
    }

    pub fn icon_in(mut self, name: &'static str, color: Hsla) -> Pill {
        self.icon = Some((name, Some(color)));
        self
    }

    pub fn detail(mut self, detail: Option<impl Into<SharedString>>) -> Pill {
        self.detail = detail.map(Into::into);
        self
    }

    pub fn count(mut self, count: Option<impl Into<SharedString>>) -> Pill {
        self.count = count.map(Into::into);
        self
    }

    pub fn wide(mut self) -> Pill {
        self.wide = true;
        self
    }

    /// Its content unfolds under the label, for a pill at the top.
    pub fn drops(mut self) -> Pill {
        self.drops = true;
        self
    }

    /// Its content shows. Without `on_toggle` it waits for an answer and cannot be folded away.
    pub fn open(mut self, open: bool) -> Pill {
        self.open = open;
        self
    }

    pub fn on_toggle(mut self, toggle: impl Fn(&mut Window, &mut App) + 'static) -> Pill {
        self.toggle = Some(Rc::new(toggle));
        self
    }

    pub fn tooltip(mut self, tip: impl Into<SharedString>) -> Pill {
        self.tip = Some(tip.into());
        self
    }
}

impl ParentElement for Pill {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.panel.extend(elements);
    }
}

impl RenderOnce for Pill {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = window.use_keyed_state(self.id.clone(), cx, |_, cx| cx.focus_handle()).read(cx).clone();
        let look = look(cx);
        let (muted, over, line) = (look.text_secondary, fade(look.foreground, 0.06), fade(look.foreground, 0.09));
        let ring = focus_visible(&focus, window).then(|| focus_ring(radius::XL2, 0., -4., cx));
        let summary = div()
            .data("status-line", "")
            .flex()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .min_w_0()
            .min_h(px(32.))
            .px(px(13.))
            .children(self.icon.map(|(name, color)| div().flex_none().text_color(color.unwrap_or(muted)).child(icon(name, 14.))))
            .child(div().min_w_0().font_weight(gpui_kit::FontWeight::MEDIUM).truncate().child(self.label.clone()))
            // Gives way before the label does.
            .children(self.detail.map(|detail| div().min_w_0().flex_shrink(1000.).text_color(muted).font_features(tabular()).truncate().child(detail)))
            .children(self.count.map(|count| div().flex_none().text_color(muted).font_features(tabular()).child(count)));
        let summary = match self.toggle {
            Some(toggle) => {
                let turned = self.open == self.drops;
                let chevron = div().flex_none().text_color(muted).child(icon(if turned { "chevron-up" } else { "chevron-down" }, 12.));
                let button = summary
                    .id("summary")
                    .data("status-line", "")
                    .relative()
                    .role(gpui_kit::Role::Button)
                    .aria_label(self.label)
                    .aria_expanded(self.open)
                    .track_focus(&focus.tab_stop(true))
                    .rounded(radius::XL2)
                    .cursor_pointer()
                    .hover(move |style| style.bg(over))
                    .child(chevron)
                    .children(ring)
                    .on_click(move |_, window, cx| toggle(window, cx));
                match self.tip {
                    Some(tip) => crate::ui::kit::tooltip::tip(button, tip).into_any_element(),
                    None => button.into_any_element(),
                }
            }
            None => summary.id("summary").data("status-line", "").into_any_element(),
        };
        let open = self.open && !self.panel.is_empty();
        let pill = surface(self.id, if open { px(18.) } else { radius::XL2.into() }, cx).flex().flex_none().flex_col().overflow_hidden();
        let pill = pill.when(open, |pill| pill.w(relative(1.)).max_w(px(if self.wide { 576. } else { 416. })));
        let panel = open.then(|| {
            let panel = div().min_w_0().mx(px(10.)).py(px(8.)).border_color(line).children(self.panel);
            if self.drops { panel.border_t_1() } else { panel.border_b_1() }
        });
        let pill = if self.drops { pill.child(summary).children(panel) } else { pill.children(panel).child(summary) };
        enters(pill, "pill", cx)
    }
}
