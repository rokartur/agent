//! `Agent theme`: publish a theme for this computer and set the one its windows show, with or without the app running.
use std::fs;
use std::path::{Path, PathBuf};

use crate::themes::{self, Set};

const USAGE: &str = "Usage: Agent theme set <theme id or file.json> [--id <id>] | clear | show [--base-dir <dir>]
  set    Show a built-in or published theme in the windows of this computer. A path to a theme file publishes it first,
         under its file name or --id.
  clear  Set no theme for this computer. The windows keep the one they show.
  show   Print the theme that is set and the published ones.
  --base-dir <dir>  The app's data folder, ~/.agents/app unless given.";

struct Args<'a> {
    words: Vec<&'a str>,
    id: Option<&'a str>,
    root: PathBuf,
}

fn parse<'a>(args: &'a [String], home: &Path) -> Result<Args<'a>, String> {
    let mut parsed = Args { words: Vec::new(), id: None, root: home.join(".agents").join("app") };
    let mut args = args.iter().map(String::as_str);
    while let Some(arg) = args.next() {
        let (name, inline) = arg.split_once('=').map_or((arg, None), |(name, value)| (name, Some(value)));
        match name {
            "--id" | "--base-dir" => {
                let value = inline.or_else(|| args.next()).filter(|value| !value.is_empty()).ok_or_else(|| format!("{name} needs a value.\n{USAGE}"))?;
                if name == "--id" {
                    parsed.id = Some(value);
                } else {
                    parsed.root = expand(value, home);
                }
            }
            "--help" | "-h" => return Err(USAGE.into()),
            _ if arg.starts_with('-') => return Err(format!("Unknown option {arg}.\n{USAGE}")),
            _ => parsed.words.push(arg),
        }
    }
    Ok(parsed)
}

/// `~` where the shell left it, as in `--base-dir=~/x`.
fn expand(path: &str, home: &Path) -> PathBuf {
    match path.strip_prefix('~') {
        Some("") => home.into(),
        Some(rest) if rest.starts_with(['/', '\\']) => home.join(&rest[1..]),
        _ => path.into(),
    }
}

/// Only what is written as a path is one: the id of a theme never publishes a file of that name in the current folder.
fn is_path(target: &str) -> bool {
    target.to_ascii_lowercase().ends_with(".json") || target.contains(['/', '\\']) || target.starts_with('~')
}

fn set(target: &str, args: &Args, home: &Path, now: u64) -> Result<String, String> {
    if !is_path(target) {
        if args.id.is_some() {
            return Err(format!("--id names the theme a file is published under, and \"{target}\" is not a path to one."));
        }
        themes::apply(&args.root, Set { theme: Some(target), ..Set::default() }, now)?;
        return Ok(format!("The theme for this computer is \"{target}\"."));
    }
    let path = expand(target, home);
    let unreadable = |error: String| format!("Cannot read the theme file {}: {error}.", path.display());
    let metadata = fs::metadata(&path).map_err(|error| unreadable(error.to_string()))?;
    if !metadata.is_file() {
        return Err(unreadable("it is not a regular file".into()));
    }
    let text = fs::read_to_string(&path).map_err(|error| unreadable(error.to_string()))?;
    let stem = path.file_name().and_then(|name| name.to_str()).unwrap_or_default();
    let stem = if stem.to_ascii_lowercase().ends_with(".json") { &stem[..stem.len() - 5] } else { stem };
    let id = args.id.unwrap_or(stem);
    themes::apply(&args.root, Set { theme: Some(id), file: Some(&text), appearance: None }, now)?;
    Ok(format!("Published {} as \"{id}\" and set it as the theme for this computer.", path.display()))
}

fn show(root: &Path) -> Result<String, String> {
    let themes = themes::read(root)?;
    let mut lines = vec![match &themes.selection.theme {
        Some(theme) => format!("Theme for this computer: \"{theme}\"."),
        None => "Theme for this computer: not set.".into(),
    }];
    let ids: Vec<&str> = themes.themes.iter().map(|theme| theme.id.as_str()).collect();
    lines.push(match ids.as_slice() {
        [] => format!("Published themes: none (publish into {}).", themes::dir(root).display()),
        ids => format!("Published themes: {}.", ids.join(", ")),
    });
    lines.extend(themes.skipped.iter().map(|reason| format!("Not used: {reason}")));
    Ok(lines.join("\n"))
}

fn execute(args: &[String], home: &Path, now: u64) -> Result<String, String> {
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        return Ok(USAGE.into());
    }
    let args = parse(args, home)?;
    match args.words.as_slice() {
        ["set", target] if !target.trim().is_empty() => set(target, &args, home, now),
        ["set", ..] => Err(format!("Name one theme. To set none, run Agent theme clear.\n{USAGE}")),
        ["clear"] if args.id.is_none() => themes::clear(&args.root).map(|()| "No theme is set for this computer. The windows keep the one they show.".into()),
        ["show"] if args.id.is_none() => show(&args.root),
        _ => Err(USAGE.into()),
    }
}

pub fn run(args: &[String]) -> Option<i32> {
    if args.get(1)?.as_str() != "theme" {
        return None;
    }
    let Some(home) = std::env::home_dir() else {
        eprintln!("There is no home directory.");
        return Some(1);
    };
    Some(match execute(&args[2..], &home, ade_core::store::now_ms()) {
        Ok(output) => {
            println!("{output}");
            0
        }
        Err(error) => {
            eprintln!("{error}");
            1
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const NIGHT: &str = r##"{"name":"Night","appearance":"dark","canvas":"#101418","accent":"#7aa2f7"}"##;

    fn run(home: &Path, words: &[&str]) -> Result<String, String> {
        execute(&words.iter().map(|word| word.to_string()).collect::<Vec<_>>(), home, 5)
    }

    #[test]
    fn a_theme_is_published_set_shown_and_cleared_without_the_app() {
        let home = tempfile::tempdir().unwrap();
        let home = home.path();
        let root = home.join(".agents/app");
        assert!(run(home, &["show"]).unwrap().contains("not set"));
        fs::write(home.join("Night.JSON"), NIGHT).unwrap();
        // The file's own name is no id here, and a bad one publishes nothing.
        assert!(run(home, &["set", "~/Night.JSON"]).unwrap_err().contains("not a valid theme id"));
        assert!(run(home, &["set", "~/Night.JSON", "--id", "night"]).unwrap().contains("as \"night\""));
        let shown = run(home, &["show"]).unwrap();
        assert!(shown.contains("computer: \"night\".") && shown.contains("Published themes: night."), "{shown}");
        assert!(run(home, &["set", "grove"]).unwrap().contains("\"grove\""));
        assert!(run(home, &["clear"]).unwrap().contains("keep"));
        assert!(run(home, &["show"]).unwrap().contains("not set"));
        assert_eq!(fs::read_to_string(root.join("themes/night.json")).unwrap(), NIGHT);
        // Another data folder has themes of its own.
        let other = home.join("other");
        assert!(run(home, &["set", "night", &format!("--base-dir={}", other.display())]).unwrap_err().contains("not a built-in or published theme"));
        assert!(run(home, &["show", "--base-dir", "~/other"]).unwrap().contains("none"));
    }

    #[test]
    fn a_wrong_call_says_what_is_wrong_and_changes_nothing() {
        let home = tempfile::tempdir().unwrap();
        let home = home.path();
        fs::write(home.join("night"), NIGHT).unwrap();
        fs::write(home.join("system.json"), NIGHT).unwrap();
        for (words, said) in [
            (vec!["set", "night"], "not a built-in or published theme"),
            (vec!["set", "system"], "not a built-in or published theme"),
            (vec!["set", "~/system.json"], "not a valid theme id"),
            (vec!["set", "~/night", "--id", "light"], "not a valid theme id"),
            (vec!["set", "~/night", "--id", "grove"], "not a valid theme id"),
            (vec!["set", "grove", "--id", "x"], "not a path"),
            (vec!["set", "~/none.json"], "Cannot read"),
            (vec!["set", ""], "Name one theme"),
            (vec!["set"], "Name one theme"),
            (vec!["set", "grove", "ocean"], "Name one theme"),
            (vec!["show", "--all"], "Unknown option"),
            (vec!["set", "grove", "--id"], "needs a value"),
            (vec!["list"], "Usage"),
        ] {
            let error = run(home, &words).unwrap_err();
            assert!(error.contains(said), "{words:?}: {error}");
        }
        assert!(run(home, &["--help"]).unwrap().starts_with("Usage"));
        assert!(!home.join(".agents/app/theme.json").exists());
        assert!(themes::published(&home.join(".agents/app/themes")).0.is_empty());
    }
}
