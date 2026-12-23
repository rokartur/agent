//! On-demand plan reads, separate from the local history scan. Never inspect a login file or Keychain.
//! Recheck access and the exact credit at redemption time. Unanswered retries use the same request ID.
use super::{Mutex, State, Store, UsageAgent, Value, access, mask, rfc3339_ms, store};
use ring::digest::{SHA256, digest};
use serde_json::json;
use std::time::Duration;

const FAILED: &str = "Could not confirm the provider response. Read the plan again before retrying.";
const DENIED: &str = "Allow usage access for this provider before requesting plan details.";
const CHANGED: &str = "The account or reset credit changed. Read the plan again.";
const CONFIG: &str = "Use reset is unavailable for macOS Keychain logins. Enter a Claude organization ID and usage token for this session.";
static REDEEM: Mutex<()> = Mutex::new(());

fn key(identity: Value) -> String {
    let hash = digest(&SHA256, identity.to_string().as_bytes());
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&hash.as_ref()[..16]);
    bytes[6] = (bytes[6] & 15) | 0x80;
    bytes[8] = (bytes[8] & 63) | 0x80;
    let hex = format!("{:032x}", u128::from_be_bytes(bytes));
    format!("{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..])
}
fn authorize(request: &Value, details: &Value) -> Result<Option<String>, String> {
    if request["action"] == "read" {
        return Ok(None);
    }
    if request["action"] != "reset" || request["confirmed"] != true || request["ticket"] != details["ticket"] {
        return Err(CHANGED.into());
    }
    details["ticket"].as_str().map(|s| Some(s.into())).ok_or_else(|| CHANGED.into())
}
fn codex_plan(name: &str, a: &Value, rates: &Value) -> Value {
    let credits = &rates["rateLimitResetCredits"];
    let count = credits["availableCount"].as_u64().unwrap_or_default();
    let identity = rates["accountId"].as_str().or_else(|| a["email"].as_str()).unwrap_or_default();
    let available = credits["credits"].as_array().into_iter().flatten().filter(|c| c["status"] == "available");
    let expiry = available.filter_map(|c| c["expiresAt"].as_u64()).min().and_then(|seconds| seconds.checked_mul(1000));
    let ticket = (count > 0 && !identity.is_empty()).then(|| key(json!(["codex", name, identity, a["email"], a["workspaceName"], a["planType"], credits, rates["rateLimits"]["primary"]["resetsAt"]])));
    json!({"account": mask(identity),"plan":a["planType"].as_str(),"count":count,"expires":expiry,"ticket":ticket,"session":rates["rateLimits"]["primary"]["usedPercent"].as_f64(),"week":rates["rateLimits"]["secondary"]["usedPercent"].as_f64()})
}
fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 40 && id.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b"_-".contains(&c))
}
fn claude_plan(org: &str, token: &str, data: &Value, now: u64) -> (Value, String) {
    let block = &data["cedar_ember"];
    let mut count = 0u64;
    let mut next = None;
    for g in block["grants"].as_array().into_iter().flatten() {
        if block["eligible"] != true || g["usable_now"] != true || !(g["paused"].is_null() || g["paused"] == false) || !g["id"].as_str().is_some_and(valid_id) {
            continue;
        }
        let expiry = g["ends_at"].as_str().and_then(rfc3339_ms);
        if !g["ends_at"].is_null() && expiry.is_none_or(|v| v <= now) {
            continue;
        }
        let left = g["resets_left"].as_u64().unwrap_or_default();
        if left == 0 {
            continue;
        }
        count = count.saturating_add(left);
        if g["id"] == block["next_grant_id"] {
            next = Some((g, expiry));
        }
    }
    let mut plan = json!({"account":mask(org),"plan":data["plan_type"].as_str(),"session":data["five_hour"]["utilization"].as_f64(),"week":data["seven_day"]["utilization"].as_f64(),"count":0});
    let Some((g, expires)) = next else {
        return (plan, String::new());
    };
    let clears = g["clears"].as_array().map(Vec::as_slice).unwrap_or_default();
    let kind = if g["gives_back_weekly"] == true {
        "Fable"
    } else {
        match g["type"].as_str() {
            Some("weekly") => "Weekly",
            Some("session") => "Session",
            Some("full") => "Full",
            _ if clears.len() == 1 && clears[0] == "five_hour" => "Session",
            _ if !clears.is_empty() && clears.iter().all(|v| v != "five_hour") => "Weekly",
            _ => "Full",
        }
    };
    plan["kind"] = json!(kind);
    plan["count"] = json!(count);
    plan["expires"] = json!(expires);
    plan["ticket"] = json!(key(json!(["claude", org, key(json!(token)), g["id"], g["resets_left"], expires, kind])));
    (plan, g["id"].as_str().unwrap_or_default().into())
}

fn claude_http(token: &str, path: &str, post: Option<Value>) -> Result<Value, String> {
    let mut command = ade_core::agents::onepassword::child_command("curl");
    command.args(["-q", "--silent", "--globoff", "--proto", "=https", "--max-filesize", "1048576", "--max-time", "15", "--write-out", "%{http_code}", "--config", "-"]);
    let mut config = format!(
        "url = \"https://api.anthropic.com{path}\"\nheader = \"Authorization: Bearer {token}\"\nheader = \"anthropic-beta: oauth-2025-04-20\"\nuser-agent = \"claude-cli/2.1.273 (external, cli)\"\n"
    );
    if let Some(post) = post {
        config.push_str(&format!("header = \"Content-Type: application/json\"\ndata = {}\n", json!(post.to_string())));
    }
    let out = ade_core::workspace::run(command, Some(config.as_bytes()), Duration::from_secs(17)).map_err(|_| FAILED)?;
    if !out.status.success() || out.stdout.len() > 1048579 {
        return Err(FAILED.into());
    }
    serde_json::from_slice(out.stdout.strip_suffix(b"200").ok_or(FAILED)?).map_err(|_| FAILED.into())
}
// Credentials never enter the environment, settings files or a child process argument.
#[derive(Clone, PartialEq)]
struct ClaudeAccess {
    root: std::path::PathBuf,
    org: String,
    token: String,
}
static CLAUDE: Mutex<Option<ClaudeAccess>> = Mutex::new(None);
pub(super) fn clear_claude() {
    *CLAUDE.lock().unwrap() = None;
}
fn configure(request: &Value, root: &std::path::Path) -> Result<Value, String> {
    let org = request["organization"].as_str().filter(|s| !s.is_empty() && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))).ok_or(CONFIG)?;
    let token = request["token"].as_str().filter(|s| !s.is_empty() && s.len() <= 8192 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"-._~+/=".contains(&b))).ok_or(CONFIG)?;
    *CLAUDE.lock().unwrap() = Some(ClaudeAccess { root: root.to_owned(), org: org.into(), token: token.into() });
    Ok(Value::Null)
}
fn claude(request: &Value, root: &std::path::Path) -> Result<Value, String> {
    let current = CLAUDE.lock().unwrap().clone().filter(|v| v.root == root).ok_or(CONFIG)?;
    let ClaudeAccess { org, token, .. } = &current;
    let data = claude_http(token, "/api/oauth/usage?cedar_ember=1&skip_spend=1", None)?;
    let (plan, id) = claude_plan(org, token, &data, store::now_ms());
    let Some(ticket) = authorize(request, &plan)? else {
        return Ok(plan);
    };
    if !access::read(root).allows(UsageAgent::Claude) || CLAUDE.lock().unwrap().as_ref() != Some(&current) {
        return Err(DENIED.into());
    }
    let answer = claude_http(token, &format!("/api/organizations/{org}/reset_rate_limits"), Some(json!({"program":"cedar_ember","grant_id":id,"request_id":ticket})))?;
    outcome(&answer["result"])
}
fn outcome(value: &Value) -> Result<Value, String> {
    match value.as_str() {
        Some("reset" | "nothingToReset" | "noCredit" | "alreadyRedeemed" | "already_used" | "not_limited" | "cooldown" | "ineligible" | "unavailable") => Ok(json!({"status":value})),
        _ => Err(FAILED.into()),
    }
}

#[tauri::command]
pub async fn usage_credits(store: State<'_, Mutex<Store>>, request: Value) -> Result<Value, String> {
    let name = request["account"].as_str().unwrap_or_default();
    let is_claude = request["provider"] == "claude";
    if request["action"] == "forget" && is_claude {
        clear_claude();
        return Ok(Value::Null);
    }
    let (root, command, launch) = {
        let store = store.lock().unwrap();
        if ["usage", "usageLimitSources", "providers"].iter().any(|key| store.locked(&[key])) {
            return Err(store.policy.manages("usage access"));
        }
        let granted = access::read(&store.root);
        if request["action"] == "list" {
            let mut names = vec![];
            if granted.allows(UsageAgent::Codex) {
                names.push(String::new());
                if let Some(agent) = store.settings(None).agents.get("Codex") {
                    names.extend(agent.accounts.clone());
                }
            }
            return Ok(
                json!({"codex":names,"claude":granted.allows(UsageAgent::Claude),"configured":granted.allows(UsageAgent::Claude)&&CLAUDE.lock().unwrap().as_ref().is_some_and(|a|a.root==store.root)}),
            );
        }
        if is_claude && request["action"] == "configure" && request["consent"] == true && granted.allows(UsageAgent::Claude) {
            return configure(&request, &store.root);
        }
        if request["consent"] != true || !(request["action"] == "read" || request["action"] == "reset" && request["confirmed"] == true) {
            return Err(DENIED.into());
        }
        let id = if is_claude && name.is_empty() && granted.allows(UsageAgent::Claude) {
            "claudeAgent"
        } else if request["provider"] == "codex" && granted.allows(UsageAgent::Codex) {
            "codex"
        } else {
            return Err(DENIED.into());
        };
        let (cmd, launch) = crate::providers::credit_target(&store, id, name).map_err(|_| DENIED)?;
        (store.root.clone(), cmd, launch)
    };
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = if request["action"] == "reset" { Some(REDEEM.try_lock().map_err(|_| "Another reset is already in progress.")?) } else { None };
        if is_claude {
            return claude(&request, &root);
        }
        let name = request["account"].as_str().unwrap_or_default();
        let dir = tempfile::tempdir().map_err(|_| FAILED)?;
        let mut stale = false;
        let result = tauri::async_runtime::block_on(ade_core::agents::codex::credit_request(&command, &launch, &dir.path().to_string_lossy(), |a, rates| {
            let decision = authorize(&request, &codex_plan(name, a, rates));
            stale = decision.is_err() || !access::read(&root).allows(UsageAgent::Codex);
            if stale {
                return Err(CHANGED.into());
            }
            decision
        }));
        if stale {
            return Err(CHANGED.into());
        }
        let (account, rates, answer) = result.map_err(|_| FAILED)?;
        if request["action"] == "reset" { outcome(&answer["outcome"]) } else { Ok(codex_plan(name, &account, &rates)) }
    })
    .await
    .map_err(|_| FAILED)?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn usage_credit_grants_require_live_provider_selection() {
        let mut data = json!({"cedar_ember":{"eligible":true,"next_grant_id":"a","grants":[{"id":"a","resets_left":2,"usable_now":true},{"id":"expired","resets_left":9,"usable_now":true,"ends_at":"2020-01-01T00:00:00Z"},{"id":"paused","resets_left":4,"usable_now":true,"paused":true}]}});
        let (plan, id) = claude_plan("org", "fixture", &data, 1700000000000);
        assert_eq!(id, "a");
        assert_eq!(plan["count"], 2);
        let request = json!({"action":"reset","confirmed":true,"ticket":plan["ticket"]});
        assert!(authorize(&request, &plan).unwrap().is_some());
        assert!(authorize(&request, &claude_plan("other", "fixture", &data, 1700000000000).0).is_err());
        data["cedar_ember"]["next_grant_id"] = json!("paused");
        assert!(claude_plan("org", "fixture", &data, 1700000000000).0["ticket"].is_null());
    }
    #[test]
    fn usage_credit_codex_checks_account_and_confirmation() {
        let rates = json!({"rateLimitResetCredits":{"availableCount":1}});
        let a = json!({"email":"a@example.test","planType":"pro"});
        let plan = codex_plan("", &a, &rates);
        let mut request = json!({"action":"reset","ticket":plan["ticket"]});
        assert!(authorize(&request, &plan).is_err());
        request["confirmed"] = json!(true);
        assert!(authorize(&request, &plan).unwrap().is_some());
        assert!(authorize(&request, &codex_plan("second", &a, &rates)).is_err());
        assert!(authorize(&request, &codex_plan("", &a, &json!({}))).is_err());
        assert!(outcome(&json!("provider text")).is_err());
    }
}
