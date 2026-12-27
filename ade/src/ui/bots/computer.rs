//! The bot's browser and device, watched live (`bots-computer.tsx`). The browser is a native view over the page: this
//! file only says where it goes. Leaving the page puts it out of sight, where it still draws, so the bot can go on.

use std::time::Duration;

use ade_core::bots::Bot;
use ade_host::bots::{BotChange, bots_browser};
use ade_host::browser::BrowserBounds;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{Bounds, Context, Entity, Pixels, Role, SharedString, Subscription, Task, Window, canvas, div, px, relative};

use super::parts::{acts_on, button, empty, field};
use super::state::{Acts, BOTS, bots};
use crate::host;
use crate::look::{look, radius};
use crate::query::{self, Held};
use crate::ui::device::Device;
use crate::ui::kit::button::Variant;
use crate::ui::kit::input::Input;
use crate::ui::kit::overlay;

pub struct BotComputer {
    bot: String,
    acts: Entity<Acts>,
    address: Entity<InputState>,
    /// The tab the bot works in; empty while its browser is closed.
    tab: Held<String>,
    stage: Option<Entity<Stage>>,
    device: Option<(String, Entity<Device>)>,
    _changes: [Subscription; 2],
    _asks: Task<()>,
}

impl BotComputer {
    pub fn new(bot: String, acts: Entity<Acts>, window: &mut Window, cx: &mut Context<BotComputer>) -> BotComputer {
        let of = bot.clone();
        let tab = query::query(format!("{BOTS}/browser/{bot}"), move |app| bots_browser(app, of.clone(), String::new()), cx);
        let address = field("https://", window, cx);
        let _changes = [
            query::watch(&tab, cx),
            cx.subscribe_in(&address, window, |computer, _, event, _, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    computer.visit(cx);
                }
            }),
        ];
        // The bot opens and closes its browser by itself.
        let _asks = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(3)).await;
                if this.update(cx, |computer: &mut BotComputer, cx| computer.tab.update(cx, |tab, cx| tab.refetch(cx))).is_err() {
                    return;
                }
            }
        });
        BotComputer { bot, acts, address, tab, stage: None, device: None, _changes, _asks }
    }

    fn visit(&mut self, cx: &mut Context<Self>) {
        let (bot, url, tab) = (self.bot.clone(), self.address.read(cx).value().to_string(), self.tab.clone());
        self.acts.update(cx, |acts, cx| acts.run("browser", "", move |app| bots_browser(app, bot, url), cx, move |_, cx| tab.update(cx, |tab, cx| tab.refetch(cx))));
    }

    fn profile(&self, cx: &mut Context<Self>) -> Option<Bot> {
        bots(cx).data(cx)?.bots.iter().find(|bot| bot.id == self.bot).cloned()
    }
}

fn bar() -> gpui_kit::Div {
    div().flex().flex_none().flex_wrap().items_end().gap(px(8.))
}

impl Render for BotComputer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(bot) = self.profile(cx) else { return div() };
        let taken = bot.computer.taken;
        let tab = self.tab.data(cx).map(|tab| tab.to_string()).unwrap_or_default();
        if tab.is_empty() {
            self.stage = None;
        } else if self.stage.as_ref().is_none_or(|stage| stage.read(cx).tab != tab) {
            self.stage = Some(cx.new(|cx| Stage::new(tab.clone(), window, cx)));
        }
        if bot.computer.device.is_empty() {
            self.device = None;
        } else if self.device.as_ref().is_none_or(|(device, _)| *device != bot.computer.device) {
            let of = format!("bot-{}", bot.id);
            self.device = Some((bot.computer.device.clone(), cx.new(|cx| Device::new(of, false, window, cx))));
        }
        let (words, action, variant) = if taken {
            ("You have the browser and the device. The bot waits.", "Hand them back", Variant::Primary)
        } else {
            ("The bot has the browser and the device.", "Take over", Variant::Secondary)
        };
        let take = BotChange::Take { bot: bot.id.clone(), on: !taken };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap(px(8.))
            .pb(px(16.))
            .child(
                bar()
                    .child(div().id("who-has-it").role(Role::Status).flex_1().min_w_0().child(words))
                    .child(button("take-over", action, variant).disabled(self.acts.read(cx).is_busy()).on_click(acts_on(&self.acts, take, ""))),
            )
            .child(
                bar()
                    .child(div().flex_1().min_w_0().child(Input::new(&self.address, "Address")))
                    .child(button("visit", if tab.is_empty() { "Open its browser" } else { "Go" }, Variant::Secondary).on_click(cx.listener(|computer, _, _, cx| computer.visit(cx)))),
            )
            .child(match &self.stage {
                Some(stage) => stage.clone().into_any_element(),
                None => empty("Its browser is closed. It opens when the bot or you open a page.", cx).into_any_element(),
            })
            .children(self.device.as_ref().map(|(_, device)| div().flex().h(relative(0.45)).min_h_0().child(device.clone())))
    }
}

/// The room the browser's native view fills.
struct Stage {
    tab: String,
    placed: Option<[f64; 4]>,
    error: SharedString,
}

impl Stage {
    fn new(tab: String, window: &mut Window, cx: &mut Context<Stage>) -> Stage {
        cx.on_release_in(window, |stage, window, cx| {
            let (tab, caller) = (stage.tab.clone(), host::caller(window, cx));
            host::call(move |app| async move { ade_host::browser::browser_place(caller, app.state(), tab, Some(BrowserBounds::beside())).await }, cx).detach();
        })
        .detach();
        Stage { tab, placed: None, error: SharedString::default() }
    }

    fn place(&mut self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        // The native view draws over everything, so it steps aside for a dialog or a menu.
        let shown = !overlay::any_open(window, cx) && bounds.size.width > px(0.) && bounds.size.height > px(0.);
        let bounds = if shown {
            BrowserBounds { x: f64::from(bounds.left()), y: f64::from(bounds.top()), width: f64::from(bounds.size.width), height: f64::from(bounds.size.height) }
        } else {
            BrowserBounds::beside()
        };
        let now = [bounds.x, bounds.y, bounds.width, bounds.height];
        if self.placed == Some(now) {
            return;
        }
        self.placed = Some(now);
        let (tab, caller) = (self.tab.clone(), host::caller(window, cx));
        let placed = host::call(move |app| async move { ade_host::browser::browser_place(caller, app.state(), tab, Some(bounds)).await }, cx);
        cx.spawn(async move |this, cx| {
            let error: SharedString = placed.await.err().unwrap_or_default().into();
            let _ = this.update(cx, |stage, cx| {
                if stage.error != error {
                    stage.error = error;
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

impl Render for Stage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.weak_entity();
        let follows = canvas(|_, _, _| (), move |bounds, _, window, cx| {
            let _ = this.update(cx, |stage, cx| stage.place(bounds, window, cx));
        });
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap(px(8.))
            .when(!self.error.is_empty(), |stage| stage.child(div().id("stage-error").role(Role::Alert).child(self.error.clone())))
            .child(
                div()
                    .id("stage")
                    .role(Role::Region)
                    .aria_label("The bot's browser")
                    .relative()
                    .flex_1()
                    .min_h(px(200.))
                    .border_1()
                    .border_color(look(cx).border)
                    .rounded(radius::LG)
                    .child(follows.size_full()),
            )
    }
}
