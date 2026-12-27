//! The shared name is independent of each peer's local alias and icon.
//! Keep it in its own file so an offline rename never rewrites live settings.
use super::model;
use std::path::Path;

const FILE: &str = "environment-name.json";

pub(super) fn saved(root: &Path) -> Result<Option<String>, String> {
    let path = root.join(FILE);
    match std::fs::symlink_metadata(&path) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Ok(info) if info.is_file() && info.len() <= 1024 => {}
        _ => return Err("Cannot read the environment name.".into()),
    }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let name: Option<String> = serde_json::from_slice(&bytes).map_err(|_| "Invalid saved environment name.")?;
    name.map(|value| validate(&value).map(str::to_owned)).transpose()
}

fn validate(input: &str) -> Result<&str, String> {
    let name = input.trim();
    if name.is_empty() || name.chars().any(char::is_control) || name.encode_utf16().count() > model::LABEL_MAX {
        return Err(format!("Use a name of 1 to {} characters, or --reset for the machine name.", model::LABEL_MAX));
    }
    Ok(name)
}

fn run(root: &Path, args: &[String]) -> Result<String, String> {
    let value = match args {
        [] => {
            return Ok(saved(root)?.unwrap_or_else(|| {
                let name = super::device_name();
                if name.is_empty() { "This computer".into() } else { format!("{name} (the machine name)") }
            }));
        }
        [flag] if flag == "--reset" => None,
        [name] if !name.starts_with("--") => Some(validate(name)?),
        _ => return Err("Usage: environment name [NAME | --reset]".into()),
    };
    let mut directory = std::fs::DirBuilder::new();
    directory.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        directory.mode(0o700);
    }
    directory.create(root).map_err(|e| e.to_string())?;
    ade_core::store::write_json(&root.join(FILE), &serde_json::json!(value))?;
    Ok(value.map_or_else(|| "This environment uses its machine name again.".into(), |name| format!("Renamed this environment to {name}.")))
}

pub fn cli(args: &[String]) -> Option<i32> {
    let [_, command, action, rest @ ..] = args else { return None };
    if command != "environment" || action != "name" {
        return None;
    }
    let result = std::env::home_dir().ok_or_else(|| "Missing home folder.".to_string()).and_then(|home| run(&home.join(".agents/app"), rest));
    Some(match result {
        Ok(text) => {
            println!("{text}");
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
    #[test]
    fn offline_name_survives_bad_input_and_resets_independently_of_aliases() {
        let home = tempfile::tempdir().unwrap();
        let root = home.path().join(".agents/app");
        assert_eq!(saved(&root), Ok(None));
        run(&root, &["  Studio  ".into()]).unwrap();
        for bad in [" ".into(), "x".repeat(65), "x\ny".into(), "😊".repeat(33)] {
            assert!(run(&root, &[bad]).is_err());
        }
        assert!(run(&root, &["--reset".into(), "New".into()]).is_err());
        assert_eq!(run(&root, &[]).unwrap(), "Studio");
        run(&root, &["--reset".into()]).unwrap();
        assert_eq!(saved(&root), Ok(None));
    }
}
