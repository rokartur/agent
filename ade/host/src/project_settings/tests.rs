//! The project settings editor against real folders, a real store and real Git repositories in temporary directories.
//! Nothing here touches a user's repository or `~/.agents`.

use std::path::{Path, PathBuf};

use ade_core::store::{Layers, SessionMeta, Store};

use super::edit::{self, Context, File, Planned};
use super::json::{self, Node};
use super::model::*;
use super::service;
use super::write::{self, WriteError};

fn tmp(name: &str) -> tempfile::TempDir {
    tempfile::Builder::new().prefix(&format!("ade-t3-6517-ps-{name}-")).tempdir().unwrap()
}

fn put(dir: &Path, file: &str, text: &str) {
    std::fs::write(dir.join(file), text).unwrap();
}

fn read(dir: &Path, file: &str) -> String {
    std::fs::read_to_string(dir.join(file)).unwrap()
}

fn input(name: &str, command: &str) -> ScriptInput {
    ScriptInput {
        name: name.into(),
        command: command.into(),
        icon: "play".into(),
        run_on_worktree_create: false,
        wait_for_setup: false,
        run_on_settle: false,
        stop_on_settle: false,
        preview_url: None,
        auto_open_preview: false,
    }
}

fn add(script: ScriptInput) -> Change {
    Change::Add { script }
}

fn update(id: &str, script: ScriptInput) -> Change {
    Change::Update { id: id.into(), script }
}

fn delete(id: &str) -> Change {
    Change::Delete { id: id.into() }
}

fn git(dir: &Path, args: &[&str]) {
    let status = std::process::Command::new("git").args(args).current_dir(dir).env("GIT_CONFIG_GLOBAL", "/dev/null").output().unwrap();
    assert!(status.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&status.stderr));
}

fn repo(name: &str) -> tempfile::TempDir {
    let dir = tmp(name);
    git(dir.path(), &["init", "-q", "-b", "main"]);
    git(dir.path(), &["config", "user.email", "t@example.com"]);
    git(dir.path(), &["config", "user.name", "t"]);
    put(dir.path(), "README.md", "hi\n");
    git(dir.path(), &["add", "."]);
    git(dir.path(), &["commit", "-q", "-m", "first"]);
    dir
}

fn plan_in(dir: &Path, change: &Change) -> Result<Planned, String> {
    let root = tmp("root");
    plan_with(dir, root.path(), change)
}

fn plan_with(dir: &Path, root: &Path, change: &Change) -> Result<Planned, String> {
    let loaded = edit::load(dir);
    let layers = Layers::default();
    edit::plan(&loaded, change, &Context { root, repo: dir, layers: &layers })
}

fn has(planned: &Planned, level: Level, text: &str) -> bool {
    planned.effects.iter().any(|effect| effect.level == level && effect.text.contains(text))
}

const T3: &str = "{\n  \"scripts\": [\n    {\n      \"name\": \"Test\",\n      \"command\": \"bun test\"\n    }\n  ]\n}\n";

// ---- ordered JSON ------------------------------------------------------------------------------------------------

#[test]
fn json_that_is_already_in_the_standard_layout_prints_back_byte_for_byte() {
    let text = "{\n  \"b\": 1.50,\n  \"a\": [\n    1e3,\n    null,\n    true,\n    \"é \\\"q\\\" \\n\"\n  ],\n  \"empty\": {},\n  \"none\": [],\n  \"nested\": {\n    \"z\": false\n  }\n}\n";
    assert_eq!(json::print(&json::parse(text).unwrap()), text);
}

#[test]
fn keys_keep_their_order_and_a_new_key_goes_last() {
    let mut node = json::parse(r#"{"b": 1, "a": 2}"#).unwrap();
    node.set("b", Node::Bool(true));
    node.set("c", Node::Null);
    assert_eq!(json::print(&node), "{\n  \"b\": true,\n  \"a\": 2,\n  \"c\": null\n}\n");
    assert!(node.remove("a") && !node.remove("a"));
    assert_eq!(json::print(&node), "{\n  \"b\": true,\n  \"c\": null\n}\n");
}

#[test]
fn a_key_twice_or_a_broken_file_is_refused_instead_of_guessed_at() {
    assert!(json::parse(r#"{"a": 1, "a": 2}"#).unwrap_err().contains("twice"));
    for broken in ["{", "", "{\"a\": }", "{\"a\": 1} x", "[1,]", "\"\\ud800\""] {
        assert!(json::parse(broken).is_err(), "{broken:?}");
    }
}

#[test]
fn a_byte_order_mark_and_other_layouts_parse_but_print_in_the_standard_one() {
    let node = json::parse("\u{feff}{\"a\":[1,2],\"b\":{\"c\":\"\\u00e9\"}}").unwrap();
    assert_eq!(json::print(&node), "{\n  \"a\": [\n    1,\n    2\n  ],\n  \"b\": {\n    \"c\": \"é\"\n  }\n}\n");
}

// ---- reading the files -------------------------------------------------------------------------------------------

#[test]
fn a_missing_file_is_absent_and_has_a_stable_revision() {
    let dir = tmp("absent");
    let loaded = edit::load(dir.path());
    assert_eq!((loaded.t3.state, loaded.agent.state), (SourceState::Absent, SourceState::Absent));
    assert_eq!(loaded.revision(), edit::load(dir.path()).revision());
    put(dir.path(), "t3.json", T3);
    assert_ne!(edit::load(dir.path()).revision(), loaded.revision());
    assert_eq!(edit::load(dir.path()).t3.state, SourceState::Ok);
}

#[test]
fn a_file_that_is_not_json_or_not_the_shape_agent_reads_is_broken_and_blocks_writing() {
    let dir = tmp("broken");
    put(dir.path(), "t3.json", "{");
    let loaded = edit::load(dir.path());
    assert_eq!(loaded.t3.state, SourceState::Broken);
    assert!(loaded.t3.detail.as_deref().unwrap().contains("t3.json"));
    assert!(loaded.write_blocked().unwrap().contains("t3.json"));
    for text in ["[]", "{\"scripts\": {}}", "{\"scripts\": [], \"scripts\": []}"] {
        put(dir.path(), "t3.json", text);
        assert_eq!(edit::load(dir.path()).t3.state, SourceState::Broken, "{text}");
    }
    let before = read(dir.path(), "t3.json");
    assert!(plan_in(dir.path(), &add(input("Test", "bun test"))).unwrap_err().contains("t3.json"));
    assert_eq!(read(dir.path(), "t3.json"), before);
}

#[test]
fn a_broken_agent_json_does_not_stop_an_edit_of_t3_json_but_is_reported() {
    let dir = tmp("agent-broken");
    put(dir.path(), "agent.json", "{");
    let loaded = edit::load(dir.path());
    assert!(loaded.write_blocked().is_none());
    assert!(loaded.warnings().iter().any(|warning| warning.contains("agent.json")));
    assert!(plan_in(dir.path(), &add(input("Test", "bun test"))).is_ok());
}

#[cfg(unix)]
#[test]
fn a_link_or_a_folder_in_place_of_the_file_is_never_written_through() {
    let dir = tmp("link");
    let outside = tmp("outside");
    put(outside.path(), "real.json", "{\"scripts\": []}\n");
    std::os::unix::fs::symlink(outside.path().join("real.json"), dir.path().join("t3.json")).unwrap();
    let loaded = edit::load(dir.path());
    assert_eq!(loaded.t3.state, SourceState::Unsafe);
    assert!(plan_in(dir.path(), &add(input("Test", "bun test"))).unwrap_err().contains("link"));
    assert_eq!(read(outside.path(), "real.json"), "{\"scripts\": []}\n");
    let folder = tmp("folder");
    std::fs::create_dir(folder.path().join("t3.json")).unwrap();
    assert_eq!(edit::load(folder.path()).t3.state, SourceState::Unsafe);
}

#[test]
fn a_file_of_a_size_no_project_file_has_is_not_read() {
    let dir = tmp("huge");
    put(dir.path(), "t3.json", &format!("{{\"scripts\": [], \"x\": \"{}\"}}", "a".repeat(2 * 1024 * 1024)));
    assert_eq!(edit::load(dir.path()).t3.state, SourceState::Unsafe);
}

#[test]
fn a_file_in_another_layout_says_so_before_it_is_rewritten() {
    let dir = tmp("reformat");
    put(dir.path(), "t3.json", "{\"scripts\":[{\"name\":\"a\",\"command\":\"b\"}]}");
    let loaded = edit::load(dir.path());
    assert!(loaded.t3.reformats);
    let planned = plan_in(dir.path(), &add(input("Test", "bun test"))).unwrap();
    assert!(has(&planned, Level::Warning, "layout"), "{:?}", planned.effects);
    put(dir.path(), "t3.json", T3);
    assert!(!edit::load(dir.path()).t3.reformats);
}

// ---- ids ----------------------------------------------------------------------------------------------------------

#[test]
fn ids_are_the_ones_the_actions_menu_uses_and_name_the_entry_in_its_file() {
    let dir = tmp("ids");
    put(dir.path(), "t3.json", r#"{"scripts": [{"name": "Test", "command": "a"}, {"name": "Skipped", "command": "  "}, {"name": "Test", "command": "b"}, 5]}"#);
    put(dir.path(), "agent.json", r#"{"commands": [{"name": "Test", "command": "c"}, {"name": "Dev", "command": "d"}]}"#);
    let entries = edit::load(dir.path()).entries();
    let view: Vec<_> = entries.iter().map(|entry| (entry.action.id.as_str(), entry.file, entry.index, entry.action.command.as_str())).collect();
    assert_eq!(view, [("test", File::T3, 0, "a"), ("test-2", File::T3, 2, "b"), ("test-3", File::Agent, 0, "c"), ("dev", File::Agent, 1, "d")]);
    assert!(edit::load(dir.path()).warnings().iter().any(|warning| warning.contains("Skipped")));
}

// ---- add ----------------------------------------------------------------------------------------------------------

#[test]
fn adding_to_a_folder_without_t3_json_creates_it_with_only_what_was_chosen() {
    let dir = tmp("add-new");
    let planned = plan_in(dir.path(), &add(input("  Test ", " bun test\n"))).unwrap();
    assert_eq!((planned.file, planned.creates, planned.unchanged), (File::T3, true, false));
    assert_eq!(planned.new, T3);
    assert_eq!(planned.base_file, write::hash(None));
    assert!(has(&planned, Level::Info, "will be created"));
    assert!(planned.diff.iter().any(|line| line.kind == DiffKind::Add && line.text.contains("bun test")));
    assert!(!dir.path().join("t3.json").exists(), "a review writes nothing");
}

#[test]
fn an_added_action_writes_each_option_it_differs_in_and_no_default() {
    let dir = tmp("add-all");
    let mut script = input("Dev", "bun dev");
    script.icon = "debug".into();
    script.run_on_worktree_create = true;
    script.wait_for_setup = true;
    script.run_on_settle = true;
    script.stop_on_settle = true;
    script.preview_url = Some(" http://localhost:5173 ".into());
    script.auto_open_preview = true;
    let planned = plan_in(dir.path(), &add(script)).unwrap();
    let node = json::parse(&planned.new).unwrap();
    let entry = &node.get("scripts").unwrap();
    assert_eq!(
        entry.to_value()[0],
        serde_json::json!({"name": "Dev", "command": "bun dev", "icon": "debug", "runOnWorktreeCreate": true, "async": false, "runOnSettle": true, "stopOnSettle": true, "previewUrl": "http://localhost:5173", "autoOpenPreview": true})
    );
    let mut quiet = input("Dev", "bun dev");
    quiet.wait_for_setup = true;
    quiet.auto_open_preview = true;
    let planned = plan_in(dir.path(), &add(quiet)).unwrap();
    assert_eq!(
        json::parse(&planned.new).unwrap().get("scripts").unwrap().to_value()[0],
        serde_json::json!({"name": "Dev", "command": "bun dev"}),
        "waiting needs a create script; auto-open needs a URL"
    );
}

#[test]
fn adding_keeps_every_other_key_script_and_the_order_of_the_file() {
    let dir = tmp("add-keep");
    let text = "{\n  \"$schema\": \"https://t3.codes/schema/t3.json\",\n  \"future\": {\n    \"z\": 1,\n    \"a\": [\n      1.0\n    ]\n  },\n  \"scripts\": [\n    {\n      \"command\": \"bun test\",\n      \"name\": \"Test\",\n      \"custom\": 7\n    }\n  ],\n  \"iconPath\": \"a.svg\"\n}\n";
    put(dir.path(), "t3.json", text);
    let planned = plan_in(dir.path(), &add(input("Lint", "bun lint"))).unwrap();
    let kept: Vec<&str> = text.lines().collect();
    let new: Vec<&str> = planned.new.lines().collect();
    assert!(kept.iter().take(10).zip(&new).all(|(a, b)| a == b), "the first lines are untouched:\n{}", planned.new);
    assert!(planned.new.contains("\"custom\": 7") && planned.new.contains("\"iconPath\": \"a.svg\"") && planned.new.contains("1.0"));
    assert!(planned.new.find("\"future\"").unwrap() < planned.new.find("\"scripts\"").unwrap());
    // The old closing brace gains a comma and the new entry follows; which of the two equal lines the diff calls new
    // is its choice, so the text itself is what is held to.
    let expected = text.replace("    }\n  ],", "    },\n    {\n      \"name\": \"Lint\",\n      \"command\": \"bun lint\"\n    }\n  ],");
    assert_eq!(planned.new, expected);
    assert!(planned.diff.iter().filter(|line| line.kind == DiffKind::Remove).count() <= 1, "{:?}", planned.diff);
    assert!(!has(&planned, Level::Warning, "layout"));
}

#[test]
fn an_added_action_that_runs_by_itself_says_it_waits_for_an_approval_of_this_text() {
    let dir = tmp("add-effects");
    let mut create = input("Install", "bun install");
    create.run_on_worktree_create = true;
    let planned = plan_in(dir.path(), &add(create.clone())).unwrap();
    assert!(has(&planned, Level::Info, "approve"), "{:?}", planned.effects);
    assert!(has(&planned, Level::Info, "starts while it runs"));
    create.wait_for_setup = true;
    assert!(has(&plan_in(dir.path(), &add(create)).unwrap(), Level::Info, "waits for it"));
    let mut settle = input("Clean", "rm -rf dist");
    settle.run_on_settle = true;
    settle.stop_on_settle = true;
    let planned = plan_in(dir.path(), &add(settle)).unwrap();
    assert!(has(&planned, Level::Info, "never in the main checkout") && has(&planned, Level::Info, "approve"));
    assert!(has(&planned, Level::Info, "terminal"));
}

#[test]
fn a_text_that_was_approved_before_is_called_out_as_one_that_will_run() {
    let dir = repo("add-approved");
    let root = tmp("approved-root");
    ade_core::workspace::approve(root.path(), dir.path(), "rm -rf dist").unwrap();
    let mut settle = input("Clean", "rm -rf dist");
    settle.run_on_settle = true;
    let planned = plan_with(dir.path(), root.path(), &add(settle.clone())).unwrap();
    assert!(has(&planned, Level::Warning, "already approved"), "{:?}", planned.effects);
    settle.command = "rm -rf dist build".into();
    assert!(!has(&plan_with(dir.path(), root.path(), &add(settle)).unwrap(), Level::Warning, "already approved"));
}

#[test]
fn a_create_script_that_agent_json_overrides_says_it_will_be_ignored() {
    let dir = tmp("add-precedence");
    put(dir.path(), "agent.json", r#"{"scripts": {"setup": "make"}}"#);
    let mut create = input("Install", "bun install");
    create.run_on_worktree_create = true;
    let root = tmp("root");
    let loaded = edit::load(dir.path());
    let layers = Layers::default();
    let planned = edit::plan(&loaded, &add(create), &Context { root: root.path(), repo: dir.path(), layers: &layers }).unwrap();
    assert!(has(&planned, Level::Warning, "agent.json") && has(&planned, Level::Warning, "ignores"), "{:?}", planned.effects);
}

#[test]
fn what_cannot_be_saved_is_refused_with_the_reason() {
    let dir = tmp("add-invalid");
    let refuse = |script: ScriptInput, needle: &str| {
        let error = plan_in(dir.path(), &add(script)).unwrap_err();
        assert!(error.to_lowercase().contains(needle), "{needle}: {error}");
    };
    refuse(input("  ", "x"), "name");
    refuse(input("a", " \n "), "command");
    refuse(input("a\nb", "x"), "name");
    refuse(input(&"n".repeat(129), "x"), "name");
    refuse(input("a", &"c".repeat(8193)), "command");
    let mut icon = input("a", "x");
    icon.icon = "rocket".into();
    refuse(icon, "icon");
    for url in ["localhost:3000", "ftp://x", "http://a b", "javascript:alert(1)", &format!("http://{}", "a".repeat(2050))] {
        let mut script = input("a", "x");
        script.preview_url = Some(url.into());
        refuse(script, "url");
    }
    let many: Vec<String> = (0..50).map(|n| format!(r#"{{"name": "s{n}", "command": "x"}}"#)).collect();
    put(dir.path(), "t3.json", &format!("{{\"scripts\": [{}]}}", many.join(",")));
    refuse(input("one more", "x"), "50");
    refuse(input("S1", "x"), "50");
    put(dir.path(), "t3.json", T3);
    refuse(input("test", "x"), "already");
    assert!(plan_in(dir.path(), &add(input("Other", "x"))).is_ok());
}

// ---- update -------------------------------------------------------------------------------------------------------

#[test]
fn an_update_touches_only_what_the_form_changed_and_keeps_what_it_does_not_know() {
    let dir = tmp("update");
    let text = "{\n  \"scripts\": [\n    {\n      \"name\": \"Test\",\n      \"command\": \"bun test\",\n      \"icon\": \"rocket\",\n      \"async\": true,\n      \"runOnSettle\": false,\n      \"custom\": {\n        \"k\": 1\n      }\n    },\n    {\n      \"name\": \"Other\",\n      \"command\": \"x\"\n    }\n  ]\n}\n";
    put(dir.path(), "t3.json", text);
    let mut same = input("Test", "bun test");
    same.icon = "play".into(); // what the page shows for an icon Agent does not know
    let planned = plan_in(dir.path(), &update("test", same.clone())).unwrap();
    assert!(planned.unchanged && planned.new == text, "nothing the form changed, nothing rewritten:\n{}", planned.new);
    same.command = "bun test --watch".into();
    let planned = plan_in(dir.path(), &update("test", same)).unwrap();
    assert!(!planned.unchanged);
    assert_eq!(planned.new, text.replace("\"bun test\"", "\"bun test --watch\""));
    assert!(planned.diff.iter().filter(|line| line.kind == DiffKind::Remove).count() == 1);
}

#[test]
fn waiting_for_setup_is_async_false_and_not_waiting_removes_only_that() {
    let dir = tmp("update-async");
    put(dir.path(), "t3.json", r#"{"scripts": [{"name": "Setup", "command": "make", "runOnWorktreeCreate": true}]}"#);
    let mut script = input("Setup", "make");
    script.run_on_worktree_create = true;
    script.wait_for_setup = true;
    let waiting = plan_in(dir.path(), &update("setup", script.clone())).unwrap();
    assert_eq!(json::parse(&waiting.new).unwrap().get("scripts").unwrap().to_value()[0]["async"], false);
    put(dir.path(), "t3.json", &waiting.new);
    script.wait_for_setup = false;
    let back = plan_in(dir.path(), &update("setup", script.clone())).unwrap();
    assert!(json::parse(&back.new).unwrap().get("scripts").unwrap().to_value()[0].get("async").is_none());
    script.run_on_worktree_create = false;
    let off = plan_in(dir.path(), &update("setup", script)).unwrap();
    let value = json::parse(&off.new).unwrap().get("scripts").unwrap().to_value();
    assert!(value[0].get("runOnWorktreeCreate").is_none() && value[0].get("async").is_none(), "{value}");
}

#[test]
fn renaming_an_action_warns_that_its_id_and_shortcut_change() {
    let dir = tmp("update-rename");
    put(dir.path(), "t3.json", T3);
    put(dir.path(), "agent.json", r#"{"tabs": ["Test"]}"#);
    let planned = plan_in(dir.path(), &update("test", input("Unit tests", "bun test"))).unwrap();
    assert!(has(&planned, Level::Warning, "id changes from test to unit-tests"), "{:?}", planned.effects);
    assert!(has(&planned, Level::Warning, "script.test.run"));
    assert!(!has(&plan_in(dir.path(), &update("test", input("Test", "bun test --watch"))).unwrap(), Level::Warning, "id changes"));
}

#[test]
fn a_new_command_of_an_approved_script_does_not_inherit_the_approval() {
    let dir = repo("update-approval");
    let root = tmp("update-root");
    put(dir.path(), "t3.json", r#"{"scripts": [{"name": "Clean", "command": "rm -rf dist", "runOnSettle": true}]}"#);
    ade_core::workspace::approve(root.path(), dir.path(), "rm -rf dist").unwrap();
    let mut script = input("Clean", "rm -rf dist build");
    script.run_on_settle = true;
    let planned = plan_with(dir.path(), root.path(), &update("clean", script)).unwrap();
    assert!(has(&planned, Level::Info, "does not carry over"), "{:?}", planned.effects);
    assert!(!ade_core::workspace::approved(root.path(), dir.path(), "rm -rf dist build").unwrap());
}

#[test]
fn an_update_names_its_action_by_id_even_when_names_repeat_and_refuses_an_unknown_id() {
    let dir = tmp("update-id");
    put(dir.path(), "t3.json", r#"{"scripts": [{"name": "Test", "command": "a"}, {"name": "Test", "command": "b"}]}"#);
    let planned = plan_in(dir.path(), &update("test-2", input("Second", "b2"))).unwrap();
    let value = json::parse(&planned.new).unwrap().get("scripts").unwrap().to_value();
    assert_eq!((value[0]["command"].as_str(), value[1]["name"].as_str(), value[1]["command"].as_str()), (Some("a"), Some("Second"), Some("b2")));
    let error = plan_in(dir.path(), &update("nope", input("a", "b"))).unwrap_err();
    assert!(error.contains("nope") && error.contains("Nothing was changed"), "{error}");
}

#[test]
fn an_action_of_agent_json_holds_a_name_and_a_command_and_nothing_else() {
    let dir = tmp("update-agent");
    let text =
        "{\n  \"scripts\": {\n    \"setup\": \"make\"\n  },\n  \"commands\": [\n    {\n      \"name\": \"Dev\",\n      \"command\": \"bun dev\"\n    }\n  ],\n  \"tabs\": [\n    \"Dev\"\n  ]\n}\n";
    put(dir.path(), "agent.json", text);
    let planned = plan_in(dir.path(), &update("dev", input("Dev", "bun run dev"))).unwrap();
    assert_eq!((planned.file, planned.new.clone()), (File::Agent, text.replace("\"bun dev\"", "\"bun run dev\"")));
    let mut roles = input("Dev", "bun dev");
    roles.run_on_settle = true;
    assert!(plan_in(dir.path(), &update("dev", roles)).unwrap_err().contains("t3.json"));
    let mut icon = input("Dev", "bun dev");
    icon.icon = "build".into();
    assert!(plan_in(dir.path(), &update("dev", icon)).is_err());
    let renamed = plan_in(dir.path(), &update("dev", input("Serve", "bun dev"))).unwrap();
    assert!(has(&renamed, Level::Warning, "tabs"), "{:?}", renamed.effects);
}

// ---- delete -------------------------------------------------------------------------------------------------------

#[test]
fn a_deletion_removes_one_entry_keeps_the_list_and_asks_to_be_acknowledged() {
    let dir = repo("delete");
    put(dir.path(), "t3.json", r#"{"scripts": [{"name": "A", "command": "a"}, {"name": "B", "command": "b", "x": 1}], "keep": true}"#);
    git(dir.path(), &["add", "t3.json"]);
    let planned = plan_in(dir.path(), &delete("a")).unwrap();
    assert!(planned.needs_ack && !planned.unchanged);
    let value = json::parse(&planned.new).unwrap().to_value();
    assert_eq!(value, serde_json::json!({"scripts": [{"name": "B", "command": "b", "x": 1}], "keep": true}));
    assert!(has(&planned, Level::Danger, "Removes A from t3.json"), "{:?}", planned.effects);
    assert!(has(&planned, Level::Warning, "script.a.run"));
    assert!(has(&planned, Level::Info, "tracked by Git"));
    put(dir.path(), "t3.json", T3);
    let last = plan_in(dir.path(), &delete("test")).unwrap();
    assert!(json::parse(&last.new).unwrap().get("scripts").unwrap().to_value().as_array().unwrap().is_empty(), "the empty list stays: the key is the user's");
}

#[test]
fn deleting_an_action_of_agent_json_leaves_the_rest_of_the_file_alone() {
    let dir = tmp("delete-agent");
    put(dir.path(), "agent.json", r#"{"commands": [{"name": "Dev", "command": "d"}], "hibernate_minutes": 5, "tabs": ["Dev"]}"#);
    let planned = plan_in(dir.path(), &delete("dev")).unwrap();
    assert_eq!(json::parse(&planned.new).unwrap().to_value(), serde_json::json!({"commands": [], "hibernate_minutes": 5, "tabs": ["Dev"]}));
    assert!(has(&planned, Level::Warning, "tabs"));
}

// ---- writing ------------------------------------------------------------------------------------------------------

#[test]
fn a_write_swaps_the_file_whole_and_leaves_no_temporary_file() {
    let dir = tmp("write");
    let path = dir.path().join("t3.json");
    write::write(&path, &write::hash(None), b"{}\n").unwrap();
    assert_eq!(read(dir.path(), "t3.json"), "{}\n");
    write::write(&path, &write::hash(Some(b"{}\n")), b"{\"a\": 1}\n").unwrap();
    assert_eq!(read(dir.path(), "t3.json"), "{\"a\": 1}\n");
    let names: Vec<_> = std::fs::read_dir(dir.path()).unwrap().map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned()).collect();
    assert_eq!(names, ["t3.json"]);
}

#[cfg(unix)]
#[test]
fn a_write_keeps_the_permissions_of_the_file_it_replaces() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tmp("write-mode");
    let path = dir.path().join("t3.json");
    std::fs::write(&path, "{}\n").unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o640)).unwrap();
    write::write(&path, &write::hash(Some(b"{}\n")), b"{\"a\": 1}\n").unwrap();
    assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o640);
}

#[test]
fn a_file_that_moved_since_the_review_is_never_overwritten() {
    let dir = tmp("write-stale");
    let path = dir.path().join("t3.json");
    std::fs::write(&path, "{\"mine\": 1}\n").unwrap();
    let seen = write::hash(Some(b"{\"mine\": 1}\n"));
    std::fs::write(&path, "{\"theirs\": 2}\n").unwrap();
    assert!(matches!(write::write(&path, &seen, b"{}\n"), Err(WriteError::Stale(_))));
    assert_eq!(read(dir.path(), "t3.json"), "{\"theirs\": 2}\n");
    std::fs::remove_file(&path).unwrap();
    assert!(matches!(write::write(&path, &seen, b"{}\n"), Err(WriteError::Stale(_))), "a file that was there and is gone is not created from a stale review");
    std::fs::write(&path, "{\"appeared\": 3}\n").unwrap();
    assert!(matches!(write::write(&path, &write::hash(None), b"{}\n"), Err(WriteError::Stale(_))), "a file that appeared since is not replaced");
    assert_eq!(read(dir.path(), "t3.json"), "{\"appeared\": 3}\n");
}

#[cfg(unix)]
#[test]
fn a_write_that_cannot_happen_says_so_and_leaves_the_file_and_the_folder_as_they_were() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tmp("write-denied");
    let path = dir.path().join("t3.json");
    std::fs::write(&path, "{}\n").unwrap();
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o555)).unwrap();
    let result = write::write(&path, &write::hash(Some(b"{}\n")), b"{\"a\": 1}\n");
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o755)).unwrap();
    let Err(WriteError::Failed(text)) = result else { panic!("{result:?}") };
    assert!(text.contains("t3.json") && text.contains("unchanged"), "{text}");
    assert_eq!(read(dir.path(), "t3.json"), "{}\n");
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[cfg(unix)]
#[test]
fn a_write_refuses_a_link_that_appeared_after_the_review() {
    let dir = tmp("write-link");
    let outside = tmp("write-outside");
    put(outside.path(), "real.json", "{}\n");
    let path = dir.path().join("t3.json");
    std::os::unix::fs::symlink(outside.path().join("real.json"), &path).unwrap();
    let result = write::write(&path, &write::hash(Some(b"{}\n")), b"{\"a\": 1}\n");
    assert!(result.is_err(), "{result:?}");
    assert_eq!(read(outside.path(), "real.json"), "{}\n");
}

#[test]
fn of_several_writers_that_reviewed_the_same_file_exactly_one_wins() {
    let dir = tmp("write-race");
    let path = dir.path().join("t3.json");
    std::fs::write(&path, "{}\n").unwrap();
    let seen = write::hash(Some(b"{}\n"));
    let results: Vec<Result<(), WriteError>> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..12)
            .map(|n| {
                let (path, seen) = (&path, &seen);
                scope.spawn(move || write::write(path, seen, format!("{{\"writer\": {n}}}\n").as_bytes()))
            })
            .collect();
        handles.into_iter().map(|handle| handle.join().unwrap()).collect()
    });
    assert_eq!(results.iter().filter(|result| result.is_ok()).count(), 1);
    assert_eq!(results.iter().filter(|result| matches!(result, Err(WriteError::Stale(_)))).count(), 11);
    assert!(read(dir.path(), "t3.json").starts_with("{\"writer\": "));
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1, "no temporary file is left");
}

// ---- diff ---------------------------------------------------------------------------------------------------------

#[test]
fn a_diff_shows_the_changed_lines_with_context_and_counts_what_it_leaves_out() {
    let old: String = (0..20).map(|n| format!("line {n}\n")).collect();
    let new = old.replace("line 10\n", "line ten\nextra\n");
    let diff = super::diff::lines(&old, &new);
    let marks: Vec<_> = diff.iter().map(|line| (line.kind, line.text.as_str())).collect();
    assert_eq!(marks.iter().filter(|(kind, _)| *kind == DiffKind::Remove).count(), 1);
    assert_eq!(marks.iter().filter(|(kind, _)| *kind == DiffKind::Add).count(), 2);
    assert_eq!(marks.first().map(|(kind, text)| (*kind, text.contains("8 unchanged"))), Some((DiffKind::Skip, true)), "{marks:?}");
    assert!(marks.contains(&(DiffKind::Same, "line 9")) && marks.contains(&(DiffKind::Same, "line 11")));
    assert_eq!(super::diff::lines("a\n", "a\n").iter().filter(|line| line.kind == DiffKind::Add || line.kind == DiffKind::Remove).count(), 0);
    let created = super::diff::lines("", "x\ny\n");
    assert_eq!(created.iter().map(|line| line.kind).collect::<Vec<_>>(), [DiffKind::Add, DiffKind::Add]);
}

// ---- the commands -------------------------------------------------------------------------------------------------

/// The commands as the window calls them: resolve under the store's lock, work without it.
mod svc {
    use super::{Change, Preview, Snapshot, Store, Target, service};

    pub fn snapshot(store: &Store, target: &Target) -> Result<Snapshot, String> {
        service::snapshot(&service::resolve(store, target)?)
    }

    pub fn preview(store: &Store, target: &Target, revision: &str, change: &Change) -> Result<Preview, String> {
        service::preview(&service::resolve(store, target)?, revision, change)
    }

    pub fn apply(store: &Store, target: &Target, token: &str, acknowledged: bool) -> Result<Snapshot, String> {
        service::apply(&service::resolve(store, target)?, token, acknowledged)
    }
}

struct World {
    _root: tempfile::TempDir,
    store: Store,
}

fn world() -> World {
    let root = tmp("store");
    let store = Store::open(root.path()).unwrap();
    World { _root: root, store }
}

fn session(world: &mut World, id: &str, cwd: &Path, project: &str, command: &[&str]) {
    let meta =
        SessionMeta { id: id.into(), cwd: cwd.to_string_lossy().into_owned(), project: project.into(), command: command.iter().map(|part| part.to_string()).collect(), ..SessionMeta::default() };
    world.store.save_session(meta).unwrap();
}

fn scratch_session(world: &mut World, id: &str) -> PathBuf {
    let scratch = ade_core::workspace::scratch_root(&world.store.root);
    let cwd = scratch.join(id);
    std::fs::create_dir_all(&cwd).unwrap();
    session(world, id, &cwd, &scratch.to_string_lossy(), &["agent", "acp"]);
    cwd
}

fn review(world: &World, target: &Target, change: &Change) -> Result<Preview, String> {
    let snapshot = svc::snapshot(&world.store, target)?;
    svc::preview(&world.store, target, &snapshot.revision, change)
}

#[test]
fn a_session_of_a_project_edits_the_main_checkout_even_from_its_worktree() {
    let repo = repo("svc-worktree");
    let mut world = world();
    let worktree = tmp("svc-wt-dir");
    let wt = worktree.path().join("w1");
    git(repo.path(), &["worktree", "add", "-q", "-b", "w1", &wt.to_string_lossy()]);
    session(&mut world, "s1", &wt, &repo.path().to_string_lossy(), &["agent", "acp"]);
    let target = Target::Session("s1".into());
    let snapshot = svc::snapshot(&world.store, &target).unwrap();
    assert_eq!(snapshot.kind, FolderKind::Repository);
    assert_eq!(ade_core::workspace::canonicalize(&snapshot.folder).unwrap(), ade_core::workspace::canonicalize(repo.path()).unwrap());
    let preview = review(&world, &target, &add(input("Test", "bun test"))).unwrap();
    let after = svc::apply(&world.store, &target, &preview.token, false).unwrap();
    assert_eq!(read(repo.path(), "t3.json"), T3);
    assert!(!wt.join("t3.json").exists());
    assert_eq!(after.scripts.iter().map(|script| script.id.as_str()).collect::<Vec<_>>(), ["test"]);
    assert_eq!(after.scripts[0].fields, Fields::Full);
}

#[test]
fn a_session_without_a_project_edits_its_own_scratch_folder_and_nothing_else() {
    let mut world = world();
    let cwd = scratch_session(&mut world, "sc1");
    let other = scratch_session(&mut world, "sc2");
    let target = Target::Session("sc1".into());
    let snapshot = svc::snapshot(&world.store, &target).unwrap();
    assert_eq!((snapshot.kind, snapshot.folder.as_str()), (FolderKind::Scratch, cwd.to_string_lossy().as_ref()));
    let preview = review(&world, &target, &add(input("Test", "bun test"))).unwrap();
    svc::apply(&world.store, &target, &preview.token, false).unwrap();
    assert_eq!(read(&cwd, "t3.json"), T3);
    assert!(!other.join("t3.json").exists());
}

#[test]
fn a_target_the_store_does_not_vouch_for_is_refused() {
    let repo = repo("svc-refuse");
    let mut world = world();
    let outside = tmp("svc-outside");
    let scratch = ade_core::workspace::scratch_root(&world.store.root);
    std::fs::create_dir_all(&scratch).unwrap();
    // A scratch session whose folder is somewhere else: not an isolated folder.
    session(&mut world, "bad", outside.path(), &scratch.to_string_lossy(), &["agent", "acp"]);
    session(&mut world, "far", repo.path(), &repo.path().to_string_lossy(), &["agent", "serve", "--on", "box"]);
    session(&mut world, "gone", &repo.path().join("missing"), &repo.path().join("missing").to_string_lossy(), &["agent", "acp"]);
    let refuses = |target: Target, needle: &str| {
        let error = svc::snapshot(&world.store, &target).unwrap_err();
        assert!(error.to_lowercase().contains(needle), "{needle}: {error}");
    };
    refuses(Target::Session("bad".into()), "isolated");
    refuses(Target::Session("far".into()), "another host");
    refuses(Target::Session("gone".into()), "folder");
    refuses(Target::Session("../etc".into()), "session");
    refuses(Target::Session("unknown".into()), "session");
    refuses(Target::Project(repo.path().to_string_lossy().into_owned()), "project");
    refuses(Target::Project("relative/dir".into()), "project");
    refuses(Target::Project("/".into()), "project");
    assert!(!outside.path().join("t3.json").exists());
}

#[test]
fn a_project_on_the_projects_page_is_edited_by_its_path() {
    let repo = repo("svc-project");
    let mut world = world();
    ade_core::projects::add(&mut world.store, &repo.path().to_string_lossy()).unwrap();
    let target = Target::Project(repo.path().to_string_lossy().into_owned());
    let preview = review(&world, &target, &add(input("Test", "bun test"))).unwrap();
    assert!(preview.creates_file);
    svc::apply(&world.store, &target, &preview.token, false).unwrap();
    assert_eq!(read(repo.path(), "t3.json"), T3);
}

#[test]
fn a_review_is_refused_when_the_files_moved_since_the_page_read_them() {
    let repo = repo("svc-revision");
    let mut world = world();
    ade_core::projects::add(&mut world.store, &repo.path().to_string_lossy()).unwrap();
    let target = Target::Project(repo.path().to_string_lossy().into_owned());
    let seen = svc::snapshot(&world.store, &target).unwrap();
    put(repo.path(), "agent.json", r#"{"commands": [{"name": "Dev", "command": "d"}]}"#);
    let error = svc::preview(&world.store, &target, &seen.revision, &add(input("Test", "bun test"))).unwrap_err();
    assert!(error.contains("changed") && error.contains("Nothing was changed"), "{error}");
    assert!(!repo.path().join("t3.json").exists());
}

#[test]
fn a_review_can_be_applied_once_and_only_as_reviewed() {
    let repo = repo("svc-token");
    let mut world = world();
    ade_core::projects::add(&mut world.store, &repo.path().to_string_lossy()).unwrap();
    let target = Target::Project(repo.path().to_string_lossy().into_owned());
    let seen = svc::snapshot(&world.store, &target).unwrap().revision;
    let preview = review(&world, &target, &add(input("Test", "bun test"))).unwrap();
    assert!(preview.expires_in_ms > 0 && !preview.token.is_empty());
    let after = svc::apply(&world.store, &target, &preview.token, false).unwrap();
    assert_ne!(after.revision, seen, "the snapshot after the write names the new content");
    assert_eq!(after.revision, svc::snapshot(&world.store, &target).unwrap().revision);
    let again = svc::apply(&world.store, &target, &preview.token, false).unwrap_err();
    assert!(again.contains("already") || again.contains("expired"), "{again}");
    assert_eq!(read(repo.path(), "t3.json"), T3, "the second apply wrote nothing");
    assert!(svc::apply(&world.store, &target, "0".repeat(32).as_str(), false).is_err());
}

#[test]
fn a_review_for_one_target_cannot_be_applied_to_another() {
    let a = repo("svc-a");
    let b = repo("svc-b");
    let mut world = world();
    for dir in [&a, &b] {
        ade_core::projects::add(&mut world.store, &dir.path().to_string_lossy()).unwrap();
    }
    let ta = Target::Project(a.path().to_string_lossy().into_owned());
    let tb = Target::Project(b.path().to_string_lossy().into_owned());
    let preview = review(&world, &ta, &add(input("Test", "bun test"))).unwrap();
    assert!(svc::apply(&world.store, &tb, &preview.token, false).is_err());
    assert!(!b.path().join("t3.json").exists() && !a.path().join("t3.json").exists());
}

#[test]
fn a_change_that_removes_something_is_not_written_without_the_acknowledgement() {
    let repo = repo("svc-ack");
    let mut world = world();
    put(repo.path(), "t3.json", T3);
    ade_core::projects::add(&mut world.store, &repo.path().to_string_lossy()).unwrap();
    let target = Target::Project(repo.path().to_string_lossy().into_owned());
    let preview = review(&world, &target, &delete("test")).unwrap();
    assert!(preview.needs_acknowledgement);
    let refused = svc::apply(&world.store, &target, &preview.token, false).unwrap_err();
    assert!(refused.contains("confirm") && refused.contains("Nothing was changed"), "{refused}");
    assert_eq!(read(repo.path(), "t3.json"), T3);
    svc::apply(&world.store, &target, &preview.token, true).unwrap();
    assert!(!read(repo.path(), "t3.json").contains("bun test"));
}

#[test]
fn a_review_dropped_by_the_page_cannot_be_applied_later() {
    let repo = repo("svc-cancel");
    let mut world = world();
    ade_core::projects::add(&mut world.store, &repo.path().to_string_lossy()).unwrap();
    let target = Target::Project(repo.path().to_string_lossy().into_owned());
    let preview = review(&world, &target, &add(input("Test", "bun test"))).unwrap();
    assert!(service::cancel(&preview.token) && !service::cancel(&preview.token));
    assert!(svc::apply(&world.store, &target, &preview.token, false).is_err());
}

#[test]
fn an_external_edit_between_the_review_and_the_save_wins_and_the_save_is_refused() {
    let repo = repo("svc-external");
    let mut world = world();
    ade_core::projects::add(&mut world.store, &repo.path().to_string_lossy()).unwrap();
    let target = Target::Project(repo.path().to_string_lossy().into_owned());
    let preview = review(&world, &target, &add(input("Test", "bun test"))).unwrap();
    put(repo.path(), "t3.json", "{\"scripts\": [{\"name\": \"Theirs\", \"command\": \"x\"}]}\n");
    let error = svc::apply(&world.store, &target, &preview.token, false).unwrap_err();
    assert!(error.contains("changed") && error.contains("Nothing was changed"), "{error}");
    assert_eq!(read(repo.path(), "t3.json"), "{\"scripts\": [{\"name\": \"Theirs\", \"command\": \"x\"}]}\n");
}

#[test]
fn two_windows_that_review_the_same_change_write_it_once() {
    let repo = repo("svc-two-windows");
    let mut world = world();
    ade_core::projects::add(&mut world.store, &repo.path().to_string_lossy()).unwrap();
    let target = Target::Project(repo.path().to_string_lossy().into_owned());
    let tokens: Vec<String> = (0..6).map(|_| review(&world, &target, &add(input("Test", "bun test"))).unwrap().token).collect();
    let resolved = service::resolve(&world.store, &target).unwrap();
    let results: Vec<Result<Snapshot, String>> = std::thread::scope(|scope| {
        let resolved = &resolved;
        let handles: Vec<_> = tokens.iter().map(|token| scope.spawn(move || service::apply(resolved, token, false))).collect();
        handles.into_iter().map(|handle| handle.join().unwrap()).collect()
    });
    assert_eq!(results.iter().filter(|result| result.is_ok()).count(), 1, "{results:?}");
    assert_eq!(read(repo.path(), "t3.json"), T3);
}

#[test]
fn saving_never_runs_the_script_and_never_approves_it() {
    let repo = repo("svc-never-runs");
    let mut world = world();
    ade_core::projects::add(&mut world.store, &repo.path().to_string_lossy()).unwrap();
    let target = Target::Project(repo.path().to_string_lossy().into_owned());
    let mut create = input("Install", &format!("touch {}/ran-create", repo.path().display()));
    create.run_on_worktree_create = true;
    let mut settle = input("Clean", &format!("touch {}/ran-settle", repo.path().display()));
    settle.run_on_settle = true;
    let approvals = world.store.root.join("script-approvals.json");
    for script in [create.clone(), settle.clone()] {
        let preview = review(&world, &target, &add(script)).unwrap();
        svc::apply(&world.store, &target, &preview.token, false).unwrap();
    }
    assert!(!repo.path().join("ran-create").exists() && !repo.path().join("ran-settle").exists());
    assert!(!approvals.exists(), "no approval was recorded");
    let snapshot = svc::snapshot(&world.store, &target).unwrap();
    assert!(snapshot.scripts.iter().all(|script| script.approval.as_ref().is_some_and(|approval| !approval.approved)), "{:?}", snapshot.scripts);
    assert_eq!(snapshot.setup.as_ref().map(|setup| (setup.file.as_str(), setup.approved)), Some(("t3.json", false)));
    // The user approves the text they saw; an edit afterwards makes it unapproved again.
    // Use Git's spelling of the repository path. Windows canonicalization adds a verbatim prefix.
    let real = ade_core::workspace::repo_of(repo.path()).unwrap();
    ade_core::workspace::approve(&world.store.root, &real, &settle.command).unwrap();
    let snapshot = svc::snapshot(&world.store, &target).unwrap();
    assert_eq!(snapshot.scripts.iter().find(|script| script.id == "clean").unwrap().approval.as_ref().map(|approval| approval.approved), Some(true));
    settle.command.push_str(" x");
    let preview = review(&world, &target, &update("clean", settle)).unwrap();
    let snapshot = svc::apply(&world.store, &target, &preview.token, false).unwrap();
    assert_eq!(snapshot.scripts.iter().find(|script| script.id == "clean").unwrap().approval.as_ref().map(|approval| approval.approved), Some(false));
}

#[test]
fn the_snapshot_lists_the_sources_the_actions_the_layout_and_why_nothing_can_be_saved() {
    let repo = repo("svc-snapshot");
    let mut world = world();
    put(repo.path(), "t3.json", "{");
    put(
        repo.path(),
        "agent.json",
        r#"{"scripts": {"setup": "make", "cleanup": "make clean"}, "worktree": {"branchPrefix": "x/", "shared": ["node_modules"]}, "commands": [{"name": "Dev", "command": "d"}]}"#,
    );
    ade_core::projects::add(&mut world.store, &repo.path().to_string_lossy()).unwrap();
    let snapshot = svc::snapshot(&world.store, &Target::Project(repo.path().to_string_lossy().into_owned())).unwrap();
    assert_eq!(snapshot.max_scripts, 50);
    assert_eq!(snapshot.sources.iter().map(|source| (source.file.as_str(), source.state)).collect::<Vec<_>>(), [("t3.json", SourceState::Broken), ("agent.json", SourceState::Ok)]);
    assert!(snapshot.write_blocked.as_deref().unwrap().contains("t3.json"));
    assert_eq!(snapshot.scripts.iter().map(|script| (script.id.as_str(), script.fields)).collect::<Vec<_>>(), [("dev", Fields::Basic)]);
    assert_eq!(snapshot.setup.as_ref().map(|setup| (setup.script.as_str(), setup.file.as_str())), Some(("make", "agent.json")));
    assert_eq!(snapshot.cleanup.as_ref().map(|setup| setup.script.as_str()), Some("make clean"));
    let worktree = snapshot.worktree.unwrap();
    assert_eq!((worktree.branch_prefix.as_str(), worktree.shared), ("x/", vec!["node_modules".to_string()]));
}

// ---- the contract with the window -----------------------------------------------------------------------------------

#[test]
fn the_results_have_the_shapes_the_page_expects() {
    let contract: serde_json::Value = serde_json::from_str(include_str!("contract.json")).unwrap();
    let repo = repo("contract");
    let mut world = world();
    put(repo.path(), "t3.json", "{\"scripts\": [{\"name\": \"Clean\", \"command\": \"rm -rf dist\", \"runOnSettle\": true}]}\n");
    put(repo.path(), "agent.json", r#"{"commands": [{"name": "Dev", "command": "bun dev"}], "scripts": {"setup": "make"}}"#);
    ade_core::projects::add(&mut world.store, &repo.path().to_string_lossy()).unwrap();
    let target = Target::Project(repo.path().to_string_lossy().into_owned());
    let snapshot = serde_json::to_value(svc::snapshot(&world.store, &target).unwrap()).unwrap();
    let preview = serde_json::to_value(review(&world, &target, &delete("clean")).unwrap()).unwrap();
    // Same keys, same kinds of value; the values themselves differ per machine.
    assert_eq!(shape(&snapshot), shape(&contract["snapshot"]), "snapshot");
    assert_eq!(shape(&preview), shape(&contract["preview"]), "preview");
    let change: Change = serde_json::from_value(contract["change"]["update"].clone()).unwrap();
    assert_eq!(change, update("test", input("Test", "bun test")));
    assert_eq!(serde_json::from_value::<Target>(contract["target"]["session"].clone()).unwrap(), Target::Session("s1".into()));
    assert_eq!(serde_json::from_value::<Target>(contract["target"]["project"].clone()).unwrap(), Target::Project("/p".into()));
}

/// The structure of a value: object keys and the kind of every leaf, arrays by their first element.
fn shape(value: &serde_json::Value) -> serde_json::Value {
    use serde_json::Value::*;
    match value {
        Object(map) => Object(map.iter().map(|(key, value)| (key.clone(), shape(value))).collect()),
        Array(items) => Array(items.first().map(shape).into_iter().collect()),
        String(_) => "string".into(),
        Number(_) => "number".into(),
        Bool(_) => "boolean".into(),
        Null => "null".into(),
    }
}
