//! A portable prompt keeps its own blocks intact. Only the historical prefix can shrink.
use super::*;

const UNKNOWN_WINDOW: usize = 128_000;
pub(super) const TOO_LARGE: &str = "This message and its attachments exceed the model's context window. Shorten the message, remove an attachment, or choose a model with a larger context window.";

pub(super) fn capacity(blocks: &[Value], reported: u64, cap: usize) -> Result<usize, String> {
    let size = if reported == 0 { UNKNOWN_WINDOW } else { reported as usize };
    // T3 handoffBudget: the byte estimate only reduces history. It cannot prove a text
    // prompt is too large for a tokenizer, in particular when the window is unknown.
    let mut attachments = 0usize;
    let mut text = 0usize;
    for block in blocks {
        match block["type"].as_str() {
            Some("text") => text = text.saturating_add(block["text"].to_string().len()),
            Some("image") => attachments = attachments.saturating_add(8192),
            _ => attachments = attachments.saturating_add(4096),
        }
    }
    if reported != 0 && attachments >= size && text != 0 {
        return Err(TOO_LARGE.into());
    }
    let reserve = if reported == 0 { 16_000.max(size.div_ceil(4)) } else { 16_000 }.min(size.div_ceil(2));
    Ok(cap.saturating_mul(4).min(64_000).min(size.saturating_sub(attachments).saturating_sub(text).saturating_sub(reserve)))
}

pub(super) fn overflow(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    [
        "context_length_exceeded",
        "contextwindowexceeded",
        "context window exceeded",
        "exceeds the model's context window",
        "context length exceeded",
        "maximum context length",
        "exceeds the context window",
        "prompt is too long",
        "prompt too long",
        "input exceeds the context window",
        "context_window_exceeded",
    ]
    .iter()
    .any(|marker| lower.contains(marker))
}

pub(super) fn retryable(agent: &Agent) -> bool {
    match agent {
        Agent::Acp(acp) => acp.can_retry_prompt(),
        Agent::Codex(codex) => codex.can_retry_prompt(),
        _ => false,
    }
}

/// Read the saved prefix only when needed. The failed attempt's User record must not appear twice.
pub(super) fn prefix(app: &AppHandle, id: &str, before: u64, budget: usize) -> Result<String, String> {
    if budget == 0 {
        return Ok(String::new());
    }
    let path = app.state::<Mutex<Store>>().lock().unwrap().session_log(id);
    let records = event::retire(store::try_read_records(&path)?);
    Ok(event::portable_history(id, event::since_fresh(&records).iter().filter(|row| row.seq < before).map(|row| &row.event), budget))
}

pub(super) fn prepend(blocks: &mut Vec<Value>, history: String) {
    if !history.is_empty() {
        blocks.insert(0, json!({"type":"text","text":history,"_meta":{"adeContext":true}}));
    }
}

/// Only a provider rejection before output is eligible. A tool call or cancellation can never be replayed.
pub(super) async fn retry(
    live: &Arc<Live>,
    meta: &SessionMeta,
    launch: &Launch,
    mut blocks: Vec<Value>,
    history: String,
    stopped: async_channel::Receiver<()>,
) -> Result<(String, Option<event::Tokens>), String> {
    let (version, prior) = {
        let state = live.state.lock().unwrap();
        (state.config_version, state.options.clone())
    };
    let mut fresh = meta.clone();
    fresh.agent_session.clear();
    live.agent.lock().unwrap().take();
    let _ = live.events.send(Event::Notice { text: "Context window full. Continuing in a fresh session with recent history.".into() }).await;
    let next = agent(live, &fresh, launch).await?;
    let session = live.clone();
    let options = tauri::async_runtime::spawn_blocking(move || {
        let state = session.state.lock().unwrap();
        let (state, timeout) = session.config_ready.wait_timeout_while(state, Duration::from_secs(5), |s| s.config_version == version).unwrap();
        if timeout.timed_out() {
            return Err("The new session did not confirm its settings. Review the model before resending.".to_string());
        }
        state.check_mode()?;
        Ok(state.options.clone())
    })
    .await
    .map_err(|error| error.to_string())??;
    for option in prior.iter().filter(|o| matches!(o.category.as_str(), "model" | "mode" | "thought_level") && !o.current.is_empty()) {
        let same = options.iter().find(|o| o.id == option.id && o.category == option.category);
        if same.is_some_and(|o| o.current == option.current) {
            continue;
        }
        let Some(shown) = same.filter(|o| o.category != "mode" && o.choices.iter().any(|c| c.value == option.current)) else {
            return Err("The new session has different settings. Review the model and permissions before resending.".into());
        };
        let choices = next.set_option(shown, &option.current).await?;
        if !choices.is_empty() {
            let _ = live.events.send(Event::Config { options: choices }).await;
        }
    }
    if stopped.try_recv().is_ok() || live.events.is_closed() {
        return Ok(("cancelled".into(), None));
    }
    prepend(&mut blocks, history);
    prompt_until_stopped(&next, blocks, stopped).await.map_err(|error| if overflow(&error) { TOO_LARGE.into() } else { error })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_yields_to_the_request_and_its_attachments() {
        let prompt = vec![json!({"type":"text","text":"ł".repeat(1024)}), json!({"type":"image"}), json!({"type":"resource"})];
        assert_eq!(capacity(&prompt, 0, 64_000), Ok(64_000));
        assert_eq!(capacity(&prompt, 20_000, 16_000), Ok(0));
        assert_eq!(capacity(&prompt, 12_000, 16_000), Err(TOO_LARGE.into()));
        let long = vec![json!({"type":"text","text":"ł".repeat(90_000)})];
        assert_eq!(capacity(&long, 0, 16_000), Ok(0));
        assert_eq!(capacity(&long, 64_000, 16_000), Ok(0));
        assert_eq!(capacity(&[], 0, 1024), Ok(4096));
        assert_eq!(capacity(&[], 0, 16_000), Ok(64_000));
        assert_eq!(capacity(&[], 0, 64_000), Ok(64_000));
        assert!(overflow("400 context_length_exceeded"));
        assert!(!overflow("quota exceeded"));
    }
}
