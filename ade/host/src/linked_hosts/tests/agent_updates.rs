//! A linked computer's agent CLIs, updated from here with the link's right to its settings.
use super::super::agent_updates::{self, run};
use super::*;

/// A link of `access` that may change the settings of `b`.
fn with_settings(a: &Computer, b: &Computer, access: Access) -> String {
    let ticket = b.hosts.invite("Laptop", access, Pr::Off, true).unwrap();
    a.hosts.link(B, &ticket.code, Access::Full, Pr::Off, None).unwrap().id
}

fn asked(b: &Computer, action: &str) -> Option<Value> {
    b.app.updates.lock().unwrap().iter().find(|request| request["action"] == action).cloned()
}

#[test]
fn a_linked_computer_keeps_its_own_choice_and_updates_its_agents_over_the_link() {
    let world = World::new();
    let (a, b) = (world.computer("Laptop", None), world.computer("Studio", Some(B)));
    let id = with_settings(&a, &b, Access::Full);
    let told = run(&a.hosts, &id, &json!({"host": id, "action": "read"})).unwrap();
    assert_eq!((&told["automatic"], &told["may"]), (&json!(false), &json!("all")));

    let on = json!({"action": "save", "checks": true, "automatic": true, "seconds": 0, "skip": ["pi"], "confirmed": true, "host": id});
    run(&a.hosts, &id, &on).unwrap();
    let saved = asked(&b, "save").expect("the other computer saves it");
    assert_eq!((&saved["automatic"], &saved["skip"]), (&json!(true), &json!(["pi"])));
    assert!(saved.get("host").is_none());

    let done = run(&a.hosts, &id, &json!({"host": id, "action": "update", "confirmed": true, "versions": {"codex": "0.9.0"}})).unwrap();
    assert_eq!(asked(&b, "update").unwrap()["versions"], json!({"codex": "0.9.0"}));
    assert_eq!(done.as_array().unwrap().len(), 1, "only what was asked for: {done}");
    assert_eq!((&done[0]["id"], &done[0]["updated"]), (&json!("codex"), &json!(true)));
}

#[test]
fn a_link_without_the_right_or_below_full_access_starts_no_installer() {
    let world = World::new();
    let (a, b) = (world.computer("Laptop", None), world.computer("Studio", Some(B)));
    let update = json!({"action": "update", "confirmed": true, "versions": {"codex": "0.9.0"}});
    let on = json!({"action": "save", "checks": true, "automatic": true, "seconds": 0, "confirmed": true});
    let plain = link(&a, &b, Access::Full, Pr::Off);
    for request in [json!({"action": "rows"}), json!({"action": "read"}), update.clone(), on.clone()] {
        assert!(run(&a.hosts, &plain, &request).unwrap_err().contains("does not let this computer"), "{request}");
    }
    let limited = world.computer("Desk", None);
    let some = with_settings(&limited, &b, Access::Auto);
    for request in [&update, &on] {
        assert!(run(&limited.hosts, &some, request).unwrap_err().contains("full access"), "{request}");
    }
    assert!(b.app.updates.lock().unwrap().is_empty(), "nothing reached that computer's app");
    run(&limited.hosts, &some, &json!({"action": "save", "checks": true, "automatic": false, "seconds": 0})).unwrap();
    assert_eq!(run(&limited.hosts, &some, &json!({"action": "read"})).unwrap()["may"], "some");

    let reading = world.computer("Tablet", None);
    let only = with_settings(&reading, &b, Access::ReadOnly);
    assert!(run(&reading.hosts, &only, &json!({"action": "rows"})).is_ok());
    assert!(run(&reading.hosts, &only, &json!({"action": "check"})).unwrap_err().contains("reads only"));
}

#[test]
fn a_route_takes_only_its_own_requests() {
    for (name, action) in [(agent_updates::READ, "update"), (agent_updates::READ, "save"), (agent_updates::CHANGE, "rows"), (agent_updates::CHANGE, "auto"), (agent_updates::CHANGE, "rm")] {
        assert_eq!(agent_updates::refused(name, Access::Full, &json!({"action": action})).map(|(code, _)| code), Some("settings_key"), "{name} {action}");
    }
}
