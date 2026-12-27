use gpui_kit::TestAppContext;
use serde_json::json;

use super::*;

fn message(paths: &[&str]) -> Message {
    Message { text: "My draft".into(), paths: paths.iter().map(ToString::to_string).collect() }
}

fn said(text: &str, attachments: &[&str]) -> Said {
    Said::User { text: text.into(), attachments: attachments.iter().map(ToString::to_string).collect() }
}

fn asks() -> SessionReply {
    let mut reply: SessionReply = serde_json::from_value(json!({
        "text": "Start fresh?",
        "choices": [{"label": "Keep", "command": "/clear cancel"}, {"label": "Start a fresh conversation", "command": "/clear confirm 7"}],
    }))
    .unwrap();
    // Only this window sets it.
    reply.defer_clear = Some(true);
    reply
}

#[test]
fn a_prompt_received_from_a_second_attached_client_cannot_confirm_the_first_send() {
    let sent = message(&["/tmp/test/pear.txt"]);
    assert!(matches_fresh_prompt(&sent, &said("My draft", &["pear.txt"])));
    assert!(!matches_fresh_prompt(&sent, &said("Another client", &["pear.txt"])));
    assert!(!matches_fresh_prompt(&sent, &said("My draft", &[])));
    assert!(!matches_fresh_prompt(&sent, &said("My draft", &["other.txt"])));
    assert!(matches_fresh_prompt(&message(&["C:\\test\\pear.txt#note"]), &said("My draft", &["pear.txt"])));
    assert!(matches_fresh_prompt(&message(&["/tmp/.."]), &said("My draft", &["Attachment 1"])));
    assert!(!matches_fresh_prompt(&sent, &Said::AgentText { text: "My draft".into() }));
}

#[test]
fn only_a_plain_question_to_clear_gives_a_confirmation() {
    assert_eq!(confirmation(&asks()).as_deref(), Some("/clear confirm 7"));
    let not = |change: fn(&mut SessionReply)| {
        let mut reply = asks();
        change(&mut reply);
        assert_eq!(confirmation(&reply), None);
    };
    not(|reply| reply.defer_clear = None);
    not(|reply| reply.started = true);
    not(|reply| reply.session = Some("next".into()));
    not(|reply| reply.draft = Some(String::new()));
    not(|reply| reply.choices[1].command = "/clear confirm 7; rm".into());
    not(|reply| reply.choices[1].label = "Continue".into());
}

#[test]
fn the_notice_offers_what_its_line_cuts() {
    assert_eq!(room(700., 240., 300.), Room { title: false, description: false, narrow: false });
    assert_eq!(room(560., 240., 300.), Room { title: false, description: true, narrow: false });
    assert_eq!(room(400., 240., 300.), Room { title: false, description: true, narrow: true });
    assert_eq!(room(320., 240., 300.), Room { title: true, description: true, narrow: true });
}

#[gpui_kit::test]
fn clear_arms_the_next_message_and_closing_the_notice_keeps_the_session(cx: &mut TestAppContext) {
    let fresh = cx.new(|_| FreshStart::new("source".into(), false, true));
    fresh.update(cx, |fresh, cx| {
        assert!(!fresh.arm("/compact", &asks(), cx));
        assert!(fresh.arm(" /clear ", &asks(), cx) && fresh.armed());
        fresh.disarm(cx);
        assert!(!fresh.armed());
    });
    // A lane cannot go to another session, so there the reply shows its choices.
    let lane = cx.new(|_| FreshStart::new("source".into(), false, false));
    lane.update(cx, |fresh, cx| assert!(!fresh.arm("/clear", &asks(), cx)));
}

#[gpui_kit::test]
async fn a_second_clear_waits_for_the_first(cx: &mut TestAppContext) {
    let fresh = cx.new(|_| FreshStart::new("source".into(), false, true));
    let (finish, finished) = async_channel::bounded::<()>(1);
    let first = fresh.update(cx, |fresh, cx| {
        let run = move |cx: &mut App| {
            cx.background_spawn(async move {
                let _ = finished.recv().await;
                Ok(())
            })
        };
        fresh.track("/clear", run, cx)
    });
    assert!(fresh.read_with(cx, |fresh, _| fresh.pending()));
    let second = fresh.update(cx, |fresh, cx| fresh.track("/clear", |_| Task::ready(Ok(())), cx));
    assert_eq!(second.await, Err("Wait for the current /clear request to finish.".into()));
    finish.send(()).await.unwrap();
    assert_eq!(first.await, Ok(()));
    assert!(!fresh.read_with(cx, |fresh, _| fresh.pending()));
}

#[gpui_kit::test]
async fn a_message_without_a_decision_is_not_sent(cx: &mut TestAppContext) {
    let fresh = cx.new(|_| FreshStart::new("source".into(), false, true));
    let sent = fresh.update(cx, |fresh, cx| fresh.send("Hello".into(), Vec::new(), cx));
    assert_eq!(sent.await, Err("Reopen the original conversation before sending.".into()));
    assert!(fresh.read_with(cx, |fresh, _| fresh.held().is_none() && !fresh.pending()));
}
