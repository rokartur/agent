macro_rules! name {
    ($head:ident :: $($rest:ident)::+) => { name!($($rest)::+) };
    ($command:ident) => { stringify!($command) };
}

macro_rules! names {
    ($($($command:ident)::+),* $(,)?) => {
        &[$(name!($($command)::+)),*]
    };
}
pub const NAMES: &[&str] = crate::commands::all!(names);

#[test]
fn only_local_workspace_windows_can_call_the_registered_commands() {
    use std::collections::BTreeSet;

    let acl: serde_json::Value = serde_json::from_str(include_str!("../capabilities/default.json")).unwrap();
    assert_eq!(acl["windows"], serde_json::json!(["main", "pop-*"]));
    assert_ne!(acl["local"], false);
    assert!(acl.get("remote").is_none());
    assert!(acl.get("webviews").is_none());
    let permissions: BTreeSet<_> =
        acl["permissions"].as_array().unwrap().iter().filter_map(|permission| permission.as_str().unwrap().strip_prefix("allow-").map(|name| name.replace('-', "_"))).collect();
    let names: BTreeSet<_> = NAMES.iter().copied().map(String::from).collect();
    assert_eq!(names.len(), NAMES.len());
    let missing: Vec<_> = names.difference(&permissions).collect();
    let extra: Vec<_> = permissions.difference(&names).collect();
    assert!(missing.is_empty() && extra.is_empty(), "Missing workspace permissions {missing:?}. Unregistered commands {extra:?}");
}
