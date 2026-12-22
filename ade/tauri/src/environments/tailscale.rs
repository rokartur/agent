//! What the local Tailscale daemon says about this computer and the tailnet's devices. Read only: this never runs
//! `tailscale up`, `serve`, `funnel` or `set`, so opening the page exposes nothing and changes no route.
//!
//! The listener (`agent serve --tailnet`, ADR 0002) admits a device when `tailscale whois` reports the host's own
//! login for it and it carries no tag. `admitted` applies the same rule to `tailscale status`, so the access list
//! shows who can connect before anyone does.

use std::path::Path;

use ade_core::agents::attach;
use serde::Serialize;
use serde_json::Value;

/// Reached through the Mac app when its CLI is not on PATH, as under launchd (`cli/src/tailnet.rs`).
const MACOS_APP_CLI: &str = "/Applications/Tailscale.app/Contents/MacOS/Tailscale";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Backend {
    /// No `tailscale` program was found.
    Missing,
    /// The daemon answered with a state other than `Running`, such as `Stopped` or `NeedsLogin`.
    Stopped {
        state: String,
    },
    Running,
    /// The program is there and failed.
    Failed {
        reason: String,
    },
}

/// A device of the tailnet, as the listener on this computer would judge it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct Device {
    /// The first label of its MagicDNS name.
    pub name: String,
    pub os: String,
    pub online: bool,
    /// The listener here lets it in.
    pub admitted: bool,
    /// Why it is refused, empty when admitted.
    pub refused: String,
    /// A computer that can run sessions: macOS, Linux or Windows.
    pub desktop: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct Status {
    pub backend: Backend,
    /// This computer's machine name, as the others name it.
    pub name: String,
    pub login: String,
    pub addresses: Vec<String>,
    /// A tagged computer belongs to the tailnet, not to a person: no listener admits it, and its own admits no one.
    pub tagged: bool,
    pub devices: Vec<Device>,
}

impl Status {
    fn down(backend: Backend) -> Status {
        Status { backend, name: String::new(), login: String::new(), addresses: Vec::new(), tagged: false, devices: Vec::new() }
    }
}

fn program() -> Option<String> {
    if ade_core::agents::program_on_path("tailscale") {
        return Some("tailscale".into());
    }
    Path::new(MACOS_APP_CLI).exists().then(|| MACOS_APP_CLI.to_string())
}

pub fn status() -> Status {
    let Some(program) = program() else { return Status::down(Backend::Missing) };
    // Without TERM the Mac app's binary starts its GUI unless TAILSCALE_BE_CLI is set.
    let output = match attach::isolated(&program).args(["status", "--json"]).env("TAILSCALE_BE_CLI", "1").stdin(std::process::Stdio::null()).output() {
        Ok(output) => output,
        Err(error) => return Status::down(Backend::Failed { reason: format!("Cannot run tailscale: {error}") }),
    };
    match serde_json::from_slice::<Value>(&output.stdout) {
        Ok(value) if output.status.success() => parse(&value),
        _ => {
            let reason = String::from_utf8_lossy(&output.stderr).trim().to_string();
            Status::down(Backend::Failed { reason: if reason.is_empty() { format!("tailscale status failed: {}", output.status) } else { reason } })
        }
    }
}

/// Only ask about this machine. A suggestion neither publishes a route nor admits an address.
pub fn https_origin() -> Result<String, String> {
    let program = program().ok_or("Install Tailscale on this computer and sign in to use MagicDNS.")?;
    let output = attach::isolated(&program)
        .args(["status", "--json", "--peers=false"])
        .env("TAILSCALE_BE_CLI", "1")
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|_| "Could not run Tailscale. Check the installation and try again.")?;
    if !output.status.success() {
        return Err("Start Tailscale and sign in on this computer, then try again.".into());
    }
    origin_of(&serde_json::from_slice(&output.stdout).map_err(|_| "Tailscale did not return its status.")?)
}

fn origin_of(status: &Value) -> Result<String, String> {
    if status["BackendState"] != "Running" {
        return Err("Start Tailscale and sign in on this computer, then try again.".into());
    }
    let raw = status["Self"]["DNSName"].as_str().unwrap_or_default();
    let dns = raw.strip_suffix('.').unwrap_or(raw).to_ascii_lowercase();
    let valid = dns.len() <= 253
        && dns.ends_with(".ts.net")
        && dns.split('.').count() >= 4
        && dns
            .split('.')
            .all(|label| !label.is_empty() && label.len() <= 63 && !label.starts_with('-') && !label.ends_with('-') && label.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-'));
    if !valid {
        return Err("Enable MagicDNS and HTTPS certificates for this tailnet, then try again.".into());
    }
    Ok(format!("https://{dns}"))
}

fn label(dns: &Value) -> String {
    dns.as_str().and_then(|dns| dns.split('.').next()).unwrap_or_default().to_string()
}

fn tagged(node: &Value) -> bool {
    node["Tags"].as_array().is_some_and(|tags| !tags.is_empty())
}

pub fn parse(status: &Value) -> Status {
    let state = status["BackendState"].as_str().unwrap_or("not running");
    if state != "Running" {
        return Status::down(Backend::Stopped { state: state.to_string() });
    }
    let own = &status["Self"];
    let owner = own["UserID"].as_u64();
    let login_of = |user: Option<u64>| user.and_then(|user| status["User"][user.to_string()]["LoginName"].as_str()).unwrap_or_default().to_string();
    let own_tagged = tagged(own);
    let mut devices: Vec<Device> = status["Peer"]
        .as_object()
        .into_iter()
        .flat_map(|peers| peers.values())
        .filter_map(|peer| {
            let name = label(&peer["DNSName"]);
            if name.is_empty() {
                return None;
            }
            let user = peer["UserID"].as_u64();
            let refused = if own_tagged {
                "this computer is a tagged device, so its listener has no owner to match".to_string()
            } else if tagged(peer) {
                "a tagged device".to_string()
            } else if owner.is_none() || user != owner {
                let login = login_of(user);
                format!("logged in as {}", if login.is_empty() { "someone else" } else { &login })
            } else {
                String::new()
            };
            let os = peer["OS"].as_str().unwrap_or_default().to_string();
            Some(Device { name, desktop: matches!(os.as_str(), "macOS" | "linux" | "windows"), os, online: peer["Online"] == true, admitted: refused.is_empty(), refused })
        })
        .collect();
    devices.sort_by(|a, b| a.name.cmp(&b.name));
    Status {
        backend: Backend::Running,
        name: label(&own["DNSName"]),
        login: login_of(owner),
        addresses: own["TailscaleIPs"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect(),
        tagged: own_tagged,
        devices,
    }
}

#[cfg(test)]
pub(crate) fn sample() -> Value {
    serde_json::json!({
        "BackendState": "Running",
        "Self": {"DNSName": "laptop.tail1234.ts.net.", "UserID": 7, "TailscaleIPs": ["100.64.0.1", "fd7a::1"], "OS": "macOS"},
        "User": {"7": {"LoginName": "me@example.com"}, "9": {"LoginName": "guest@example.com"}},
        "Peer": {
            "a": {"DNSName": "studio.tail1234.ts.net.", "UserID": 7, "Online": true, "OS": "macOS"},
            "b": {"DNSName": "phone.tail1234.ts.net.", "UserID": 7, "Online": false, "OS": "iOS"},
            "c": {"DNSName": "ci.tail1234.ts.net.", "UserID": 7, "Online": true, "OS": "linux", "Tags": ["tag:ci"]},
            "d": {"DNSName": "shared.other.ts.net.", "UserID": 9, "Online": true, "OS": "linux"},
            "e": {"DNSName": "", "UserID": 7, "Online": true, "OS": "linux"}
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_local_running_magic_dns_name_can_suggest_an_https_origin() {
        let mut status = sample();
        assert_eq!(origin_of(&status).unwrap(), "https://laptop.tail1234.ts.net");
        status["BackendState"] = "Stopped".into();
        assert!(origin_of(&status).unwrap_err().contains("sign in"));
        status["BackendState"] = "Running".into();
        for bad in ["", "tail.ts.net.", "host.example.org", "user@host.tail.ts.net", "host.tail.ts.net/path", "host..ts.net", ".tail.ts.net", "-box.tail.ts.net", "peer.ts.net.evil.example"] {
            status["Self"]["DNSName"] = bad.into();
            assert!(origin_of(&status).is_err(), "{bad}");
        }
    }

    #[test]
    fn only_untagged_devices_of_the_same_login_are_admitted_as_the_listener_decides() {
        let status = parse(&sample());
        assert_eq!((status.backend, status.name.as_str(), status.login.as_str()), (Backend::Running, "laptop", "me@example.com"));
        assert_eq!(status.addresses, ["100.64.0.1", "fd7a::1"]);
        let seen: Vec<_> = status.devices.iter().map(|device| (device.name.as_str(), device.admitted, device.desktop, device.refused.as_str())).collect();
        assert_eq!(seen, [("ci", false, true, "a tagged device"), ("phone", true, false, ""), ("shared", false, true, "logged in as guest@example.com"), ("studio", true, true, "")]);
    }

    #[test]
    fn a_stopped_daemon_lists_no_device_and_a_tagged_computer_admits_none() {
        let mut stopped = sample();
        stopped["BackendState"] = "NeedsLogin".into();
        assert_eq!(parse(&stopped), Status::down(Backend::Stopped { state: "NeedsLogin".into() }));
        let mut own_tagged = sample();
        own_tagged["Self"]["Tags"] = serde_json::json!(["tag:server"]);
        let status = parse(&own_tagged);
        assert!(status.tagged && status.devices.iter().all(|device| !device.admitted));
    }
}
