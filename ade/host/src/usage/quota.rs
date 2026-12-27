//! Optional HTTP quotas. The saved source contains no credentials. A bearer
//! belongs to one exact endpoint and lives only until the application exits.
pub mod hub;
use super::*;
use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::sync::LazyLock;
use crate::shell::Url;

static TOKENS: LazyLock<Mutex<HashMap<(String, String), String>>> = LazyLock::new(Default::default);
const LIMIT: usize = 512 * 1024;

#[derive(Clone, Serialize, Deserialize, specta::Type)]
pub struct QuotaSource {
    pub id: String,
    pub endpoint: String,
    pub authenticated: bool,
}

#[derive(Deserialize, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct QuotaAccount {
    pub id: String,
    pub label: String,
    pub provider_instance_id: Option<String>,
    pub windows: Vec<QuotaWindow>,
}

#[derive(Deserialize, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct QuotaWindow {
    pub id: String,
    pub label: String,
    pub kind: String,
    pub used_percent: f64,
    pub resets_at: Option<String>,
}

#[derive(Deserialize)]
struct Response {
    version: u8,
    accounts: Vec<QuotaAccount>,
}

fn endpoint(input: &str) -> Result<String, String> {
    let invalid = "Enter an HTTPS endpoint without credentials, query or fragment. HTTP is allowed on loopback only.";
    let url = Url::parse(input).map_err(|_| invalid)?;
    let local = matches!(url.host_str(), Some("127.0.0.1" | "[::1]" | "localhost"));
    if input.len() > 2048
        || input.chars().any(char::is_control)
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || !(url.scheme() == "https" || (local && url.scheme() == "http"))
    {
        return Err(invalid.into());
    }
    Ok(url.to_string())
}

fn sources(root: &Path) -> Result<Vec<QuotaSource>, String> {
    let entries: Vec<QuotaSource> = store::read_json(&root.join("quota-sources.json")).map_err(|_| "Cannot read usage providers.")?.unwrap_or_default();
    if entries.len() > 12 || entries.iter().any(|e| endpoint(&e.endpoint).as_ref() != Ok(&e.endpoint)) {
        return Err("Invalid usage provider configuration.".into());
    }
    Ok(entries)
}

pub fn quota_sources(store: State<Mutex<Store>>) -> Result<Vec<QuotaSource>, String> {
    sources(&store.lock().unwrap().root)
}

pub fn quota_change(store: State<Mutex<Store>>, remove: Option<String>, url: Option<String>, bearer: Option<String>) -> Result<Vec<QuotaSource>, String> {
    let store = store.lock().unwrap();
    let mut list = sources(&store.root)?;
    let token = bearer.filter(|v| !v.is_empty());
    if token.as_ref().is_some_and(|v| v.len() > 4096 || !v.bytes().all(|b| b.is_ascii_alphanumeric() || b"-._~+/=".contains(&b))) {
        return Err("Invalid bearer token.".into());
    }
    let mut keys = TOKENS.lock().unwrap();
    let key = if let Some(id) = remove {
        let i = list.iter().position(|e| e.id == id).ok_or("Usage provider already removed.")?;
        let source = list.remove(i);
        (source.id, source.endpoint)
    } else {
        let endpoint = endpoint(&url.ok_or("Enter an endpoint.")?)?;
        let id = list.iter().find(|e| e.endpoint == endpoint).map(|e| e.id.clone()).unwrap_or_else(crate::ipc::new_id);
        list.retain(|e| e.id != id);
        if list.len() >= 12 {
            return Err("Remove a usage provider before adding another.".into());
        }
        list.push(QuotaSource { id: id.clone(), endpoint: endpoint.clone(), authenticated: token.is_some() });
        (id, endpoint)
    };
    store::write_json(&store.root.join("quota-sources.json"), &serde_json::json!(list))?;
    keys.remove(&key);
    if let Some(value) = token
        && list.iter().any(|e| e.id == key.0)
    {
        keys.insert(key, value);
    }
    Ok(list)
}

fn parse(bytes: &[u8]) -> Result<Vec<QuotaAccount>, String> {
    let error = "Expected a version 1 quota response.";
    let body: Response = serde_json::from_slice(bytes).map_err(|_| error)?;
    let valid = |text: &str| !text.trim().is_empty() && text.len() <= 256 && !text.chars().any(char::is_control);
    let mut ids = HashSet::new();
    if body.version != 1 || body.accounts.len() > 128 {
        return Err(error.into());
    }
    for a in &body.accounts {
        if !ids.insert(&a.id) || !valid(&a.id) || !valid(&a.label) || a.provider_instance_id.as_deref().is_some_and(|id| !valid(id)) || a.windows.len() > 32 {
            return Err(error.into());
        }
        let mut windows = HashSet::new();
        for w in &a.windows {
            if !windows.insert(&w.id)
                || !valid(&w.id)
                || !valid(&w.label)
                || !matches!(w.kind.as_str(), "session" | "weekly" | "monthly" | "other")
                || !(0.0..=100.0).contains(&w.used_percent)
                || w.resets_at.as_deref().is_some_and(|date| !valid(date))
            {
                return Err(error.into());
            }
        }
    }
    Ok(body.accounts)
}

fn fetch(source: QuotaSource) -> Result<Vec<QuotaAccount>, String> {
    let unavailable = "Could not read quota. Check the endpoint and bearer token.";
    let mut config = format!("url = \"{}\"\n", source.endpoint.replace('\\', "\\\\").replace('"', "\\\""));
    if source.authenticated {
        let keys = TOKENS.lock().unwrap();
        let token = keys.get(&(source.id, source.endpoint)).ok_or("Enter the bearer token again in Settings → Providers.")?;
        config.push_str(&format!("header = \"Authorization: Bearer {token}\"\n"));
    }
    let mut child = Command::new("curl")
        .args([
            "--disable",
            "--silent",
            "--globoff",
            "--proto",
            "=https,http",
            "--noproxy",
            "localhost,127.0.0.1,::1",
            "--max-time",
            "8",
            "--max-filesize",
            "524288",
            "--write-out",
            "%{http_code}",
            "--config",
            "-",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| unavailable)?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(config.as_bytes());
    }
    let mut bytes = Vec::new();
    let read = child.stdout.take().unwrap().take((LIMIT + 4) as u64).read_to_end(&mut bytes);
    if read.is_err() || bytes.len() > LIMIT + 3 {
        let _ = child.kill();
    }
    if !child.wait().is_ok_and(|s| s.success()) || read.is_err() || bytes.len() > LIMIT + 3 {
        return Err(unavailable.into());
    }
    parse(bytes.strip_suffix(b"200").ok_or(unavailable)?)
}

pub async fn quota_read(store: State<'_, Mutex<Store>>, id: String) -> Result<Vec<QuotaAccount>, String> {
    let source = quota_sources(store)?.into_iter().find(|e| e.id == id).ok_or("Unknown usage provider.")?;
    crate::shell::task::spawn_blocking(move || fetch(source)).await.map_err(|_| "Quota read interrupted.")?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_https_and_local_endpoints_without_credentials() {
        for bad in ["http://example.org", "https://u:p@example.org/", "file:///tmp/x", "https://example.org/?key=x", "https://example.org/#x", "http://localhost.example.org"] {
            assert!(endpoint(bad).is_err());
        }
        for good in ["https://example.org/v1", "http://127.0.0.1:8899/", "http://[::1]:8080/v1"] {
            assert!(endpoint(good).is_ok());
        }
    }
    #[test]
    fn rejects_unknown_versions_duplicate_ids_and_invalid_windows() {
        let sample = r#"{"version":1,"accounts":[{"id":"a","label":"A","providerInstanceId":"work","windows":[{"id":"b","label":"B","kind":"weekly","usedPercent":35}]}]}"#;
        assert_eq!(parse(sample.as_bytes()).unwrap()[0].provider_instance_id.as_deref(), Some("work"));
        for bad in [sample.replace(":1,", ":2,"), sample.replace("weekly", "tomorrow"), sample.replace("35", "105"), sample.replace("35", "-5")] {
            assert!(parse(bad.as_bytes()).is_err());
        }
        let mut value: Value = serde_json::from_str(sample).unwrap();
        let copy = value["accounts"][0].clone();
        value["accounts"].as_array_mut().unwrap().push(copy);
        assert!(parse(value.to_string().as_bytes()).is_err());
    }
}
