//! The MSP bridge is local. Only a device profile may choose the executable and key.
use super::{catalog, config, grok, profile};
use ade_core::{agents::Launch, store::Store};

pub(crate) fn launch(store: &Store, native: &[String], launch: &mut Launch, probe: bool) -> Result<Vec<String>, String> {
    if config::read(store).disabled.iter().any(|id| id == "muse") {
        return Err("Enable Muse Code in Settings → Providers.".into());
    }
    let [bin, mode] = native else { return Err("Check the Muse Code profile.".into()) };
    if bin.is_empty() || mode != "msp" {
        return Err("Choose a Muse executable without additional flags.".into());
    }
    environment(store, launch)?;
    let node = catalog::locate("node").filter(|p| p.is_absolute()).ok_or("Muse Code requires Node.js.")?;
    let cli = catalog::locate(bin).filter(|p| p.is_absolute()).ok_or("Install Muse Code or set its binary path.")?;
    let root = store.root.join("muse-adapter");
    grok::ensure(&root)?;
    grok::put(&root, "ade-muse.mjs", include_str!("ade-muse.mjs"))?;
    let mut args =
        vec![node.to_string_lossy().into_owned(), root.join("ade-muse.mjs").to_string_lossy().into_owned(), cli.to_string_lossy().into_owned(), if probe { "models" } else { "session" }.into()];
    args.extend(profile::muse_models(store)?);
    Ok(args)
}

fn environment(store: &Store, launch: &mut Launch) -> Result<(), String> {
    launch.env.retain(|(n, _)| !matches!(n.to_ascii_uppercase().as_str(), "NODE_OPTIONS" | "NODE_PATH" | "META_API_KEY"));
    if let Some(key) = store.settings(None).agents.get("Muse Code").and_then(|own| own.env.get("META_API_KEY")) {
        if config::reference(key).is_none() {
            return Err("Use a Keychain or 1Password reference for META_API_KEY.".into());
        }
        launch.env.push(("META_API_KEY".into(), key.clone()));
    }
    Ok(())
}
