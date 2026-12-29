//! Only a mode is retained. The official CLI reads the credentials set by this device's operator.
use std::{process::Command, sync::RwLock, time::Duration};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Mode {
    Inherit,
    Disabled,
    Desktop,
    Service,
    Connect,
}
static ACTIVE: RwLock<Mode> = RwLock::new(Mode::Inherit);
const LIMIT: Duration = Duration::from_secs(45);

/// Keep the provider's own credentials out of child agents. Explicit agent variables
/// are applied by the caller after removing the inherited ones.
pub fn private_environment() -> &'static [&'static str] {
    if *ACTIVE.read().unwrap() == Mode::Inherit {
        return &[];
    }
    &["OP_CONNECT_HOST", "OP_CONNECT_TOKEN", "OP_SERVICE_ACCOUNT_TOKEN"]
}
pub fn child_command(program: &str) -> Command {
    let mut command = Command::new(super::built_in::resolved(program));
    for name in private_environment() {
        command.env_remove(name);
    }
    command
}

impl Mode {
    pub fn from_setting(value: &serde_json::Value) -> Self {
        match value.as_str() {
            Some("desktop") => Self::Desktop,
            Some("service") => Self::Service,
            Some("connect") => Self::Connect,
            _ => Self::Disabled,
        }
    }
    pub fn activate(self) {
        *ACTIVE.write().unwrap() = self;
    }
}

pub fn validate(reference: &str) -> Result<(), String> {
    let path = reference.strip_prefix("op://").unwrap_or("");
    if path.len() > 2048
        || !(3..=4).contains(&path.split('/').count())
        || path.split('/').any(|p| p.trim().is_empty() || p.trim() != p || matches!(p, "." | ".."))
        || path.chars().any(char::is_control)
        || path.contains(['?', '#', '\\'])
    {
        return Err("Enter op://vault/item/field or op://vault/item/section/field.".into());
    }
    Ok(())
}

pub fn read(mut command: Command, reference: &str) -> Result<String, String> {
    let mode = *ACTIVE.read().unwrap();
    if mode != Mode::Inherit {
        validate(reference)?;
    }
    match mode {
        Mode::Disabled => return Err("Add 1Password in Settings → Secrets first.".into()),
        Mode::Inherit => {}
        Mode::Service | Mode::Desktop => {
            command.env_remove("OP_CONNECT_HOST").env_remove("OP_CONNECT_TOKEN");
            if mode == Mode::Desktop {
                command.env_remove("OP_SERVICE_ACCOUNT_TOKEN");
            } else if std::env::var_os("OP_SERVICE_ACCOUNT_TOKEN").is_none_or(|v| v.is_empty()) {
                return Err("Set OP_SERVICE_ACCOUNT_TOKEN in the device environment and restart Agent.".into());
            }
        }
        Mode::Connect => {
            command.env_remove("OP_SERVICE_ACCOUNT_TOKEN");
            if ["OP_CONNECT_HOST", "OP_CONNECT_TOKEN"].iter().any(|k| std::env::var_os(k).is_none_or(|v| v.is_empty())) {
                return Err("Set OP_CONNECT_HOST and OP_CONNECT_TOKEN in the device environment and restart Agent.".into());
            }
        }
    }
    command.args(["read", "--no-newline", "--", reference]);
    let result = crate::workspace::run(command, None, LIMIT)
        .map_err(|msg| if msg.contains("ran past") { "1Password did not respond within 45 seconds." } else { "Cannot start the 1Password CLI. Install op on this device." })?;
    if !result.status.success() {
        return Err(if matches!(mode, Mode::Desktop | Mode::Inherit) {
            "Unlock 1Password and check the item and account, then retry."
        } else {
            "Check the 1Password service credentials, vault access and field."
        }
        .into());
    }
    let value = String::from_utf8(result.stdout).map_err(|_| "The field is not text.")?;
    if value.is_empty() || value.contains('\0') {
        return Err("The field is empty or invalid.".into());
    }
    Ok(value)
}

#[test]
fn accepts_single_item_references_only() {
    for s in ["op://Work/Agent/field", "op://Work/Agent/Config/API key"] {
        assert!(validate(s).is_ok());
    }
    for s in ["op://", "op://a/b", "op://a/b/", "op://../b/c", "op://a/b/c?attribute=id", "op://a/b/c\n", "op://a/b/c/d/e"] {
        assert!(validate(s).is_err());
    }
}
