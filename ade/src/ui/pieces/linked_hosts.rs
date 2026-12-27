use ade_host::linked_hosts::{Access, LinkView, LinkedHostsView, Status};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window};

use super::answered;
use crate::ui::environments::linked::LinkedHostsSettings;
use crate::ui::environments::linked::fixtures::{NOW, inbound, invitation, link, linked};

fn view() -> LinkedHostsView {
    let build = LinkView {
        id: "l2".into(),
        label: "Build box".into(),
        own_label: "Build box".into(),
        environment: "env-build".into(),
        icon: "cloud".into(),
        access: Access::Auto,
        status: Status::Unreachable,
        reached: NOW - 2 * 24 * 60 * 60_000,
        weight: 100,
        ..link()
    };
    LinkedHostsView { links: vec![link(), build], inbound: vec![inbound()], invitations: vec![invitation()], ..linked() }
}

pub fn page(window: &mut Window, cx: &mut App) -> AnyElement {
    answered(|cx| crate::query::query("linked-hosts", |_| async { Ok(view()) }, cx), |window, cx| cx.new(|cx| LinkedHostsSettings::new(window, cx)), window, cx)
}
