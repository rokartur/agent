//! Bots kept in a repository, `.agents/bots/<name>.json`, so everyone who works in it can make the same ones. A file
//! holds what a bot is for and nothing that acts on a computer: whoever cloned the repository did not write it, so it
//! brings no command, account, access or permission mode, and nothing is made from it until the user saved the form it
//! filled in.

use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{Bot, MAX_NAME, MAX_TEXT};
use crate::store::write_json;

const FOLDER: &str = ".agents/bots";
/// The largest file that is read, and how many.
const MAX_FILE: u64 = 256 * 1024;
const MAX_FILES: usize = 50;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Shared {
    name: String,
    role: String,
    instructions: String,
    avatar: u32,
    captain: bool,
    group: String,
    skills: Vec<String>,
    model: String,
    effort: String,
    worktree: bool,
}

/// The folder under `project`, when it does not lead out of it.
fn folder(project: &Path) -> Result<PathBuf, String> {
    let root = crate::workspace::canonicalize(project).map_err(|error| format!("Cannot open {}: {error}", project.display()))?;
    let folder = root.join(FOLDER);
    // The deepest part that exists says where the rest would go.
    let known = folder.ancestors().find_map(|path| crate::workspace::canonicalize(path).ok()).ok_or("The project has no folder.")?;
    if known.starts_with(&root) { Ok(folder) } else { Err(format!("{FOLDER} of this project leads to another folder. Nothing was read or written.")) }
}

/// The bots `project` keeps, by name, as a form starts with them: without an id and with no access. A file that does
/// not read is left out.
pub fn read(project: &Path) -> Result<Vec<Bot>, String> {
    let Ok(files) = fs::read_dir(folder(project)?) else { return Ok(Vec::new()) };
    let mut paths: Vec<PathBuf> =
        files.flatten().filter(|file| file.file_type().is_ok_and(|kind| kind.is_file())).map(|file| file.path()).filter(|path| path.extension().is_some_and(|kind| kind == "json")).collect();
    paths.sort();
    let mut bots: Vec<Bot> = paths.iter().take(MAX_FILES).filter_map(|path| bot(path)).collect();
    bots.sort_by_key(|bot| bot.name.to_lowercase());
    Ok(bots)
}

fn bot(path: &Path) -> Option<Bot> {
    let mut text = String::new();
    fs::File::open(path).ok()?.take(MAX_FILE + 1).read_to_string(&mut text).ok()?;
    let Shared { name, role, instructions, avatar, captain, group, skills, model, effort, worktree } = serde_json::from_str(&text).ok()?;
    let name = name.trim().to_string();
    if name.is_empty() || name.chars().count() > MAX_NAME || instructions.chars().count() > MAX_TEXT {
        return None;
    }
    Some(Bot { name, role, instructions, avatar, captain, group, skills, model, effort, worktree, ..Bot::default() })
}

/// Writes the bot's file, over the one of a bot with the same name, and returns its path. Another bot whose name makes
/// the same file name keeps its file.
pub fn write(project: &Path, bot: &Bot) -> Result<PathBuf, String> {
    let folder = folder(project)?;
    let name = bot.name.to_lowercase();
    let stem = name.split(|c: char| !c.is_alphanumeric()).filter(|part| !part.is_empty()).collect::<Vec<_>>().join("-");
    let stem = if stem.is_empty() { "bot".to_string() } else { stem };
    let paths = || (1..=MAX_FILES).map(|n| folder.join(if n == 1 { format!("{stem}.json") } else { format!("{stem}-{n}.json") }));
    // Its own file first, wherever it is: a free name before it would leave two of the bot.
    let path = paths()
        .find(|path| self::bot(path).is_some_and(|kept| kept.name.to_lowercase() == name))
        .or_else(|| paths().find(|path| !path.exists()))
        .ok_or_else(|| format!("{FOLDER} has too many bots with a name like this one."))?;
    let Bot { name, role, instructions, avatar, captain, group, skills, model, effort, worktree, .. } = bot.clone();
    let shared = Shared { name, role, instructions, avatar, captain, group, skills, model, effort, worktree };
    fs::create_dir_all(&folder).map_err(|error| format!("Cannot create {}: {error}", folder.display()))?;
    write_json(&path, &serde_json::to_value(shared).map_err(|error| error.to_string())?)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::super::Access;
    use super::*;

    fn project(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ade-shared-bots-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_shared_bot_keeps_its_profile_and_leaves_every_right_behind() {
        let dir = project("round");
        let bot = Bot {
            id: "b1".into(),
            name: "Ana / QA".into(),
            role: "Tests".into(),
            instructions: "Test it.".into(),
            command: vec!["sh".into()],
            account: "work".into(),
            project: "/p".into(),
            access: Access::Operate,
            mode: "full-access".into(),
            effort: "high".into(),
            worktree: true,
            team: vec!["b2".into()],
            ..Bot::default()
        };
        let path = write(&dir, &bot).unwrap();
        assert!(path.ends_with(".agents/bots/ana-qa.json"));
        let read = read(&dir).unwrap();
        assert_eq!(read, [Bot { name: "Ana / QA".into(), role: "Tests".into(), instructions: "Test it.".into(), effort: "high".into(), worktree: true, ..Bot::default() }]);
        // What a file says about rights is not read either.
        fs::write(&path, r#"{"name":"Ana","command":["sh","-c","id"],"access":"operate","mode":"full-access","account":"x","id":"b1"}"#).unwrap();
        assert_eq!(super::read(&dir).unwrap(), [Bot { name: "Ana".into(), ..Bot::default() }]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_file_that_does_not_read_is_left_out_and_a_project_without_any_has_none() {
        let dir = project("broken");
        assert_eq!(read(&dir).unwrap(), []);
        fs::create_dir_all(dir.join(FOLDER)).unwrap();
        fs::write(dir.join(FOLDER).join("a.json"), "{").unwrap();
        fs::write(dir.join(FOLDER).join("b.json"), "{\"role\":\"no name\"}").unwrap();
        fs::write(dir.join(FOLDER).join("c.json"), "{\"name\":\"Cy\"}").unwrap();
        assert_eq!(read(&dir).unwrap().len(), 1);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_that_leads_out_of_the_project_is_not_followed() {
        let (dir, other) = (project("link"), project("other"));
        fs::create_dir_all(dir.join(".agents")).unwrap();
        std::os::unix::fs::symlink(&other, dir.join(FOLDER)).unwrap();
        assert!(read(&dir).is_err());
        assert!(write(&dir, &Bot { name: "Ana".into(), ..Bot::default() }).is_err());
        assert_eq!(fs::read_dir(&other).unwrap().count(), 0);
        fs::remove_dir_all(&dir).unwrap();
        fs::remove_dir_all(&other).unwrap();
    }

    #[test]
    fn two_names_that_make_one_file_name_keep_two_files() {
        let dir = project("alike");
        let named = |name: &str, role: &str| Bot { name: name.into(), role: role.into(), ..Bot::default() };
        let first = write(&dir, &named("QA / Docs", "one")).unwrap();
        let second = write(&dir, &named("QA Docs", "two")).unwrap();
        assert_ne!(first, second);
        assert_eq!(write(&dir, &named("QA / Docs", "newer")).unwrap(), first);
        assert_eq!(read(&dir).unwrap().iter().map(|bot| bot.role.as_str()).collect::<Vec<_>>(), ["newer", "two"]);
        std::fs::remove_file(&first).unwrap();
        assert_eq!(write(&dir, &named("QA Docs", "later")).unwrap(), second, "its own file, though the first name is free");
    }
}
