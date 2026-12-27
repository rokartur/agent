//! No secret value or diagnostic from op crosses this boundary.
use ade_core::{
    agents::onepassword::{self, Mode},
    store::Store,
};
use serde_json::{Value, json};
use std::sync::Mutex;
use tauri::{AppHandle, Manager};

fn enabled(flags: &str) -> bool {
    flags
        .split(',')
        .filter_map(|part| {
            let (key, value) = part.split_once('=').unwrap_or((part, "true"));
            (key.trim() == "secret_providers").then(|| matches!(value.trim().to_ascii_lowercase().as_str(), "true" | "yes" | "on" | "y" | "1"))
        })
        .next_back()
        .unwrap_or(false)
}
fn available() -> bool {
    enabled(&std::env::var("T3CODE_FEATURE_FLAGS").or_else(|_| std::env::var("AGENT_FEATURE_FLAGS")).unwrap_or_default())
}
fn locked(store: &Store) -> bool {
    ["secretProviders", "providers", "agents", "env", "textGenerators", "cloudSpeechCredentials", "forge"].iter().any(|key| store.locked(&[key]))
}
fn current(store: &Store) -> Mode {
    if !available() {
        return Mode::Inherit;
    }
    if locked(store) {
        return Mode::Disabled;
    }
    Mode::from_setting(&store.layers("").user["secretProviders"]["onepassword"])
}
pub fn configure(store: &Store) {
    current(store).activate();
}
fn view(store: &Store) -> Value {
    let mode = match current(store) {
        Mode::Desktop => "desktop",
        Mode::Service => "service",
        Mode::Connect => "connect",
        _ => "",
    };
    json!({"enabled":available(),"locked":locked(store),"mode":mode,"keychain":ade_core::keychain::available()})
}

/// Whether a secret can be given as a 1Password reference here.
pub(crate) fn connected(store: &Store) -> bool {
    !matches!(current(store), Mode::Inherit | Mode::Disabled)
}

/// The value `reference` names, never logged; its error names no value either.
pub(crate) fn resolve(reference: &str) -> Result<String, String> {
    onepassword::validate(reference)?;
    onepassword::read(std::process::Command::new("op"), reference)
}

#[tauri::command]
pub async fn secret_provider(app: AppHandle, request: Value) -> Result<Value, String> {
    let action = request["action"].as_str().unwrap_or_default();
    let mode = {
        let state = app.state::<Mutex<Store>>();
        let mut store = state.lock().unwrap();
        if action == "read" {
            return Ok(view(&store));
        }
        if !available() || locked(&store) {
            return Err("Secret providers are unavailable on this device.".into());
        }
        if matches!(action, "save" | "remove") {
            let mode = if action == "save" { Some(request["mode"].as_str().ok_or("Choose a connection.")?) } else { None };
            if mode.is_none() {
                let root = store.root.clone();
                crate::forge::remove_onepassword(&root, || store.set_onepassword(None))?;
            } else {
                store.set_onepassword(mode)?;
            }
            configure(&store);
            return Ok(view(&store));
        }
        current(&store)
    };
    match action {
        "check" if mode != Mode::Disabled => {
            let reference = request["reference"].as_str().ok_or("Enter a 1Password reference.")?.to_owned();
            onepassword::validate(&reference)?;
            tauri::async_runtime::spawn_blocking(move || onepassword::read(std::process::Command::new("op"), &reference).map(|_| Value::Null)).await.map_err(|_| "Could not check the reference.")?
        }
        "unlock" if mode == Mode::Desktop => {
            crate::outside::open("onepassword://").map_err(|_| "Open the 1Password app and unlock it.")?;
            Ok(Value::Null)
        }
        _ => Err("Choose a 1Password connection in Settings → Secrets.".into()),
    }
}
#[test]
fn secret_provider_is_opt_in() {
    assert!(!enabled(""));
    assert!(enabled("abc,secret_providers"));
    assert!(enabled("secret_providers=off, secret_providers = YES"));
    assert!(!enabled("secret_providers,secret_providers=0"));
}
