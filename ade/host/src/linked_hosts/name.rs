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

/// The name this computer goes by, and whether the person gave it: without one it is the machine's.
pub fn shown(root: &Path) -> Result<(String, bool), String> {
    if let Some(name) = saved(root)? {
        return Ok((name, true));
    }
    let name = super::device_name();
    Ok((if name.is_empty() { "This computer".into() } else { name }, false))
}

/// Gives this computer `name`, or its machine name again without one.
pub fn save(root: &Path, name: Option<&str>) -> Result<(), String> {
    let name = name.map(validate).transpose()?;
    let mut directory = std::fs::DirBuilder::new();
    directory.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        directory.mode(0o700);
    }
    directory.create(root).map_err(|e| e.to_string())?;
    ade_core::store::write_json(&root.join(FILE), &serde_json::json!(name))
}
