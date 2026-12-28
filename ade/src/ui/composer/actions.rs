//! The buttons that send, after T3 Code's `ComposerPrimaryActions.tsx` at 3f4e5a2: one round button whose action is what
//! the composer would do now (send, steer, queue, stop, resume, update a queued message), a Stop beside it while a turn
//! runs and there is a message to send, and the served session's explicit Queue and Steer. Copyright (c) 2026 T3 Tools
//! Inc. MIT license in ade/web/public/licenses/t3-code-MIT.txt.

use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ClickEvent, ElementId, Hsla, SharedString, Window, div, px, transparent_black, white};

use super::send::Primary;
use crate::i18n::tr;
use crate::look::{fade, look, mix, page, text};
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::tooltip::Tooltip;
use crate::ui::kit::{focus_ring, focus_visible, kbd, tabular};

/// The keys of a shortcut as the prompt's kit writes them: signs without caps.
pub fn keys(keys: &str, color: Hsla) -> AnyElement {
    let sign = |key: &str| -> SharedString {
        match key {
            "mod" | "meta" => "⌘".into(),
            "ctrl" => "⌃".into(),
            "shift" => "⇧".into(),
            "alt" => "⌥".into(),
            "enter" => "↵".into(),
            "escape" => "Esc".into(),
            "arrowup" => "↑".into(),
            "arrowdown" => "↓".into(),
            other => other.to_uppercase().into(),
        }
    };
    text(div(), 500, 12., 16.)
        .flex()
        .flex_none()
        .items_center()
        .gap(px(1.))
        .text_color(color)
        .font_features(tabular())
        .children(keys.split('+').map(|key| div().flex().justify_center().min_w(px(12.6)).child(kbd::glyph(sign(key)))))
        .into_any_element()
}

/// The prompt kit's `Button size="xs"`.
pub fn small(id: impl Into<ElementId>) -> Button {
    Button::new(id).size_of(Size::Sm).variant(Variant::Ghost).h(px(24.)).min_h(px(24.)).px(px(8.)).text_size(px(12.)).line_height(px(16.))
}

/// The prompt kit's `Button size="icon-xs"`.
pub fn tool(id: impl Into<ElementId>, name: impl Into<SharedString>, tip: impl Into<SharedString>, glyph: &str) -> Button {
    Button::new(id).size_of(Size::Sm).variant(Variant::Ghost).size(px(24.)).min_h(px(24.)).p(px(0.)).icon(glyph, 14.).name(name).tooltip(tip)
}

type Click = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// A button of 32 px with a tooltip of a text and its keys: round, with the corners of their group beside another.
#[derive(IntoElement)]
struct Round {
    id: ElementId,
    name: SharedString,
    tip: SharedString,
    keys: Option<SharedString>,
    glyph: (&'static str, f32),
    look: Face,
    grouped: bool,
    click: Option<Click>,
}

#[derive(Clone, Copy, PartialEq)]
enum Face {
    Accent,
    /// Nothing can be sent now: the button says why under the pointer.
    Blocked,
    Stop,
    /// The gradient of a command, a retry and a project that is not there yet.
    Night,
}

impl RenderOnce for Round {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = window.use_keyed_state(self.id.clone(), cx, |_, cx| cx.focus_handle()).read(cx).clone();
        let look = look(cx);
        let hint = mix(look.background, 0.58, look.foreground);
        let corner = page::px(if self.grouped { 12. } else { 16. });
        let ring = focus_visible(&focus, window).then(|| focus_ring(corner, 1., 1., cx));
        let off = self.click.is_none() && self.look == Face::Night;
        let round = div()
            .id(self.id)
            .track_focus(&focus.clone().tab_stop(!off))
            .role(gpui_kit::Role::Button)
            .aria_label(self.name)
            .aria_disabled(off || self.look == Face::Blocked)
            .relative()
            .flex()
            .flex_none()
            .size(page::px(32.))
            .items_center()
            .justify_center()
            .rounded(corner)
            .border_1()
            .border_color(transparent_black());
        let round = match self.look {
            Face::Accent => round.bg(look.accent).text_color(look.accent_foreground).hover(|style| style.opacity(0.91)).active(|style| style.opacity(0.84)),
            Face::Blocked => round.bg(look.surface_pressed).text_color(look.text_muted),
            Face::Stop => {
                let (over, pressed) = (look.surface_muted, look.surface_pressed);
                round.bg(look.composer_stop).text_color(white()).hover(move |style| style.bg(over)).active(move |style| style.bg(pressed))
            }
            Face::Night => {
                // `linear-gradient(150deg, #0b0c2b 30%, #27245c 75%, #9f96ea)`; the engine's gradients have two stops.
                let stops = (gpui_kit::linear_color_stop(gpui_kit::rgb(0x0b0c2b), 0.3), gpui_kit::linear_color_stop(gpui_kit::rgb(0x4a4482), 1.));
                round.bg(gpui_kit::linear_gradient(150., stops.0, stops.1)).text_color(white()).opacity(0.6)
            }
        };
        let (words, keys_of) = (self.tip, self.keys);
        let round = Tooltip::rich(move |_, _| div().flex().items_center().gap(px(4.)).child(words.clone()).children(keys_of.as_ref().map(|caps| keys(caps, hint)))).focus(&focus).on(round);
        round.when_some(self.click, |round, click| round.cursor_pointer().on_click(move |event, window, cx| click(event, window, cx))).child(icon(self.glyph.0, self.glyph.1)).children(ring)
    }
}

/// What the round button does now.
pub struct Action {
    pub kind: Primary,
    /// A turn runs, or a message is on its way.
    pub working: bool,
    /// Why a message that is there cannot be sent now; empty when there is just nothing to send.
    pub blocked: Option<SharedString>,
    /// What the button says under the pointer, when it is more than its name.
    pub hint: Option<SharedString>,
    /// The key that does what the button does.
    pub shortcut: Option<SharedString>,
}

/// What a press asks the composer for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    /// `alternate` with the command key held, during a turn.
    Send {
        alternate: bool,
    },
    Stop,
    Resume,
    Update,
    Retry,
}

/// The round button, and Stop beside it while a message would follow up on a running turn. In the footer they are
/// `grouped`.
pub fn primary_action(action: Action, grouped: bool, press: Rc<dyn Fn(Press, &mut Window, &mut App)>, cx: &App) -> Vec<AnyElement> {
    let Action { kind, working, blocked, hint, shortcut } = action;
    let label = tr(kind.label(), cx);
    let on = |what: Press| -> Click {
        let press = press.clone();
        Rc::new(move |_, window, cx| press(what, window, cx))
    };
    let stop = || Round { id: "composer-stop".into(), name: tr("Stop", cx), tip: tr("Stop", cx), keys: None, glyph: ("square", 14.), look: Face::Stop, grouped, click: Some(on(Press::Stop)) };
    let mut row = Vec::new();
    if working && !matches!(kind, Primary::Stop | Primary::Unavailable | Primary::Retry) {
        row.push(stop().into_any_element());
    }
    let round = |tip: SharedString, keys: Option<SharedString>, glyph: (&'static str, f32), look: Face, click: Option<Click>| Round {
        id: "composer-primary".into(),
        name: label.clone(),
        tip,
        keys,
        glyph,
        look,
        grouped,
        click,
    };
    let said = hint.unwrap_or_else(|| label.clone());
    row.push(
        match kind {
            Primary::Unavailable => round(label.clone(), None, ("arrow-up", 16.), Face::Night, None),
            Primary::Retry => round(label.clone(), None, ("arrow-up", 16.), Face::Night, Some(on(Press::Retry))),
            Primary::Run => round(label.clone(), None, ("arrow-up", 16.), Face::Night, Some(on(Press::Send { alternate: false }))),
            Primary::Stop => round(said, Some("escape".into()), ("square", 14.), Face::Stop, Some(on(Press::Stop))),
            Primary::Resume => round(said, None, ("play", 16.), Face::Accent, Some(on(Press::Resume))),
            Primary::Update => round(said, shortcut, ("check", 16.), Face::Accent, Some(on(Press::Update))),
            Primary::Steer | Primary::Queue | Primary::Send => {
                let press = press.clone();
                let click: Click = Rc::new(move |event, window, cx| press(Press::Send { alternate: working && event.modifiers().secondary(cx) }, window, cx));
                match blocked {
                    Some(reason) => round(if reason.is_empty() { label.clone() } else { reason }, None, ("arrow-up", 16.), Face::Blocked, Some(click)),
                    None => round(said, shortcut, ("arrow-up", 16.), Face::Accent, Some(click)),
                }
            }
        }
        .into_any_element(),
    );
    row
}

/// The served session's two ways into a running turn, each by name. They are apart from the round button so that neither
/// depends on a setting: Queue always queues on the server, Steer always steers.
pub fn mid_turn(waiting: bool, queue: impl Fn(&mut Window, &mut App) + 'static, steer: impl Fn(&mut Window, &mut App) + 'static, cx: &App) -> Vec<AnyElement> {
    vec![
        Button::new("mid-turn-queue").size_of(Size::Sm).variant(Variant::Ghost).label(tr("Queue", cx)).disabled(waiting).on_click(move |_, window, cx| queue(window, cx)).into_any_element(),
        Button::new("mid-turn-steer").size_of(Size::Sm).variant(Variant::Secondary).label(tr("Steer", cx)).disabled(waiting).on_click(move |_, window, cx| steer(window, cx)).into_any_element(),
    ]
}

/// The composer's round gauge of how full the agent's context is (`ContextUsage` of the prompt kit).
pub fn gauge(share: f64, cx: &App) -> AnyElement {
    let look = look(cx);
    let color = if share >= 0.95 {
        look.danger
    } else if share >= 0.8 {
        look.warning
    } else {
        fade(look.foreground, 0.7)
    };
    let track = fade(look.foreground, 0.15);
    gpui_kit::canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            // Drawn in a box of 18 and shown at 16.
            let (center, radius) = (bounds.center(), px(7. * 16. / 18.));
            let mut arc = |share: f64, color: Hsla| {
                let mut path = gpui_kit::PathBuilder::stroke(px(2. * 16. / 18.));
                // Short straight pieces: at this size they are under a third of a pixel.
                let steps = (64. * share).ceil().max(1.) as usize;
                for step in 0..=steps {
                    let turn = (share * step as f64 / steps as f64) as f32 * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
                    let at = gpui_kit::point(center.x + radius * turn.cos(), center.y + radius * turn.sin());
                    if step == 0 { path.move_to(at) } else { path.line_to(at) }
                }
                if let Ok(path) = path.build() {
                    window.paint_path(path, color);
                }
            };
            arc(1., track);
            if share >= 0.01 {
                arc(share.min(1.), color);
            }
        },
    )
    .size(px(16.))
    .flex_none()
    .into_any_element()
}

/// `min(24rem, 40dvh)` and the like: a share of the window's height with a cap.
pub fn share_of_window(share: f32, most: f32, window: &Window) -> gpui_kit::Pixels {
    (window.viewport_size().height * share).min(px(most))
}
