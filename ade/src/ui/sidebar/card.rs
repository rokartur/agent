//! What a thread's hover card says, as T3 Code's does: its title, its project, computer, branch, worktree and model, what
//! still runs or went wrong, and its linked pull requests. Ported from ThreadHoverCard.tsx, SidebarThreadRow.tsx and
//! ThreadStatusIndicators.tsx at 1f9a4589. Copyright (c) 2026 T3 Tools Inc. MIT license in
//! web/public/licenses/t3-code-MIT.txt.

use std::time::Duration;

use ade_core::sidebar::Card;
use ade_host::forge::ForgeLink;
use ade_host::sidebar::views::ViewsState;
use ade_host::sidebar::{session_card, session_model};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Div, ElementId, Render, SharedString, Subscription, Task, Window, div, px};

use super::marks::project_mark_of;
use super::model::Kept;
use super::prefs::Prefs;
use crate::i18n::{tr, tr_with};
use crate::look::{fade, look, mono_family, radius, text};
use crate::query::{self, Held};
use crate::ui::forge::data;
use crate::ui::forge::links_model::{link_state, stacks};
use crate::ui::icons::{brand, has_brand, icon};
use crate::ui::kit::hover_card::HoverCard;
use crate::ui::kit::tabular;
use crate::ui::navigation::is_scratch;

/// Whose card it is.
#[derive(Clone)]
pub struct Of {
    pub id: String,
    pub cwd: String,
    pub title: String,
    pub project: String,
    pub label: String,
    pub agent: String,
    /// The other computer it works on, whose folders are not here to look at.
    pub host: Option<String>,
    pub failed: bool,
}

/// How often an open card looks at the branch.
const HEAD: Duration = Duration::from_millis(2500);
/// How long what the forge said of the pull requests stands.
const FRESH: Duration = Duration::from_secs(30);
/// How many pull requests a card lists.
const LISTED: usize = 8;

/// `card` with the thread's card on it, ready for a side.
pub fn hover(id: impl Into<ElementId>, trigger: impl IntoElement, of: Of) -> HoverCard {
    let key = SharedString::from(format!("session-card:{}", of.id));
    HoverCard::new(id, trigger).delay(600).offset(4.).w_auto().max_w(px(320.)).rounded(radius::MD).content(move |window, cx| window.use_keyed_state(key, cx, |_, cx| SessionCard::new(of, cx)))
}

/// Lives as long as the card is open, and asks only for that long.
struct SessionCard {
    of: Of,
    device: Held<Option<String>>,
    head: Option<Held<Card>>,
    model: Held<Option<String>>,
    views: Held<ViewsState>,
    links: Held<Vec<ForgeLink>>,
    _heard: Vec<Subscription>,
    _looks: Option<Task<()>>,
}

impl SessionCard {
    fn new(of: Of, cx: &mut Context<Self>) -> SessionCard {
        let (model_key, head_key) = (format!("session-model/{}", of.id), format!("card-head/{}", of.cwd));
        // Each card reads them again: the last one's answers are forgotten.
        query::invalidate(&model_key, cx);
        query::invalidate(&head_key, cx);
        let id = of.id.clone();
        let model = query::query(model_key, move |app| session_model(app, id.clone()), cx);
        let head = of.host.is_none().then(|| {
            let cwd = of.cwd.clone();
            query::query(head_key, move |_| session_card(cwd.clone(), Some(true)), cx).fresh_for(FRESH, cx)
        });
        let links = data::links(&of.id, cx).fresh_for(FRESH, cx);
        query::reopened(&links, cx);
        let (device, views) = (crate::ui::data::device_name(cx), crate::ui::data::views(cx));
        let mut heard = vec![query::watch(&device, cx), query::watch(&model, cx), query::watch(&views, cx), query::watch(&links, cx)];
        heard.extend(head.as_ref().map(|head| query::watch(head, cx)));
        let looks = head.clone().map(|head| {
            cx.spawn(async move |_, cx| {
                loop {
                    cx.background_executor().timer(HEAD).await;
                    head.update(cx, |head, cx| head.refetch(cx));
                }
            })
        });
        SessionCard { of, device, head, model, views, links, _heard: heard, _looks: looks }
    }

    /// The pull requests linked to the thread, by their numbers alone until the forge answers.
    fn links(&self, cx: &App) -> Vec<ForgeLink> {
        if let Some(links) = self.links.data(cx) {
            return links.to_vec();
        }
        let views = self.views.data(cx).cloned();
        let view = views.iter().flat_map(|views| &views.sessions).find(|view| view.id == self.of.id);
        let known = view.into_iter().flat_map(|view| &view.links);
        known.map(|(kind, number)| ForgeLink { kind: kind.clone(), number: *number, ..ForgeLink::default() }).collect()
    }

    fn pull_requests(&self, cx: &App) -> Option<Div> {
        let links = self.links(cx);
        let stacks = stacks(&links);
        let total: usize = stacks.iter().map(Vec::len).sum();
        if total == 0 {
            return None;
        }
        let look = look(cx);
        let mut room = LISTED;
        let mut listed = Vec::new();
        for mut stack in stacks {
            let count = stack.len();
            stack.truncate(room);
            room -= stack.len();
            match stack.as_slice() {
                [] => break,
                [link] => listed.push(pull_request(link, cx)),
                layers => {
                    let words = tr_with("{count} pull requests", &[("count", &count)], cx);
                    let head = line(icon("layers", 12.), cx).child(div().flex_none().text_color(look.foreground).child(tr("Stack", cx))).child(div().min_w_0().truncate().child(words));
                    let layers = layers.iter().map(|link| pull_request(link, cx));
                    let frame = div().flex().flex_col().gap(px(6.)).mx(px(-7.)).my(px(-1.)).px(px(6.)).py(px(4.)).border_1().border_color(fade(look.border, 0.6)).rounded(radius::MD);
                    listed.push(frame.data("stack", true).child(head).children(layers));
                }
            }
        }
        let more = (total > LISTED).then(|| div().px(px(4.)).text_color(look.text_secondary).child(tr_with("+{count} more", &[("count", &(total - LISTED))], cx)));
        Some(div().flex().flex_col().gap(px(6.)).pt(px(8.)).pl(px(2.)).border_t_1().border_color(fade(look.border, 0.6)).children(listed).children(more))
    }
}

fn line(mark: impl IntoElement, cx: &App) -> Div {
    div().flex().min_w_0().items_center().gap(px(8.)).text_color(look(cx).text_secondary).child(mark)
}

fn fact(name: &'static str, mark: impl IntoElement, words: impl Into<SharedString>, cx: &App) -> Div {
    let words = div().min_w_0().truncate().text_color(fade(look(cx).foreground, 0.75)).child(words.into());
    line(mark, cx).data("fact", name).child(words)
}

fn pull_request(link: &ForgeLink, cx: &App) -> Div {
    let state = link_state(&link.state, link.pull.as_ref());
    let number = div().flex_none().font_family(mono_family(cx)).font_features(tabular()).child(format!("#{}", link.number));
    let title = div().min_w_0().truncate().text_color(fade(look(cx).foreground, 0.75)).child(link.title.clone());
    line(icon(state.icon, 12.).text_color((state.color)(look(cx))), cx).data("pull-request", link.number.to_string()).child(number).child(title)
}

impl Render for SessionCard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let of = &self.of;
        let views = self.views.data(cx).cloned();
        let icons = views.as_ref().map(|views| Prefs::read(&views.prefs).project_icons).unwrap_or_default();
        let kept = views.iter().flat_map(|views| &views.sessions).find(|view| view.id == of.id).map(|view| Kept::read(&view.sidebar)).unwrap_or_default();
        let scratch = is_scratch(&of.project);
        let look_now = look(cx);
        let (secondary, success, danger) = (look_now.text_secondary, look_now.success, look_now.danger);

        let title = if of.title.is_empty() { tr("New session", cx) } else { of.title.clone().into() };
        let project = fact("project", project_mark_of(&of.label, icons.get(&of.project).map(String::as_str), scratch, 12., cx), of.label.clone(), cx);
        let place = match &of.host {
            Some(host) => fact("computer", icon("server", 12.), host.clone(), cx),
            None => {
                let name = self.device.data(cx).and_then(|name| name.as_ref().clone()).map_or_else(|| tr("This device", cx), Into::into);
                fact("computer", icon("laptop", 12.), name, cx)
            }
        };
        let branch = self.head.as_ref().and_then(|head| head.data(cx)?.branch.clone()).map(|branch| fact("branch", icon("git-branch", 12.), branch, cx));
        let worktree = (of.host.is_none() && !scratch && of.cwd != of.project).then(|| {
            let name = of.cwd.split(['\\', '/']).rfind(|part| !part.is_empty()).unwrap_or(&of.cwd).to_string();
            fact("worktree", icon("folder", 12.), name, cx)
        });
        let model = self.model.data(cx).and_then(|model| model.as_ref().clone()).unwrap_or_else(|| of.agent.clone());
        let mark = brand(if has_brand(&of.agent) { &of.agent } else { "agent" }, 12.).text_color(kept.accent.as_deref().map_or(secondary, super::marks::css));
        let model = fact("model", mark, model, cx);
        let terminals = (kept.terminals > 0).then(|| {
            let words = if kept.terminals == 1 { "{count} terminal process running" } else { "{count} terminal processes running" };
            fact("terminals", icon("square-terminal", 12.).text_color(success), tr_with(words, &[("count", &kept.terminals)], cx), cx)
        });
        let failed = of.failed.then(|| line(icon("circle-alert", 12.), cx).data("fact", "failed").text_color(danger).child(div().min_w_0().truncate().child(tr("Error occurred", cx))));

        text(div(), 400, 12., 16.)
            .data("card", &of.id)
            .flex()
            .flex_col()
            .min_w_0()
            .gap(px(8.))
            .child(text(div(), 500, 12., 15.).min_w_0().truncate().child(title))
            .child(div().flex().flex_col().gap(px(6.)).pl(px(2.)).child(project).child(place).children(branch).children(worktree).child(model).children(terminals).children(failed))
            .children(self.pull_requests(cx))
    }
}
