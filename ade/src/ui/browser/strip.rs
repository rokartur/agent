//! Under the address bar of a tab an agent works in: who has the tab, and the dialog its page waits on
//! (`browser-agent-strip.tsx`, after T3 Code; license in web/public/licenses/t3-code-MIT.txt).

use std::rc::Rc;

use ade_host::browser::automation::AgentBrowserAction;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, Role, Subscription, Window, div, px};

use super::api::{AgentTab, Question};
use super::views::row;
use crate::i18n::tr;
use crate::look::{look, text};
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::input::Input;

type Act = Rc<dyn Fn(AgentBrowserAction, &mut Window, &mut App)>;

/// The strip of one tab. It keeps the answer the user writes for a dialog.
pub struct Strip {
    agent: AgentTab,
    answer: Option<(Entity<InputState>, Subscription)>,
    act: Act,
}

impl Strip {
    pub fn new(agent: AgentTab, act: impl Fn(AgentBrowserAction, &mut Window, &mut App) + 'static, window: &mut Window, cx: &mut Context<Strip>) -> Strip {
        let mut strip = Strip { agent: AgentTab { dialog: None, ..agent.clone() }, answer: None, act: Rc::new(act) };
        strip.follow(agent, window, cx);
        strip
    }

    /// Takes what the host says of the tab now. Each dialog starts with its own answer.
    pub fn follow(&mut self, agent: AgentTab, window: &mut Window, cx: &mut Context<Strip>) {
        if agent == self.agent {
            return;
        }
        if agent.dialog != self.agent.dialog {
            self.answer = agent.dialog.as_ref().filter(|dialog| dialog.kind == "prompt").map(|dialog| {
                let value = dialog.default_value.clone();
                let input = cx.new(|cx| InputState::new(window, cx).default_value(value));
                let entered = cx.subscribe_in(&input, window, |strip, _, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::PressEnter { .. }) {
                        strip.reply(true, window, cx);
                    }
                });
                (input, entered)
            });
        }
        self.agent = agent;
        cx.notify();
    }

    fn reply(&self, accept: bool, window: &mut Window, cx: &mut App) {
        if self.agent.human {
            let prompt_text = self.answer.as_ref().filter(|_| accept).map(|(input, _)| input.read(cx).value().to_string());
            (self.act)(AgentBrowserAction::Dialog { accept, prompt_text }, window, cx);
        }
    }

    fn dialog(&self, dialog: &Question, cx: &mut Context<Strip>) -> impl IntoElement + use<> {
        let human = self.agent.human;
        let look = look(cx);
        let (surface, border, secondary) = (look.surface, look.border_subtle, look.text_secondary);
        let message = if dialog.message.is_empty() && dialog.kind == "beforeunload" { tr("Changes on this page may not be saved.", cx) } else { dialog.message.clone().into() };
        let button = |id: &'static str, label: &'static str, variant, accept: bool, cx: &mut Context<Strip>| {
            Button::new(id).variant(variant).size_of(Size::Sm).label(tr(label, cx)).on_click(cx.listener(move |strip, _, window, cx| strip.reply(accept, window, cx)))
        };
        text(div(), 400, 12., 16.)
            .id("question")
            .role(Role::Group)
            .aria_label(tr("Browser dialog", cx))
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(8.))
            .border_b_1()
            .border_color(border)
            .bg(surface)
            .px(px(12.))
            .py(px(8.))
            .child(text(div(), 400, 14., 20.).id("message").role(Role::Alert).max_h(px(96.)).overflow_y_scroll().child(message))
            .map(|question| {
                if !human {
                    return question.child(div().text_color(secondary).child(tr("Take control to respond.", cx)));
                }
                let input = self.answer.as_ref().map(|(input, _)| Input::new(input, tr("Dialog response", cx)));
                let dismiss = (dialog.kind != "alert").then(|| button("dismiss", "Dismiss", Variant::Secondary, false, cx));
                let accept = button("accept", "Accept", Variant::Primary, true, cx);
                question.children(input).child(div().flex().justify_end().gap(px(8.)).children(dismiss).child(accept))
            })
    }
}

impl Render for Strip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Strip>) -> impl IntoElement {
        let human = self.agent.human;
        let look = look(cx);
        let (surface, secondary) = (look.surface, look.text_secondary);
        let hands = Button::new("hands")
            .variant(Variant::Secondary)
            .size_of(Size::Sm)
            .label(tr(if human { "Release control" } else { "Take control" }, cx))
            .on_click(cx.listener(move |strip, _, window, cx| (strip.act)(AgentBrowserAction::Control { human: !human }, window, cx)));
        let status = div().id("who").role(Role::Status).flex_1().min_w_0().truncate().text_color(secondary).child(tr(if human { "You have control" } else { "Agent has control" }, cx));
        let dialog = self.agent.dialog.clone().map(|dialog| self.dialog(&dialog, cx));
        div().flex().flex_none().flex_col().child(row(cx).id("agent-browser").role(Role::Group).aria_label(tr("Agent browser", cx)).bg(surface).child(status).child(hands)).children(dialog)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui_kit::base::{Root, TestSupportExt as _};
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{AnyWindowHandle, TestAppContext, size};

    use super::super::viewport::Viewport;
    use super::*;
    use crate::host::tests::host;
    use crate::look::{self, Choice};

    type Said = Rc<RefCell<Vec<String>>>;

    fn agent(human: bool, dialog: Option<&str>) -> AgentTab {
        let dialog = dialog.map(|kind| Question { kind: kind.into(), message: "Who <b>are</b> you?".into(), default_value: "Ana".into() });
        AgentTab { tab: "5f0c".into(), session: "a".into(), by_user: false, profile: "default".into(), human, generation: 0, dialog, viewport: Viewport::Fill }
    }

    fn open(cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<Strip>, Said) {
        host(cx, |_| {});
        let (mut strip, said) = (None, Said::default());
        let says = said.clone();
        let window = cx.open_window(size(px(600.), px(400.)), |window, cx| {
            look::install(Choice { reduced_motion: true, ..Choice::default() }, window, cx);
            let act = move |action: AgentBrowserAction, _: &mut Window, _: &mut App| {
                says.borrow_mut().push(match action {
                    AgentBrowserAction::Control { human } => format!("control {human}"),
                    AgentBrowserAction::Dialog { accept, prompt_text } => format!("dialog {accept} {prompt_text:?}"),
                    _ => "other".into(),
                });
            };
            let view = cx.new(|cx| Strip::new(agent(false, None), act, window, cx));
            strip = Some(view.clone());
            Root::new(view, window, cx)
        });
        (window.into(), strip.expect("the window drew its view"), said)
    }

    #[gpui_kit::test]
    fn the_strip_offers_the_tab_to_who_does_not_have_it(cx: &mut TestAppContext) {
        let (window, strip, said) = open(cx);
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(window.find("hands").label(), Some("Take control"));
            assert!(window.try_find("question").is_none());
            window.click("hands", cx);
            strip.update(cx, |strip, cx| strip.follow(agent(true, None), window, cx));
            window.render_frame(cx);
            assert_eq!(window.find("hands").label(), Some("Release control"));
            window.click("hands", cx);
        })
        .unwrap();
        assert_eq!(said.take(), ["control true", "control false"]);
    }

    #[gpui_kit::test]
    fn only_who_has_the_tab_answers_its_dialog(cx: &mut TestAppContext) {
        let (window, strip, said) = open(cx);
        cx.update_window(window, |_, window, cx| {
            let mut show = |human, kind, window: &mut Window, cx: &mut App| {
                strip.update(cx, |strip, cx| strip.follow(agent(human, Some(kind)), window, cx));
                window.render_frame(cx);
                (window.try_find("dismiss").is_some(), window.try_find("accept").is_some())
            };
            assert_eq!(show(false, "prompt", window, cx), (false, false));
            assert_eq!(show(true, "prompt", window, cx), (true, true));
            window.click("accept", cx);
            window.click("dismiss", cx);
            // An alert has one answer.
            assert_eq!(show(true, "alert", window, cx), (false, true));
        })
        .unwrap();
        assert_eq!(said.take(), [r#"dialog true Some("Ana")"#, "dialog false None"]);
    }
}
