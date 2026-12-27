use ade_host::client_access::{ClientAccessView, ClientView, NetworkView};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window};

use super::answered;
use crate::ui::environments::client_access::ClientAccessSettings;
use crate::ui::environments::client_access::tests::{NOW, access, device, lan, waiting};

fn view() -> ClientAccessView {
    let terminal = ClientView { id: "c2".into(), label: String::new(), kind: "terminal".into(), device: "Agent CLI".into(), last_seen: NOW, connected: 1, ..device() };
    ClientAccessView { network: NetworkView { enabled: false, problem: String::new(), addresses: vec![lan()] }, clients: vec![device(), terminal], pairings: vec![waiting()], ..access() }
}

pub fn page(window: &mut Window, cx: &mut App) -> AnyElement {
    answered(|cx| crate::query::query("client-access", |_| async { Ok(view()) }, cx), |window, cx| cx.new(|cx| ClientAccessSettings::new(window, cx)), window, cx)
}
