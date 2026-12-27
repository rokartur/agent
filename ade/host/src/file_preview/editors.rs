//! The editors "Open in" knows, as T3 Code's `packages/contracts/src/editor.ts` lists them, how each is found on
//! this computer (`packages/shared/src/editor.ts`) and the arguments it gets (`apps/server/src/process/
//! externalLauncher.ts`). Only std: the window never names a program, it names one of these ids, and the
//! command and its arguments are built here. Finding and building are pure, so the tests use a fake disk.

use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaunchStyle {
    /// `zed path:line:col`.
    DirectPath,
    /// VS Code and its forks: `code --goto path:line:col`.
    Goto,
    /// JetBrains: `idea [project] --line L --column C path`.
    LineColumn,
}

#[derive(Debug)]
pub struct Editor {
    pub id: &'static str,
    pub label: &'static str,
    /// None for the file manager.
    pub commands: Option<&'static [&'static str]>,
    pub base_args: &'static [&'static str],
    pub style: LaunchStyle,
    /// macOS bundle and Windows folder names; the label when empty.
    pub install_names: &'static [&'static str],
}

const fn editor(id: &'static str, label: &'static str, commands: &'static [&'static str], style: LaunchStyle) -> Editor {
    Editor { id, label, commands: Some(commands), base_args: &[], style, install_names: &[] }
}

const fn jetbrains(id: &'static str, label: &'static str, commands: &'static [&'static str]) -> Editor {
    editor(id, label, commands, LaunchStyle::LineColumn)
}

/// T3 Code's `EDITORS`, in its order (22 ids).
pub const EDITORS: [Editor; 22] = [
    // File and workspace opens must target the IDE even when the Agents Window is active.
    Editor { base_args: &["--classic"], ..editor("cursor", "Cursor", &["cursor"], LaunchStyle::Goto) },
    editor("trae", "Trae", &["trae"], LaunchStyle::Goto),
    Editor { base_args: &["ide"], ..editor("kiro", "Kiro", &["kiro"], LaunchStyle::Goto) },
    Editor { install_names: &["Visual Studio Code"], ..editor("vscode", "VS Code", &["code"], LaunchStyle::Goto) },
    Editor { install_names: &["Visual Studio Code - Insiders"], ..editor("vscode-insiders", "VS Code Insiders", &["code-insiders"], LaunchStyle::Goto) },
    editor("vscodium", "VSCodium", &["codium"], LaunchStyle::Goto),
    Editor { install_names: &["Zed", "Zed Preview", "Zed Nightly", "Zed Dev"], ..editor("zed", "Zed", &["zed", "zeditor"], LaunchStyle::DirectPath) },
    // `Antigravity.app` is the separate Hub, not the IDE.
    Editor { install_names: &["Antigravity IDE"], ..editor("antigravity", "Antigravity", &["antigravity-ide", "agy-ide"], LaunchStyle::Goto) },
    Editor { install_names: &["IntelliJ IDEA", "IntelliJ IDEA CE", "IntelliJ IDEA Ultimate"], ..jetbrains("idea", "IntelliJ IDEA", &["idea"]) },
    jetbrains("aqua", "Aqua", &["aqua"]),
    jetbrains("clion", "CLion", &["clion"]),
    jetbrains("datagrip", "DataGrip", &["datagrip"]),
    jetbrains("dataspell", "DataSpell", &["dataspell"]),
    jetbrains("goland", "GoLand", &["goland"]),
    jetbrains("phpstorm", "PhpStorm", &["phpstorm"]),
    Editor { install_names: &["PyCharm", "PyCharm CE"], ..jetbrains("pycharm", "PyCharm", &["pycharm"]) },
    Editor { install_names: &["Rider", "JetBrains Rider"], ..jetbrains("rider", "Rider", &["rider"]) },
    jetbrains("rubymine", "RubyMine", &["rubymine"]),
    jetbrains("rustrover", "RustRover", &["rustrover"]),
    jetbrains("webstorm", "WebStorm", &["webstorm"]),
    Editor { id: "file-manager", label: "File Manager", commands: None, base_args: &[], style: LaunchStyle::DirectPath, install_names: &[] },
    editor("devin", "Devin", &["devin-desktop"], LaunchStyle::Goto),
];

pub fn find(id: &str) -> Option<&'static Editor> {
    EDITORS.iter().find(|editor| editor.id == id)
}

/// Where programs are looked for. `fake` replaces every place: the e2e suite installs stand-ins there.
#[derive(Clone, Debug, Default)]
pub struct Env {
    /// `macos`, `windows` or `linux`, as `std::env::consts::OS`.
    pub os: String,
    pub path: Vec<PathBuf>,
    pub home: Option<PathBuf>,
    pub local_app_data: Option<PathBuf>,
    pub program_files: Vec<PathBuf>,
    pub xdg_data_home: Option<PathBuf>,
    /// An interactive desktop where the folder can actually be revealed.
    pub graphical: bool,
    pub fake: Option<PathBuf>,
}

#[cfg(any(windows, test))]
fn windows_desktop(session: Option<u32>, shell_present: bool) -> bool {
    session != Some(0) && shell_present
}

#[cfg(windows)]
fn desktop_ready() -> bool {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn ProcessIdToSessionId(process: u32, session: *mut u32) -> i32;
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetShellWindow() -> *mut std::ffi::c_void;
    }
    // Session 0 runs services. Starting Explorer there may succeed but cannot show a window.
    let mut session = 0;
    // SAFETY: the output is a writable DWORD. GetShellWindow returns a borrowed HWND or null.
    let ok = unsafe { ProcessIdToSessionId(std::process::id(), &mut session) };
    windows_desktop((ok != 0).then_some(session), unsafe { !GetShellWindow().is_null() })
}

#[cfg(not(windows))]
fn desktop_ready() -> bool {
    cfg!(target_os = "macos") || ["DISPLAY", "WAYLAND_DISPLAY"].iter().any(|key| std::env::var_os(key).is_some_and(|s| !s.is_empty()))
}

impl Env {
    pub fn current() -> Self {
        let var = |name| std::env::var_os(name).filter(|value| !value.is_empty()).map(PathBuf::from);
        let os = std::env::consts::OS.to_string();
        let mut path: Vec<PathBuf> = std::env::var_os("PATH").map(|value| std::env::split_paths(&value).collect()).unwrap_or_default();
        // An app started from the Dock gets a short PATH; editor shims usually live here.
        if os == "macos" {
            for extra in ["/opt/homebrew/bin", "/usr/local/bin"] {
                if !path.iter().any(|dir| dir == Path::new(extra)) {
                    path.push(extra.into());
                }
            }
        }
        Self {
            os,
            path,
            home: var("HOME").or_else(|| var("USERPROFILE")),
            local_app_data: var("LOCALAPPDATA"),
            program_files: ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"].into_iter().filter_map(var).collect(),
            xdg_data_home: var("XDG_DATA_HOME"),
            graphical: desktop_ready(),
            fake: var("ADE_FAKE_EDITORS"),
        }
    }
}

/// What the finder may ask of the disk.
pub trait Disk {
    fn is_file(&self, path: &Path) -> bool;
    fn list(&self, dir: &Path) -> Vec<String>;
}

pub struct RealDisk;

impl Disk for RealDisk {
    fn is_file(&self, path: &Path) -> bool {
        path.is_file()
    }
    fn list(&self, dir: &Path) -> Vec<String> {
        std::fs::read_dir(dir).map(|entries| entries.filter_map(|entry| entry.ok()?.file_name().into_string().ok()).collect()).unwrap_or_default()
    }
}

fn on_path(name: &str, env: &Env, disk: &dyn Disk) -> Option<PathBuf> {
    let names: Vec<String> = if env.os == "windows" { [".exe", ".cmd", ".bat"].iter().map(|ext| format!("{name}{ext}")).collect() } else { vec![name.to_string()] };
    env.path.iter().flat_map(|dir| names.iter().map(move |name| dir.join(name))).find(|candidate| disk.is_file(candidate))
}

// JetBrains Toolbox appends versions to bundle names: `IntelliJ IDEA 2024.1.app`.
fn is_versioned_bundle(entry: &str, name: &str) -> bool {
    entry
        .strip_prefix(name)
        .and_then(|rest| rest.strip_prefix(' '))
        .and_then(|rest| rest.strip_suffix(".app"))
        .is_some_and(|version| version.starts_with(|c: char| c.is_ascii_digit()) && version.chars().all(|c| c.is_ascii_digit() || c == '.'))
}

/// The program that opens `editor` on this computer, or None when it is not installed.
pub fn resolve(editor: &Editor, env: &Env, disk: &dyn Disk) -> Option<PathBuf> {
    let commands = editor.commands?;
    if let Some(fake) = &env.fake {
        return commands.iter().map(|command| fake.join(command)).find(|candidate| disk.is_file(candidate));
    }
    let names: Vec<&str> = if editor.install_names.is_empty() { vec![editor.label] } else { editor.install_names.to_vec() };
    let command = commands[0];
    let jetbrains = editor.style == LaunchStyle::LineColumn;
    let mut candidates: Vec<PathBuf> = Vec::new();
    // Prefer Zed's macOS bundle because OpenZFS also installs a `zed`; Linux packages name it `zeditor`.
    let prefer_bundle = env.os == "macos" && editor.id == "zed";
    if !prefer_bundle {
        let ordered: Vec<&str> = if env.os == "linux" && editor.id == "zed" { vec!["zeditor", "zed"] } else { commands.to_vec() };
        for name in ordered {
            if let Some(found) = on_path(name, env, disk) {
                return Some(found);
            }
        }
    }
    let mut toolbox: Option<(PathBuf, &str)> = None;
    match env.os.as_str() {
        "macos" => {
            let roots: Vec<PathBuf> = env.home.iter().map(|home| home.join("Applications")).chain([PathBuf::from("/Applications")]).collect();
            for root in roots {
                let entries = disk.list(&root);
                let mut bundles: Vec<String> = names.iter().map(|name| format!("{name}.app")).collect();
                for entry in entries {
                    if !bundles.contains(&entry) && names.iter().any(|name| is_versioned_bundle(&entry, name)) {
                        bundles.push(entry);
                    }
                }
                for bundle in bundles {
                    let contents = root.join(bundle).join("Contents");
                    if jetbrains {
                        candidates.push(contents.join("MacOS").join(command));
                    } else if editor.id == "zed" {
                        candidates.push(contents.join("MacOS/cli"));
                    } else {
                        candidates.push(contents.join("Resources/app/bin").join(command));
                        candidates.push(contents.join("Resources/app/bin/code"));
                    }
                }
            }
            if jetbrains && let Some(home) = &env.home {
                toolbox = Some((home.join("Library/Application Support/JetBrains/Toolbox/scripts"), ""));
            }
        }
        "windows" => {
            let roots: Vec<PathBuf> = env.local_app_data.iter().map(|dir| dir.join("Programs")).chain(env.program_files.iter().cloned()).collect();
            if jetbrains {
                if let Some(local) = &env.local_app_data {
                    toolbox = Some((local.join("JetBrains/Toolbox/scripts"), ".cmd"));
                }
                for dir in roots.iter().flat_map(|root| [root.clone(), root.join("JetBrains")]) {
                    for entry in disk.list(&dir) {
                        if names.iter().any(|name| entry == *name || entry.starts_with(&format!("{name} "))) {
                            candidates.push(dir.join(&entry).join("bin").join(format!("{command}64.exe")));
                            candidates.push(dir.join(&entry).join("bin").join(format!("{command}.exe")));
                        }
                    }
                }
            } else {
                let folder = match editor.id {
                    "vscode" => "Microsoft VS Code",
                    "vscode-insiders" => "Microsoft VS Code Insiders",
                    _ => editor.label,
                };
                for root in &roots {
                    let base = root.join(folder);
                    candidates.extend([
                        base.join("resources/app/bin").join(format!("{command}.cmd")),
                        base.join("resources/app/bin/code.cmd"),
                        base.join("bin").join(format!("{command}.cmd")),
                        base.join("bin/code.cmd"),
                    ]);
                    if editor.id == "zed" {
                        candidates.extend([base.join("bin/zed.exe"), base.join("zed.exe")]);
                    }
                }
            }
        }
        _ => {
            let mut dirs: Vec<PathBuf> = env.home.iter().map(|home| home.join(".local/bin")).collect();
            dirs.extend(["/usr/local/bin", "/usr/bin", "/snap/bin"].map(PathBuf::from));
            let data = env.xdg_data_home.clone().or_else(|| env.home.as_ref().map(|home| home.join(".local/share")));
            if jetbrains && let Some(data) = data {
                let scripts = data.join("JetBrains/Toolbox/scripts");
                dirs.push(scripts.clone());
                toolbox = Some((scripts, ""));
            }
            let ordered: Vec<&str> = if editor.id == "zed" { vec!["zeditor", "zed"] } else { commands.to_vec() };
            for dir in &dirs {
                for name in &ordered {
                    candidates.push(dir.join(name));
                }
            }
        }
    }
    if prefer_bundle {
        for name in commands {
            if let Some(found) = on_path(name, env, disk) {
                candidates.push(found);
            }
        }
    }
    if let Some((dir, suffix)) = toolbox {
        candidates.push(dir.join(format!("{command}{suffix}")));
        // Toolbox names a script `idea1`, `idea2`, … while `idea` is taken, and keeps that name.
        let mut numbered: Vec<String> = disk
            .list(&dir)
            .into_iter()
            .filter(|entry| entry.strip_prefix(command).and_then(|rest| rest.strip_suffix(suffix)).is_some_and(|digits| !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit())))
            .collect();
        numbered.sort_by(|a, b| a.len().cmp(&b.len()).then_with(|| a.cmp(b)));
        candidates.extend(numbered.into_iter().map(|entry| dir.join(entry)));
    }
    if env.os == "linux"
        && jetbrains
        && let Some(found) = on_path(&format!("{command}.sh"), env, disk)
    {
        candidates.push(found);
    }
    candidates.into_iter().find(|candidate| disk.is_file(candidate))
}

/// The arguments after the program for opening `target` (an absolute path) at an optional 1-based position.
pub fn editor_args(editor: &Editor, target: &str, is_dir: bool, project_root: Option<&str>, line: Option<u32>, column: Option<u32>) -> Vec<String> {
    let mut line = line.filter(|line| *line > 0);
    // Zed resolves existing paths before positions, so an ambiguous spelling stays literal.
    if editor.id == "zed" && line.is_some() && target.split(':').skip(1).any(|segment| !segment.is_empty() && segment.bytes().all(|c| c.is_ascii_digit())) {
        line = None;
    }
    let column = column.filter(|column| *column > 0);
    let positioned = line.map(|line| match column {
        Some(column) => format!("{target}:{line}:{column}"),
        None => format!("{target}:{line}"),
    });
    let mut args: Vec<String> = editor.base_args.iter().map(|arg| arg.to_string()).collect();
    match editor.style {
        LaunchStyle::DirectPath => args.push(positioned.unwrap_or_else(|| target.to_string())),
        LaunchStyle::Goto => {
            // An existing folder wins over a position; without a window flag VS Code may replace the last window.
            if is_dir {
                args.extend(["--new-window".to_string(), target.to_string()]);
            } else if positioned.is_some() && has_numeric_segment(target) {
                // VS Code splits every numeric colon segment, including ones inside the file name.
                args.push(target.to_string());
            } else if let Some(positioned) = positioned {
                args.extend(["--goto".to_string(), positioned]);
            } else {
                args.push(target.to_string());
            }
        }
        LaunchStyle::LineColumn => match line {
            None => args.push(target.to_string()),
            Some(line) => {
                // Only positioned targets get the root: a folder target would open as a second project.
                if let Some(root) = project_root {
                    args.push(root.to_string());
                }
                args.extend(["--line".to_string(), line.to_string()]);
                // JetBrains IDEs count `--column` from 0.
                if let Some(column) = column {
                    args.extend(["--column".to_string(), (column - 1).to_string()]);
                }
                args.push(target.to_string());
            }
        },
    }
    args
}

/// T3's `!Number.isNaN(Number(segment))`: an empty or blank segment counts as 0.
fn has_numeric_segment(target: &str) -> bool {
    target.split(':').any(|segment| {
        let segment = segment.trim();
        segment.is_empty() || segment.parse::<f64>().is_ok_and(|value| !value.is_nan()) || segment.strip_prefix("0x").is_some_and(|hex| u64::from_str_radix(hex, 16).is_ok())
    })
}

/// A Windows `.cmd`/`.bat` launcher runs through `cmd.exe`, which reads `"` and line breaks in its arguments.
pub fn shim_unsafe(command: &Path, args: &[String]) -> bool {
    let shim = command.extension().and_then(|ext| ext.to_str()).is_some_and(|ext| ext.eq_ignore_ascii_case("cmd") || ext.eq_ignore_ascii_case("bat"));
    shim && args.iter().any(|arg| arg.contains(['"', '\r', '\n']))
}

/// How this computer shows a file in its file manager.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Manager {
    Finder,
    FileExplorer,
    Files,
}

/// Recheck on each launch. The list cached by the picker can predate the end of a desktop session.
pub fn check_file_manager_session(env: &Env) -> Result<(), String> {
    if env.os == "windows" && !env.graphical {
        return Err("no-desktop-session: File Explorer cannot open because Agent runs outside the Windows desktop session.".into());
    }
    Ok(())
}

pub fn file_manager(env: &Env, disk: &dyn Disk) -> Option<Manager> {
    check_file_manager_session(env).ok()?;
    if let Some(fake) = &env.fake {
        return disk.is_file(&fake.join("file-manager")).then_some(match env.os.as_str() {
            "macos" => Manager::Finder,
            "windows" => Manager::FileExplorer,
            _ => Manager::Files,
        });
    }
    match env.os.as_str() {
        "macos" => Some(Manager::Finder),
        "windows" => Some(Manager::FileExplorer),
        // xdg-open without a graphical session fails silently, so it is not offered.
        _ => (env.graphical && on_path("xdg-open", env, disk).is_some()).then_some(Manager::Files),
    }
}

/// The program and arguments that open (`reveal: false`) or select (`reveal: true`) `target` in the file manager.
/// `wait`: the exit status tells whether it worked (`open -R`). Windows' `/select,"…"` is one raw argument.
#[derive(Debug, PartialEq, Eq)]
pub struct Launch {
    pub command: PathBuf,
    pub args: Vec<String>,
    pub raw: bool,
    pub wait: bool,
}

pub fn manager_launch(env: &Env, target: &Path, is_dir: bool, reveal: bool) -> Launch {
    let text = target.to_string_lossy().into_owned();
    if let Some(fake) = &env.fake {
        let args = if reveal { vec!["--reveal".to_string(), text] } else { vec![text] };
        return Launch { command: fake.join("file-manager"), args, raw: false, wait: true };
    }
    match env.os.as_str() {
        "macos" => Launch { command: "open".into(), args: if reveal { vec!["-R".into(), text] } else { vec![text] }, raw: false, wait: reveal },
        "windows" if reveal => Launch { command: "explorer.exe".into(), args: vec![format!("/select,\"{}\"", text.replace('/', "\\"))], raw: true, wait: false },
        "windows" => Launch { command: "explorer.exe".into(), args: vec![text.replace('/', "\\")], raw: false, wait: false },
        _ => {
            // xdg-open cannot select an item: it opens the folder that holds it.
            let shown = if reveal && !is_dir { target.parent().map(|parent| parent.to_string_lossy().into_owned()).unwrap_or(text) } else { text };
            Launch { command: "xdg-open".into(), args: vec![shown], raw: false, wait: false }
        }
    }
}

/// Bundles that run when opened as a folder.
const RUNNABLE_FOLDERS: &[&str] = &["app", "appex", "pkg", "mpkg", "prefpane", "workflow", "action", "saver", "qlgenerator", "kext", "scptd", "service"];

/// Files a default app would run rather than show.
const RUNNABLE_FILES: &[&str] = &[
    "app",
    "command",
    "tool",
    "terminal",
    "sh",
    "bash",
    "zsh",
    "fish",
    "csh",
    "ksh",
    "tcsh",
    "exe",
    "com",
    "bat",
    "cmd",
    "ps1",
    "psm1",
    "psd1",
    "vbs",
    "vbe",
    "js",
    "jse",
    "wsf",
    "wsh",
    "msi",
    "msp",
    "mst",
    "scr",
    "pif",
    "lnk",
    "url",
    "hta",
    "cpl",
    "msc",
    "reg",
    "inf",
    "gadget",
    "jar",
    "jnlp",
    "desktop",
    "scpt",
    "applescript",
    "workflow",
    "pkg",
    "mpkg",
    "dmg",
    "webloc",
    "inetloc",
    "fileloc",
    "py",
    "pyw",
    "pyc",
    "rb",
    "pl",
    "php",
    "lua",
    "appimage",
    "run",
    "bin",
    "deb",
    "rpm",
    "apk",
    "ipa",
    "xpi",
    "crx",
    "mobileconfig",
    "plugin",
    "osax",
];

/// Whether "Open" with the default app is refused for this item: it would start a program, not show a file.
pub fn runs_when_opened(path: &Path, is_dir: bool, executable: bool) -> bool {
    let ext = path.extension().and_then(|ext| ext.to_str()).map(str::to_ascii_lowercase);
    if is_dir {
        return ext.is_some_and(|ext| RUNNABLE_FOLDERS.contains(&ext.as_str()));
    }
    executable || ext.is_some_and(|ext| RUNNABLE_FILES.contains(&ext.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, BTreeSet};

    #[derive(Default)]
    struct FakeDisk(BTreeSet<PathBuf>);

    impl FakeDisk {
        fn with(files: &[&str]) -> Self {
            Self(files.iter().map(PathBuf::from).collect())
        }
    }

    impl Disk for FakeDisk {
        fn is_file(&self, path: &Path) -> bool {
            self.0.contains(path)
        }
        fn list(&self, dir: &Path) -> Vec<String> {
            let mut names = BTreeMap::new();
            for file in &self.0 {
                if let Ok(rest) = file.strip_prefix(dir)
                    && let Some(first) = rest.components().next()
                {
                    names.insert(first.as_os_str().to_string_lossy().into_owned(), ());
                }
            }
            names.into_keys().collect()
        }
    }

    fn env(os: &str) -> Env {
        Env { os: os.into(), path: vec!["/usr/bin".into(), "/opt/homebrew/bin".into()], home: Some("/Users/me".into()), ..Env::default() }
    }

    fn args(id: &str, target: &str, is_dir: bool, line: Option<u32>, column: Option<u32>) -> Vec<String> {
        editor_args(find(id).unwrap(), target, is_dir, Some("/work/repo"), line, column)
    }

    #[test]
    fn the_list_matches_t3_codes_twenty_two_editors_in_order() {
        let ids: Vec<_> = EDITORS.iter().map(|editor| editor.id).collect();
        assert_eq!(
            ids,
            [
                "cursor",
                "trae",
                "kiro",
                "vscode",
                "vscode-insiders",
                "vscodium",
                "zed",
                "antigravity",
                "idea",
                "aqua",
                "clion",
                "datagrip",
                "dataspell",
                "goland",
                "phpstorm",
                "pycharm",
                "rider",
                "rubymine",
                "rustrover",
                "webstorm",
                "file-manager",
                "devin"
            ]
        );
        assert!(find("sh").is_none() && find("../code").is_none());
    }

    #[test]
    fn each_launch_style_places_the_line_and_column_like_t3() {
        assert_eq!(args("vscode", "/w/a.rs", false, Some(12), Some(4)), ["--goto", "/w/a.rs:12:4"]);
        assert_eq!(args("vscode", "/w/a.rs", false, None, None), ["/w/a.rs"]);
        assert_eq!(args("vscode", "/w/src", true, Some(3), None), ["--new-window", "/w/src"]);
        // A numeric colon segment in the name would be split by VS Code.
        assert_eq!(args("vscode", "/w/v:12", false, Some(2), None), ["/w/v:12"]);
        assert_eq!(args("vscode", "/w/build:2026/a.rs", false, Some(2), None), ["--goto", "/w/build:2026/a.rs:2"]);
        assert_eq!(args("cursor", "/w/a.rs", false, Some(1), None), ["--classic", "--goto", "/w/a.rs:1"]);
        assert_eq!(args("kiro", "/w/a.rs", false, None, None), ["ide", "/w/a.rs"]);
        assert_eq!(args("zed", "/w/a.rs", false, Some(5), Some(2)), ["/w/a.rs:5:2"]);
        assert_eq!(args("zed", "/w/v:12", false, Some(5), None), ["/w/v:12"]);
        // JetBrains counts columns from 0 and opens the project for a positioned file.
        assert_eq!(args("idea", "/w/a.rs", false, Some(7), Some(3)), ["/work/repo", "--line", "7", "--column", "2", "/w/a.rs"]);
        assert_eq!(args("rustrover", "/w/a.rs", false, None, Some(3)), ["/w/a.rs"]);
        assert_eq!(args("goland", "/w/a.rs", false, Some(0), None), ["/w/a.rs"]);
    }

    #[test]
    fn a_cmd_shim_never_gets_a_quote_or_a_line_break() {
        let unsafe_args = vec!["C:\\w\\a\"b.rs".to_string()];
        assert!(shim_unsafe(Path::new("C:\\VS Code\\bin\\code.cmd"), &unsafe_args));
        assert!(shim_unsafe(Path::new("code.BAT"), &["a\nb".to_string()]));
        assert!(!shim_unsafe(Path::new("code.exe"), &unsafe_args));
        assert!(!shim_unsafe(Path::new("code.cmd"), &["C:\\w\\a b.rs".to_string()]));
    }

    #[test]
    fn editors_are_found_on_path_in_app_bundles_and_in_jetbrains_toolbox() {
        let disk = FakeDisk::with(&[
            "/opt/homebrew/bin/code",
            "/Applications/Cursor.app/Contents/Resources/app/bin/cursor",
            "/Applications/IntelliJ IDEA 2026.1.app/Contents/MacOS/idea",
            "/Users/me/Library/Application Support/JetBrains/Toolbox/scripts/goland2",
            "/Users/me/Library/Application Support/JetBrains/Toolbox/scripts/goland10",
            "/Applications/Zed Preview.app/Contents/MacOS/cli",
            "/Applications/Zed.app/Contents/MacOS/cli",
            "/usr/bin/zed",
        ]);
        let mac = env("macos");
        let found = |id| resolve(find(id).unwrap(), &mac, &disk);
        assert_eq!(found("vscode"), Some("/opt/homebrew/bin/code".into()));
        assert_eq!(found("cursor"), Some("/Applications/Cursor.app/Contents/Resources/app/bin/cursor".into()));
        assert_eq!(found("idea"), Some("/Applications/IntelliJ IDEA 2026.1.app/Contents/MacOS/idea".into()));
        assert_eq!(found("goland"), Some("/Users/me/Library/Application Support/JetBrains/Toolbox/scripts/goland2".into()));
        // OpenZFS installs a `zed` too: the stable bundle wins on macOS.
        assert_eq!(found("zed"), Some("/Applications/Zed.app/Contents/MacOS/cli".into()));
        assert_eq!(found("trae"), None);
        assert_eq!(found("file-manager"), None);
        // Not a version: `IntelliJ IDEA Helper.app` must not match.
        assert!(!is_versioned_bundle("IntelliJ IDEA Helper.app", "IntelliJ IDEA"));
    }

    #[test]
    fn linux_prefers_zeditor_and_windows_finds_vs_codes_cmd_launcher() {
        let linux = Env { os: "linux".into(), path: vec!["/usr/bin".into()], home: Some("/home/me".into()), ..Env::default() };
        let disk = FakeDisk::with(&["/usr/bin/zed", "/usr/bin/zeditor", "/home/me/.local/share/JetBrains/Toolbox/scripts/pycharm"]);
        assert_eq!(resolve(find("zed").unwrap(), &linux, &disk), Some("/usr/bin/zeditor".into()));
        assert_eq!(resolve(find("pycharm").unwrap(), &linux, &disk), Some("/home/me/.local/share/JetBrains/Toolbox/scripts/pycharm".into()));
        let windows = Env { os: "windows".into(), local_app_data: Some("C:/Users/me/AppData/Local".into()), ..Env::default() };
        let disk = FakeDisk::with(&["C:/Users/me/AppData/Local/Programs/Microsoft VS Code/bin/code.cmd"]);
        assert_eq!(resolve(find("vscode").unwrap(), &windows, &disk), Some("C:/Users/me/AppData/Local/Programs/Microsoft VS Code/bin/code.cmd".into()));
    }

    #[test]
    fn under_fake_editors_only_that_folder_counts() {
        let fake = Env { fake: Some("/tmp/fake".into()), ..env("macos") };
        let disk = FakeDisk::with(&["/opt/homebrew/bin/code", "/tmp/fake/zed", "/tmp/fake/file-manager"]);
        assert_eq!(resolve(find("vscode").unwrap(), &fake, &disk), None);
        assert_eq!(resolve(find("zed").unwrap(), &fake, &disk), Some("/tmp/fake/zed".into()));
        assert_eq!(file_manager(&fake, &disk), Some(Manager::Finder));
        assert_eq!(manager_launch(&fake, Path::new("/w/a.rs"), false, true).args, ["--reveal", "/w/a.rs"]);
    }

    #[test]
    fn explorer_needs_an_interactive_session_even_if_the_program_is_installed() {
        let disk = FakeDisk::with(&["/tmp/fake/file-manager"]);
        for (session, shell, available) in [(Some(0), true, false), (Some(1), false, false), (Some(1), true, true), (None, false, false), (None, true, true)] {
            let env = Env { graphical: windows_desktop(session, shell), fake: Some("/tmp/fake".into()), ..env("windows") };
            assert_eq!(file_manager(&env, &disk), available.then_some(Manager::FileExplorer));
            assert_eq!(check_file_manager_session(&env).is_ok(), available);
        }
    }

    #[test]
    fn the_file_manager_reveals_like_t3_on_each_system() {
        let disk = FakeDisk::default();
        assert_eq!(file_manager(&env("macos"), &disk), Some(Manager::Finder));
        assert_eq!(manager_launch(&env("macos"), Path::new("/w/a b.rs"), false, true), Launch { command: "open".into(), args: vec!["-R".into(), "/w/a b.rs".into()], raw: false, wait: true });
        let windows = manager_launch(&env("windows"), Path::new("C:/w/a.rs"), false, true);
        assert_eq!((windows.args, windows.raw), (vec!["/select,\"C:\\w\\a.rs\"".to_string()], true));
        assert_eq!(file_manager(&env("windows"), &disk), None);
        assert_eq!(file_manager(&Env { graphical: true, ..env("windows") }, &disk), Some(Manager::FileExplorer));
        let headless = Env { os: "linux".into(), path: vec!["/usr/bin".into()], ..Env::default() };
        let with_xdg = FakeDisk::with(&["/usr/bin/xdg-open"]);
        assert_eq!(file_manager(&headless, &with_xdg), None);
        let desktop = Env { graphical: true, ..headless };
        assert_eq!(file_manager(&desktop, &with_xdg), Some(Manager::Files));
        assert_eq!(manager_launch(&desktop, Path::new("/w/src/a.rs"), false, true).args, ["/w/src"]);
    }

    #[test]
    fn opening_with_the_default_app_refuses_what_would_run() {
        for (path, is_dir, executable) in
            [("tool.command", false, false), ("Setup.EXE", false, false), ("x.py", false, false), ("Thing.app", true, false), ("run", false, true), ("x.desktop", false, false)]
        {
            assert!(runs_when_opened(Path::new(path), is_dir, executable), "{path}");
        }
        for (path, is_dir) in [("README.md", false), ("photo.png", false), ("src", true), ("doc.pdf", false), ("build.app.d", true)] {
            assert!(!runs_when_opened(Path::new(path), is_dir, false), "{path}");
        }
    }
}
