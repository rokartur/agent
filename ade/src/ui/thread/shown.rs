//! What the transcript shows of a thread's rows and what each row offers, as T3 Code's MessagesTimeline decides it
//! (`transcript-model.ts`). Rows before a `/clear` keep negative ids: they stay readable, copyable and findable, and
//! offer nothing that acts on the model's history.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

use serde_json::Value;

use super::calls;
use super::rows::{Body, Call, Row, starts_word};

/// `Settings.tool_calls`: T3 Code's `toolCallVisibility` showAll, hideSuccessful, hideAll and zen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToolCalls {
    #[default]
    All,
    Failed,
    None,
    Zen,
}

/// T3 Code's `responseStreamingMode`, and `Live`, ADE's paced reveal of every chunk.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Streaming {
    #[default]
    Live,
    Paragraph,
    Turn,
}

/// T3 Code's ASSISTANT_CITATION_MAX_TEXT_LENGTH, in UTF-16 units as there.
pub const CITATION_MAX: usize = 8_000;

/// A quote of a reply for the composer, a side chat or a reply. `row` is the quoted row's id, `turns` the prompts up to
/// and including its turn, as a fork counts them. `text` keeps TeX where the reader saw a formula.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Citation {
    pub session: String,
    pub row: i64,
    pub turns: usize,
    pub text: String,
    pub markdown: String,
}

/// A fork at a reply: the history up to and including `turns` prompts, whole or summarized.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ForkRequest {
    pub turns: usize,
    pub summary: bool,
}

type Rows = [Rc<Row>];

/// How many current prompts come before row `ix`: the `nth` of a rewind for the prompt at `ix`.
pub fn prompts_before(rows: &Rows, ix: usize) -> usize {
    rows.iter().take(ix).filter(|row| row.is_user() && row.is_current()).count()
}

/// How many current prompts come up to and including row `ix`: where `Session::fork_events` cuts the records.
pub fn turns_through(rows: &Rows, ix: usize) -> usize {
    prompts_before(rows, ix + 1)
}

/// The index of the first row of the turn still running, or `rows.len()` when none runs. The running footer is last; its
/// turn starts after the last prompt before it, or at its `start` when a trigger began it.
pub fn running_from(rows: &Rows) -> usize {
    let Some(footer) = rows.last().and_then(|row| row.open_footer()) else { return rows.len() };
    let after = rows[..rows.len() - 1].iter().rposition(|row| row.is_user()).map_or(0, |prompt| prompt + 1);
    after.max(footer.start).min(rows.len() - 1)
}

/// The CLI gives a direct shell escape its own tool id. Its output is the reply to the user.
pub fn is_shell_result(call: &Call) -> bool {
    call.kind == "execute" && call.id.strip_prefix("user-bash-").is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|byte| byte.is_ascii_digit()))
}

/// A call whose result is the user's to see rather than work: a Page the agent sent, or a Home Screen widget it set. Its
/// card shows in a folded turn and in every mode, as T3 Code keeps its resource cards and its home-widget rows in sight;
/// only the call's own line hides.
pub fn is_result(call: &Call) -> bool {
    is_shell_result(call) || calls::page(call).is_some() || calls::linked_session(call).is_some() || calls::widget(call).is_some()
}

/// Agent exposes the same request as an ACP tool and a form. During the question, keep the form's activity row and omit
/// only the matching preview directly before it.
fn question_preview(calls: &[Rc<Call>], next: Option<&Row>) -> Option<usize> {
    let Some(Row { body: Body::Question(question), .. }) = next else { return None };
    if question.answer.is_some() {
        return None;
    }
    let asked = question.schema["properties"]["q0"]["description"].as_str().filter(|asked| !asked.is_empty())?;
    calls.iter().rposition(|call| call.is_running() && starts_word(&call.title, "AskUserQuestion") && call.input["questions"][0]["question"] == asked)
}

fn same(a: &[Rc<Call>], b: &[Rc<Call>]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| Rc::ptr_eq(a, b))
}

/// The copies of rows with only their shown calls, kept so that a streamed chunk elsewhere changes no row.
#[derive(Default)]
pub struct Copies(HashMap<i64, Rc<Row>>);

impl Copies {
    /// A tools row with only the calls the mode shows, none when `folded`, and the cards of the results it leaves out;
    /// None when nothing of it shows.
    fn with_visible_calls(&mut self, row: &Rc<Row>, calls: &[Rc<Call>], mode: ToolCalls, folded: bool, next: Option<&Row>) -> Option<Rc<Row>> {
        let preview = if folded { None } else { question_preview(calls, next) };
        let shows = |(ix, call): (usize, &Rc<Call>)| {
            !folded
                && Some(ix) != preview
                && match mode {
                    ToolCalls::All => true,
                    ToolCalls::Failed => call.failed() || call.is_running(),
                    ToolCalls::None | ToolCalls::Zen => false,
                }
        };
        let (mut kept, mut cards) = (Vec::new(), Vec::new());
        for (ix, call) in calls.iter().enumerate() {
            if shows((ix, call)) {
                kept.push(call.clone());
            } else if is_result(call) {
                cards.push(call.clone());
            }
        }
        if kept.len() == calls.len() {
            return Some(row.clone());
        }
        if kept.is_empty() && cards.is_empty() {
            return None;
        }
        if let Some(copy) = self.0.get(&row.id)
            && let Body::Tools { calls: was, cards: were } = &copy.body
            && same(was, &kept)
            && same(were, &cards)
        {
            return Some(copy.clone());
        }
        let copy = Rc::new(Row { id: row.id, body: Body::Tools { calls: kept, cards } });
        self.0.insert(row.id, copy.clone());
        Some(copy)
    }
}

#[derive(Clone, Debug, Default)]
pub struct Shown {
    /// The rows the list draws, in order: a tools row may be a copy with only its shown calls.
    pub rows: Vec<Rc<Row>>,
    /// For each shown row, its index in the thread's rows.
    pub source: Vec<usize>,
}

/// Whether a folded turn hides row `ix`: its work, its replies but the last, and the approvals it answered, as T3 Code
/// folds its work log. Errors, reports, cards and questions stay: T3 Code keeps a question's answer in sight.
fn folds_away(row: &Row, ix: usize, last: &HashSet<usize>) -> bool {
    match &row.body {
        Body::Permission(permission) => permission.answer.is_some(),
        Body::Text(_) => !last.contains(&ix),
        Body::Thought(_) | Body::Tools { .. } | Body::Plan(_) | Body::Subagent { .. } => true,
        _ => false,
    }
}

/// Whether row `ix` heads a finished turn with nothing to fold: T3 Code draws no head over such a turn. A turn that ended
/// other than by its answer or an error keeps its head, which says how it ended; an error says so in its row.
pub fn is_bare_head(rows: &Rows, ix: usize, last: &HashSet<usize>) -> bool {
    let Some(ended) = rows[ix].footer().and_then(|footer| footer.ended.as_ref()) else { return false };
    if ended.reason != "end_turn" && ended.reason != "error" {
        return false;
    }
    let turn = rows.iter().enumerate().skip(ix + 1).take_while(|(_, row)| !row.is_user() && !row.is_footer());
    !turn.into_iter().any(|(at, row)| folds_away(row, at, last))
}

pub struct Options<'a> {
    pub tool_calls: ToolCalls,
    pub streaming: Streaming,
    pub finding: bool,
    pub folded: &'a HashSet<i64>,
}

/// The rows the transcript draws. `tool_calls` hides calls (approvals, questions, errors, gates, reports, frames, images
/// and the cards of results always show); `Zen` also hides thinking, the plan and every reply but a turn's last one once
/// the turn ended, and `Streaming::Turn` the replies of the running turn. A folded turn shows its head, its last reply
/// and what is not work; outside zen an answer alone has a head only when the CLI supplied timing. Find reveals hidden
/// replies, never hidden calls, so each match it steps to is drawn. The running turn's head comes right after its prompt,
/// where it stays once it ends.
pub fn shown_rows(rows: &Rows, options: &Options, copies: &mut Copies) -> Shown {
    let running = running_from(rows);
    let zen = options.tool_calls == ToolCalls::Zen;
    let last = final_replies(rows, running);
    let mut shown = Shown::default();
    let mut fold = false;
    for (ix, row) in rows.iter().enumerate() {
        fold &= !row.is_user();
        let folds = fold && !options.finding && folds_away(row, ix, &last);
        let drawn = match &row.body {
            Body::Tools { calls, .. } => copies.with_visible_calls(row, calls, options.tool_calls, folds, rows.get(ix + 1).filter(|_| ix >= running).map(Rc::as_ref)),
            _ if folds => None,
            Body::Thought(_) | Body::Plan(_) if zen => None,
            Body::Text(_) if !options.finding && (zen && !last.contains(&ix) || options.streaming == Streaming::Turn && ix >= running) => None,
            Body::Footer(footer) => {
                fold |= footer.ended.is_some() && options.folded.contains(&row.id);
                (zen || footer.timing.is_some() || !is_bare_head(rows, ix, &last)).then(|| row.clone())
            }
            _ => Some(row.clone()),
        };
        if let Some(row) = drawn {
            shown.rows.push(row);
            shown.source.push(ix);
        }
    }
    // T3 Code's "Working for" row heads the turn that runs, between its prompt and its first reply.
    if running + 1 < rows.len() && shown.source.last() == Some(&(rows.len() - 1)) {
        let at = shown.source.partition_point(|source| *source < running);
        shown.rows[at..].rotate_right(1);
        shown.source[at..].rotate_right(1);
    }
    shown
}

/// The last reply of each turn that is over: a turn's replies end at the next prompt. Its actions show under it.
pub fn final_replies(rows: &Rows, running: usize) -> HashSet<usize> {
    let mut found = HashSet::new();
    let mut last = None;
    for (ix, row) in rows.iter().enumerate() {
        if row.is_user() {
            found.extend(last.take());
        } else if row.is_text() {
            last = Some(ix);
        }
    }
    found.extend(last);
    found.retain(|ix| *ix < running);
    found
}

/// The text of the reply still streaming that `mode` reveals: every chunk (`Live`), its finished paragraphs and code
/// blocks (`Paragraph`), or nothing until the turn ends (`Turn`).
pub fn visible_text(text: &str, mode: Streaming) -> String {
    match mode {
        Streaming::Live => text.into(),
        Streaming::Turn => String::new(),
        Streaming::Paragraph => {
            let mut blocks = split_blocks(text);
            blocks.pop();
            blocks.join("\n\n")
        }
    }
}

/// The streaming mode of the running turn: the one set when it started.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pin {
    pub turn: Option<i64>,
    pub mode: Streaming,
}

impl Pin {
    pub fn follow(self, turn: Option<i64>, mode: Streaming) -> Pin {
        if self.turn == turn { self } else { Pin { turn, mode } }
    }
}

/// The row a thread opens at with "open at the last prompt": its last current prompt, or None to open at the end.
pub fn opening_row(rows: &Rows) -> Option<usize> {
    rows.iter().rposition(|row| row.is_user() && row.is_current())
}

/// The index of each current prompt: the turns the minimap marks and the turn commands step through.
pub fn turn_starts(rows: &Rows) -> Vec<usize> {
    rows.iter().enumerate().filter(|(_, row)| row.is_user() && row.is_current()).map(|(ix, _)| ix).collect()
}

/// The turn before or after the row at the top of the view, None at the first or the last.
pub fn step_turn(starts: &[usize], top: usize, forward: bool) -> Option<usize> {
    if forward { starts.iter().copied().find(|start| *start > top) } else { starts.iter().copied().rfind(|start| *start < top) }
}

/// The prompts a fork at row `ix` holds: a finished current reply's turns, or None.
pub fn fork_turns(rows: &Rows, ix: usize) -> Option<usize> {
    let row = rows.get(ix)?;
    if !matches!(row.body, Body::Text(_) | Body::Sent { .. }) || !row.is_current() || ix >= running_from(rows) {
        return None;
    }
    Some(turns_through(rows, ix)).filter(|turns| *turns > 0)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Retry {
    pub prompt: String,
    pub nth: usize,
    pub attachments: Vec<String>,
}

/// The prompt an error row at `ix` sends again, and its `nth`: the last turn's, once it is over.
pub fn retry_of(rows: &Rows, ix: usize) -> Option<Retry> {
    rows.get(ix).filter(|row| matches!(row.body, Body::Banner { .. }) && row.is_current())?;
    if running_from(rows) < rows.len() || rows[ix + 1..].iter().any(|row| row.is_user()) {
        return None;
    }
    let at = rows[..ix].iter().rposition(|row| row.is_user())?;
    let Body::User { text, attachments, .. } = &rows[at].body else { return None };
    rows[at].is_current().then(|| Retry { prompt: text.clone(), nth: prompts_before(rows, at), attachments: attachments.clone() })
}

/// A quote of `text` from row `ix`, as `> ` lines.
pub fn citation_of(session: &str, rows: &Rows, ix: usize, text: &str) -> Citation {
    let markdown = text.split('\n').map(|line| if line.is_empty() { ">".into() } else { format!("> {line}") }).collect::<Vec<_>>().join("\n");
    Citation { session: session.into(), row: rows[ix].id, turns: turns_through(rows, ix), text: text.into(), markdown }
}

/// The size cut from the longest string in `value`, as "12.3 MB", or None when nothing was cut. The host cuts a long
/// string in a record to fit, ending it in `…[truncated 12.3 MB]`.
pub fn truncation(value: &Value) -> Option<String> {
    fn find(value: &Value, depth: usize) -> Option<String> {
        match value {
            Value::String(text) => {
                let size = text.strip_suffix(" MB]")?.rsplit_once("…[truncated ")?.1;
                let (whole, part) = size.split_once('.').unwrap_or((size, "0"));
                [whole, part].iter().all(|digits| !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())).then(|| format!("{size} MB"))
            }
            Value::Array(items) if depth <= 8 => items.iter().find_map(|item| find(item, depth + 1)),
            Value::Object(fields) if depth <= 8 => fields.values().find_map(|item| find(item, depth + 1)),
            _ => None,
        }
    }
    find(value, 0)
}

/// Markdown split at blank lines outside code fences and `<details>` sections. A blank line inside a list, or before an
/// indented line, keeps the blocks around it together, so a loose list stays one list.
pub fn split_blocks(text: &str) -> Vec<String> {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut blocks = Vec::new();
    let mut current: Vec<&str> = Vec::new();
    let mut fence: Option<&str> = None;
    let mut details = 0usize;
    for (ix, line) in lines.iter().enumerate() {
        if let Some(marker) = fence_marker(line)
            && fence.is_none_or(|fence| marker.as_bytes()[0] == fence.as_bytes()[0] && marker.len() >= fence.len())
        {
            fence = if fence.is_none() { Some(marker) } else { None };
        }
        if fence.is_none() {
            let lower = line.trim().to_ascii_lowercase();
            let indent = line.len() - line.trim_start().len();
            if indent < 4 && lower.strip_prefix("<details").is_some_and(|rest| rest.starts_with(|char: char| char == '>' || char.is_whitespace())) {
                details += 1;
            }
            if lower.ends_with("</details>") {
                details = details.saturating_sub(1);
            }
        }
        let splits = fence.is_none()
            && details == 0
            && line.trim().is_empty()
            && !current.is_empty()
            && lines.get(ix + 1).is_some_and(|next| !next.trim().is_empty() && !next.starts_with(char::is_whitespace) && !(is_list_item(current[0]) && is_list_item(next)));
        if splits {
            blocks.push(std::mem::take(&mut current).join("\n"));
        } else {
            current.push(line);
        }
    }
    blocks.push(current.join("\n"));
    blocks
}

/// The fence a line opens or closes a code block with.
fn fence_marker(line: &str) -> Option<&str> {
    let body = line.trim_start();
    let marker = body.chars().next().filter(|char| line.len() - body.len() < 4 && "`~".contains(*char))?;
    let length = body.len() - body.trim_start_matches(marker).len();
    (length >= 3).then(|| &body[..length])
}

fn is_list_item(line: &str) -> bool {
    let body = line.trim_start();
    let digits = body.len() - body.trim_start_matches(|char: char| char.is_ascii_digit()).len();
    let rest = if digits > 0 { body[digits..].strip_prefix(['.', ')']) } else { body.strip_prefix(['-', '*', '+']) };
    rest.is_some_and(|rest| rest.starts_with(char::is_whitespace))
}

/// Where the feedback cards of a thread show (T3 Code draws each as a row of its turn, which a fold never hides), by
/// their place in `turns`: after the last shown row of the turn a card names, the seq of the record that began that turn,
/// its prompt or an unprompted `turn_start`. A card whose turn the thread no longer shows, after a rewind or a replay,
/// goes last.
pub fn feedback_places(rows: &Rows, shown: &Shown, turns: &[u64]) -> (BTreeMap<usize, Vec<usize>>, Vec<usize>) {
    let (mut after, mut end) = (BTreeMap::<usize, Vec<usize>>::new(), Vec::new());
    if turns.is_empty() {
        return (after, end);
    }
    let mut current = None;
    let mut turn_of: Vec<Option<u64>> = rows
        .iter()
        .map(|row| {
            match &row.body {
                Body::User { seq, .. } if row.is_current() => current = *seq,
                Body::Footer(footer) if footer.turn.is_some() && footer.ended.is_some() => current = footer.turn,
                _ => {}
            }
            current
        })
        .collect();
    // A running turn no prompt began: its rows run from where it started, up to a prompt sent meanwhile.
    if let Some(footer) = rows.last().and_then(|row| row.open_footer()).filter(|footer| footer.turn.is_some()) {
        for ix in (footer.start..rows.len()).take_while(|ix| !rows[*ix].is_user()) {
            turn_of[ix] = footer.turn;
        }
    }
    let last_shown: HashMap<u64, usize> = shown.source.iter().enumerate().filter_map(|(ix, source)| Some((turn_of[*source]?, ix))).collect();
    for (card, turn) in turns.iter().enumerate() {
        match last_shown.get(turn) {
            Some(ix) => after.entry(*ix).or_default().push(card),
            None => end.push(card),
        }
    }
    (after, end)
}

#[cfg(test)]
#[path = "shown_tests.rs"]
mod tests;
