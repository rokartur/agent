//! Thread groups for an agent: which there are, who is in them, and putting one thread in a group or taking it out.
//! The groups are the sidebar's own, kept in its preferences; each session's record names the one it is in.

use ade_core::store::{SessionMeta, Store};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::views::{set_pref, update};

const MAX_GROUPS: usize = 200;
const MAX_NAME_CHARS: usize = 80;
const OFF: &str = "Thread groups is off on this computer. The user can turn it on in the sidebar's settings.";
/// The names `PROJECT_COLORS` of `ade/web/src/sidebar-model.ts` has.
const COLORS: [&str; 18] = ["gray", "red", "orange", "amber", "yellow", "lime", "green", "emerald", "teal", "cyan", "sky", "blue", "indigo", "violet", "purple", "fuchsia", "pink", "rose"];

/// A group as an agent names it: one there is, by its id or its name, or a new one.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pick {
    id: Option<String>,
    name: Option<String>,
    icon: Option<String>,
    color: Option<String>,
}

impl Pick {
    fn checked(self) -> Result<Pick, String> {
        if let Some(id) = &self.id
            && (id.is_empty() || id.len() > 64 || !id.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_'))
        {
            return Err("A group's `id` is 1 to 64 letters, digits, - or _.".into());
        }
        let name = self.name.map(|name| name.trim().to_string());
        if name.as_ref().is_some_and(|name| name.is_empty() || name.chars().count() > MAX_NAME_CHARS || name.chars().any(char::is_control)) {
            return Err(format!("A group's `name` holds 1 to {MAX_NAME_CHARS} characters on one line."));
        }
        if self.icon.as_deref().is_some_and(|icon| !is_icon(icon)) {
            return Err("A group's `icon` is an emoji, one or two letters, or iconly:<name>.".into());
        }
        if self.color.as_deref().is_some_and(|color| !is_color(color)) {
            return Err(format!("A group's `color` is #rrggbb or one of: {}.", COLORS.join(", ")));
        }
        Ok(Pick { name, ..self })
    }
}

fn is_icon(icon: &str) -> bool {
    if let Some(name) = icon.strip_prefix("iconly:") {
        return (1..=48).contains(&name.len()) && name.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-');
    }
    let most = if icon.chars().all(char::is_alphanumeric) { 2 } else { 8 };
    (1..=most).contains(&icon.chars().count()) && !icon.chars().any(|c| c.is_control() || c.is_whitespace())
}

fn is_color(color: &str) -> bool {
    COLORS.contains(&color) || color.strip_prefix('#').is_some_and(|hex| hex.len() == 6 && hex.bytes().all(|byte| byte.is_ascii_hexdigit()))
}

fn group_of(meta: &SessionMeta) -> Option<&str> {
    meta.extra.get("sidebar")?.get("group")?.as_str()
}

fn saved(store: &Store) -> Vec<Value> {
    store.layers("").user["sidebar"]["threadGroups"].as_array().cloned().unwrap_or_default()
}

fn shown(group: &Value) -> Value {
    json!({"id": group["id"], "name": group["name"], "icon": group["icon"], "color": group["color"]})
}

/// The groups, and the group of each session `seen` lets through. A group only hidden sessions are in is hidden too.
pub fn listed(store: &Store, seen: impl Fn(&str) -> bool) -> Value {
    if !store.thread_groups_enabled() {
        return json!({"enabled": false, "groups": [], "threads": {}});
    }
    let members: Vec<(String, String)> = store.sessions().iter().filter_map(|meta| Some((meta.id.clone(), group_of(meta)?.to_string()))).collect();
    let open = |group: &&Value| {
        let mut inside = members.iter().filter(|(_, member)| group["id"] == **member).peekable();
        inside.peek().is_none() || inside.any(|(id, _)| seen(id))
    };
    let groups: Vec<Value> = saved(store).iter().filter(open).map(shown).collect();
    let threads: Map<String, Value> = members.iter().filter(|(id, group)| seen(id) && groups.iter().any(|known| known["id"] == **group)).map(|(id, group)| (id.clone(), json!(group))).collect();
    json!({"enabled": true, "groups": groups, "threads": threads})
}

/// Puts session `id` in the group `pick` names, made when there is none, and returns that group. None takes it out. A
/// thread of another group is left there: moving one is two steps, so a slip never empties a group.
pub fn assign(store: &mut Store, id: &str, pick: Option<Pick>) -> Result<Value, String> {
    if !store.thread_groups_enabled() {
        return Err(OFF.into());
    }
    let meta = store.session(id).ok_or("The thread is no longer there.")?;
    if meta.side {
        return Err("A side chat goes with its own thread. Group that one.".into());
    }
    let Some(pick) = pick else {
        update(store, &[id.to_string()], &patch(Value::Null), None, None, None)?;
        return Ok(Value::Null);
    };
    let pick = pick.checked()?;
    let mut groups = saved(store);
    let named = |group: &Value, name: &str| group["name"].as_str().is_some_and(|known| known.trim().to_lowercase() == name.to_lowercase());
    let known = match (&pick.id, &pick.name) {
        (Some(id), _) => groups.iter().position(|group| group["id"] == **id),
        (None, Some(name)) => groups.iter().position(|group| named(group, name)),
        (None, None) => return Err("`group` names the group by its `id` or its `name`.".into()),
    };
    let target = known.map(|index| groups[index]["id"].clone());
    if let Some(group) = group_of(&meta).and_then(|group| groups.iter().find(|known| known["id"] == group))
        && target.as_ref() != Some(&group["id"])
    {
        return Err(format!("Thread is already in the group \"{}\" ({}). Use ungroup first to move it.", group["name"].as_str().unwrap_or_default(), group["id"].as_str().unwrap_or_default()));
    }
    let index = match known {
        Some(index) => index,
        None => {
            let Some(name) = &pick.name else { return Err("There is no group with that `id`. Give a `name` to make one.".into()) };
            if groups.len() >= MAX_GROUPS {
                return Err(format!("There are {MAX_GROUPS} groups already. Use one of them."));
            }
            groups.push(json!({"id": pick.id.clone().unwrap_or_else(crate::ipc::new_id), "name": name, "icon": null, "color": null, "collapsed": false}));
            groups.len() - 1
        }
    };
    let before = groups[index].clone();
    for (key, value) in [("name", &pick.name), ("icon", &pick.icon), ("color", &pick.color)] {
        // A name that only found the group says nothing of how it is written.
        if let Some(value) = value.as_ref().filter(|_| key != "name" || pick.id.is_some()) {
            groups[index][key] = json!(value);
        }
    }
    let group = groups[index].clone();
    if known.is_none() || group != before {
        set_pref(store, "threadGroups", groups.into())?;
    }
    update(store, &[id.to_string()], &patch(group["id"].clone()), None, None, None)?;
    Ok(shown(&group))
}

fn patch(group: Value) -> Map<String, Value> {
    // `groupRemoved` keeps a fork or a subagent from being put back in its source's group.
    let removed = if group.is_null() { json!(true) } else { Value::Null };
    Map::from_iter([("group".to_string(), group), ("groupRemoved".to_string(), removed)])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store(root: &std::path::Path, on: bool) -> Store {
        let mut store = Store::open(root).unwrap();
        for id in ["a", "b", "side"] {
            store.save_session(SessionMeta { id: id.into(), cwd: "/tmp".into(), side: id == "side", updated: 1, ..SessionMeta::default() }).unwrap();
        }
        set_pref(&mut store, "threadGroupsEnabled", json!(on)).unwrap();
        store
    }

    fn pick(value: Value) -> Option<Pick> {
        Some(serde_json::from_value(value).unwrap())
    }

    #[test]
    fn a_thread_joins_a_group_there_is_makes_a_new_one_and_leaves_it() {
        let root = tempfile::tempdir().unwrap();
        let mut store = store(root.path(), true);
        set_pref(&mut store, "threadGroups", json!([{"id": "g1", "name": "Billing", "icon": null, "color": null, "collapsed": true}])).unwrap();
        let joined = assign(&mut store, "a", pick(json!({"name": " billing "}))).unwrap();
        assert_eq!(joined, json!({"id": "g1", "name": "Billing", "icon": null, "color": null}));
        let made = assign(&mut store, "b", pick(json!({"name": "Release", "icon": "iconly:rocket", "color": "teal"}))).unwrap();
        let id = made["id"].as_str().unwrap().to_string();
        assert_eq!((&made["name"], &made["icon"], &made["color"]), (&json!("Release"), &json!("iconly:rocket"), &json!("teal")));
        let list = listed(&store, |id| id != "a");
        assert_eq!((&list["groups"], &list["threads"]), (&json!([made]), &json!({"b": id})), "a thread the caller may not see is not named, nor the group it is alone in");

        let refused = assign(&mut store, "a", pick(json!({"id": id}))).unwrap_err();
        assert_eq!(refused, "Thread is already in the group \"Billing\" (g1). Use ungroup first to move it.");
        assert_eq!(assign(&mut store, "a", None).unwrap(), Value::Null);
        assert_eq!(store.session("a").unwrap().extra["sidebar"], json!({"groupRemoved": true}));
        assign(&mut store, "a", pick(json!({"id": id, "name": "Release 2"}))).unwrap();
        let groups = saved(&store);
        assert_eq!((&groups[1]["name"], &groups[1]["icon"]), (&json!("Release 2"), &json!("iconly:rocket")));
        assert_eq!(groups[0]["collapsed"], true, "the other groups stay as they were");
        assert_eq!(store.session("a").unwrap().extra["sidebar"], json!({"group": id}));
    }

    #[test]
    fn groups_that_are_off_and_groups_that_do_not_read_change_nothing() {
        let root = tempfile::tempdir().unwrap();
        let mut off = store(root.path(), false);
        assert_eq!(assign(&mut off, "a", pick(json!({"name": "Release"}))).unwrap_err(), OFF);
        assert_eq!(listed(&off, |_| true)["enabled"], false);
        let root = tempfile::tempdir().unwrap();
        let mut store = store(root.path(), true);
        for bad in [
            json!({}),
            json!({"id": "gone"}),
            json!({"id": "../x", "name": "Release"}),
            json!({"name": "  "}),
            json!({"name": "two\nlines"}),
            json!({"name": "Release", "icon": "iconly:<svg>"}),
            json!({"name": "Release", "icon": "rocket"}),
            json!({"name": "Release", "color": "url(x)"}),
        ] {
            assert!(assign(&mut store, "a", pick(bad.clone())).is_err(), "{bad}");
        }
        assert!(assign(&mut store, "side", pick(json!({"name": "Release"}))).is_err());
        assert!(assign(&mut store, "gone", pick(json!({"name": "Release"}))).is_err());
        assert!(saved(&store).is_empty() && !store.session("a").unwrap().extra.contains_key("sidebar"));
        assign(&mut store, "a", pick(json!({"name": "Release", "icon": "\u{1F680}", "color": "#00ff99"}))).unwrap();
    }
}
