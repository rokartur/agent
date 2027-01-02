//! `environment link|list|unlink` as the owner's socket answers them.
use super::super::owner::{Command, answer, without_code};
use super::*;

fn ask(hosts: &Hosts, command: Command) -> Result<Value, String> {
    // As it goes over the socket.
    answer(hosts, serde_json::from_value(serde_json::to_value(command).unwrap()).unwrap())
}

#[test]
fn the_command_line_links_lists_who_answers_now_and_unlinks() {
    let world = World::new();
    let (a, b) = (world.computer("Laptop", None), world.computer("Studio", Some(B)));
    let ticket = b.hosts.invite("Laptop", Access::Full, Pr::Off, false).unwrap();
    let linked = ask(&a.hosts, Command::Link { address: B.into(), code: ticket.code.clone(), access: Access::Ask }).unwrap();
    assert_eq!((&linked["label"], &linked["access"], &linked["urls"]), (&json!("Studio"), &json!("ask"), &json!([B])));
    assert!(!linked.to_string().contains(&ticket.code));
    let status = || ask(&a.hosts, Command::List).unwrap()[0]["status"].clone();
    assert_eq!(status(), "reachable");
    world.advance(1000, &[&b]);
    world.net.down.lock().unwrap().insert(B.into());
    let listed = ask(&a.hosts, Command::List).unwrap();
    assert_eq!(listed[0]["status"], "unreachable", "the list looks at each computer before it answers");
    assert!(listed[0]["lastError"].is_string());
    assert!(ask(&a.hosts, Command::Unlink { environment: "Desk".into() }).unwrap_err().contains("No linked environment"));
    assert_eq!(ask(&a.hosts, Command::Unlink { environment: "studio".into() }).unwrap()["there"], "no-answer");
    assert_eq!(ask(&a.hosts, Command::List).unwrap(), json!([]));
}

#[test]
fn a_refused_pairing_code_is_in_no_message() {
    let world = World::new();
    let (a, _b) = (world.computer("Laptop", None), world.computer("Studio", Some(B)));
    let refused = |address: &str, code: &str| ask(&a.hosts, Command::Link { address: address.into(), code: code.into(), access: Access::Ask }).unwrap_err();
    for error in [refused(B, "WXYZ-2345-6789"), refused("http://127.0.0.1:9", "WXYZ-2345-6789"), refused(B, "WXYZ-2345-678")] {
        assert!(!error.contains("2345"), "{error}");
    }
    assert_eq!(without_code("No client has the code abcdefghjkmn.", "ABCD-EFGH-JKMN"), "The other computer refused the pairing code.");
    assert_eq!(without_code("Too many codes.", "ABCD-EFGH-JKMN"), "Too many codes.");
}

#[test]
fn a_policy_that_turns_linked_environments_off_refuses_a_link_before_anything_is_asked() {
    let world = World::new();
    let b = world.computer("Studio", Some(B));
    let ticket = b.hosts.invite("Laptop", Access::Full, Pr::Off, false).unwrap();
    let policy = ade_core::policy::Policy { settings: json!({"linked_environments": false}), ..Default::default() };
    let root = tempfile::tempdir().unwrap();
    Hosts::open(root.path(), world.net.clone(), Arc::new(|| NOW), None).enable(true).unwrap();
    let locked = Hosts::open(root.path(), world.net.clone(), Arc::new(|| NOW), crate::linked_hosts::locked_by(&policy));
    for command in
        [Command::Link { address: B.into(), code: ticket.code.clone(), access: Access::Ask }, Command::LinkSeveral { text: format!("{B} {}", ticket.code), access: Access::Ask }, Command::List]
    {
        let error = ask(&locked, command).unwrap_err();
        assert!(error.contains("turns linked environments off"), "{error}");
    }
    assert!(world.net.heard.lock().unwrap().is_empty(), "nothing left this computer");
    assert!(b.hosts.view().inbound.is_empty());
}
