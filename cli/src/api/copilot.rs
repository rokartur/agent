//! GitHub Copilot: device-flow login, the short-lived Copilot token, its model list and request headers.
use std::sync::atomic::AtomicBool;

use serde_json::Value;

use super::device::{self, Device};
use super::models::Model;
use super::oauth::{self, Tokens};

pub const PROVIDER: &str = "github-copilot";
/// The VS Code Copilot Chat app, the client id pi and opencode sign in with.
const CLIENT_ID: &str = "Iv1.b507a08c87ecfe98";
const DEFAULT_BASE: &str = "https://api.individual.githubcopilot.com";
/// Copilot only serves editors it knows.
pub const HEADERS: [(&str, &str); 5] = [
    ("user-agent", "GitHubCopilotChat/0.35.0"),
    ("editor-version", "vscode/1.107.0"),
    ("editor-plugin-version", "copilot-chat/0.35.0"),
    ("copilot-integration-id", "vscode-chat"),
    ("x-github-api-version", "2026-06-01"),
];

/// The `<company>.ghe.com` in what the user typed. A self-hosted GitHub server has no Copilot, and the account's tokens go
/// to this host, so nothing else passes.
pub fn enterprise_host(typed: &str) -> Option<String> {
    let host = typed.trim().to_ascii_lowercase();
    let host = host.strip_prefix("https://").unwrap_or(&host).trim_end_matches('/');
    let company = host.strip_suffix(".ghe.com")?;
    let named = !company.is_empty() && !company.starts_with('-') && !company.ends_with('-');
    (named && company.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')).then(|| host.into())
}

/// Signs in at github.com, or at the `enterprise` host.
pub fn start(enterprise: Option<&str>) -> Result<Device, String> {
    let host = enterprise.unwrap_or("github.com");
    device::start(PROVIDER, &format!("https://{host}/login/device/code"), &oauth::form(&[("client_id", CLIENT_ID), ("scope", "read:user")]))
}

/// Polls until the user approves the device, then trades the GitHub token for a Copilot one.
pub fn finish(device: &Device, enterprise: Option<&str>, abort: &AtomicBool) -> Result<Tokens, String> {
    let host = enterprise.unwrap_or("github.com");
    let data = device::finish(device, &format!("https://{host}/login/oauth/access_token"), CLIENT_ID, abort)?;
    refresh(data["access_token"].as_str().expect("device::finish returns a token"), enterprise)
}

/// A Copilot token for the GitHub token kept as `refresh`; it lasts about 30 minutes.
pub fn refresh(github_token: &str, enterprise: Option<&str>) -> Result<Tokens, String> {
    let url = format!("https://api.{}/copilot_internal/v2/token", enterprise.unwrap_or("github.com"));
    let mut request = super::models_agent().get(url).header("authorization", format!("Bearer {github_token}")).header("accept", "application/json");
    for (name, value) in HEADERS {
        request = request.header(name, value);
    }
    let mut response = request.call().map_err(|e| format!("Copilot token request failed: {e}."))?;
    let status = response.status().as_u16();
    let text = response.body_mut().read_to_string().map_err(|e| format!("Copilot token response unreadable: {e}."))?;
    if status != 200 {
        return Err(format!("Copilot token request failed ({status}). Does this GitHub account have Copilot?"));
    }
    let data: Value = serde_json::from_str(&text).map_err(|e| format!("Copilot token response is not JSON: {e}."))?;
    let (Some(access), Some(expires_at)) = (data["token"].as_str(), data["expires_at"].as_u64()) else { return Err("The Copilot token response is missing fields.".into()) };
    Ok(Tokens { access: access.into(), refresh: github_token.into(), expires: expires_at * 1000, account_id: None, enterprise: enterprise.map(String::from) })
}

/// The API host the token names as `proxy-ep=proxy.…`, served at `api.…`; without one, the host of the plan.
pub fn base_url(token: &str, enterprise: Option<&str>) -> String {
    let proxy = token.split(';').find_map(|field| field.strip_prefix("proxy-ep="));
    // A hostname only: the token comes from GitHub, but the API key is sent wherever it points.
    match proxy.filter(|host| !host.is_empty() && host.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')) {
        Some(host) => format!("https://{}", host.strip_prefix("proxy.").map_or(host.to_string(), |rest| format!("api.{rest}"))),
        None => enterprise.map_or(DEFAULT_BASE.into(), |host| format!("https://copilot-api.{host}")),
    }
}

/// `X-Initiator: agent` for a turn after tool results, which Copilot does not bill as a premium request.
pub fn request_headers(body: &Value) -> Vec<(&'static str, &'static str)> {
    let messages = body["messages"].as_array().map(Vec::as_slice).unwrap_or_default();
    let initiator = if messages.last().is_some_and(|m| m["role"] == "user") { "user" } else { "agent" };
    let mut headers = vec![("x-initiator", initiator), ("openai-intent", "conversation-edits")];
    let has_image = messages.iter().any(|m| m["content"].as_array().is_some_and(|parts| parts.iter().any(|p| p["type"] == "image_url")));
    if has_image {
        headers.push(("copilot-vision-request", "true"));
    }
    headers
}

/// `GET {base}/models` as `github-copilot/<id>`: chat models from the picker that call tools over Chat Completions.
pub fn parse_models(body: &Value) -> Vec<Model> {
    let mut models = Vec::new();
    for m in body["data"].as_array().into_iter().flatten() {
        let Some(id) = m["id"].as_str() else { continue };
        let limits = &m["capabilities"]["limits"];
        let Some(context_window) = limits["max_context_window_tokens"].as_u64().or(limits["max_prompt_tokens"].as_u64()) else { continue };
        let chat = m["supported_endpoints"].as_array().is_none_or(|endpoints| endpoints.iter().any(|e| e == "/chat/completions"));
        let usable = m["model_picker_enabled"] == true && m["policy"]["state"] != "disabled" && m["capabilities"]["supports"]["tool_calls"] == true && chat;
        if !usable {
            continue;
        }
        let max_tokens = limits["max_output_tokens"].as_u64().unwrap_or(super::models::DEFAULT_MAX_TOKENS);
        models.push(Model {
            provider: PROVIDER.into(),
            id: format!("{PROVIDER}/{id}"),
            name: m["name"].as_str().unwrap_or(id).into(),
            context_window,
            max_tokens,
            accounts: Vec::new(),
            price: None,
            async_tools: false,
            ..Model::default()
        });
    }
    models
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_base_url_comes_from_the_token_and_only_as_a_hostname() {
        assert_eq!(base_url("tid=1;exp=2;proxy-ep=proxy.business.githubcopilot.com;st=dotcom", None), "https://api.business.githubcopilot.com");
        assert_eq!(base_url("tid=1;exp=2", None), DEFAULT_BASE);
        assert_eq!(base_url("tid=1;proxy-ep=evil.com/x?", None), DEFAULT_BASE);
        assert_eq!(base_url("tid=1;exp=2", Some("acme.ghe.com")), "https://copilot-api.acme.ghe.com");
    }

    #[test]
    fn an_enterprise_host_is_a_company_on_ghe_com() {
        for typed in ["acme.ghe.com", " https://Acme.ghe.com/ "] {
            assert_eq!(enterprise_host(typed).as_deref(), Some("acme.ghe.com"));
        }
        for typed in ["", ".ghe.com", "github.acme.com", "evil.com/acme.ghe.com", "a.b.ghe.com", "acme.ghe.com.evil.com", "http://acme.ghe.com", "x@acme.ghe.com"] {
            assert_eq!(enterprise_host(typed), None, "{typed}");
        }
    }

    #[test]
    fn a_turn_after_tool_results_is_agent_initiated_and_images_ask_for_vision() {
        let user = json!({"messages": [{"role": "user", "content": "hi"}]});
        assert_eq!(request_headers(&user), [("x-initiator", "user"), ("openai-intent", "conversation-edits")]);
        let tool = json!({"messages": [{"role": "user", "content": [{"type": "image_url", "image_url": {"url": "data:"}}]}, {"role": "tool", "content": "ok"}]});
        assert_eq!(request_headers(&tool), [("x-initiator", "agent"), ("openai-intent", "conversation-edits"), ("copilot-vision-request", "true")]);
    }

    #[test]
    fn the_model_list_keeps_enabled_tool_calling_chat_models() {
        let model = |id: &str, extra: Value| {
            let mut m = json!({"id": id, "name": id, "model_picker_enabled": true, "policy": {"state": "enabled"}, "capabilities": {"limits": {"max_context_window_tokens": 128000, "max_output_tokens": 16000}, "supports": {"tool_calls": true}}});
            for (key, value) in extra.as_object().unwrap() {
                m[key] = value.clone();
            }
            m
        };
        let body = json!({"data": [
            model("gpt-5", json!({})),
            model("hidden", json!({"model_picker_enabled": false})),
            model("disabled", json!({"policy": {"state": "disabled"}})),
            model("no-tools", json!({"capabilities": {"limits": {"max_context_window_tokens": 1}, "supports": {}}})),
            model("responses-only", json!({"supported_endpoints": ["/responses"]})),
        ]});
        let listed = parse_models(&body);
        assert_eq!(listed.iter().map(|m| (m.id.as_str(), m.context_window, m.max_tokens)).collect::<Vec<_>>(), [("github-copilot/gpt-5", 128000, 16000)]);
    }
}
