//! The agents and their models, accounts and limits (`provider*.ts*`, `agent-*.tsx`, `device-accounts.tsx`, `session-accounts.tsx`).

mod account_limits;
mod accounts;
mod acp_login;
mod add;
mod antigravity;
mod banner;
mod bars;
mod custom;
mod defaults;
mod detail;
mod device;
mod failover;
mod forms;
mod grok;
mod history;
pub mod maintenance;
mod mcp;
pub mod model;
mod opencode;
mod page;
pub(crate) mod parts;
mod preferences;
mod recovery;
mod registry;
pub mod secrets;
pub mod session_accounts;

use std::rc::Rc;

use ade_host::providers::ProviderChange;
use ade_host::providers::provider_change;
use gpui_kit::base::ScrollbarAxis;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, SharedString, Window, div, px};

pub use accounts::{Usage as AccountUsage, account_usages};
pub use banner::usage_limit;
pub use defaults::agent_defaults;
pub use maintenance::update_known;
pub use mcp::{card as mcp_sign_in_card, sign_in as mcp_sign_in};
pub use recovery::settings as limit_recovery;

use crate::host;
use crate::query;
use crate::ui::kit::dialog::{Dialog, Header, body};
use crate::ui::kit::scroll_area::ScrollArea;
use crate::ui::settings::Place;
use crate::ui::settings::layout::Frame;
use page::{PROVIDERS, Providers};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Account {
    Login,
    Logout,
    UsageFleet,
}

/// Signs the device in or out of a provider for a session's agent (`DeviceAccountDialog`).
pub fn account(what: Account, session: String, window: &mut Window, cx: &mut App) {
    device::open(what, Some(session), |_, cx| query::invalidate("device-accounts", cx), window, cx);
}

/// Settings → Providers.
pub fn settings_page(place: &Place, window: &mut Window, cx: &mut App) -> AnyElement {
    let frame = Frame::of(window, cx);
    let room = frame.page.min(896.) - 2. * frame.gutter;
    let (session, project) = (place.session.as_ref().map(|session| session.id.clone()), place.project.clone().or_else(|| place.chat_project.clone()));
    let id = SharedString::from(format!("providers of {} in {}", session.as_deref().unwrap_or_default(), project.as_deref().unwrap_or_default()));
    window.use_keyed_state(id, cx, |_, cx| Providers::new(session, project, room, cx)).into_any_element()
}

/// The providers page in a dialog over the welcome page; `closed` is called once it is closed.
pub fn show_page(closed: impl Fn(&mut Window, &mut App) + 'static, window: &mut Window, cx: &mut App) {
    let view = window.viewport_size();
    let wide = (view.width * 0.94).min(px(1024.));
    let page = cx.new(|cx| Providers::new(None, None, f32::from(wide) - 48., cx));
    Dialog::new(move |dialog, window, cx| {
        let high = (window.viewport_size().height * 0.88).min(px(736.));
        let page = ScrollArea::plain("providers", ScrollbarAxis::Vertical).flex_1().when(dialog.is_open(cx), |area| area.child(page.clone()));
        div()
            .flex()
            .flex_col()
            .h(high)
            .child(Header::new(dialog).title("Providers").description("The same page as Settings → Providers."))
            .child(body().flex().flex_col().min_h_0().flex_1().child(page))
    })
    .name("Providers")
    .fades()
    .w(wide)
    .max_w(wide)
    .on_close(closed)
    .open(window, cx);
}

/// Asks for the name and command of an agent of the user's own (`AddProvider`), and adds it to the providers.
pub fn add_custom(window: &mut Window, cx: &mut App) {
    let add = |name: String, command: Vec<String>, cx: &mut App| {
        let answer = host::blocking(move |app| provider_change(app.state(), app.state(), ProviderChange::AddCustom { name, command }), cx);
        cx.spawn(async move |cx| {
            let view = answer.await?;
            cx.update(|cx| query::set(PROVIDERS, view, cx));
            Ok(())
        })
    };
    let added = |_: String, cx: &mut App| query::invalidate(PROVIDERS, cx);
    add::open(Rc::new(add), Rc::new(added), false, window, cx);
}
