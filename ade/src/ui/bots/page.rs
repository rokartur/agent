//! The bots' pages, beside their panel (`bots-page.tsx`). They take the place of the conversation, so the panel stays
//! in sight.

use std::time::Duration;

use ade_host::bots::View;
use gpui_kit::prelude::*;
use gpui_kit::{AnyView, App, Context, Entity, FocusHandle, Focusable, KeyDownEvent, Role, SharedString, Subscription, Task, Window, div, px};

use super::bot::BotPage;
use super::calendar::CalendarPage;
use super::form::BotForm;
use super::import::ImportPage;
use super::inbox::{InboxPage, WorkPage};
use super::parts::{button, icon_button};
use super::room::RoomPage;
use super::state::bots;
use crate::look::{look, text};
use crate::query::{self, Held};
use crate::ui::kit::button::Variant;
use crate::ui::kit::overlay;
use crate::ui::nav::{self, BotPlace, Go};

pub struct BotsPage {
    place: BotPlace,
    bots: Held<View>,
    /// The page of the place, from the moment the bots are read.
    page: Option<Shown>,
    focus: FocusHandle,
    _bots: Subscription,
    _clock: Task<()>,
}

#[derive(Clone)]
enum Shown {
    Bot(Entity<BotPage>),
    Other(AnyView),
}

/// A page keeps its state while its tab changes, and starts over for another bot, room or import.
fn same_page(one: &BotPlace, other: &BotPlace) -> bool {
    match (one, other) {
        (BotPlace::Bot(one, _), BotPlace::Bot(other, _)) => one == other,
        _ => one == other,
    }
}

impl BotsPage {
    pub fn new(place: BotPlace, _: &mut Window, cx: &mut Context<BotsPage>) -> BotsPage {
        let bots = bots(cx);
        let _bots = query::watch(&bots, cx);
        // How long ago something was changes by itself.
        let _clock = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(30)).await;
                let drawn = this.update(cx, |page: &mut BotsPage, cx| {
                    match &page.page {
                        Some(Shown::Bot(page)) => App::notify(cx, page.entity_id()),
                        Some(Shown::Other(page)) => App::notify(cx, page.entity_id()),
                        None => {}
                    }
                });
                if drawn.is_err() {
                    return;
                }
            }
        });
        BotsPage { place, bots, page: None, focus: cx.focus_handle(), _bots, _clock }
    }

    /// Shows another place in this view.
    pub fn reveal(&mut self, place: BotPlace, window: &mut Window, cx: &mut Context<Self>) {
        if !same_page(&self.place, &place) {
            self.page = None;
            self.focus.focus(window, cx);
        } else if let (Some(Shown::Bot(page)), BotPlace::Bot(_, tab)) = (&self.page, &place) {
            page.update(cx, |page, cx| page.reveal(tab.as_deref(), window, cx));
        }
        self.place = place;
        cx.notify();
    }

    /// The page of the place, when it is a `T`.
    #[cfg(test)]
    pub(super) fn other<T: 'static>(&self) -> Option<Entity<T>> {
        match &self.page {
            Some(Shown::Other(page)) => page.clone().downcast::<T>().ok(),
            _ => None,
        }
    }

    fn open(&self, window: &mut Window, cx: &mut Context<Self>) -> Shown {
        match self.place.clone() {
            BotPlace::Inbox => Shown::Other(cx.new(InboxPage::new).into()),
            BotPlace::Work => Shown::Other(cx.new(WorkPage::new).into()),
            BotPlace::Calendar => Shown::Other(cx.new(|cx| CalendarPage::new(None, cx)).into()),
            BotPlace::Bot(id, tab) => Shown::Bot(cx.new(|cx| BotPage::new(id, tab.as_deref(), window, cx))),
            BotPlace::Edit(id, project) => Shown::Other(cx.new(|cx| BotForm::new(id, project, window, cx)).into()),
            BotPlace::Room(id) => Shown::Other(cx.new(|cx| RoomPage::new(id, window, cx)).into()),
            BotPlace::Import(id) => Shown::Other(cx.new(|cx| ImportPage::new(id, window, cx)).into()),
        }
    }

    /// Escape leaves the pages; a field, a menu or a dialog in them takes its own first.
    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let typing = window.context_stack().iter().any(|context| context.contains("Input"));
        if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() && !typing && !overlay::any_open(window, cx) {
            cx.stop_propagation();
            nav::go(Go::Panes, window, cx);
        }
    }
}

impl Focusable for BotsPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for BotsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pages = text(div(), 400, 14., 20.)
            .id("bots-pages")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .relative()
            .flex()
            .size_full()
            .min_w_0()
            .text_color(look(cx).foreground);
        if self.bots.data(cx).is_none() {
            let said = match self.bots.error(cx).cloned() {
                Some(error) => {
                    let bots = self.bots.clone();
                    div()
                        .id("bots-failed")
                        .role(Role::Alert)
                        .flex()
                        .flex_wrap()
                        .items_start()
                        .gap_x(px(4.))
                        .child(SharedString::from(format!("The bots could not be read. {error}")))
                        .child(button("bots-again", "Try again", Variant::Secondary).on_click(move |_, _, cx| bots.update(cx, |bots, cx| bots.refetch(cx))))
                }
                None => div().id("bots-reading").role(Role::Status).child("Reading the bots…"),
            };
            return pages.child(said.p(px(24.)));
        }
        if self.page.is_none() {
            self.page = Some(self.open(window, cx));
        }
        let page = match self.page.clone() {
            Some(Shown::Bot(page)) => AnyView::from(page),
            Some(Shown::Other(page)) => page,
            None => return pages,
        };
        let close = icon_button("bots-close", "Close", "close", window, cx).on_click(|_, window, cx| nav::go(Go::Panes, window, cx));
        pages.child(div().flex_1().min_w_0().h_full().child(page)).child(div().absolute().top(px(14.)).right(px(14.)).child(close))
    }
}
