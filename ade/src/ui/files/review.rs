//! Review comments on a file (`file-review.tsx`): the bar under it with the comments not sent yet, the dialog that writes
//! one, and the chips over a composer.

use std::rc::Rc;

use gpui_kit::base::ScrollbarAxis;
use gpui_kit::component::input as kit;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, Focusable as _, Role, SharedString, Subscription, Window, div, px};

use super::comments::{self, Anchor, Comment, Key, SCOPE};
use crate::i18n::{tr, tr_with};
use crate::look::{look, mono_family, radius, text};
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::dialog::{Dialog, Handle, Header, Initial, body};
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::kit::tabular;
use crate::ui::kit::textarea::{Textarea, TextareaState};
use crate::ui::kit::tooltip;

/// The field of the dialog that writes a comment.
struct Writing {
    field: Entity<TextareaState>,
    dialog: Option<Handle>,
    excerpt: Option<SharedString>,
    done: &'static str,
    /// Why the text cannot be saved any more.
    stale: Rc<dyn Fn(&App) -> bool>,
    save: Rc<dyn Fn(&str, &mut App)>,
    _events: [Subscription; 2],
}

impl Writing {
    fn text(&self, cx: &App) -> String {
        self.field.read(cx).value().trim().to_string()
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Writing>) {
        let text = self.text(cx);
        if text.is_empty() || (self.stale)(cx) {
            return;
        }
        (self.save)(&text, cx);
        self.close(window, cx);
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Writing>) {
        if let Some(dialog) = self.dialog.clone() {
            window.defer(cx, move |window, cx| dialog.close(window, cx));
        }
    }
}

impl Render for Writing {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Writing>) -> impl IntoElement {
        let voice = crate::ui::diff::voice::comment(&self.field, window, cx);
        let stale = (self.stale)(cx);
        let blocked = stale || self.text(cx).is_empty();
        let back = look(cx).surface_muted;
        div()
            .flex()
            .flex_col()
            .when(self.excerpt.is_some(), |column| column.gap(px(12.)))
            .children(self.excerpt.clone().map(|excerpt| {
                ScrollArea::plain("excerpt", ScrollbarAxis::Vertical)
                    .max_h(px(112.))
                    .rounded(radius::MD)
                    .bg(back)
                    .child(text(div(), 400, 12., 16.).p(px(8.)).font_family(mono_family(cx)).child(excerpt))
            }))
            .child(Textarea::new(&self.field, tr("Review comment", cx)))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .children(voice)
                    .child(Button::new("cancel").variant(Variant::Secondary).label(tr("Cancel", cx)).on_click(cx.listener(|this, _, window, cx| this.close(window, cx))))
                    .child(Button::new("save").disabled(blocked).label(tr(self.done, cx)).on_click(cx.listener(|this, _, window, cx| this.save(window, cx)))),
            )
            .children(stale.then(|| {
                let line = tr("This comment changed elsewhere. Reopen it to edit the latest version.", cx);
                div().id("stale").role(Role::Alert).aria_label(line.clone()).child(line)
            }))
    }
}

/// What a comment's dialog is for.
struct Ask {
    title: &'static str,
    about: String,
    excerpt: Option<String>,
    text: String,
    done: &'static str,
    /// mod+Enter saves too.
    quick: bool,
    stale: Rc<dyn Fn(&App) -> bool>,
    save: Rc<dyn Fn(&str, &mut App)>,
}

fn write(ask: Ask, window: &mut Window, cx: &mut App) {
    let writing = cx.new(|cx| {
        let field = cx.new(|cx| {
            let mut field = TextareaState::new(window, cx).rows(3);
            field.set_value(ask.text, window, cx);
            field
        });
        let typed = cx.subscribe_in(&field, window, move |this: &mut Writing, _, event: &kit::InputEvent, window, cx| match event {
            kit::InputEvent::Change => cx.notify(),
            kit::InputEvent::PressEnter { secondary: true, .. } if ask.quick => this.save(window, cx),
            _ => {}
        });
        let changed = comments::watch(cx);
        Writing { field, dialog: None, excerpt: ask.excerpt.map(Into::into), done: ask.done, stale: ask.stale, save: ask.save, _events: [typed, changed] }
    });
    let (view, title) = (writing.clone(), tr(ask.title, cx));
    let (name, about) = (title.clone(), SharedString::from(ask.about));
    let focus = writing.read(cx).field.focus_handle(cx);
    let dialog = Dialog::new(move |dialog, _, _| div().child(Header::new(dialog).title(title.clone()).description(about.clone())).child(body().child(view.clone())))
        .name(name)
        .initial_focus(Initial::This(focus))
        .w(px(448.))
        .open(window, cx);
    writing.update(cx, |writing, _| writing.dialog = Some(dialog));
}

/// Asks for a comment on `at`. The lines are the ones it was opened with: neither a later selection nor a change of the
/// file moves them.
pub fn add(session: &str, at: Anchor, window: &mut Window, cx: &mut App) {
    let key: Key = (session.into(), SCOPE.into());
    let ask = Ask {
        title: "Add review comment",
        about: at.label(),
        excerpt: Some(at.excerpt.clone()),
        text: String::new(),
        done: "Add comment",
        quick: true,
        stale: Rc::new(|_| false),
        save: Rc::new(move |text, cx| comments::add(key.clone(), at.clone(), false, text, cx)),
    };
    write(ask, window, cx);
}

fn edit(key: Key, comment: Comment, window: &mut Window, cx: &mut App) {
    let (stale_key, stale_comment) = (key.clone(), comment.clone());
    let ask = Ask {
        title: "Edit review comment",
        about: comment.at.label(),
        excerpt: None,
        text: comment.text.clone(),
        done: "Save comment",
        quick: false,
        stale: Rc::new(move |cx| !comments::read(&stale_key, cx).contains(&stale_comment)),
        save: Rc::new(move |text, cx| {
            comments::edit(&key, &comment, text, cx);
        }),
    };
    write(ask, window, cx);
}

/// The bar under a file: its comments, what `children` adds, "Comment" for what `selection` gives, and the sending of all
/// comments of the session. The view that shows it calls `comments::watch`.
pub fn bar(session: &str, path: &str, label: &'static str, children: Option<AnyElement>, selection: impl Fn(&App) -> Option<Anchor> + 'static, cx: &App) -> AnyElement {
    let key: Key = (session.into(), SCOPE.into());
    let all = comments::read(&key, cx);
    let problem = comments::problem(&key, cx);
    let look = look(cx);
    let rows = all.iter().filter(|comment| comment.at.path == path).map(|comment| {
        let (key, own, label) = (key.clone(), comment.clone(), comment.at.label());
        let words = SharedString::from(format!("{label} {}", comment.text));
        let words = gpui_kit::StyledText::new(words).with_highlights([(0..label.len(), look.text_secondary.into())]);
        div()
            .flex()
            .items_start()
            .gap(px(4.))
            .child(div().flex_1().min_w_0().py(px(4.)).child(words))
            .child(
                Button::new(("delete", comment.id as usize))
                    .size_of(Size::Sm)
                    .variant(Variant::Ghost)
                    .name(format!("{} {label}", tr("Delete comment on", cx)))
                    .icon("close", 14.)
                    .on_click(move |_, _, cx| comments::remove(&key, &own, cx)),
            )
    });
    let rows: Vec<_> = rows.collect();
    let send = (!all.is_empty()).then(|| {
        let line = match all.len() {
            _ if problem.is_some() => tr("Retry send", cx),
            1 => tr("Send 1 comment", cx),
            count => tr_with("Send {count} comments", &[("count", &count.to_string())], cx),
        };
        let key = key.clone();
        Button::new("send").size_of(Size::Sm).disabled(comments::busy(&key, cx)).label(line).on_click(move |_, _, cx| comments::send(key.clone(), cx))
    });
    let session = session.to_string();
    let label = tr(label, cx);
    text(div(), 400, 12., 16.)
        .id("review")
        .flex_none()
        .border_t_1()
        .border_color(look.border_subtle)
        .bg(look.surface)
        .px(px(8.))
        .py(px(4.))
        .children((!rows.is_empty()).then(|| ScrollArea::plain("drafts", ScrollbarAxis::Vertical).name(tr("Draft review comments", cx)).max_h(px(96.)).children(rows)))
        .children(problem.map(|error| {
            let line = tr_with("Could not send comments ({error}). Your draft comments were preserved.", &[("error", &error)], cx);
            div().id("review-problem").role(Role::Alert).aria_label(line.clone()).text_color(look.danger).child(line)
        }))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(4.))
                .children(children)
                .child(
                    Button::new("comment").size_of(Size::Sm).variant(Variant::Ghost).ml_auto().name(label.clone()).tooltip(label).icon("plus", 14.).child(tr("Comment", cx)).on_click(move |_, window, cx| {
                        if let Some(at) = selection(cx) {
                            add(&session, at, window, cx);
                        }
                    }),
                )
                .children(send),
        )
        .into_any_element()
}

/// The steps through the blocks of a rendered Markdown file, left in its bar.
pub fn blocks(at: &Anchor, current: usize, count: usize, go: impl Fn(usize, &mut Window, &mut App) + 'static, cx: &App) -> AnyElement {
    let go = Rc::new(go);
    let step = |id: &'static str, glyph: &'static str, name: &'static str, off: bool, to: usize| {
        let go = go.clone();
        Button::new(id).size_of(Size::Sm).variant(Variant::Ghost).name(tr(name, cx)).disabled(off).icon(glyph, 14.).on_click(move |_, window, cx| go(to, window, cx))
    };
    let line = if at.start == at.end {
        tr_with("Line {line}", &[("line", &at.start.to_string())], cx)
    } else {
        tr_with("Lines {start}–{end}", &[("start", &at.start.to_string()), ("end", &at.end.to_string())], cx)
    };
    let previous = step("previous-block", "chevron-up", "Previous Markdown block", current == 0, current.saturating_sub(1));
    let next = step("next-block", "chevron-down", "Next Markdown block", current + 1 >= count, current + 1);
    div()
        .flex()
        .items_center()
        .gap(px(4.))
        .child(previous)
        .child(div().font_features(tabular()).text_color(look(cx).text_secondary).child(line))
        .child(next)
        .into_any_element()
}

/// The comments of a session over its composer (`ReviewChips`), each scope of its changes with a button that sends it.
pub struct Chips {
    session: String,
    _changed: Subscription,
}

impl Chips {
    pub fn new(session: String, cx: &mut Context<Chips>) -> Chips {
        Chips { session, _changed: comments::watch(cx) }
    }
}

impl Render for Chips {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Chips>) -> impl IntoElement {
        let scopes = comments::scopes(&self.session, cx);
        if scopes.is_empty() {
            return div().into_any_element();
        }
        ScrollArea::plain("pending-comments", ScrollbarAxis::Vertical)
            .name(tr("Pending review comments", cx))
            .max_h(px(128.))
            .child(div().flex().flex_col().gap(px(4.)).p(px(4.)).children(scopes.into_iter().enumerate().map(|(index, key)| group(index, key, cx))))
            .into_any_element()
    }
}

fn group(index: usize, key: Key, cx: &App) -> impl IntoElement + use<> {
    let look = look(cx);
    let (back, over) = (look.surface_muted, look.surface);
    let chips: Vec<_> = comments::read(&key, cx)
        .into_iter()
        .map(|comment| {
            let label = comment.label();
            let (open, gone, own) = (key.clone(), key.clone(), comment.clone());
            let words = div()
                .id("edit")
                .role(Role::Button)
                .aria_label(format!("{} {label}", tr("Edit review", cx)))
                .tab_index(0)
                .max_w(px(256.))
                .truncate()
                .py(px(4.))
                .child(format!("{label} · {}", comment.text))
                .on_click({
                    let comment = comment.clone();
                    move |_, window, cx| edit(open.clone(), comment.clone(), window, cx)
                });
            div()
                .id(("chip", comment.id as usize))
                .flex()
                .max_w_full()
                .items_center()
                .gap(px(4.))
                .rounded(px(4.))
                .bg(back)
                .px(px(4.))
                .child(tooltip::tip(words, SharedString::from(comment.text.clone())))
                .child(
                    div()
                        .id("remove")
                        .role(Role::Button)
                        .aria_label(format!("{} {label}", tr("Remove review", cx)))
                        .tab_index(0)
                        .flex_none()
                        .rounded(px(4.))
                        .p(px(4.))
                        .hover(move |style| style.bg(over))
                        .child(icon("close", 12.))
                        .on_click(move |_, _, cx| comments::remove(&gone, &own, cx)),
                )
        })
        .collect();
    let (busy, problem) = (comments::busy(&key, cx), comments::problem(&key, cx));
    text(div(), 400, 12., 16.)
        .id(("scope", index))
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(4.))
        .children(chips)
        .child(Button::new("send-review").size_of(Size::Sm).disabled(busy).label(tr("Send review", cx)).on_click(move |_, _, cx| comments::send(key.clone(), cx)))
        .children(problem.map(|error| div().id("problem").role(Role::Alert).aria_label(error.clone()).child(error)))
}
