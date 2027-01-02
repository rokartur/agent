//! What `environment link`, `list` and `unlink` of this computer's own command line ask over the owner's local socket.
//! A pairing code comes in here and goes into no answer, also when the other computer repeats it in a refusal.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::hosts::{Hosts, LinkView};
use super::{Access, Forgotten, LinkedHosts, Pr, batch, secret};
use crate::diagnostics::time::iso;
use crate::shell::AppHandle;

#[derive(Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Command {
    Link {
        address: String,
        code: String,
        access: Access,
    },
    /// An address and a pairing code a line.
    LinkSeveral {
        text: String,
        access: Access,
    },
    List,
    Unlink {
        /// The link's id, the environment's id or its name.
        environment: String,
    },
}

pub fn run(app: &AppHandle, command: Command) -> Result<Value, String> {
    answer(&app.state::<LinkedHosts>().hosts, command)
}

pub(super) fn answer(hosts: &Hosts, command: Command) -> Result<Value, String> {
    // Unlinking works while linked environments are off, as in Settings.
    if !matches!(command, Command::Unlink { .. }) {
        hosts.active()?;
    }
    match command {
        Command::Link { address, code, access } => link(hosts, &address, &code, access),
        Command::LinkSeveral { text, access } => link_several(hosts, &text, access),
        Command::List => {
            hosts.refresh();
            Ok(json!(hosts.view().links.iter().map(row).collect::<Vec<_>>()))
        }
        Command::Unlink { environment } => {
            let id = hosts.resolve(&environment).ok_or("No linked environment has that id or name. environment list shows them.")?;
            let Forgotten { label, there } = hosts.forget(&id)?;
            Ok(json!({"id": id, "label": label, "there": there}))
        }
    }
}

fn link(hosts: &Hosts, address: &str, code: &str, access: Access) -> Result<Value, String> {
    if secret::code_digest(code).is_none() {
        return Err("That is not a pairing code. A code reads like ABCD-EFGH-JKMN.".into());
    }
    let linked = hosts.link(address, code, access, Pr::Off, None).map_err(|failure| without_code(failure.message(), code))?;
    hosts.view().links.iter().find(|link| link.id == linked.id).map(row).ok_or_else(|| "The link was not kept.".into())
}

/// `message`, unless it holds `code`, however it is spelled.
pub(super) fn without_code(message: &str, code: &str) -> String {
    let letters = |text: &str| text.chars().filter(char::is_ascii_alphanumeric).map(|letter| letter.to_ascii_uppercase()).collect::<String>();
    if letters(message).contains(&letters(code)) { "The other computer refused the pairing code.".into() } else { message.into() }
}

/// Gives line numbers and outcomes, never the input, its addresses or what a computer answered.
fn link_several(hosts: &Hosts, text: &str, access: Access) -> Result<Value, String> {
    let count = text.lines().map(str::trim).filter(|line| !line.is_empty() && !line.starts_with('#')).count();
    if count == 0 || count > batch::MAX_ENTRIES {
        return Err(format!("Give 1 to {} lines of address and pairing code.", batch::MAX_ENTRIES));
    }
    let report = hosts.link_batch(text, access, Pr::Off);
    let ok = report.reports.iter().all(|row| matches!(row.outcome, batch::Outcome::Linked | batch::Outcome::Kept));
    let rows: Vec<Value> = report.reports.into_iter().map(|row| json!({"line": row.line, "outcome": row.outcome})).collect();
    Ok(json!({"ok": ok, "summary": report.summary, "reports": rows}))
}

fn row(link: &LinkView) -> Value {
    json!({
        "id": link.id,
        "environmentId": link.environment,
        "label": link.label,
        "status": link.status,
        "access": link.access,
        "urls": link.routes.iter().map(|route| &route.origin).collect::<Vec<_>>(),
        "expiresAt": iso(link.expires),
        "lastError": (!link.detail.is_empty()).then_some(&link.detail),
    })
}
