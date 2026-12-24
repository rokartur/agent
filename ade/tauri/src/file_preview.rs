//! The Files tab's previews and "Open in" (T3-118…T3-121, plans/ade-t3-evidence/file-previews.md): what a file is,
//! its bytes in bounded slices, the editors on this computer and opening a file in one of them.
//!
//! Every command takes a session id and a path inside that session's folder; a path elsewhere is refused. The page
//! picks an editor only by one of T3 Code's 22 ids: the program and its arguments are built here, passed without a
//! shell, and "Open" with the default app refuses anything that would run instead of show.

mod editors;
mod paths;
mod remote;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;

use ade_core::store::Store;
use serde::{Deserialize, Serialize};
use tauri::State;

#[derive(Debug, Deserialize, Serialize, specta::Type)]
pub struct RemoteWorkspace {
    pub cwd: String,
    pub paths: Vec<String>,
    #[serde(default)]
    pub changes: HashMap<String, String>,
    #[serde(default)]
    pub truncated: bool,
    #[serde(default)]
    pub permissions: Vec<String>,
}

#[derive(Debug, Deserialize, Serialize, specta::Type)]
pub struct RemoteRead {
    pub cwd: String,
    pub path: String,
    pub size: u64,
    pub text: Option<String>,
    #[serde(default)]
    pub large: bool,
    #[serde(default)]
    pub permissions: Vec<String>,
    pub revision: Option<String>,
}

#[derive(Debug, Serialize, specta::Type)]
pub struct PreviewStat {
    /// Relative to the session's folder, `/`-separated; empty for the folder itself.
    pub path: String,
    pub absolute: String,
    pub directory: bool,
    pub size: u64,
    /// A NUL or bytes that are not UTF-8 in the first 8 KiB.
    pub binary: bool,
    pub modified_ms: Option<f64>,
    pub executable: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum RevealKind {
    Finder,
    FileExplorer,
    Files,
}

#[derive(Clone, Debug, Serialize, specta::Type)]
pub struct EditorsInfo {
    /// Installed editors by T3 Code's ids, `file-manager` included when one can open files.
    pub editors: Vec<String>,
    pub reveal: Option<RevealKind>,
    /// `macos`, `windows` or `linux`.
    pub platform: String,
}

#[derive(Debug, Deserialize, specta::Type)]
#[serde(deny_unknown_fields)]
pub struct OpenTarget {
    /// Relative to the session's folder; empty opens the folder itself.
    pub path: String,
    pub editor: String,
    pub line: Option<u32>,
    pub column: Option<u32>,
    /// Only for `file-manager`: select the item instead of opening it.
    pub reveal: bool,
}

struct Detected {
    info: EditorsInfo,
    programs: HashMap<&'static str, PathBuf>,
}

/// The editors found on this computer, looked for once and again on request.
#[derive(Default)]
pub struct Editors(Mutex<Option<std::sync::Arc<Detected>>>);

fn detect(env: &editors::Env) -> Detected {
    let disk = editors::RealDisk;
    let mut programs = HashMap::new();
    let mut ids = Vec::new();
    for editor in &editors::EDITORS {
        if editor.commands.is_none() {
            continue;
        }
        if let Some(program) = editors::resolve(editor, env, &disk) {
            programs.insert(editor.id, program);
            ids.push(editor.id.to_string());
        }
    }
    let reveal = editors::file_manager(env, &disk).map(|manager| match manager {
        editors::Manager::Finder => RevealKind::Finder,
        editors::Manager::FileExplorer => RevealKind::FileExplorer,
        editors::Manager::Files => RevealKind::Files,
    });
    if reveal.is_some() {
        // T3's order: the file manager sits between the JetBrains IDEs and Devin.
        let at = ids.iter().position(|id| id == "devin").unwrap_or(ids.len());
        ids.insert(at, "file-manager".to_string());
    }
    Detected { info: EditorsInfo { editors: ids, reveal, platform: env.os.clone() }, programs }
}

impl Editors {
    async fn get(&self, refresh: bool) -> Result<std::sync::Arc<Detected>, String> {
        if !refresh && let Some(found) = self.0.lock().unwrap().clone() {
            return Ok(found);
        }
        let found = std::sync::Arc::new(tauri::async_runtime::spawn_blocking(|| detect(&editors::Env::current())).await.map_err(|error| error.to_string())?);
        *self.0.lock().unwrap() = Some(found.clone());
        Ok(found)
    }
}

fn folder_of(store: &State<'_, Mutex<Store>>, id: &str) -> Result<PathBuf, String> {
    if id.is_empty() || id.contains(['/', '\\']) || matches!(id, "." | "..") {
        return Err("Invalid session id".to_string());
    }
    crate::files::local_folder(&store.lock().unwrap().session(id).ok_or_else(|| format!("no session {id}"))?)
}

fn stat(root: &Path, path: &str) -> Result<PreviewStat, String> {
    let located = paths::locate(root, path)?;
    let metadata = std::fs::metadata(&located.absolute).map_err(|error| format!("Cannot open {path}: {error}"))?;
    let directory = metadata.is_dir();
    let binary = !directory && {
        let sample = paths::read_range(&located.absolute, 0, paths::SNIFF_BYTES as u32).map_err(|error| format!("Cannot read {path}: {error}"))?;
        paths::looks_binary(&sample)
    };
    Ok(PreviewStat {
        path: located.relative,
        absolute: located.absolute.to_string_lossy().into_owned(),
        directory,
        size: if directory { 0 } else { metadata.len() },
        binary,
        modified_ms: metadata.modified().ok().and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok()).map(|age| age.as_secs_f64() * 1000.0),
        executable: editors::runs_when_opened(&located.absolute, directory, !directory && is_executable(&metadata)),
    })
}

#[cfg(unix)]
fn is_executable(metadata: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    metadata.permissions().mode() & 0o111 != 0
}

#[cfg(not(unix))]
fn is_executable(_: &std::fs::Metadata) -> bool {
    false
}

#[tauri::command]
pub async fn preview_stat(store: State<'_, Mutex<Store>>, id: String, path: String) -> Result<PreviewStat, String> {
    let root = folder_of(&store, &id)?;
    tauri::async_runtime::spawn_blocking(move || stat(&root, &path)).await.map_err(|error| error.to_string())?
}

/// Raw bytes of a file inside the session's folder: at most 16 MiB from `offset`, none past its end.
#[tauri::command]
pub async fn preview_read(store: State<'_, Mutex<Store>>, id: String, path: String, offset: u64, length: u32) -> Result<tauri::ipc::Response, String> {
    let root = folder_of(&store, &id)?;
    tauri::async_runtime::spawn_blocking(move || {
        let located = paths::locate(&root, &path)?;
        let bytes = paths::read_range(&located.absolute, offset, length).map_err(|error| format!("Cannot read {path}: {error}"))?;
        Ok(tauri::ipc::Response::new(bytes))
    })
    .await
    .map_err(|error| error.to_string())?
}

struct PreviewCopy {
    root: PathBuf,
    relative: String,
    path: PathBuf,
    file: std::fs::File,
    snapshot: std::fs::Metadata,
}

impl PreviewCopy {
    fn open(root: &Path, relative: &str) -> Result<Self, String> {
        let paths::Located { absolute: path, .. } = paths::locate(root, relative)?;
        let read_error = |error| format!("Cannot read {relative}: {error}");
        let snapshot = std::fs::metadata(&path).map_err(read_error)?;
        if !snapshot.is_file() {
            return Err("Only a regular file can be saved.".into());
        }
        let file = std::fs::File::open(&path).map_err(read_error)?;
        let copy = Self { root: root.into(), relative: relative.into(), path, file, snapshot };
        copy.check()?;
        Ok(copy)
    }

    fn check(&self) -> Result<(), String> {
        let changed = || format!("{} changed while it was being copied. Check the original and try again.", self.relative);
        let current = paths::locate(&self.root, &self.relative)?;
        let metadata = self.file.metadata().map_err(|_| changed())?;
        if current.absolute != self.path
            || !metadata.is_file()
            || metadata.modified().ok() != self.snapshot.modified().ok()
            || ade_core::store::current_file_len(&self.file, &self.path).map_err(|_| changed())? != Some(self.snapshot.len())
        {
            return Err(changed());
        }
        Ok(())
    }
}

/// Save a workspace file to the application's Downloads directory, never to a renderer-supplied destination.
#[tauri::command]
pub async fn preview_save(store: State<'_, Mutex<Store>>, id: String, path: String) -> Result<String, String> {
    let root = folder_of(&store, &id)?;
    tauri::async_runtime::spawn_blocking(move || {
        let source = PreviewCopy::open(&root, &path)?;
        let saved = crate::media::copy_open_file(&source.path, &source.file, &crate::media::download_folder()?, || source.check())?;
        Ok(saved.to_string_lossy().into_owned())
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn external_editors(editors: State<'_, Editors>, refresh: bool) -> Result<EditorsInfo, String> {
    Ok(editors.get(refresh).await?.info.clone())
}

/// Each operation uses only the requesting session's own authenticated transport.
#[tauri::command]
pub async fn remote_workspace(app: tauri::AppHandle, id: String) -> Result<RemoteWorkspace, String> {
    remote::list(&app, &id).await
}

#[tauri::command]
pub async fn remote_read(app: tauri::AppHandle, id: String, path: String, allow_large: bool) -> Result<RemoteRead, String> {
    remote::read(&app, &id, &path, allow_large).await
}

/// Replacing an existing remote document requires a grant on the host and the revision returned by a read.
#[tauri::command]
pub async fn remote_write(app: tauri::AppHandle, id: String, path: String, revision: String, text: String) -> Result<String, String> {
    remote::write(&app, &id, &path, &revision, &text).await
}

/// What `open_in_editor` runs, decided without touching anything but the disk's metadata.
#[derive(Debug, PartialEq, Eq)]
struct Plan {
    launch: editors::Launch,
}

fn plan(root: &Path, detected: &Detected, env: &editors::Env, target: &OpenTarget) -> Result<Plan, String> {
    let editor = editors::find(&target.editor).ok_or_else(|| format!("unknown-editor: {}", target.editor))?;
    if target.path.contains(['"', '\r', '\n']) {
        return Err("unsupported-target: Choose a path without line breaks or double quotes.".into());
    }
    let located = paths::locate(root, &target.path)
        .map_err(|error| if error.contains("outside the session's folder") { format!("outside-folder: {error}") } else { format!("reveal-target-missing: {error}") })?;
    let metadata = std::fs::metadata(&located.absolute).map_err(|error| format!("reveal-target-missing: {error}"))?;
    let is_dir = metadata.is_dir();
    let text = located.absolute.to_string_lossy().into_owned();
    if text.contains(['"', '\r', '\n']) {
        return Err("unsupported-target: Choose a path without line breaks or double quotes.".into());
    }
    let launch = if editor.commands.is_none() {
        editors::check_file_manager_session(env)?;
        if !detected.info.editors.iter().any(|id| id == "file-manager") {
            return Err("unsupported-editor: No file manager can open files on this computer.".to_string());
        }
        if !target.reveal && editors::runs_when_opened(&located.absolute, is_dir, !is_dir && is_executable(&metadata)) {
            return Err(format!("refused-executable: Opening {} would run a program.", target.path));
        }
        let launch = editors::manager_launch(env, &located.absolute, is_dir, target.reveal);
        if launch.raw && text.contains('"') {
            return Err("unsupported-target: File Explorer cannot select a path containing double quotes.".to_string());
        }
        launch
    } else {
        let program = detected.programs.get(editor.id).ok_or_else(|| format!("command-not-found: {}", editor.commands.and_then(|commands| commands.first()).unwrap_or(&editor.id)))?;
        let project = ade_core::workspace::canonicalize(root).map(|root| root.to_string_lossy().into_owned()).ok();
        let args = editors::editor_args(editor, &text, is_dir, project.as_deref(), target.line, target.column);
        if editors::shim_unsafe(program, &args) {
            return Err(format!("unsupported-target: {} cannot open a path containing line breaks or double quotes", editor.label));
        }
        editors::Launch { command: program.clone(), args, raw: false, wait: false }
    };
    Ok(Plan { launch })
}

fn run(launch: &editors::Launch) -> Result<(), String> {
    let mut command = Command::new(&launch.command);
    for arg in &launch.args {
        #[cfg(windows)]
        if launch.raw {
            use std::os::windows::process::CommandExt;
            command.raw_arg(arg);
            continue;
        }
        command.arg(arg);
    }
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // The editor outlives a closed window; its own group keeps our signals away from it.
        command.process_group(0);
        ade_core::prepare_spawn();
    }
    let shown = launch.command.display().to_string();
    if launch.wait {
        let status = command.status().map_err(|error| format!("spawn-failed: Cannot start {shown}: {error}"))?;
        return if status.success() { Ok(()) } else { Err(format!("reveal-target-missing: {shown} could not show the item ({status}).")) };
    }
    let mut child = command.spawn().map_err(|error| format!("spawn-failed: Cannot start {shown}: {error}"))?;
    // Reap it so a closed editor leaves no zombie behind.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// Opens `target` in the editor it names. Errors read `code: message` (plans/ade-t3-evidence/file-previews.md).
#[tauri::command]
pub async fn open_in_editor(app: tauri::AppHandle, store: State<'_, Mutex<Store>>, editors: State<'_, Editors>, id: String, target: OpenTarget) -> Result<(), String> {
    let workspace = remote::Workspace::for_session(&store, &id)?;
    let detected = editors.get(false).await?;
    if let Some(workspace) = workspace {
        let program = detected.programs.get(target.editor.as_str()).cloned().ok_or("unsupported-editor: Choose an installed editor that supports remote workspaces.")?;
        let file = if target.path.is_empty() {
            false
        } else {
            let listing = workspace.list(&app, &id).await?;
            if listing.paths.contains(&target.path) {
                true
            } else if listing.paths.iter().any(|path| path.strip_prefix(&target.path).is_some_and(|tail| tail.starts_with('/'))) {
                false
            } else {
                return Err("reveal-target-missing: Select a file or folder in this remote workspace.".into());
            }
        };
        let root = store.lock().unwrap().root.clone();
        return tauri::async_runtime::spawn_blocking(move || {
            use tauri::Manager as _;
            let host = crate::environments::editor_destination(&app.state::<crate::environments::Environments>(), &root, &workspace.host)?;
            let url = remote::editor_url(&workspace, &host, &target, file)?;
            if remote::Workspace::for_session(&app.state::<Mutex<Store>>(), &id)?.as_ref() != Some(&workspace) {
                return Err("remote-unavailable: The session changed. Choose the remote file again.".to_string());
            }
            if editors::Env::current().fake.is_some() {
                return run(&editors::Launch { command: program, args: vec![url], raw: false, wait: true });
            }
            // Not detached: the launcher's own exit says that no editor takes the link.
            #[cfg(unix)]
            ade_core::prepare_spawn();
            open::that(url).map_err(|_| "spawn-failed: Could not open a remote editor link. Check the editor's SSH integration.".to_string())
        })
        .await
        .map_err(|error| error.to_string())?;
    }
    let root = folder_of(&store, &id)?;
    tauri::async_runtime::spawn_blocking(move || {
        let plan = plan(&root, &detected, &editors::Env::current(), &target)?;
        run(&plan.launch)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_preview_copy_refuses_a_replaced_file_and_keeps_a_concurrent_destination() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("Downloads");
        let root = dir.path().join("repo");
        std::fs::create_dir(&root).unwrap();
        let original = root.join("notes.txt");
        std::fs::write(&original, b"initial").unwrap();
        let save = PreviewCopy::open(&root, "notes.txt").unwrap();
        let result = crate::media::copy_open_file(&save.path, &save.file, &folder, || {
            std::fs::rename(&original, root.join("before")).unwrap();
            std::fs::write(&original, b"changed").unwrap();
            save.check()
        });
        assert!(result.unwrap_err().contains("changed"));
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
        let next = PreviewCopy::open(&root, "notes.txt").unwrap();
        let saved = crate::media::copy_open_file(&next.path, &next.file, &folder, || {
            std::fs::write(folder.join("notes.txt"), b"concurrent").unwrap();
            next.check()
        })
        .unwrap();
        assert_eq!(saved, folder.join("notes-2.txt"));
        assert_eq!(std::fs::read(&saved).unwrap(), b"changed");
        assert_eq!(std::fs::read(folder.join("notes.txt")).unwrap(), b"concurrent");
        assert!(PreviewCopy::open(&root, "..").is_err());
        assert!(PreviewCopy::open(&root, "").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_outside_the_session_is_refused_before_and_during_the_download() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("Downloads");
        let root = dir.path().join("repo");
        let inside = root.join("docs");
        std::fs::create_dir_all(&inside).unwrap();
        std::fs::write(inside.join("file.pdf"), "content").unwrap();
        symlink(dir.path(), root.join("outside")).unwrap();
        assert!(PreviewCopy::open(&root, "outside").is_err());
        let save = PreviewCopy::open(&root, "docs/file.pdf").unwrap();
        let result = crate::media::copy_open_file(&save.path, &save.file, &folder, || {
            // Same inode and size, but the file is now outside its allowed folder.
            let moved = dir.path().join("elsewhere");
            std::fs::rename(&inside, &moved).unwrap();
            symlink(moved, &inside).unwrap();
            save.check()
        });
        assert!(result.is_err());
        assert_eq!(std::fs::read_dir(folder).unwrap().count(), 0);
    }

    fn scratch() -> PathBuf {
        let dir = tempfile::tempdir().unwrap().keep();
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/a.rs"), "fn main() {}\n").unwrap();
        std::fs::write(dir.join("run.command"), "echo hi").unwrap();
        std::fs::write(dir.join("blob.bin"), [0u8, 1, 2, 3]).unwrap();
        ade_core::workspace::canonicalize(&dir).unwrap()
    }

    fn fake(root: &Path) -> (editors::Env, Detected) {
        let bin = root.join(".fake-editors");
        std::fs::create_dir_all(&bin).unwrap();
        for name in ["code", "file-manager"] {
            std::fs::write(bin.join(name), "#!/bin/sh\n").unwrap();
        }
        let env = editors::Env { os: "macos".into(), fake: Some(bin), ..editors::Env::default() };
        let detected = detect(&env);
        (env, detected)
    }

    fn target(path: &str, editor: &str, line: Option<u32>, reveal: bool) -> OpenTarget {
        OpenTarget { path: path.into(), editor: editor.into(), line, column: None, reveal }
    }

    #[test]
    fn a_stat_tells_text_from_binary_and_refuses_paths_outside() {
        let root = scratch();
        let text = stat(&root, "src/a.rs").unwrap();
        assert_eq!((text.path.as_str(), text.size, text.binary, text.directory), ("src/a.rs", 13, false, false));
        assert!(stat(&root, "blob.bin").unwrap().binary);
        assert!(stat(&root, "src").unwrap().directory);
        assert!(!stat(&root, "src").unwrap().executable);
        assert!(!text.executable);
        // The system can launch scripts and app bundles even without Unix execute bits.
        assert!(stat(&root, "run.command").unwrap().executable);
        std::fs::create_dir(root.join("Demo.app")).unwrap();
        assert!(stat(&root, "Demo.app").unwrap().executable);
        assert!(stat(&root, "../etc/passwd").unwrap_err().contains("outside"));
        assert!(stat(&root, "/etc/hosts").unwrap_err().contains("outside"));
    }

    #[test]
    fn detection_lists_installed_editors_with_the_file_manager_in_t3s_place() {
        let root = scratch();
        let (_, detected) = fake(&root);
        assert_eq!(detected.info.editors, ["vscode", "file-manager"]);
        assert_eq!(detected.info.reveal, Some(RevealKind::Finder));
    }

    #[test]
    fn cached_explorer_is_refused_when_the_windows_desktop_is_gone() {
        let root = scratch();
        let (mut env, _) = fake(&root);
        env.os = "windows".into();
        env.graphical = true;
        let cached = detect(&env);
        assert_eq!(cached.info.reveal, Some(RevealKind::FileExplorer));
        env.graphical = false;
        assert_eq!(detect(&env).info.reveal, None);
        for reveal in [true, false] {
            let error = plan(&root, &cached, &env, &target("src/a.rs", "file-manager", None, reveal)).unwrap_err();
            assert!(error.starts_with("no-desktop-session: File Explorer"));
        }
    }

    #[test]
    fn opening_plans_the_right_program_and_refuses_what_it_must() {
        let root = scratch();
        let (env, detected) = fake(&root);
        let plan = |t: OpenTarget| plan(&root, &detected, &env, &t);
        let file = root.join("src").join("a.rs");
        let code = plan(target("src/a.rs", "vscode", Some(4), false)).unwrap();
        assert!(code.launch.command.ends_with(".fake-editors/code"));
        assert_eq!(code.launch.args, ["--goto".to_string(), format!("{}:4", file.display())]);
        let reveal = plan(target("src/a.rs", "file-manager", None, true)).unwrap();
        assert_eq!(reveal.launch.args, ["--reveal".to_string(), file.display().to_string()]);
        assert!(plan(target("", "vscode", None, false)).unwrap().launch.args.contains(&"--new-window".to_string()));
        assert!(plan(target("src/a.rs", "zed", None, false)).unwrap_err().starts_with("command-not-found: zed"));
        assert!(plan(target("src/a.rs", "sh", None, false)).unwrap_err().starts_with("unknown-editor"));
        assert!(plan(target("../x", "vscode", None, false)).unwrap_err().starts_with("outside-folder"));
        assert!(plan(target("bad\nname", "vscode", None, false)).unwrap_err().starts_with("unsupported-target:"));
        assert!(plan(target("bad\"name", "file-manager", None, false)).unwrap_err().starts_with("unsupported-target:"));
        assert!(plan(target("gone.rs", "file-manager", None, true)).unwrap_err().starts_with("reveal-target-missing"));
        assert!(plan(target("run.command", "file-manager", None, false)).unwrap_err().starts_with("refused-executable"));
        // Revealing a script only selects it.
        assert!(plan(target("run.command", "file-manager", None, true)).is_ok());
    }

    #[test]
    fn a_launch_runs_the_fake_editor_with_its_arguments_and_no_shell() {
        let root = scratch();
        let log = root.join("launches.log");
        let script = root.join("editor.sh");
        std::fs::write(&script, format!("#!/bin/sh\nfor a in \"$@\"; do printf '%s\\n' \"$a\" >> '{}'; done\n", log.display())).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
            let odd = "a b;$(touch pwned)'\".rs".to_string();
            run(&editors::Launch { command: script.clone(), args: vec![odd.clone()], raw: false, wait: true }).unwrap();
            assert_eq!(std::fs::read_to_string(&log).unwrap(), format!("{odd}\n"));
            assert!(!root.join("pwned").exists());
        }
        assert!(run(&editors::Launch { command: root.join("missing"), args: vec![], raw: false, wait: false }).unwrap_err().starts_with("spawn-failed"));
    }
}
