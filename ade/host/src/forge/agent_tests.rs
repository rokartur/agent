//! The agent's pull request tools against a throwaway repository and a fake `gh`.
use std::cell::RefCell;

use serde_json::{Value, json};

use super::tests::Lab;
use super::{Desk, HOOKS_DECLINED, HOOKS_UNANSWERED, parse};
use crate::forge::settings::ForgeSettings;
use crate::forge::{Place, Provider, Reach};
use crate::ipc::app_approval::Reply;

fn desk(lab: &Lab) -> Desk {
    Desk {
        place: Place { dir: lab.repo.clone(), root: lab.root.clone() },
        reach: Reach { cli: lab.cli(), provider: Provider::Github, settings: ForgeSettings::default(), repo: "github.com/me/api".into() },
    }
}

/// A branch with one commit to push, and a hook that leaves a mark.
fn branch(lab: &Lab) {
    lab.init();
    lab.origin();
    lab.git(&["switch", "--quiet", "-c", "topic"]);
    lab.git(&["commit", "--quiet", "--allow-empty", "--message=second"]);
    hook(lab, "echo first >> ran.txt");
    lab.git(&["config", "hook.audit.command", "check it"]);
    lab.git(&["config", "hook.x.command.command", "check more"]);
    lab.fake("gh", &[("pr list", "[]", 0), ("pr create", "https://github.com/me/api/pull/9\n", 0), ("pr edit 9 --add-label=bug", "", 0)]);
}

fn hook(lab: &Lab, line: &str) {
    let path = lab.repo.join(".git/hooks/pre-push");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, format!("#!/bin/sh\n{line}\n")).unwrap();
    std::fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
}

fn create(lab: &Lab, full: bool, ask: impl Fn(Value) -> Reply) -> Result<Value, String> {
    desk(lab).create(parse(json!({"title": "Add", "body": "", "labels": ["bug"]})).unwrap(), full, ask, |_, _| {})
}

#[test]
fn below_full_access_a_push_with_hooks_waits_for_a_yes() {
    let lab = Lab::new();
    branch(&lab);
    for (reply, says) in [(Reply::Declined, HOOKS_DECLINED), (Reply::Unanswered, HOOKS_UNANSWERED)] {
        assert_eq!(create(&lab, false, |_| reply).unwrap_err(), says);
    }
    assert!(!lab.repo.join("ran.txt").exists() && lab.git(&["branch", "-r", "--list", "origin/topic"]).is_empty());
    assert!(lab.calls("gh").is_empty());
    let shown = RefCell::new(Vec::new());
    let opened = create(&lab, false, |hooks| {
        shown.borrow_mut().push(hooks);
        Reply::Allowed
    })
    .unwrap();
    assert_eq!(*shown.borrow(), [json!({"branch": "topic", "files": [".git/hooks/pre-push"], "commands": [{"name": "audit", "command": "check it"}, {"name": "x.command", "command": "check more"}]})]);
    assert_eq!((&opened["number"], &opened["created"], &opened["headBranch"]), (&json!(9), &json!(true), &json!("topic")));
    assert_eq!(std::fs::read_to_string(lab.repo.join("ran.txt")).unwrap(), "first\n");
}
