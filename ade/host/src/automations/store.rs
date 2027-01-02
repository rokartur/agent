//! The automations' files, all under `<app data>/automations/` and nowhere else: `tasks.json`, `runs.json`,
//! `settings.json`, `secrets.json` (webhook tokens and signing secrets), `state.json` (seen keys and held requests),
//! `deliveries/<task>.json` and the `workflows/` scripts. Every write goes through a temporary file and a rename and
//! is readable by the user only. A file this version cannot read is an error and is never written over.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use ade_core::store::{edit_guard, read_json, write_json};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::model::{Delivery, Run, Settings, Task};
use super::webhook::Request;

pub const DIR: &str = "automations";
/// Deliveries kept per task.
pub const DELIVERIES_KEPT: usize = 50;
/// The most of a request body the Deliveries list keeps.
pub const BODY_KEPT: usize = 64 * 1024;

/// A webhook task's address token and, when it checks signatures, the secret.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Secret {
    pub token: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secret: Option<String>,
}

/// A request held for its coalesce window.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Held {
    pub task: String,
    /// The rendered key's hash.
    pub key: String,
    pub fire_at: u64,
    pub delivery: String,
    pub method: String,
    pub path: String,
    pub query: String,
    pub headers: Vec<(String, String)>,
    /// Base64, as a body need not be text.
    pub body: String,
}

impl Held {
    pub fn request(&self) -> Request {
        use base64::Engine as _;
        Request {
            method: self.method.clone(),
            path: self.path.clone(),
            query: self.query.clone(),
            headers: self.headers.clone(),
            body: base64::engine::general_purpose::STANDARD.decode(&self.body).unwrap_or_default(),
        }
    }

    pub fn hold(task: &str, key: String, fire_at: u64, delivery: String, request: &Request) -> Held {
        use base64::Engine as _;
        Held {
            task: task.to_string(),
            key,
            fire_at,
            delivery,
            method: request.method.clone(),
            path: request.path.clone(),
            query: request.query.clone(),
            headers: request.headers.clone(),
            body: base64::engine::general_purpose::STANDARD.encode(&request.body),
        }
    }
}

/// What must outlive a restart besides the tasks and runs.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Memory {
    #[serde(default)]
    pub workflow_store: BTreeMap<String, Value>,
    #[serde(default)]
    pub signals: Vec<Signal>,
    /// Per task, the hash of each duplicate key seen and when it may be forgotten.
    #[serde(default)]
    pub seen: BTreeMap<String, BTreeMap<String, u64>>,
    /// Each tracker keeps the last ten minutes of successful polling, or the commits whose checks it told of.
    #[serde(default)]
    pub trackers: BTreeMap<String, TrackerCursor>,
    #[serde(default)]
    pub held: Vec<Held>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TrackerCursor {
    pub after: u64,
    pub delivered: BTreeMap<String, u64>,
    /// The last look failed, which the task shows as its error.
    #[serde(default)]
    pub failed: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Signal {
    pub workflow: String,
    pub channel: String,
    pub payload: Value,
    pub expires: u64,
    #[serde(default)]
    pub untrusted: bool,
}

#[derive(Clone, Debug)]
pub struct Files {
    dir: PathBuf,
}

impl Files {
    pub fn new(root: &Path) -> Files {
        Files { dir: root.join(DIR) }
    }

    pub fn workflows(&self) -> PathBuf {
        self.dir.join("workflows")
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    fn deliveries_path(&self, task: &str) -> PathBuf {
        self.dir.join("deliveries").join(format!("{task}.json"))
    }

    /// The folder, made for the user alone.
    pub fn prepare(&self, dir: &Path) -> Result<(), String> {
        std::fs::create_dir_all(dir).map_err(|error| format!("Cannot create {}: {error}", dir.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
        }
        Ok(())
    }

    fn load<T: DeserializeOwned + Default>(&self, name: &str) -> Result<T, String> {
        read_json(&self.path(name)).map(Option::unwrap_or_default).map_err(|error| format!("{error}. Agent left the file unchanged; automations stay off until it reads."))
    }

    fn save<T: Serialize>(&self, name: &str, value: &T) -> Result<(), String> {
        self.prepare(&self.dir)?;
        write_json(&self.path(name), &serde_json::to_value(value).map_err(|error| error.to_string())?)
    }

    /// Writes a list of records with an `id`, keeping the fields a newer Agent added to a record that is still there.
    fn save_records<T: Serialize>(&self, name: &str, records: &[T]) -> Result<(), String> {
        self.prepare(&self.dir)?;
        let path = self.path(name);
        let _guard = edit_guard(&path)?;
        let existing = read_json::<Vec<Value>>(&path)?.unwrap_or_default();
        let mut by_id = HashMap::with_capacity(existing.len());
        for saved in &existing {
            // Keep the first match. Indexing a missing id still yields JSON null.
            by_id.entry(&saved["id"]).or_insert(saved);
        }
        let mut next = Vec::with_capacity(records.len());
        for record in records {
            let mut fields = serde_json::to_value(record).map_err(|error| error.to_string())?;
            if let Some(Value::Object(saved)) = by_id.get(&fields["id"])
                && let Value::Object(current) = &mut fields
            {
                for (key, value) in saved {
                    if !current.contains_key(key) {
                        current.insert(key.clone(), value.clone());
                    }
                }
            }
            next.push(fields);
        }
        // Release the old history before write_json allocates the formatted copy.
        drop(by_id);
        drop(existing);
        write_json(&path, &Value::Array(next))
    }

    pub fn tasks(&self) -> Result<Vec<Task>, String> {
        self.load("tasks.json")
    }

    pub fn save_tasks(&self, tasks: &[Task]) -> Result<(), String> {
        self.save_records("tasks.json", tasks)
    }

    pub fn runs(&self) -> Result<Vec<Run>, String> {
        self.load("runs.json")
    }

    pub fn save_runs(&self, runs: &[Run]) -> Result<(), String> {
        self.save_records("runs.json", runs)
    }

    pub fn settings(&self) -> Result<Settings, String> {
        self.load("settings.json")
    }

    pub fn save_settings(&self, settings: &Settings) -> Result<(), String> {
        let path = self.path("settings.json");
        self.prepare(&self.dir)?;
        let _guard = edit_guard(&path)?;
        let mut saved = read_json::<Value>(&path)?.unwrap_or(Value::Null);
        let fields = serde_json::to_value(settings).map_err(|error| error.to_string())?;
        match (&mut saved, &fields) {
            (Value::Object(saved), Value::Object(fields)) => saved.extend(fields.clone()),
            _ => saved = fields,
        }
        write_json(&path, &saved)
    }

    pub fn secrets(&self) -> Result<BTreeMap<String, Secret>, String> {
        self.load("secrets.json")
    }

    pub fn save_secrets(&self, secrets: &BTreeMap<String, Secret>) -> Result<(), String> {
        self.save("secrets.json", secrets)
    }

    pub fn memory(&self) -> Result<Memory, String> {
        self.load("state.json")
    }

    pub fn save_memory(&self, memory: &Memory) -> Result<(), String> {
        self.save("state.json", memory)
    }

    /// Newest first.
    pub fn deliveries(&self, task: &str) -> Result<Vec<Delivery>, String> {
        Ok(read_json(&self.deliveries_path(task))?.unwrap_or_default())
    }

    pub fn record_delivery(&self, delivery: Delivery) -> Result<(), String> {
        let path = self.deliveries_path(&delivery.task);
        self.prepare(&self.dir)?;
        self.prepare(&self.dir.join("deliveries"))?;
        let _guard = edit_guard(&path)?;
        let mut kept: Vec<Delivery> = read_json(&path)?.unwrap_or_default();
        kept.retain(|saved| saved.id != delivery.id);
        kept.insert(0, delivery);
        kept.truncate(DELIVERIES_KEPT);
        write_json(&path, &serde_json::to_value(kept).map_err(|error| error.to_string())?)
    }

    pub fn forget_deliveries(&self, task: &str) {
        let path = self.deliveries_path(task);
        let _ = std::fs::remove_file(&path);
        let mut lock = path.into_os_string();
        lock.push(".lock");
        let _ = std::fs::remove_file(lock);
    }
}

/// Writes `text` to `path` through a temporary sibling and a rename, so a crash leaves the old file or the new one.
pub fn write_text(path: &Path, text: &str, replace: bool) -> Result<(), String> {
    use std::io::Write as _;
    let failed = |error: std::io::Error| format!("Cannot save {}: {error}. The file on disk is unchanged. Check disk space and permissions, then save again.", path.display());
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{}.tmp", super::crypto::random_hex(6)));
    let temporary = path.with_file_name(name);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let written = options.open(&temporary).and_then(|mut file| file.write_all(text.as_bytes()).and_then(|_| file.sync_all())).and_then(|_| {
        if replace {
            return std::fs::rename(&temporary, path);
        }
        // Atomic create-if-absent, even when another editor saved after our existence check.
        std::fs::hard_link(&temporary, path)?;
        let _ = std::fs::remove_file(&temporary);
        Ok(())
    });
    if let Err(error) = written {
        let _ = std::fs::remove_file(&temporary);
        return Err(failed(error));
    }
    Ok(())
}

#[cfg(test)]
pub fn scratch(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("ade-t3-automations-{name}-{}-{}", std::process::id(), super::crypto::random_hex(4)));
    std::fs::create_dir_all(&root).unwrap();
    root
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::automations::model::{SendMode, TaskStatus, ThreadMode, Trigger};
    use serde_json::json;

    fn task(id: &str) -> Task {
        Task {
            id: id.into(),
            title: "Nightly".into(),
            prompt: "Check".into(),
            enabled: true,
            trigger: Trigger::Interval { every_ms: 60_000 },
            project: String::new(),
            command: Vec::new(),
            workspace: None,
            model: String::new(),
            effort: String::new(),
            thread: None,
            thread_mode: ThreadMode::NewThread,
            send_mode: SendMode::Queue,
            workflow: None,
            concurrency: None,
            time_zone: String::new(),
            bot: String::new(),
            source: String::new(),
            skip_missed: false,
            max_mode: String::new(),
            postponed: None,
            created_at: 1,
            updated_at: 1,
            anchor: 1,
            last_run_at: None,
            last_status: TaskStatus::Never,
            last_error: None,
            run_count: 0,
        }
    }

    #[test]
    fn everything_is_written_under_the_automations_folder_for_the_user_alone() {
        let root = scratch("files");
        let files = Files::new(&root);
        files.save_tasks(&[task("a")]).unwrap();
        files.save_settings(&Settings::default()).unwrap();
        files.save_secrets(&BTreeMap::from([("a".to_string(), Secret { token: "t".into(), secret: Some("s".into()) })])).unwrap();
        files.save_memory(&Memory::default()).unwrap();
        let entries: Vec<String> = std::fs::read_dir(&root).unwrap().map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(entries, ["automations"], "nothing beside the folder");
        assert_eq!(files.tasks().unwrap(), [task("a")]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(&root.join("automations")), 0o700);
            assert_eq!(mode(&root.join("automations/secrets.json")), 0o600);
            assert_eq!(mode(&root.join("automations/tasks.json")), 0o600);
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn saving_runs_keeps_newer_fields_from_the_first_match_in_the_requested_order() {
        let root = scratch("save-runs");
        let files = Files::new(&root);
        let path = files.path("runs.json");
        let run = |id: &str, title: &str| {
            serde_json::from_value::<Run>(json!({"id": id, "task": "t", "title": title, "cause": "manual", "status": "succeeded", "prompt": "Check", "created_at": 1})).unwrap()
        };
        files.save_runs(&[run("a", "Old"), run("b", "Other"), run("gone", "Delete")]).unwrap();
        let runs = [run("b", "Other"), run("a", "Changed"), run("new", "New"), run("a", "Again")];

        // A newer Agent edited the file after the runs were loaded.
        let mut disk = read_json::<Vec<Value>>(&path).unwrap().unwrap();
        disk[0]["future"] = json!({"steps": [1, null, "done"]});
        disk[1]["future"] = json!(false);
        disk.push(json!({"id": "a", "future": "later duplicate", "other": true}));
        write_json(&path, &Value::Array(disk)).unwrap();
        files.save_runs(&runs).unwrap();
        assert_eq!(files.runs().unwrap(), runs);
        let mut expected = serde_json::to_value(&runs).unwrap();
        expected[0]["future"] = json!(false);
        for index in [1, 3] {
            expected[index]["future"] = json!({"steps": [1, null, "done"]});
        }
        assert_eq!(read_json::<Value>(&path).unwrap().unwrap(), expected);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn saving_records_matches_json_ids_without_coercing_them_to_strings() {
        let root = scratch("record-ids");
        let files = Files::new(&root);
        let name = "tasks.json";
        let old = json!([
            {"missing": true}, {"id": null, "later": true},
            {"id": 1, "number": true}, {"id": "1", "string": true}, {"id": [1], "array": true}
        ]);
        files.save_records(name, old.as_array().unwrap()).unwrap();
        let records = json!([{"id": "1"}, {"id": 1}, {"id": [1]}, {}, {"id": null}, false]);
        files.save_records(name, records.as_array().unwrap()).unwrap();
        let saved = read_json::<Value>(&files.path(name)).unwrap().unwrap();
        let expected = json!([
            {"id": "1", "string": true}, {"id": 1, "number": true}, {"id": [1], "array": true},
            {"missing": true}, {"id": null, "missing": true}, false
        ]);
        assert_eq!(saved, expected);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn saving_tasks_respects_the_lock_and_leaves_unreadable_files_and_stale_temporaries_alone() {
        let root = scratch("save-tasks");
        let files = Files::new(&root);
        let path = files.path("tasks.json");
        files.save_tasks(&[task("a")]).unwrap();
        let guard = edit_guard(&path).unwrap();
        assert!(files.save_tasks(&[]).unwrap_err().contains("Cannot lock"));
        assert_eq!(files.tasks().unwrap(), [task("a")]);
        drop(guard);
        for invalid in ["[{", "{}"] {
            std::fs::write(&path, invalid).unwrap();
            assert!(files.save_tasks(&[]).is_err());
            assert_eq!(std::fs::read_to_string(&path).unwrap(), invalid);
        }
        std::fs::write(&path, "[]").unwrap();
        let stale = files.path("tasks.json.tmp");
        std::fs::write(&stale, "stale").unwrap();
        files.save_tasks(&[task("b")]).unwrap();
        assert_eq!(files.tasks().unwrap(), [task("b")]);
        assert_eq!(std::fs::read_to_string(stale).unwrap(), "stale");
        std::fs::remove_dir_all(root).unwrap();
    }
}
