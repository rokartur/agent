//! What a call left for the user, as a card under the calls: a page the agent sent (`page-view-card.tsx`), a session it
//! started on a linked computer (`linked-hosts-call-card.tsx`), a Home Screen widget it set (`widgets-card.tsx`).

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Role, Stateful, div, px};

use super::calls::{self, LinkedSession, Page, Widget};
use super::prose::plain;
use super::rows::Call;
use super::transcript::{Act, Transcript};
use crate::look::{look, mono_family, radius, text};
use crate::ui::icons::icon;
use crate::ui::kit::button::{Button, Size, Variant};
use crate::ui::kit::spinner::spinner;
use crate::ui::kit::tooltip::tip;

/// `rounded-lg border px-3 py-2`, 8 px from what is over and under it.
fn frame(name: String, cx: &App) -> Stateful<gpui_kit::Div> {
    text(div(), 400, 14., 20.).id("card").role(Role::Region).aria_label(name).my(px(8.)).px(px(12.)).py(px(8.)).rounded(radius::LG).border_1().border_color(look(cx).border)
}

/// The card of a call that left something, None for any other call.
pub fn card(ix: usize, call: &Call, cx: &mut Context<Transcript>) -> Option<AnyElement> {
    let card = if let Some(page) = calls::page(call) {
        page_card(page, cx)
    } else if let Some(started) = calls::linked_session(call) {
        session_card(started, cx)
    } else {
        widget_card(calls::widget(call)?, cx)
    };
    Some(div().id(("result", ix)).child(card).into_any_element())
}

fn page_card(page: Page, cx: &mut Context<Transcript>) -> AnyElement {
    let look = look(cx);
    let (secondary, danger, muted, mono) = (look.text_secondary, look.danger, look.surface_muted, mono_family(cx));
    let small = || text(div(), 400, 12., 16.);
    let button = |id: &'static str, label: &'static str, variant| Button::new(id).variant(variant).size_of(Size::Sm).label(label);
    let browser = |url: String| cx.listener(move |_: &mut Transcript, _: &gpui_kit::ClickEvent, _, cx| cx.emit(Act::Browser(url.clone())));
    let outside = |url: String| cx.listener(move |_: &mut Transcript, _: &gpui_kit::ClickEvent, _, cx| cx.emit(Act::Outside(url.clone())));
    let mut buttons = Vec::new();
    if let Some(url) = &page.url {
        buttons.push(button("tab", "Open in the browser tab", Variant::Secondary).on_click(browser(url.clone())));
        buttons.push(button("outside", "Open in your browser", Variant::Ghost).on_click(outside(url.clone())));
    }
    if let Some(saved) = &page.saved {
        buttons.push(button("saved", "Open the saved copy", Variant::Ghost).on_click(browser(saved.clone())));
    }
    let waiting = page.waiting.then(|| {
        small().id("waiting").role(Role::Status).flex().flex_none().items_center().gap(px(4.)).text_color(secondary).child(spinner(px(14.), secondary)).child("Waiting for the page to answer")
    });
    let head = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(icon("file-text", 16.).text_color(secondary))
        .child(text(div(), 500, 14., 20.).min_w_0().flex_1().truncate().child(page.title.clone()))
        .children(waiting);
    frame(format!("Page: {}", page.title), cx)
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(head)
        .children((!page.mocks.is_empty()).then(|| small().text_color(secondary).child(plain(format!("Choices: {}", page.mocks.join(", "))))))
        .children((!buttons.is_empty()).then(|| div().flex().flex_wrap().items_center().gap(px(8.)).children(buttons)))
        .children(page.saved.map(|saved| tip(small().id("where").truncate().text_color(secondary).child(format!("Saved as {saved}")), saved.into())))
        .children(page.answer.map(|answer| {
            let words = small().id("answer").max_h(px(240.)).overflow_scroll().rounded(radius::MD).bg(muted).p(px(8.)).font_family(mono).child(plain(answer));
            div().flex().flex_col().gap(px(4.)).child(text(div(), 500, 12., 16.).text_color(secondary).child("Answer")).child(words)
        }))
        .children(page.failed.map(|failed| small().id("failed").role(Role::Alert).text_color(danger).child(plain(failed))))
        .into_any_element()
}

fn session_card(started: LinkedSession, cx: &mut Context<Transcript>) -> AnyElement {
    let secondary = look(cx).text_secondary;
    let words = div()
        .flex()
        .min_w_0()
        .flex_1()
        .overflow_hidden()
        .whitespace_nowrap()
        .child("Started a session on\u{a0}")
        .child(text(div(), 500, 14., 20.).min_w_0().truncate().child(started.environment.clone()));
    let name = format!("Linked session: {}", started.environment);
    let watch = cx.listener(move |_: &mut Transcript, _: &gpui_kit::ClickEvent, _, cx| cx.emit(Act::Watch(started.clone())));
    frame(name, cx)
        .flex()
        .items_center()
        .gap(px(8.))
        .child(icon("hard-drive", 16.).text_color(secondary))
        .child(words)
        .child(Button::new("watch").variant(Variant::Secondary).size_of(Size::Sm).label("Watch").on_click(watch))
        .into_any_element()
}

fn widget_card(widget: Widget, cx: &App) -> AnyElement {
    let secondary = look(cx).text_secondary;
    let title = if widget.title.is_empty() { "Home Screen widget".to_string() } else { format!("Home Screen widget: {}", widget.title) };
    let hint = "A paired phone or tablet adds it to Home: open this session there, or Settings → Widgets.";
    frame("Home Screen widget".into(), cx)
        .flex()
        .items_center()
        .gap(px(12.))
        .child(icon("layout-dashboard", 16.).text_color(secondary))
        .child(div().min_w_0().child(text(div(), 500, 14., 20.).truncate().child(title)).child(text(div(), 400, 12., 16.).text_color(secondary).child(plain(hint))))
        .into_any_element()
}
