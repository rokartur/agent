//! The Timeline tab: what happened, the comments with their reactions and editors, the review threads, and the review
//! with its verdict.

use ade_host::forge::{ForgeAction, ForgeItem, ForgeOutcome};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Role, SharedString, Window, div, px};
use serde_json::Value;

use super::data::{self, list, text};
use super::detail::{Detail, can, column};
use super::drafts::ReviewDraft;
use super::model::{is_web, line_comments};
use super::parts::{boxed, pick, sm, xs};
use crate::i18n::tr;
use crate::look::look;
use crate::ui::kit::badge::Badge;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::select::Choice;
use crate::ui::kit::textarea::Textarea;

/// What the host takes, how it reads here, and its name in GitHub's answers.
const REACTIONS: [(&str, &str, &str); 8] = [
    ("+1", "+1", "THUMBS_UP"),
    ("-1", "-1", "THUMBS_DOWN"),
    ("laugh", "Laugh", "LAUGH"),
    ("hooray", "Hooray", "HOORAY"),
    ("confused", "Confused", "CONFUSED"),
    ("heart", "Heart", "HEART"),
    ("rocket", "Rocket", "ROCKET"),
    ("eyes", "Eyes", "EYES"),
];

struct Given {
    content: &'static str,
    label: &'static str,
    count: u64,
    mine: bool,
}

fn given(comment: &Value) -> Vec<Given> {
    let of = |name: &str| list(comment, "reactionGroups").iter().find(|group| group["content"] == name);
    REACTIONS
        .iter()
        .filter_map(|(content, label, name)| {
            let group = of(name)?;
            let count = group["users"]["totalCount"].as_u64().filter(|count| *count > 0)?;
            Some(Given { content, label, count, mine: group["viewerHasReacted"] == true })
        })
        .collect()
}

/// A line of the timeline: who, what, its verdict and its text.
fn event_line(event: &ade_host::forge::ForgeEvent) -> String {
    let word = match event.kind.as_str() {
        "opened" => "opened this",
        "commit" => "pushed",
        "comment" => "commented",
        "review" => "reviewed",
        "merged" => "Merged",
        "closed" => "Closed",
        kind => kind,
    };
    let state = if event.state.is_empty() { String::new() } else { format!(" ({})", event.state.to_lowercase().replacen('_', " ", 1)) };
    let said = if event.text.is_empty() { String::new() } else { format!(": {}", event.text) };
    format!("{} {word}{state}{said}", event.author).trim().into()
}

impl Detail {
    pub fn timeline(&self, shown: &ForgeItem, window: &mut Window, cx: &mut Context<Detail>) -> AnyElement {
        let secondary = look(cx).text_secondary;
        let events = shown.timeline.iter().filter(|event| event.kind != "comment").enumerate().map(|(at, event)| {
            let when = event.at.replacen('T', " ", 1).replacen('Z', "", 1);
            div().id(("event", at)).role(Role::ListItem).flex().gap(px(8.)).child(div().w(px(144.)).flex_none().child(when)).child(div().min_w_0().flex_1().truncate().child(event_line(event)))
        });
        let events: Vec<_> = events.collect();
        let mut rows = vec![xs(div()).id("timeline").role(Role::List).aria_label(tr("Timeline", cx)).text_color(secondary).flex().flex_col().gap(px(4.)).children(events).into_any_element()];
        rows.extend(Self::comments_error(shown, cx));
        rows.push(self.comment_list(shown, window, cx));
        rows.push(self.threads(shown, window, cx));
        rows.push(if can(shown, "comment") { self.review_form(shown, window, cx) } else { self.on_the_host(shown, cx) });
        column("timeline-rows", rows)
    }

    fn on_the_host(&self, shown: &ForgeItem, cx: &App) -> AnyElement {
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

    pub fn comment_list(&self, shown: &ForgeItem, window: &mut Window, cx: &mut Context<Detail>) -> AnyElement {
        let secondary = look(cx).text_secondary;
        let mut rows = Vec::new();
        for (at, comment) in list(&shown.item, "comments").iter().enumerate() {
            let said = sm(div()).child(text(comment, "body").to_string());
            let parts = self.comment(("comment", at).into(), comment, false, said.into_any_element(), shown, window, cx);
            rows.push(
                boxed(cx)
                    .id(("comment", at))
                    .role(Role::ListItem)
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(xs(div()).text_color(secondary).child(text(&comment["author"], "login").to_string()))
                    .children(parts),
            );
        }
        div().id("comments").role(Role::List).aria_label(tr("Comments", cx)).flex().flex_col().gap(px(8.)).children(rows).into_any_element()
    }

    /// A comment's text (`said`) with its reactions and its editor; a host that takes no edits is a click away.
    #[allow(clippy::too_many_arguments)]
    fn comment(&self, key: gpui_kit::ElementId, comment: &Value, inline: bool, said: AnyElement, shown: &ForgeItem, _: &mut Window, cx: &mut Context<Detail>) -> Vec<AnyElement> {
        let id = text(comment, "id").to_string();
        let idle = self.busy(cx) || id.is_empty();
        if let Some((editor, _)) = self.comments.get(&id) {
            return vec![self.comment_editor(&id, editor, inline, cx)];
        }
        let given = given(comment);
        let reacts = can(shown, "reactions");
        let react = |button: Button, content: &'static str, remove: bool, cx: &mut Context<Detail>| {
            let id = id.clone();
            button.size_of(Size::Sm).disabled(idle).on_click(
                cx.listener(move |detail: &mut Detail, _: &gpui_kit::ClickEvent, window, cx| detail.act(ForgeAction::React { comment: id.clone(), content: content.into(), remove }, window, cx)),
            )
        };
        let mut row = xs(div()).id(key).flex().flex_wrap().items_center().gap(px(8.)).text_color(look(cx).text_secondary);
        for each in &given {
            let line = format!("{} {}", each.label, each.count);
            row = if reacts {
                let variant = if each.mine { Variant::Secondary } else { Variant::Ghost };
                row.child(react(Button::new(SharedString::from(format!("given-{}", each.content))).variant(variant).label(line).pressed(each.mine), each.content, each.mine, cx))
            } else {
                row.child(line)
            };
        }
        if reacts {
            if !given.iter().any(|each| each.content == "+1") {
                row = row.child(react(Button::new("thumb").variant(Variant::Ghost).label("+1"), "+1", false, cx));
            }
            let offered = if shown.provider == "azure-devops" { &REACTIONS[..6] } else { &REACTIONS[..] };
            let choices = [Choice::new("", "React…")].into_iter().chain(offered.iter().map(|(content, label, _)| Choice::new(*content, *label)));
            let (this, id) = (cx.weak_entity(), id.clone());
            let choose = move |content: &SharedString, window: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |detail, cx| detail.act(ForgeAction::React { comment: id.clone(), content: content.to_string(), remove: false }, window, cx));
            };
            row = row.child(pick("react", tr("React", cx), "", choices, choose).text_size(px(12.)).line_height(px(16.)).disabled(idle));
        }
        let url = text(&shown.item, "url").to_string();
        if can(shown, "edit_comment") {
            // Only `false` says the viewer may not edit it: a host that does not tell refuses the edit itself.
            if comment["viewerCanUpdate"] != false {
                let source = text(comment, "body").to_string();
                let edit = cx.listener(move |detail, _, window, cx| {
                    let editor = Self::edit(4, source.clone(), window, cx);
                    detail.comments.insert(id.clone(), editor);
                    cx.notify();
                });
                row = row.child(Button::new("edit").variant(Variant::Ghost).size_of(Size::Sm).label(tr("Edit", cx)).disabled(idle).on_click(edit));
            }
        } else if is_web(&url) {
            let session = self.session.clone();
            row = row.child(
                Button::new("edit-on-host").variant(Variant::Ghost).size_of(Size::Sm).label(tr("Edit on the host", cx)).on_click(move |_, window, cx| data::open_link(&session, &url, window, cx)),
            );
        }
        vec![said, row.into_any_element()]
    }

    fn comment_editor(&self, id: &str, editor: &gpui_kit::Entity<gpui_kit::component::input::TextareaState>, inline: bool, cx: &mut Context<Detail>) -> AnyElement {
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

    fn threads(&self, shown: &ForgeItem, window: &mut Window, cx: &mut Context<Detail>) -> AnyElement {
        let secondary = look(cx).text_secondary;
        let busy = self.busy(cx);
        let mut rows = Vec::new();
        for thread in list(&shown.item, "threads") {
            let (id, path, resolved) = (text(thread, "id").to_string(), text(thread, "path").to_string(), thread["isResolved"] == true);
            let place = thread["line"].as_u64().filter(|line| *line > 0).map_or_else(|| path.clone(), |line| format!("{path}:{line}"));
            let end = if can(shown, "resolve") {
                let thread = id.clone();
                let press = cx.listener(move |detail, _, window, cx| {
                    detail.act(if resolved { ForgeAction::Unresolve { thread: thread.clone() } } else { ForgeAction::Resolve { thread: thread.clone() } }, window, cx)
                });
                Some(Button::new("resolve").variant(Variant::Ghost).size_of(Size::Sm).label(tr(if resolved { "Unresolve" } else { "Resolve" }, cx)).disabled(busy).on_click(press).into_any_element())
            } else {
                resolved.then(|| Badge::new("resolved", tr("Resolved", cx)).into_any_element())
            };
            let mut row = boxed(cx)
                .id(SharedString::from(id.clone()))
                .role(Role::ListItem)
                .flex()
                .flex_col()
                .gap(px(4.))
                .when(resolved, |row| row.opacity(0.6))
                .child(xs(div()).flex().items_center().gap(px(8.)).text_color(secondary).child(div().flex_1().child(place)).children(end));
            for (at, comment) in list(&thread["comments"], "nodes").iter().enumerate() {
                let said = sm(div()).child(format!("{}: {}", text(&comment["author"], "login"), text(comment, "body")));
                row = row.children(self.comment(("inline", at).into(), comment, true, said.into_any_element(), shown, window, cx));
            }
            if can(shown, "reply") {
                let of = id.clone();
                row = row.child(self.field("reply", format!("Reply on {path}"), "", "Reply", move |body| ForgeAction::Reply { thread: of.clone(), body }, window, cx));
            }
            rows.push(row);
        }
        div().id("threads").role(Role::List).aria_label(tr("Review threads", cx)).flex().flex_col().gap(px(8.)).children(rows).into_any_element()
    }

    /// Sends the review, or its text alone as a comment; what the host took leaves the draft.
    fn send_review(&mut self, verdict: Option<&'static str>, window: &mut Window, cx: &mut Context<Detail>) {
        let Some(shown) = self.shown.clone() else { return };
        let place = self.place(cx);
        let draft = place.draft(cx);
        let comments = line_comments(&draft.comments);
        let (action, sent) = match verdict.or((!comments.is_empty()).then_some("comment")) {
            // Always of the commits that are shown: a push since then is refused, not approved unseen.
            Some(verdict) => (ForgeAction::Review { verdict: verdict.into(), body: draft.text.clone(), comments, head: shown.head.clone() }, draft),
            None => (ForgeAction::Comment { body: draft.text.clone() }, ReviewDraft { comments: Vec::new(), text: draft.text }),
        };
        let then = move |outcome: &ForgeOutcome, _: &mut Window, cx: &mut App| place.sent(&sent, (!outcome.done).then_some(outcome.posted as usize), cx);
        self.act_then(action, Box::new(then), window, cx);
    }

    fn review_form(&self, _: &ForgeItem, window: &mut Window, cx: &mut Context<Detail>) -> AnyElement {
        let draft = self.place(cx).draft(cx);
        let count = line_comments(&draft.comments).len();
        let busy = self.busy(cx);
        let button = |id: &'static str, label: &'static str, verdict: Option<&'static str>, off: bool| {
            Button::new(id).variant(Variant::Secondary).label(tr(label, cx)).disabled(busy || off).on_click(cx.listener(move |detail, _, window, cx| detail.send_review(verdict, window, cx)))
        };
        let buttons = [
            button("send-comment", "Comment", None, draft.text.trim().is_empty() && count == 0),
            button("approve", "Approve", Some("approve"), false),
            button("request-changes", "Request changes", Some("request-changes"), false),
        ];
        let line = (count > 0).then(|| xs(div()).text_color(look(cx).text_secondary).child(format!("{count} draft line comment{} will be sent with the review.", if count == 1 { "" } else { "s" })));
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(Textarea::new(&self.review, tr("Review comment", cx)).labelled())
            .children(crate::ui::diff::voice::comment(&self.review, window, cx))
            .children(line)
            .child(div().flex().gap(px(8.)).children(buttons))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use ade_host::forge::ForgeEvent;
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
        let event =
            |kind: &str, author: &str, state: &str, text: &str| ForgeEvent { kind: kind.into(), author: author.into(), state: state.into(), text: text.into(), at: String::new(), id: String::new() };
        assert_eq!(event_line(&event("review", "ada", "CHANGES_REQUESTED", "Fix it")), "ada reviewed (changes requested): Fix it");
        assert_eq!(event_line(&event("merged", "", "", "")), "Merged");
        assert_eq!(event_line(&event("labeled", "ada", "", "")), "ada labeled");
    }
}
