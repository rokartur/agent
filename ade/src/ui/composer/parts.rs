//! What stands around the message field and has no state of its own: the add menu, the gauge of the agent's context, the
//! plan of the running turn, the row of a composer at rest, and the notes over the field.

use std::rc::Rc;

use ade_core::event::PlanEntry;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Div, ElementId, FocusHandle, Role, SharedString, Window, deferred, div, px, relative};

use super::actions::{gauge, share_of_window};
use super::attachments::Attachment;
use super::chips::prompt_text;
use super::mentions::Known;
use crate::i18n::{tr, tr_with};
use crate::look::{duration, fade, look, page, radius, text};
use crate::ui::desktop::capture::{Mode, record_title};
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::menu::{Align, Item, Menu, Side};
use crate::ui::kit::popover::{self, Popover};
use crate::ui::kit::{motion, tabular};

pub type Act = Rc<dyn Fn(&mut Window, &mut App)>;

/// What the add menu does.
#[derive(Clone, Debug, PartialEq)]
pub enum Add {
    Files,
    Folder,
    Capture(Mode),
    Record,
    Audio,
    Annotate,
    /// Writes the mention of an attached file at the caret.
    Mention(String),
}

/// The round plus with the menu of everything that can go into a message.
pub fn add_menu(pictures: &[Attachment], mentions: Vec<(SharedString, String)>, audio: bool, disabled: bool, field: &FocusHandle, act: Rc<dyn Fn(Add, &mut Window, &mut App)>, cx: &App) -> AnyElement {
    let look = look(cx);
    let foreground = fade(look.foreground, 0.8);
    // The pointer that opened the menu rests on the button, whose ground stays under the menu.
    let ground = if look.dark { fade(look.surface_muted, 0.5) } else { look.surface_muted };
    let name = tr("Add files and more", cx);
    let tip = name.clone();
    let picture = !pictures.is_empty();
    // The message field has rows of its own, unlike those of the kit's other menus.
    let (corner, clip, line) = (gpui_kit::Pixels::from(radius::PANEL) - px(6.), look.text_secondary, look.border);
    Menu::new("add")
        .slides()
        .side(Side::Top)
        .align(Align::Start)
        .offset(8.)
        .disabled(disabled)
        .return_focus(field)
        .trigger(move |trigger| {
            Button::new("add-trigger")
                .data("chooser", "Add photos and files")
                .track_focus(&trigger.focus)
                .variant(Variant::Ghost)
                .name(name)
                .tooltip(tip)
                .disabled(disabled)
                .size(page::px(32.))
                .min_h_0()
                .p_0()
                .rounded(page::px(9.))
                .text_color(foreground)
                .when(trigger.open, |button| button.bg(ground))
                .icon("plus", page::length(16.))
        })
        .content(move |items, _, cx| {
            let item = |label: SharedString, what: Add| {
                let act = act.clone();
                Item::new(label).gap(px(10.)).pr(px(10.)).rounded(corner).on_select(move |window, cx| act(what.clone(), window, cx))
            };
            let phones = ade_host::features::phones();
            let mut items = items
                .item(item(tr("Add photos and files", cx), Add::Files).leading(icon("paperclip", 16.).text_color(clip)))
                .other(div().flex_none().mx(px(-4.)).my(px(4.)).h(px(1.)).bg(line))
                .item(item(tr("Folder…", cx), Add::Folder));
            // Only macOS gives the pictures of other windows.
            let mac = cfg!(target_os = "macos");
            if mac {
                items = items.item(item(tr("Attach a window snapshot", cx), Add::Capture(Mode::Window)));
            }
            if phones {
                items = items.item(item(tr("Capture a device screen", cx), Add::Capture(Mode::Device)));
            }
            if mac || phones {
                items = items.item(item(tr(record_title(phones), cx), Add::Record));
            }
            if audio {
                items = items.item(item(tr("Record audio", cx), Add::Audio));
            }
            items = items.item(item(tr("Annotate an image", cx), Add::Annotate).disabled(!picture).opacity(if picture { 1. } else { 0.45 }));
            items.items(mentions.iter().map(|(file, mention)| item(tr_with("Mention {file}", &[("file", file)], cx), Add::Mention(mention.clone()))))
        })
        .into_any_element()
}

/// `999`, `1.2k`, `120k`, `1.2M`.
pub fn format_tokens(tokens: u64) -> String {
    let short = |value: f64| {
        let text = format!("{value:.1}");
        text.strip_suffix(".0").map(str::to_string).unwrap_or(text)
    };
    match tokens {
        0..1_000 => tokens.to_string(),
        1_000..100_000 => format!("{}k", short(tokens as f64 / 1e3)),
        100_000..1_000_000 => format!("{}k", (tokens as f64 / 1e3).round()),
        _ => format!("{}M", short(tokens as f64 / 1e6)),
    }
}

/// `$0.00`, `<$0.0001`, `$0.0042`, `$1,234.50`.
pub fn format_cost(value: f64) -> String {
    if !value.is_finite() || value <= 0. {
        return "$0.00".into();
    }
    if value < 0.0001 {
        return "<$0.0001".into();
    }
    if value < 0.01 {
        return format!("${value:.4}");
    }
    let cents = (value * 100.).round() as u64;
    format!("${}.{:02}", super::limits::grouped((cents / 100) as usize), cents % 100)
}

/// The gauge of the agent's context window, with its numbers once the pointer rests on it.
pub fn context_usage((used, limit): (u64, u64), cost: Option<f64>, cx: &App) -> AnyElement {
    let ratio = if limit > 0 { used as f64 / limit as f64 } else { 0. };
    let percent = (ratio * 100.).round().min(100.) as u32;
    let name = tr_with("{percent}% of context used", &[("percent", &percent)], cx);
    let round = gauge(ratio, cx);
    Popover::new("context-usage")
        .side(popover::Side::Top)
        .align(popover::Align::End)
        .offset(8.)
        .hovers()
        .name(tr("Context window", cx))
        .w(px(320.))
        .p(px(12.))
        .trigger(move |trigger| Button::new("gauge").track_focus(&trigger.focus).variant(Variant::Ghost).name(name).size(px(24.)).min_h_0().p_0().rounded_full().child(round))
        .content(move |_, _, cx| {
            let look = look(cx);
            let (muted, line) = (look.text_muted, look.border);
            let fill = if ratio >= 0.95 {
                look.danger
            } else if ratio >= 0.8 {
                look.warning
            } else {
                look.series_1
            };
            let share = ratio.clamp(0., 1.) as f32;
            // The gap is the used part's: 2 px of it are left out before the rest begins.
            let bar = div()
                .flex()
                .h(px(6.))
                .w_full()
                .overflow_hidden()
                .rounded_full()
                .child(div().w(relative(share)).flex_none().pr(px(2.)).child(div().size_full().bg(fill)))
                .child(div().flex_1().h_full().bg(look.surface_muted));
            let row = || div().flex().items_baseline().justify_between().gap(px(12.)).font_features(tabular());
            let left = limit.saturating_sub(used);
            text(div(), 400, 14., 20.)
                .id("usage")
                .data("slot", "prompt-input-context")
                .flex()
                .flex_col()
                .gap(px(8.))
                .p(px(2.))
                .child(row().text_color(muted).child(tr("Context window", cx)).child(format!("{} / {}", format_tokens(used), format_tokens(limit))))
                .child(bar)
                .child(text(row(), 400, 12., 16.).text_color(muted).child(tr_with("{percent}% used", &[("percent", &percent)], cx)).child(tr_with(
                    "{tokens} left",
                    &[("tokens", &format_tokens(left))],
                    cx,
                )))
                .children(cost.map(|cost| {
                    row()
                        .border_t_1()
                        .border_color(line)
                        .pt(px(8.))
                        .child(div().text_color(muted).child(tr("Cost", cx)))
                        .child(div().font_weight(gpui_kit::FontWeight::MEDIUM).child(format_cost(cost)))
                }))
        })
        .into_any_element()
}

/// The plan of a served session's turn, folded to where it is (`ComposerTodos`).
pub fn todos(entries: &[PlanEntry], open: bool, toggle: Act, window: &Window, cx: &App) -> Option<AnyElement> {
    if entries.is_empty() {
        return None;
    }
    let done = entries.iter().filter(|entry| entry.status == "completed").count();
    let next = entries.iter().find(|entry| entry.status == "in_progress").or_else(|| entries.iter().find(|entry| entry.status != "completed"));
    let look = look(cx);
    let over = look.surface_muted;
    let summary = div()
        .id("todos")
        .data("tag", "summary")
        .role(Role::Button)
        .tab_index(0)
        .aria_expanded(open)
        .flex()
        .items_center()
        .gap(px(4.))
        .rounded(px(4.))
        .px(px(8.))
        .py(px(4.))
        .cursor_pointer()
        .hover(move |style| style.bg(over))
        .on_click(move |_, window, cx| toggle(window, cx))
        .child(div().flex_none().child(icon(if open { "chevron-down" } else { "chevron-right" }, 12.)))
        .child(div().flex_none().font_weight(gpui_kit::FontWeight::MEDIUM).font_features(tabular()).child(format!("{} {done}/{}", tr("Tasks", cx), entries.len())))
        .children(next.map(|entry| div().min_w_0().ml(px(8.)).truncate().child(entry.content.clone())));
    let list = open.then(|| {
        let rows = entries.iter().enumerate().map(|(at, entry)| {
            let glyph = match entry.status.as_str() {
                "completed" => "circle-check",
                "in_progress" => "loader-circle",
                _ => "square",
            };
            div()
                .id(("todo", at))
                .role(Role::ListItem)
                .aria_label(SharedString::from(format!("{} {}", entry.status, entry.content)))
                .flex()
                .items_start()
                .gap(px(8.))
                .py(px(4.))
                .child(div().flex_none().pt(px(2.)).child(icon(glyph, 16.)))
                .child(div().min_w_0().child(entry.content.clone()))
        });
        div().id("todo-list").role(Role::List).max_h(share_of_window(0.2, 144., window)).overflow_y_scroll().px(px(8.)).children(rows)
    });
    Some(
        crate::look::page::text(div(), 400, 13., 20.)
            .id("tasks")
            .data("slot", "composer-todos")
            .mx(px(12.))
            .mb(px(4.))
            .text_color(look.text_secondary)
            .child(summary)
            .children(list)
            .into_any_element(),
    )
}

/// The composer at rest in a narrow view: one row that shows the draft and opens the composer (`CollapsedComposer`).
pub fn collapsed(draft: &str, placeholder: SharedString, known: &Known, action: Vec<AnyElement>, expand: Act, cx: &App) -> AnyElement {
    let empty = draft.trim().is_empty();
    let words = div()
        .id("expand")
        .role(Role::Button)
        .tab_index(0)
        .aria_label(tr("Expand composer", cx))
        .flex()
        .flex_1()
        .min_w_0()
        .h(px(20.))
        .overflow_hidden()
        .cursor_text()
        // The click opens the composer and puts the caret in it; the focus here first would be lost again.
        .on_mouse_down(gpui_kit::MouseButton::Left, |_, window, _| window.prevent_default())
        .on_click(move |_, window, cx| expand(window, cx));
    let words = if empty { words.text_color(look(cx).text_muted).child(div().min_w_0().truncate().child(placeholder)) } else { words.whitespace_nowrap().children(prompt_text(draft, known, None)) };
    text(div(), 400, 14., 20.).flex().w_full().min_w_0().min_h(px(40.)).items_center().gap(px(8.)).py(px(4.)).pr(px(4.)).pl(px(12.)).child(words).children(action).into_any_element()
}

/// A sentence with what can be done about it, over the field.
pub fn offer(id: &'static str, words: SharedString, danger: bool, buttons: Vec<Button>, cx: &App) -> AnyElement {
    let words = div().flex_1().min_w_0().when(danger, |words| words.text_color(look(cx).danger)).child(words);
    text(div(), 400, 14., 20.).id(id).role(if danger { Role::Alert } else { Role::Status }).flex().flex_wrap().items_center().gap(px(8.)).child(words).children(buttons).into_any_element()
}

pub fn small(id: impl Into<ElementId>, label: SharedString, variant: Variant, act: impl Fn(&mut Window, &mut App) + 'static) -> Button {
    Button::new(id).size_of(Size::Sm).variant(variant).label(label).on_click(move |_, window, cx| act(window, cx))
}

/// A word button of the send row, as "Open provider settings".
pub fn setting(id: &'static str, glyph: &str, label: SharedString, act: impl Fn(&mut Window, &mut App) + 'static, cx: &App) -> AnyElement {
    let look = look(cx);
    let over = look.surface_muted;
    page::text(div(), 500, 14., 20.)
        .id(id)
        .role(Role::Button)
        .tab_index(0)
        .flex()
        .flex_none()
        .h(page::px(28.))
        .items_center()
        .justify_center()
        .gap(page::px(4.))
        .px(page::px(8.))
        .rounded(page::px(6.))
        .text_color(fade(look.foreground, 0.8))
        .cursor_pointer()
        .hover(move |style| style.bg(over))
        .on_click(move |_, window, cx| act(window, cx))
        .child(div().text_color(look.text_muted).child(icon(glyph, 16.)))
        .child(label)
        .into_any_element()
}

/// Lies over the message field while files of the system are over the window. It is higher than a field of one line, which
/// cuts it off.
pub fn drop_hint(window: &mut Window, cx: &mut App) -> AnyElement {
    let shown = motion::along(motion::entering("drop-shown", false, duration::STANDARD, window, cx), duration::STANDARD, motion::STANDARD);
    let look = look(cx);
    let card = text(div(), 400, 14., 20.)
        .flex()
        .flex_none()
        .flex_col()
        .items_center()
        .gap(px(8.))
        .rounded(radius::SURFACE)
        .border_2()
        .border_dashed()
        .border_color(look.border_strong)
        .px(px(40.))
        .py(px(32.))
        .text_color(look.text_muted)
        .child(div().text_color(look.foreground).child(icon("paperclip", 24.)))
        .child(tr("Drop files to attach", cx));
    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .overflow_hidden()
        .rounded(px(15.))
        .bg(fade(look.background, 0.8))
        .backdrop_blur(px(8.), 1.)
        .opacity(shown)
        .child(card)
        .into_any_element()
}

/// The height of the tray: its padding, a row of 24 and the line under it.
pub const TRAY: f32 = 23. + 24. + 5. + 1.;

/// The surface of the tray, drawn before the form that covers its top. Over the form it would show through it.
pub fn tray_ground(height: f32, cx: &App) -> Div {
    let look = look(cx);
    div().absolute().bottom_0().left_0().right_0().h(page::px(height)).border_1().border_t_0().border_color(look.composer_outline).rounded_b(page::px(16.)).bg(crate::look::mix_srgb(
        look.background,
        0.95,
        look.foreground,
    ))
}

/// The row under the field: it reaches under the field's rounded corners.
pub fn tray(height: f32) -> Div {
    div().flex().flex_none().items_center().gap(page::px(8.)).min_w_0().mt(page::px(-26.)).h(page::px(height)).pt(page::px(23.)).pr(page::px(9.)).pb(page::px(6.)).pl(page::px(8.))
}

/// Draws `element` over everything of the window.
pub fn above(element: impl IntoElement) -> AnyElement {
    deferred(element).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_as_short_as_in_the_web() {
        assert_eq!([999, 1_000, 1_234, 99_950, 123_456, 1_200_000].map(format_tokens), ["999", "1k", "1.2k", "100k", "123k", "1.2M"]);
        assert_eq!([0., 0.00001, 0.0042, 0.5, 1234.5].map(format_cost), ["$0.00", "<$0.0001", "$0.0042", "$0.50", "$1,234.50"]);
    }
}
