//! Agent defaults and per-device choices have distinct timestamps. A client
//! reading the defaults never sees the user's own row arrangement.
use ade_core::store::Store;
use serde_json::{Value, json};
use std::collections::HashSet;

const ITEMS: [&str; 11] = ["title", "projectIcon", "projectName", "environment", "branch", "terminals", "pullRequest", "issues", "agents", "subagents", "time"];
const DEFAULT: &str = "defaultSidebarRowLayout";
const DEFAULT_AT: &str = "defaultSidebarRowLayoutSetAt";
const LOCAL: &str = "sidebarRowLayout";
const LOCAL_AT: &str = "sidebarRowLayoutSetAt";

fn valid(layout: &Value) -> Result<(), String> {
    let lines = layout.as_object().ok_or("Expected a sidebar row layout.")?;
    if lines.is_empty() {
        return Ok(());
    }
    let mut placed = HashSet::new();
    let mut spacers = 0;
    for (line, items) in lines {
        let items = items.as_array().ok_or("Each line must be an array.")?;
        if line == "keep" {
            if items.is_empty() || (items.len() == 2 && items.contains(&json!("middle")) && items.contains(&json!("bottom"))) {
                continue;
            }
            return Err("Keep both optional lines or neither.".into());
        }
        if !matches!(line.as_str(), "top" | "middle" | "bottom" | "hidden") {
            return Err("Unknown sidebar line.".into());
        }
        for item in items {
            let item = item.as_str().ok_or("Expected an item name.")?;
            if item == "spacer" {
                spacers += 1;
                if line == "hidden" || spacers > 6 {
                    return Err("Use at most six visible spacers.".into());
                }
                continue;
            }
            let (id, form) = item.split_once(':').map_or((item, None), |(id, f)| (id, Some(f)));
            if !ITEMS.contains(&id) || !placed.insert(id) || (line == "hidden" && id == "title") {
                return Err("Place each item once and keep the title visible.".into());
            }
            if form.is_some() && !matches!((id, form), ("title", Some("wrap" | "truncate")) | ("branch" | "environment", Some("wide" | "compact"))) {
                return Err("Unknown sidebar item form.".into());
            }
        }
    }
    if placed.len() != ITEMS.len() {
        return Err("Place every item, including hidden ones.".into());
    }
    Ok(())
}

pub fn read(store: &Store) -> Value {
    let settings = store.layers("").user;
    let prefs = &settings["sidebar"];
    json!({"sidebarRowLayout":prefs.get(DEFAULT).cloned().unwrap_or_else(||json!({"top":["projectIcon","projectName","spacer","time"],"middle":["title"],"bottom":["environment:wide","spacer","terminals","subagents","pullRequest","issues","agents"],"hidden":["branch:wide"]})), "sidebarRowLayoutSetAt":prefs[DEFAULT_AT]})
}

fn stamp(value: &Value) -> Option<jiff::Timestamp> {
    value.as_str()?.parse().ok()
}

pub fn resolve(prefs: &mut Value) {
    if prefs.get(DEFAULT).is_some() && stamp(&prefs[DEFAULT_AT]) > stamp(&prefs[LOCAL_AT]) {
        prefs[LOCAL] = prefs[DEFAULT].clone();
        prefs[LOCAL_AT] = prefs[DEFAULT_AT].clone();
    }
}

/// Why `layout` cannot be saved, asked before anything set together with it is.
pub fn check(store: &Store, layout: &Value, agent: bool) -> Result<(), String> {
    if agent {
        valid(layout)?;
    }
    if !layout.is_object() || layout.to_string().len() > 16384 {
        return Err("Expected a layout of at most 16 KiB.".into());
    }
    let (key, at) = keys(agent);
    if [key, at, LOCAL, LOCAL_AT].iter().any(|k| store.locked(&["sidebar", k])) {
        return Err("Sidebar layout is managed by policy.".into());
    }
    Ok(())
}

fn keys(agent: bool) -> (&'static str, &'static str) {
    if agent { (DEFAULT, DEFAULT_AT) } else { (LOCAL, LOCAL_AT) }
}

pub fn write(store: &mut Store, layout: Value, agent: bool) -> Result<(), String> {
    check(store, &layout, agent)?;
    let (key, at) = keys(agent);
    let mut prefs = store.layers("").user.get("sidebar").cloned().unwrap_or_else(|| json!({}));
    if !prefs.is_object() {
        return Err("Cannot update the sidebar settings.".into());
    }
    let mut now = jiff::Timestamp::now();
    if let Some(last) = stamp(&prefs[DEFAULT_AT]).max(stamp(&prefs[LOCAL_AT]))
        && last >= now
    {
        now = last.checked_add(std::time::Duration::from_nanos(1)).map_err(|e| e.to_string())?;
    }
    prefs[key] = layout;
    prefs[at] = Value::from(now.to_string());
    store.set_key(None, &["sidebar"], Some(prefs))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn later_device_edits_win_and_stay_private() {
        let home = tempfile::tempdir().unwrap();
        let mut store = Store::open(home.path()).unwrap();
        let layout = read(&store)["sidebarRowLayout"].clone();
        write(&mut store, layout.clone(), true).unwrap();
        assert_eq!(super::super::views::state(&store).prefs[LOCAL], layout);
        let local = json!({"top":["title","future"],"future":["untouched"]});
        super::super::views::set_pref(&mut store, LOCAL, local.clone()).unwrap();
        let mut store = Store::open(home.path()).unwrap();
        assert_eq!(super::super::views::state(&store).prefs[LOCAL], local);
        assert_eq!(read(&store)["sidebarRowLayout"], layout);
        for invalid in [local, json!({"hidden":["title"]}), json!({"top":["title","title"]}), json!({"unknown":[]})] {
            assert!(write(&mut store, invalid, true).is_err());
        }
        write(&mut store, json!({}), true).unwrap();
        assert_eq!(super::super::views::state(&store).prefs[LOCAL], json!({}));
    }
}
