//! The rules behind the project script editor, without the window: the form and what it sends, what it refuses before
//! the host is asked (the host refuses the same, and has the last word), and how a review and a file read
//! (`project-settings-model.ts`).

use ade_host::project_settings::model::{Change, DiffKind, Effect, Fields, Level, Preview, ScriptInput, ScriptView, Source, SourceState};

/// The pictures a script can have: its id in the file, and its name.
pub const ICONS: [(&str, &str); 6] = [("play", "Play"), ("test", "Test"), ("lint", "Lint"), ("configure", "Configure"), ("build", "Build"), ("debug", "Debug")];

const NAME_MAX: usize = 128;
const COMMAND_MAX: usize = 8192;
const URL_MAX: usize = 2048;

/// The form: text as typed, switches as set.
#[derive(Clone, Debug, PartialEq)]
pub struct Form(pub ScriptInput);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Name,
    Command,
    PreviewUrl,
    Form,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Problem {
    pub field: Field,
    pub message: String,
}

impl Form {
    pub fn empty() -> Form {
        Form(ScriptInput {
            name: String::new(),
            command: String::new(),
            icon: "play".into(),
            run_on_worktree_create: false,
            wait_for_setup: false,
            run_on_settle: false,
            stop_on_settle: false,
            preview_url: None,
            auto_open_preview: false,
        })
    }

    pub fn of(script: &ScriptView) -> Form {
        Form(ScriptInput {
            name: script.name.clone(),
            command: script.command.clone(),
            icon: script.icon.clone(),
            run_on_worktree_create: script.run_on_worktree_create,
            wait_for_setup: script.wait_for_setup,
            run_on_settle: script.run_on_settle,
            stop_on_settle: script.stop_on_settle,
            preview_url: script.preview_url.clone(),
            auto_open_preview: script.auto_open_preview,
        })
    }

    /// What the host is sent: trimmed, and with no option that means nothing without another (waiting needs a create
    /// script, opening the preview needs an address).
    pub fn input(&self) -> ScriptInput {
        let form = &self.0;
        let preview_url = form.preview_url.as_deref().map(str::trim).filter(|url| !url.is_empty()).map(String::from);
        ScriptInput {
            name: form.name.trim().into(),
            command: form.command.trim().into(),
            wait_for_setup: form.run_on_worktree_create && form.wait_for_setup,
            auto_open_preview: preview_url.is_some() && form.auto_open_preview,
            preview_url,
            ..form.clone()
        }
    }

    /// Whether the form differs from where it started; trailing blanks do not count.
    pub fn differs(&self, initial: &Form) -> bool {
        self.input() != initial.input()
    }

    /// What the host would refuse, said before it is asked. A value the action already has is not held to a limit.
    pub fn problem(&self, scripts: &[ScriptView], editing: Option<&ScriptView>, max: usize) -> Option<Problem> {
        let problem = |field, message: String| Some(Problem { field, message });
        if editing.is_none() && scripts.len() >= max {
            return problem(Field::Form, format!("A project holds at most {max} actions; delete one first."));
        }
        let input = self.input();
        if input.name.is_empty() {
            return problem(Field::Name, "A name is required.".into());
        }
        if input.command.is_empty() {
            return problem(Field::Command, "A command is required.".into());
        }
        if editing.is_none_or(|script| script.name != input.name) {
            if has_control(&input.name) {
                return problem(Field::Name, "The name cannot contain line breaks or other control characters.".into());
            }
            if input.name.chars().count() > NAME_MAX {
                return problem(Field::Name, format!("The name is longer than {NAME_MAX} characters."));
            }
            let others = scripts.iter().filter(|script| editing.is_none_or(|editing| editing.id != script.id));
            if others.into_iter().any(|script| script.name.to_lowercase() == input.name.to_lowercase()) {
                return problem(Field::Name, format!("Another action is already called {}. Pick a different name.", input.name));
            }
        }
        if editing.is_none_or(|script| script.command != input.command) && input.command.chars().count() > COMMAND_MAX {
            return problem(Field::Command, format!("The command is longer than {COMMAND_MAX} characters. Put it in a script file and run that."));
        }
        if let Some(url) = &input.preview_url
            && editing.is_none_or(|script| script.preview_url.as_ref() != Some(url))
            && !is_web_address(url)
        {
            return problem(Field::PreviewUrl, "The preview URL must be an http:// or https:// address without spaces.".into());
        }
        None
    }
}

/// A control character: below a space, or DEL.
fn has_control(text: &str) -> bool {
    text.chars().any(|char| char.is_ascii_control())
}

fn is_web_address(url: &str) -> bool {
    let rest = url.strip_prefix("https://").or(url.strip_prefix("http://")).unwrap_or_default();
    !rest.is_empty() && !rest.starts_with('/') && url.len() <= URL_MAX && !url.contains(char::is_whitespace) && !has_control(url)
}

/// What the editor does to the project's scripts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Edit {
    Add,
    Update(String),
    Delete(String),
}

impl Edit {
    pub fn change(&self, script: ScriptInput) -> Change {
        match self {
            Edit::Add => Change::Add { script },
            Edit::Update(id) => Change::Update { id: id.clone(), script },
            Edit::Delete(id) => Change::Delete { id: id.clone() },
        }
    }
}

/// Why the form offers a name and a command only: an action of agent.json holds nothing else.
pub fn basic_reason(script: Option<&ScriptView>) -> Option<&'static str> {
    (script?.fields == Fields::Basic)
        .then_some("This action lives in agent.json, which holds a name and a command only. Add it to t3.json to choose an icon, run it on worktree creation or settle, or open a preview.")
}

/// Dangers first, then warnings, then the rest; the host's order inside each group.
pub fn sort_effects(effects: &[Effect]) -> Vec<Effect> {
    let mut effects = effects.to_vec();
    effects.sort_by_key(|effect| match effect.level {
        Level::Danger => 0,
        Level::Warning => 1,
        Level::Info => 2,
    });
    effects
}

/// The mark of a line of a diff, and what a screen reader says for it.
pub fn diff_mark(kind: DiffKind) -> (&'static str, &'static str) {
    match kind {
        DiffKind::Add => ("+", "added"),
        DiffKind::Remove => ("−", "removed"),
        DiffKind::Skip => ("…", "skipped"),
        DiffKind::Same => (" ", "unchanged"),
    }
}

/// What the button of a review does.
pub fn review_button(preview: &Preview, edit: &Edit) -> &'static str {
    if preview.unchanged {
        "Nothing to save"
    } else if preview.needs_acknowledgement {
        "Delete action"
    } else if preview.creates_file {
        "Create t3.json and save"
    } else if *edit == Edit::Add {
        "Save action"
    } else {
        "Save changes"
    }
}

/// A save that cannot go on from the same review: the files moved, or the review is gone. The draft stays; the page
/// reads again and asks for a new review.
pub fn needs_fresh_review(message: &str) -> bool {
    let message = message.to_lowercase();
    message.contains("changed since") || message.contains("review is gone")
}

/// Where a script stands with the approval its exact text needs; None when it runs only when the user runs it.
pub fn approval_note(script: &ScriptView) -> Option<String> {
    let approval = script.approval.as_ref()?;
    let what = match approval.of.as_str() {
        "setup" => "its setup script",
        "command" => "its command",
        _ => "its command and setup script",
    };
    Some(if approval.approved { format!("{what} is approved") } else { format!("{what} is not approved yet; it does not run until you approve that exact text") })
}

pub fn source_note(source: &Source) -> String {
    match source.state {
        SourceState::Absent => "Not there yet; the first action you add creates it.".into(),
        SourceState::Ok => {
            let count = format!("{} action{}", source.scripts, if source.scripts == 1 { "" } else { "s" });
            if source.reformats { count + " · saving rewrites its layout" } else { count }
        }
        _ => source.detail.clone().unwrap_or_else(|| "Agent cannot read this file.".into()),
    }
}

/// A script as its approval shows it: hidden characters let a model read instructions invisible to the person who
/// reviews them, so a character a reader cannot see is written as its code (`visibleScript`; the set is T3 Code's).
pub fn visible_script(script: &str) -> String {
    let is_hidden = |char: char| {
        matches!(char,
            '\0'..='\u{8}' | '\u{b}'..='\u{1f}' | '\u{7f}'..='\u{9f}' | '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}'..='\u{1160}' | '\u{17b4}'..='\u{17b5}'
            | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{3164}' | '\u{fe00}'..='\u{fe0d}'
            | '\u{feff}' | '\u{ffa0}' | '\u{fff0}'..='\u{fffb}' | '\u{1bca0}'..='\u{1bca3}' | '\u{1d173}'..='\u{1d17a}' | '\u{e0000}'..='\u{e0fff}')
    };
    script.chars().fold(String::with_capacity(script.len()), |mut shown, char| {
        if is_hidden(char) {
            shown += &format!("\\u{{{:04x}}}", u32::from(char));
        } else {
            shown.push(char);
        }
        shown
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_character_a_reader_cannot_see_is_written_as_its_code() {
        assert_eq!(visible_script("echo a\u{202e}b\r\n\tc"), "echo a\\u{202e}b\\u{000d}\n\tc");
    }
}
