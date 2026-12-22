//! CLIProxyAPI management client. The UI never chooses a proxy target, authorization
//! template or hub account index. Revalidate the account and credit before redemption.
use super::{HashMap, LIMIT, LazyLock, Mutex, Path, State, Store, Value, endpoint, store};
use ring::digest::{SHA1_FOR_LEGACY_USE_ONLY, SHA256, digest};
use serde_json::json;
use std::time::Duration;
const UNAVAILABLE: &str = "Could not read the CLIProxyAPI hub. Check the URL and management key.";
const KEY: &str = "Enter the management key again in Settings → Providers.";
const CHANGED: &str = "The hub account or credit changed. Refresh limits before using a reset.";
const CODEX: &str = "https://chatgpt.com/backend-api/wham/usage";
const CREDITS: &str = "https://chatgpt.com/backend-api/wham/rate-limit-reset-credits";
const CLAUDE: &str = "https://api.anthropic.com/api/oauth/usage";
const GROK: &str = "https://cli-chat-proxy.grok.com/v1/billing?format=credits";
static KEYS: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Default::default);
static RESET: Mutex<()> = Mutex::new(());

fn base(input: &str) -> Result<String, String> {
    let url = endpoint(input.trim())?;
    let prefix = url.trim_end_matches('/');
    let prefix = prefix.strip_suffix("/management.html").unwrap_or(prefix);
    Ok(format!("{prefix}/"))
}
fn hubs(root: &Path) -> Result<Vec<String>, String> {
    let list: Vec<String> = store::read_json(&root.join("usage-hubs.json")).map_err(|_| UNAVAILABLE)?.unwrap_or_default();
    if list.len() > 12 || list.iter().any(|url| base(url).as_ref() != Ok(url)) {
        return Err(UNAVAILABLE.into());
    }
    Ok(list)
}
fn listing(list: &[String]) -> Value {
    let keys = KEYS.lock().unwrap();
    json!(list.iter().map(|url| json!({"url":url,"ready":keys.contains_key(url)})).collect::<Vec<_>>())
}

struct Hub {
    url: String,
    key: String,
}
impl Hub {
    fn management(&self, path: &str, data: Option<Value>) -> Result<Value, String> {
        let url = format!("{}v0/management/{path}", self.url);
        let mut config = format!("url = {}\nheader = \"Authorization: Bearer {}\"\n", json!(url), self.key);
        if let Some(payload) = data {
            config.push_str(&format!("header = \"Content-Type: application/json\"\ndata-raw = {}\n", json!(payload.to_string())));
        }
        let mut command = ade_core::agents::onepassword::child_command("curl");
        command.args([
            "--disable",
            "--silent",
            "--globoff",
            "--proto",
            "=https,http",
            "--noproxy",
            "localhost,127.0.0.1,::1",
            "--max-filesize",
            "524288",
            "--max-time",
            "15",
            "--write-out",
            "%{http_code}",
            "--config",
            "-",
        ]);
        let output = ade_core::workspace::run(command, Some(config.as_bytes()), Duration::from_secs(17)).map_err(|_| UNAVAILABLE)?;
        if !output.status.success() || output.stdout.len() > LIMIT + 3 {
            return Err(UNAVAILABLE.into());
        }
        if output.stdout.ends_with(b"401") || output.stdout.ends_with(b"403") {
            return Err("The hub rejected the management key. Update it in Settings → Providers.".into());
        }
        let bytes = output.stdout.strip_suffix(b"200").ok_or(UNAVAILABLE)?;
        serde_json::from_slice(bytes).map_err(|_| UNAVAILABLE.into())
    }
    fn accounts(&self) -> Result<Vec<Value>, String> {
        let mut raw = self.management("auth-files", None)?;
        let files = raw["files"].as_array_mut().ok_or(UNAVAILABLE)?;
        if files.len() > 256 {
            return Err("This hub lists more than 256 accounts.".into());
        }
        Ok(std::mem::take(files).into_iter().filter(|v| v["disabled"] != true && field(v, "auth_index").is_some() && field(v, "id").is_some()).collect())
    }
    fn call(&self, account: &Value, url: &str, data: Option<Value>) -> Result<Value, String> {
        let mut header = json!({"Authorization":"Bearer $TOKEN$"});
        match account["provider"].as_str() {
            Some("codex") => {
                header["Content-Type"] = "application/json".into();
                header["OpenAI-Beta"] = "codex-1".into();
                header["Originator"] = "Codex Desktop".into();
                if let Some(id) = field(&account["id_token"], "chatgpt_account_id") {
                    header["Chatgpt-Account-Id"] = id.into();
                }
            }
            Some("claude") => {
                header["anthropic-beta"] = "oauth-2025-04-20".into();
                header["User-Agent"] = "claude-code/2.1.273".into();
            }
            Some("xai") => {
                header["x-xai-token-auth"] = "xai-grok-cli".into();
                header["x-grok-client-version"] = "1.0.77".into();
                header["User-Agent"] = "grok-cli/1.0.77".into();
            }
            _ => return Err(UNAVAILABLE.into()),
        }
        let mut payload = json!({"auth_index":account["auth_index"],"url":url,"method":"GET","header":header});
        if let Some(body) = data {
            payload["method"] = "POST".into();
            payload["data"] = body.to_string().into();
        }
        let result = self.management("api-call", Some(payload))?;
        if !result["status_code"].as_u64().is_some_and(|s| (200..300).contains(&s)) {
            return Err(UNAVAILABLE.into());
        }
        serde_json::from_str(result["body"].as_str().ok_or(UNAVAILABLE)?).map_err(|_| UNAVAILABLE.into())
    }
    fn credits(&self, account: &Value) -> Result<Vec<(u64, String)>, String> {
        let raw = self.call(account, CREDITS, None)?;
        let mut credits = Vec::new();
        for c in raw["credits"].as_array().ok_or(UNAVAILABLE)? {
            if c["reset_type"] == "codex_rate_limits"
                && c["status"] == "available"
                && let Some(expiry) = timestamp(&c["expires_at"])
                && expiry > store::now_ms()
                && let Some(id) = field(c, "id")
            {
                credits.push((expiry, id.to_owned()));
            }
        }
        credits.sort();
        Ok(credits)
    }
    fn read(&self) -> Result<Value, String> {
        let mut accounts = vec![];
        let mut notices = vec![];
        for account in self.accounts()? {
            let (name, url) = match account["provider"].as_str() {
                Some("codex") => ("Codex", CODEX),
                Some("claude") => ("Claude", CLAUDE),
                Some("xai") => ("Grok", GROK),
                _ => {
                    if !notices.contains(&"Unsupported hub accounts were skipped.") {
                        notices.push("Unsupported hub accounts were skipped.");
                    }
                    continue;
                }
            };
            let Ok(raw) = self.call(&account, url, None) else {
                notices.push("A hub account could not return its usage.");
                continue;
            };
            let id = identity(&account);
            let label = super::super::mask(field(&account, "email").or_else(|| field(&account, "id")).unwrap_or_default());
            let plan = field(&raw, "plan_type").or_else(|| field(&account["id_token"], "chatgpt_plan_type")).or_else(|| field(&account["id_token"], "plan_type"));
            let mut card = json!({"id":id,"provider":name,"label":label,"plan":plan,"windows":windows(url,&raw)});
            if url == CODEX {
                match self.credits(&account) {
                    Ok(credits) => {
                        if let Some((expires, credit)) = credits.first() {
                            card["reset"] = json!({"id":request_id(&account,credit),"count":credits.len(),"expires":expires});
                        }
                    }
                    Err(_) => notices.push("Codex did not return reset credits."),
                }
            }
            accounts.push(card);
        }
        Ok(json!({"accounts":accounts,"notices":notices}))
    }
    fn reset(&self, request: &Value) -> Result<Value, String> {
        let _guard = RESET.try_lock().map_err(|_| "Another hub reset is in progress.")?;
        if request["confirmed"] != true {
            return Err("Confirm using one reset credit.".into());
        }
        let account = self.accounts()?.into_iter().find(|a| a["provider"] == "codex" && request["account"] == identity(a)).ok_or(CHANGED)?;
        let credits = self.credits(&account)?;
        let (_, credit) = credits.first().ok_or(CHANGED)?;
        let id = request_id(&account, credit);
        if request["credit"] != id || KEYS.lock().unwrap().get(&self.url) != Some(&self.key) {
            return Err(CHANGED.into());
        }
        let result =
            self.call(&account, &format!("{CREDITS}/consume"), Some(json!({"credit_id":credit,"redeem_request_id":id}))).map_err(|_| "No confirmation from Codex. Refresh limits before retrying.")?;
        let code = field(&result, "code").ok_or(CHANGED)?;
        let warning = match code {
            "reset" | "already_redeemed" => self.management("reset-quota", Some(json!({"auth_index":account["auth_index"]}))).is_err(),
            "no_credit" | "nothing_to_reset" => false,
            _ => return Err(CHANGED.into()),
        };
        Ok(json!({"outcome":code,"warning":warning}))
    }
}

fn field<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v[k].as_str().filter(|s| !s.trim().is_empty() && s.len() <= 512 && !s.chars().any(char::is_control))
}
fn timestamp(v: &Value) -> Option<u64> {
    super::super::files::rfc3339_ms(v.as_str()?)
}
fn hex(input: &[u8]) -> String {
    input.iter().map(|b| format!("{b:02x}")).collect()
}
fn identity(a: &Value) -> String {
    let key = json!([a["id"], a["auth_index"], a["id_token"]["chatgpt_account_id"]]);
    hex(digest(&SHA256, key.to_string().as_bytes()).as_ref())
}
// T3 Code's per-account and credit namespace (MIT). UUIDv5 gives retries the same request ID.
fn request_id(a: &Value, credit: &str) -> String {
    let account = field(&a["id_token"], "chatgpt_account_id").or_else(|| field(a, "id")).unwrap_or_default();
    let mut name = vec![0x6f, 0x1c, 0x2a, 0x9e, 0x2d, 0x4b, 0x4c, 0x1e, 0x9a, 0x7f, 0x3b, 0x8d, 0x5e, 0x0c, 0x1a, 0x42];
    name.extend_from_slice(format!("{account}:{credit}").as_bytes());
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&digest(&SHA1_FOR_LEGACY_USE_ONLY, &name).as_ref()[..16]);
    bytes[6] = (bytes[6] & 15) | 80;
    bytes[8] = (bytes[8] & 63) | 128;
    let h = hex(&bytes);
    format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..])
}

fn windows(url: &str, data: &Value) -> Vec<Value> {
    let mut out = vec![];
    let mut add = |label: &str, used: &Value, reset: Option<u64>| {
        if let Some(percent) = used.as_f64().filter(|v| v.is_finite() && *v >= 0.0) {
            out.push(json!({"label":label,"used":percent,"reset":reset}));
        }
    };
    match url {
        CODEX => {
            for (k, label) in [("primary_window", "Primary"), ("secondary_window", "Secondary")] {
                let w = &data["rate_limit"][k];
                let label = match w["limit_window_seconds"].as_u64() {
                    Some(18000) => "5 hours",
                    Some(604800) => "7 days",
                    _ => label,
                };
                add(label, &w["used_percent"], w["reset_at"].as_u64().and_then(|v| v.checked_mul(1000)));
            }
        }
        CLAUDE => {
            for (k, label) in [("five_hour", "5 hours"), ("seven_day", "7 days"), ("seven_day_sonnet", "Sonnet · 7 days"), ("seven_day_opus", "Opus · 7 days")] {
                add(label, &data[k]["utilization"], timestamp(&data[k]["resets_at"]));
            }
            if let Some(entries) = data["limits"].as_array() {
                for limit in entries.iter().filter(|v| v["kind"] == "weekly_scoped") {
                    if let Some(model) = field(&limit["scope"], "model") {
                        add(&format!("{model} · 7 days"), &limit["percent"], timestamp(&limit["resets_at"]));
                    }
                }
            }
        }
        GROK => {
            let config = &data["config"];
            add("Credits", &config["creditUsagePercent"], timestamp(&config["currentPeriod"]["end"]));
        }
        _ => {}
    }
    out
}

#[tauri::command]
pub async fn usage_hub(store: State<'_, Mutex<Store>>, request: Value) -> Result<Value, String> {
    let action = field(&request, "action").ok_or(UNAVAILABLE)?;
    let source = {
        let store = store.lock().unwrap();
        if ["usage", "usageLimitSources", "providers"].iter().any(|key| store.locked(&[key])) {
            return Err("Usage hubs are managed on this device.".into());
        }
        let mut list = hubs(&store.root)?;
        if action == "list" {
            return Ok(listing(&list));
        }
        let url = base(field(&request, "url").ok_or("Enter a hub URL.")?)?;
        if matches!(action, "save" | "remove") {
            let key = if action == "save" {
                let token = field(&request, "key").filter(|s| s.bytes().all(|b| b.is_ascii_alphanumeric() || b"-._~+/=".contains(&b))).ok_or("Enter a valid management key.")?;
                if !list.contains(&url) {
                    if list.len() >= 12 {
                        return Err("Remove a hub before adding another.".into());
                    }
                    list.push(url.clone());
                }
                Some(token.to_owned())
            } else {
                list.retain(|v| v != &url);
                None
            };
            store::write_json(&store.root.join("usage-hubs.json"), &json!(list))?;
            if let Some(key) = key {
                KEYS.lock().unwrap().insert(url, key);
            } else {
                KEYS.lock().unwrap().remove(&url);
            }
            return Ok(listing(&list));
        }
        if !list.contains(&url) {
            return Err("Choose a saved hub.".into());
        }
        let Some(key) = KEYS.lock().unwrap().get(&url).cloned() else {
            return Ok(json!({"notices":[KEY],"accounts":[]}));
        };
        Hub { url, key }
    };
    let reset = action == "reset";
    if !(reset || action == "read") {
        return Err("Unknown usage action.".into());
    }
    tauri::async_runtime::spawn_blocking(move || if reset { source.reset(&request) } else { Ok(source.read().unwrap_or_else(|e| json!({"notices":[e],"accounts":[]}))) })
        .await
        .map_err(|_| UNAVAILABLE)?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hub_endpoints_and_credit_ids_are_stable() {
        assert_eq!(base("https://example.invalid/team/management.html").unwrap(), "https://example.invalid/team/");
        assert!(base("http://example.invalid/").is_err());
        assert!(base("https://user@example.invalid").is_err());
        let account = json!({"id":"unused","id_token":{"chatgpt_account_id":"workspace"}});
        assert_eq!(request_id(&account, "credit"), "32841ada-7baf-55b8-9cf8-00c30ab64f8d");
    }
    #[test]
    fn reads_only_valid_hub_windows() {
        assert_eq!(
            windows(CODEX, &json!({"rate_limit":{"primary_window":{"used_percent":55,"limit_window_seconds":18000,"reset_at":1927889999}}})),
            [json!({"label":"5 hours","used":55.0,"reset":1927889999000u64})]
        );
        assert!(windows(CLAUDE, &json!({"five_hour":{"utilization":null}})).is_empty());
        assert_eq!(windows(GROK, &json!({"config":{"creditUsagePercent":20}}))[0]["used"], 20.0);
    }
}
