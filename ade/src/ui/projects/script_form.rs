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
    use ade_host::project_settings::model::Approval;

    use super::*;

    fn view() -> ScriptView {
        ScriptView {
            id: "test".into(),
            name: "Test".into(),
            command: "bun test".into(),
            icon: "play".into(),
            run_on_worktree_create: false,
            wait_for_setup: false,
            run_on_settle: false,
            stop_on_settle: false,
            preview_url: None,
            auto_open_preview: false,
            source: "t3.json".into(),
            fields: Fields::Full,
            approval: None,
        }
    }

    fn form(change: impl FnOnce(&mut ScriptInput)) -> Form {
        let mut form = Form::empty();
        (form.0.name, form.0.command) = ("Lint".into(), "bun lint".into());
        change(&mut form.0);
        form
    }

    fn refused(form: &Form, scripts: &[ScriptView], editing: Option<&ScriptView>) -> Option<Field> {
        form.problem(scripts, editing, 50).map(|problem| problem.field)
    }

    #[test]
    fn the_form_sends_trimmed_text_and_no_option_without_the_one_it_needs() {
        let sent = form(|form| {
            (form.name, form.command) = ("  Dev ".into(), " bun dev\n".into());
            (form.preview_url, form.auto_open_preview, form.wait_for_setup) = (Some("  ".into()), true, true);
        });
        assert_eq!(sent.input(), ScriptInput { name: "Dev".into(), command: "bun dev".into(), ..Form::empty().0 });
        let full = form(|form| {
            (form.run_on_worktree_create, form.wait_for_setup, form.auto_open_preview) = (true, true, true);
            form.preview_url = Some(" http://localhost:5173 ".into());
        })
        .input();
        assert!(full.run_on_worktree_create && full.wait_for_setup && full.auto_open_preview);
        assert_eq!(full.preview_url.as_deref(), Some("http://localhost:5173"));
    }

    #[test]
    fn an_edit_is_the_change_the_host_reviews() {
        let script = form(|_| {}).input();
        assert_eq!(Edit::Add.change(script.clone()), Change::Add { script: script.clone() });
        assert_eq!(Edit::Update("lint".into()).change(script.clone()), Change::Update { id: "lint".into(), script: script.clone() });
        assert_eq!(Edit::Delete("lint".into()).change(script), Change::Delete { id: "lint".into() });
    }

    #[test]
    fn an_action_is_edited_only_when_something_differs() {
        let shown = Form::of(&ScriptView { run_on_worktree_create: true, wait_for_setup: true, preview_url: Some("http://x.test".into()), auto_open_preview: true, ..view() });
        let with = |command: &str| Form(ScriptInput { command: command.into(), ..shown.0.clone() });
        assert!(!shown.differs(&shown) && !with("bun test ").differs(&shown));
        assert!(with("bun t").differs(&shown) && form(|_| {}).differs(&Form::empty()));
    }

    #[test]
    fn an_action_of_agent_json_offers_a_name_and_a_command_only() {
        assert_eq!((basic_reason(None), basic_reason(Some(&view()))), (None, None));
        assert!(basic_reason(Some(&ScriptView { fields: Fields::Basic, ..view() })).unwrap().contains("t3.json"));
    }

    #[test]
    fn a_name_and_a_command_are_needed() {
        assert_eq!(refused(&form(|form| form.name = "  ".into()), &[], None), Some(Field::Name));
        assert_eq!(refused(&form(|form| form.command = "\n ".into()), &[], None), Some(Field::Command));
        assert_eq!(refused(&form(|_| {}), &[], None), None);
    }

    #[test]
    fn a_name_is_one_short_line_and_not_another_actions() {
        let named = |name: &str| form(|form| form.name = name.into());
        assert_eq!(refused(&named("a\nb"), &[], None), Some(Field::Name));
        assert_eq!(refused(&named(&"n".repeat(129)), &[], None), Some(Field::Name));
        assert_eq!(refused(&named(&"n".repeat(128)), &[], None), None);
        let other = ScriptView { id: "lint".into(), name: "Lint".into(), ..view() };
        assert!(named("LINT").problem(std::slice::from_ref(&other), None, 50).unwrap().message.contains("already called"));
        assert_eq!(refused(&named("LINT"), std::slice::from_ref(&other), Some(&other)), None);
    }

    #[test]
    fn a_value_the_action_already_has_is_not_held_to_a_limit() {
        let stored = ScriptView { command: "x".repeat(9000), name: "n".repeat(200), preview_url: Some("localhost:3000".into()), ..view() };
        let scripts = std::slice::from_ref(&stored);
        let mut shown = Form::of(&stored);
        assert_eq!(refused(&shown, scripts, Some(&stored)), None);
        shown.0.preview_url = Some("ftp://x".into());
        assert_eq!(refused(&shown, scripts, Some(&stored)), Some(Field::PreviewUrl));
        shown.0.command.push('y');
        assert_eq!(refused(&shown, scripts, Some(&stored)), Some(Field::Command));
    }

    #[test]
    fn an_address_is_http_or_https_and_has_no_spaces() {
        let at = |url: &str| form(|form| form.preview_url = Some(url.into()));
        for url in ["localhost:3000", "ftp://x", "http://a b", "javascript:alert(1)", "https://"] {
            assert_eq!(refused(&at(url), &[], None), Some(Field::PreviewUrl), "{url}");
        }
        assert_eq!(refused(&at("https://example.test:8443/a?b=1"), &[], None), None);
        assert_eq!(refused(&at("  "), &[], None), None);
    }

    #[test]
    fn a_project_holds_fifty_actions() {
        let many: Vec<ScriptView> = (0..50).map(|n| ScriptView { id: format!("s{n}"), name: format!("s{n}"), ..view() }).collect();
        assert!(form(|_| {}).problem(&many, None, 50).unwrap().message.contains("50"));
        assert_eq!(refused(&form(|form| form.name = "s1".into()), &many, Some(&many[1])), None);
    }

    #[test]
    fn dangers_come_first_then_warnings_then_the_rest() {
        let effects = [(Level::Info, "a"), (Level::Danger, "b"), (Level::Warning, "c"), (Level::Info, "d"), (Level::Danger, "e")].map(|(level, text)| Effect { level, text: text.into() });
        assert_eq!(sort_effects(&effects).iter().map(|effect| effect.text.as_str()).collect::<String>(), "becad");
    }

    #[test]
    fn the_button_says_what_it_does() {
        let preview = |creates_file, unchanged, needs_acknowledgement| Preview {
            token: String::new(),
            file: String::new(),
            path: String::new(),
            creates_file,
            unchanged,
            diff: vec![],
            effects: vec![],
            needs_acknowledgement,
            expires_in_ms: 0,
        };
        let update = Edit::Update("a".into());
        assert_eq!(review_button(&preview(false, false, false), &update), "Save changes");
        assert_eq!(review_button(&preview(false, false, false), &Edit::Add), "Save action");
        assert_eq!(review_button(&preview(true, false, false), &Edit::Add), "Create t3.json and save");
        assert_eq!(review_button(&preview(false, false, true), &Edit::Delete("a".into())), "Delete action");
        assert_eq!(review_button(&preview(false, true, false), &update), "Nothing to save");
    }

    #[test]
    fn a_review_that_went_stale_asks_for_a_new_one() {
        for message in ["The project files changed since this page read them.", "t3.json changed since you reviewed it.", "That review is gone: it was already saved."] {
            assert!(needs_fresh_review(message), "{message}");
        }
        assert!(!needs_fresh_review("Cannot write /p/t3.json: Permission denied. The file is unchanged; fix that and save again."));
    }

    #[test]
    fn an_approval_is_of_an_exact_text() {
        let note = |approved, of: &str| approval_note(&ScriptView { approval: Some(Approval { approved, of: of.into() }), ..view() }).unwrap();
        assert_eq!(approval_note(&view()), None);
        assert!(note(false, "command").contains("not approved"));
        assert_eq!(note(true, "command"), "its command is approved");
        assert!(note(false, "setup").contains("setup"));
    }

    #[test]
    fn a_file_agent_does_not_write_says_why() {
        let source = |state, scripts, detail: Option<&str>| Source { file: "t3.json".into(), path: "/p/t3.json".into(), state, detail: detail.map(String::from), scripts, reformats: scripts == 2 };
        assert_eq!(source_note(&source(SourceState::Absent, 0, None)), "Not there yet; the first action you add creates it.");
        assert_eq!(source_note(&source(SourceState::Ok, 1, None)), "1 action");
        assert_eq!(source_note(&source(SourceState::Ok, 2, None)), "2 actions · saving rewrites its layout");
        assert_eq!(source_note(&source(SourceState::Broken, 0, Some("t3.json is not valid JSON."))), "t3.json is not valid JSON.");
    }

    #[test]
    fn a_character_a_reader_cannot_see_is_written_as_its_code() {
        assert_eq!(visible_script("echo a\u{202e}b\r\n\tc"), "echo a\\u{202e}b\\u{000d}\n\tc");
    }
}
