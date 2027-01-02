//! The worktree a thread moves to when its agent asks (`crate::ipc::worktree_move`), on a branch the agent names.
use super::*;

/// The worktree the agent of a thread asks to move to.
pub(crate) struct Handoff {
    pub branch: String,
    /// Empty for the project's own start point, else its checked-out branch.
    pub base: String,
    /// From the remote's copy of `base`; `None` is the setting.
    pub from_origin: Option<bool>,
    pub setup: bool,
    /// Without it nothing of the repository runs: no setup script, no git hook, no layout command.
    pub full_access: bool,
}

pub(crate) struct Planned {
    pub prepared: Prepared,
    pub base: String,
    pub from_origin: bool,
    pub setup: &'static str,
}

/// Plans the worktree of thread `id` on a branch the agent named. Changes nothing, and blocks on git.
pub(crate) fn prepare_handoff(app: &AppHandle, project: &str, id: &str, asked: Handoff) -> Result<Planned, String> {
    valid_id(id)?;
    let dir = project_dir(project)?;
    let Context { root, layers, busy, .. } = context(app, project);
    plan_handoff(root, &dir, layers, &busy, id, asked)
}

fn plan_handoff(root: PathBuf, dir: &Path, mut layers: Layers, busy: &[PathBuf], id: &str, asked: Handoff) -> Result<Planned, String> {
    let repo = workspace::repo_of(dir).map_err(|_| "This project is not a git repository, so it has no worktrees.")?;
    if let Some(error) = plan::preview_branch(&repo, "", &asked.branch).error {
        return Err(error);
    }
    if let Some(on) = asked.from_origin {
        if !layers.project.is_object() {
            layers.project = serde_json::json!({});
        }
        layers.project["newWorktreesStartFromOrigin"] = on.into();
    }
    let view = plan::plan(&root, dir, &layers, &Pick::New { start_from: asked.base, prefix: None, repositories: Vec::new() }, id, busy)?;
    if !view.problems.is_empty() {
        return Err(view.problems.join(" "));
    }
    let custom_layout = workspace::custom::checked(&root, &repo, &layers, workspace::custom::CREATE)?.is_some();
    if custom_layout && !asked.full_access {
        return Err("This project creates its worktrees with a command of its own, which requires Full access.".into());
    }
    let from_origin = plan::check_start_ref(&repo, &view.start_from)?.remote.is_some();
    let runs = asked.setup && asked.full_access;
    let setup = match &view.setup {
        None => "no-script",
        Some(_) if !runs => "skipped",
        Some(script) if !script.approved => "needs-approval",
        Some(_) => "started",
    };
    let creation = Creation { repo, path: PathBuf::from(&view.path), name: id.to_owned(), start_from: view.start_from.clone(), branch: Some(asked.branch) };
    let job_root = root.clone();
    let work: Work = Box::new(move |control, log, emit| {
        let control = if runs { control.clone() } else { control.without_setup(asked.full_access) };
        job::finish(job::run(&creation, &job_root, &layers, None, &control, log, emit), log)
    });
    let prepared = Prepared { path: view.path, multi: false, custom_layout, root, work: Some(work) };
    Ok(Planned { prepared, base: view.start_from, from_origin, setup })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ade_core::workspace::{git, test_support};

    fn asked(branch: &str) -> Handoff {
        Handoff { branch: branch.into(), base: String::new(), from_origin: None, setup: true, full_access: true }
    }

    fn plan(repo: &Path, id: &str, asked: Handoff) -> Result<Planned, String> {
        plan_handoff(test_support::app_root(repo), repo, Layers::default(), &[], id, asked)
    }

    fn run(planned: Planned) -> Outcome {
        let work = planned.prepared.work.unwrap();
        work(&Control::default(), &mut Log::in_dir(&planned.prepared.root, "t"), &mut |_| {})
    }

    #[test]
    fn a_thread_moves_to_its_own_branch_and_unsaved_work_stays_where_it_was() {
        let repo = test_support::repo("handoff");
        std::fs::write(repo.join("draft.txt"), "unsaved").unwrap();
        let before = git(&repo, &["status", "--porcelain"]).unwrap();
        let planned = plan(&repo, "s1", asked("feat/x")).unwrap();
        assert_eq!((planned.base.as_str(), planned.from_origin, planned.setup), ("main", false, "no-script"));
        let path = PathBuf::from(&planned.prepared.path);
        assert!(matches!(run(planned), Outcome::Created { worktree, .. } if worktree.branch == "feat/x"));
        assert_eq!(git(&path, &["branch", "--show-current"]).unwrap(), "feat/x");
        assert!(!path.join("draft.txt").exists());
        assert_eq!(std::fs::read_to_string(repo.join("draft.txt")).unwrap(), "unsaved");
        assert_eq!(git(&repo, &["status", "--porcelain"]).unwrap(), before);
        assert_eq!(git(&repo, &["branch", "--show-current"]).unwrap(), "main");
        let refused = |id: &str, asked: Handoff| plan(&repo, id, asked).err().unwrap();
        assert!(refused("s2", asked("feat/x")).contains("already exists"));
        assert!(refused("s2", asked("--force")).contains("--force"));
        assert!(refused("s2", Handoff { base: "nowhere".into(), ..asked("feat/y") }).contains("nowhere"));
        assert!(refused("s1", asked("feat/y")).contains("already exists"), "the folder of a thread is its own");
    }

    #[test]
    fn a_script_runs_only_when_it_is_approved_and_the_thread_has_full_access() {
        let repo = test_support::repo("handoff-setup");
        std::fs::write(repo.join("agent.json"), r#"{"scripts": {"setup": "touch ran.txt"}}"#).unwrap();
        assert_eq!(plan(&repo, "s1", asked("a")).unwrap().setup, "needs-approval");
        workspace::approve(&test_support::app_root(&repo), &repo, "touch ran.txt").unwrap();
        for (id, full_access, setup, status) in [("s1", true, true, "started"), ("s2", false, true, "skipped"), ("s3", true, false, "skipped")] {
            let planned = plan(&repo, id, Handoff { full_access, setup, ..asked(id) }).unwrap();
            assert_eq!(planned.setup, status);
            let path = PathBuf::from(&planned.prepared.path);
            assert!(matches!(run(planned), Outcome::Created { setup_failure: None, .. }));
            assert_eq!(path.join("ran.txt").exists(), status == "started", "{id}");
        }
    }
}
