//! What a prompt names, drawn as chips: the rows over the message field, the collapsed composer's preview and a sent
//! prompt in the thread (`composer-chips.tsx`, `composer-citation-chips.tsx`, `terminal-context.tsx`), after T3 Code's
//! `ContextChip.tsx` and `AssistantCitationChip.tsx` at 3f4e5a2. Copyright (c) 2026 T3 Tools Inc. MIT license in
//! ade/web/public/licenses/t3-code-MIT.txt.

use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

use gpui_kit::base::ElementExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Bounds, Div, ElementId, Pixels, Role, SharedString, Stateful, Window, div, px};

use super::citations::{Quote, quote_blocks};
use super::limits;
use super::mentions::{Chip, ChipKind, Known, chip_of, chips_of};
use super::tokens::{Part, prompt_parts};
use crate::i18n::{tr, tr_with};
use crate::look::{look, radius, text};
use crate::ui::icons::icon;
use crate::ui::kit::tooltip::tip;
use crate::ui::kit::{focus_ring, focus_visible, part};

pub type Act<T> = Rc<dyn Fn(&T, &mut Window, &mut App)>;

/// A draft longer than this shows no chips, as it shows no styles.
const LIMIT: usize = 20_000;

impl ChipKind {
    pub fn icon(self) -> &'static str {
        match self {
            ChipKind::Project => "folder",
            ChipKind::File => "file",
            ChipKind::Thread => "inbox",
            ChipKind::PullRequest => "git-pull-request",
            ChipKind::Skill => "book-open",
            ChipKind::Model => "bot",
            ChipKind::Environment => "hard-drive",
        }
    }

    fn name(self) -> &'static str {
        match self {
            ChipKind::Project => "project",
            ChipKind::File => "file",
            ChipKind::Thread => "session",
            ChipKind::PullRequest => "pull request",
            ChipKind::Skill => "skill",
            ChipKind::Model => "model",
            ChipKind::Environment => "machine",
        }
    }
}

fn shell(id: impl Into<ElementId>, most: f32, cx: &App) -> Stateful<Div> {
    let look = look(cx);
    text(div(), 400, 12., 16.)
        .id(id)
        .flex()
        .flex_none()
        .h(px(24.))
        .min_w_0()
        .max_w(px(most))
        .items_center()
        .gap(px(4.))
        .rounded_full()
        .border_1()
        .border_color(look.border)
        .px(px(8.))
        .text_color(look.text_secondary)
}

/// The words of a chip; a button when they lead somewhere.
fn face(chip: &ElementId, children: Vec<AnyElement>, open: Option<(SharedString, Rc<dyn Fn(&mut Window, &mut App)>)>, window: &mut Window, cx: &mut App) -> AnyElement {
    let face = div().flex().min_w_0().items_center().gap(px(4.)).children(children);
    let Some((name, open)) = open else { return face.into_any_element() };
    let focus = window.use_keyed_state(part(chip, "face"), cx, |_, cx| cx.focus_handle()).read(cx).clone();
    let ring = focus_visible(&focus, window).then(|| focus_ring(radius::SM, 0., 1., cx));
    let foreground = look(cx).foreground;
    face.id("open")
        .relative()
        .role(Role::Button)
        .aria_label(name)
        .track_focus(&focus.tab_stop(true))
        .cursor_pointer()
        .hover(move |style| style.text_color(foreground))
        .on_click(move |_, window, cx| open(window, cx))
        .children(ring)
        .into_any_element()
}

/// A small round button in a chip; the last one stands closer to the edge.
fn tool(
    chip: &ElementId,
    id: &'static str,
    glyph: &'static str,
    name: SharedString,
    title: Option<SharedString>,
    last: bool,
    act: Rc<dyn Fn(&mut Window, &mut App)>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let id = part(chip, id);
    let focus = window.use_keyed_state(id.clone(), cx, |_, cx| cx.focus_handle()).read(cx).clone();
    let ring = focus_visible(&focus, window).then(|| focus_ring(px(8.), 0., 1., cx));
    let look = look(cx);
    let (back, foreground) = (look.surface_muted, look.foreground);
    let button = div()
        .id(id)
        .relative()
        .flex()
        .flex_none()
        .size(px(16.))
        .when(last, |button| button.mr(px(-4.)))
        .items_center()
        .justify_center()
        .rounded_full()
        .role(Role::Button)
        .aria_label(name)
        .track_focus(&focus.tab_stop(true))
        .cursor_pointer()
        .hover(move |style| style.bg(back).text_color(foreground))
        .on_click(move |_, window, cx| act(window, cx))
        .child(icon(glyph, 12.))
        .children(ring);
    match title {
        Some(title) => tip(button, title).into_any_element(),
        None => button.into_any_element(),
    }
}

/// One mention.
#[derive(IntoElement)]
pub struct MentionChip {
    id: ElementId,
    chip: Chip,
    open: Option<Act<Chip>>,
    remove: Option<Act<Chip>>,
}

impl MentionChip {
    pub fn new(id: impl Into<ElementId>, chip: Chip) -> MentionChip {
        MentionChip { id: id.into(), chip, open: None, remove: None }
    }

    /// Opens what the chip names. Without it, and for a session the window cannot find, the chip is not a button.
    pub fn on_open(mut self, open: Option<Act<Chip>>) -> MentionChip {
        self.open = open;
        self
    }

    /// Takes the mention out of the draft.
    pub fn on_remove(mut self, remove: Option<Act<Chip>>) -> MentionChip {
        self.remove = remove;
        self
    }
}

impl RenderOnce for MentionChip {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let chip = Rc::new(self.chip);
        let kind = chip.kind;
        let label = SharedString::from(chip.label.clone());
        let named = |what: &str, cx: &App| tr_with(what, &[("kind", &tr(kind.name(), cx)), ("label", &label)], cx);
        let open = self.open.filter(|_| !chip.unavailable).map(|open| {
            let chip = chip.clone();
            let act: Rc<dyn Fn(&mut Window, &mut App)> = Rc::new(move |window, cx| open(&chip, window, cx));
            (named("Open {kind} {label}", cx), act)
        });
        let face = face(&self.id, vec![div().flex_none().child(icon(kind.icon(), 14.)).into_any_element(), div().min_w_0().truncate().child(label.clone()).into_any_element()], open, window, cx);
        let remove = self.remove.map(|remove| {
            let chip = chip.clone();
            tool(&self.id, "remove", "close", named("Remove {kind} {label}", cx), None, true, Rc::new(move |window, cx| remove(&chip, window, cx)), window, cx)
        });
        let title = if chip.unavailable { Some(tr("This session is not in this window", cx)) } else { chip.title.clone().map(SharedString::from) };
        let shell = shell(self.id, 224., cx).when(chip.unavailable, |shell| shell.opacity(0.6).border_dashed()).child(face).children(remove);
        match title {
            Some(title) => tip(shell, title).into_any_element(),
            None => shell.into_any_element(),
        }
    }
}

fn row(id: &'static str, name: SharedString, chips: Vec<AnyElement>) -> AnyElement {
    div().id(id).role(Role::List).aria_label(name).flex().w_full().min_w_0().flex_wrap().gap(px(4.)).px(px(4.)).pb(px(4.)).children(chips).into_any_element()
}

/// The chips of the draft, over the field: each mention once, in the order it is written.
pub fn mentions_row(draft: &str, known: &Known, open: Act<Chip>, remove: Act<Chip>, cx: &App) -> Option<AnyElement> {
    if limits::units(draft) > LIMIT {
        return None;
    }
    let chips = chips_of(&prompt_parts(draft, known.projects.as_ref()), known);
    if chips.is_empty() {
        return None;
    }
    let chips = chips.into_iter().enumerate().map(|(at, chip)| {
        let opens = match chip.kind {
            ChipKind::File => !chip.value.starts_with("attachment:"),
            ChipKind::Thread | ChipKind::Project | ChipKind::Model | ChipKind::Environment => true,
            ChipKind::Skill | ChipKind::PullRequest => false,
        };
        MentionChip::new(("mention", at), chip).on_open(opens.then(|| open.clone())).on_remove(Some(remove.clone())).into_any_element()
    });
    Some(row("mentions", tr("Mentions", cx), chips.collect()))
}

/// A prompt as its text with the mentions drawn as chips, for a sent message and for the collapsed composer. Code is
/// never a chip, and a session the window does not list is drawn as unavailable. The words flow in the caller's row,
/// which wraps.
pub fn prompt_text(prompt: &str, known: &Known, open: Option<Act<Chip>>) -> Vec<AnyElement> {
    let mut found = Vec::new();
    for (at, part) in prompt_parts(prompt, known.projects.as_ref()).into_iter().enumerate() {
        let written = match part {
            Part::Text(written) => written,
            Part::Mention { kind, text, value } => match chip_of(kind, &text, &value, known) {
                Some(chip) => {
                    found.push(MentionChip::new(("mention", at), chip).on_open(open.clone()).into_any_element());
                    continue;
                }
                None => text,
            },
        };
        // The line ends where it has no more room: the last text gives way first.
        found.push(div().min_w_0().flex_shrink(1000_f32.powi(at.min(9) as i32)).truncate().child(SharedString::from(written)).into_any_element());
    }
    found
}

/// What the chips of the quotes do.
#[derive(Clone)]
pub struct QuoteActs {
    /// Shows the quoted text where it was said.
    pub open: Act<Quote>,
    /// Opens the comment on the quote beside its chip, which is at these bounds of the window.
    pub comment: Rc<dyn Fn(&Quote, Bounds<Pixels>, &mut Window, &mut App)>,
    /// Takes the quote out of the draft.
    pub remove: Act<Quote>,
}

#[derive(IntoElement)]
struct CitationChip {
    quote: Quote,
    opens: bool,
    acts: QuoteActs,
}

impl RenderOnce for CitationChip {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let quote = Rc::new(self.quote);
        let id = ElementId::from(("quote", quote.range.start));
        let reply = quote.source.reply;
        let label = SharedString::from(quote.label.clone());
        let doing = |act: &Act<Quote>| -> Rc<dyn Fn(&mut Window, &mut App)> {
            let (act, quote) = (act.clone(), quote.clone());
            Rc::new(move |window, cx| act(&quote, window, cx))
        };
        let named = |what: &str, cx: &App| tr_with(what, &[("label", &label)], cx);
        // The same glyphs as "Cite" and "Reply to this response" in the thread.
        let mut words = vec![div().flex_none().child(icon(if reply { "message-circle" } else { "quote" }, 14.)).into_any_element()];
        if reply {
            words.push(div().flex_none().text_color(look(cx).text_muted).child(tr("Replying to", cx)).into_any_element());
        }
        words.push(div().min_w_0().truncate().child(label.clone()).into_any_element());
        let open = self.opens.then(|| (named(if reply { "Go to the response this replies to: {label}" } else { "View cited assistant text: {label}" }, cx), doing(&self.acts.open)));
        let face = face(&id, words, open, window, cx);
        // A reply is answered by the message itself: only a citation takes a comment.
        let at = window.use_keyed_state(part(&id, "at"), cx, |_, _| Rc::<Cell<Bounds<Pixels>>>::default()).read(cx).clone();
        let comment = (!reply).then(|| {
            let (act, quote_of, at) = (self.acts.comment.clone(), quote.clone(), at.clone());
            let edit = Rc::new(move |window: &mut Window, cx: &mut App| act(&quote_of, at.get(), window, cx));
            let what = if quote.commented { "Edit citation comment" } else { "Add comment to citation" };
            let title = tr(what, cx);
            tool(&id, "comment", "pencil", format!("{title}: {label}").into(), Some(title), false, edit, window, cx)
        });
        let (name, title) = if reply { (tr("Cancel reply", cx), tr("Cancel reply", cx)) } else { (named("Remove citation: {label}", cx), tr("Remove citation", cx)) };
        let remove = tool(&id, "remove", "close", name, Some(title), true, doing(&self.acts.remove), window, cx);
        shell(id, 288., cx).data("chip", "citation").when(reply, |chip| chip.data("reply", "")).child(face).children(comment).child(remove).on_prepaint(move |bounds, _, _| at.set(bounds))
    }
}

/// The quotes of the draft whose source the window knows, over the field, in the order they are written.
pub fn citations_row(quotes: Vec<Quote>, can_open: impl Fn(&Quote) -> bool, acts: &QuoteActs, cx: &App) -> Option<AnyElement> {
    if quotes.is_empty() {
        return None;
    }
    let chips = quotes.into_iter().map(|quote| CitationChip { opens: can_open(&quote), quote, acts: acts.clone() }.into_any_element());
    Some(row("citations", tr("Quotes", cx), chips.collect()))
}

/// "Terminal output (lines 3–8)" of a quote that `terminal_quote` made.
fn terminal_label(quote: &str) -> Option<&str> {
    let label = quote.strip_prefix("> ")?.split_once(":\n")?.0;
    let lines = label.strip_prefix("Terminal output (line")?.strip_suffix(')')?;
    let lines = lines.strip_prefix('s').unwrap_or(lines).strip_prefix(' ')?;
    let (first, last) = lines.split_once('–').unwrap_or((lines, "0"));
    let number = |digits: &str| !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit());
    (number(first) && number(last)).then_some(label)
}

pub fn terminal_row(draft: &str, remove: Act<Range<usize>>, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    if !draft.contains("> Terminal output (") {
        return None;
    }
    let mut chips = Vec::new();
    for block in quote_blocks(draft) {
        let Some(label) = terminal_label(&draft[block.clone()]) else { continue };
        let label = SharedString::from(label.to_string());
        let (remove, at) = (remove.clone(), block.start);
        let name = tr_with("Remove {label}", &[("label", &label)], cx);
        let close = tool(&ElementId::from(("terminal", at)), "remove", "close", name, None, true, Rc::new(move |window, cx| remove(&block, window, cx)), window, cx);
        chips.push(
            shell(("terminal", at), 288., cx)
                .data("chip", "terminal")
                .child(div().flex_none().child(icon("square-terminal", 14.)))
                .child(div().min_w_0().truncate().child(label))
                .child(close)
                .into_any_element(),
        );
    }
    (!chips.is_empty()).then(|| row("terminals", tr("Terminal output", cx), chips))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::terminal::context::{Selected, quote};

    #[test]
    fn a_terminal_quote_is_known_again() {
        let quoted = quote(&Selected { text: "$ ls\n\n/help".into(), first: 3, last: 5 });
        assert_eq!(quote_blocks(&quoted).len(), 1);
        assert_eq!(terminal_label(&quoted), Some("Terminal output (lines 3–5)"));
        assert_eq!(terminal_label(&quote(&Selected { text: "ok".into(), first: 7, last: 7 })), Some("Terminal output (line 7)"));
        assert_eq!(terminal_label("> Terminal output (of today):\n> x"), None);
        assert_eq!(terminal_label("> Something else:\n> x"), None);
    }
}
