//! Updates of the agents' CLIs: who installed each (`install`), whether a newer version is out, and its installation
//! (`run`). A project cannot opt into automatic updates or supply package names, programs or flags.
use super::{Probes, catalog, grok, probe};
use crate::shell::AppHandle;
use crate::updates::tools;
use ade_core::{
    sidebar::Status,
    store::{Store, now_ms},
};
use install::{CLIS, Cli, Install, Machine, newest, numbers, recognise};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

mod install;
mod run;
#[cfg(test)]
mod tests;

static JOB: AtomicBool = AtomicBool::new(false);
/// Why the last job as a whole did nothing, for a computer that started it over a link and asks later.
static PROBLEM: Mutex<String> = Mutex::new(String::new());
const DAY: u64 = 86_400_000;
const BUSY: &str = "A provider update check is already running.";
const OFF: &str = "Provider updates are turned off.";
const WAIT: &str = "Finish running turns and pending approvals before updating.";
const CHANGED: &str = "The release changed. Check again before installing.";
const FILE: &str = "agent-updates.json";

/// One agent's CLI as the page lists it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct Row {
    pub id: String,
    pub name: String,
    /// Its npm package, or its program where it has none.
    pub package: String,
    pub current: String,
    pub source: String,
    /// The app can install its updates.
    pub installs: bool,
    /// When its newest version was last asked for, in milliseconds.
    pub checked: u64,
    /// A newer version the app can install.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latest: Option<String>,
    /// A newer version that only the user can install, with `command`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub newer: Option<String>,
    pub command: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub published: Option<u64>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub updated: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// The one check or update that runs at a time; over once dropped.
struct Job;

impl Job {
    fn take() -> Result<Self, String> {
        if JOB.swap(true, Ordering::AcqRel) { Err(BUSY.into()) } else { Ok(Self) }
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        JOB.store(false, Ordering::Release);
    }
}

fn locked(store: &Store) -> bool {
    store.locked(&["providers"]) || store.locked(&["agents"]) || store.locked(&["providerMaintenance"])
}
fn values(store: &Store) -> Value {
    let user = store.layers("").user;
    let layer = store.policy.settings.get("providerMaintenance").filter(|p| !p.is_null()).unwrap_or(&user["providerMaintenance"]);
    let checks = layer["checks"] != false;
    let skip: Vec<&str> = CLIS.iter().map(|cli| cli.id).filter(|id| layer["skip"].as_array().is_some_and(|skip| skip.iter().any(|known| known == id))).collect();
    json!({"checks":checks,"automatic":checks && !locked(store) && layer["automatic"]==true,"seconds":layer["seconds"].as_u64().unwrap_or(0),"skip":skip,"locked":locked(store)})
}
pub(super) fn checks(store: &Store) -> bool {
    values(store)["checks"] == true
}

fn save(store: &mut Store, request: &Value) -> Result<Value, String> {
    if locked(store) {
        return Err(store.policy.manages("provider updates"));
    }
    let now = values(store);
    let enabled = request["checks"].as_bool().ok_or("Choose whether to check for updates.")?;
    let automatic = enabled && request["automatic"] == true;
    if automatic && now["automatic"] != true && request["confirmed"] != true {
        return Err("Confirm automatic updates of the agents.".into());
    }
    let seconds = request["seconds"].as_u64().filter(|v| matches!(v, 0 | 60 | 300 | 900 | 3600)).ok_or("Choose a supported interval.")?;
    let skip = if request["skip"].is_null() { &now["skip"] } else { &request["skip"] };
    if !skip.as_array().is_some_and(|skip| skip.iter().all(|id| CLIS.iter().any(|cli| id == cli.id))) {
        return Err("Choose agents from the list.".into());
    }
    store.set_key(None, &["providerMaintenance"], Some(json!({"checks":enabled,"automatic":automatic,"seconds":seconds,"skip":skip})))?;
    Ok(values(store))
}

/// What a request changes, for a link to be judged by: nothing, something any link that changes settings may, or what
/// runs on this computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weight {
    Reads,
    Any,
    Full,
}

pub fn weight(request: &Value) -> Option<Weight> {
    match request["action"].as_str()? {
        "read" | "rows" => Some(Weight::Reads),
        "check" => Some(Weight::Any),
        // Off needs no more than any change does; on, or kept on with other agents, starts installers.
        "save" if request["automatic"] != true => Some(Weight::Any),
        "save" | "update" => Some(Weight::Full),
        _ => None,
    }
}

/// Whether an automatic update is due: a day after the version came out or, where that is not known, after it was first
/// seen, and once more a day after a failure.
fn due(now: u64, released: Option<u64>, previous: &Value, latest: &str) -> bool {
    let day_since = |at: Option<u64>| at.is_some_and(|at| now.saturating_sub(at) >= DAY);
    let seen = (previous["version"] == latest).then(|| previous["at"].as_u64()).flatten();
    match previous["attempts"].as_u64().filter(|_| previous["version"] == latest) {
        None | Some(0) => day_since(released.or(seen)),
        Some(1) => day_since(seen),
        Some(_) => false,
    }
}

fn free(app: &AppHandle, store: &Store) -> bool {
    store.running().is_empty() && !app.state::<crate::ipc::Sessions>().statuses(store.running()).values().any(|status| matches!(status, Status::Working | Status::Starting | Status::NeedsYou))
}
fn allowed(store: &Store, automatic: bool) -> Result<(), String> {
    let prefs = values(store);
    if locked(store) {
        return Err(store.policy.manages("provider updates"));
    }
    if prefs["checks"] != true || (automatic && prefs["automatic"] != true) {
        return Err(OFF.into());
    }
    Ok(())
}

/// The CLIs of the providers that are turned on, each at the program the provider starts.
fn present(store: &Store) -> Vec<(&'static Cli, PathBuf)> {
    let providers = catalog::view(store).providers;
    let of = |cli: &'static Cli| {
        let mut used = providers.iter().filter(|provider| provider.enabled && cli.providers.contains(&provider.id.as_str()));
        used.find_map(|provider| {
            let named = Path::new(&provider.program).file_stem().is_some_and(|stem| stem == cli.program);
            // The ACP bridge signs in through Claude Code.
            let program = if named { provider.program.as_str() } else { (provider.id == "claudeAgent").then_some(cli.program)? };
            catalog::locate(program)
        })
        .map(|path| (cli, path))
    };
    CLIS.iter().filter_map(of).collect()
}

fn rows(root: &Path) -> Vec<Row> {
    std::fs::read(root.join(FILE)).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

/// Keeps `changed` among the rows from before, in the order of `CLIS`.
fn keep(root: &Path, changed: &[Row]) {
    let mut all = rows(root);
    all.retain(|row| !changed.iter().any(|new| new.id == row.id));
    all.extend(changed.iter().cloned());
    write(root, all);
}

fn write(root: &Path, mut all: Vec<Row>) {
    all.sort_by_key(|row| CLIS.iter().position(|cli| cli.id == row.id).unwrap_or(CLIS.len()));
    let text = serde_json::to_string(&all).expect("rows are plain data");
    if let Err(error) = crate::environments::config::write_private(&root.join(FILE), &text) {
        eprintln!("ade: {error}");
    }
}

fn fetch(url: &str) -> Result<String, String> {
    let curl = tools::tool(if cfg!(windows) { "curl.exe" } else { "curl" })?;
    let limits = ["--max-time", "20", "--max-filesize", "1048576"];
    let options = ["-q", "--fail", "--silent", "--location", "--proto", "=https", "--proto-redir", "=https"];
    let out = curl.command().args(options).args(limits).arg(url).stdin(Stdio::null()).stderr(Stdio::null()).output().map_err(|error| error.to_string())?;
    if !out.status.success() {
        return Err("The newest version could not be read. Check the connection.".into());
    }
    String::from_utf8(out.stdout).map_err(|_| "The newest version could not be read.".into())
}

/// Runs `work` with this computer's programs and network.
fn here<T>(root: &Path, work: impl FnOnce(&Machine) -> T) -> T {
    let home = std::env::home_dir().unwrap_or_default();
    work(&Machine {
        home: &home,
        root,
        locate: &catalog::locate,
        var: &|name| std::env::var(name).ok().filter(|value| !value.is_empty()),
        run: &|program, args, env, limit| probe::run_at(root, program, args, env, limit),
        fetch: &fetch,
    })
}

/// One CLI with how it got here, its version and the newest one.
fn look(cli: &Cli, path: &Path, machine: &Machine) -> (Install, run::State, Row) {
    let install = recognise(cli, path, machine);
    let state = run::state(path, &install, machine);
    let mut row = Row {
        id: cli.id.into(),
        name: cli.name.into(),
        package: if cli.package.is_empty() { cli.program } else { cli.package }.into(),
        current: state.version.clone(),
        source: install.source.into(),
        installs: install.update.is_some(),
        checked: now_ms(),
        command: install.command.clone(),
        ..Row::default()
    };
    match newest(&install.feed, machine) {
        Ok(Some(released)) if numbers(&state.version).is_some_and(|current| numbers(&released.version).is_some_and(|next| next > current)) => {
            row.published = released.at;
            *(if install.update.is_some() { &mut row.latest } else { &mut row.newer }) = Some(released.version);
        }
        Ok(_) => {}
        Err(error) => row.error = Some(ade_core::log::redact(&error)),
    }
    (install, state, row)
}

type Looked = (&'static Cli, PathBuf, Install, run::State, Row);

fn look_at(clis: Vec<(&'static Cli, PathBuf)>, machine: &Machine) -> Vec<Looked> {
    std::thread::scope(|scope| {
        let asked: Vec<_> = clis
            .into_iter()
            .map(|(cli, path)| {
                scope.spawn(move || {
                    let (install, state, row) = look(cli, &path, machine);
                    (cli, path, install, state, row)
                })
            })
            .collect();
        asked.into_iter().map(|asked| asked.join().expect("a check does not panic")).collect()
    })
}

fn execute(app: &AppHandle, request: &Value) -> Result<Vec<Row>, String> {
    let automatic = request["action"] == "auto";
    let manual = request["action"] == "update";
    if manual && request["confirmed"] != true {
        return Err("Confirm the listed updates.".into());
    }
    let state = app.state::<Mutex<Store>>();
    let (root, mut clis, bundled) = {
        let store = state.lock().unwrap();
        allowed(&store, automatic)?;
        if !free(app, &store) {
            if manual {
                return Err(WAIT.into());
            }
            if automatic {
                return Ok(Vec::new());
            }
        }
        (store.root.clone(), present(&store), grok::installed(&store))
    };
    if manual {
        clis.retain(|(cli, _)| request["versions"][cli.id].is_string());
    }
    here(&root, |machine| {
        let looked = look_at(clis, machine);
        let mut done: Vec<Row> = looked.iter().map(|(.., row)| row.clone()).collect();
        if manual {
            keep(&root, &done);
        } else {
            if bundled {
                done.push(Row {
                    id: "cursor".into(),
                    name: "Grok Build".into(),
                    package: "@cursor/sdk".into(),
                    current: grok::version().into(),
                    source: "Agent".into(),
                    checked: now_ms(),
                    ..Row::default()
                });
            }
            write(&root, done.clone());
        }
        if manual || automatic {
            for looked in looked {
                if let Some(row) = install_one(app, request, looked, machine)? {
                    keep(&root, std::slice::from_ref(&row));
                    done.retain(|known| known.id != row.id);
                    done.push(row);
                }
            }
        }
        if manual && done.is_empty() { Err("No selected update remains available. Check again.".into()) } else { Ok(done) }
    })
}

/// Installs the update of one CLI that was asked for, or that is due. None when there is none.
fn install_one(app: &AppHandle, request: &Value, (cli, path, install, seen, mut row): Looked, machine: &Machine) -> Result<Option<Row>, String> {
    let automatic = request["action"] == "auto";
    let Some(latest) = row.latest.clone() else { return Ok(None) };
    let state = app.state::<Mutex<Store>>();
    let skipped = |store: &Store| values(store)["skip"].as_array().is_some_and(|skip| skip.iter().any(|id| id == cli.id));
    if automatic && skipped(&state.lock().unwrap()) {
        return Ok(None);
    }
    let held = run::in_use(&install);
    // An earlier update of this run took its time: what is replaced is what was looked at.
    let moved = run::state(&path, &recognise(cli, &path, machine), machine) != seen;
    let refused = {
        let mut store = state.lock().unwrap();
        if let Err(off) = allowed(&store, automatic) {
            Some(off)
        } else if !free(app, &store) {
            Some(WAIT.to_string())
        } else if moved || !present(&store).iter().any(|(known, at)| known.id == cli.id && at == &path) || (!automatic && request["versions"][cli.id] != latest.as_str()) {
            Some(CHANGED.to_string())
        } else if let Some(held) = held {
            Some(format!("{} is in use. Close what runs it and try again.", held.file_name().unwrap_or_default().to_string_lossy()))
        } else if automatic && !attempt(&mut store, cli.id, &latest, row.published)? {
            return Ok(None);
        } else {
            None
        }
    };
    match refused {
        // Nothing was tried, so the next automatic round looks again.
        Some(_) if automatic => return Ok(None),
        Some(refused) => row.error = Some(refused),
        None => match run::update(cli, &path, &install, &seen, &latest, machine) {
            Ok(version) => {
                row = Row { current: version, latest: None, published: None, updated: true, ..row };
                app.state::<Probes>().statuses.lock().unwrap().retain(|(key, _), _| !cli.providers.contains(&key.as_str()));
            }
            Err(error) => row.error = Some(error),
        },
    }
    Ok(Some(row))
}

/// Whether the automatic update of `id` to `latest` is due, and notes the attempt when it is.
fn attempt(store: &mut Store, id: &str, latest: &str, published: Option<u64>) -> Result<bool, String> {
    let now = now_ms();
    let previous = store.layers("").user["providerUpdateAttempts"][id].clone();
    let due = due(now, published, &previous, latest);
    let same = previous["version"] == latest;
    if due || !same {
        let attempts = u64::from(due) + previous["attempts"].as_u64().filter(|_| same).unwrap_or(0);
        store.set_key(None, &["providerUpdateAttempts", id], Some(json!({"attempts":attempts,"at":now,"version":latest})))?;
    }
    Ok(due)
}

fn start(app: &AppHandle, request: &Value, _job: Job) -> Result<Vec<Row>, String> {
    PROBLEM.lock().unwrap().clear();
    let done = execute(app, request);
    *PROBLEM.lock().unwrap() = done.as_ref().err().cloned().unwrap_or_default();
    done
}

/// Answers a request of this window, or of a linked computer whose rights were checked. `later` starts long work and
/// answers at once: the other computer asks for the rows until it is done.
pub(crate) fn answer(app: &AppHandle, request: &Value, later: bool) -> Result<Value, String> {
    match request["action"].as_str() {
        Some("read") => Ok(values(&app.state::<Mutex<Store>>().lock().unwrap())),
        Some("rows") => {
            let root = app.state::<Mutex<Store>>().lock().unwrap().root.clone();
            Ok(json!({"busy": JOB.load(Ordering::Acquire), "problem": *PROBLEM.lock().unwrap(), "rows": rows(&root)}))
        }
        Some("save") => {
            let saved = save(&mut app.state::<Mutex<Store>>().lock().unwrap(), request)?;
            app.state::<Probes>().statuses.lock().unwrap().clear();
            Ok(saved)
        }
        Some("check" | "update") if later => {
            let (app, request, job) = (app.clone(), request.clone(), Job::take()?);
            std::thread::spawn(move || start(&app, &request, job));
            Ok(json!({}))
        }
        Some("check" | "auto" | "update") => start(app, request, Job::take()?).map(|rows| json!(rows)),
        _ => Err("Unknown provider maintenance action.".into()),
    }
}

/// `agent serve` has no window whose page asks for the automatic updates, so the host does.
pub(crate) fn repeat(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_secs(3600));
            let automatic = values(&app.state::<Mutex<Store>>().lock().unwrap())["automatic"] == true;
            if automatic && let Err(error) = answer(&app, &json!({"action": "auto"}), false) {
                eprintln!("ade: agent updates: {}", ade_core::log::redact(&error));
            }
        }
    });
}

#[tauri::command]
pub async fn provider_maintenance(app: AppHandle, request: Value) -> Result<Value, String> {
    let work = move || match request["host"].as_str() {
        Some(host) => crate::linked_hosts::agent_updates(&app, host, &request),
        None => answer(&app, &request, false),
    };
    crate::shell::task::spawn_blocking(work).await.map_err(|e| e.to_string())?
}
