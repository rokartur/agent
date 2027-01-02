//! The devices that can open this computer, as a linked one reads them and cuts them off (ADR 0010), so a lost device is
//! revoked in one place. It takes the link's right to the settings (`Inbound::settings`), and revoking full access too.
//! Neither a token nor an address is ever told, and a link cannot revoke the client it stands for itself.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::hosts::App;
use super::model::Inbound;

pub const READ: &str = "clients";
pub const REVOKE: &str = "clients-revoke";

/// More than a computer ever pairs: a linked computer's answer is not let to fill the window.
const MAX_DEVICES: usize = 500;
const MAX_NAME: usize = 200;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct Device {
    pub id: String,
    /// The owner's name for it there.
    pub label: String,
    /// What it called itself when it paired.
    pub device: String,
    /// `link` for a linked computer, `agent` for an outside app, empty for a device.
    pub kind: String,
    pub created: u64,
    pub last_seen: u64,
    pub connected: u32,
}

/// The devices of one computer and its own clock, by which their times are read.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct Devices {
    pub now: u64,
    pub devices: Vec<Device>,
}

/// What `inbound` is told: every device but itself.
pub fn listed(app: &dyn App, inbound: &Inbound) -> Devices {
    let mut told = app.devices();
    told.devices.retain(|device| device.id != inbound.client);
    told
}

/// Why `inbound` may not revoke `client`, as a refusal's code and message. None when it may.
pub fn refused(inbound: &Inbound, client: &str) -> Option<(&'static str, &'static str)> {
    if inbound.access != super::access::Access::Full {
        return Some(("settings_level", "Only a link with full access may revoke this computer's devices."));
    }
    (inbound.client == client).then_some(("settings_self", "A linked computer does not revoke its own link. Unlink it instead."))
}

/// What a linked computer answered, for this window.
pub fn answered(answer: Value) -> Result<Devices, String> {
    let mut told: Devices = serde_json::from_value(answer).map_err(|_| "That computer sent a list of devices this version does not read.")?;
    told.devices.truncate(MAX_DEVICES);
    for device in &mut told.devices {
        for name in [&mut device.label, &mut device.device] {
            *name = name.chars().filter(|c| !c.is_control()).take(MAX_NAME).collect();
        }
    }
    Ok(told)
}
