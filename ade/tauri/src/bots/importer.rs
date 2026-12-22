//! Brings a bot over from Grok Bot: opens the export, keeps the chosen conversations, has an agent read them part by
//! part, and applies what the user accepted. Reading and judging are ade-core's (`ade_core::bots::{import, analysis,
//! plan}`); here are the files, the agent and the scheduled tasks. Each step is saved, so a restart goes on where the
//! reading stopped.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use ade_core::bots::import::{self, Conversation, Package};
use ade_core::bots::plan::{self, Found, Import, Placed};
use ade_core::bots::routines::{Routine, When};
use ade_core::log::redact;
use ade_core::store::{SessionMeta, Store, now_ms};
use serde::Serialize;
use tauri::{AppHandle, Manager as _};

use super::{PlanView, RoutineView, report, state};
use crate::automations::Automations;
use crate::automations::model::{Task, TaskDraft, Trigger};
use crate::ipc;

/// One part of a history is a long read: more than a side turn's two minutes.
const READ_LIMIT: Duration = Duration::from_secs(600);
/// Between two tries after an answer that did not come.
const AGAIN: Duration = Duration::from_secs(5);
/// How many runs the simulation shows.
const SHOWN_RUNS: usize = 5;
/// The largest archive that is unpacked.
const MAX_ARCHIVE: u64 = 4 << 30;
/// What may come out of an archive, and how long that may take: a small file can hold endless zeros.
const ROOM: Room = Room { bytes: 8 << 30, files: 20_000, time: Duration::from_secs(900) };

struct Room {
    bytes: u64,
    files: usize,
    time: Duration,
}

impl Room {
    /// Why what `folder` holds after `since` is too much.
    fn exceeded(&self, folder: &Path, since: std::time::Instant) -> Option<String> {
        let (mut bytes, mut files, mut folders) = (0, 0, vec![folder.to_path_buf()]);
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
                files += 1;
                match entry.metadata() {
                    Ok(meta) if meta.is_dir() => folders.push(entry.path()),
                    Ok(meta) => bytes += meta.len(),
                    Err(_) => {}
                }
            }
        }
        if bytes > self.bytes || files > self.files {
            return Some(format!("it unpacks to more than {} GB or {} files", self.bytes >> 30, self.files));
        }
        (since.elapsed() > self.time).then(|| "it takes too long".into())
    }
}

/// A bot found in what the user chose, before anything is taken.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct Offer {
    pub name: String,
    pub role: String,
    pub conversations: Vec<Found>,
    pub memories: u32,
    pub skills: u32,
    pub routines: u32,
    pub skipped: Vec<String>,
    pub formats: Vec<String>,
    /// The import that holds this bot or one of these conversations already.
    pub known: String,
}

/// What `path` holds. An archive is unpacked beside the store and removed with the returned guard.
fn packages(root: &Path, path: &str) -> Result<(Vec<Package>, Option<Unpacked>), String> {
    let path = Path::new(path);
    if !path.is_absolute() || !path.exists() {
        return Err(format!("{} does not exist.", path.display()));
    }
    if !path.is_file() || !path.extension().is_some_and(|kind| kind.eq_ignore_ascii_case("zip")) {
        return Ok((import::read(path)?, None));
    }
    let unpacked = unpack(root, path, &ROOM)?;
    Ok((import::read(&unpacked.0)?, Some(unpacked)))
}

/// A folder that goes with its owner.
struct Unpacked(PathBuf);

impl Drop for Unpacked {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_dir_all(&self.0) {
            report(&format!("{} was not removed: {error}", self.0.display()));
        }
    }
}

/// Unpacks with the system's own tool. Both refuse names that lead out of the folder; `import::walk` follows no link.
fn unpack(root: &Path, archive: &Path, room: &Room) -> Result<Unpacked, String> {
    if archive.metadata().map_err(|error| error.to_string())?.len() > MAX_ARCHIVE {
        return Err("The archive is larger than 4 GB. Unpack it yourself and choose the folder.".into());
    }
    let folder = root.join("bots").join("unpacked").join(ipc::new_id());
    std::fs::create_dir_all(&folder).map_err(|error| format!("Cannot create {}: {error}", folder.display()))?;
    let unpacked = Unpacked(folder);
    let mut why = String::from("no program here reads ZIP files");
    // `tar` is bsdtar on macOS and Windows and reads ZIP there; GNU tar on Linux does not.
    let tries: [(&str, &[&str], &[&str]); 3] = [("unzip", &["-q", "-o"], &["-d"]), ("tar", &["-xf"], &["-C"]), ("bsdtar", &["-xf"], &["-C"])];
    for (program, before, into) in tries {
        let mut command = std::process::Command::new(program);
        command.args(before).arg(archive).args(into).arg(&unpacked.0).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::piped());
        let Ok(mut child) = command.spawn() else { continue };
        let mut errors = child.stderr.take().expect("stderr is piped");
        // Read as it comes: a full pipe would stop the program.
        let said = std::thread::spawn(move || {
            let mut said = Vec::new();
            let _ = std::io::Read::read_to_end(&mut errors, &mut said);
            said
        });
        let since = std::time::Instant::now();
        let status = loop {
            let ended = child.try_wait().map_err(|error| error.to_string())?;
            if let Some(over) = room.exceeded(&unpacked.0, since) {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("The archive was not opened: {over}. Unpack it yourself and choose the folder."));
            }
            match ended {
                Some(status) => break status,
                None => std::thread::sleep(Duration::from_millis(100)),
            }
        };
        if status.success() {
            return Ok(unpacked);
        }
        let said = said.join().unwrap_or_default();
        why = redact(String::from_utf8_lossy(&said).trim().lines().next().unwrap_or("it is not a whole ZIP file"));
    }
    Err(format!("The archive does not open: {why}. Export it again, or unpack it yourself and choose the folder."))
}

pub fn offers(app: &AppHandle, path: &str) -> Result<Vec<Offer>, String> {
    let root = state(app).root.clone();
    let (packages, _unpacked) = packages(&root, path)?;
    let known = plan::all(&root);
    Ok(packages.iter().map(|package| offer(package, &known)).collect())
}

fn offer(package: &Package, known: &[Import]) -> Offer {
    let same =
        |import: &&Import| (!package.id.is_empty() && import.source == package.id) || package.conversations.iter().any(|conversation| import.conversations.iter().any(|one| one.id == conversation.id));
    Offer {
        name: package.name.clone(),
        role: package.role.clone(),
        conversations: package.conversations.iter().map(Found::of).collect(),
        memories: package.memories.len() as u32,
        skills: package.skills.len() as u32,
        routines: package.routines.len() as u32,
        skipped: package.skipped.clone(),
        formats: package.formats.clone(),
        known: known.iter().find(same).map(|import| import.id.clone()).unwrap_or_default(),
    }
}

/// Keeps the chosen conversations and starts to read them. Returns the import's id.
pub fn take(app: &AppHandle, path: &str, package: usize, chosen: &[String], into: &str, command: Vec<String>) -> Result<String, String> {
    let root = state(app).root.clone();
    let (packages, _unpacked) = packages(&root, path)?;
    let package = packages.get(package).ok_or("The export changed since it was read. Choose it again.")?;
    if chosen.is_empty() && !package.conversations.is_empty() {
        return Err("Choose at least one conversation.".into());
    }
    super::check_command(&ade_core::bots::Bot { command: command.clone(), ..Default::default() })?;
    let id = {
        let bots = state(app);
        let _imports = bots.imports.lock().unwrap();
        take_into(&root, package, chosen, into, command)?
    };
    read(app, &id);
    state(app).changed(app);
    Ok(id)
}

fn take_into(root: &Path, package: &Package, chosen: &[String], into: &str, command: Vec<String>) -> Result<String, String> {
    let mut import = if into.is_empty() { Import { id: ipc::new_id(), created: now_ms(), ..Import::default() } } else { plan::load(root, into)? };
    let mut history = if into.is_empty() { Vec::new() } else { plan::history(root, &import.id)? };
    plan::take(&mut import, &mut history, package, chosen, now_ms());
    let files = plan::folder(root, &import.id).join("files");
    for conversation in &mut history {
        import::keep_attachments(conversation, &files)?;
    }
    import.command = command;
    import.running = true;
    // The history first: an import that names messages it does not have could not be read.
    plan::save_history(root, &import.id, &history)?;
    plan::save(root, &import)?;
    Ok(import.id)
}

/// Goes on with the readings a quit cut off, and drops what an unpacking left behind.
pub fn resume(app: &AppHandle) {
    let root = state(app).root.clone();
    let _ = std::fs::remove_dir_all(root.join("bots").join("unpacked"));
    for import in plan::all(&root).into_iter().filter(|import| import.running) {
        read(app, &import.id);
    }
}

fn change<T>(app: &AppHandle, id: &str, change: impl FnOnce(&mut Import, &[Conversation]) -> Result<T, String>) -> Result<T, String> {
    let bots = state(app);
    let result = {
        let _imports = bots.imports.lock().unwrap();
        let mut import = plan::load(&bots.root, id)?;
        let history = plan::history(&bots.root, id)?;
        let result = change(&mut import, &history)?;
        import.updated = now_ms();
        plan::save(&bots.root, &import)?;
        result
    };
    bots.changed(app);
    Ok(result)
}

pub fn run(app: &AppHandle, id: &str, on: bool) -> Result<(), String> {
    change(app, id, |import, _| {
        import.running = on && !import.is_read();
        if on {
            (import.analysis.stopped, import.analysis.tries) = (String::new(), 0);
        }
        Ok(())
    })?;
    if on {
        read(app, id);
    }
    Ok(())
}

/// Reads the import on a thread of its own until it is done, paused or stuck.
fn read(app: &AppHandle, id: &str) {
    if !state(app).reading.lock().unwrap().insert(id.into()) {
        return;
    }
    let (app, id) = (app.clone(), id.to_string());
    std::thread::spawn(move || {
        loop {
            match part(&app, &id) {
                Ok(true) => {}
                Ok(false) => {
                    let bots = state(&app);
                    let mut reading = bots.reading.lock().unwrap();
                    // Switched on again while this thread was on its way out.
                    if !plan::load(&bots.root, &id).is_ok_and(|import| import.running) {
                        reading.remove(&id);
                        return;
                    }
                }
                Err(error) => {
                    report(&error);
                    state(&app).reading.lock().unwrap().remove(&id);
                    return;
                }
            }
        }
    });
}

/// One prompt and its answer. False once there is nothing more to do now.
fn part(app: &AppHandle, id: &str) -> Result<bool, String> {
    let (prompt, command) = change(app, id, |import, history| {
        if !import.running {
            return Ok((None, Vec::new()));
        }
        let prompt = import.analysis.next(history);
        import.running = prompt.is_some();
        Ok((prompt, import.command.clone()))
    })?;
    let Some(prompt) = prompt else { return Ok(false) };
    let folder = plan::folder(&state(app).root, id).join("read");
    let answer = ask(app, &folder, command, prompt.clone());
    let failed = change(app, id, |import, history| {
        // More messages came or the user started over: this answer is about another part than the next one.
        if import.analysis.next(history).as_deref() != Some(prompt.as_str()) {
            return Ok(false);
        }
        match &answer {
            Ok(answer) => drop(import.analysis.take(history, answer)),
            Err(error) => import.analysis.failed(&redact(error)),
        }
        import.running &= import.analysis.stopped.is_empty();
        Ok(answer.is_err())
    })?;
    if failed {
        std::thread::sleep(AGAIN);
    }
    Ok(true)
}

/// Asks `command` in a process of its own, in an empty `folder` and without tools of the user's servers.
pub fn ask(app: &AppHandle, folder: &Path, command: Vec<String>, prompt: String) -> Result<String, String> {
    let (agent, folder) = {
        let store = app.state::<Mutex<Store>>();
        let store = store.lock().unwrap();
        std::fs::create_dir_all(folder).map_err(|error| format!("Cannot create {}: {error}", folder.display()))?;
        let folder = folder.to_string_lossy().into_owned();
        let command = if command.is_empty() { super::default_command() } else { command };
        let (mut line, mut launch) = ipc::launch_of(&store, &SessionMeta { command: command.clone(), cwd: folder.clone(), ..SessionMeta::default() });
        launch.mcp_servers.clear();
        // The history is other people's text: our own agent reads it with no tool at all. Another agent's requests are
        // turned down by the side turn.
        if command == super::default_command() {
            line.extend(["--tools".into(), ",".into()]);
        }
        ((line, launch), folder)
    };
    let (ended, deadline) = async_channel::bounded::<()>(1);
    std::thread::spawn(move || {
        std::thread::sleep(READ_LIMIT);
        drop(ended);
    });
    tauri::async_runtime::block_on(ade_core::agents::side_turn(&agent, &folder, prompt, async move { _ = deadline.recv().await }))
}

/// The user's words for what the source left open.
pub fn routine(app: &AppHandle, id: &str, routine: Routine) -> Result<(), String> {
    change(app, id, |import, _| {
        match import.routines.iter_mut().find(|known| known.id == routine.id) {
            Some(known) => *known = routine,
            None => import.routines.push(routine),
        }
        Ok(())
    })
}

/// The text a task has now, in the form `Routine::text` gives what it was made from.
fn text_of(task: &Task) -> String {
    let when = match &task.trigger {
        Trigger::Cron { cron } => cron.clone(),
        Trigger::Interval { every_ms } => (every_ms / 60_000).to_string(),
        Trigger::Once { run_at } => run_at.to_string(),
        other => serde_json::to_string(other).unwrap_or_default(),
    };
    format!("{}\n{when} {}\n{}", task.title, task.time_zone, task.prompt)
}

/// Everything of a task the user may edit, to tell whether they did since the import wrote it. Not its switch: turning
/// it on is what it was made for. `address`: of its webhook, of which only a mark is kept.
fn settings_of(task: &Task, address: &str) -> String {
    let Task { title, prompt, trigger, project, command, thread_mode, send_mode, workflow, concurrency, time_zone, bot, skip_missed, thread, .. } = task;
    // A run writes the session it made; another one is the user's choice.
    let thread = thread.as_deref().filter(|thread| !thread.starts_with("b-run-"));
    let address = ade_core::bots::import::fingerprint(address);
    serde_json::json!([title, prompt, trigger, project, command, thread_mode, send_mode, workflow, concurrency, time_zone, bot, skip_missed, thread, address]).to_string()
}

/// The texts of the import's tasks as they are now, by routine, and whether the user changed the task.
fn tasks(app: &AppHandle, import: &Import) -> HashMap<String, (String, bool)> {
    let automations = app.state::<Automations>();
    let placed = import.applied.iter().filter(|applied| !applied.undone).flat_map(|applied| &applied.tasks);
    placed
        .filter_map(|(routine, placed)| {
            let task = automations.task(&placed.task)?;
            Some((routine.clone(), (text_of(&task), settings_of(&task, &automations.address(&task.id)) != placed.wrote)))
        })
        .collect()
}

pub fn plan(app: &AppHandle, id: &str, bot: &str) -> Result<PlanView, String> {
    let bots = state(app);
    let import = plan::load(&bots.root, id)?;
    let items = import.plan(&bots.load()?, (!bot.is_empty()).then_some(bot), &tasks(app, &import))?;
    let routines = import.all_routines().into_iter().map(|routine| RoutineView { next: routine.simulate(now_ms(), SHOWN_RUNS), routine }).collect();
    Ok(PlanView { items, routines })
}

/// A routine as a scheduled task of `bot`. One that waits on an outside event gets a webhook address. What a routine says
/// nothing of stays as the user set it on the task that is there already.
fn draft(routine: &Routine, bot: &str, project: &str, source: String, known: Option<&Task>, enabled: bool) -> Result<TaskDraft, String> {
    let trigger = match routine.when {
        When::Cron => Trigger::Cron { cron: routine.schedule.clone() },
        When::Interval => Trigger::Interval { every_ms: routine.every().ok_or("The interval is not a number of minutes.")? },
        When::Once => Trigger::Once { run_at: routine.simulate(0, 1).first().copied().ok_or("The routine's time does not read.")? },
        When::Event => Trigger::Webhook { signature: None, replay_key: None, coalesce_key: None, coalesce_window_seconds: None, filters: Vec::new() },
        When::Unknown => return Err("The source does not say when it runs.".into()),
    };
    Ok(TaskDraft {
        id: known.map(|task| task.id.clone()),
        title: routine.name.clone(),
        prompt: routine.prompt(),
        trigger,
        project: known.map_or(project, |task| &task.project).into(),
        time_zone: routine.time_zone.clone(),
        bot: bot.into(),
        source,
        enabled: Some(enabled),
        command: known.map(|task| task.command.clone()).unwrap_or_default(),
        thread: known.and_then(|task| task.thread.clone()),
        thread_mode: known.map(|task| task.thread_mode).unwrap_or_default(),
        send_mode: known.map(|task| task.send_mode).unwrap_or_default(),
        workflow: known.and_then(|task| task.workflow.clone()),
        concurrency: known.and_then(|task| task.concurrency),
        skip_missed: known.is_some_and(|task| task.skip_missed),
        secret: None,
    })
}

/// Whether the task is as `routine` makes one.
fn untouched(routine: &Routine, task: &Task) -> bool {
    draft(routine, &task.bot, &task.project, String::new(), None, true).is_ok_and(|draft| (&draft.title, &draft.prompt, &draft.trigger) == (&task.title, &task.prompt, &task.trigger))
}

/// Whether undoing `import` deletes the task: the import made it and the user did not change it. `address`: of its webhook.
fn takes_back(import: &Import, task: &Task, address: &str) -> bool {
    let placed = import.applied.iter().filter(|applied| !applied.undone).flat_map(|applied| applied.tasks.values()).find(|placed| placed.task == task.id);
    match placed {
        Some(placed) => settings_of(task, address) == placed.wrote,
        // Made, and Agent ended before it wrote that down.
        None => !import.kept.contains(&task.id) && import.all_routines().iter().any(|routine| task.source.ends_with(&format!("/{}", routine.id)) && untouched(routine, task)),
    }
}

/// Writes the chosen items to `bot`, or to a new one, and returns its id. Its routines become tasks, switched off
/// unless `enable`: nothing of the source runs twice before the user stopped it there.
pub fn apply(app: &AppHandle, id: &str, bot: &str, chosen: &[String], enable: bool) -> Result<String, String> {
    let bots = state(app);
    bots.load()?.writable()?;
    let bot = if bot.is_empty() { ipc::new_id() } else { bot.to_string() };
    change(app, id, |import, _| {
        if !import.is_read() && !import.conversations.is_empty() {
            return Err("The history is not read to its end yet. Go on with the reading first.".into());
        }
        let now = now_ms();
        // What was there before is saved ahead of the change itself: wherever this stops, it can be undone or applied again.
        let routines = bots.change(app, |file| {
            let routines = import.apply(file, &bot, chosen, now)?;
            plan::save(&bots.root, import)?;
            Ok(routines)
        })?;
        let project = bots.load()?.bot(&bot)?.project.clone();
        let automations = app.state::<Automations>();
        let mut failed = Vec::new();
        for routine in routines {
            let applied = import.applied.as_ref().expect("apply sets it");
            let source = format!("{}/{}", import.id, routine.id);
            // Or the one an earlier try made and had no time to write down.
            let known = applied
                .tasks
                .get(&routine.id)
                .and_then(|placed| automations.task(&placed.task))
                .or_else(|| automations.task_from(&source, &bot).filter(|task| !import.kept.contains(&task.id) && untouched(&routine, task)));
            let saved = draft(&routine, &bot, &project, source, known.as_ref(), enable).and_then(|draft| automations.save(app, draft));
            match saved {
                Ok(task) => {
                    import
                        .applied
                        .as_mut()
                        .expect("apply sets it")
                        .tasks
                        .insert(routine.id.clone(), Placed { wrote: settings_of(&task, &automations.address(&task.id)), task: task.id, from: routine.text() });
                    plan::save(&bots.root, import)?;
                }
                Err(error) => failed.push(format!("{}: {error}", routine.name)),
            }
        }
        if !failed.is_empty() {
            return Err(format!("Everything but these routines was applied. {}", failed.join(" ")));
        }
        Ok(())
    })?;
    Ok(bot)
}

/// Takes the import back and deletes the tasks it made. History and what the user changed stay, tasks included.
pub fn undo(app: &AppHandle, id: &str) -> Result<(), String> {
    let bots = state(app);
    bots.load()?.writable()?;
    change(app, id, |import, _| {
        // The tasks first: a routine must not stay active when a later step fails.
        let automations = app.state::<Automations>();
        let mut kept = Vec::new();
        for task in automations.tasks_of(&import.id, &import.bot) {
            if takes_back(import, &task, &automations.address(&task.id)) {
                automations.delete(app, &task.id)?;
            } else {
                kept.push(task.id);
            }
        }
        bots.change(app, |file| import.undo(file, !kept.is_empty(), now_ms()))?;
        // With those on another bot, from before the import went to this one.
        kept.retain(|task| !import.kept.contains(task));
        import.kept.extend(kept);
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ade_core::bots::import::Completeness;

    const SAMPLES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../tests/grok-bot");

    #[test]
    fn an_archive_reads_as_its_folder_does_and_leaves_nothing_behind() {
        let root = tempfile::tempdir().unwrap();
        let archive = root.path().join("export.zip");
        // `zip` is not on every machine; a machine without it has nothing to test here.
        let Ok(made) = std::process::Command::new("zip").args(["-q", "-r"]).arg(&archive).arg("export").current_dir(SAMPLES).status() else { return };
        assert!(made.success());
        let (packed, unpacked) = packages(root.path(), &archive.to_string_lossy()).unwrap();
        let (plain, none) = packages(root.path(), &format!("{SAMPLES}/export")).unwrap();
        assert!(none.is_none());
        assert_eq!(packed[0].conversations[0].messages.len(), plain[0].conversations[0].messages.len());
        assert_eq!(packed[0].conversations[0].id, plain[0].conversations[0].id, "the same conversation, wherever it was read from");
        let folder = unpacked.as_ref().unwrap().0.clone();
        assert!(folder.exists());
        drop(unpacked);
        assert!(!folder.exists());
        std::fs::write(&archive, "PK not a zip").unwrap();
        assert!(packages(root.path(), &archive.to_string_lossy()).is_err());
    }

    #[test]
    fn an_archive_that_grows_past_its_room_is_stopped() {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir(root.path().join("big")).unwrap();
        std::fs::write(root.path().join("big/zeros.txt"), vec![b'0'; 4 << 20]).unwrap();
        let archive = root.path().join("big.zip");
        let Ok(made) = std::process::Command::new("zip").args(["-q", "-r"]).arg(&archive).arg("big").current_dir(root.path()).status() else { return };
        assert!(made.success() && archive.metadata().unwrap().len() < 1 << 20);
        let error = unpack(root.path(), &archive, &Room { bytes: 1 << 20, ..ROOM }).err().unwrap();
        assert!(error.contains("unpacks to more"), "{error}");
        assert!(unpack(root.path(), &archive, &Room { files: 1, ..ROOM }).is_err());
        assert_eq!(std::fs::read_dir(root.path().join("bots/unpacked")).unwrap().count(), 0, "nothing is left behind");
        assert!(unpack(root.path(), &archive, &ROOM).is_ok());
    }

    #[test]
    fn taking_an_export_twice_adds_nothing_and_keeps_its_files() {
        let root = tempfile::tempdir().unwrap();
        let (packages, _) = packages(root.path(), &format!("{SAMPLES}/export")).unwrap();
        let chosen: Vec<String> = packages[0].conversations.iter().map(|conversation| conversation.id.clone()).collect();
        let id = take_into(root.path(), &packages[0], &chosen, "", Vec::new()).unwrap();
        let before = plan::history(root.path(), &id).unwrap();
        assert_eq!(offer(&packages[0], &plan::all(root.path())).known, id, "the wizard offers to go on with this import");
        take_into(root.path(), &packages[0], &chosen, &id, Vec::new()).unwrap();
        assert_eq!(plan::history(root.path(), &id).unwrap(), before);
        let files: Vec<&str> = before.iter().flat_map(|one| &one.messages).flat_map(|message| &message.attachments).map(|file| file.path.as_str()).filter(|path| !path.is_empty()).collect();
        assert!(!files.is_empty() && files.iter().all(|path| Path::new(path).starts_with(plan::folder(root.path(), &id)) && Path::new(path).exists()));
    }

    #[test]
    fn a_cut_export_is_offered_as_incomplete() {
        let root = tempfile::tempdir().unwrap();
        let (packages, _) = packages(root.path(), &format!("{SAMPLES}/cut")).unwrap();
        let offer = offer(&packages[0], &[]);
        assert_eq!(offer.conversations[0].completeness, Completeness::Incomplete);
        assert!(!offer.conversations[0].gaps.is_empty() && offer.known.is_empty());
    }

    #[test]
    fn a_routine_becomes_a_task_that_is_off() {
        let routine =
            Routine { id: "r".into(), name: "Digest".into(), when: When::Cron, schedule: "0 8 * * 1-5".into(), time_zone: "Europe/Warsaw".into(), steps: "Write it".into(), ..Routine::default() };
        let made = draft(&routine, "bot", "", "i/r".into(), None, false).unwrap();
        assert_eq!((made.enabled, made.time_zone.as_str(), made.bot.as_str()), (Some(false), "Europe/Warsaw", "bot"));
        assert_eq!(made.trigger, Trigger::Cron { cron: "0 8 * * 1-5".into() });
        assert!(draft(&Routine::default(), "bot", "", String::new(), None, false).is_err());
    }

    #[test]
    fn a_task_an_undo_left_to_the_user_is_not_taken_by_the_next_one() {
        let routine =
            Routine { id: "r".into(), name: "Digest".into(), when: When::Cron, schedule: "0 8 * * 1-5".into(), time_zone: "Europe/Warsaw".into(), steps: "Write it".into(), ..Routine::default() };
        let mut import = Import { id: "i".into(), bot: "bot".into(), routines: vec![routine.clone()], ..Import::default() };
        let root = tempfile::tempdir().unwrap();
        let engine = crate::automations::engine::Engine::open(root.path(), true);
        let mut task = engine.save_task(draft(&routine, "bot", "", "i/r".into(), None, false).unwrap(), 1).unwrap();
        assert!(takes_back(&import, &task, ""), "made, but not written down");
        let wrote = settings_of(&task, "");
        import.applied = Some(ade_core::bots::plan::Applied { tasks: HashMap::from([("r".into(), Placed { task: task.id.clone(), wrote, ..Placed::default() })]), ..Default::default() });
        assert!(takes_back(&import, &task, ""));
        task.time_zone = "Asia/Tokyo".into();
        assert!(!takes_back(&import, &task, ""), "the user changed it");
        import.applied.as_mut().unwrap().tasks.clear();
        import.kept = vec![task.id.clone()];
        assert!(!takes_back(&import, &task, ""), "still the user's after the undo");
    }
}
