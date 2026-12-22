//! fx backend probes use process-local overrides. Do not write the shared CLI profile.
use super::{Model, TerminalCommand, catalog, config, probe};
use ade_core::{
    agents::FxSession,
    event::{Choice, Command},
    store::Store,
};
use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
};
use tauri::State;

pub(super) fn supports(v: &str, patch: u32) -> bool {
    let mut v = v.trim().trim_start_matches('v').split('.').map(|s| s.parse::<u32>());
    matches!((v.next(),v.next(),v.next()),(Some(Ok(a)),Some(Ok(b)),Some(Ok(c))) if (a,b,c)>=(0,0,patch))
}
fn home(env: &[(String, String)]) -> Option<PathBuf> {
    env.iter()
        .rev()
        .find(|(k, _)| k == "FX_HOME")
        .map(|(_, v)| PathBuf::from(v))
        .or_else(|| std::env::var_os("FX_HOME").map(PathBuf::from))
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::home_dir().map(|h| h.join(".fx")))
}
fn read(path: &Path) -> Option<String> {
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > 1024 * 1024 {
        return None;
    }
    std::fs::read_to_string(path).ok()
}
fn backend(bin: &Path, env: &[(String, String)], id: &str, name: &str) -> (Vec<Model>, Option<(String, String)>) {
    let mut env = env.to_vec();
    env.push(("FX_PROVIDER".into(), id.to_owned()));
    env.push(("FX_MODEL".into(), "default".into()));
    let Some(status) = probe::fx_output(bin, &["status", "--json"], &env).and_then(|s| serde_json::from_str::<Value>(&s).ok()) else {
        return (vec![], None);
    };
    if status["auth"] == "missing" {
        let hint = match id {
            "gateway" => "fx login".to_owned(),
            "google" | "codex" | "grok" => format!("fx login {id}"),
            _ => format!("Check the {id} configuration in fx."),
        };
        return (vec![], Some((name.into(), hint)));
    }
    let mut models = probe::fx_output(bin, &["models", "--json"], &env).and_then(|s| probe::fx_models(&s, "")).unwrap_or_default();
    for m in &mut models {
        m.id = format!("{id}:{}", m.id);
        m.description = name.into();
        if m.efforts.iter().any(|e| e == "medium") {
            m.default_effort = "medium".into();
        }
    }
    (models, None)
}
pub(super) fn catalogue(bin: &Path, env: &[(String, String)]) -> (Vec<Model>, Vec<(String, String)>) {
    let mut backends: Vec<(String, String)> =
        [("gateway", "Vercel AI Gateway"), ("google", "Google"), ("codex", "Codex subscription"), ("grok", "Grok subscription")].into_iter().map(|(i, n)| (i.into(), n.into())).collect();
    if let Some(settings) = home(env).and_then(|p| read(&p.join("settings.json"))).and_then(|s| serde_json::from_str::<Value>(&s).ok())
        && let Some(map) = settings["providers"].as_object()
    {
        for id in map.keys().take(32) {
            if id.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
                && id.len() <= 128
                && id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
                && !backends.iter().any(|(i, _)| id.eq_ignore_ascii_case(i))
            {
                backends.push((id.clone(), id.clone()));
            }
        }
    }
    let mut models = vec![];
    let mut hints = vec![];
    for batch in backends.chunks(4) {
        std::thread::scope(|scope| {
            let work = batch.iter().map(|(id, name)| scope.spawn(move || backend(bin, env, id, name))).collect::<Vec<_>>();
            for job in work {
                if let Ok((rows, hint)) = job.join() {
                    models.extend(rows);
                    hints.extend(hint);
                }
            }
        });
    }
    (models, hints)
}
fn skills(cwd: &Path, env: &[(String, String)]) -> Vec<Command> {
    let Some(user) = std::env::home_dir() else { return vec![] };
    let mut roots = vec![];
    if crate::tool_settings::trusted(&user, cwd) {
        roots.push(cwd.to_path_buf());
    }
    roots.push(user);
    let mut dirs = vec![];
    for root in roots {
        for rel in [".fx/skills", ".agents/skills", ".claude/skills", ".codex/skills", ".config/opencode/skills", ".claw/skills"] {
            dirs.push(root.join(rel));
        }
    }
    if let Some(profile) = home(env) {
        dirs.push(profile.join("skills"));
    }
    let mut names = std::collections::BTreeMap::new();
    for dir in dirs {
        if dir.is_symlink() {
            continue;
        }
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten().take(512) {
            if !entry.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            let Some(source) = read(&entry.path().join("SKILL.md")) else {
                continue;
            };
            let mut lines = source.lines();
            if lines.next().map(str::trim) != Some("---") {
                continue;
            }
            let header = lines.take_while(|line| line.trim() != "---").take(64).collect::<Vec<_>>();
            let field = |key: &str| header.iter().find_map(|line| line.strip_prefix(key)).unwrap_or_default().trim().trim_matches(['\'', '"']).to_owned();
            let name = field("name:");
            if name.is_empty() || name.len() > 128 || !name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')) {
                continue;
            }
            names.entry(name.clone()).or_insert_with(|| Command {
                name: format!("skill:{name}"),
                description: field("description:").chars().take(400).collect(),
                hint: "fx-skill".into(),
                wait_for_turn: None,
            });
        }
    }
    names.into_values().collect()
}
pub(crate) fn session(command: &[String], vars: &[(String, String)], cwd: &Path) -> Result<FxSession, String> {
    let bin = command.first().and_then(|s| catalog::locate(s)).ok_or("Choose the fx binary in Providers.")?;
    let env = vars.iter().filter(|(_, v)| config::reference(v).is_none()).cloned().collect::<Vec<_>>();
    let version = probe::fx_output(&bin, &["--version"], &env).map(|s| probe::version_in(&s)).unwrap_or_default();
    if !supports(&version, 13) {
        return Err("Use fx 0.0.13 or later.".into());
    }
    let choices = catalogue(&bin, &env).0.into_iter().map(|m| Choice { value: m.id, name: m.name, description: m.description, audio_input: None }).collect();
    Ok(FxSession { choices, commands: skills(cwd, &env), full: supports(&version, 14) })
}

fn updater(path: &Path) -> Result<Vec<String>, String> {
    let real = path.canonicalize().map_err(|_| "Choose the installed fx executable.")?;
    // The owners below are named with `/`, also where the system separates folders with `\`.
    let slashed = |path: &Path| if cfg!(windows) { path.to_string_lossy().replace('\\', "/") } else { path.to_string_lossy().into_owned() };
    let (text, original) = (slashed(&real), slashed(path));
    if [".local/share/mise/", "/mise/", "/nix/store/", "/opt/local/", "/Caskroom/"].iter().any(|part| text.contains(part) || original.contains(part)) {
        return Err("Update fx through its package manager.".into());
    }
    if let Some((_, formula)) = text.split_once("/Cellar/") {
        if !formula.starts_with("fx-agent/") {
            return Err("Update this formula through Homebrew.".into());
        }
        let brew = real.ancestors().filter(|folder| folder.ends_with("Cellar")).last().and_then(Path::parent).ok_or("Homebrew is unavailable.")?.join("bin").join("brew");
        if !brew.is_file() {
            return Err("Homebrew is unavailable.".into());
        }
        return Ok(vec![brew.to_string_lossy().into(), "upgrade".into(), "fx-agent".into()]);
    }
    if real.file_stem().and_then(|n| n.to_str()) != Some("fx") {
        return Err("Update this fx channel manually.".into());
    }
    Ok(vec![real.to_string_lossy().into(), "upgrade".into()])
}
#[tauri::command]
pub fn provider_fx_update(store: State<Mutex<Store>>, confirmed: bool) -> Result<TerminalCommand, String> {
    let store = store.lock().unwrap();
    if !confirmed || store.locked(&["providers"]) || store.locked(&["agents"]) || config::read(&store).disabled.iter().any(|v| v == "fx") {
        return Err("Confirm an update for an enabled, unmanaged fx installation.".into());
    }
    if store.sessions().iter().any(|s| s.command == ["fx", "acp"] && store.running().contains(&s.id)) {
        return Err("Finish running fx turns before updating.".into());
    }
    let mut command = vec!["fx".to_string()];
    super::profile::apply(&store, "fx", "", &mut command, &mut vec![]);
    let bin = catalog::locate(&command[0]).ok_or("Choose an installed fx executable.")?;
    let version = probe::fx_output(&bin, &["--version"], &[]).unwrap_or_default();
    if version.contains("dev") || !supports(&probe::version_in(&version), 13) {
        return Err("Update this fx build manually.".into());
    }
    #[cfg(target_os = "macos")]
    if !probe::fx_output(Path::new("/usr/bin/uname"), &["-r"], &[]).is_some_and(|s| s.split('.').next().and_then(|n| n.parse::<u32>().ok()).is_some_and(|major| major >= 24)) {
        return Err("Updating fx requires macOS 15 or later.".into());
    }
    Ok(TerminalCommand { command: updater(&bin)?, title: "Update fx".into(), hint: "Restart existing fx threads after the update.".into() })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn update_validates_ownership_and_major_version() {
        assert!(supports("0.0.13", 13) && !supports("0.0.13", 14) && supports("0.0.14", 14));
        let dir = tempfile::tempdir().unwrap();
        let touch = |name: &str| {
            let file = dir.path().join(name);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(&file, b"").unwrap();
            file
        };
        let standalone = touch("bin/fx");
        assert_eq!(updater(&standalone).unwrap()[1], "upgrade");
        let brew = touch("bin/brew");
        let pkg = touch("Cellar/fx-agent/1/bin/fx");
        assert_eq!(updater(&pkg).unwrap(), [brew.canonicalize().unwrap().to_string_lossy().to_string(), "upgrade".into(), "fx-agent".into()]);
        for name in ["Cellar/fx/1/bin/fx", "mise/installs/fx", "nix/store/fx", "bin/fx-dev"] {
            assert!(updater(&touch(name)).is_err())
        }
    }
}
