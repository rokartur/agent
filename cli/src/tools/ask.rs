use serde_json::Value;

use unicode_width::UnicodeWidthStr;

pub const TYPE_SOMETHING: &str = "Type something else";
pub const NO_UI: &str = "Error: UI not available (running in non-interactive mode)";
/// Claude Code's result for a call the user turned down, which also ends the turn.
pub const REJECTED: &str = "The user doesn't want to proceed with this tool use. The tool use was rejected (eg. if it was a file edit, the new_string was NOT written to the file). STOP what you are doing and wait for the user to tell you how to proceed.";
const NOT_ANSWERED: &str = "The user did not answer the questions.";
const ANSWERED: &str = "Your questions have been answered: ";
const ANSWERED_END: &str = ". You can now continue with these answers in mind.";
const TYPED: &str = "The user answered: ";
const TYPED_END: &str = ". Read the answers carefully — they may request clarification, changes, or that you not proceed — and follow what they actually say.";
const NO_PREVIEWS: &str = "InputValidationError: Only an option's label and description are shown here, not previews. Write what the user needs to compare in your reply or in the descriptions, then ask again with those two fields alone.";
const TOO_LONG: &str = "InputValidationError: A question, label or description (about 2,000 characters at most) or a header (a few words) is too long to show whole, so the user was not shown the question. Shorten it and ask again.";
const NOT_UNIQUE: &str = r#"InputValidationError: [
  {
    "code": "custom",
    "path": [],
    "message": "Question texts must be unique, option labels must be unique within each question"
  }
]"#;
const MAX_CHARS: usize = 2000;
const MAX_HEADER_WIDTH: usize = 48;

#[derive(Clone, Debug)]
pub struct Question {
    pub question: String,
    pub header: String,
    pub options: Vec<Choice>,
    pub multi: bool,
}

#[derive(Clone, Debug)]
pub struct Choice {
    pub label: String,
    pub description: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    Picked(usize),
    Typed(String),
    Multi { picked: Vec<usize>, typed: String },
}

/// Reads and validates the tool input with Claude Code's rules and messages.
pub fn parse(input: &Value) -> Result<Vec<Question>, String> {
    let mut issues = Vec::new();
    let mut previews = false;
    let mut questions = Vec::new();
    for (index, question) in list(input, "", "questions", &mut issues).iter().enumerate() {
        let at = format!("questions[{index}].");
        let mut options = Vec::new();
        for (index, option) in list(question, &at, "options", &mut issues).iter().enumerate() {
            let at = format!("{at}options[{index}].");
            previews |= option.get("preview").is_some();
            options.push(Choice { label: text(option, &at, "label", &mut issues), description: text(option, &at, "description", &mut issues) });
        }
        let multi = &question["multiSelect"];
        if !multi.is_null() && !multi.is_boolean() {
            issues.push(wrong_type(&format!("{at}multiSelect"), "boolean", multi));
        }
        questions.push(Question { question: text(question, &at, "question", &mut issues), header: text(question, &at, "header", &mut issues), options, multi: *multi == true });
    }
    if !issues.is_empty() {
        let noun = if issues.len() == 1 { "issue" } else { "issues" };
        return Err(format!("InputValidationError: AskUserQuestion failed due to the following {noun}:\n{}", issues.join("\n")));
    }
    check_size(questions.len(), 1, "\n      \"questions\"\n    ")?;
    for (index, question) in questions.iter().enumerate() {
        check_size(question.options.len(), 2, &format!("\n      \"questions\",\n      {index},\n      \"options\"\n    "))?;
    }
    let repeats = |texts: Vec<&String>| texts.iter().enumerate().any(|(index, text)| texts[..index].contains(text));
    if repeats(questions.iter().map(|q| &q.question).collect()) || questions.iter().any(|q| repeats(q.options.iter().map(|o| &o.label).collect())) {
        return Err(NOT_UNIQUE.into());
    }
    if previews {
        return Err(NO_PREVIEWS.into());
    }
    let long = |text: &String| text.chars().count() > MAX_CHARS;
    if questions.iter().any(|q| long(&q.question) || q.header.width() > MAX_HEADER_WIDTH || q.options.iter().any(|o| long(&o.label) || long(&o.description))) {
        return Err(TOO_LONG.into());
    }
    Ok(questions)
}

fn list<'a>(value: &'a Value, at: &str, key: &str, issues: &mut Vec<String>) -> &'a [Value] {
    match &value[key] {
        Value::Array(items) => return items,
        Value::Null => issues.push(format!("The required parameter `{at}{key}` is missing")),
        other => issues.push(wrong_type(&format!("{at}{key}"), "array", other)),
    }
    &[]
}

fn text(value: &Value, at: &str, key: &str, issues: &mut Vec<String>) -> String {
    match &value[key] {
        Value::String(text) => return text.clone(),
        Value::Null => issues.push(format!("The required parameter `{at}{key}` is missing")),
        other => issues.push(wrong_type(&format!("{at}{key}"), "string", other)),
    }
    String::new()
}

fn wrong_type(name: &str, expected: &str, value: &Value) -> String {
    let provided = match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    };
    format!("The parameter `{name}` type is expected as `{expected}` but provided as `{provided}`")
}

/// Questions and options both stop at 4. The message is the JSON Claude Code's validator prints.
fn check_size(len: usize, min: usize, path: &str) -> Result<(), String> {
    let (code, bound, limit, message) = if len < min {
        ("too_small", "minimum", min, format!("Too small: expected array to have >={min} items"))
    } else if len > 4 {
        ("too_big", "maximum", 4, "Too big: expected array to have <=4 items".into())
    } else {
        return Ok(());
    };
    Err(format!(
        "InputValidationError: [\n  {{\n    \"origin\": \"array\",\n    \"code\": \"{code}\",\n    \"{bound}\": {limit},\n    \"inclusive\": true,\n    \"path\": [{path}],\n    \"message\": \"{message}\"\n  }}\n]"
    ))
}

/// Claude Code's result: skipped questions are left out, and typed text asks the model to read the answers closely.
pub fn response(questions: &[Question], answers: &[Option<Answer>]) -> String {
    let given: Vec<(&Question, &Answer)> = questions.iter().zip(answers).filter_map(|(question, answer)| Some((question, answer.as_ref()?))).collect();
    if given.is_empty() {
        return NOT_ANSWERED.into();
    }
    let typed = given.iter().any(|(_, answer)| match answer {
        Answer::Picked(_) => false,
        Answer::Typed(_) => true,
        Answer::Multi { typed, .. } => !typed.is_empty(),
    });
    let (start, end) = if typed { (TYPED, TYPED_END) } else { (ANSWERED, ANSWERED_END) };
    let answers: Vec<String> = given.iter().map(|(question, answer)| format!("\"{}\"=\"{}\"", question.question, value(question, answer))).collect();
    format!("{start}{}{end}", answers.join(", "))
}

/// An answer as the agent reads it: picked labels, then the typed text.
pub fn value(question: &Question, answer: &Answer) -> String {
    let label = |i: &usize| question.options[*i].label.clone();
    match answer {
        Answer::Picked(i) => label(i),
        Answer::Typed(text) => text.clone(),
        Answer::Multi { picked, typed } => {
            let mut values: Vec<String> = picked.iter().map(label).collect();
            if !typed.is_empty() {
                values.push(typed.clone());
            }
            values.join(", ")
        }
    }
}

/// Reads `response`'s envelope back as (question, answer) pairs for the transcript; None when nothing was answered.
pub fn answered(input: &Value, output: &str) -> Option<Vec<(String, String)>> {
    let asked: Vec<&str> = input["questions"].as_array()?.iter().filter_map(|question| question["question"].as_str()).collect();
    // The last two end an answer in sessions saved before the envelope became Claude Code's.
    let mut ends = vec![format!("\"{ANSWERED_END}"), format!("\"{TYPED_END}"), "\". You can now continue".into(), "\". unanswered: ".into()];
    ends.extend(asked.iter().flat_map(|text| [format!("\", \"{text}\"=\""), format!("\". \"{text}\"=\"")]));
    let mut shown = Vec::new();
    for text in asked {
        let Some((_, rest)) = output.split_once(&format!("\"{text}\"=\"")) else { continue };
        let end = ends.iter().filter_map(|end| rest.find(end.as_str())).min().unwrap_or(rest.len());
        shown.push((text.to_string(), rest[..end].to_string()));
    }
    (!shown.is_empty()).then_some(shown)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn input() -> Value {
        json!({"questions": [
            {"question": "Which db?", "header": "DB", "options": [{"label": "pg", "description": ""}, {"label": "sqlite", "description": ""}]},
            {"question": "Which parts?", "header": "Parts", "multiSelect": true, "options": [{"label": "a", "description": ""}, {"label": "b", "description": ""}]},
        ]})
    }

    fn refused(change: impl FnOnce(&mut Value)) -> String {
        let mut input = input();
        change(&mut input["questions"]);
        parse(&input).unwrap_err()
    }

    // The expected texts here and below were recorded from Claude Code 2.1.357.
    #[test]
    fn a_bad_input_is_refused_in_claude_codes_words() {
        assert_eq!(refused(|q| q[0]["options"][1]["label"] = "pg".into()), NOT_UNIQUE);
        assert_eq!(refused(|q| q[1]["question"] = "Which db?".into()), NOT_UNIQUE);
        assert_eq!(refused(|q| q[0]["options"][1]["preview"] = "P".into()), NO_PREVIEWS);
        assert_eq!(refused(|q| q[0]["question"] = "w".repeat(2001).into()), TOO_LONG);
        assert_eq!(refused(|q| q[0]["header"] = "h".repeat(49).into()), TOO_LONG);
        assert_eq!(refused(|q| q[0]["header"] = "漢".repeat(30).into()), TOO_LONG);
        let issue = "InputValidationError: AskUserQuestion failed due to the following issue:\n";
        assert_eq!(refused(|q| _ = q[0].as_object_mut().unwrap().remove("header")), format!("{issue}The required parameter `questions[0].header` is missing"));
        assert_eq!(refused(|q| _ = q[0]["options"][0].as_object_mut().unwrap().remove("label")), format!("{issue}The required parameter `questions[0].options[0].label` is missing"));
        assert_eq!(refused(|q| q[0]["multiSelect"] = "yes".into()), format!("{issue}The parameter `questions[0].multiSelect` type is expected as `boolean` but provided as `string`"));
        assert_eq!(
            refused(|q| q[1]["options"] = json!([{"label": "a", "description": ""}])),
            "InputValidationError: [\n  {\n    \"origin\": \"array\",\n    \"code\": \"too_small\",\n    \"minimum\": 2,\n    \"inclusive\": true,\n    \"path\": [\n      \"questions\",\n      1,\n      \"options\"\n    ],\n    \"message\": \"Too small: expected array to have >=2 items\"\n  }\n]"
        );
        assert!(refused(|q| *q = json!([])).contains("\"path\": [\n      \"questions\"\n    ],\n    \"message\": \"Too small: expected array to have >=1 items\""));
        assert!(refused(|q| *q = Value::Array(vec![q[0].clone(); 5])).contains("Too big: expected array to have <=4 items"));
    }

    #[test]
    fn long_labels_reserved_words_and_a_48_column_header_pass() {
        let mut input = input();
        input["questions"][0]["options"][0]["label"] = "Other".into();
        input["questions"][0]["options"][1]["label"] = "l".repeat(2000).into();
        input["questions"][0]["header"] = "h".repeat(48).into();
        assert!(parse(&input).is_ok());
    }

    #[test]
    fn the_result_names_the_answers_and_the_transcript_reads_them_back() {
        let questions = parse(&input()).unwrap();
        assert_eq!(response(&questions, &[None, None]), "The user did not answer the questions.");
        assert_eq!(answered(&input(), NOT_ANSWERED), None);
        assert_eq!(answered(&input(), REJECTED), None);
        let picked = response(&questions, &[Some(Answer::Picked(1)), None]);
        assert_eq!(picked, "Your questions have been answered: \"Which db?\"=\"sqlite\". You can now continue with these answers in mind.");
        let pair = |question: &str, answer: &str| (question.to_string(), answer.to_string());
        assert_eq!(answered(&input(), &picked).unwrap(), [pair("Which db?", "sqlite")]);
        let typed = response(&questions, &[Some(Answer::Typed("say \"hi\". Then, \"stop\"".into())), Some(Answer::Multi { picked: vec![0, 1], typed: "c".into() })]);
        assert_eq!(
            typed,
            "The user answered: \"Which db?\"=\"say \"hi\". Then, \"stop\"\", \"Which parts?\"=\"a, b, c\". Read the answers carefully — they may request clarification, changes, or that you not proceed — and follow what they actually say."
        );
        assert_eq!(answered(&input(), &typed).unwrap(), [pair("Which db?", "say \"hi\". Then, \"stop\""), pair("Which parts?", "a, b, c")]);
        let old = "User has answered your questions: \"Which db?\"=\"pg\". \"Which parts?\"=\"a\". You can now continue with the user's answers in mind.";
        assert_eq!(answered(&input(), old).unwrap(), [pair("Which db?", "pg"), pair("Which parts?", "a")]);
    }
}
