//! Resolve only local raster images for the inert transcript renderer. The MCP
//! server never opens files or sees the result of this operation.
use super::*;
use std::io::Read;

const BUDGET: usize = 4 << 20;
const MAX_IMAGES: usize = 12;
fn allowed(state: &SessionState) -> bool {
    state.mirror.is_none()
        && (state.max_mode.is_empty() || event::mode_within("full-access", &state.max_mode))
        && state.options.iter().find(|o| o.category == "mode").is_some_and(|o| event::mode_within("full-access", &o.current))
}
fn root(app: &AppHandle, id: &str) -> Result<std::path::PathBuf, String> {
    let store = app.state::<Mutex<Store>>();
    let store = store.lock().unwrap();
    let meta = store.session(id).ok_or("Unknown session")?;
    let dir = crate::files::local_folder(&meta)?;
    if meta.private
        || !store.policy.max_mode.is_empty() && !event::mode_within("full-access", &store.policy.max_mode)
        || !meta.max_mode.is_empty() && !event::mode_within("full-access", &meta.max_mode)
    {
        return Err("Local images are disabled for this session.".into());
    }
    let sessions = app.state::<Sessions>();
    let active = sessions.live.lock().unwrap().get(id).cloned();
    let full = if let Some(live) = active { allowed(&live.state.lock().unwrap()) } else { allowed(&SessionState::new(local_records(&store, &meta)?, false, meta.max_mode.clone())) };
    if !full {
        return Err("Full access is required for local images.".into());
    }
    Ok(dir)
}
fn image(root: &Path, raw: &str, budget: &mut usize) -> Option<String> {
    if *budget == 0 || raw.len() > 4096 || raw.starts_with("//") || raw.contains(['\\', '\0']) {
        return None;
    }
    let path = Path::new(raw);
    let relative = if path.is_absolute() { path.strip_prefix(root).ok()? } else { path };
    let name = relative.strip_prefix(".").unwrap_or(relative).to_str()?;
    if name.contains(':') {
        return None;
    }
    let mime = ade_core::prompt::image_mime(name)?;
    let file = crate::files::inside(root, name).ok()?;
    let info = file.metadata().ok()?;
    if !info.is_file() || info.len() > *budget as u64 {
        return None;
    }
    let mut bytes = Vec::new();
    std::fs::File::open(file).ok()?.take((*budget + 1) as u64).read_to_end(&mut bytes).ok()?;
    *budget = budget.checked_sub(bytes.len())?;
    let matches = match mime {
        "image/png" => bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
        "image/jpeg" => bytes.starts_with(&[255, 216, 255]),
        "image/gif" => bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a"),
        "image/webp" => bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP"),
        _ => false,
    };
    matches.then(|| format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
}

#[tauri::command]
pub async fn visual_images(app: AppHandle, id: String, paths: Vec<String>) -> Result<HashMap<String, String>, String> {
    if paths.is_empty() || paths.len() > MAX_IMAGES {
        return Err("Invalid image count".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let dir = root(&app, &id)?;
        let mut budget = BUDGET;
        let images = paths.into_iter().filter_map(|path| image(&dir, &path, &mut budget).map(|data| (path, data))).collect();
        if root(&app, &id)? != dir {
            return Err("Session changed".into());
        }
        Ok(images)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_images_are_bounded_and_confined_to_the_workspace() {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("repo");
        std::fs::create_dir(&project).unwrap();
        let png = b"\x89PNG\r\n\x1a\n";
        std::fs::write(dir.path().join("outside.png"), png).unwrap();
        std::fs::write(project.join("inside.png"), png).unwrap();
        std::fs::write(project.join("text.png"), b"plain text").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(dir.path().join("outside.png"), project.join("escape.png")).unwrap();
        let mut budget = 100;
        for name in ["../outside.png", "escape.png", "//localhost/share.png", "http://127.0.0.1/test.png", "text.png"] {
            assert!(image(&project, name, &mut budget).is_none());
        }
        budget = png.len();
        assert!(image(&project, "./inside.png", &mut budget).is_some());
        assert!(image(&project, "inside.png", &mut budget).is_none());
    }
}
