//! What was said on a pull request: the comments and review threads as cards with their reactions, editors and replies,
//! in the Summary tab and in the Timeline tab, where they stand among the commits and reviews. Ported from T3 Code
//! (PullRequestSummaryTab.tsx, PullRequestTimelineTab.tsx and PullRequestReactions.tsx at 60c5cdd4). Copyright (c) 2026
//! T3 Tools Inc. MIT license in web/public/licenses/t3-code-MIT.txt.

use std::rc::Rc;

use ade_host::forge::{ForgeAction, ForgeEvent, ForgeItem, ForgeOutcome};
use gpui_kit::base::ScrollbarAxis;
use gpui_kit::component::input::TextareaState;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, ElementId, Entity, Role, SharedString, Stateful, Window, div, px};
use serde_json::Value;

use super::data::{self, list, text};
use super::detail::{Detail, can};
use super::head::{ago, face, pencil};
use super::model::is_web;
use super::panel_model::{Said, conversations, filtered, moment};
use super::parts::{body, boxed, pressable, sm, xs};
use super::summary::Section;
use crate::i18n::tr;
use crate::look::{fade, look, mono_family, radius, text as sized};
use crate::ui::icons::icon;
use crate::ui::kit::badge::Badge;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::dropdown_menu::dropdown_menu;
use crate::ui::kit::menu::Item;
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::tabular;
use crate::ui::kit::textarea::Textarea;
use crate::ui::kit::tooltip::tip;

/// How many conversations and events a list starts with, and adds at a time.
pub const PAGE: usize = 10;

/// What the host takes, how it reads here, its picture, and its name in GitHub's answers.
const REACTIONS: [(&str, &str, &str, &str); 8] = [
    ("+1", "+1", "👍", "THUMBS_UP"),
    ("-1", "-1", "👎", "THUMBS_DOWN"),
    ("laugh", "Laugh", "😄", "LAUGH"),
    ("hooray", "Hooray", "🎉", "HOORAY"),
    ("confused", "Confused", "😕", "CONFUSED"),
    ("heart", "Heart", "❤️", "HEART"),
    ("rocket", "Rocket", "🚀", "ROCKET"),
    ("eyes", "Eyes", "👀", "EYES"),
];

struct Given {
    content: &'static str,
    label: &'static str,
    picture: &'static str,
    count: u64,
    mine: bool,
}

fn given(comment: &Value) -> Vec<Given> {
    let of = |name: &str| list(comment, "reactionGroups").iter().find(|group| group["content"] == name);
    REACTIONS
        .iter()
        .filter_map(|(content, label, picture, name)| {
            let group = of(name)?;
            let count = group["users"]["totalCount"].as_u64().filter(|count| *count > 0)?;
            Some(Given { content, label, picture, count, mine: group["viewerHasReacted"] == true })
        })
        .collect()
}

/// What someone did, after their name, and the icon of it.
fn event_words(event: &ForgeEvent) -> (String, &'static str) {
    let (words, glyph) = match (event.kind.as_str(), event.state.as_str()) {
        ("opened", _) => ("opened this", "git-pull-request"),
        ("commit", _) => ("pushed", "git-commit-horizontal"),
        ("review", "APPROVED") => ("approved", "circle-check"),
        ("review", "CHANGES_REQUESTED") => ("requested changes", "circle-x"),
        ("review", "DISMISSED") => ("had a review dismissed", "eye-off"),
        ("review", _) => ("reviewed", "eye"),
        ("merged", _) => ("Merged", "git-merge"),
        ("closed", _) => ("Closed", "git-pull-request"),
        (kind, _) => (kind, "circle-dot"),
    };
    (words.into(), glyph)
}

/// An entry of the Timeline tab.
enum Entry<'a> {
    Event(usize, &'a ForgeEvent),
    Said(Said<'a>),
}

impl Entry<'_> {
    fn at(&self) -> i64 {
        match self {
            Entry::Event(_, event) => moment(&event.at),
            Entry::Said(said) => said.at(),
        }
    }
}

impl Detail {
    pub fn comments_section(&mut self, shown: &Rc<ForgeItem>, window: &mut Window, cx: &mut Context<Detail>) -> AnyElement {
        let all = conversations(&shown.item);
        let total = all.len();
        let (mut kept, hidden) = filtered(all, self.shows);
        if self.newest {
            kept.reverse();
        }
        let end = (total > 0).then(|| div().flex().items_center().gap(px(4.)).child(self.filter_menu(hidden, cx)).child(self.order(cx)).into_any_element());
        let section = Section { id: "comments", title: format!("{} ({total})", tr("Comments", cx)).into(), open: false, end };
        let content = |detail: &mut Detail, window: &mut Window, cx: &mut Context<Detail>| {
            let left = kept.len().saturating_sub(detail.many);
            let rows: Vec<AnyElement> = kept.iter().take(detail.many).map(|said| detail.card(said, shown, window, cx).into_any_element()).collect();
            let none = match (total, hidden) {
                (0, _) => Some(tr("No comments yet.", cx)),
                (1, 1) => Some(tr("The only comment is hidden by the filter.", cx)),
                (_, hidden) if hidden == total => Some(format!("All {total} comments are hidden by the filter.").into()),
                _ => None,
            };
            let muted = look(cx).text_muted;
            div()
                .flex()
                .flex_col()
                .gap(px(12.))
                .children(Self::comments_error(shown, cx))
                .children(none.map(|none| xs(div()).text_color(muted).child(none)))
                .child(div().id("comments").role(Role::List).aria_label(tr("Comments", cx)).flex().flex_col().gap(px(12.)).children(rows))
                .children(detail.more_row(left, cx))
                .into_any_element()
        };
        self.section(section, content, window, cx)
    }

    fn more_row(&self, left: usize, cx: &mut Context<Detail>) -> Option<AnyElement> {
        (left > 0).then(|| {
            let more = cx.listener(|detail, _, _, cx| {
                detail.many += PAGE;
                cx.notify();
            });
            div().flex().child(Button::new("more-rows").variant(Variant::Ghost).size_of(Size::Sm).label(format!("Show {} more", left.min(PAGE))).on_click(more)).into_any_element()
        })
    }

    /// Which conversations show: those of apps and the resolved ones are left out at first.
    fn filter_menu(&self, hidden: usize, cx: &mut Context<Detail>) -> AnyElement {
        let (this, shows) = (cx.weak_entity(), self.shows);
        let label = if hidden > 0 { format!("{hidden} hidden").into() } else { tr("Filter", cx) };
        dropdown_menu("filter")
            .trigger(move |trigger| small("open", "funnel", label).track_focus(&trigger.focus).expanded(trigger.open))
            .content(move |items, _, cx| {
                let choice = |name: &'static str, on: bool, change: fn(&mut Detail), cx: &App| {
                    let this = this.clone();
                    Item::new(tr(name, cx)).checked(on).stays_open().on_select(move |_, cx| {
                        let _ = this.update(cx, |detail, cx| {
                            change(detail);
                            cx.notify();
                        });
                    })
                };
                items.item(choice("Bot comments", shows.bots, |detail| detail.shows.bots ^= true, cx)).item(choice("Resolved threads", shows.resolved, |detail| detail.shows.resolved ^= true, cx))
            })
            .into_any_element()
    }

    fn order(&self, cx: &mut Context<Detail>) -> AnyElement {
        let (label, glyph) = if self.newest { ("Newest first", "sort-descending") } else { ("Oldest first", "sort-ascending") };
        let turn = cx.listener(|detail, _, _, cx| {
            detail.newest = !detail.newest;
            cx.notify();
        });
        small("order", glyph, tr(label, cx)).on_click(turn).into_any_element()
    }

    /// What the Timeline tab says at the end of the tabs.
    pub fn timeline_line(&self, shown: &ForgeItem, cx: &mut Context<Detail>) -> AnyElement {
        let muted = look(cx).text_muted;
        let commits = shown.timeline.iter().filter(|event| event.kind == "commit").count();
        let count = |glyph: &'static str, count: usize| div().flex().flex_none().items_center().gap(px(4.)).child(icon(glyph, 14.)).child(count.to_string());
        xs(div())
            .flex()
            .min_w_0()
            .items_center()
            .gap(px(8.))
            .text_color(muted)
            .font_features(tabular())
            .child(count("message-circle", conversations(&shown.item).len()))
            .child(count("git-commit-horizontal", commits))
            .child(self.order(cx))
            .into_any_element()
    }

    pub fn timeline(&mut self, shown: &Rc<ForgeItem>, window: &mut Window, cx: &mut Context<Detail>) -> AnyElement {
        let scroll = self.scrolls.entry(self.view).or_default().0.clone();
        let events = shown.timeline.iter().filter(|event| event.kind != "comment").enumerate().map(|(at, event)| Entry::Event(at, event));
        let mut entries: Vec<Entry> = events.chain(conversations(&shown.item).into_iter().map(Entry::Said)).collect();
        entries.sort_by_key(Entry::at);
        if self.newest {
            entries.reverse();
        }
        let shows = self.many.max(3 * PAGE);
        let left = entries.len().saturating_sub(shows);
        let mut rows = Vec::new();
        for entry in entries.iter().take(shows) {
            let (glyph, row) = match entry {
                Entry::Event(at, event) => (event_words(event).1, self.event(*at, event, cx)),
                Entry::Said(said) => ("message-circle", self.card(said, shown, window, cx)),
            };
            let look = look(cx);
            let mark = div()
                .absolute()
                .left_0()
                .top_0()
                .flex()
                .size(px(28.))
                .items_center()
                .justify_center()
                .rounded_full()
                .border_1()
                .border_color(look.border)
                .bg(look.background)
                .text_color(look.text_muted)
                .child(icon(glyph, 14.));
            rows.push(row.relative().pl(px(44.)).pb(px(20.)).child(mark));
        }
        let line = look(cx).border;
        let list = div()
            .id("timeline")
            .role(Role::List)
            .aria_label(tr("Timeline", cx))
            .relative()
            .flex()
            .flex_col()
            .child(div().absolute().left(px(14.)).top_0().bottom_0().w(px(1.)).bg(line))
            .children(rows);
        let content = div().px(px(16.)).pt(px(12.)).pb(px(48.)).max_w(px(768.)).children(Self::comments_error(shown, cx)).child(list).children(self.more_row(left, cx));
        ScrollArea::plain("timeline-rows", ScrollbarAxis::Vertical).track_scroll(&scroll).flex_1().child(content).into_any_element()
    }

    fn event(&self, at: usize, event: &ForgeEvent, cx: &mut Context<Detail>) -> Stateful<Div> {
        let look = look(cx).clone();
        let when = (!event.at.is_empty()).then(|| div().flex_none().text_color(look.text_muted).child(ago(&event.at, cx)));
        let row = div().id(("event", at)).role(Role::ListItem);
        if event.kind == "commit" {
            let hash: String = event.id.chars().take(7).collect();
            let line = xs(div())
                .flex()
                .min_h(px(28.))
                .items_center()
                .gap(px(8.))
                .child(sized(div(), 600, 12., 16.).min_w_0().truncate().child(event.text.clone()))
                .child(div().flex_1())
                .child(sized(div(), 400, 10., 16.).flex_none().font_family(mono_family(cx)).text_color(look.text_muted).child(hash))
                .children(when);
            return row.child(line);
        }
        let words = event_words(event).0;
        let who = (!event.author.is_empty()).then(|| sized(div(), 500, 12., 16.).child(event.author.clone()));
        let line = xs(div()).flex().min_h(px(28.)).items_center().gap(px(4.)).children(who).child(div().text_color(look.text_secondary).child(words)).child(div().flex_1()).children(when);
        row.child(line).children(body(("said", at), &self.session, &event.text).map(|said| sm(boxed(cx)).rounded(radius::LG).px(px(12.)).py(px(8.)).child(said)))
    }

    pub fn on_the_host(&self, shown: &ForgeItem, cx: &App) -> AnyElement {
        let (session, url) = (self.session.clone(), text(&shown.item, "url").to_string());
        sm(div())
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .text_color(look(cx).text_secondary)
            .child(div().flex_1().child(tr("Comments and reviews here are written on the host.", cx)))
            .when(is_web(&url), |row| {
                row.child(Button::new("host").variant(Variant::Secondary).label(tr("Comment on the host", cx)).on_click(move |_, window, cx| data::open_link(&session, &url, window, cx)))
            })
            .into_any_element()
    }

    /// The comments of an issue, as they were written.
    pub fn comment_list(&self, shown: &ForgeItem, window: &mut Window, cx: &mut Context<Detail>) -> AnyElement {
        let rows: Vec<AnyElement> = list(&shown.item, "comments").iter().enumerate().map(|(at, comment)| self.card(&Said::Comment(at, comment), shown, window, cx).into_any_element()).collect();
        div().id("comments").role(Role::List).aria_label(tr("Comments", cx)).flex().flex_col().gap(px(8.)).children(rows).into_any_element()
    }

    /// A comment, or a review thread with its replies.
    fn card(&self, said: &Said, shown: &ForgeItem, window: &mut Window, cx: &mut Context<Detail>) -> Stateful<Div> {
        let frame = fade(look(cx).border, 0.6);
        let around = || div().rounded(radius::LG).border_1().border_color(frame).overflow_hidden();
        match said {
            Said::Comment(at, comment) => div().id(("comment", *at)).role(Role::ListItem).child(around().child(self.comment(("said", *at).into(), comment, false, shown, window, cx))),
            Said::Thread(thread) => {
                let id = SharedString::from(text(thread, "id").to_string());
                let resolved = thread["isResolved"] == true;
                div().id(id).role(Role::ListItem).child(around().when(resolved, |card| card.opacity(0.6)).child(self.thread(thread, resolved, shown, window, cx)))
            }
        }
    }

    fn thread(&self, thread: &Value, resolved: bool, shown: &ForgeItem, window: &mut Window, cx: &mut Context<Detail>) -> Div {
        let look = look(cx).clone();
        let (id, path) = (text(thread, "id").to_string(), text(thread, "path").to_string());
        let place = thread["line"].as_u64().filter(|line| *line > 0).map_or_else(|| path.clone(), |line| format!("{path}:{line}"));
        let end = if can(shown, "resolve") {
            let thread = id.clone();
            let press = cx.listener(move |detail, _, window, cx| {
                detail.act(if resolved { ForgeAction::Unresolve { thread: thread.clone() } } else { ForgeAction::Resolve { thread: thread.clone() } }, window, cx)
            });
            let button = Button::new("resolve").variant(Variant::Ghost).size_of(Size::Sm).label(tr(if resolved { "Unresolve" } else { "Resolve" }, cx)).disabled(self.busy(cx));
            Some(button.h(px(24.)).min_h(px(24.)).text_size(px(12.)).on_click(press).into_any_element())
        } else {
            resolved.then(|| Badge::new("resolved", tr("Resolved", cx)).small().into_any_element())
        };
        let head = xs(div())
            .flex()
            .items_center()
            .gap(px(8.))
            .border_b_1()
            .border_color(fade(look.border, 0.6))
            .px(px(12.))
            .py(px(6.))
            .text_color(look.text_muted)
            .child(icon("file-code", 14.))
            .child(div().flex_1().min_w_0().truncate().font_family(mono_family(cx)).child(place))
            .children(end);
        let mut card = div().flex().flex_col().child(head);
        for (at, comment) in list(&thread["comments"], "nodes").iter().enumerate() {
            let said = self.comment(("inline", at).into(), comment, true, shown, window, cx);
            card = card.child(if at == 0 { said } else { div().ml(px(16.)).border_l_2().border_color(look.border).child(said) });
        }
        if can(shown, "reply") {
            // The text is kept under the view, not under the card, so each thread's field has a name of its own.
            let own = SharedString::from(format!("reply-{id}"));
            let reply = self.field(own, format!("Reply on {path}"), "", "Reply", move |body| ForgeAction::Reply { thread: id.clone(), body }, window, cx);
            card = card.child(div().px(px(12.)).pt(px(4.)).pb(px(12.)).child(reply));
        }
        card
    }

    /// Who said it and when, its text, and its reactions; a host that takes no edits is a click away.
    fn comment(&self, key: ElementId, comment: &Value, inline: bool, shown: &ForgeItem, window: &mut Window, cx: &mut Context<Detail>) -> Div {
        let look = look(cx).clone();
        let id = text(comment, "id").to_string();
        let (author, at) = (text(&comment["author"], "login"), text(comment, "createdAt"));
        let idle = self.busy(cx) || id.is_empty();
        let said = match self.comments.get(&id) {
            Some((editor, _)) => self.comment_editor(&id, editor, inline, cx),
            None => sm(div()).children(body("text", &self.session, text(comment, "body"))).into_any_element(),
        };
        let when = (!at.is_empty()).then(|| tip(div().id("when").flex_none().child(ago(at, cx)), at.replacen('T', " ", 1).replacen('Z', "", 1).into()));
        let head = xs(div())
            .flex()
            .min_h(px(24.))
            .items_center()
            .gap(px(8.))
            .text_color(look.text_muted)
            .child(face(author, 18., cx))
            .child(sized(div(), 500, 12., 16.).min_w_0().truncate().text_color(look.foreground).child(author.to_string()))
            .children(when)
            .child(div().flex_1())
            .children(can(shown, "reactions").then(|| self.react_menu(&id, idle, shown.provider == "azure-devops", cx)))
            .children(self.edit_button(&id, comment, idle, shown, cx));
        let given = self.given(&id, comment, idle, can(shown, "reactions"), window, cx);
        div().child(div().id(key).flex().flex_col().gap(px(8.)).px(px(12.)).py(px(8.)).child(head).child(said).children(given))
    }

    fn react(&self, id: &str, content: &'static str, remove: bool) -> impl Fn(&mut Detail, &mut Window, &mut Context<Detail>) + 'static {
        let id = id.to_string();
        move |detail, window, cx| detail.act(ForgeAction::React { comment: id.clone(), content: content.into(), remove }, window, cx)
    }

    fn react_menu(&self, id: &str, idle: bool, azure: bool, cx: &mut Context<Detail>) -> AnyElement {
        let offered = if azure { &REACTIONS[..6] } else { &REACTIONS[..] };
        let (this, name) = (cx.weak_entity(), tr("React", cx));
        let choices: Vec<_> = offered.iter().map(|(content, label, picture, _)| (*label, *picture, Rc::new(self.react(id, content, false)))).collect();
        dropdown_menu("react")
            .disabled(idle)
            .trigger(move |trigger| {
                let button = Button::new("open").track_focus(&trigger.focus).expanded(trigger.open).disabled(idle).variant(Variant::Ghost).size_of(Size::Sm).icon("thumbs-up", 14.).name(name);
                button.w(px(24.)).h(px(24.)).min_h(px(24.)).px(px(0.))
            })
            .content(move |items, _, _| {
                items.items(choices.iter().map(|(label, picture, react)| {
                    let (this, react) = (this.clone(), react.clone());
                    Item::new(*label).leading(div().child(*picture)).on_select(move |window, cx| {
                        let _ = this.update(cx, |detail, cx| react(detail, window, cx));
                    })
                }))
            })
            .into_any_element()
    }

    /// The reactions someone gave; a press adds one's own or takes it back.
    fn given(&self, id: &str, comment: &Value, idle: bool, reacts: bool, window: &mut Window, cx: &mut Context<Detail>) -> Option<Div> {
        let given = given(comment);
        if given.is_empty() {
            return None;
        }
        let look = look(cx).clone();
        let mut row = xs(div()).flex().flex_wrap().gap(px(4.)).font_features(tabular());
        for each in given {
            let react = self.react(id, each.content, each.mine);
            let press = cx.listener(move |detail, _: &gpui_kit::ClickEvent, window, cx| react(detail, window, cx));
            let (pill, _) = pressable(SharedString::from(format!("given-{id}-{}", each.content)), format!("{} {}", each.label, each.count), (px(12.), 1.), idle || !reacts, press, window, cx);
            let (line, ground) = if each.mine { (fade(look.accent, 0.6), look.accent_subtle) } else { (look.border, look.background) };
            row = row.child(
                pill.aria_toggled(if each.mine { gpui_kit::Toggled::True } else { gpui_kit::Toggled::False })
                    .flex()
                    .h(px(24.))
                    .items_center()
                    .gap(px(4.))
                    .rounded_full()
                    .border_1()
                    .border_color(line)
                    .bg(ground)
                    .px(px(8.))
                    .child(each.picture)
                    .child(each.count.to_string()),
            );
        }
        Some(row)
    }

    fn edit_button(&self, id: &str, comment: &Value, idle: bool, shown: &ForgeItem, cx: &mut Context<Detail>) -> Option<AnyElement> {
        if can(shown, "edit_comment") {
            // Only `false` says the viewer may not edit it: a host that does not tell refuses the edit itself.
            if comment["viewerCanUpdate"] == false {
                return None;
            }
            let (id, source) = (id.to_string(), text(comment, "body").to_string());
            let edit = cx.listener(move |detail, _, window, cx| {
                let editor = Self::edit(4, source.clone(), window, cx);
                detail.comments.insert(id.clone(), editor);
                cx.notify();
            });
            return Some(pencil("edit", tr("Edit", cx)).disabled(idle).on_click(edit).into_any_element());
        }
        let (session, url) = (self.session.clone(), text(&shown.item, "url").to_string());
        is_web(&url).then(|| pencil("edit-on-host", tr("Edit on the host", cx)).on_click(move |_, window, cx| data::open_link(&session, &url, window, cx)).into_any_element())
    }

    fn comment_editor(&self, id: &str, editor: &Entity<TextareaState>, inline: bool, cx: &mut Context<Detail>) -> AnyElement {
        let empty = editor.read(cx).value().trim().is_empty();
        let (saved, dropped) = (id.to_string(), id.to_string());
        let save = cx.listener(move |detail, _, window, cx| {
            let Some((editor, _)) = detail.comments.get(&saved) else { return };
            let action = ForgeAction::EditComment { comment: saved.clone(), body: editor.read(cx).value().to_string(), inline };
            let (this, saved) = (cx.weak_entity(), saved.clone());
            let then = move |_: &ForgeOutcome, _: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |detail, cx| {
                    detail.comments.remove(&saved);
                    cx.notify();
                });
            };
            detail.act_then(action, Box::new(then), window, cx);
        });
        let drop = cx.listener(move |detail, _, _, cx| {
            detail.comments.remove(&dropped);
            cx.notify();
        });
        let buttons = div()
            .flex()
            .gap(px(8.))
            .child(Button::new("save-comment").variant(Variant::Secondary).size_of(Size::Sm).label(tr("Save comment", cx)).disabled(self.busy(cx) || empty).on_click(save))
            .child(Button::new("cancel-comment").variant(Variant::Ghost).size_of(Size::Sm).label(tr("Cancel", cx)).on_click(drop));
        div().id(SharedString::from(format!("edit-{id}"))).flex().flex_col().gap(px(8.)).child(Textarea::new(editor, tr("Edit comment", cx)).labelled()).child(buttons).into_any_element()
    }
}

/// A quiet button of 12 px words beside a heading.
fn small(id: &'static str, glyph: &'static str, label: SharedString) -> Button {
    Button::new(id).variant(Variant::Ghost).size_of(Size::Sm).icon(glyph, 14.).label(label).h(px(24.)).min_h(px(24.)).px(px(6.)).gap(px(4.)).text_size(px(12.))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn only_reactions_someone_gave_show_with_ones_own_marked() {
        let comment = json!({ "reactionGroups": [
            { "content": "HEART", "users": { "totalCount": 2 }, "viewerHasReacted": true },
            { "content": "THUMBS_UP", "users": { "totalCount": 1 } },
            { "content": "EYES", "users": { "totalCount": 0 } },
        ] });
        let shown: Vec<_> = given(&comment).into_iter().map(|each| (each.content, each.label, each.count, each.mine)).collect();
        assert_eq!(shown, [("+1", "+1", 1, false), ("heart", "Heart", 2, true)]);
        assert!(given(&json!({ "reactionGroups": null })).is_empty());
    }

    #[test]
    fn an_event_says_who_did_what() {
        let event = |kind: &str, state: &str| ForgeEvent { kind: kind.into(), author: "ada".into(), state: state.into(), text: String::new(), at: String::new(), id: String::new() };
        assert_eq!(event_words(&event("review", "CHANGES_REQUESTED")).0, "requested changes");
        assert_eq!(event_words(&event("review", "COMMENTED")).0, "reviewed");
        assert_eq!(event_words(&event("merged", "")).0, "Merged");
        assert_eq!(event_words(&event("labeled", "")).0, "labeled");
    }
}
