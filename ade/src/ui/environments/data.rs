//! What this computer knows of the others, shared by everything that shows it, and the calls that start a session there.

use ade_host::environments::{self as host_side, EnvironmentsView};
use ade_host::shell::AppHandle;
use gpui_kit::App;

use super::model::{AUTO, LOCAL};
use crate::query::{self, Held};

const ENVIRONMENTS: &str = "environments";

/// As the last refresh left them. Only `refresh` asks Tailscale and the computers.
pub fn environments(cx: &mut App) -> Held<EnvironmentsView> {
    query::blocking(ENVIRONMENTS, |app| host_side::environments_view(app.state(), app.state()), cx)
}

/// Every change answers with the whole view as it is now.
pub fn show(view: EnvironmentsView, cx: &mut App) {
    query::set(ENVIRONMENTS, view, cx);
}

pub async fn refresh(app: AppHandle) -> Result<EnvironmentsView, String> {
    host_side::environments_refresh(app.clone(), app.state()).await
}

/// The agent command that starts a session on `id`. A saved computer may be offline by now, and `/env NAME` never
/// showed a list, so another computer is asked for first.
pub async fn launch(app: AppHandle, id: String) -> Result<Vec<String>, String> {
    if id != LOCAL {
        let view = refresh(app.clone()).await?;
        let host = view.hosts.iter().find(|host| host.name.as_ref() == Some(&id));
        let host = host.ok_or_else(|| format!("{id} is not one of your environments. Choose a computer with /env."))?;
        if !host.online {
            return Err(format!("{} is offline. Choose another computer with /env.", host.label));
        }
    }
    host_side::environment_launch(app.state(), app.state(), id)
}

/// `launch`, or for [`AUTO`] where a new session in `cwd` starts under load balancing.
pub async fn place(app: AppHandle, id: String, cwd: String) -> Result<Vec<String>, String> {
    if id == AUTO { Ok(host_side::environment_place(app.state(), cwd).await?.command) } else { launch(app, id).await }
}
