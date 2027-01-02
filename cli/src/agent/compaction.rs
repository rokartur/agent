use super::*;

pub(super) const SUMMARY_SYSTEM: &str =
    "You are a context summarization assistant. Your task is to read a conversation between a user and an AI assistant, then produce a structured summary following the exact format specified.

Do NOT continue the conversation. Do NOT respond to any questions in the conversation. ONLY output the structured summary.";

pub(super) const SUMMARY_PROMPT: &str = "The messages above are a conversation to summarize. Create a structured context checkpoint summary that another LLM will use to continue the work.

Use this EXACT format:

## Goal
[What is the user trying to accomplish? Can be multiple items if the session covers different tasks.]

## Constraints & Preferences
- [Any constraints, preferences, or requirements mentioned by user]
- [Or \"(none)\" if none were mentioned]

## Progress
### Done
- [x] [Completed tasks/changes]

### In Progress
- [ ] [Current work]

### Blocked
- [Issues preventing progress, if any]

## Key Decisions
- **[Decision]**: [Brief rationale]

## Next Steps
1. [Ordered list of what should happen next]

## Critical Context
- [Any data, examples, or references needed to continue]
- [Or \"(none)\" if not applicable]

Keep each section concise. Preserve exact file paths, function names, and error messages.";

pub(super) const SUMMARY_PREFIX: &str = "The conversation history before this point was compacted into the following summary:\n\n<summary>\n";
pub(super) const SUMMARY_SUFFIX: &str = "\n</summary>";
const TOOL_RESULT_SUMMARY_CHARS: usize = 2000;
const COMPACT_MAX_TOKENS: u64 = 128_000;
/// As in Claude Code; past it the prompt cache is cold on either `cache_ttl`.
const IDLE_COMPACT_AFTER: Duration = Duration::from_secs(60 * 60);
/// Below this a cold re-read costs little, and a summary would drop detail for nothing.
const COLD_CONTEXT_TOKENS: u64 = 100_000;
/// opencode's head start; a summary takes 15 to 90 s, and a busy turn adds a few thousand tokens every few seconds.
const PRECOMPUTE_AHEAD: u64 = 60_000;

/// A summary of `messages[..cut]` that a background thread writes before compaction is due.
pub(super) struct Precompute {
    cut: usize,
    /// `last_context_tokens` when it started.
    context_tokens: u64,
    stop: Arc<AtomicBool>,
    reply: JoinHandle<Result<api::Reply, String>>,
}

impl Agent {
    /// Moves the cut of cleared tool results when `condense::advance` lets it, and returns the edit that clears through it.
    pub(super) fn advance_clearing(&mut self, messages: &[Value]) -> Option<Value> {
        if !self.condense {
            return None;
        }
        let clearable = condense::clearable(messages);
        let cache_cold = self.cache_cold();
        // A move drops the thinking after it (`drop_block`), so it waits while a tool call's reasoning is still in use.
        let call_open = messages.last().is_some_and(|last| last["content"].as_array().is_some_and(|blocks| blocks.iter().any(|block| block["type"] == "tool_result")));
        self.cleared_through = condense::advance(self.cleared_through.as_deref(), &clearable, cache_cold && !call_open);
        condense::edits(self.cleared_through.as_deref(), &clearable)
    }

    fn cache_cold(&self) -> bool {
        let ttl = Duration::from_secs(if self.cache_ttl == "1h" { 3600 } else { 300 });
        self.last_reply_at.is_none_or(|at| at.elapsed() >= ttl)
    }

    /// Compacts a large session idle past `IDLE_COMPACT_AFTER`, once per reply, so the next prompt re-reads a summary
    /// instead of the whole history.
    pub fn compact_idle(&mut self) -> Result<Option<String>, String> {
        let Some(at) = self.last_reply_at.filter(|at| at.elapsed() >= IDLE_COMPACT_AFTER) else { return Ok(None) };
        if !self.auto_compact || self.idle_compacted_for == Some(at) || self.last_context_tokens < COLD_CONTEXT_TOKENS {
            return Ok(None);
        }
        self.idle_compacted_for = Some(at);
        self.compact(None)
    }

    /// Compacts a large session whose prompt cache is cold, a resumed one too, for a conversation that never ends. From
    /// `COLD_CONTEXT_TOKENS` on a summary and a request with it cost less than one that re-reads everything.
    pub fn compact_cold(&mut self) -> Result<Option<String>, String> {
        if !self.auto_compact || !self.cache_cold() || self.last_context_tokens < COLD_CONTEXT_TOKENS {
            return Ok(None);
        }
        self.compact(None)
    }

    /// Warns when a resumed session's next prompt re-reads a large history the prompt cache no longer holds.
    pub fn cold_resume_notice(&self) -> Option<String> {
        if !self.cache_cold() || self.last_context_tokens < COLD_CONTEXT_TOKENS {
            return None;
        }
        let tokens = self.last_context_tokens / 1000;
        Some(format!("The prompt cache of this session expired: the next prompt re-reads about {tokens}k tokens at full price. /compact first to send a summary instead."))
    }

    /// Summarizes everything before a recent assistant message and keeps the rest verbatim, like pi.
    /// Returns None when there is nothing old enough to summarize.
    pub fn compact(&mut self, focus: Option<&str>) -> Result<Option<String>, String> {
        let cfg = self.hook_config();
        if cfg.has_active("PreCompact") {
            let payload = json!({
                "session_id": self.session.id,
                "trigger": if focus.is_some() { "manual" } else { "auto" },
                "custom_instructions": focus.unwrap_or_default(),
            });
            let outcome = cfg.run("PreCompact", None, &payload, &self.cwd);
            if let Some(reason) = outcome.blocked {
                return Err(reason);
            }
        }
        let (summary, cut) = match self.take_precomputed(focus) {
            Some(precomputed) => precomputed,
            None => {
                let view = self.compacted();
                let Some(first_kept) = cut_point(&view, self.keep_recent_tokens) else {
                    return Ok(None);
                };
                (self.summarize(&view[..first_kept], focus)?, message_index(&self.history.compactions, first_kept))
            }
        };
        self.record(json!({"type": "compaction", "summary": summary, "cut": cut}))?;
        // The summary replaces the messages that carried them, so a later read loads them again.
        self.nested_instructions.clear();
        self.last_context_tokens = 0;
        // Turns after a thread the API could not store go without one; the shorter conversation gets another try.
        self.message_thread = api::MessageThread::default();
        Ok(Some(summary))
    }

    /// Starts the summary on a background thread once the context is within `precompute_ahead` of the limit, so
    /// `compact` finds it written when the limit comes.
    pub(super) fn start_precompute(&mut self) {
        let limit = self.context_window.saturating_sub(self.reserve_tokens);
        if !self.auto_compact || !self.precompute_compaction || self.precompute.is_some() || self.last_context_tokens <= limit - precompute_ahead(limit) {
            return;
        }
        let view = self.compacted();
        let Some(first_kept) = cut_point(&view, self.keep_recent_tokens) else { return };
        let request = self.summary_request(&view[..first_kept], None);
        let (client, session, stop) = (self.client.clone(), self.session.clone(), Arc::new(AtomicBool::new(false)));
        let stopped = stop.clone();
        let reply = std::thread::spawn(move || send_summary(&client, &session, &request, &stopped));
        self.precompute = Some(Precompute { cut: message_index(&self.history.compactions, first_kept), context_tokens: self.last_context_tokens, stop, reply });
    }

    /// Ends the background summary: a rewind or another session leaves it describing messages that are gone.
    pub(super) fn stop_precompute(&mut self) {
        let Some(precompute) = self.precompute.take() else { return };
        precompute.stop.store(true, Ordering::Relaxed);
        // One already written was paid for. One stopped mid-request is counted in the session file only.
        if precompute.reply.is_finished()
            && let Ok(Ok(reply)) = precompute.reply.join()
        {
            self.usage.add(reply.usage);
        }
    }

    /// The background summary and its cut, after waiting for one still being written. None leaves `compact` to
    /// summarize now: none was started, it failed, or it is not the summary this compaction needs.
    fn take_precomputed(&mut self, focus: Option<&str>) -> Option<(String, usize)> {
        let started_at = self.precompute.as_ref()?.context_tokens;
        let limit = self.context_window.saturating_sub(self.reserve_tokens);
        // The context passes twice the head start only once a larger window or smaller reserve is set; that tail would leave it nearly full.
        if focus.is_some() || self.last_context_tokens > started_at + 2 * precompute_ahead(limit) {
            self.stop_precompute();
            return None;
        }
        let Precompute { cut, stop, reply, .. } = self.precompute.take()?;
        while !reply.is_finished() {
            // Esc ends the wait, as it ends a summary requested now.
            if self.abort.load(Ordering::Relaxed) {
                stop.store(true, Ordering::Relaxed);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let summary = self.read_summary(reply.join().ok()?.ok()?).ok()?;
        Some((summary, cut))
    }

    /// /handoff: summarizes the whole conversation into the first prompt of a fresh session; `goal` names its next task.
    pub fn handoff_prompt(&mut self, goal: Option<&str>) -> Result<String, String> {
        let view = self.compacted();
        if view.is_empty() {
            return Err("Nothing to hand off yet.".into());
        }
        let summary = self.summarize(&view, goal)?;
        Ok(handoff_prompt(&summary, self.session.path.as_deref(), goal))
    }

    pub(super) fn summarize(&mut self, messages: &[Value], focus: Option<&str>) -> Result<String, String> {
        let request = self.summary_request(messages, focus);
        let reply = send_summary(&self.client, &self.session, &request, &self.abort)?;
        self.read_summary(reply)
    }

    fn summary_request(&self, messages: &[Value], focus: Option<&str>) -> Value {
        let prompt = compaction_prompt(&serialize(messages), focus);
        // The cheap model summarizes only when the conversation fits its window, so a 1M-context session keeps the main model.
        let catalog = self.client.catalog();
        let cheap = catalog.iter().find(|model| model.id == self.cheap_model && model.context_window >= self.context_window);
        let (model, output_limit) = cheap.map_or((self.model.clone(), u64::MAX), |model| (model.id.clone(), model.max_tokens));
        let max_tokens = (self.reserve_tokens.saturating_mul(4) / 5).min(COMPACT_MAX_TOKENS).min(output_limit);
        api::plain_request(&model, SUMMARY_SYSTEM, &prompt, max_tokens)
    }

    fn read_summary(&mut self, reply: api::Reply) -> Result<String, String> {
        self.usage.add(reply.usage);
        if reply.stop_reason == "aborted" {
            return Err(ABORTED.into());
        }
        if reply.stop_reason != "end_turn" {
            return Err(format!("Summary stopped with {}.", reply.stop_reason));
        }
        let summary = text_of(&reply.message);
        if summary.trim().is_empty() {
            return Err("The summary came back empty.".into());
        }
        Ok(summary)
    }

    /// The messages with everything before the latest compaction replaced by its summary.
    pub(super) fn compacted(&self) -> Vec<Value> {
        compacted(&self.history.messages, &self.history.compactions, self.session.path.as_deref())
    }
}

/// Sends a summary request and saves its usage to `session`, on the precompute thread too.
fn send_summary(client: &Client, session: &Session, request: &Value, abort: &AtomicBool) -> Result<api::Reply, String> {
    let reply = client.send_quiet(request, abort)?;
    session.append(&usage::reply_entry(&reply, now_ms()))?;
    Ok(reply)
}

/// Tokens before the compaction limit at which the background summary starts: an eighth of the limit at most, so
/// the tail kept after the swap leaves a 200k window well below the next start.
fn precompute_ahead(limit: u64) -> u64 {
    (limit / 8).min(PRECOMPUTE_AHEAD)
}

/// Index of the assistant message where the kept tail starts: the latest one with at least `keep_tokens` after it, else the latest assistant message.
pub(super) fn cut_point(messages: &[Value], keep_tokens: u64) -> Option<usize> {
    let mut kept_chars = 0;
    let mut latest_assistant = None;
    for index in (1..messages.len()).rev() {
        kept_chars += messages[index].to_string().len() as u64;
        if messages[index]["role"] != "assistant" {
            continue;
        }
        latest_assistant.get_or_insert(index);
        if kept_chars / context::BYTES_PER_TOKEN >= keep_tokens {
            return Some(index);
        }
    }
    latest_assistant
}

pub(super) fn compaction_prompt(conversation: &str, focus: Option<&str>) -> String {
    let prompt = format!("<conversation>\n{conversation}\n</conversation>\n\n{SUMMARY_PROMPT}");
    match focus {
        Some(focus) => format!("{prompt}\n\n<focus>\n{focus}\n</focus>\nGive extra detail to what the focus names."),
        None => prompt,
    }
}

/// `transcript` is the handed-off session's file.
pub(super) fn handoff_prompt(summary: &str, transcript: Option<&Path>, goal: Option<&str>) -> String {
    let mut prompt = format!("This session continues an earlier one, handed off with this summary:\n\n<summary>\n{summary}\n</summary>");
    if let Some(path) = transcript {
        prompt.push_str(&format!("\n\nThe full earlier conversation is in {}, one JSON entry per line. Search it with rg when the summary lacks a detail you need.", path.display()));
    }
    prompt.push_str(&match goal {
        Some(goal) => format!("\n\nNext: {goal}"),
        None => "\n\nContinue with the next steps.".into(),
    });
    prompt
}

/// `transcript` is the session file, which keeps every message the summary replaces.
pub(super) fn compacted(messages: &[Value], compactions: &[Compaction], transcript: Option<&Path>) -> Vec<Value> {
    let Some(compaction) = compactions.last() else { return messages.to_vec() };
    let mut text = format!("{SUMMARY_PREFIX}{}{SUMMARY_SUFFIX}", compaction.summary);
    if let Some(path) = transcript {
        text.push_str(&format!("\n\nThe full conversation before this summary is in {}, one JSON entry per line. Search it with rg when the summary lacks a detail you need.", path.display()));
    }
    let mut kept = vec![json!({"role": "user", "content": [{"type": "text", "text": text}]})];
    kept.extend_from_slice(&messages[compaction.cut..]);
    kept
}

/// pi's serializeConversation: plain text, so the summarizer does not continue the conversation.
pub(super) fn serialize(messages: &[Value]) -> String {
    let mut parts = Vec::new();
    for message in messages {
        let blocks = message["content"].as_array().into_iter().flatten();
        if message["role"] == "assistant" {
            let text = text_of(message);
            if !text.is_empty() {
                parts.push(format!("[Assistant]: {text}"));
            }
            let calls: Vec<String> = blocks.filter(|b| b["type"] == "tool_use").map(|b| format!("{}({})", b["name"].as_str().unwrap_or_default(), call_args(&b["input"]))).collect();
            if !calls.is_empty() {
                parts.push(format!("[Assistant tool calls]: {}", calls.join("; ")));
            }
            continue;
        }
        for block in blocks {
            match block["type"].as_str() {
                Some("text") => parts.push(format!("[User]: {}", block["text"].as_str().unwrap_or_default())),
                Some("tool_result") => {
                    // An answer with attachments, or a tool that returned an image, is a list of blocks.
                    let texts = block["content"].as_array().into_iter().flatten().filter_map(|part| part["text"].as_str());
                    let text = block["content"].as_str().map_or_else(|| texts.collect::<Vec<_>>().join("\n"), String::from);
                    parts.push(format!("[Tool result]: {}", truncate_chars(&text, TOOL_RESULT_SUMMARY_CHARS)));
                }
                _ => {}
            }
        }
    }
    parts.join("\n\n")
}

fn call_args(input: &Value) -> String {
    let fields = input.as_object().into_iter().flatten();
    fields.map(|(key, value)| format!("{key}={value}")).collect::<Vec<_>>().join(", ")
}

fn truncate_chars(text: &str, max: usize) -> String {
    let total = text.chars().count();
    if total <= max {
        return text.to_string();
    }
    let kept: String = text.chars().take(max).collect();
    format!("{kept}\n\n[... {} more characters truncated]", total - max)
}
