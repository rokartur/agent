//! WSL distributions of this Windows computer as hosts to administer: the same scripts as over `ssh`, run by
//! `wsl.exe` in the distribution, with no network between. A distribution becomes an environment the way any other
//! computer does: agent and its listener installed in it, on a Tailscale of its own. No Windows port is forwarded to
//! it and no server is started for it here.

use std::process::Command;

use ade_core::agents::attach;
use ade_core::policy::Policy;
use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct Distro {
    pub name: String,
    /// `Running` or `Stopped`, as `wsl.exe` words it.
    pub state: String,
    /// 1 or 2.
    pub version: String,
    pub default: bool,
}

/// This computer's policy does not hold for the agent inside a distribution, so a managed computer uses none, as in
/// T3 Code.
pub fn allowed(policy: &Policy) -> Result<(), String> {
    if *policy == Policy::default() { Ok(()) } else { Err(format!("{} turned WSL off on this computer. Nothing was changed.", policy.owner())) }
}

/// A distribution's name, passed after `-d`: it must not be read as another option of `wsl.exe`.
pub fn valid_distro(name: &str) -> Result<(), String> {
    let allowed = |c: char| c.is_ascii_alphanumeric() || "._-+".contains(c);
    if name.is_empty() || name.len() > 64 || name.starts_with('-') || !name.chars().all(allowed) {
        return Err(format!("{name:?} is not a WSL distribution name. Pick one from the list. Nothing was changed."));
    }
    Ok(())
}

/// `wsl.exe` writes UTF-16LE, with or without a byte order mark.
pub fn decode(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
    String::from_utf16_lossy(&units).trim_start_matches('\u{feff}').replace('\r', "")
}

/// The rows of `wsl.exe --list --verbose`: a `*` marks the default, then name, state and version.
pub fn parse(listing: &str) -> Vec<Distro> {
    listing
        .lines()
        .skip(1)
        .filter_map(|line| {
            let default = line.trim_start().starts_with('*');
            let mut words = line.trim_start().trim_start_matches('*').split_whitespace();
            let (name, state, version) = (words.next()?, words.next()?, words.next()?);
            valid_distro(name).ok()?;
            Some(Distro { name: name.to_string(), state: state.to_string(), version: version.to_string(), default })
        })
        .collect()
}

pub fn distros() -> Result<Vec<Distro>, String> {
    if !cfg!(windows) {
        return Err("WSL is a part of Windows. This computer has none.".into());
    }
    let output = attach::isolated("wsl.exe")
        .args(["--list", "--verbose"])
        // With it wsl.exe writes UTF-8, which `decode` does not read.
        .env_remove("WSL_UTF8")
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|error| format!("Cannot run wsl.exe: {error}. Install WSL with `wsl --install`, then refresh."))?;
    if !output.status.success() {
        return Err(format!("wsl.exe could not list distributions: {}. Install one with `wsl --install`, then refresh.", decode(&output.stdout).trim()));
    }
    Ok(parse(&decode(&output.stdout)))
}

/// `sh` in `distro`, reading the script on stdin. `--exec` starts it without the distribution's default shell.
pub fn command(distro: &str) -> Result<Command, String> {
    valid_distro(distro)?;
    if !cfg!(windows) {
        return Err("WSL is a part of Windows. This computer has none.".into());
    }
    let mut command = attach::isolated("wsl.exe");
    command.args(["--distribution", distro, "--exec", "sh"]);
    Ok(command)
}
