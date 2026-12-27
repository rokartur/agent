//! The terminal (`terminal-*.ts*`, `paired-terminals.tsx`). Its program outlives the view: a terminal that moves to
//! another window keeps running.

use gpui_kit::App;

use super::unbuilt::unbuilt;

unbuilt!(
    /// The terminal `id`, in the folder of the session it was opened for.
    Terminal(id: String, session: Option<String>)
);

/// Ends the programs of every terminal but these, whose tabs are the ones still open.
pub fn keep(_open: &std::collections::HashSet<String>, _: &mut App) {}

/// These sessions of one folder were settled: their project's settle scripts run in a terminal of their own, and the
/// terminals that end with a settle go, by `Go::AddTerminal` and `Go::RemoveTab` (`project-settle.ts`).
pub fn settle(_sessions: Vec<ade_host::window::SessionInfo>, _: &mut gpui_kit::Window, _: &mut App) {}

/// What the terminal `id` runs instead of a shell, for the view that opens it to take (`prepareCommandTerminal`).
pub struct Prepared {
    pub cwd: String,
    pub command: Vec<String>,
    /// The project action it runs, for one that ends when its thread is settled.
    pub stop_on_settle: Option<String>,
    /// Called once its program runs.
    pub started: Option<Started>,
}

pub type Started = Box<dyn FnOnce(&mut gpui_kit::Window, &mut App)>;

#[derive(Default)]
struct Waiting(std::collections::HashMap<String, Prepared>);

impl gpui_kit::Global for Waiting {}

/// The next terminal with this id runs this program; `Go::AddTerminal` then shows it.
pub fn prepare(id: String, prepared: Prepared, cx: &mut App) {
    cx.default_global::<Waiting>().0.insert(id, prepared);
}

pub fn prepared(id: &str, cx: &mut App) -> Option<Prepared> {
    cx.default_global::<Waiting>().0.remove(id)
}
