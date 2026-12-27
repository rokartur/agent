//! Pi speaks line-delimited RPC. Only device settings supply the executable and flags.
use super::{catalog, grok};
use ade_core::store::Store;

pub(super) fn validate(args: &[String]) -> Result<(), String> {
    let mut provider = false;
    let mut model = false;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        if matches!(arg.as_str(), "--no-approve" | "--no-skills" | "--no-extensions" | "--no-prompt-templates" | "--no-themes") {
            continue;
        }
        let (key, value) = match arg.split_once('=') {
            Some(pair) => pair,
            None => (arg.as_str(), args.next().ok_or("Provide a value for the Pi argument.")?.as_str()),
        };
        if value.is_empty() || value.starts_with(['-', '@']) || value.chars().any(char::is_control) {
            return Err("Use a literal Pi argument value.".into());
        }
        match key {
            "--provider" => provider = true,
            "--model" => model = true,
            "--thinking" | "--models" | "--tools" => {}
            _ => return Err("The app manages Pi mode, permission extension and session. Use --provider, --model, --thinking, --models, --tools or --no-approve.".into()),
        }
    }
    if provider && !model {
        return Err("Pair --provider with --model for Pi.".into());
    }
    Ok(())
}
pub(super) fn supported(version: &str) -> bool {
    let mut v = version.split('.').map(|s| s.parse::<u32>());
    matches!((v.next(),v.next(),v.next()),(Some(Ok(a)),Some(Ok(b)),Some(Ok(c))) if (a,b,c)>=(0,84,3))
}
pub(crate) fn launch(store: &Store, native: &[String]) -> Result<Vec<String>, String> {
    let [bin, mode, rpc, args @ ..] = native else {
        return Err("Check the Pi device profile.".into());
    };
    if bin.is_empty() || mode != "--mode" || rpc != "rpc" {
        return Err("Set the Pi executable in the provider profile.".into());
    }
    validate(args)?;
    let root = store.root.join("pi-adapter");
    grok::ensure(&root)?;
    grok::put(&root, "ade-pi.mjs", include_str!("ade-pi.mjs"))?;
    grok::put(&root, "ade-pi-guard.ts", include_str!("ade-pi-guard.ts"))?;
    let node = catalog::locate("node").filter(|p| p.is_absolute()).ok_or("Pi requires Node.js 22.19 or later.")?;
    let cli = catalog::locate(bin).filter(|p| p.is_absolute()).unwrap_or_else(|| std::path::PathBuf::from(bin));
    let mut command = vec![node.to_string_lossy().into(), root.join("ade-pi.mjs").to_string_lossy().into(), cli.to_string_lossy().into()];
    command.extend_from_slice(args);
    Ok(command)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pi_owns_session_and_permission_flags() {
        assert!(supported("0.84.3") && supported("1.0.0") && !supported("0.84.2"));
        for flags in ["--mode json", "--session=/tmp/other", "-p hi", "--provider x", "--provider=x", "--extension custom", "--approve", "--model --session", "@path"] {
            assert!(validate(&flags.split_whitespace().map(str::to_string).collect::<Vec<_>>()).is_err());
        }
        assert!(validate(&["--provider=x".into(), "--model".into(), "sample".into(), "--no-approve".into()]).is_ok());
    }
}
