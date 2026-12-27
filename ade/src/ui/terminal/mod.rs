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
