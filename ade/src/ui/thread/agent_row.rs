//! A subagent's line in the panel, after `SubagentRowLayout` of T3 Code's `ThreadSubagentsPanel.tsx` (MIT,
//! `web/public/licenses/t3-code-MIT.txt`).

use gpui_kit::base::Button;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ClickEvent, ElementId, MouseButton, SharedString, Window, div, px};

use super::agents::{Agent, Status, compact_time};
use super::controls::plain_button;
use super::times;
use crate::look::{Look, fade, look, radius, text};
use crate::ui::environments::model::ago;
use crate::ui::icons::{brand, icon};
use crate::ui::kit::surface::{accent, tiny};
use crate::ui::kit::{tabular, tooltip};
use crate::ui::usage::parts::brand_of;

#[derive(Default)]
pub struct AgentRow {
    pub provider: String,
    pub title: SharedString,
    pub status: Status,
    /// How many it stands under, and whether a line at its left ties it to its phase.
    pub depth: usize,
    pub railed: bool,
    /// How many of its members are done.
    pub done: Option<SharedString>,
    /// How long it has worked, and when it ended.
    pub took: Option<u64>,
    pub ended: Option<u64>,
    pub model: Option<SharedString>,
    pub preview: Option<SharedString>,
}

/// Where the content of a row at this depth starts.
pub fn indent(depth: usize) -> f32 {
    8. + 20. * depth.min(3) as f32
}

fn color_of(status: Status, look: &Look) -> gpui_kit::Hsla {
    match status {
        Status::Running => look.info,
        Status::Completed => look.success,
        Status::Failed => look.danger,
        Status::Queued | Status::Stopped => look.text_muted,
    }
}

fn said(status: Status) -> &'static str {
    if status == Status::Completed { "Done" } else { status.label() }
}

/// "1 working · 2 done": what the footer says of them all.
pub fn summary(statuses: &[Status]) -> String {
    let words = [(Status::Running, "working"), (Status::Completed, "done"), (Status::Failed, "failed"), (Status::Stopped, "stopped"), (Status::Queued, "queued")];
    let counts = words.into_iter().filter_map(|(status, word)| {
        let count = statuses.iter().filter(|other| **other == status).count();
        (count > 0).then(|| format!("{count} {word}"))
    });
    let all = statuses.len();
    counts.chain([format!("{all} subagent{}", if all == 1 { "" } else { "s" })]).collect::<Vec<_>>().join(" · ")
}

impl AgentRow {
    /// `open` leaves out the step that is listed under it.
    pub fn of(agent: &Agent, provider: &str, depth: usize, open: bool) -> AgentRow {
        let running = agent.status == Status::Running;
        let end = if running { Some(times::now()) } else { agent.ended };
        let result = agent.result.as_ref().map(|result| result.chars().take(200).collect::<String>().replace('\n', " "));
        let preview = if running { agent.step.clone() } else { result.or_else(|| agent.step.clone()) };
        AgentRow {
            provider: provider.into(),
            title: agent.title.clone().into(),
            status: agent.status,
            depth,
            railed: false,
            done: (!agent.members.is_empty()).then(|| super::agents::done_of(&agent.members).into()),
            took: agent.started.zip(end).map(|(started, end)| end.saturating_sub(started)),
            ended: agent.ended.filter(|_| !running),
            model: agent.model.clone().map(Into::into),
            preview: preview.filter(|_| !open).map(Into::into),
        }
    }

    /// The row over `button`, which it fills; what the row can do comes at its end under the pointer.
    pub fn draw(self, id: impl Into<ElementId>, button: Button, act: Option<AnyElement>, cx: &App) -> AnyElement {
        let look = look(cx);
        let (failed, active) = (self.status == Status::Failed, self.status == Status::Running);
        let glyph = brand_of(&self.provider).map_or_else(|| icon("bot", 14.), |name| brand(name, 14.));
        let dot = div().absolute().right(px(-3.)).bottom(px(-3.)).size(px(12.)).rounded_full().bg(look.background).p(px(2.)).child(div().size_full().rounded_full().bg(color_of(self.status, look)));
        let avatar = div().relative().flex().flex_none().size(px(24.)).items_center().justify_center().rounded_full().border_1().border_color(fade(look.border, 0.7)).bg(look.surface_muted);
        let avatar = avatar.text_color(look.text_muted).child(glyph).child(dot);

        let acts = act.is_some();
        let yields = |end: gpui_kit::Div| end.when(acts, |end| end.group_hover("agent", |end| end.opacity(0.)));
        let word = (active || failed || self.took.is_none()).then(|| said(self.status));
        let took = self.took.map(|took| SharedString::from(compact_time(took)));
        let between = (word.is_some() && took.is_some()).then_some("·");
        let state = tiny(div(), cx)
            .flex()
            .flex_none()
            .ml_auto()
            .gap(px(4.))
            .font_features(tabular())
            .when(active || failed, |state| state.text_color(color_of(self.status, look)))
            .children(word)
            .children(between)
            .children(took.map(|took| div().text_color(look.text_muted).child(took)));
        let done = self.done.map(|done| tiny(div(), cx).flex().flex_none().items_center().gap(px(2.)).font_features(tabular()).child(icon("git-fork", 12.)).child(done));
        let title = text(div(), 500, 14., 20.).min_w_0().truncate().text_color(look.foreground).child(self.title);
        let head = div().flex().min_w_0().items_center().gap(px(6.)).child(title).children(done).child(yields(state));

        let models = self.model.is_some();
        let preview = self.preview.map(|preview| {
            let preview = if models { format!("· {preview}").into() } else { preview };
            div().min_w_0().flex_1().truncate().text_color(if failed { fade(look.danger, 0.9) } else { fade(look.text_muted, 0.85) }).child(preview)
        });
        let ended = self.ended.map(|ended| yields(div().flex_none().ml_auto().font_features(tabular()).child(ago(ended, times::now()))));
        let meta = (models || preview.is_some() || ended.is_some()).then(|| {
            let model = self.model.map(|model| div().flex_none().child(model));
            tiny(div(), cx).flex().min_w_0().items_center().gap(px(6.)).children(model).children(preview).children(ended)
        });

        let button = button.flex().min_w_0().flex_1().items_center().gap(px(10.)).cursor_pointer().child(avatar).child(div().flex().flex_col().min_w_0().flex_1().child(head).children(meta));
        let line = fade(look.border, 0.7);
        let tie = match self.depth.min(3) {
            _ if self.railed => Some(div().flex_none().ml(px(-8.)).h(px(28.)).w(px(1.)).bg(line)),
            0 => None,
            depth => Some(div().absolute().top_0().h(px(24.)).w(px(8.)).left(px(20. * depth as f32)).rounded_bl(px(2.)).border_b_1().border_l_1().border_color(line)),
        };
        let over = fade(accent(look), 0.6);
        div()
            .id(id)
            .group("agent")
            .relative()
            .flex()
            .w_full()
            .items_center()
            .gap(px(10.))
            .rounded(radius::MD)
            .py(px(6.))
            .pr(px(6.))
            .pl(px(indent(self.depth)))
            .hover(move |row| row.bg(over))
            .children(tie)
            .child(button)
            .children(act)
            .into_any_element()
    }
}

/// Stops the subagent; it shows while its row is under the pointer or it has the keyboard.
pub fn stop_button(name: SharedString, disabled: bool, cx: &App, click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> AnyElement {
    let look = look(cx);
    let over = look.surface_muted;
    let button = plain_button("stop", name.clone())
        .flex()
        .items_center()
        .justify_center()
        .size(px(20.))
        .rounded(radius::SM)
        .disabled(disabled)
        .opacity(0.)
        .group_hover("agent", |button| button.opacity(1.))
        .focus_visible(|button| button.opacity(1.))
        .hover(move |button| button.bg(over))
        .child(div().size(px(10.)).rounded(px(2.)).bg(look.danger))
        .on_click(click);
    div().absolute().top_0().bottom_0().right(px(4.)).flex().items_center().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).child(tooltip::tip(button, name)).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_footer_counts_each_state_that_is_there_and_all_of_them() {
        assert_eq!(summary(&[Status::Completed]), "1 done · 1 subagent");
        assert_eq!(summary(&[Status::Completed, Status::Running, Status::Completed, Status::Failed]), "1 working · 2 done · 1 failed · 4 subagents");
    }

    #[test]
    fn a_row_says_what_an_agent_does_now_or_what_it_answered() {
        let agent = |status| Agent { status, step: Some("Read file".into()), result: Some("All\nfine".into()), started: Some(1_000), ended: Some(4_000), ..Agent::default() };
        assert_eq!(AgentRow::of(&agent(Status::Running), "", 0, false).preview.as_deref(), Some("Read file"));
        let done = AgentRow::of(&agent(Status::Completed), "", 0, false);
        assert_eq!((done.preview.as_deref(), done.took), (Some("All fine"), Some(3_000)));
        assert_eq!(AgentRow::of(&agent(Status::Completed), "", 0, true).preview, None);
    }
}
