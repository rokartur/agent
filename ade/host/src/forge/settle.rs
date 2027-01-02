//! The sidebar needs only the sessions whose every linked pull request is closed. Keep this read separate from
//! the details card and the watches. A partial answer never stands in for a full link.
use std::collections::{BTreeMap, BTreeSet, btree_map::Entry};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use ade_core::sidebar::{Status, version};
use ade_core::store::{Section, SessionMeta, Store};
use serde::Deserialize;
use serde_json::Value;

use super::host::{self, Remote};
use super::run::{self, Cli, Program};
use super::{ForgeKind, ForgeSettings, Provider, Reach, blocking, settings};
use crate::ipc::Sessions;
use crate::shell::State;

/// The row the window saw. Only the store supplies paths and pull request numbers to the tools.
#[derive(Deserialize)]
pub struct LinkedPulls {
    pub(crate) id: String,
    project: String,
    cwd: String,
    version: String,
    numbers: Vec<u64>,
}

fn pulls(meta: &SessionMeta) -> impl Iterator<Item = u64> + '_ {
    meta.links.iter().filter(|(kind, _)| kind == "pr").map(|(_, number)| *number)
}

/// Also checked under the store lock at filing time. A turn can start or a link change in another window.
pub(crate) fn current(store: &Store, sessions: &Sessions, linked: &[LinkedPulls]) -> Vec<SessionMeta> {
    let busy = sessions.statuses(store.running());
    linked
        .iter()
        .filter_map(|row| {
            let meta = store.session(&row.id)?;
            let status = Status::of(&meta);
            (!meta.archived
                && !meta.working
                && meta.section == Section::Active
                && (!meta.title.is_empty() || meta.draft.is_empty())
                && !busy.contains_key(&row.id)
                && status != Status::Waiting
                && !meta.extra.get("sidebar").is_some_and(|s| s["autoSettle"] == "never")
                && meta.remote_host().is_none()
                && meta.project() == row.project
                && meta.cwd == row.cwd
                && version(&meta, status) == row.version
                && !row.numbers.is_empty()
                && !row.numbers.contains(&0)
                && pulls(&meta).eq(row.numbers.iter().copied()))
            .then_some(meta)
        })
        .collect()
}

static READS: Mutex<BTreeMap<String, Arc<AtomicBool>>> = Mutex::new(BTreeMap::new());

#[tauri::command]
pub fn forge_cancel_closed_pulls(ticket: String) {
    if let Some(cancel) = READS.lock().unwrap().get(&ticket) {
        cancel.store(true, Ordering::SeqCst);
    }
}

#[tauri::command]
pub async fn forge_closed_pulls(store: State<'_, Mutex<Store>>, sessions: State<'_, Sessions>, linked: Vec<LinkedPulls>, ticket: String) -> Result<Vec<String>, String> {
    if linked.is_empty() || linked.len() > 100 {
        return Ok(Vec::new());
    }
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut reads = READS.lock().unwrap();
        let Entry::Vacant(entry) = reads.entry(ticket.clone()) else { return Ok(Vec::new()) };
        entry.insert(cancel.clone());
    }
    let (root, rows) = {
        let store = store.lock().unwrap();
        (store.root.clone(), current(&store, &sessions, &linked))
    };
    let result = blocking(move || Ok((read(&Cli::default(), &root, &rows, &cancel), rows))).await;
    READS.lock().unwrap().remove(&ticket);
    let (mut ids, rows) = result?;
    let store = store.lock().unwrap();
    ids.retain(|id| rows.iter().any(|row| row.id == *id && store.session(id).is_some_and(|meta| meta.account == row.account)));
    Ok(ids)
}

/// Only batch an unambiguous github.com checkout. Multiple remotes, URL rewrites and gh's own default repository
/// all need the tool's normal resolution in that checkout. Ask Git in each worktree: its config can differ.
fn github(cli: &Cli, dir: &Path, settings: &ForgeSettings) -> Option<Remote> {
    if cli.var("GH_REPO").is_some() || cli.var("GH_HOST").is_some_and(|host| host != "github.com") || host::provider_of("github.com", settings) != Some(Provider::Github) {
        return None;
    }
    let pattern = r"^(remote\..*\.(url|pushurl|gh-resolved)|url\..*\.(insteadof|pushinsteadof))$";
    let config = run::git_ok(cli, dir, &["config", "--null", "--show-scope", "--get-regexp", pattern])?;
    let (key, url) = config.strip_prefix("local\0")?.strip_suffix('\0')?.split_once('\n')?;
    if !key.starts_with("remote.") || !key.ends_with(".url") {
        return None;
    }
    let path = ["https://github.com/", "git@github.com:", "ssh://git@github.com/"].iter().find_map(|prefix| url.strip_prefix(prefix))?;
    let remote = host::parse_remote(url)?;
    let valid = |s: &str| !matches!(s, "" | "." | "..") && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b));
    (path.strip_suffix(".git").unwrap_or(path) == remote.slug() && valid(&remote.owner) && valid(&remote.name)).then_some(remote)
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Repository<'a> {
    remote: Remote,
    /// Other hosts and ambiguous GitHub remotes must use their own checkout's reader.
    checkout: Option<&'a Path>,
}

/// Ask Git in every distinct worktree, at most four at a time. Only local configuration reads run in parallel.
fn repositories<'a>(cli: &Cli, settings: &ForgeSettings, rows: impl Iterator<Item = &'a SessionMeta>, cancel: &AtomicBool) -> BTreeMap<&'a Path, Repository<'a>> {
    let folders: BTreeSet<_> = rows.map(|row| Path::new(&row.cwd)).collect();
    let resolve = |dir: &'a Path| {
        if cancel.load(Ordering::SeqCst) {
            return None;
        }
        let (remote, checkout) = match github(cli, dir, settings) {
            Some(remote) => (remote, None),
            None => (host::repository_of(cli, dir, settings)?, Some(dir)),
        };
        let disabled = settings.hosts.iter().any(|entry| entry.disabled && entry.host.eq_ignore_ascii_case(&remote.host));
        (!disabled).then_some((dir, Repository { remote, checkout }))
    };
    if folders.len() < 2 {
        return folders.into_iter().filter_map(resolve).collect();
    }
    let folders: Vec<_> = folders.into_iter().collect();
    std::thread::scope(|scope| {
        let jobs = folders.chunks(folders.len().div_ceil(4)).map(|dirs| scope.spawn(move || dirs.iter().copied().filter_map(resolve).collect::<Vec<_>>())).collect::<Vec<_>>();
        jobs.into_iter().flat_map(|job| job.join().unwrap_or_default()).collect()
    })
}

fn read(cli: &Cli, root: &Path, rows: &[SessionMeta], cancel: &Arc<AtomicBool>) -> Vec<String> {
    let Ok(settings) = settings::load(root) else { return Vec::new() };
    let before = repositories(cli, &settings, rows.iter(), cancel);
    let mut groups = BTreeMap::new();
    for row in rows {
        if let Some(repo) = before.get(Path::new(&row.cwd)) {
            groups.entry((row.project(), &row.account, repo)).or_insert_with(Vec::new).push(row);
        }
    }
    let mut done = Vec::new();
    for ((_, _, repo), rows) in groups {
        if cancel.load(Ordering::SeqCst) {
            return Vec::new();
        }
        let dir = Path::new(&rows[0].cwd);
        let Ok(mut tool) = host::cli_for_remote(cli, dir, &settings, &repo.remote) else { continue };
        let provider = host::provider_of(&repo.remote.host, &settings).unwrap_or(Provider::Github);
        if matches!(provider, Provider::Github | Provider::Gitlab) {
            tool.cancel = Some(cancel.clone());
        }
        let numbers: BTreeSet<_> = rows.iter().flat_map(|row| pulls(row)).collect();
        let mut closed = BTreeSet::new();
        if let Some(dir) = repo.checkout {
            let repo = format!("{}/{}", repo.remote.host, repo.remote.slug()).to_lowercase();
            let reach = Reach { cli: tool, provider, settings: settings.clone(), repo };
            for n in numbers {
                if cancel.load(Ordering::SeqCst) {
                    return Vec::new();
                }
                if let Ok(item) = reach.one(dir, ForgeKind::PullRequests, n)
                    && closed_item(&item, n)
                    && (provider != Provider::Github || item["url"].as_str().is_some_and(|url| url.eq_ignore_ascii_case(&format!("https://{}/pull/{n}", reach.repo))))
                {
                    closed.insert(n);
                }
            }
        } else {
            // GraphQL Int is signed. A bad number is unknown and must not spoil its neighbours.
            let numbers: Vec<_> = numbers.into_iter().filter(|n| (1..=i32::MAX as u64).contains(n)).collect();
            for chunk in numbers.chunks(100) {
                if cancel.load(Ordering::SeqCst) {
                    return Vec::new();
                }
                closed.extend(batch(&tool, dir, &repo.remote, chunk));
            }
        }
        done.extend(rows.into_iter().filter(|row| pulls(row).all(|n| closed.contains(&n))));
    }

    // A worktree may have been repointed or a login changed while the host answered.
    let after = repositories(cli, &settings, done.iter().copied(), cancel);
    if cancel.load(Ordering::SeqCst) || settings::load(root).as_ref() != Ok(&settings) {
        return Vec::new();
    }
    done.into_iter().filter(|row| before.get(Path::new(&row.cwd)) == after.get(Path::new(&row.cwd))).map(|row| row.id.clone()).collect()
}

fn closed_item(item: &Value, number: u64) -> bool {
    item["number"] == number && matches!(item["state"].as_str(), Some("MERGED" | "CLOSED"))
}

fn batch(cli: &Cli, dir: &Path, remote: &Remote, numbers: &[u64]) -> Vec<u64> {
    let fields: String = numbers.iter().map(|n| format!("pr{n}:pullRequest(number:{n}){{number state}} ")).collect();
    let query = format!("query=query($owner:String!,$repo:String!){{repository(owner:$owner,name:$repo){{nameWithOwner {fields}}}}}");
    let args = ["api", "graphql", "--hostname=github.com", "-f", &format!("owner={}", remote.owner), "-f", &format!("repo={}", remote.name), "-f", &query];
    let Ok(output) = cli.run(Program::Gh, dir, &args, None, run::READ) else { return Vec::new() };
    answer(&remote.slug(), numbers, output.status.code(), &output.stdout)
}

fn answer(slug: &str, numbers: &[u64], code: Option<i32>, bytes: &[u8]) -> Vec<u64> {
    let Ok(reply) = serde_json::from_slice::<Value>(bytes) else { return Vec::new() };
    let repo = &reply["data"]["repository"];
    if reply.get("message").is_some() || !repo["nameWithOwner"].as_str().is_some_and(|name| name.eq_ignore_ascii_case(slug)) {
        return Vec::new();
    }
    // gh exits 1 even when only one alias was unavailable. Trust its siblings only for a named, null field.
    let unavailable = |error: &Value| {
        matches!(error["type"].as_str(), Some("NOT_FOUND" | "FORBIDDEN"))
            && error["path"]
                .as_array()
                .is_some_and(|path| path.len() == 2 && path[0] == "repository" && numbers.iter().any(|n| path[1] == format!("pr{n}") && repo.get(format!("pr{n}")).is_some_and(Value::is_null)))
    };
    match (code, reply.get("errors")) {
        (Some(0), None) => {}
        (Some(0 | 1), Some(Value::Array(errors))) if !errors.is_empty() && errors.iter().all(unavailable) => {}
        _ => return Vec::new(),
    }
    numbers.iter().copied().filter(|n| closed_item(&repo[format!("pr{n}")], *n)).collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn only_a_missing_alias_leaves_its_healthy_neighbors_usable() {
        let reply = json!({"data":{"repository":{"nameWithOwner":"Org/App","pr1":{"number":1,"state":"MERGED"},
            "pr2":null,"pr3":{"number":3,"state":"CLOSED"},"pr4":{"number":5,"state":"CLOSED"},"pr5":{"number":5,"state":"OPEN"}}}});
        let read = |reply: &Value, code| answer("org/app", &[1, 2, 3, 4, 5, 6], code, &serde_json::to_vec(reply).unwrap());
        assert_eq!(read(&reply, Some(0)), [1, 3]);
        for code in [None, Some(1), Some(130)] {
            assert!(read(&reply, code).is_empty());
        }
        let mut partial = reply.clone();
        for kind in ["NOT_FOUND", "FORBIDDEN"] {
            partial["errors"] = json!([{"type":kind,"path":["repository","pr2"]}]);
            assert_eq!(read(&partial, Some(1)), [1, 3]);
            assert!(read(&partial, None).is_empty());
        }
        for error in [json!({"type":"RATE_LIMITED","path":["repository","pr2"]}), json!({"type":"NOT_FOUND","path":["repository","pr1"]}), json!({"type":"FORBIDDEN"}), Value::Null] {
            partial["errors"] = json!([error]);
            assert!(read(&partial, Some(0)).is_empty());
        }
        assert!(answer("other/app", &[1], Some(0), reply.to_string().as_bytes()).is_empty());
        assert!(answer("org/app", &[1], Some(0), b"{").is_empty());
    }

    fn session(id: &str, dir: &Path, numbers: &[u64]) -> SessionMeta {
        SessionMeta { id: id.into(), project: "/project".into(), cwd: dir.to_string_lossy().into(), links: numbers.iter().map(|n| ("pr".into(), *n)).collect(), ..Default::default() }
    }

    #[test]
    fn filing_skips_a_changed_link_checkout_turn_or_host_and_a_busy_session() {
        let home = tempfile::tempdir().unwrap();
        let mut store = Store::open(home.path()).unwrap();
        let mut linked = Vec::new();
        let ids = ["unchanged", "unlinked", "added", "moved", "project", "turn", "remote", "never", "busy", "deleted"];
        for id in ids {
            let mut meta = session(id, home.path(), &[7]);
            linked.push(LinkedPulls { id: id.into(), project: meta.project.clone(), cwd: meta.cwd.clone(), version: version(&meta, Status::Idle), numbers: vec![7] });
            match id {
                "unlinked" => meta.links.clear(),
                "added" => meta.links.push(("pr".into(), 8)),
                "moved" => meta.cwd.push_str("/other"),
                "project" => meta.project.push_str("/elsewhere"),
                "turn" => meta.worked = 1,
                "remote" => meta.command = ["agent", "serve", "--on", "other"].map(String::from).to_vec(),
                "never" => {
                    meta.extra.insert("sidebar".into(), json!({"autoSettle":"never"}));
                }
                "deleted" => continue,
                _ => {}
            }
            store.save_session(meta).unwrap();
        }
        store.set_running("busy", true);
        let (app, _events) = crate::shell::app();
        app.manage(Mutex::new(store));
        app.manage(Sessions::default());
        let saved = crate::sidebar::views::sidebar_views_update(app, ids.map(String::from).to_vec(), Default::default(), Some(Section::Settled), None, None, Some(linked)).unwrap();
        assert_eq!(saved.into_iter().map(|s| s.id).collect::<Vec<_>>(), ["unchanged"]);
    }

    #[cfg(unix)]
    use super::super::tests::Lab;

    #[cfg(unix)]
    #[test]
    fn reads_once_for_two_worktrees_but_never_shares_a_number_across_repositories() {
        let lab = Lab::new();
        lab.init();
        lab.git(&["remote", "add", "origin", "git@github.com:team/app.git"]);
        let tree = lab.root.join("tree");
        lab.git(&["worktree", "add", "-q", "--detach", tree.to_str().unwrap()]);
        let other = lab.root.join("other");
        lab.git(&["init", "-q", other.to_str().unwrap()]);
        run::git(&lab.cli(), &other, &["remote", "add", "origin", "https://github.com/fork/app"]).unwrap();
        let mut settings = ForgeSettings::default();
        settings.repo_accounts.insert("github.com/team/app".into(), "work".into());
        settings::save(&lab.root, &settings).unwrap();
        lab.fake(
            "gh",
            &[
                ("auth token --hostname=github.com --user=work", "chosen-login\n", 0),
                (
                    "api graphql --hostname=github.com -f owner=team -f repo=app",
                    r#"{"data":{"repository":{"nameWithOwner":"team/app","pr7":{"number":7,"state":"MERGED"},"pr8":{"number":8,"state":"CLOSED"},"pr9":{"number":9,"state":"OPEN"}}}}"#,
                    0,
                ),
                ("api graphql --hostname=github.com -f owner=fork -f repo=app", r#"{"data":{"repository":{"nameWithOwner":"fork/app","pr7":{"number":7,"state":"OPEN"}}}}"#, 0),
            ],
        );
        let mut first = session("first", &lab.repo, &[7]);
        first.links.push(("issue".into(), 42));
        let rows = [first, session("second", &tree, &[7, 8]), session("open", &tree, &[7, 9]), session("missing", &tree, &[7, 10]), session("fork", &other, &[7])];
        let mut done = read(&lab.cli(), &lab.root, &rows, &Arc::default());
        done.sort();
        assert_eq!(done, ["first", "second"]);
        let calls = lab.calls("gh");
        assert_eq!(calls.len(), 3, "{calls:?}");
        assert!(calls.iter().any(|call| call == "auth token --hostname=github.com --user=work"));
        assert_eq!(calls.iter().filter(|s| s.starts_with("api graphql")).count(), 2);
        let team = calls.iter().find(|call| call.contains("owner=team")).unwrap();
        assert_eq!(team.matches("pr7:").count(), 1);
        assert!(!team.contains("42"));
    }

    #[cfg(unix)]
    #[test]
    fn keeps_separate_projects_and_agent_accounts_in_separate_requests() {
        let lab = Lab::new();
        lab.init();
        lab.git(&["remote", "add", "origin", "https://github.com/team/app"]);
        lab.fake("gh", &[("api graphql", r#"{"data":{"repository":{"nameWithOwner":"team/app","pr7":{"number":7,"state":"MERGED"}}}}"#, 0)]);
        let mut rows = ["a", "b", "c"].map(|id| session(id, &lab.repo, &[7]));
        rows[1].account = "work".into();
        rows[2].project = "/elsewhere".into();
        assert_eq!(read(&lab.cli(), &lab.root, &rows, &Arc::default()).len(), 3);
        assert_eq!(lab.calls("gh").len(), 3);
    }

    #[cfg(unix)]
    #[test]
    fn a_changed_origin_or_another_default_repository_cannot_settle_the_thread() {
        let lab = Lab::new();
        lab.init();
        lab.git(&["remote", "add", "origin", "https://github.com/team/app"]);
        let cli = lab.cli();
        lab.script(
            &cli.bin.as_ref().unwrap().join("gh"),
            r#"git remote set-url origin https://github.com/other/app
echo '{"data":{"repository":{"nameWithOwner":"team/app","pr7":{"number":7,"state":"MERGED"}}}}'"#,
        );
        let rows = [session("local", &lab.repo, &[7])];
        assert!(read(&cli, &lab.root, &rows, &Arc::default()).is_empty());
        assert_eq!(lab.git(&["remote", "get-url", "origin"]), "https://github.com/other/app");
        lab.git(&["remote", "add", "upstream", "https://github.com/team/app"]);
        lab.git(&["config", "remote.upstream.gh-resolved", "base"]);
        lab.fake("gh", &[("pr view 7", r#"{"state":"MERGED","number":7,"url":"https://github.com/team/app/pull/7"}"#, 0)]);
        assert!(read(&cli, &lab.root, &rows, &Arc::default()).is_empty());
        assert_eq!(lab.calls("gh").len(), 1);
        assert!(lab.calls("gh")[0].starts_with("pr view 7"));
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_chunk_does_not_retry_or_stop_the_next_one() {
        let lab = Lab::new();
        lab.init();
        lab.git(&["remote", "add", "origin", "https://github.com/team/app"]);
        lab.fake("gh", &[("api graphql", r#"{"data":{"repository":{"nameWithOwner":"team/app","pr101":{"number":101,"state":"CLOSED"}}}}"#, 0)]);
        std::fs::write(lab.cli().bin.unwrap().join("gh-answer-0.1"), "{").unwrap();
        let rows = [session("many", &lab.repo, &(1..=101).collect::<Vec<_>>()), session("last", &lab.repo, &[101])];
        assert_eq!(read(&lab.cli(), &lab.root, &rows, &Arc::default()), ["last"]);
        assert!(read(&lab.cli(), &lab.root, &rows, &Arc::new(AtomicBool::new(true))).is_empty());
        assert_eq!(lab.calls("gh").iter().map(|call| call.matches(":pullRequest(").count()).collect::<Vec<_>>(), [100, 1]);
    }

    #[cfg(unix)]
    #[test]
    fn gitlab_keeps_its_reader_and_a_disabled_host_stays_off() {
        let lab = Lab::new();
        lab.init();
        lab.git(&["remote", "add", "origin", "https://gitlab.com/team/app"]);
        lab.fake("glab", &[("api projects/:id/merge_requests/7", r#"{"iid":7,"state":"merged"}"#, 0)]);
        let rows = [session("local", &lab.repo, &[7])];
        assert_eq!(read(&lab.cli(), &lab.root, &rows, &Arc::default()), ["local"]);
        let mut settings = ForgeSettings::default();
        settings.hosts.push(super::super::ForgeHostSetting { host: "gitlab.com".into(), provider: Provider::Gitlab, disabled: true, ..Default::default() });
        settings::save(&lab.root, &settings).unwrap();
        assert!(read(&lab.cli(), &lab.root, &rows, &Arc::default()).is_empty());
        assert_eq!(lab.calls("glab").len(), 1);
        assert!(lab.calls("gh").is_empty());
    }
}
