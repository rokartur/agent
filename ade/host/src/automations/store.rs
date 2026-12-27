//! The automations' files, all under `<app data>/automations/` and nowhere else: `tasks.json`, `runs.json`,
//! `settings.json`, `secrets.json` (webhook tokens and signing secrets), `state.json` (seen keys and held requests),
//! `deliveries/<task>.json` and the `workflows/` scripts. Every write goes through a temporary file and a rename and
//! is readable by the user only. A file this version cannot read is an error and is never written over.

use std::collections::BTreeMap;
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
    /// Each approved tracker keeps only the last ten minutes of successful polling.
    #[serde(default)]
    pub trackers: BTreeMap<String, TrackerCursor>,
    #[serde(default)]
    pub held: Vec<Held>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TrackerCursor {
    pub after: u64,
    pub delivered: BTreeMap<String, u64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Signal {
    pub workflow: String,
    pub channel: String,
    pub payload: Value,
    pub expires: u64,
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
        let mut next = Vec::with_capacity(records.len());
        for record in records {
            let fields = serde_json::to_value(record).map_err(|error| error.to_string())?;
            let mut saved = existing.iter().find(|saved| saved["id"] == fields["id"]).cloned().unwrap_or(Value::Null);
            match (&mut saved, &fields) {
                (Value::Object(saved), Value::Object(fields)) => saved.extend(fields.clone()),
                _ => saved = fields,
            }
            next.push(saved);
        }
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
    use crate::automations::model::{DeliveryOutcome, SendMode, TaskStatus, ThreadMode, Trigger};

    fn task(id: &str) -> Task {
        Task {
            id: id.into(),
            title: "Nightly".into(),
            prompt: "Check".into(),
            enabled: true,
            trigger: Trigger::Interval { every_ms: 60_000 },
            project: String::new(),
            command: Vec::new(),
            thread: None,
            thread_mode: ThreadMode::NewThread,
            send_mode: SendMode::Queue,
            workflow: None,
            concurrency: None,
            time_zone: String::new(),
            bot: String::new(),
            source: String::new(),
            skip_missed: false,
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
    fn a_save_keeps_the_fields_a_newer_agent_added() {
        let root = scratch("merge");
        let files = Files::new(&root);
        files.prepare(&root.join(DIR)).unwrap();
        let newer = serde_json::json!([{"id": "a", "title": "Old", "prompt": "Check", "enabled": true, "trigger": {"type": "interval", "every_ms": 60000}, "created_at": 1, "updated_at": 1, "gate": "make check"}]);
        std::fs::write(root.join("automations/tasks.json"), newer.to_string()).unwrap();
        let mut tasks = files.tasks().unwrap();
        tasks[0].title = "New".into();
        tasks.push(task("b"));
        files.save_tasks(&tasks).unwrap();
        let saved: Value = serde_json::from_slice(&std::fs::read(root.join("automations/tasks.json")).unwrap()).unwrap();
        assert_eq!(saved[0]["title"], "New");
        assert_eq!(saved[0]["gate"], "make check", "the unknown field survives");
        assert!(saved[1].get("gate").is_none());
        std::fs::write(root.join("automations/settings.json"), r#"{"webhooks": true, "relay": "later"}"#).unwrap();
        let mut settings = files.settings().unwrap();
        settings.workflows = true;
        files.save_settings(&settings).unwrap();
        let saved: Value = serde_json::from_slice(&std::fs::read(root.join("automations/settings.json")).unwrap()).unwrap();
        assert_eq!((saved["relay"].as_str(), saved["workflows"].as_bool(), saved["webhooks"].as_bool()), (Some("later"), Some(true), Some(true)));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_file_that_does_not_read_is_an_error_and_stays_as_it_is() {
        let root = scratch("newer");
        let files = Files::new(&root);
        files.prepare(&root.join(DIR)).unwrap();
        let unknown = r#"{"version": 9, "tasks": {}}"#;
        std::fs::write(root.join("automations/tasks.json"), unknown).unwrap();
        let error = files.tasks().unwrap_err();
        assert!(error.contains("tasks.json") && error.contains("left the file unchanged"), "{error}");
        assert_eq!(std::fs::read_to_string(root.join("automations/tasks.json")).unwrap(), unknown);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn deliveries_keep_the_newest_fifty_per_task() {
        let root = scratch("deliveries");
        let files = Files::new(&root);
        for index in 0..55u64 {
            let delivery = Delivery {
                id: format!("d{index}"),
                task: "a".into(),
                at: index,
                outcome: DeliveryOutcome::Accepted,
                detail: String::new(),
                method: "POST".into(),
                query: String::new(),
                headers: Vec::new(),
                body: "{}".into(),
                truncated: false,
                prompt: None,
                run: None,
            };
            files.record_delivery(delivery).unwrap();
        }
        let kept = files.deliveries("a").unwrap();
        assert_eq!((kept.len(), kept[0].id.as_str(), kept[49].id.as_str()), (50, "d54", "d5"));
        assert!(files.deliveries("other").unwrap().is_empty());
        files.forget_deliveries("a");
        assert!(files.deliveries("a").unwrap().is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }
}
