use serde_json::{Value, json};
use std::borrow::Cow;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::oauth::Tokens;

#[derive(Clone, Debug, PartialEq)]
pub struct Account {
    pub provider: String,
    pub name: String,
    pub secret: Secret,
}

#[derive(Clone, PartialEq)]
pub enum Secret {
    ApiKey(String),
    OAuth(Tokens),
    /// A usagefleet server and a device token: its pool of Claude subscriptions, the `usagefleet` provider.
    Pool {
        url: String,
        token: String,
    },
    /// An Antigravity sign-in `agy` keeps itself, one of `antigravity_path`; never in `accounts.json`.
    Agy(super::antigravity::Profile),
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Secret::ApiKey(_) => f.write_str("ApiKey(..)"),
            Secret::OAuth(tokens) => f.debug_tuple("OAuth").field(tokens).finish(),
            Secret::Pool { url, .. } => f.debug_struct("Pool").field("url", url).finish_non_exhaustive(),
            Secret::Agy(profile) => f.debug_tuple("Agy").field(profile).finish(),
        }
    }
}

impl Account {
    pub fn is_oauth(&self) -> bool {
        matches!(self.secret, Secret::OAuth(_))
    }

    pub fn is_pool(&self) -> bool {
        matches!(self.secret, Secret::Pool { .. })
    }

    /// Bills a plan, not a key: `/account` lists it under subscriptions.
    pub fn is_subscription(&self) -> bool {
        match &self.secret {
            Secret::ApiKey(_) => false,
            Secret::OAuth(_) | Secret::Pool { .. } => true,
            Secret::Agy(profile) => profile.key.is_empty(),
        }
    }

    /// The Claude account uuid, ChatGPT account id or Google's Cloud Code Assist project; API keys have none.
    pub fn account_id(&self) -> Option<&str> {
        match &self.secret {
            Secret::OAuth(tokens) => tokens.account_id.as_deref(),
            Secret::ApiKey(_) | Secret::Pool { .. } | Secret::Agy(_) => None,
        }
    }
}

/// The provider of every `Secret::Pool` account; its model ids are `usagefleet/<provider>/<id>`.
pub const POOL: &str = "usagefleet";

pub fn path(home: &Path) -> PathBuf {
    home.join(".agents/accounts.json")
}

/// Every saved account, in priority order per provider. A missing file is no accounts; a broken one is an error, never overwritten.
pub fn load(home: &Path) -> Result<Vec<Account>, String> {
    let path = path(home);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("Cannot read {}: {e}", path.display())),
    };
    let file: Value = serde_json::from_str(&text).map_err(|e| format!("{} is not valid JSON: {e}", path.display()))?;
    // update rewrites the whole file from what load returned, so anything skipped here would be deleted.
    let broken = |what: &str| format!("{} is broken: {what}. Fix or remove it by hand.", path.display());
    let file = file.as_object().ok_or_else(|| broken("not a JSON object"))?;
    let mut accounts = Vec::new();
    for (provider, entries) in file {
        let entries = entries.as_array().ok_or_else(|| broken(&format!("{provider} is not a list")))?;
        for entry in entries {
            let text = |key: &str| entry[key].as_str().map(String::from).ok_or_else(|| broken(&format!("a {provider} entry has no {key}")));
            let secret = match entry["type"].as_str() {
                Some("api_key") => Secret::ApiKey(text("key")?),
                Some("usagefleet") => Secret::Pool { url: text("url")?, token: text("token")? },
                Some("oauth") => Secret::OAuth(Tokens {
                    access: text("access")?,
                    refresh: text("refresh")?,
                    expires: entry["expires"].as_u64().ok_or_else(|| broken(&format!("a {provider} entry has no expires")))?,
                    account_id: entry["accountId"].as_str().map(String::from),
                    enterprise: entry["enterprise"].as_str().map(String::from),
                }),
                _ => return Err(broken(&format!("a {provider} entry has an unknown type"))),
            };
            // Pools saved before the usagefleet provider sit under anthropic; the next save moves them.
            let provider = if matches!(secret, Secret::Pool { .. }) { POOL.into() } else { provider.clone() };
            accounts.push(Account { provider, name: text("name")?, secret });
        }
    }
    Ok(accounts)
}

/// The Antigravity accounts the desktop app keeps, in priority order:
/// `{"enabled", "accounts": [{"name", "home"?, "personal"?, "vertex"?, "key"?}]}`. A file
/// apart from `accounts.json`, since versions before it refuse a whole `accounts.json` with an entry they do not know.
pub fn antigravity_path(home: &Path) -> PathBuf {
    home.join(".agents/antigravity.json")
}

/// Reads `antigravity_path`: the accounts, or None when the app turned Antigravity off. Without the file
/// turns run on agy's own sign-in; one that cannot be read may say off, so it counts as that.
pub fn antigravity(home: &Path) -> Option<Vec<Account>> {
    let file = match std::fs::read_to_string(antigravity_path(home)) {
        Ok(text) => serde_json::from_str::<Value>(&text).ok()?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Value::Null,
        Err(_) => return None,
    };
    let account = |entry: &Value| {
        let name = entry["name"].as_str().filter(|name| !name.is_empty())?;
        let text = |key: &str| entry[key].as_str().unwrap_or_default();
        // A key itself never belongs in this file, only where to read it.
        let key = Some(text("key")).filter(|key| key.is_empty() || key.starts_with("keychain:") || key.starts_with("op://"))?;
        let profile = super::antigravity::Profile { home: text("home").into(), personal: entry["personal"] == true, vertex: entry["vertex"] == true, key: key.into() };
        Some(Account { provider: super::antigravity::PROVIDER.into(), name: name.into(), secret: Secret::Agy(profile) })
    };
    (file["enabled"] != false).then(|| file["accounts"].as_array().into_iter().flatten().filter_map(account).collect())
}

fn save(home: &Path, accounts: &[Account]) -> Result<(), String> {
    let mut file = json!({});
    for account in accounts {
        let entry = match &account.secret {
            Secret::ApiKey(key) => json!({"name": account.name, "type": "api_key", "key": key}),
            Secret::Pool { url, token } => json!({"name": account.name, "type": "usagefleet", "url": url, "token": token}),
            Secret::Agy(_) => continue,
            Secret::OAuth(t) => json!({"name": account.name, "type": "oauth", "access": t.access, "refresh": t.refresh, "expires": t.expires, "accountId": t.account_id, "enterprise": t.enterprise}),
        };
        match file[&account.provider].as_array_mut() {
            Some(list) => list.push(entry),
            None => file[&account.provider] = json!([entry]),
        }
    }
    write_private(&path(home), &format!("{file:#}\n"))
}

/// Writes `text` through a temp file private to this user (0600 on Unix, the profile's ACL on Windows) and a rename, so a crash never leaves half a file.
pub(crate) fn write_private(path: &Path, text: &str) -> Result<(), String> {
    // Renaming over a symlink would replace a dotfiles link with a plain file.
    let path = crate::process::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    // Per process: two agents sharing one temp name would rename each other's half-written file into place.
    let temp = path.with_extension(format!("json.{}.tmp", std::process::id()));
    let mut out = crate::process::private_file().write(true).create(true).truncate(true).open(&temp).map_err(|e| format!("Cannot write {}: {e}", temp.display()))?;
    // mode() applies only on create, so a leftover temp file is made private before the secrets go in.
    // On the open file, not the path, which another process could have swapped by now.
    #[cfg(unix)]
    let restricted = out.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o600));
    #[cfg(windows)]
    let restricted = std::io::Result::Ok(());
    let written = restricted.and_then(|()| out.write_all(text.as_bytes())).and_then(|()| out.sync_all()).and_then(|()| std::fs::rename(&temp, &path));
    written.map_err(|e| {
        let _ = std::fs::remove_file(&temp);
        format!("Cannot write {}: {e}", path.display())
    })
}

/// Reads, changes and writes the file under a lock, so accounts another agent process saves meanwhile survive.
pub fn update(home: &Path, change: impl FnOnce(&mut Vec<Account>) -> Result<(), String>) -> Result<Vec<Account>, String> {
    locked(&path(home), || {
        let mut accounts = load(home)?;
        change(&mut accounts)?;
        save(home, &accounts)?;
        Ok(accounts)
    })
}

/// Longer than a refresh takes, short enough to quit while the network hangs.
const REFRESH_GRACE: Duration = Duration::from_secs(10);

/// Waits for a token refresh, which holds the accounts lock, in this process or a child about to be killed. The server has
/// already retired the old refresh token, so ending the process before the new one is saved signs the account out.
pub fn finish_refresh(home: &Path) {
    let Ok(lock) = std::fs::File::options().write(true).open(path(home).with_extension("json.lock")) else { return };
    let deadline = Instant::now() + REFRESH_GRACE;
    while matches!(lock.try_lock(), Err(std::fs::TryLockError::WouldBlock)) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Runs `change` holding the `<path>.lock` file lock, which every agent process takes before it writes `path`.
pub(crate) fn locked<T>(path: &Path, change: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    let lock_path = path.with_extension("json.lock");
    std::fs::create_dir_all(lock_path.parent().expect("stores sit in ~/.agents")).map_err(|e| format!("Cannot create {}: {e}", lock_path.display()))?;
    let lock = crate::process::private_file().write(true).create(true).truncate(false).open(&lock_path).map_err(|e| format!("Cannot open {}: {e}", lock_path.display()))?;
    lock.lock().map_err(|e| format!("Cannot lock {}: {e}", lock_path.display()))?;
    change()
}

/// Subscription windows in percent (0-100) and when the fuller one resets.
#[derive(Clone, Debug, PartialEq)]
pub struct Usage {
    /// None on plans without a 5h window, like Claude Ultra.
    pub five_hour: Option<f64>,
    pub seven_day: f64,
    /// Unix milliseconds.
    pub resets_at: Option<u64>,
    /// Every window the provider reported, titled as Claude Code's /usage titles them.
    pub windows: Vec<Window>,
    /// The Claude subscriptions a usagefleet pool stacks; 1 for an account of its own. The percents are of all of them.
    pub accounts: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Window {
    pub title: Cow<'static, str>,
    /// Percent used.
    pub used: f64,
    /// Unix milliseconds.
    pub resets_at: Option<u64>,
}

impl Usage {
    /// The windows as `_claude/rateLimit` of an ACP `usage_update` carries them: a 0-1 fraction and unix seconds.
    /// Never "rejected": at a limit the agent itself moves to the next account.
    pub fn rate_limit(&self) -> Value {
        let mut windows = serde_json::Map::new();
        for window in &self.windows {
            let name: Cow<str> = match &*window.title {
                "Current session" => "five_hour".into(),
                "Current week" | "Current week (all models)" => "seven_day".into(),
                "Current week (Sonnet only)" => "seven_day_sonnet".into(),
                "Current month" => "month".into(),
                // A week of one model's own: "Current week (Fable)" is `seven_day_fable`.
                other => scope_of(other).map_or(other.into(), |model| format!("seven_day_{}", model.to_lowercase().replace(' ', "_")).into()),
            };
            windows.insert(name.into(), json!({"utilization": window.used / 100.0, "resetsAt": window.resets_at.unwrap_or(0) / 1000}));
        }
        json!({"status": "allowed", "unifiedWindows": windows})
    }

    /// What to keep once these windows arrive, fetched while `known` were known before and are `now`. A reply meanwhile is
    /// newer: its windows stay, and of the ones of a single model those it changed; the rest come from the fetch, except
    /// those that reset while it ran.
    pub fn after(mut self, known: Option<&Usage>, now: Option<&Usage>, now_ms: u64) -> Usage {
        self.windows.retain(|w| scope_of(&w.title).is_none() || w.resets_at.is_none_or(|at| at > now_ms));
        let Some(now) = now.filter(|now| Some(*now) != known) else { return self };
        let mut usage = now.clone();
        usage.windows.retain(|w| scope_of(&w.title).is_none() || !known.is_some_and(|known| known.windows.contains(w)));
        for window in self.windows.into_iter().filter(|w| scope_of(&w.title).is_some()) {
            if !usage.windows.iter().any(|w| w.title == window.title) {
                usage.windows.push(window);
            }
        }
        usage
    }

    /// Replies carry no window of a single model, so a reply's windows keep the ones `/api/oauth/usage` gave until they
    /// reset. `overage` is the reply's percent for the first of them (`7d_oi`), when it sends one.
    pub fn keep_scoped(&mut self, known: &Usage, overage: Option<f64>, now_ms: u64) {
        let scoped = known.windows.iter().filter(|w| scope_of(&w.title).is_some() && w.resets_at.is_none_or(|at| at > now_ms));
        for (index, window) in scoped.enumerate() {
            let used = overage.filter(|_| index == 0).unwrap_or(window.used);
            self.windows.push(Window { used, ..window.clone() });
        }
    }

    pub fn to_json(&self) -> Value {
        let windows: Vec<Value> = self.windows.iter().map(|w| json!({"title": w.title, "used": w.used, "resets_at": w.resets_at})).collect();
        json!({"five_hour": self.five_hour, "seven_day": self.seven_day, "resets_at": self.resets_at, "windows": windows, "accounts": self.accounts})
    }

    pub fn from_json(saved: &Value) -> Option<Usage> {
        let windows = saved["windows"].as_array()?.iter().map(|w| Some(Window { title: w["title"].as_str()?.to_string().into(), used: w["used"].as_f64()?, resets_at: w["resets_at"].as_u64() }));
        Some(Usage {
            five_hour: saved["five_hour"].as_f64(),
            seven_day: saved["seven_day"].as_f64()?,
            resets_at: saved["resets_at"].as_u64(),
            windows: windows.collect::<Option<_>>()?,
            accounts: u32::try_from(saved["accounts"].as_u64()?).ok()?,
        })
    }

    /// The windows `peak` counts, under their short names.
    pub fn switching_windows(&self) -> impl Iterator<Item = (&'static str, &Window)> {
        self.windows.iter().filter_map(|window| Some((switching_window(&window.title)?, window)))
    }

    pub fn peak(&self) -> f64 {
        self.five_hour.unwrap_or(0.0).max(self.seven_day)
    }

    /// The same usage at `now_ms`: nothing is used yet of a window that reset since it was read.
    pub fn at(mut self, now_ms: u64) -> Usage {
        let over = |resets_at: Option<u64>| resets_at.is_some_and(|at| at <= now_ms);
        for window in self.windows.iter_mut().filter(|window| over(window.resets_at)) {
            (window.used, window.resets_at) = (0.0, None);
            match switching_window(&window.title) {
                Some("5h") => self.five_hour = Some(0.0),
                Some(_) => self.seven_day = 0.0,
                None => {}
            }
        }
        if over(self.resets_at) {
            self.resets_at = self.windows.iter().filter_map(|window| window.resets_at).min();
        }
        self
    }

    /// When the plan's longest window, a week or Grok's month, resets.
    fn long_reset(&self) -> Option<u64> {
        self.switching_windows().find(|(name, _)| *name != "5h")?.1.resets_at
    }

    /// `share` of the limit as text; a pool of two subscriptions at 40% reads "80% of 200%".
    pub fn percent(&self, share: f64) -> String {
        if self.accounts > 1 { format!("{:.0}% of {}%", share * self.accounts as f64, self.accounts as u64 * 100) } else { format!("{share:.0}%") }
    }
}

/// The short name of a window `peak` counts; None for the week of one model, which never switches accounts.
fn switching_window(title: &str) -> Option<&'static str> {
    match title {
        "Current session" => Some("5h"),
        "Current week" | "Current week (all models)" => Some("week"),
        "Current month" => Some("month"),
        _ => None,
    }
}

/// The model of a "Current week (Fable)" title, the weekly window of one model.
fn scope_of(title: &str) -> Option<&str> {
    title.strip_prefix("Current week (")?.strip_suffix(')').filter(|scope| !matches!(*scope, "all models" | "Sonnet only"))
}

/// `GET /api/oauth/usage`: `five_hour`, `seven_day` and `seven_day_sonnet` with `utilization` in percent and ISO `resets_at`,
/// and in `limits` a `weekly_scoped` entry for each model with a week of its own.
fn parse_claude_usage(data: &Value) -> Option<Usage> {
    let mut usage = claude_usage(|key| (data[key]["utilization"].as_f64(), data[key]["resets_at"].as_str().and_then(iso_ms)))?;
    for limit in data["limits"].as_array().into_iter().flatten().filter(|limit| limit["kind"] == "weekly_scoped") {
        if let (Some(model), Some(used)) = (limit["scope"]["model"]["display_name"].as_str(), limit["percent"].as_f64()) {
            let title = format!("Current week ({model})");
            usage.windows.push(Window { title: title.into(), used, resets_at: limit["resets_at"].as_str().and_then(iso_ms) });
        }
    }
    Some(usage)
}

/// The percent used of the week of the models a plan includes beyond its own, which Claude Code calls `7d_oi`.
pub fn overage_header(headers: &ureq::http::HeaderMap) -> Option<f64> {
    let used = headers.get("anthropic-ratelimit-unified-7d_oi-utilization")?.to_str().ok()?.parse::<f64>().ok()?;
    Some(used * 100.0)
}

/// Every Messages reply on a subscription carries `anthropic-ratelimit-unified-{5h,7d}-utilization` (a 0-1 fraction)
/// and `-reset` (unix seconds), so the account in use needs no `/api/oauth/usage` poll, which allows a few calls per token.
/// A usagefleet pool sends the same headers for all its subscriptions together and their count in `x-usagefleet-pool-accounts`,
/// and `x-usagefleet-group-{5h,7d}-pct` for this token's group budget, which replaces the pool's numbers when present.
pub fn parse_claude_headers(headers: &ureq::http::HeaderMap) -> Option<Usage> {
    let header = |name: String| headers.get(name)?.to_str().ok()?.parse::<f64>().ok();
    let grouped = header("x-usagefleet-group-7d-pct".into()).is_some() || header("x-usagefleet-group-5h-pct".into()).is_some();
    let accounts = if grouped { 1 } else { header("x-usagefleet-pool-accounts".into()).map_or(1, |count| (count as u32).max(1)) };
    let usage = claude_usage(|key| {
        let window = match key {
            "five_hour" => "5h",
            "seven_day" => "7d",
            _ => return (None, None),
        };
        let used = if grouped { header(format!("x-usagefleet-group-{window}-pct")) } else { header(format!("anthropic-ratelimit-unified-{window}-utilization")).map(|fraction| fraction * 100.0) };
        (used, header(format!("anthropic-ratelimit-unified-{window}-reset")).map(|secs| secs as u64 * 1000))
    })?;
    Some(Usage { accounts, ..usage })
}

/// `window` gives the percent used and the reset in unix milliseconds of `five_hour`, `seven_day` or `seven_day_sonnet`.
fn claude_usage(window: impl Fn(&str) -> (Option<f64>, Option<u64>)) -> Option<Usage> {
    let ((five_hour, five_reset), (seven_day, seven_reset)) = (window("five_hour"), window("seven_day"));
    if five_hour.is_none() && seven_day.is_none() {
        return None;
    }
    let titles = [("five_hour", "Current session"), ("seven_day", "Current week (all models)"), ("seven_day_sonnet", "Current week (Sonnet only)")];
    let windows = titles.into_iter().filter_map(|(key, title)| window_of(title, window(key))).collect();
    let seven_day = seven_day.unwrap_or(0.0);
    Some(Usage { five_hour, seven_day, resets_at: if five_hour.unwrap_or(0.0) >= seven_day { five_reset } else { seven_reset }, windows, accounts: 1 })
}

fn window_of(title: &'static str, (used, resets_at): (Option<f64>, Option<u64>)) -> Option<Window> {
    Some(Window { title: title.into(), used: used?, resets_at })
}

/// `GET /wham/usage`: `rate_limit.primary_window` (5h) and `secondary_window` (7d) with `used_percent` and unix `reset_at`.
fn parse_codex_usage(data: &Value) -> Option<Usage> {
    let window = |key: &str| {
        let window = &data["rate_limit"][key];
        (window["used_percent"].as_f64(), window["reset_at"].as_f64().map(|secs| secs as u64 * 1000))
    };
    let ((five_hour, five_reset), (seven_day, seven_reset)) = (window("primary_window"), window("secondary_window"));
    let five_hour = five_hour?;
    let windows = [window_of("Current session", (Some(five_hour), five_reset)), window_of("Current week", (seven_day, seven_reset))].into_iter().flatten().collect();
    let seven_day = seven_day.unwrap_or(0.0);
    Some(Usage { five_hour: Some(five_hour), seven_day, resets_at: if five_hour >= seven_day { five_reset } else { seven_reset }, windows, accounts: 1 })
}

/// Whether `fetch_usage` knows the account's provider; Copilot subscriptions have no usage endpoint.
/// A pool is no OAuth account: its windows come only from its replies' headers.
pub fn has_usage(account: &Account) -> bool {
    account.is_oauth() && reports_usage(&account.provider)
}

pub fn reports_usage(provider: &str) -> bool {
    matches!(provider, "anthropic" | "openai-codex" | POOL | super::xai::PROVIDER)
}

/// Fetches an OAuth account's windows; `base` is the provider's API root.
pub fn fetch_usage(account: &Account, base: &str) -> Result<Usage, String> {
    let Secret::OAuth(tokens) = &account.secret else { return Err("API keys have no usage windows.".into()) };
    if account.provider == super::xai::PROVIDER {
        return super::xai::usage(tokens, base);
    }
    let agent = super::models_agent();
    let request = match account.provider.as_str() {
        "anthropic" => agent.get(format!("{base}/api/oauth/usage")).header("anthropic-beta", "oauth-2025-04-20,claude-code-20250219").header("user-agent", crate::api::CLAUDE_CODE_USER_AGENT),
        "openai-codex" => agent.get(format!("{base}/wham/usage")).header("chatgpt-account-id", tokens.account_id.as_deref().unwrap_or_default()),
        other => return Err(format!("{other} has no usage windows.")),
    };
    let mut response = request.header("authorization", format!("Bearer {}", tokens.access)).header("accept", "application/json").call().map_err(|e| format!("Usage request failed: {e}."))?;
    let status = response.status().as_u16();
    let text = response.body_mut().read_to_string().map_err(|e| e.to_string())?;
    if status != 200 {
        return Err(format!("Usage request failed ({status})."));
    }
    let data: Value = serde_json::from_str(&text).map_err(|e| format!("Usage response is not JSON: {e}."))?;
    let usage = if account.provider == "anthropic" { parse_claude_usage(&data) } else { parse_codex_usage(&data) };
    usage.ok_or("The usage response has no windows.".into())
}

/// `accounts.when_all_over_limit`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Policy {
    LeastUsed,
    Block,
    OtherProvider,
}

impl Policy {
    pub const ALL: [Policy; 3] = [Policy::LeastUsed, Policy::Block, Policy::OtherProvider];

    pub fn parse(text: &str) -> Option<Policy> {
        Policy::ALL.into_iter().find(|p| p.label() == text)
    }

    pub fn label(self) -> &'static str {
        match self {
            Policy::LeastUsed => "least-used",
            Policy::Block => "block",
            Policy::OtherProvider => "other-provider",
        }
    }
}

/// `accounts.start_on`: the account a session starts on.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum StartOn {
    /// The default account, else the first one saved.
    #[default]
    Order,
    /// The one whose week resets first, so what is left of it is not lost.
    SoonestReset,
    LeastUsed,
}

impl StartOn {
    pub const ALL: [StartOn; 3] = [StartOn::Order, StartOn::SoonestReset, StartOn::LeastUsed];

    pub fn parse(text: &str) -> Option<StartOn> {
        StartOn::ALL.into_iter().find(|start| start.label() == text)
    }

    pub fn label(self) -> &'static str {
        match self {
            StartOn::Order => "order",
            StartOn::SoonestReset => "soonest-reset",
            StartOn::LeastUsed => "least-used",
        }
    }

    /// The account with the lowest rank goes first. API keys and unread subscriptions have no windows and go last.
    fn rank(self, candidate: &Candidate) -> f64 {
        let rank = match (self, &candidate.usage) {
            (StartOn::Order, _) => Some(0.0),
            (StartOn::SoonestReset, Some(usage)) => usage.long_reset().map(|at| at as f64),
            (StartOn::LeastUsed, Some(usage)) => Some(usage.peak()),
            (_, None) => None,
        };
        rank.unwrap_or(f64::INFINITY)
    }
}

/// What the picker knows about one account: its windows (None for API keys or a failed fetch), a recent 429 and the
/// percent it is left at, 0 when switching is off.
pub struct Candidate {
    pub usage: Option<Usage>,
    pub limited: bool,
    pub switch_at: f64,
}

#[derive(Debug, PartialEq)]
pub enum Pick {
    Account(usize),
    /// Every account is over the threshold or rate-limited; this one has the most room left.
    OverLimit(usize),
    Blocked {
        resets_at: Option<u64>,
    },
    OtherProvider,
}

/// The preferred account while it is under its `switch_at` and not rate-limited, else the first such account by
/// `start_on`, else what `policy` says. With switching off every account stays eligible, even a limited one.
pub fn pick(candidates: &[Candidate], start_on: StartOn, policy: Policy, preferred: Option<usize>) -> Pick {
    let eligible = |c: &Candidate| c.switch_at <= 0.0 || !c.limited && c.usage.as_ref().is_none_or(|u| u.peak() < c.switch_at);
    if let Some(index) = preferred.filter(|i| candidates.get(*i).is_some_and(eligible)) {
        return Pick::Account(index);
    }
    let rank = |index: &usize| start_on.rank(&candidates[*index]);
    if let Some(index) = (0..candidates.len()).filter(|i| eligible(&candidates[*i])).min_by(|a, b| rank(a).total_cmp(&rank(b))) {
        return Pick::Account(index);
    }
    let peak = |c: &Candidate| c.usage.as_ref().map_or(0.0, Usage::peak);
    match policy {
        Policy::LeastUsed => {
            let pool: Vec<usize> = (0..candidates.len()).filter(|i| !candidates[*i].limited).collect();
            let pool = if pool.is_empty() { (0..candidates.len()).collect() } else { pool };
            let least = pool.into_iter().min_by(|a, b| peak(&candidates[*a]).total_cmp(&peak(&candidates[*b])));
            Pick::OverLimit(least.expect("pick gets at least one candidate"))
        }
        Policy::Block => Pick::Blocked { resets_at: candidates.iter().filter_map(|c| c.usage.as_ref()?.resets_at).min() },
        Policy::OtherProvider => Pick::OtherProvider,
    }
}

/// "in 2h 13m" for a unix-millisecond time.
pub fn resets_in(resets_at: u64) -> String {
    let minutes = resets_at.saturating_sub(crate::process::now_ms()) / 60_000;
    if minutes >= 60 { format!("in {}h {}m", minutes / 60, minutes % 60) } else { format!("in {minutes}m") }
}

/// Unix milliseconds of an ISO 8601 UTC time like `2026-09-27T05:30:00.000Z` or `+00:00`.
pub(crate) fn iso_ms(text: &str) -> Option<u64> {
    let (date, time) = text.split_once('T')?;
    let mut date = date.split('-').map(|p| p.parse::<i64>().ok());
    let (year, month, day) = (date.next()??, date.next()??, date.next()??);
    let time = time.trim_end_matches('Z');
    let time = time.split('+').next()?;
    let mut clock = time.split(':');
    let (hour, minute) = (clock.next()?.parse::<i64>().ok()?, clock.next()?.parse::<i64>().ok()?);
    let second = clock.next().map_or(Some(0.0), |s| s.parse::<f64>().ok())? as i64;
    // Howard Hinnant's days_from_civil.
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468;
    u64::try_from(((days * 24 + hour) * 60 + minute) * 60 + second).ok().map(|secs| secs * 1000)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pool_reports_usage_but_has_none_to_fetch() {
        let pool = Account { provider: POOL.into(), name: "fleet".into(), secret: Secret::Pool { url: "https://fleet.example".into(), token: "t".into() } };
        assert!(reports_usage(POOL));
        assert!(!has_usage(&pool));
    }

    fn usage(five_hour: f64, seven_day: f64) -> Option<Usage> {
        Some(Usage { five_hour: Some(five_hour), seven_day, resets_at: Some(five_hour as u64), windows: Vec::new(), accounts: 1 })
    }

    fn candidate(usage: Option<Usage>, limited: bool, switch_at: f64) -> Candidate {
        Candidate { usage, limited, switch_at }
    }

    #[test]
    fn pick_follows_threshold_pin_and_policies() {
        let pick = |candidates: &[Candidate], policy, pinned| pick(candidates, StartOn::Order, policy, pinned);
        let fresh = [candidate(usage(95.0, 10.0), false, 90.0), candidate(usage(20.0, 30.0), false, 90.0), candidate(None, false, 90.0)];
        assert_eq!(pick(&fresh, Policy::Block, None), Pick::Account(1));
        assert_eq!(pick(&fresh, Policy::Block, Some(2)), Pick::Account(2));
        assert_eq!(pick(&fresh, Policy::Block, Some(0)), Pick::Account(1));
        let full = |switch_at| [candidate(usage(95.0, 10.0), false, switch_at), candidate(usage(91.0, 50.0), false, switch_at), candidate(None, true, switch_at)];
        assert_eq!(pick(&full(90.0), Policy::LeastUsed, None), Pick::OverLimit(1));
        assert_eq!(pick(&full(90.0), Policy::Block, None), Pick::Blocked { resets_at: Some(91) });
        assert_eq!(pick(&full(90.0), Policy::OtherProvider, None), Pick::OtherProvider);
        assert_eq!(pick(&[candidate(None, true, 90.0)], Policy::LeastUsed, None), Pick::OverLimit(0));
        assert_eq!(pick(&[candidate(None, true, 0.0)], Policy::Block, Some(0)), Pick::Account(0));
        assert_eq!(pick(&full(0.0), Policy::Block, Some(2)), Pick::Account(2));
        // Each account has a percent of its own.
        assert_eq!(pick(&[candidate(usage(5.0, 64.0), false, 60.0), candidate(usage(5.0, 64.0), false, 95.0)], Policy::Block, Some(0)), Pick::Account(1));
    }

    #[test]
    fn a_start_by_usage_ranks_the_accounts_under_their_percent() {
        let week = |used: f64, resets_at: Option<u64>| Some(Usage { windows: vec![Window { title: "Current week".into(), used, resets_at }], ..usage(0.0, used).unwrap() });
        let accounts = [candidate(week(30.0, Some(900)), false, 90.0), candidate(week(50.0, Some(300)), false, 90.0), candidate(week(95.0, Some(100)), false, 90.0), candidate(None, false, 90.0)];
        assert_eq!(pick(&accounts, StartOn::SoonestReset, Policy::Block, None), Pick::Account(1));
        assert_eq!(pick(&accounts, StartOn::LeastUsed, Policy::Block, None), Pick::Account(0));
        assert_eq!(pick(&accounts, StartOn::LeastUsed, Policy::Block, Some(1)), Pick::Account(1), "a session keeps the account it is on");
        // Without windows, as with an API key or Copilot, an account goes last, and the first of several such goes first.
        assert_eq!(pick(&[candidate(None, false, 90.0), candidate(week(80.0, None), false, 90.0)], StartOn::LeastUsed, Policy::Block, None), Pick::Account(1));
        assert_eq!(pick(&[candidate(None, false, 90.0), candidate(None, false, 90.0)], StartOn::SoonestReset, Policy::Block, None), Pick::Account(0));
    }

    #[test]
    fn a_window_that_reset_since_it_was_read_has_nothing_used() {
        let windows = vec![Window { title: "Current session".into(), used: 97.0, resets_at: Some(100) }, Window { title: "Current week".into(), used: 40.0, resets_at: Some(900) }];
        let read = Usage { five_hour: Some(97.0), seven_day: 40.0, resets_at: Some(100), windows, accounts: 1 };
        assert_eq!(read.clone().at(99), read);
        let later = read.clone().at(100);
        assert_eq!((later.five_hour, later.peak(), later.resets_at), (Some(0.0), 40.0, Some(900)));
        assert_eq!(read.at(900).peak(), 0.0);
    }

    #[test]
    fn parses_both_usage_endpoints() {
        let claude = json!({"five_hour": {"utilization": 26.0, "resets_at": "2026-09-27T05:30:00.000Z"}, "seven_day": {"utilization": 40.5, "resets_at": "2026-10-01T00:00:00+00:00"}, "seven_day_sonnet": {"utilization": 3.0, "resets_at": null}, "seven_day_opus": null,
            "limits": [{"kind": "session", "percent": 26, "scope": null}, {"kind": "weekly_scoped", "percent": 12, "resets_at": "2026-10-01T00:00:00Z", "scope": {"model": {"id": null, "display_name": "Fable"}}}]});
        let windows = vec![
            Window { title: "Current session".into(), used: 26.0, resets_at: Some(1_790_487_000_000) },
            Window { title: "Current week (all models)".into(), used: 40.5, resets_at: Some(1_790_812_800_000) },
            Window { title: "Current week (Sonnet only)".into(), used: 3.0, resets_at: None },
            Window { title: "Current week (Fable)".into(), used: 12.0, resets_at: Some(1_790_812_800_000) },
        ];
        assert_eq!(parse_claude_usage(&claude), Some(Usage { five_hour: Some(26.0), seven_day: 40.5, resets_at: Some(1_790_812_800_000), windows, accounts: 1 }));
        let known = parse_claude_usage(&claude).unwrap();
        assert_eq!(known.rate_limit()["unifiedWindows"]["seven_day_fable"], json!({"utilization": 0.12, "resetsAt": 1_790_812_800}));
        // A reply's windows keep Fable's, with the reply's percent when it sends one, until it resets.
        let kept = |overage, now| {
            let mut reply = usage(30.0, 41.0).unwrap();
            reply.keep_scoped(&known, overage, now);
            reply.windows.into_iter().map(|w| (w.title.into_owned(), w.used)).collect::<Vec<_>>()
        };
        assert_eq!(kept(None, 0), [("Current week (Fable)".to_string(), 12.0)]);
        assert_eq!(kept(Some(15.0), 0), [("Current week (Fable)".to_string(), 15.0)]);
        assert_eq!(kept(None, 1_790_812_800_000), []);
        // A fetch replaces what was known before it, but not what a reply changed meanwhile.
        let read = |global: f64, fable: f64| {
            let mut read = usage(30.0, global).unwrap();
            read.keep_scoped(&known, Some(fable), 0);
            read
        };
        let seen = |usage: Usage| (usage.seven_day, usage.windows.iter().map(|w| w.used).collect::<Vec<_>>());
        let before = read(40.0, 10.0);
        assert_eq!(seen(read(41.0, 12.0).after(Some(&before), Some(&before), 0)), (41.0, vec![12.0]));
        assert_eq!(seen(read(41.0, 12.0).after(Some(&before), Some(&read(43.0, 10.0)), 0)), (43.0, vec![12.0]), "the reply only kept Fable's");
        assert_eq!(seen(read(41.0, 12.0).after(Some(&before), Some(&read(43.0, 15.0)), 0)), (43.0, vec![15.0]), "the reply brought Fable's too");
        assert_eq!(seen(read(41.0, 12.0).after(None, None, 0)), (41.0, vec![12.0]));
        let reset = 1_790_812_800_000;
        assert_eq!(seen(read(41.0, 12.0).after(None, None, reset)), (41.0, vec![]), "Fable's week reset while the fetch ran");
        assert_eq!(seen(read(41.0, 12.0).after(Some(&before), usage(30.0, 43.0).as_ref(), reset)), (43.0, vec![]));
        let ultra = json!({"five_hour": null, "seven_day": {"utilization": 41.0, "resets_at": "2026-10-01T00:00:00Z"}});
        let windows = vec![Window { title: "Current week (all models)".into(), used: 41.0, resets_at: Some(1_790_812_800_000) }];
        assert_eq!(parse_claude_usage(&ultra), Some(Usage { five_hour: None, seven_day: 41.0, resets_at: Some(1_790_812_800_000), windows, accounts: 1 }));
        assert_eq!(iso_ms("1970-01-02T00:00:01Z"), Some(86_401_000));
        let codex = json!({"rate_limit": {"allowed": true, "primary_window": {"used_percent": 93, "reset_at": 1790000000, "limit_window_seconds": 18000}, "secondary_window": null}});
        assert_eq!(
            parse_codex_usage(&codex),
            Some(Usage {
                five_hour: Some(93.0),
                seven_day: 0.0,
                resets_at: Some(1_790_000_000_000),
                windows: vec![Window { title: "Current session".into(), used: 93.0, resets_at: Some(1_790_000_000_000) }],
                accounts: 1,
            })
        );
        assert_eq!(parse_codex_usage(&json!({"plan_type": "free"})), None);
    }

    #[test]
    fn claude_reply_headers_read_as_windows() {
        let mut headers = ureq::http::HeaderMap::new();
        // What a real subscription's /v1/messages reply carried: no 5h header at all.
        for (name, value) in [("anthropic-ratelimit-unified-7d-utilization", "0.91"), ("anthropic-ratelimit-unified-7d-reset", "1797249600"), ("anthropic-ratelimit-unified-status", "allowed_warning")]
        {
            headers.insert(name, value.parse().unwrap());
        }
        let windows = vec![Window { title: "Current week (all models)".into(), used: 91.0, resets_at: Some(1_797_249_600_000) }];
        assert_eq!(parse_claude_headers(&headers), Some(Usage { five_hour: None, seven_day: 91.0, resets_at: Some(1_797_249_600_000), windows, accounts: 1 }));

        headers.insert("anthropic-ratelimit-unified-5h-utilization", "0.26".parse().unwrap());
        assert_eq!(parse_claude_headers(&headers).unwrap().five_hour, Some(26.0));
        headers.insert("x-usagefleet-pool-accounts", "2".parse().unwrap());
        let pool = parse_claude_headers(&headers).unwrap();
        assert_eq!((pool.accounts, pool.percent(pool.seven_day), usage(1.0, 40.0).unwrap().percent(40.0)), (2, "182% of 200%".into(), "40%".to_string()));
        headers.insert("x-usagefleet-group-5h-pct", "11.3".parse().unwrap());
        headers.insert("x-usagefleet-group-7d-pct", "8.2".parse().unwrap());
        let group = parse_claude_headers(&headers).unwrap();
        assert_eq!((group.accounts, group.five_hour, group.percent(group.seven_day)), (1, Some(11.3), "8%".to_string()));
        assert_eq!(parse_claude_headers(&ureq::http::HeaderMap::new()), None);
    }

    #[test]
    fn file_round_trips_with_owner_only_access() {
        let home = std::env::temp_dir().join(format!("agent-accounts-{}", std::process::id()));
        let tokens = Tokens { access: "a".into(), refresh: "r".into(), expires: 5, account_id: Some("acc".into()), enterprise: Some("acme.ghe.com".into()) };
        let accounts = [
            Account { provider: "openai-codex".into(), name: "work".into(), secret: Secret::OAuth(tokens) },
            Account { provider: "anthropic".into(), name: "key".into(), secret: Secret::ApiKey("sk".into()) },
            Account { provider: POOL.into(), name: "usagefleet".into(), secret: Secret::Pool { url: "https://fleet.example".into(), token: "t".into() } },
        ];
        update(&home, |list| {
            list.extend(accounts.iter().cloned());
            Ok(())
        })
        .unwrap();
        let mut loaded = load(&home).unwrap();
        loaded.sort_by(|a, b| a.provider.cmp(&b.provider));
        assert_eq!(loaded, [accounts[1].clone(), accounts[0].clone(), accounts[2].clone()]);
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(path(&home)).unwrap().permissions()) & 0o777, 0o600);
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn concurrent_updates_keep_every_account() {
        let home = std::env::temp_dir().join(format!("agent-accounts-race-{}", std::process::id()));
        let threads: Vec<_> = (0..8)
            .map(|n| {
                let home = home.clone();
                std::thread::spawn(move || {
                    update(&home, |accounts| {
                        accounts.push(Account { provider: "anthropic".into(), name: n.to_string(), secret: Secret::ApiKey("k".into()) });
                        Ok(())
                    })
                })
            })
            .collect();
        for thread in threads {
            thread.join().unwrap().unwrap();
        }
        let saved = load(&home).unwrap().len();
        std::fs::remove_dir_all(&home).unwrap();
        assert_eq!(saved, 8);
    }

    #[test]
    fn a_pool_saved_under_anthropic_loads_as_a_usagefleet_account() {
        let home = std::env::temp_dir().join(format!("agent-accounts-pool-{}", std::process::id()));
        std::fs::create_dir_all(home.join(".agents")).unwrap();
        std::fs::write(path(&home), r#"{"anthropic": [{"name": "fleet", "type": "usagefleet", "url": "https://fleet.example", "token": "t"}]}"#).unwrap();
        let loaded = load(&home);
        std::fs::remove_dir_all(&home).unwrap();
        assert_eq!(loaded.unwrap()[0].provider, POOL);
    }

    #[test]
    fn an_entry_load_cannot_read_is_an_error_not_dropped() {
        let home = std::env::temp_dir().join(format!("agent-accounts-shape-{}", std::process::id()));
        std::fs::create_dir_all(home.join(".agents")).unwrap();
        std::fs::write(path(&home), r#"{"anthropic": [{"name": "a", "type": "OAuth"}]}"#).unwrap();
        let loaded = load(&home);
        std::fs::remove_dir_all(&home).unwrap();
        assert!(loaded.unwrap_err().contains("unknown type"));
    }
}
