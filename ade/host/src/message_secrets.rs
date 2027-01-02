//! The secrets the user adds to a message (`add-secret-dialog.tsx`): a value from the system's keychain or from 1Password
//! goes straight to a private file of `pasted_keys`, so neither the page nor the session log ever holds it.

use std::sync::Mutex;

use ade_core::store::Store;
use serde::Serialize;

use crate::shell::{AppHandle, State};
use crate::{pasted_keys, secret_provider};

/// Where a value can come from here, besides being typed.
#[derive(Serialize)]
pub struct Sources {
    keychain: bool,
    onepassword: bool,
}

#[tauri::command]
pub async fn secret_sources(store: State<'_, Mutex<Store>>) -> Result<Sources, String> {
    let keychain = cfg!(any(target_os = "macos", windows)) || ade_core::agents::program_on_path("secret-tool");
    Ok(Sources { keychain, onepassword: secret_provider::connected(&store.lock().unwrap()) })
}

/// The name of a keychain item becomes an argument of `security` or `secret-tool`.
fn item(name: &str) -> Result<&str, String> {
    if name.is_empty() || name.len() > 256 || name.starts_with('-') || name.chars().any(char::is_control) {
        return Err("Enter the name of a keychain item.".into());
    }
    Ok(name)
}

fn read(source: &str, name: &str) -> Result<String, String> {
    match source {
        "keychain" => ade_core::keychain::read(item(name)?).map_err(|_| "The keychain gave no value for this item. Check its name and unlock the keychain.".into()),
        "onepassword" => secret_provider::resolve(name),
        _ => Err("Choose where the secret comes from.".into()),
    }
}

/// Saves the value that `name` names in `source` for the session's agent and returns the path of its file.
#[tauri::command]
pub async fn secure_stored_secret(app: AppHandle, session: String, source: String, name: String) -> Result<String, String> {
    let store = app.state::<Mutex<Store>>();
    let root = pasted_keys::root_for(&store, &session)?;
    if source == "onepassword" && !secret_provider::connected(&store.lock().unwrap()) {
        return Err("Choose a 1Password connection in Settings → Secrets.".into());
    }
    crate::shell::task::spawn_blocking(move || pasted_keys::save(&root, read(&source, &name)?.as_bytes()).map_err(str::to_string)).await.map_err(|_| "Could not read the secret.")?
}

/// Deletes a secret that was taken out of a message before it was sent.
#[tauri::command]
pub fn forget_message_secret(store: State<Mutex<Store>>, path: String) -> Result<(), String> {
    let root = store.lock().unwrap().root.clone();
    pasted_keys::forget(&root, &path).map_err(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ade_core::event::{Event, Record};
    use ade_core::store::SessionMeta;
    use std::path::Path;

    const VALUE: &str = "example-value-7f3a";

    fn holding(folder: &Path, value: &str, found: &mut Vec<String>) {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                holding(&path, value, found);
            } else if String::from_utf8_lossy(&std::fs::read(&path).unwrap()).contains(value) {
                found.push(path.to_string_lossy().into_owned());
            }
        }
    }

    #[test]
    fn a_sent_secret_is_in_its_private_file_and_nowhere_in_the_session() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(dir.path()).unwrap();
        store.save_session(SessionMeta { id: "s".into(), ..Default::default() }).unwrap();
        let state = Mutex::new(store);
        let path = pasted_keys::save(&pasted_keys::root_for(&state, "s").unwrap(), VALUE.as_bytes()).unwrap();
        // What `savedKey` of `pasted-keys.ts` writes into the message.
        let text = format!("Deploy with DEPLOY_KEY (saved in `{path}`; read it inside commands and never print it)");
        let mut store = state.into_inner().unwrap();
        store.save_session(SessionMeta { id: "s".into(), title: text.clone(), ..Default::default() }).unwrap();
        let (mut log, _) = store.open_session("s").unwrap();
        log.append(&[Record { seq: 0, at: 0, event: Event::User { text, attachments: Vec::new() } }]).unwrap();
        let logged = String::from_utf8_lossy(&std::fs::read(store.session_log("s")).unwrap()).into_owned();
        assert!(logged.contains("DEPLOY_KEY") && !logged.contains(VALUE), "{logged}");
        let mut found = Vec::new();
        holding(&ade_core::workspace::canonicalize(dir.path()).unwrap(), VALUE, &mut found);
        assert_eq!(found, [path]);
    }

    #[test]
    fn a_keychain_item_is_a_name_and_no_option() {
        for refused in ["", "-g", "a\nb", &"k".repeat(257)] {
            assert!(read("keychain", refused).unwrap_err().starts_with("Enter the name"), "{refused:?}");
        }
        assert!(read("file", "/etc/passwd").is_err());
        assert!(read("onepassword", "not a reference").is_err());
        assert_eq!(item("Deploy key"), Ok("Deploy key"));
    }
}
