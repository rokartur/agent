//! Grok on a SuperGrok or X Premium+ subscription: the Grok CLI's device login at auth.x.ai, xAI's Responses API,
//! its model list and the subscription's credits.
use std::sync::atomic::AtomicBool;

use serde_json::{Value, json};

use super::accounts::{Usage, Window, iso_ms};
use super::device::{self, Device};
use super::models::Model;
use super::oauth::{self, Tokens, expires_at};

pub const PROVIDER: &str = "xai-grok";
/// The Grok CLI's client, which oh-my-pi and hermes-agent sign in with.
const CLIENT_ID: &str = "b1a00492-073a-47ea-816f-4c329264a828";
const SCOPES: &str = "openid profile email offline_access grok-cli:access api:access";
const DEVICE_CODE_URL: &str = "https://auth.x.ai/oauth2/device/code";
const TOKEN_URL: &str = "https://auth.x.ai/oauth2/token";
pub const API_BASE: &str = "https://api.x.ai/v1";
pub const BILLING_BASE: &str = "https://cli-chat-proxy.grok.com/v1";
/// For a model the list gives no `context_length`; current Grok models take 256k to 2M tokens.
pub(super) const CONTEXT_WINDOW: u64 = 256_000;
pub(super) const MAX_TOKENS: u64 = 64_000;
/// Speech, transcription and image models, which do not chat.
pub(super) const NOT_CHAT: [&str; 4] = ["grok-imagine", "grok-stt", "grok-voice", "grok-tts"];

pub fn start() -> Result<Device, String> {
    device::start(PROVIDER, DEVICE_CODE_URL, &oauth::form(&[("client_id", CLIENT_ID), ("scope", SCOPES)]))
}

pub fn finish(device: &Device, abort: &AtomicBool) -> Result<Tokens, String> {
    tokens(device::finish(device, TOKEN_URL, CLIENT_ID, abort)?, "")
}

pub fn refresh(refresh: &str) -> Result<Tokens, String> {
    let body = oauth::form(&[("grant_type", "refresh_token"), ("refresh_token", refresh), ("client_id", CLIENT_ID)]);
    tokens(oauth::post(TOKEN_URL, "application/x-www-form-urlencoded", &body)?, refresh)
}

/// A refresh answer may leave out the refresh token, which then stays `previous`.
fn tokens(data: Value, previous: &str) -> Result<Tokens, String> {
    let (Some(access), Some(expires_in)) = (data["access_token"].as_str(), data["expires_in"].as_u64()) else {
        return Err("The token response is missing fields.".into());
    };
    let refresh = data["refresh_token"].as_str().unwrap_or(previous);
    if refresh.is_empty() {
        return Err("The token response has no refresh token.".into());
    }
    Ok(Tokens { access: access.into(), refresh: refresh.into(), expires: expires_at(expires_in), account_id: None })
}

/// The Codex Responses body without its OpenAI-only fields: xAI rejects a reasoning summary, and takes the cache key
/// as the `x-grok-conv-id` header. Reasoning a ChatGPT turn encrypted is OpenAI's to read.
pub fn request(anthropic: &Value, cache_key: &str) -> Value {
    let mut body = super::codex::request(anthropic, cache_key, &[], false);
    body["input"].as_array_mut().expect("input is an array").retain(|item| item["type"] != "reasoning");
    let id = body["model"].as_str().unwrap_or_default();
    body["model"] = json!(id.strip_prefix("xai-grok/").unwrap_or(id));
    let fields = body.as_object_mut().expect("a request is an object");
    for field in ["text", "service_tier", "prompt_cache_key", "reasoning", "include"] {
        fields.remove(field);
    }
    // Grok reasons on its own; the effort dial goes only to models that take it, see the retry in `send`.
    let effort = match anthropic["output_config"]["effort"].as_str() {
        Some("xhigh" | "max") => Some("high"),
        effort => effort,
    };
    if let Some(effort) = effort {
        body["reasoning"] = json!({"effort": effort});
    }
    body
}

/// `GET /v1/models` as `xai-grok/<id>`, the chat models only.
pub fn parse_models(body: &Value) -> Vec<Model> {
    let mut models = Vec::new();
    for m in body["data"].as_array().into_iter().flatten() {
        let Some(id) = m["id"].as_str() else { continue };
        if NOT_CHAT.iter().any(|prefix| id.starts_with(prefix)) {
            continue;
        }
        let context_window = m["context_length"].as_u64().or(m["context_window"].as_u64()).unwrap_or(CONTEXT_WINDOW);
        models.push(Model {
            provider: PROVIDER.into(),
            id: format!("{PROVIDER}/{id}"),
            name: id.into(),
            context_window,
            max_tokens: MAX_TOKENS,
            accounts: Vec::new(),
            price: None,
            async_tools: false,
            default_effort: None,
            efforts: Vec::new(),
        });
    }
    models
}

/// The Grok CLI's billing endpoint: weekly credits in percent, or on unified billing a monthly `used` of `monthlyLimit`.
pub fn usage(tokens: &Tokens, base: &str) -> Result<Usage, String> {
    let request = super::models_agent()
        .get(format!("{base}/billing?format=credits"))
        .header("authorization", format!("Bearer {}", tokens.access))
        .header("accept", "application/json")
        // The Grok CLI sends it; without it the proxy bills under another product.
        .header("x-xai-token-auth", "xai-grok-cli");
    let mut response = request.call().map_err(|e| format!("Usage request failed: {e}."))?;
    let status = response.status().as_u16();
    let text = response.body_mut().read_to_string().map_err(|e| e.to_string())?;
    if status != 200 {
        return Err(format!("Usage request failed ({status})."));
    }
    let data: Value = serde_json::from_str(&text).map_err(|e| format!("Usage response is not JSON: {e}."))?;
    parse_usage(&data).ok_or("The usage response has no windows.".into())
}

fn parse_usage(data: &Value) -> Option<Usage> {
    let data = &data["config"];
    let (title, used, resets_at) = if let Some(end) = data["currentPeriod"]["end"].as_str() {
        // A new week leaves the percent out until something is used.
        ("Current week", data["creditUsagePercent"].as_f64().unwrap_or(0.0), iso_ms(end))
    } else {
        let limit = data["monthlyLimit"]["val"].as_f64().filter(|limit| *limit > 0.0)?;
        let used = data["used"]["val"].as_f64()?;
        ("Current month", (used / limit * 100.0).min(100.0), data["billingPeriodEnd"].as_str().and_then(iso_ms))
    };
    Some(Usage { five_hour: None, seven_day: used, resets_at, windows: vec![Window { title: title.into(), used, resets_at }], accounts: 1 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_request_keeps_the_responses_input_and_sends_effort_only_when_asked() {
        let anthropic = json!({"model": "xai-grok/grok-4.6", "system": [{"type": "text", "text": "Be brief."}], "messages": [{"role": "user", "content": "hi"}], "speed": "fast"});
        let body = request(&anthropic, "key");
        assert_eq!(body["model"], "grok-4.6");
        assert_eq!(body["instructions"], "Be brief.");
        assert_eq!(body["input"], json!([{"role": "user", "content": [{"type": "input_text", "text": "hi"}]}]));
        for field in ["reasoning", "text", "service_tier", "prompt_cache_key", "include"] {
            assert!(body.get(field).is_none(), "{field} in {body}");
        }
        let chatgpt_turn = json!({"role": "assistant", "content": [{"type": "thinking", "thinking": "", "signature": r#"openai-reasoning:{"type":"reasoning"}"#}]});
        assert_eq!(request(&json!({"model": "m", "messages": [chatgpt_turn]}), "k")["input"], json!([]));
        let effort = |effort: &str| request(&json!({"model": "m", "messages": [], "output_config": {"effort": effort}}), "k")["reasoning"].clone();
        assert_eq!(effort("low"), json!({"effort": "low"}));
        assert_eq!(effort("max"), json!({"effort": "high"}));
    }

    #[test]
    fn the_model_list_drops_models_that_do_not_chat() {
        let body = json!({"data": [{"id": "grok-4.6"}, {"id": "grok-imagine-image"}, {"id": "grok-tts"}, {"id": "grok-build", "context_length": 512000}]});
        let listed = parse_models(&body);
        assert_eq!(listed.iter().map(|m| (m.id.as_str(), m.context_window)).collect::<Vec<_>>(), [("xai-grok/grok-4.6", CONTEXT_WINDOW), ("xai-grok/grok-build", 512000)]);
    }

    #[test]
    fn usage_reads_weekly_credits_or_the_monthly_quota() {
        let weekly = parse_usage(&json!({"config": {"currentPeriod": {"start": "2026-12-07T00:00:00Z", "end": "2026-12-14T00:00:00Z", "type": "WEEKLY"}, "creditUsagePercent": 42.5}})).unwrap();
        assert_eq!((weekly.seven_day, &*weekly.windows[0].title), (42.5, "Current week"));
        assert_eq!(weekly.resets_at, iso_ms("2026-12-14T00:00:00Z"));
        // What a unified-billing X Premium account answered on 2026-12-11.
        let fresh = parse_usage(
            &json!({"config": {"currentPeriod": {"type": "USAGE_PERIOD_TYPE_WEEKLY", "start": "2026-12-11T09:48:40.151+00:00", "end": "2026-12-18T09:48:40.151+00:00"}, "isUnifiedBillingUser": true}}),
        )
        .unwrap();
        assert_eq!((fresh.seven_day, fresh.resets_at.is_some()), (0.0, true));
        let monthly = parse_usage(&json!({"config": {"billingPeriodEnd": "2027-01-01T00:00:00Z", "monthlyLimit": {"val": 200}, "used": {"val": 50}}})).unwrap();
        assert_eq!((monthly.seven_day, &*monthly.windows[0].title), (25.0, "Current month"));
        assert_eq!(parse_usage(&json!({"config": {"monthlyLimit": {"val": 0}, "used": {"val": 0}}})), None);
    }

    #[test]
    fn a_refresh_without_a_new_refresh_token_keeps_the_old_one() {
        let refreshed = tokens(json!({"access_token": "a2", "expires_in": 3600}), "r1").unwrap();
        assert_eq!((refreshed.access.as_str(), refreshed.refresh.as_str()), ("a2", "r1"));
        assert!(tokens(json!({"access_token": "a", "expires_in": 3600}), "").is_err());
    }
}
