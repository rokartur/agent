use ade_host::external_mcp::{ExternalMcpView, WebhooksView};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window};

use super::answered;
use crate::ui::environments::client_access::tests::access;
use crate::ui::environments::external_mcp::ExternalMcpSettings;
use crate::ui::environments::external_mcp::fixtures::{mcp, pending, subscription};

fn view() -> ExternalMcpView {
    let webhooks = WebhooksView { enabled: true, origins: vec!["https://hooks.example.com".into()], subscriptions: vec![subscription()], lease_minutes: 60 };
    ExternalMcpView { pending: vec![pending()], webhooks, ..mcp() }
}

pub fn page(window: &mut Window, cx: &mut App) -> AnyElement {
    let held = |cx: &mut App| {
        let access = crate::query::query("client-access", |_| async { Ok(access()) }, cx);
        (access, crate::query::query("external-mcp", |_| async { Ok(view()) }, cx))
    };
    answered(held, |window, cx| cx.new(|cx| ExternalMcpSettings::new(|_, _| {}, window, cx)), window, cx)
}
