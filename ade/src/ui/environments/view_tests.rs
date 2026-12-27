//! The settings' pages in a window, over made-up answers of the host: what is offered in which state.

use ade_host::client_access::{ClientAccessView, NetworkView};
use ade_host::linked_hosts::{LinkedHostsView, Sharing};
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::prelude::*;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AnyWindowHandle, App, ElementId, TestAppContext, Window};

use super::client_access::ClientAccessSettings;
use super::client_access::tests::{access, device, lan, ticket, waiting};
use super::linked::LinkedHostsSettings;
use super::linked::fixtures::{inbound, invitation, link, linked, request};
use crate::query::{self, Held};
use crate::ui::onboarding::view_tests::{open, until};

/// Holds `answer` under `key` before a page asks: the page then shares it.
fn answered<T: Clone + Send + 'static>(key: &'static str, answer: T, cx: &mut TestAppContext) -> Held<T> {
    crate::host::tests::host(cx, |_| {});
    let held = cx.update(|cx| {
        query::query(
            key,
            move |_| {
                let answer = answer.clone();
                async move { Ok(answer) }
            },
            cx,
        )
    });
    until(cx, |cx| held.data(cx).is_some());
    held
}

fn linked_page(view: LinkedHostsView, cx: &mut TestAppContext) -> (AnyWindowHandle, Held<LinkedHostsView>) {
    let held = answered("linked-hosts", view, cx);
    (open(cx, LinkedHostsSettings::new).0, held)
}

fn see(window: AnyWindowHandle, cx: &mut TestAppContext, look: impl FnOnce(&mut Window, &mut App)) {
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        look(window, cx);
    })
    .unwrap();
}

fn shows(window: &Window, id: impl Into<ElementId>) -> bool {
    window.try_find(id).is_some()
}

fn enabled(window: &Window, id: impl Into<ElementId>) -> bool {
    window.find(id).disabled() != Some(true)
}

#[gpui_kit::test]
fn off_with_nothing_linked_only_the_switch_shows(cx: &mut TestAppContext) {
    let (window, _held) = linked_page(LinkedHostsView { enabled: false, links: Vec::new(), inbound: Vec::new(), ..linked() }, cx);
    see(window, cx, |window, _| {
        assert_eq!(window.find("linked").checked(), Some(false));
        assert!(!shows(window, "link") && !shows(window, "invite"));
    });
}

#[gpui_kit::test]
fn off_with_links_each_can_still_be_ended_and_none_made(cx: &mut TestAppContext) {
    let (window, _held) = linked_page(LinkedHostsView { enabled: false, ..linked() }, cx);
    see(window, cx, |window, _| {
        assert!(enabled(window, "forget") && enabled(window, "revoke"));
        assert!(!enabled(window, "link") && !enabled(window, "several") && !enabled(window, "invite"));
    });
}

#[gpui_kit::test]
fn a_managed_policy_locks_the_switch_but_not_the_way_out(cx: &mut TestAppContext) {
    let (window, _held) = linked_page(LinkedHostsView { locked: "Set by your organization.".into(), ..linked() }, cx);
    see(window, cx, |window, _| {
        assert!(!enabled(window, "linked"));
        assert!(enabled(window, "forget") && enabled(window, "revoke"));
    });
}

#[gpui_kit::test]
fn without_client_access_no_computer_can_be_invited(cx: &mut TestAppContext) {
    let (window, _held) = linked_page(LinkedHostsView { sharing: Sharing { on: false, addresses: Vec::new() }, ..linked() }, cx);
    see(window, cx, |window, _| assert!(enabled(window, "link") && !enabled(window, "invite")));
}

#[gpui_kit::test]
fn an_agents_request_waits_at_the_top_and_an_invitation_can_be_cancelled(cx: &mut TestAppContext) {
    let (window, _held) = linked_page(LinkedHostsView { requests: vec![request()], invitations: vec![invitation()], inbound: vec![inbound()], links: vec![link()], ..linked() }, cx);
    see(window, cx, |window, _| {
        assert!(enabled(window, "decline") && enabled(window, "review"));
        assert!(window.find("review").bounds().top() < window.find("link").bounds().top());
    });
}

#[gpui_kit::test]
fn turning_off_what_is_in_use_asks_first(cx: &mut TestAppContext) {
    let (window, held) = linked_page(linked(), cx);
    see(window, cx, |window, cx| window.click("linked", cx));
    cx.run_until_parked();
    see(window, cx, |window, cx| {
        assert!(shows(window, "confirm") && shows(window, "cancel"));
        assert!(held.data(cx).unwrap().enabled);
    });
}

fn access_page(view: ClientAccessView, cx: &mut TestAppContext) -> (AnyWindowHandle, Held<ClientAccessView>) {
    let held = answered("client-access", view, cx);
    (open(cx, ClientAccessSettings::new).0, held)
}

#[gpui_kit::test]
fn off_nothing_can_be_paired_or_opened_to_the_network(cx: &mut TestAppContext) {
    let network = NetworkView { enabled: false, problem: String::new(), addresses: vec![lan()] };
    let (window, _held) = access_page(ClientAccessView { enabled: false, running: false, network, ..access() }, cx);
    see(window, cx, |window, _| {
        assert_eq!(window.find("client-access").checked(), Some(false));
        assert!(enabled(window, "client-access") && !enabled(window, "network-access") && !enabled(window, "create-link"));
        assert!(!enabled(window, "revoke-all"));
    });
}

#[gpui_kit::test]
fn settings_that_cannot_be_used_lock_every_change(cx: &mut TestAppContext) {
    let (window, _held) = access_page(ClientAccessView { locked: true, problem: "The file is broken.".into(), clients: vec![device()], pairings: vec![waiting()], ..access() }, cx);
    see(window, cx, |window, _| {
        for id in ["client-access", "network-access", "create-link", "revoke-all"] {
            assert!(!enabled(window, id), "{id}");
        }
    });
}

#[gpui_kit::test]
fn a_used_ticket_takes_its_code_off_the_page(cx: &mut TestAppContext) {
    let view = ClientAccessView { pairings: vec![waiting()], ..access() };
    let (window, _held) = access_page(view.clone(), cx);
    see(window, cx, |window, cx| super::client_access::show_ticket(ticket(), window, cx));
    cx.run_until_parked();
    see(window, cx, |window, _| assert!(shows(window, "copy-link") && shows(window, "copy-code")));
    // The device that used it takes the pairing off the list.
    cx.update(|cx| super::client_access::show(ClientAccessView { pairings: Vec::new(), clients: vec![device()], ..view }, cx));
    cx.run_until_parked();
    see(window, cx, |window, _| assert!(!shows(window, "copy-link") && !shows(window, "copy-code") && shows(window, "done")));
}

#[gpui_kit::test]
fn a_message_that_waits_cancels_a_move_the_agent_suggested(cx: &mut TestAppContext) {
    use crate::ui::composer::attachments::Attachment;
    use crate::ui::composer::queue::{Entry, queue_of};
    crate::host::tests::host(cx, |app| {
        app.manage(ade_host::ipc::Sessions::default());
    });
    cx.update(crate::live::install);
    let (window, _) = open(cx, |window, cx| super::handoff_view::MoveProposal::offered("orchard", window, cx));
    see(window, cx, |window, _| assert!(shows(window, "choose")));
    cx.update(|cx| {
        queue_of::<Attachment>("orchard", cx).update(cx, |queue, cx| {
            queue.enqueue(Entry { id: 1, text: "One more thing".into(), ..Entry::default() });
            cx.notify();
        });
    });
    see(window, cx, |window, _| assert!(!shows(window, "choose") && !shows(window, "decline")));
}
