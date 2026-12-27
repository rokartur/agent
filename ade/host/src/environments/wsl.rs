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

#[cfg(test)]
mod tests {
    use super::*;

    fn utf16(text: &str) -> Vec<u8> {
        text.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    #[test]
    fn the_listing_is_read_from_utf16_with_the_default_marked() {
        let listing = "\u{feff}  NAME                   STATE           VERSION\r\n* Ubuntu-24.04           Running         2\r\n  Debian                 Stopped         2\r\n  docker-desktop         Stopped         2\r\n  legacy                 Stopped         1\r\n";
        let found = parse(&decode(&utf16(listing)));
        let distro = |name: &str, state: &str, version: &str, default: bool| Distro { name: name.into(), state: state.into(), version: version.into(), default };
        assert_eq!(
            found,
            [distro("Ubuntu-24.04", "Running", "2", true), distro("Debian", "Stopped", "2", false), distro("docker-desktop", "Stopped", "2", false), distro("legacy", "Stopped", "1", false)]
        );
        assert!(parse(&decode(&utf16("Windows Subsystem for Linux has no installed distributions.\r\n"))).is_empty());
    }

    #[test]
    fn a_managed_computer_uses_no_distribution() {
        assert_eq!(allowed(&Policy::default()), Ok(()));
        // Whatever the policy is about: none of it would hold inside the distribution.
        let policy = ade_core::policy::parse(serde_json::json!({"schemaVersion": 1, "organization": "Orchard", "supportUrl": "https://example.org/help"})).unwrap();
        assert_eq!(allowed(&policy).unwrap_err(), "Orchard (https://example.org/help) turned WSL off on this computer. Nothing was changed.");
    }

    #[test]
    fn a_name_that_wsl_would_read_as_an_option_is_refused() {
        for name in ["", "--exec", "-d", "a b", "x;y", "a/b"] {
            assert!(valid_distro(name).is_err(), "{name}");
        }
        assert!(valid_distro("Ubuntu-24.04").is_ok());
        #[cfg(not(windows))]
        assert!(distros().is_err() && command("Ubuntu").is_err());
    }
}
