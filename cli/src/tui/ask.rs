use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use serde_json::Value;
use std::ops::Range;
use std::sync::mpsc::Sender;

use super::editor::{Editor, types_text};
use super::list;
use super::render::{CURSOR, Line, MUTED, PLAIN, Style, line_width, span, truncate, width, wrap};
use super::view::Dialog;
use super::{OK, SYSTEM};
use crate::tools::ask::{self, Answer, Question, TYPE_SOMETHING};

mod uploads;

/// Claude Code's question panel: one question at a time, then a review of all answers when there are several.
/// The agent thread waits on `reply`; an empty list of answers declines.
pub struct AskPanel {
    questions: Vec<Question>,
    reply: Sender<(Vec<Option<Answer>>, Vec<Value>)>,
    /// `questions.len()` is the review tab.
    current: usize,
    /// Focused row of the review: submit or cancel.
    review_row: usize,
    drafts: Vec<Draft>,
    /// Images pasted into any question's typed answer; `[Image #n]` refers to `images[n - 1]`.
    images: Vec<Value>,
    uploads: Option<Box<uploads::Uploads>>,
}

/// Per-question input, kept while moving between questions.
struct Draft {
    /// Focused row: the options, then the typed answer, then a multi-select's Submit or Next.
    row: usize,
    /// Chosen rows; `options.len()` stands for the typed answer.
    picked: Vec<usize>,
    typed: Editor,
}

pub enum Outcome {
    Open,
    Answered,
    /// Turned down, with what was typed and its images for the prompt.
    Declined {
        typed: String,
        images: Vec<Value>,
    },
}

impl AskPanel {
    pub fn new(questions: Vec<Question>, reply: Sender<(Vec<Option<Answer>>, Vec<Value>)>) -> AskPanel {
        let drafts = questions.iter().map(|_| Draft { row: 0, picked: Vec::new(), typed: Editor::new() }).collect();
        AskPanel { questions, reply, current: 0, review_row: 0, drafts, images: Vec::new(), uploads: None }
    }

    pub fn first_question(&self) -> &str {
        self.questions.first().map_or("", |question| question.question.as_str())
    }

    /// A window's answer to `acp::question_form` of these questions; None declines.
    pub fn answer(self, content: Option<&Value>) {
        let answers = content.map_or_else(Vec::new, |content| crate::acp::form_answers(&self.questions, content));
        let _ = self.reply.send((answers, Vec::new()));
    }

    /// Pasted text can only be a typed answer, so it moves to that row.
    pub fn paste(&mut self, text: &str) {
        if !self.reviewing() {
            self.edit_typed(|typed| typed.insert(text));
        }
    }

    pub fn attach(&mut self, image: Value) {
        self.images.push(image);
        self.paste(&format!("[Image #{}] ", self.images.len()));
    }

    pub fn tab(&self) -> usize {
        self.current
    }

    /// The typed answer when it has the focus, for an external editor.
    pub fn typing(&self) -> Option<String> {
        self.on_typed_row().then(|| self.drafts[self.current].typed.text())
    }

    pub fn set_typed(&mut self, text: &str) {
        if !self.reviewing() {
            self.edit_typed(|typed| typed.set(text));
        }
    }

    pub fn key(&mut self, key: KeyEvent) -> Outcome {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let code = match key.code {
            KeyCode::Char('n') if ctrl => KeyCode::Down,
            KeyCode::Char('p') if ctrl => KeyCode::Up,
            code => code,
        };
        if code == KeyCode::Esc {
            return self.decline();
        }
        if self.reviewing() {
            return self.review_key(code);
        }
        let question = &self.questions[self.current];
        let draft = &mut self.drafts[self.current];
        let typed_row = question.options.len();
        let last_row = typed_row + usize::from(question.multi);
        let on_typed_row = draft.row == typed_row;
        match code {
            KeyCode::Up => draft.row = draft.row.checked_sub(1).unwrap_or(typed_row),
            KeyCode::Down => draft.row = (draft.row + 1).min(last_row),
            KeyCode::Enter if on_typed_row && key.modifiers.intersects(KeyModifiers::SHIFT | KeyModifiers::ALT) => draft.typed.newline(),
            KeyCode::Char('j') if on_typed_row && ctrl => draft.typed.newline(),
            KeyCode::Enter if question.multi && draft.row < typed_row => draft.toggle(draft.row),
            KeyCode::Enter if question.multi && on_typed_row => draft.row = last_row,
            KeyCode::Enter if question.multi => return self.next(),
            KeyCode::Enter => {
                let row = draft.row;
                return self.choose(row);
            }
            _ if on_typed_row => self.edit_typed(|typed| _ = typed.edit_key(key)),
            KeyCode::Left | KeyCode::BackTab if draft.row > typed_row => draft.row = typed_row,
            KeyCode::Left | KeyCode::BackTab => self.go_to(self.current.saturating_sub(1)),
            KeyCode::Right | KeyCode::Tab if draft.row < typed_row && self.questions.len() > 1 => self.go_to(self.current + 1),
            KeyCode::Char(' ') if question.multi && draft.row < typed_row => draft.toggle(draft.row),
            KeyCode::Char(' ') => {}
            KeyCode::Char(digit @ '1'..='5') if types_text(&key) && digit as usize - '1' as usize <= typed_row => {
                let row = digit as usize - '1' as usize;
                if draft.row > typed_row {
                    return Outcome::Open;
                }
                if question.multi {
                    draft.toggle(row);
                } else if row == typed_row {
                    draft.row = row;
                } else {
                    return self.choose(row);
                }
            }
            KeyCode::Char(_) if types_text(&key) => self.edit_typed(|typed| _ = typed.edit_key(key)),
            _ => {}
        }
        Outcome::Open
    }

    /// A click on an option does what Enter does there. On the typed answer it only takes the focus.
    pub fn click(&mut self, row: usize) -> Outcome {
        if self.reviewing() {
            self.review_row = row;
        } else {
            self.drafts[self.current].row = row;
            if self.on_typed_row() {
                return Outcome::Open;
            }
        }
        self.key(KeyCode::Enter.into())
    }

    fn review_key(&mut self, code: KeyCode) -> Outcome {
        match code {
            KeyCode::Up => self.review_row = 1 - self.review_row,
            KeyCode::Down => self.review_row = 1,
            KeyCode::Left | KeyCode::BackTab => self.go_to(self.current - 1),
            KeyCode::Char('1') => return self.submit(),
            KeyCode::Char('2') => return self.decline(),
            KeyCode::Enter if self.review_row == 0 => return self.submit(),
            KeyCode::Enter => return self.decline(),
            _ => {}
        }
        Outcome::Open
    }

    fn reviewing(&self) -> bool {
        self.current == self.questions.len()
    }

    fn on_typed_row(&self) -> bool {
        !self.reviewing() && self.drafts[self.current].row == self.questions[self.current].options.len()
    }

    /// Focuses the typed answer and changes it. A multi-select counts it as picked while it has text.
    fn edit_typed(&mut self, edit: impl FnOnce(&mut Editor)) {
        let typed_row = self.questions[self.current].options.len();
        let draft = &mut self.drafts[self.current];
        draft.row = typed_row;
        let before = draft.typed.text();
        edit(&mut draft.typed);
        if self.questions[self.current].multi && draft.typed.text() != before && draft.picked.contains(&typed_row) == draft.typed.is_empty() {
            draft.toggle(typed_row);
        }
    }

    /// Answers a single choice with `row` and moves on.
    fn choose(&mut self, row: usize) -> Outcome {
        let draft = &mut self.drafts[self.current];
        if row == self.questions[self.current].options.len() && draft.typed.is_empty() {
            return Outcome::Open;
        }
        draft.picked = vec![row];
        self.next()
    }

    fn next(&mut self) -> Outcome {
        if self.questions.len() == 1 && self.answer_to(0).is_some() {
            return self.submit();
        }
        self.go_to(self.current + 1);
        Outcome::Open
    }

    /// Opens a question on its picked option, or the review after the last one.
    fn go_to(&mut self, tab: usize) {
        self.current = tab;
        self.review_row = 0;
        if let Some(question) = self.questions.get(tab) {
            let draft = &mut self.drafts[tab];
            draft.row = draft.picked.first().copied().filter(|row| !question.multi && *row < question.options.len()).unwrap_or(0);
        }
    }

    fn answer_to(&self, index: usize) -> Option<Answer> {
        let question = &self.questions[index];
        let draft = &self.drafts[index];
        let typed_row = question.options.len();
        let typed = if draft.picked.contains(&typed_row) { draft.typed.text() } else { String::new() };
        let picked: Vec<usize> = draft.picked.iter().copied().filter(|row| *row < typed_row).collect();
        if picked.is_empty() && typed.is_empty() {
            None
        } else if question.multi {
            Some(Answer::Multi { picked, typed })
        } else {
            Some(picked.first().map_or(Answer::Typed(typed), |row| Answer::Picked(*row)))
        }
    }

    fn submit(&mut self) -> Outcome {
        let answers: Vec<Option<Answer>> = (0..self.questions.len()).map(|index| self.answer_to(index)).collect();
        let images = referenced_images(std::mem::take(&mut self.images), &answers);
        let _ = self.reply.send((answers, images));
        Outcome::Answered
    }

    pub fn decline(&mut self) -> Outcome {
        let _ = self.reply.send((Vec::new(), Vec::new()));
        let typed: Vec<String> = self.drafts.iter().map(|draft| draft.typed.text()).filter(|text| !text.is_empty()).collect();
        Outcome::Declined { typed: typed.join("\n"), images: std::mem::take(&mut self.images) }
    }

    /// `focused` is false while the user finishes a message in the prompt; `stash` names the key that sets it aside.
    pub fn render(&self, columns: usize, focused: bool, stash: &str, editor: &str) -> Dialog {
        // Claude Code leaves two columns free on the right.
        let room = columns.saturating_sub(2).max(1);
        let mut lines = vec![vec![span("─".repeat(columns), PLAIN)]];
        lines.extend(self.title(room));
        lines.push(Vec::new());
        let start = lines.len();
        let (rows, starts) = if self.reviewing() { self.review_rows(room, focused) } else { self.question_rows(room, focused) };
        lines.extend(rows);
        let body = start..lines.len();
        let choices: Vec<Range<usize>> = (0..starts.len()).map(|row| start + starts[row]..starts.get(row + 1).map_or(body.end, |next| start + next)).collect();
        let focus = choices[if self.reviewing() { self.review_row } else { self.drafts[self.current].row }].clone();
        lines.push(Vec::new());
        let hint =
            if focused { fitting(&self.keys(editor), if self.on_typed_row() { 3 } else { 1 }, room) } else { format!("Send or clear your message to answer · {} to stash", stash.to_lowercase()) };
        lines.extend(wrap(&[span(hint, MUTED)], room, &vec![span("  ", PLAIN)]));
        Dialog { lines, body, focus, choices: if focused { choices } else { Vec::new() } }
    }

    /// `Ask · Header` for one question, a tab per question and a Submit tab for several.
    fn title(&self, room: usize) -> Vec<Line> {
        let mut line = vec![span("  ", PLAIN), span("Ask", PLAIN.bold())];
        if let [question] = self.questions.as_slice() {
            line.extend([span(" · ", MUTED), span(question.header.as_str(), PLAIN)]);
            return vec![truncate(&line, room)];
        }
        let mut lines = Vec::new();
        for index in 0..=self.questions.len() {
            let tab = match self.questions.get(index) {
                Some(question) if self.answer_to(index).is_some() => format!(" {} ✔ ", question.header),
                Some(question) => format!(" {} ", question.header),
                None => " Submit ".into(),
            };
            if line_width(&line) + 1 + width(&tab) > room + 2 {
                lines.push(std::mem::replace(&mut line, vec![span(" ", PLAIN)]));
            }
            line.push(span(" ", PLAIN));
            line.push(span(tab, if index == self.current { Style { reverse: true, ..PLAIN.bold() } } else { PLAIN }));
        }
        lines.push(line);
        lines.iter().map(|line| truncate(line, room + 2)).collect()
    }

    /// The rows, and the first one of each option.
    fn question_rows(&self, room: usize, focused: bool) -> (Vec<Line>, Vec<usize>) {
        let question = &self.questions[self.current];
        let draft = &self.drafts[self.current];
        let typed_row = question.options.len();
        let text = [span(question.question.as_str(), PLAIN)];
        let mut lines = wrap(&text, room, &vec![span("  ", PLAIN)]);
        if lines.len() > 1 {
            lines = wrap(&text, room, &vec![span("  │ ", PLAIN)]);
        }
        let row = focused.then_some(draft.row);
        let label = |index: usize| match (question.multi, draft.picked.contains(&index)) {
            _ if !focused => MUTED,
            (false, true) => OK,
            _ if row == Some(index) => SYSTEM,
            _ => PLAIN,
        };
        let check = |index: usize| match (question.multi, draft.picked.contains(&index)) {
            (false, _) => Vec::new(),
            (true, true) => vec![span("[✔]", OK), span(" ", PLAIN)],
            (true, false) => vec![span("[ ] ", PLAIN)],
        };
        let indent = vec![span(" ".repeat(if question.multi { 11 } else { 7 }), PLAIN)];
        let mut starts = Vec::new();
        for (index, option) in question.options.iter().enumerate() {
            starts.push(lines.len());
            let mut text = vec![span(option.label.as_str(), label(index))];
            if !question.multi && draft.picked.contains(&index) {
                text.push(span(" ✔", OK));
            }
            lines.extend(list::hang([lead(row, index), check(index)].concat(), &text, room));
            if !option.description.is_empty() {
                lines.extend(wrap(&[span(option.description.as_str(), MUTED)], room, &indent));
            }
        }
        let editing = row == Some(typed_row);
        let mut text = match (editing, draft.typed.is_empty()) {
            (true, true) => vec![span(format!("{CURSOR}{TYPE_SOMETHING}"), MUTED)],
            (false, true) => vec![span(TYPE_SOMETHING, MUTED)],
            (true, false) => vec![span(draft.typed.text_with_cursor(), PLAIN)],
            (false, false) => vec![span(draft.typed.text(), PLAIN)],
        };
        if !question.multi && !editing && draft.picked.contains(&typed_row) {
            text.push(span(" ✔", OK));
        }
        let mut rows = wrap(&text, room, &indent);
        rows[0].splice(..1, [lead(row, typed_row), check(typed_row)].concat());
        starts.push(lines.len());
        lines.extend(rows);
        if question.multi {
            starts.push(lines.len());
            let on = row == Some(typed_row + 1);
            let action = if self.questions.len() > 1 { "Next" } else { "Submit" };
            lines.push(vec![span(if on { "  ❯    " } else { "       " }, SYSTEM), span(action, if on { SYSTEM.bold() } else { PLAIN.bold() })]);
        }
        (lines, starts)
    }

    fn review_rows(&self, room: usize, focused: bool) -> (Vec<Line>, Vec<usize>) {
        let mut lines = Vec::new();
        let widest = self.questions.iter().map(|question| width(&question.header)).max().unwrap_or(0);
        for (index, question) in self.questions.iter().enumerate() {
            let pad = " ".repeat(widest - width(&question.header) + 2);
            let answer = match self.answer_to(index) {
                Some(answer) => span(ask::value(question, &answer), PLAIN),
                None => span("Not answered", MUTED),
            };
            lines.extend(list::hang(vec![span("  ", PLAIN), span(format!("{}:", question.header), PLAIN.bold()), span(pad, PLAIN)], &vec![answer], room));
        }
        lines.push(Vec::new());
        let row = focused.then_some(self.review_row);
        for (index, action) in ["Submit answers", "Cancel"].into_iter().enumerate() {
            let mut line = lead(row, index);
            line.push(span(action, if row == Some(index) { SYSTEM } else { PLAIN }));
            lines.push(line);
        }
        let last = lines.len() - 1;
        (lines, vec![last - 1, last])
    }

    fn keys(&self, editor: &str) -> Vec<String> {
        let mut keys = vec!["↑/↓ to navigate".to_string()];
        let several = self.questions.len() > 1;
        if self.reviewing() {
            keys.push(if several { "←/→ to switch" } else { "← to go back" }.into());
            keys.push("enter to select".into());
        } else {
            let question = &self.questions[self.current];
            let typed_row = question.options.len();
            match self.drafts[self.current].row {
                row if row < typed_row => {
                    if several {
                        keys.push("←/→ to switch".into());
                    }
                    keys.push(if question.multi { "space to toggle" } else { "enter to select" }.into());
                }
                row if row == typed_row => {
                    keys.push(if question.multi { "enter to confirm" } else { "enter to submit" }.into());
                    keys.push(format!("ctrl+g to edit in {editor}"));
                }
                _ => keys.push("enter to confirm".into()),
            }
        }
        keys.push("esc to cancel".into());
        keys
    }
}

impl Draft {
    fn toggle(&mut self, row: usize) {
        match self.picked.iter().position(|picked| *picked == row) {
            Some(at) => _ = self.picked.remove(at),
            None => self.picked.push(row),
        }
    }
}

/// The hints on one row, without the first ones when they do not all fit; the last `keep` stay and wrap.
fn fitting(keys: &[String], keep: usize, room: usize) -> String {
    let mut from = 0;
    while from + keep < keys.len() && 2 + width(&keys[from..].join(" · ")) > room {
        from += 1;
    }
    keys[from..].join(" · ")
}

/// The images whose `[Image #n]` is still in a typed answer.
fn referenced_images(images: Vec<Value>, answers: &[Option<Answer>]) -> Vec<Value> {
    let typed: Vec<&str> = answers
        .iter()
        .flatten()
        .filter_map(|answer| match answer {
            Answer::Typed(text) | Answer::Multi { typed: text, .. } => Some(text.as_str()),
            Answer::Picked(_) => None,
        })
        .collect();
    let mut kept = Vec::new();
    for (index, image) in images.into_iter().enumerate() {
        let tag = format!("[Image #{}]", index + 1);
        if typed.iter().any(|text| text.contains(&tag)) {
            kept.push(image);
        }
    }
    kept
}

fn lead(focused: Option<usize>, row: usize) -> Line {
    vec![span(if focused == Some(row) { "  ❯ " } else { "    " }, SYSTEM), span(format!("{}. ", row + 1), MUTED)]
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::mpsc::{self, Receiver};

    type Reply = Receiver<(Vec<Option<Answer>>, Vec<Value>)>;

    fn question(header: &str, multi: bool, options: [(&str, &str); 2]) -> Value {
        let options = options.map(|(label, description)| json!({"label": label, "description": description}));
        json!({"question": format!("{header}?"), "header": header, "multiSelect": multi, "options": options})
    }

    fn panel(questions: &[Value]) -> (AskPanel, Reply) {
        let (reply, answers) = mpsc::channel();
        (AskPanel::new(ask::parse(&json!({"questions": questions})).unwrap(), reply), answers)
    }

    fn several() -> (AskPanel, Reply) {
        panel(&[
            question("Database", false, [("SQLite", "One file"), ("Postgres", "A server")]),
            question("Features", true, [("Search", "Full text"), ("Export", "CSV")]),
            question("Layout", false, [("Sidebar", "Left nav"), ("Tabs", "Top nav")]),
        ])
    }

    fn press(panel: &mut AskPanel, codes: &[KeyCode]) {
        for code in codes {
            assert!(matches!(panel.key((*code).into()), Outcome::Open), "{code:?} closed the panel");
        }
    }

    fn write(panel: &mut AskPanel, text: &str) {
        text.chars().for_each(|ch| press(panel, &[KeyCode::Char(ch)]));
    }

    fn rows(panel: &AskPanel, columns: usize) -> Vec<String> {
        let mut lines = panel.render(columns, true, "ctrl+s", "Vim").lines;
        super::super::render::take_cursor(&mut lines);
        lines.iter().skip(1).map(|line| line.iter().map(|s| s.text.as_str()).collect::<String>().trim_end().to_string()).collect()
    }

    // The screens in these tests were recorded from Claude Code 2.1.357.
    #[test]
    fn one_question_looks_like_claude_codes() {
        let (mut panel, _answers) = panel(&[question("Database", false, [("SQLite", "One file"), ("Postgres", "A server")])]);
        let screen = |first: &str, typed: &str, hint: &str| {
            [
                "  Ask · Database",
                "",
                "  Database?",
                &format!("  {first} 1. SQLite"),
                "       One file",
                "    2. Postgres",
                "       A server",
                &format!("  {typed} 3. Type something else"),
                "",
                &format!("  {hint}"),
            ]
            .map(String::from)
        };
        assert_eq!(rows(&panel, 120), screen("❯", " ", "↑/↓ to navigate · enter to select · esc to cancel"));
        press(&mut panel, &[KeyCode::Char('3')]);
        assert_eq!(rows(&panel, 120), screen(" ", "❯", "↑/↓ to navigate · enter to submit · ctrl+g to edit in Vim · esc to cancel"));
    }

    #[test]
    fn a_multi_select_has_checkboxes_and_a_row_that_moves_on() {
        let (mut panel, answers) = several();
        press(&mut panel, &[KeyCode::Char('2'), KeyCode::Down, KeyCode::Enter, KeyCode::Char('1'), KeyCode::Down]);
        write(&mut panel, "zip");
        press(&mut panel, &[KeyCode::Enter]);
        assert_eq!(
            rows(&panel, 120),
            [
                "  Ask  Database ✔   Features ✔   Layout   Submit",
                "",
                "  Features?",
                "    1. [✔] Search",
                "           Full text",
                "    2. [✔] Export",
                "           CSV",
                "    3. [✔] zip",
                "  ❯    Next",
                "",
                "  ↑/↓ to navigate · enter to confirm · esc to cancel",
            ]
        );
        press(&mut panel, &[KeyCode::Enter, KeyCode::Right]);
        assert_eq!(
            rows(&panel, 120),
            [
                "  Ask  Database ✔   Features ✔   Layout   Submit",
                "",
                "  Database:  Postgres",
                "  Features:  Export, Search, zip",
                "  Layout:    Not answered",
                "",
                "  ❯ 1. Submit answers",
                "    2. Cancel",
                "",
                "  ↑/↓ to navigate · ←/→ to switch · enter to select · esc to cancel",
            ]
        );
        assert!(answers.try_recv().is_err(), "nothing goes back before the review is submitted");
        assert!(matches!(panel.key(KeyCode::Enter.into()), Outcome::Answered));
        assert_eq!(answers.recv().unwrap().0, [Some(Answer::Picked(1)), Some(Answer::Multi { picked: vec![1, 0], typed: "zip".into() }), None]);
    }

    #[test]
    fn typing_on_an_option_writes_an_answer_and_going_back_marks_it() {
        let (mut panel, _answers) = several();
        write(&mut panel, "my own");
        press(&mut panel, &[KeyCode::Enter, KeyCode::Left]);
        assert_eq!(rows(&panel, 120)[3], "  ❯ 1. SQLite");
        assert_eq!(rows(&panel, 120)[7], "    3. my own ✔");
        press(&mut panel, &[KeyCode::Char('2'), KeyCode::BackTab]);
        assert_eq!(rows(&panel, 120)[5], "  ❯ 2. Postgres ✔");
        // A toggled-off typed answer keeps its text but does not count.
        press(&mut panel, &[KeyCode::Tab, KeyCode::Char('x'), KeyCode::Up, KeyCode::Char('3')]);
        assert_eq!(rows(&panel, 120)[0], "  Ask  Database ✔   Features   Layout   Submit");
        assert_eq!(rows(&panel, 120)[7], "    3. [ ] x");
    }

    #[test]
    fn escape_and_cancel_decline_and_give_back_what_was_typed() {
        let (mut panel, answers) = several();
        write(&mut panel, "foo");
        press(&mut panel, &[KeyCode::Enter]);
        panel.attach(json!({"n": 1}));
        let Outcome::Declined { typed, images } = panel.key(KeyCode::Esc.into()) else { panic!("still open") };
        assert_eq!((typed.as_str(), images), ("foo\n[Image #1] ", vec![json!({"n": 1})]));
        assert_eq!(answers.recv().unwrap(), (vec![], vec![]));
        let (mut panel, answers) = several();
        press(&mut panel, &[KeyCode::Right, KeyCode::Right, KeyCode::Right]);
        assert!(matches!(panel.key(KeyCode::Char('2').into()), Outcome::Declined { .. }));
        assert_eq!(answers.recv().unwrap(), (vec![], vec![]));
    }

    #[test]
    fn a_single_multi_select_with_nothing_picked_asks_before_it_submits() {
        let (mut panel, answers) = panel(&[question("Parts", true, [("a", ""), ("b", "")])]);
        press(&mut panel, &[KeyCode::Down, KeyCode::Down, KeyCode::Down, KeyCode::Enter]);
        assert_eq!(rows(&panel, 120)[2], "  Parts:  Not answered");
        assert_eq!(rows(&panel, 120)[7], "  ↑/↓ to navigate · ← to go back · enter to select · esc to cancel");
        // Up from the first row wraps to the typed answer, and a digit on Submit does nothing.
        press(&mut panel, &[KeyCode::Left, KeyCode::Char(' '), KeyCode::Up, KeyCode::Down, KeyCode::Char('2')]);
        assert!(matches!(panel.key(KeyCode::Enter.into()), Outcome::Answered));
        assert_eq!(answers.recv().unwrap().0, [Some(Answer::Multi { picked: vec![0], typed: String::new() })]);
    }

    #[test]
    fn a_narrow_terminal_wraps_tabs_and_text_and_drops_the_first_hints() {
        let (mut panel, _answers) = several();
        assert_eq!(rows(&panel, 60)[9], "  ←/→ to switch · enter to select · esc to cancel");
        assert_eq!(rows(&panel, 44)[..2], ["  Ask  Database   Features   Layout", "   Submit"]);
        assert_eq!(rows(&panel, 44)[10], "  enter to select · esc to cancel");
        assert_eq!(rows(&panel, 30)[..2], ["  Ask  Database   Features", "   Layout   Submit"]);
        assert_eq!(rows(&panel, 30)[10], "  esc to cancel");
        press(&mut panel, &[KeyCode::Up]);
        assert_eq!(rows(&panel, 44)[10..], ["  enter to submit · ctrl+g to edit in Vim", "  · esc to cancel"]);
        panel.paste("one two three four five six seven");
        assert_eq!(rows(&panel, 30)[8..10], ["  ❯ 3. one two three four", "       five six seven"]);
        let long =
            json!({"question": "Which database should we use?", "header": "DB", "options": [{"label": "SQLite with one file", "description": "No server to run"}, {"label": "b", "description": ""}]});
        let (panel, _answers) = self::panel(&[long]);
        assert_eq!(rows(&panel, 30)[2..5], ["  │ Which database should we", "  │ use?", "  ❯ 1. SQLite with one file"]);
        let rows = rows(&panel, 20);
        assert!(rows.iter().all(|row| width(row) <= 20), "{rows:#?}");
    }

    #[test]
    fn a_pasted_image_goes_back_with_the_answer_that_still_names_it() {
        let (mut panel, answers) = panel(&[question("Q", false, [("a", ""), ("b", "")])]);
        panel.attach(json!({"type": "image", "n": 1, super::super::DROPPED_PATH: "/a.png"}));
        panel.attach(json!({"type": "image", "n": 2}));
        // The space, then the whole `[Image #2]` tag.
        press(&mut panel, &[KeyCode::Backspace, KeyCode::Backspace]);
        assert!(matches!(panel.key(KeyCode::Enter.into()), Outcome::Answered));
        let (answers, images) = answers.recv().unwrap();
        assert_eq!(answers, [Some(Answer::Typed("[Image #1] ".into()))]);
        assert_eq!(images, [json!({"type": "image", "n": 1, super::super::DROPPED_PATH: "/a.png"})]);
    }

    #[test]
    fn a_typed_answer_takes_more_lines() {
        let (mut panel, answers) = panel(&[question("Q", false, [("a", ""), ("b", "")])]);
        write(&mut panel, "one");
        assert!(matches!(panel.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::ALT)), Outcome::Open));
        write(&mut panel, "two");
        assert_eq!(rows(&panel, 120)[5..7], ["  ❯ 3. one", "       two"]);
        assert!(matches!(panel.key(KeyCode::Enter.into()), Outcome::Answered));
        assert_eq!(answers.recv().unwrap().0, [Some(Answer::Typed("one\ntwo".into()))]);
    }
}
