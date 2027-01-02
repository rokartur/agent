use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

mod account_usage;
pub mod accounts;
pub mod antigravity;
pub mod codex;
pub mod copilot;
pub mod device;
pub mod images;
pub mod login;
pub mod meta;
pub mod models;
pub mod muse;
pub mod oauth;
pub mod openai_chat;
pub mod xai;

mod catalog;
mod pool_upload;
mod request;
mod stream;
mod thread;

pub use catalog::Listing;
pub use request::{plain_request, request, result_blocks, wait_tool};
pub use stream::watched_body;
pub use thread::MessageThread;

use catalog::fetch_models;
use request::defer_rare_tools;
use stream::{STREAM_IDLE, parse_stream, parse_tool_input};
use thread::THREAD_LOST;

use crate::agent::usage;
use crate::settings::{CustomApi, CustomProvider, Settings};
use accounts::{Account, Candidate, Pick, Policy, Secret, StartOn, Usage as Windows};
use models::Model;

#[cfg(not(test))]
const RETRY_DELAYS_SECS: [u64; 4] = [2, 5, 15, 30];
#[cfg(test)]
const RETRY_DELAYS_SECS: [u64; 4] = [0; 4];
const THINKING_BETA: &str = "thinking-binding-controls-2026-08-01";
const MESSAGE_THREADS_BETA: &str = "message-threads-2026-08-12";
const ANTHROPIC_API: &str = "https://api.anthropic.com";
/// What a UsageFleet server takes, as `gzip, message-threads`, on every answer of its pool; older servers never send it.
const POOL_ACCEPTS: &str = "x-usagefleet-pool-accepts";
/// The `ApiError::code` of a gzipped body that a pool's server could not read.
const GZIP_REFUSED: &str = "gzip_refused";
/// pi-ai sends OAuth requests as Claude Code: this user agent, its beta flags and its identity as the first system block.
pub const CLAUDE_CODE_USER_AGENT: &str = "claude-cli/2.1.321";
const CLAUDE_CODE_IDENTITY: &str = "You are Claude Code, Anthropic's official CLI for Claude.";
const USAGE_TTL: Duration = Duration::from_secs(60);
/// How long Claude's windows stay before the usage endpoint, which allows a few calls per token, is asked again.
const SCOPED_TTL: Duration = Duration::from_secs(30 * 60);
/// How long an account that answered 429 is skipped.
const LIMITED_FOR: Duration = Duration::from_secs(60);
/// An Antigravity plan refills in hours and gives no reset time, and each try at a spent one costs a new session.
const AGY_LIMITED_FOR: Duration = Duration::from_secs(15 * 60);
/// `headroom proxy`'s default address; it serves both /v1/messages and /backend-api/codex/responses.
pub const HEADROOM_URL: &str = "http://127.0.0.1:8787";
pub const LOCAL_SEARCH: &str = "Native WebSearch unavailable";
const OLLAMA: &str = "ollama";

/// Talks to Anthropic, Codex and OpenRouter. Clones share the accounts, the usage cache and the current pick.
#[derive(Clone)]
pub struct Client {
    http: ureq::Agent,
    home: PathBuf,
    anthropic_base: String,
    chatgpt_base: String,
    /// The OpenAI API that `openai-codex` API keys call, not the ChatGPT backend.
    openai_base: String,
    openrouter_base: String,
    xai_base: String,
    xai_billing_base: String,
    /// Where a local Ollama no `custom_providers` entry names is looked for.
    ollama_base: String,
    /// Replaced by each load_catalog; clones share it.
    catalog: Arc<RwLock<Arc<[Model]>>>,
    /// Codex prompt_cache_key; one per process, like pi's session id.
    cache_key: String,
    state: Arc<Mutex<State>>,
    /// The `agy acp` processes Antigravity turns run in, one per sign-in, started by its first turn and kept, so a conversation that comes back to an account finds its session there.
    agy: Arc<Mutex<Vec<(antigravity::Profile, antigravity::Agy)>>>,
    /// The `muse serve` process Muse Code turns run in, started by the first one.
    muse: Arc<Mutex<Option<muse::Muse>>>,
}

#[derive(Default)]
struct State {
    accounts: Vec<Account>,
    /// When an account's windows were last asked for or came with a reply, in Unix milliseconds, and the last ones known.
    usage: HashMap<String, (u64, Option<Windows>)>,
    /// Why the last usage fetch failed, until one succeeds.
    usage_errors: HashMap<String, String>,
    /// When `refresh_scoped_usage` last asked for an account's windows.
    scoped_asked: HashMap<String, Instant>,
    /// The outcome of the last /account check, kept until the next one.
    checks: HashMap<String, AccountStatus>,
    limited: HashMap<String, Instant>,
    pinned: HashMap<String, String>,
    current: HashMap<String, String>,
    threshold: f64,
    /// Provider to account name to the percent that account is left at instead of `threshold`.
    switch_at: HashMap<String, HashMap<String, u64>>,
    start_on: StartOn,
    policy: Option<Policy>,
    fallback_model: String,
    /// The headroom proxy requests go through, `None` when they go straight to the provider.
    headroom: Option<String>,
    /// Sent to `headroom` as `x-headroom-proxy-token` when not empty.
    headroom_token: String,
    provider_order: Vec<&'static str>,
    custom_providers: Vec<CustomProvider>,
    /// How many times the model lists were asked for, and which of those loads the catalog holds: 0 is none, or the cache.
    catalog_loads: u64,
    catalog_held: u64,
    /// The desktop app turned Antigravity off.
    agy_off: bool,
    /// The setting is on and Anthropic requests go straight to its API, which a thread needs.
    message_threads: bool,
    /// The setting alone: a pool's requests pass neither headroom nor ANTHROPIC_BASE_URL.
    pool_threads: bool,
    /// By URL, what each pool's server last said it takes.
    pools: HashMap<String, PoolServer>,
    /// The API refused async tools though the model lists them, as it does for a HIPAA organization.
    async_tools_refused: bool,
    /// Server-side web tools tier for Anthropic (latest -> basic -> local on refusal).
    anthropic_web_tools: request::AnthropicWebTools,
    /// Codex/OpenAI refused native server-side web search; fall back to local WebSearch.
    codex_web_search_refused: bool,
    /// The settings keep WebSearch away from the provider's own search.
    local_web_search: bool,
    /// The most paid Anthropic searches one WebSearch call may make.
    web_search_max_uses: Option<u64>,
}

#[derive(Default)]
struct PoolServer {
    gzip: bool,
    threads: bool,
    /// Kept for the whole process, so servers of two versions behind one URL cannot refuse body after body.
    gzip_refused: bool,
}

#[derive(Default)]
pub struct Reply {
    pub message: Value,
    pub codex_searched: bool,
    pub stop_reason: String,
    pub usage: Usage,
    /// The part of `usage.cache_write` cached for 1h, which bills 2x input against 1.25x for 5m; None when the API gave no split.
    pub cache_write_1h: Option<u64>,
    /// Dollars the provider says it billed (OpenRouter's `usage.cost`); None when it does not say.
    pub billed: Option<f64>,
    /// Tokens the next request starts from. Differs from `usage`, which sums the iterations of a server tool loop.
    pub context_tokens: u64,
    /// The usage of the first iteration when a server tool loop ran more; None for a single iteration.
    pub first_iteration: Option<Usage>,
    /// "create" or "continue" when the request went in a message thread.
    pub thread: Option<&'static str>,
    /// The API's id for this response: Anthropic's `msg_…`, Codex's `resp_…`.
    pub id: String,
    /// Who served it, set by `Client::send`: an account switch or fallback can move a request off the asked-for account and model.
    pub provider: String,
    pub account_id: Option<String>,
    pub model: String,
    /// Tool calls whose arguments were not valid JSON; their `input` in `message` is `{}` and they must not run.
    pub bad_tool_inputs: Vec<BadToolInput>,
}

pub struct BadToolInput {
    pub id: String,
    pub error: String,
    pub raw: String,
}

pub enum Delta<'a> {
    Text(&'a str),
    Thinking(&'a str),
    /// A retry or an account switch, shown as a system line.
    Notice(&'a str),
    /// A provider that runs tools itself (agy, muse) asks before one; dropping the sender denies.
    Permission(crate::agent::permissions::Request, std::sync::mpsc::Sender<crate::agent::permissions::Decision>),
}

#[derive(Default, Clone, Copy, PartialEq, Debug)]
pub struct Usage {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
}

impl Usage {
    pub fn add(&mut self, other: Usage) {
        self.input += other.input;
        self.output += other.output;
        self.cache_read += other.cache_read;
        self.cache_write += other.cache_write;
    }

    pub fn context_tokens(&self) -> u64 {
        self.input + self.output + self.cache_read + self.cache_write
    }
}

/// One row of /account and the footer.
#[derive(Clone)]
pub struct AccountView {
    pub provider: String,
    pub name: String,
    /// A subscription: an OAuth account, a usagefleet pool of them or an Antigravity plan. API keys are not.
    pub oauth: bool,
    pub account_id: Option<String>,
    pub usage: Option<Windows>,
    pub current: bool,
    pub pinned: bool,
    pub status: AccountStatus,
}

#[derive(Clone, Debug, PartialEq)]
pub enum AccountStatus {
    Unchecked,
    Checking,
    Working,
    /// A recent 429 or failed token refresh moved requests off it for a while.
    Limited,
    Failed(String),
}

enum Choice {
    Use(Account),
    Fallback,
}

impl Client {
    /// Loads `~/.agents/accounts.json`; only OpenRouter falls back to an environment key.
    pub fn new(home: &Path) -> Result<Client, String> {
        let base = |var: &str, default: &str| std::env::var(var).unwrap_or_else(|_| default.into()).trim_end_matches('/').to_string();
        let client = Client {
            // Every request streams, so headers come before the model thinks; a stuck server would otherwise hold the turn past Esc.
            http: ureq::Agent::config_builder().http_status_as_error(false).timeout_connect(Some(Duration::from_secs(30))).timeout_recv_response(Some(STREAM_IDLE)).build().into(),
            home: home.to_path_buf(),
            anthropic_base: base("ANTHROPIC_BASE_URL", ANTHROPIC_API),
            chatgpt_base: base("CHATGPT_BASE_URL", "https://chatgpt.com/backend-api"),
            openai_base: base("OPENAI_BASE_URL", "https://api.openai.com/v1"),
            openrouter_base: base("OPENROUTER_BASE_URL", "https://openrouter.ai/api"),
            xai_base: xai::API_BASE.into(),
            xai_billing_base: xai::BILLING_BASE.into(),
            ollama_base: base("OLLAMA_BASE_URL", "http://127.0.0.1:11434/v1"),
            catalog: Arc::default(),
            cache_key: format!("agent-{}-{}", std::process::id(), crate::process::now_ms()),
            state: Arc::new(Mutex::new(State { threshold: 90.0, ..State::default() })),
            agy: Arc::default(),
            muse: Arc::default(),
        };
        client.reload_saved()?;
        Ok(client)
    }

    pub fn configure(&self, settings: &Settings) {
        let mut state = self.state.lock().unwrap();
        state.local_web_search = !settings.native_web_search;
        state.web_search_max_uses = settings.web_search_max_uses;
        state.threshold = settings.switch_at_percent as f64;
        state.switch_at = settings.switch_at.clone();
        state.start_on = settings.start_on;
        state.policy = Some(settings.when_all_over_limit);
        state.fallback_model = settings.fallback_model.clone();
        let state = &mut *state;
        // A new pin from /account wins over the account the last request used.
        state.current.retain(|provider, _| state.pinned.get(provider) == settings.default_accounts.get(provider));
        state.pinned = settings.default_accounts.clone();
        state.headroom = match settings.headroom_url.as_str() {
            _ if !settings.headroom => None,
            "" => crate::process::installed("headroom").then(|| HEADROOM_URL.to_string()),
            url => Some(url.to_string()),
        };
        state.headroom_token = settings.headroom_token.clone();
        // Headroom rewrites each request's whole history, and a proxy at ANTHROPIC_BASE_URL may drop the thread field or its beta.
        state.message_threads = settings.message_threads && state.headroom.is_none() && self.anthropic_base == ANTHROPIC_API;
        state.pool_threads = settings.message_threads;
        state.provider_order = settings.sort_providers(&models::PROVIDERS);
        state.custom_providers = settings.custom_providers.clone();
    }

    /// Whether Anthropic turns go in message threads: the setting is on and nothing sits between this client and the API.
    pub fn message_threads(&self) -> bool {
        self.state.lock().unwrap().message_threads
    }

    /// Whether a call to `model` can run async: answered `status: "running"` now and with its result later.
    pub fn async_tools(&self, model: &str) -> bool {
        let listed = self.catalog().iter().any(|m| m.id == model && matches!(m.provider.as_str(), "anthropic" | accounts::POOL) && m.async_tools);
        listed && !self.state.lock().unwrap().async_tools_refused
    }

    /// Re-read credentials written by the device's account dialog. No credential travels over the session socket.
    pub fn reload_device_accounts(&self) -> Result<(), String> {
        let mut state = self.state.lock().unwrap();
        let old = state.accounts.clone();
        self.load_accounts(&mut state).map_err(|_| "Cannot read the account file.")?;
        forget_changed(&mut state, &old);
        Ok(())
    }

    /// Reads the accounts again after this process changed the file.
    fn reload_saved(&self) -> Result<(), String> {
        self.load_accounts(&mut self.state.lock().unwrap())
    }

    /// Reads the file while `state` is locked: of two reloads the later one also has the later file, so an account
    /// removed meanwhile does not come back.
    fn load_accounts(&self, state: &mut State) -> Result<(), String> {
        self.set_accounts(state, accounts::load(&self.home)?);
        Ok(())
    }

    #[cfg(test)]
    fn reload(&self, saved: Vec<Account>) {
        self.set_accounts(&mut self.state.lock().unwrap(), saved);
    }

    fn set_accounts(&self, state: &mut State, mut saved: Vec<Account>) {
        saved.retain(|a| a.provider != "openrouter" || matches!(&a.secret, Secret::ApiKey(k) if !k.trim().is_empty()));
        if !cfg!(test)
            && !saved.iter().any(|a| a.provider == "openrouter")
            && let Some(key) = std::env::var("OPENROUTER_API_KEY").ok().filter(|k| !k.trim().is_empty())
        {
            saved.push(Account { provider: "openrouter".into(), name: "env".into(), secret: Secret::ApiKey(key) });
        }
        saved.extend(state.accounts.drain(..).filter(|a| a.provider == antigravity::PROVIDER));
        // A key bills each request, so a provider's subscriptions go first. Sorting keeps the saved order of each kind.
        saved.sort_by_key(|a| a.provider != antigravity::PROVIDER && !a.is_subscription());
        state.accounts = saved;
        self.load_antigravity(state);
    }

    /// All accounts, Antigravity's as the app has them now.
    fn current_accounts(&self) -> Vec<Account> {
        let mut state = self.state.lock().unwrap();
        self.load_antigravity(&mut state);
        state.accounts.clone()
    }

    /// Takes Antigravity's accounts and its switch from the app's file, as they are now.
    fn load_antigravity(&self, state: &mut State) {
        let agy = accounts::antigravity(&self.home);
        let old = state.accounts.clone();
        state.agy_off = agy.is_none();
        state.accounts.retain(|a| a.provider != antigravity::PROVIDER);
        state.accounts.extend(agy.unwrap_or_default());
        forget_changed(state, &old);
    }

    /// Moves requests off `account` for a while, unless its name holds another login by now.
    fn limit(&self, account: &Account, pause: Duration) {
        let mut state = self.state.lock().unwrap();
        if !replaced(&state, account) {
            state.limited.insert(key(account), Instant::now() + pause);
        }
    }

    /// Streams one model turn into `on_delta` on a fitting account. Setting `abort` ends the stream with stop reason "aborted".
    pub fn send(&self, request: &Value, abort: &AtomicBool, on_delta: &mut dyn FnMut(Delta)) -> Result<Reply, String> {
        self.send_on_account(request, None, abort, on_delta, true)
    }

    /// Like `send`, inside `thread` when `message_threads` is on and the request goes straight to Anthropic or to a pool that takes threads.
    /// `shown` false: streamed text went nowhere it cannot be taken back (stdout), so a reply cut off partway is retried.
    pub fn send_in_thread(&self, request: &Value, thread: &mut MessageThread, abort: &AtomicBool, shown: bool, on_delta: &mut dyn FnMut(Delta)) -> Result<Reply, String> {
        self.send_on_account(request, Some(thread), abort, on_delta, shown)
    }

    /// Like `send` for callers that only read the `Reply`, so a stream that breaks off partway can still be retried.
    pub fn send_quiet(&self, request: &Value, abort: &AtomicBool) -> Result<Reply, String> {
        self.send_on_account(request, None, abort, &mut |_| {}, false)
    }

    fn send_on_account(&self, request: &Value, thread: Option<&mut MessageThread>, abort: &AtomicBool, on_delta: &mut dyn FnMut(Delta), shown: bool) -> Result<Reply, String> {
        // shortcut: a turn that clears goes without a thread, as it did under Anthropic's own edit; a thread over a cleared history is untested.
        let mut thread = thread.filter(|_| request.get("context_management").is_none());
        let mut request = request.clone();
        let shell = crate::process::Shell::active();
        request::offer_shell(&mut request, shell);
        let search = request["tools"][0]["type"] == "web_search_20250305";
        let mut fell_back = false;
        let mut rate_limited: Vec<String> = Vec::new();
        let mut attempt = 0;
        loop {
            let model = self.model_of(&request)?;
            if search {
                let state = self.state.lock().unwrap();
                let supported = match model.provider.as_str() {
                    _ if state.local_web_search => false,
                    "anthropic" => state.anthropic_web_tools != request::AnthropicWebTools::Local,
                    "openai-codex" => !state.codex_web_search_refused,
                    accounts::POOL if models::pool_claude(&model.id) => state.anthropic_web_tools != request::AnthropicWebTools::Local,
                    accounts::POOL => !models::pool_id(&model.id).unwrap_or(&model.id).starts_with("grok") && !state.codex_web_search_refused,
                    _ => false,
                };
                if !supported {
                    return Err(LOCAL_SEARCH.to_owned());
                }
            }
            let account = match self.choose(&model, fell_back, on_delta)? {
                Choice::Use(account) => match self.fresh(account.clone()) {
                    Ok(account) => account,
                    // A failed refresh (network, revoked token) moves the request to the next account once, like a quota error.
                    Err(error) if !rate_limited.contains(&key(&account)) => {
                        on_delta(Delta::Notice(&format!("{error} Trying another account.")));
                        self.limit(&account, LIMITED_FOR);
                        rate_limited.push(key(&account));
                        continue;
                    }
                    Err(error) => return Err(error),
                },
                Choice::Fallback => {
                    let provider = &model.provider;
                    let fallback = self.fallback_model(provider).ok_or(format!("Every {provider} account is over its limit and accounts.fallback_model names no other provider's model."))?;
                    on_delta(Delta::Notice(&format!("Switched to {}: every {provider} account is over its limit", fallback.id)));
                    moved_to(&mut request, &fallback);
                    fell_back = true;
                    continue;
                }
            };
            let mut streamed = false;
            let mut watched = |delta: Delta| {
                streamed |= !matches!(delta, Delta::Notice(_));
                on_delta(delta);
            };
            let (threaded, async_tools, anthropic_web_tools, codex_web_search) = {
                let state = self.state.lock().unwrap();
                let messages = matches!(account.provider.as_str(), "anthropic" | accounts::POOL);
                let is_anthropic = account.provider == "anthropic" || (account.provider == accounts::POOL && models::pool_claude(request["model"].as_str().unwrap_or_default()));
                let web_tools = if is_anthropic { state.anthropic_web_tools } else { request::AnthropicWebTools::Local };
                let codex_web = (account.provider == "openai-codex" || (account.provider == accounts::POOL && !is_anthropic)) && !state.codex_web_search_refused;
                let threaded = match &account.secret {
                    Secret::Pool { url, .. } => is_anthropic && state.pool_threads && state.pools.get(url).is_some_and(|pool| pool.threads),
                    _ => account.provider == "anthropic" && state.message_threads,
                };
                (threaded, messages && model.async_tools && !state.async_tools_refused, web_tools, codex_web)
            };
            let downgraded;
            let sending = if async_tools {
                &request
            } else {
                downgraded = request::without_async_tools(&request);
                &downgraded
            };
            let sent = match thread.as_deref_mut().filter(|thread| threaded && thread.unsupported_model != request["model"]) {
                Some(thread) => self.try_send_in_thread(&account, sending, thread, abort, &mut watched),
                None => self.try_send(&account, sending, abort, &mut watched),
            };
            let error = match sent {
                Ok(mut reply) => {
                    request::own_calls(&mut reply.message, shell);
                    let model = request["model"].as_str().unwrap_or_default().to_string();
                    self.keep_spent(&account, &model, &reply);
                    return Ok(Reply { provider: account.provider.clone(), account_id: account.account_id().map(String::from), model, ..reply });
                }
                Err(error) => error,
            };
            if error.code == GZIP_REFUSED {
                // Another request may hear from a newer server meanwhile, but this one goes to an older server whole.
                thread = None;
                continue;
            }
            // A retry streams the whole reply again, and text already shown (stdout in --print) cannot be taken back.
            if streamed && shown {
                return Err(format!("{} The reply broke off partway and was not retried.", error.message));
            }
            // The models list says what a model takes, not what the organization may use: async tools are off for HIPAA.
            if async_tools && error.message.contains("async tools") {
                self.state.lock().unwrap().async_tools_refused = true;
                on_delta(Delta::Notice(&format!("{} Retrying without async tools.", error.message)));
                continue;
            }
            // Native server-side web tools may need a downgrade (latest -> basic) or local fallback if disabled or rejected.
            let lower = error.message.to_lowercase();
            let web_error = lower.contains("web_search") || lower.contains("web search") || lower.contains("web_fetch") || lower.contains("web fetch");
            if web_error && anthropic_web_tools != request::AnthropicWebTools::Local {
                let (next, label) = match anthropic_web_tools {
                    request::AnthropicWebTools::Latest => (request::AnthropicWebTools::Basic, "basic server web tools"),
                    request::AnthropicWebTools::Basic | request::AnthropicWebTools::Local => (request::AnthropicWebTools::Local, "local WebSearch/WebFetch"),
                };
                self.state.lock().unwrap().anthropic_web_tools = next;
                on_delta(Delta::Notice(&format!("{} Retrying with {label}.", error.message)));
                continue;
            }
            if search && (web_error || lower.contains("max_tool_calls")) && codex_web_search {
                self.state.lock().unwrap().codex_web_search_refused = true;
                on_delta(Delta::Notice(&format!("{} Retrying with local WebSearch.", error.message)));
                continue;
            }
            // Which plans and models take a Codex tier changes often, so a rejected one retries once at standard speed.
            let pool_id = request["model"].as_str().and_then(models::pool_id);
            let (codex, grok) = (pool_id.is_some_and(|id| !id.starts_with("claude") && !id.starts_with("grok")), pool_id.is_some_and(|id| id.starts_with("grok")));
            let claude = account.provider == "anthropic" || pool_id.is_some_and(|id| id.starts_with("claude"));
            let responses = self.custom_provider(&account.provider).is_some_and(|custom| custom.api == CustomApi::Responses);
            if (account.provider == "openai-codex" || codex || responses)
                && error.message.contains("service_tier")
                && request.as_object_mut().expect("a request is an object").remove("speed").is_some()
            {
                on_delta(Delta::Notice(&format!("{} Retrying at standard speed.", error.message)));
                continue;
            }
            // Fast mode comes to a new Claude model later than the model: Claude Opus 5.6 rejects `speed`.
            if claude && error.message.contains("speed") && request.as_object_mut().expect("a request is an object").remove("speed").is_some() {
                on_delta(Delta::Notice(&format!("{} Retrying at standard speed.", error.message)));
                continue;
            }
            // The list can offer an access program that the account may not use.
            if error.message.contains("access_program") && request.as_object_mut().expect("a request is an object").remove("cyber_access").is_some() {
                on_delta(Delta::Notice(&format!("{} Retrying with the account's default access.", error.message)));
                continue;
            }
            // Reasoning another account or model encrypted may not decrypt here (400 invalid_encrypted_content).
            // shortcut: the history keeps it, so each later request on this account fails once more; drop it there if that shows.
            if error.message.contains("encrypted") && drop_blocks(&mut request, codex::is_reasoning) {
                on_delta(Delta::Notice(&format!("{} Retrying without earlier reasoning.", error.message)));
                continue;
            }
            // Only some Grok models take a reasoning effort, and xAI's list does not say which.
            if (account.provider == xai::PROVIDER || grok)
                && error.message.to_lowercase().contains("reasoning")
                && request["output_config"].as_object_mut().and_then(|config| config.remove("effort")).is_some()
            {
                on_delta(Delta::Notice(&format!("{} Retrying without a reasoning effort.", error.message)));
                continue;
            }
            let key = key(&account);
            // A quota error moves the same request to the next account once; a second one waits like any retry.
            if error.quota && !rate_limited.contains(&key) {
                let pause = if account.provider == antigravity::PROVIDER { AGY_LIMITED_FOR } else { LIMITED_FOR };
                self.limit(&account, pause);
                rate_limited.push(key);
                continue;
            }
            let out_of_retries = attempt == RETRY_DELAYS_SECS.len();
            // Only a fallback_model the user set: switching providers unasked could cost more.
            let failover_set = !self.state.lock().unwrap().fallback_model.is_empty();
            if error.retryable
                && out_of_retries
                && !fell_back
                && failover_set
                && !abort.load(Ordering::Relaxed)
                && let Some(fallback) = self.fallback_model(&model.provider)
            {
                on_delta(Delta::Notice(&format!("{} Switched to {} for this request.", error.message, fallback.id)));
                moved_to(&mut request, &fallback);
                fell_back = true;
                attempt = 0;
                continue;
            }
            if !error.retryable || out_of_retries || abort.load(Ordering::Relaxed) {
                return Err(error.message);
            }
            on_delta(Delta::Notice(&format!("{}. Retrying in {}s.", error.message.trim_end_matches('.'), RETRY_DELAYS_SECS[attempt])));
            let wake = Instant::now() + Duration::from_secs(RETRY_DELAYS_SECS[attempt]);
            while Instant::now() < wake {
                if abort.load(Ordering::Relaxed) {
                    return Err(error.message);
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            attempt += 1;
        }
    }

    fn custom_provider(&self, name: &str) -> Option<CustomProvider> {
        let configured = self.state.lock().unwrap().custom_providers.iter().find(|p| p.name == name).cloned();
        // A saved key is enough to use a preset; without one it needs a `custom_providers` entry.
        let keyed = || self.state.lock().unwrap().accounts.iter().any(|a| a.provider == name).then(|| crate::settings::preset(name)).flatten();
        configured.or_else(|| (name == OLLAMA).then(|| self.detected_ollama())).or_else(keyed)
    }

    /// The local Ollama, used without a `custom_providers` entry when it answers.
    fn detected_ollama(&self) -> CustomProvider {
        CustomProvider { name: OLLAMA.into(), base_url: self.ollama_base.clone(), api_key_env: String::new(), api: CustomApi::OpenAi, models: Vec::new() }
    }

    fn model_of(&self, request: &Value) -> Result<Model, String> {
        let id = request["model"].as_str().unwrap_or_default();
        let canonical = models::upgrade_pool_id(id);
        self.catalog().iter().find(|m| m.id == canonical).cloned().ok_or(format!("Unknown model {id}."))
    }

    /// Picks the account for this request and reports a change of account as "Switched to <name>: <reason>".
    fn choose(&self, model: &Model, fell_back: bool, on_delta: &mut dyn FnMut(Delta)) -> Result<Choice, String> {
        let provider = model.provider.as_str();
        // An account removed or a switch turned off in the app counts from the next request, without a restart.
        if provider == antigravity::PROVIDER {
            let mut state = self.state.lock().unwrap();
            self.load_antigravity(&mut state);
            if state.agy_off {
                return Err("Antigravity is turned off in ADE. Turn it on in Settings → Providers, or choose another model with /model.".into());
            }
        }
        let saved: Vec<Account> = self.state.lock().unwrap().accounts.iter().filter(|a| a.provider == provider).cloned().collect();
        // agy and muse sign in and keep their own quota, so there is no account to pick; agy may have several sign-ins.
        let program = match provider {
            antigravity::PROVIDER if saved.is_empty() => Some(antigravity::PROGRAM),
            muse::PROVIDER => Some(muse::PROGRAM),
            _ => None,
        };
        if let Some(program) = program {
            return Ok(Choice::Use(Account { provider: provider.into(), name: program.into(), secret: Secret::ApiKey(String::new()) }));
        }
        if saved.is_empty()
            && let Some(custom) = self.custom_provider(provider)
        {
            return Ok(Choice::Use(Account { provider: custom.name.clone(), name: custom.name, secret: Secret::ApiKey(custom_key(&custom.api_key_env)?) }));
        }
        if saved.is_empty() {
            let hint = if provider == "openrouter" { " or set OPENROUTER_API_KEY" } else { "" };
            return Err(format!("No {provider} account. Use /login{hint}."));
        }
        let (accounts, without_access): (Vec<Account>, Vec<Account>) = saved.into_iter().partition(|a| models::serves(&self.catalog(), model, &a.name));
        if accounts.is_empty() {
            return Err(format!("No {provider} account has access to {}.", model.id));
        }
        // Claude replies carry their windows; polling here from every running agent kept the usage endpoint at 429. Only a
        // start by usage needs the windows of the accounts no reply came from.
        let by_order = self.state.lock().unwrap().start_on == StartOn::Order;
        self.refresh_usage(if provider == "anthropic" && by_order { &[] } else { &accounts }, SCOPED_TTL);
        let mut state = self.state.lock().unwrap();
        let candidates = candidates(&state, &accounts);
        let named = |name: Option<&String>| name.and_then(|name| accounts.iter().position(|a| &a.name == name));
        let pinned = named(state.pinned.get(provider));
        // Started by usage, a session stays on its account until the percent: each move loses the prompt cache.
        let preferred = if by_order { pinned } else { named(state.current.get(provider)).or(pinned) };
        let policy = state.policy.unwrap_or(Policy::LeastUsed);
        // After falling back once, the other provider's accounts are the last resort, so least-used decides.
        let policy = if fell_back && policy == Policy::OtherProvider { Policy::LeastUsed } else { policy };
        let (index, over_limit) = match accounts::pick(&candidates, state.start_on, policy, preferred) {
            Pick::Account(index) => (index, false),
            Pick::OverLimit(index) => (index, true),
            Pick::OtherProvider => return Ok(Choice::Fallback),
            Pick::Blocked { resets_at } => {
                let reset = resets_at.map_or(String::new(), |at| format!(" The first window resets {}.", accounts::resets_in(at)));
                return Err(format!("Every {provider} account reached the percent it switches at.{reset}"));
            }
        };
        let chosen = &accounts[index];
        let previous = state.current.insert(provider.to_string(), chosen.name.clone());
        let Some(previous) = previous.filter(|p| *p != chosen.name) else { return Ok(Choice::Use(chosen.clone())) };
        let previous_index = accounts.iter().position(|a| a.name == previous);
        let reason = match previous_index.map(|i| &candidates[i]) {
            Some(c) if c.limited => format!("{previous} hit a rate limit"),
            Some(Candidate { usage: Some(u), switch_at, .. }) if u.peak() >= *switch_at => format!("{previous} is at {:.0}%", u.peak()),
            _ if Some(index) == pinned => "picked in /account".into(),
            None if without_access.iter().any(|a| a.name == previous) => format!("{previous} has no access to {}", model.id),
            None => format!("{previous} is gone"),
            Some(_) => "it comes first".into(),
        };
        let reason = if over_limit { format!("{reason}; every account reached the percent it switches at, this one has the most room") } else { reason };
        on_delta(Delta::Notice(&format!("Switched to {}: {reason}", chosen.name)));
        Ok(Choice::Use(chosen.clone()))
    }

    /// Takes the windows other agent processes got since this one last asked.
    fn adopt_usage(&self) {
        let file = account_usage::read(&self.home);
        let State { accounts, usage, .. } = &mut *self.state.lock().unwrap();
        for account in accounts {
            let entry = account_usage::entry(&file, account);
            let Some(asked) = entry["asked"].as_u64() else { continue };
            let (known_at, known) = usage.entry(key(account)).or_default();
            if asked > *known_at || known.is_none() {
                *known = Windows::from_json(&entry["usage"]).or(known.take());
                *known_at = asked.max(*known_at);
            }
        }
    }

    /// Keeps the account's windows, `usage` of the ones known until now, and shares new ones with the other agent
    /// processes. `asked`: they were asked for, so the others need not ask for a while even when nothing changed.
    fn keep_usage(&self, account: &Account, asked: bool, usage: impl FnOnce(Option<&Windows>) -> Windows) {
        let now = crate::process::now_ms();
        let mut state = self.state.lock().unwrap();
        if replaced(&state, account) {
            return;
        }
        let known = state.usage.remove(&key(account)).and_then(|(_, known)| known);
        let usage = usage(known.as_ref());
        state.usage.insert(key(account), (now, Some(usage.clone())));
        state.usage_errors.remove(&key(account));
        drop(state);
        if asked || known.as_ref() != Some(&usage) {
            account_usage::keep_usage(&self.home, account, &usage, now);
        }
    }

    /// Adds what the reply cost to an API key's spending; a model without a known price adds nothing.
    fn keep_spent(&self, account: &Account, model: &str, reply: &Reply) {
        if !matches!(&account.secret, Secret::ApiKey(key) if !key.is_empty()) {
            return;
        }
        let request = usage::Request { usage: reply.usage, cache_write_1h: reply.cache_write_1h.unwrap_or(0), billed: reply.billed };
        let dollars = reply.billed.or_else(|| models::price(&self.catalog(), model).map(|price| usage::cost(&request, price)));
        if let Some(dollars) = dollars {
            account_usage::keep_spent(&self.home, account, dollars, crate::process::now_ms());
        }
    }

    /// Fetches windows older than a minute, Claude's older than `claude_ttl`, for OAuth accounts; a failed fetch counts as
    /// unknown, which does not block.
    fn refresh_usage(&self, accounts: &[Account], claude_ttl: Duration) -> Vec<std::thread::JoinHandle<()>> {
        self.adopt_usage();
        let now = crate::process::now_ms();
        // Each stale account is claimed (stamped) under the lock, so concurrent sends do not fetch it too.
        let stale: Vec<&Account> = accounts
            .iter()
            .filter(|account| {
                if !accounts::has_usage(account) {
                    return false;
                }
                let ttl = if account.provider == "anthropic" { claude_ttl } else { USAGE_TTL };
                let mut state = self.state.lock().unwrap();
                let (asked, _) = state.usage.entry(key(account)).or_default();
                let stale = Duration::from_millis(now.saturating_sub(*asked)) >= ttl;
                if stale {
                    *asked = now;
                }
                stale
            })
            .collect();
        // In the background: this pick uses the windows already known (unknown does not block), the next one the fresh ones.
        // Waiting cost every run's first request 0.2-0.6 s; an account over its limit still answers 429 and is switched.
        let mut fetches = Vec::new();
        for account in stale {
            let (client, account) = (self.clone(), account.clone());
            fetches.push(std::thread::spawn(move || {
                let fetched = client.fresh(account.clone()).and_then(|fresh| accounts::fetch_usage(&fresh, client.usage_base(&account.provider)));
                let error = match fetched {
                    Ok(usage) => return client.keep_usage(&account, true, |_| usage),
                    Err(error) => error,
                };
                // A failed fetch, like the usage endpoint's 429, keeps the windows a reply or an earlier fetch gave.
                let mut state = client.state.lock().unwrap();
                if !replaced(&state, &account) {
                    state.usage_errors.insert(key(&account), error.clone());
                    drop(state);
                    account_usage::keep_error(&client.home, &account, &error, crate::process::now_ms());
                }
            }));
        }
        fetches
    }

    /// The API root `accounts::fetch_usage` asks for the provider's windows.
    fn usage_base(&self, provider: &str) -> &str {
        match provider {
            "anthropic" => &self.anthropic_base,
            xai::PROVIDER => &self.xai_billing_base,
            _ => &self.chatgpt_base,
        }
    }

    /// The account with tokens valid for five more minutes, refreshing and saving them when needed.
    fn fresh(&self, account: Account) -> Result<Account, String> {
        let Secret::OAuth(tokens) = &account.secret else { return Ok(account) };
        let valid = |t: &oauth::Tokens| t.expires > crate::process::now_ms() + oauth::REFRESH_MARGIN_MS;
        if valid(tokens) {
            return Ok(account);
        }
        // Refresh tokens rotate, so the check and the refresh share the lock: another process or thread may have refreshed first.
        let mut fresh = None;
        accounts::update(&self.home, |list| {
            let Some(slot) = list.iter_mut().find(|a| a.provider == account.provider && a.name == account.name) else {
                return Err(format!("{} is no longer saved. Use /login again.", account.name));
            };
            let Secret::OAuth(tokens) = &slot.secret else {
                fresh = Some(slot.clone());
                return Ok(());
            };
            if !valid(tokens) {
                let refreshed = match slot.provider.as_str() {
                    "anthropic" => oauth::refresh_claude(&tokens.refresh),
                    "openai-codex" => oauth::refresh_codex(&tokens.refresh),
                    copilot::PROVIDER => copilot::refresh(&tokens.refresh, tokens.enterprise.as_deref()),
                    xai::PROVIDER => xai::refresh(&tokens.refresh),
                    other => Err(format!("{other} has no OAuth refresh.")),
                }
                .map_err(|e| format!("Cannot refresh {}: {e} Use /login again.", slot.name))?;
                slot.secret = Secret::OAuth(oauth::Tokens { account_id: refreshed.account_id.clone().or_else(|| tokens.account_id.clone()), ..refreshed });
            }
            fresh = Some(slot.clone());
            Ok(())
        })?;
        self.reload_saved()?;
        Ok(fresh.expect("update ran the closure"))
    }

    /// The model `other-provider` and failover move a request to: `accounts.fallback_model`, or the other provider's default.
    fn fallback_model(&self, provider: &str) -> Option<Model> {
        let configured = self.state.lock().unwrap().fallback_model.clone();
        let catalog = self.catalog();
        let model = match configured.as_str() {
            "" if provider == "anthropic" => catalog.iter().find(|m| m.provider == "openai-codex"),
            "" => models::default_claude(&catalog),
            id => catalog.iter().find(|m| m.id == id),
        };
        model.filter(|m| m.provider != provider).cloned()
    }

    /// `try_send` in `thread`: a continue request with only the new messages when the API holds the rest, else a create.
    fn try_send_in_thread(&self, account: &Account, request: &Value, thread: &mut MessageThread, abort: &AtomicBool, on_delta: &mut dyn FnMut(Delta)) -> Result<Reply, ApiError> {
        let owner = key(account);
        let (body, continued) = match thread.continue_request(&owner, request) {
            Some(body) => (body, true),
            None => {
                let mut body = request.clone();
                body["thread"] = json!({"type": "create"});
                (body, false)
            }
        };
        let error = match self.try_send(account, &body, abort, on_delta) {
            Ok(reply) => {
                thread.record(owner, request, &reply);
                return Ok(Reply { thread: Some(if continued { "continue" } else { "create" }), ..reply });
            }
            Err(error) => error,
        };
        // A 404 right after a replay: the API may be unable to store a conversation this large.
        if error.code == "thread_unsupported_request" || (continued && error.code == "thread_not_found" && thread.replayed) {
            thread.unsupported_model = request["model"].clone();
            return self.try_send(account, request, abort, on_delta);
        }
        // A 400 the create names no thread code for: the beta header or the model may not take threads, which
        // the same turn without a thread tells apart from a request the API refuses either way.
        if !continued && error.code == "invalid_request_error" {
            let reply = self.try_send(account, request, abort, on_delta)?;
            thread.unsupported_model = request["model"].clone();
            return Ok(reply);
        }
        // An unknown 400 on a continue gets a replay too, as Claude Code does: a create shows whether the thread caused it.
        if !continued || !(THREAD_LOST.contains(&error.code.as_str()) || error.code == "invalid_request_error") {
            return Err(error);
        }
        // The API no longer holds the thread, or a dropped stream already continued it: send the whole conversation again.
        thread.last = None;
        let reply = self.try_send_in_thread(account, request, thread, abort, on_delta)?;
        thread.replayed = true;
        Ok(reply)
    }

    /// A turn in the account's `agy acp` process; after an error the next turn starts a new one, since agy's state is
    /// then unknown. Out of quota, the turn moves to the next account, unless agy already said or ran something: that
    /// would happen twice, so only the next turn moves.
    fn send_to_agy(&self, account: &Account, request: &Value, abort: &AtomicBool, on_delta: &mut dyn FnMut(Delta)) -> Result<Reply, ApiError> {
        let profile = if let Secret::Agy(profile) = &account.secret { profile.clone() } else { antigravity::Profile::default() };
        let used: Vec<_> = self.state.lock().unwrap().accounts.iter().filter_map(|a| if let Secret::Agy(profile) = &a.secret { Some(profile.clone()) } else { None }).collect();
        let mut agy = self.agy.lock().unwrap();
        // A process of a removed account ends here; the others keep their conversations.
        agy.retain(|(running, _)| *running == profile || used.contains(running));
        let at = match agy.iter().position(|(running, _)| *running == profile) {
            Some(at) => at,
            None => {
                let started = antigravity::Agy::spawn(&profile).map_err(ApiError::fatal)?;
                agy.push((profile, started));
                agy.len() - 1
            }
        };
        let mut began = false;
        let mut watched = |delta: Delta| {
            began = true;
            on_delta(delta);
        };
        let sent = agy[at].1.send(request, abort, &mut watched);
        let Err(mut error) = sent else { return sent };
        agy.remove(at);
        drop(agy);
        let several = self.state.lock().unwrap().accounts.iter().filter(|a| a.provider == antigravity::PROVIDER).count() > 1;
        if several && antigravity::out_of_quota(&error.message) {
            if began {
                self.limit(account, AGY_LIMITED_FOR);
                error.message = format!("{} The next message goes to another Antigravity account.", error.message);
            } else {
                error.quota = true;
            }
        }
        Err(error)
    }

    /// A turn in the `muse serve` process; after an error the next turn starts a new one, since Muse's state is then unknown.
    fn send_to_muse(&self, request: &Value, abort: &AtomicBool, on_delta: &mut dyn FnMut(Delta)) -> Result<Reply, ApiError> {
        let catalog = self.catalog();
        let efforts = catalog.iter().find(|m| m.id == request["model"]).map_or(&[][..], |m| &m.efforts);
        let mut running = self.muse.lock().unwrap();
        let muse = match &mut *running {
            Some(muse) => muse,
            None => running.insert(muse::Muse::spawn(&[]).map_err(ApiError::fatal)?),
        };
        let reply = muse.send(request, efforts, abort, on_delta);
        if reply.is_err() {
            *running = None;
        }
        reply
    }

    /// The request `account` sends for `request`, and the parser its reply stream needs.
    fn outgoing(&self, account: &Account, request: &Value) -> Result<Outgoing, ApiError> {
        let (headroom, headroom_token, anthropic_web_tools, codex_web_search, search_limit) = {
            let state = self.state.lock().unwrap();
            (state.headroom.clone(), state.headroom_token.clone(), state.anthropic_web_tools, !state.codex_web_search_refused, state.web_search_max_uses)
        };
        let anthropic_base = headroom.clone().unwrap_or_else(|| self.anthropic_base.clone());
        let chatgpt_base = headroom.as_ref().map_or_else(|| self.chatgpt_base.clone(), |url| format!("{url}/backend-api"));
        let proxy_token = headroom.as_ref().map(|_| headroom_token).filter(|token| !token.is_empty());
        let custom = self.custom_provider(&account.provider);
        let catalog = self.catalog();
        let fitted = fit(request, account, catalog.iter().find(|m| m.id == request["model"]));
        let request = fitted.as_ref().unwrap_or(request);
        let without_google_thoughts;
        let has_google_thoughts = || request["messages"].as_array().into_iter().flatten().filter_map(|m| m["content"].as_array()).flatten().any(is_google_thought);
        let request = if !has_google_thoughts() {
            request
        } else {
            without_google_thoughts = drop_google_thoughts(request);
            &without_google_thoughts
        };
        let cleared_here;
        let request = if request.get("context_management").is_none() {
            request
        } else {
            cleared_here = request::clear_tool_uses(request);
            &cleared_here
        };
        let (call, mut body, parser) = match (account.provider.as_str(), &account.secret) {
            (_, Secret::ApiKey(key)) if let Some(custom) = &custom => {
                let id = request["model"].as_str().unwrap_or_default();
                let id = id.split_once('/').map_or(id, |(_, id)| id);
                if custom.api == CustomApi::Anthropic {
                    let call = self.http.post(format!("{}/v1/messages", custom.base_url)).header("anthropic-version", "2023-06-01").header("x-api-key", key);
                    let mut body = request.clone();
                    body["model"] = json!(id);
                    // Adaptive thinking, its effort and speed are Anthropic-only fields that other Messages servers reject.
                    for field in ["thinking", "output_config", "speed"] {
                        body.as_object_mut().expect("a request is an object").remove(field);
                    }
                    (call, body, Parser::Messages)
                } else if custom.api == CustomApi::Responses {
                    let efforts = catalog.iter().find(|m| m.id == request["model"]).map_or(&[][..], |m| &m.efforts);
                    let mut body = codex::request(request, &self.cache_key, efforts, false);
                    body["model"] = json!(id);
                    if custom.name == meta::PRESET {
                        meta::conform(&mut body);
                    }
                    let call = self.http.post(format!("{}/responses", custom.base_url)).header("accept", "text/event-stream");
                    let call = if key.is_empty() { call } else { call.header("authorization", format!("Bearer {key}")) };
                    (call, body, Parser::Codex)
                } else {
                    let call = self.http.post(format!("{}/chat/completions", custom.base_url)).header("accept", "text/event-stream");
                    let call = if key.is_empty() { call } else { call.header("authorization", format!("Bearer {key}")) };
                    (call, openai_chat::request(request, id), Parser::OpenAiChat)
                }
            }
            (accounts::POOL, Secret::Pool { url, token }) if !models::pool_claude(request["model"].as_str().unwrap_or_default()) => {
                let id = request["model"].as_str().unwrap_or_default();
                let efforts = catalog.iter().find(|m| m.id == id).map_or(&[][..], |m| &m.efforts);
                let id = models::pool_id(id).unwrap_or(id);
                let mut body = if id.starts_with("grok") { xai::request(request, &self.cache_key) } else { codex::request(request, &self.cache_key, efforts, codex_web_search) };
                body["model"] = json!(id);
                let call = self.http.post(format!("{url}/api/v1/pool/v1/responses")).header("x-api-key", token).header("accept", "text/event-stream").header("x-session-id", &self.cache_key);
                (call, body, Parser::Codex)
            }
            ("anthropic" | accounts::POOL, secret) => {
                // Headroom and ANTHROPIC_BASE_URL stand in for Anthropic; a pool is another server.
                let call = match secret {
                    Secret::Pool { url, .. } => self.http.post(format!("{url}/api/v1/pool/v1/messages")),
                    _ => with_proxy_token(self.http.post(format!("{anthropic_base}/v1/messages")), proxy_token.as_deref()),
                };
                let call = call.header("anthropic-version", "2023-06-01");
                let mut body = request.clone();
                request::use_anthropic_web_tools(&mut body, anthropic_web_tools, search_limit);
                defer_rare_tools(&mut body);
                // Anthropic has one fast tier.
                if body["speed"] == "ultrafast" {
                    body["speed"] = json!("fast");
                }
                // Every request of a thread names its beta; the API compares the set with the create's.
                let betas = if body.get("thread").is_some() { format!(",{MESSAGE_THREADS_BETA}") } else { String::new() };
                match secret {
                    Secret::ApiKey(key) => (call.header("x-api-key", key).header("anthropic-beta", format!("{THINKING_BETA}{betas}")), body, Parser::Messages),
                    // The session id keeps this agent on the subscription that holds its prompt cache.
                    Secret::Pool { token, .. } => {
                        let id = request["model"].as_str().unwrap_or_default();
                        body["model"] = json!(models::pool_id(id).unwrap_or(id));
                        (call.header("x-api-key", token).header("anthropic-beta", format!("{THINKING_BETA}{betas}")).header("x-session-id", &self.cache_key), body, Parser::Messages)
                    }
                    Secret::OAuth(tokens) => {
                        // A continue carries no system: the thread keeps the create's, identity block included.
                        if body["thread"]["type"] != "continue" {
                            let mut system = vec![json!({"type": "text", "text": CLAUDE_CODE_IDENTITY})];
                            system.extend(body["system"].as_array().cloned().unwrap_or_default());
                            body["system"] = json!(system);
                        }
                        let call = call
                            .header("authorization", format!("Bearer {}", tokens.access))
                            .header("anthropic-beta", format!("claude-code-20250219,oauth-2025-04-20,{THINKING_BETA}{betas}"))
                            .header("user-agent", CLAUDE_CODE_USER_AGENT)
                            .header("x-app", "cli")
                            .header("anthropic-dangerous-direct-browser-access", "true");
                        (call, body, Parser::Messages)
                    }
                    Secret::Agy(_) => unreachable!("try_send gives Antigravity turns to agy"),
                }
            }
            ("openrouter", Secret::ApiKey(key)) => {
                // OpenRouter's Anthropic-compatible Messages endpoint serves every model, so the Anthropic stream parser reads it.
                let call = self
                    .http
                    .post(format!("{}/v1/messages", self.openrouter_base))
                    .header("anthropic-version", "2023-06-01")
                    .header("anthropic-beta", THINKING_BETA)
                    .header("authorization", format!("Bearer {key}"));
                let mut body = request.clone();
                // A clef router asks for its first free model; OpenRouter moves to the next on a rate limit or outage.
                if let Some((first, rest)) = models::free_route(&self.catalog(), request["model"].as_str().unwrap_or_default()).split_first() {
                    body["model"] = json!(first.id);
                    body["fallbacks"] = rest.iter().map(|m| json!({"model": m.id})).collect();
                }
                // Speed is an Anthropic API field, unknown to OpenRouter.
                body.as_object_mut().expect("a request is an object").remove("speed");
                let anthropic_model = body["model"].as_str().unwrap_or_default().starts_with("anthropic/");
                // OpenRouter rejects the whole request when a non-Anthropic model gets block_binding.
                if !anthropic_model && let Some(thinking) = body.get_mut("thinking").and_then(Value::as_object_mut) {
                    thinking.remove("block_binding");
                }
                // A strict tool routes deepseek-v4.1-flash to Particle AI, which answers 400 unsupported_strict_tool_schema once ~290 tools are listed.
                if !anthropic_model && let Some(tools) = body.get_mut("tools").and_then(Value::as_array_mut) {
                    for tool in tools {
                        tool.as_object_mut().expect("a tool is an object").remove("strict");
                    }
                }
                (call, body, Parser::Messages)
            }
            (copilot::PROVIDER, Secret::OAuth(tokens)) => {
                let id = request["model"].as_str().unwrap_or_default();
                let body = openai_chat::request(request, id.strip_prefix("github-copilot/").unwrap_or(id));
                let mut call = self
                    .http
                    .post(format!("{}/chat/completions", copilot::base_url(&tokens.access, tokens.enterprise.as_deref())))
                    .header("accept", "text/event-stream")
                    .header("authorization", format!("Bearer {}", tokens.access));
                for (name, value) in copilot::HEADERS.into_iter().chain(copilot::request_headers(&body)) {
                    call = call.header(name, value);
                }
                (call, body, Parser::OpenAiChat)
            }
            ("openai-codex", Secret::OAuth(tokens)) => {
                let call = with_proxy_token(self.http.post(format!("{chatgpt_base}/codex/responses")), proxy_token.as_deref())
                    .header("authorization", format!("Bearer {}", tokens.access))
                    .header("chatgpt-account-id", tokens.account_id.as_deref().unwrap_or_default())
                    .header("OpenAI-Beta", "responses=experimental")
                    .header("originator", "pi")
                    .header("accept", "text/event-stream")
                    .header("session-id", &self.cache_key);
                let listed = catalog.iter().find(|m| m.provider == "openai-codex" && m.id == request["model"]);
                (call, codex::request(request, &self.cache_key, listed.map_or(&[], |m| &m.efforts), codex_web_search), Parser::Codex)
            }
            ("openai-codex", Secret::ApiKey(key)) => {
                let call = self.http.post(format!("{}/responses", self.openai_base)).header("authorization", format!("Bearer {key}")).header("accept", "text/event-stream");
                let listed = catalog.iter().find(|m| m.provider == "openai-codex" && m.id == request["model"]);
                (call, codex::request(request, &self.cache_key, listed.map_or(&[], |m| &m.efforts), codex_web_search), Parser::Codex)
            }
            (xai::PROVIDER, Secret::OAuth(tokens)) => {
                let call = self
                    .http
                    .post(format!("{}/responses", self.xai_base))
                    .header("authorization", format!("Bearer {}", tokens.access))
                    .header("accept", "text/event-stream")
                    .header("x-grok-conv-id", &self.cache_key);
                (call, xai::request(request, &self.cache_key), Parser::Codex)
            }
            (provider, Secret::ApiKey(_) | Secret::Pool { .. } | Secret::Agy(_)) => return Err(ApiError::fatal(format!("{provider} accounts need /login, not an API key."))),
            (provider, Secret::OAuth(_)) => return Err(ApiError::fatal(format!("{provider} accounts need an API key, not /login."))),
        };
        if parser == Parser::Messages {
            // Reasoning a ChatGPT turn encrypted is OpenAI's to read; Messages servers reject its signature.
            drop_blocks(&mut body, codex::is_reasoning);
        }
        // Other Messages servers and the headroom proxy may not read a compressed body.
        let gzip = match &account.secret {
            Secret::Pool { url, .. } => self.state.lock().unwrap().pools.get(url).is_some_and(|pool| pool.gzip && !pool.gzip_refused),
            _ => account.provider == "anthropic" && custom.is_none() && headroom.is_none() && self.anthropic_base == ANTHROPIC_API,
        };
        let hint = headroom.map(|url| format!(" Is `headroom proxy` running on {url}?")).unwrap_or_default();
        Ok(Outgoing { call, body, parser, hint, gzip })
    }

    fn try_send(&self, account: &Account, request: &Value, abort: &AtomicBool, on_delta: &mut dyn FnMut(Delta)) -> Result<Reply, ApiError> {
        if account.provider == antigravity::PROVIDER {
            return self.send_to_agy(account, request, abort, on_delta);
        }
        if account.provider == muse::PROVIDER {
            return self.send_to_muse(request, abort, on_delta);
        }
        let Outgoing { call, body, parser, hint, gzip } = self.outgoing(account, request)?;
        let call = call.header("content-type", "application/json");
        let body = body.to_string();
        // nginx refuses it from its Content-Length and may cut the connection mid-upload, which reads as a network error and is retried.
        if account.is_pool() && body.len() > pool_upload::MAX_BODY {
            return Err(ApiError::fatal(format!("{TOO_LARGE}: the request is {}; the pool takes up to 32 MB.", crate::tools::format_size(body.len()))));
        }
        let (call, body) = if gzip { (call.header("content-encoding", "gzip"), gzipped(body.as_bytes())) } else { (call, body.into_bytes()) };
        let sent = if let Secret::Pool { url, .. } = &account.secret
            && body.len() >= pool_upload::THRESHOLD
        {
            let mut upload = pool_upload::Upload::new(&self.home, url, &body, abort).map_err(|e| ApiError::fatal(e.to_string()))?;
            call.config().timeout_send_body(Some(STREAM_IDLE)).build().header("content-length", body.len()).send(ureq::SendBody::from_reader(&mut upload))
        } else {
            call.send(body)
        };
        let response = sent.map_err(|e| ApiError::retryable(format!("Request failed: {e}.{hint}")))?;
        let status = response.status().as_u16();
        if let Secret::Pool { url, .. } = &account.secret {
            self.keep_pool_accepts(url, &response);
            // The server says on every answer that it reads gzip, so an older one took its place.
            if gzip && matches!(status, 400 | 415) && !pool_accepts(&response, "gzip") {
                self.state.lock().unwrap().pools.entry(url.clone()).or_default().gzip_refused = true;
                return Err(ApiError { code: GZIP_REFUSED.into(), ..ApiError::fatal(format!("API error {status}: the pool refused a gzipped request.")) });
            }
        }
        if ((account.provider == "anthropic" && account.is_oauth()) || account.is_pool())
            && let Some(mut usage) = accounts::parse_claude_headers(response.headers())
        {
            self.keep_usage(account, false, |known| {
                if let Some(known) = known {
                    usage.keep_scoped(known, accounts::overage_header(response.headers()), crate::process::now_ms());
                }
                usage
            });
        }
        let mut reader = watched_body(response.into_body().into_reader(), abort, STREAM_IDLE);
        if status != 200 {
            let mut text = String::new();
            let _ = std::io::Read::read_to_string(&mut reader, &mut text);
            let quota = status == 429 || (status == 529 && text.contains("quota"));
            let retryable = status == 408 || status == 429 || status >= 500;
            let error: Value = serde_json::from_str(&text).unwrap_or_default();
            let code = error["error"]["details"]["error_code"].as_str().or(error["error"]["type"].as_str()).unwrap_or_default().to_string();
            let message = match text.trim() {
                "" => format!("API error {status}."),
                body => format!("API error {status}: {body}"),
            };
            return Err(ApiError { message, retryable, quota, code });
        }
        match parser {
            Parser::Messages => parse_stream(&mut reader, abort, on_delta),
            Parser::OpenAiChat => openai_chat::parse_stream(&mut reader, abort, on_delta),
            Parser::Codex => codex::parse_stream(&mut reader, abort, on_delta),
        }
    }

    fn keep_pool_accepts(&self, url: &str, response: &ureq::http::Response<ureq::Body>) {
        // A gateway in front of the server answers 502 for it without the header.
        if response.status().is_server_error() && !response.headers().contains_key(POOL_ACCEPTS) {
            return;
        }
        let mut state = self.state.lock().unwrap();
        let pool = state.pools.entry(url.to_string()).or_default();
        pool.gzip = pool_accepts(response, "gzip");
        pool.threads = pool_accepts(response, "message-threads");
    }

    /// Subscriptions, then API keys, by provider order, each provider's accounts in the priority order failover tries them.
    pub fn accounts(&self) -> Vec<AccountView> {
        let state = self.state.lock().unwrap();
        let now = Instant::now();
        let mut views: Vec<AccountView> = state
            .accounts
            .iter()
            .map(|a| AccountView {
                provider: a.provider.clone(),
                name: a.name.clone(),
                oauth: a.is_subscription(),
                account_id: a.account_id().map(String::from),
                usage: state.usage.get(&key(a)).and_then(|(_, u)| u.clone()),
                current: state.current.get(&a.provider) == Some(&a.name),
                pinned: state.pinned.get(&a.provider) == Some(&a.name),
                status: status(&state, a, now),
            })
            .collect();
        let rank = |provider: &str| state.provider_order.iter().position(|listed| *listed == provider).unwrap_or(usize::MAX);
        views.sort_by_key(|a| (!a.oauth, rank(&a.provider)));
        views
    }

    /// Fetches every OAuth account's windows that are older than a minute, for /account.
    pub fn refresh_all_usage(&self) {
        let accounts = self.state.lock().unwrap().accounts.clone();
        for fetch in self.refresh_usage(&accounts, USAGE_TTL) {
            let _ = fetch.join();
        }
    }

    /// `agent --account-usage`, which ADE asks: every saved account with its windows as they are now, what its key spent,
    /// and whether the next session of its provider starts on it.
    pub fn usage_report(&self) -> Value {
        let accounts = self.state.lock().unwrap().accounts.clone();
        for fetch in self.refresh_usage(&accounts, SCOPED_TTL) {
            let _ = fetch.join();
        }
        let (file, now) = (account_usage::read(&self.home), crate::process::now_ms());
        let state = self.state.lock().unwrap();
        let rows = accounts.iter().filter(|account| account.provider != antigravity::PROVIDER).map(|account| {
            let entry = account_usage::entry(&file, account);
            let usage = Windows::from_json(&entry["usage"]).map(|usage| usage.at(now));
            let windows: Vec<Value> = usage.iter().flat_map(Windows::switching_windows).map(|(name, w)| json!({"window": name, "used": w.used, "resets_at": w.resets_at})).collect();
            json!({
                "provider": account.provider,
                "name": account.name,
                "next": likely_account(&state, &account.provider).is_some_and(|next| next.name == account.name),
                "windows": windows,
                "read_at": entry["at"],
                "error": entry["error"],
                "spent": account_usage::spent(entry, now),
            })
        });
        rows.collect()
    }

    /// Update the pool in place so changing its token preserves its URL and priority.
    pub fn pool_token(&self, name: &str, replacement: Option<&str>) -> Result<String, String> {
        let missing = || format!("Select a saved UsageFleet account with /account. Could not find {name}.");
        let target = |a: &Account| a.provider == accounts::POOL && a.name == name;
        if let Some(new_token) = replacement {
            accounts::update(&self.home, |list| {
                let Some(Account { secret: Secret::Pool { token, .. }, .. }) = list.iter_mut().find(|a| target(a)) else { return Err(missing()) };
                new_token.clone_into(token);
                Ok(())
            })?;
            self.reload_replaced(&format!("{}/{name}", accounts::POOL))?;
        }
        let state = self.state.lock().unwrap();
        let Some(Account { secret: Secret::Pool { token, .. }, .. }) = state.accounts.iter().find(|a| target(a)) else { return Err(missing()) };
        Ok(if token.chars().count() <= 7 { "…".into() } else { format!("{}…", token.chars().take(7).collect::<String>()) })
    }

    /// Saves an account, replacing one with the same provider and name and dropping that one's cached usage.
    pub fn add(&self, account: Account) -> Result<(), String> {
        let usage_key = key(&account);
        accounts::update(&self.home, |list| {
            list.retain(|a| a.provider != account.provider || a.name != account.name);
            list.push(account);
            Ok(())
        })?;
        self.reload_replaced(&usage_key)
    }

    fn reload_replaced(&self, id: &str) -> Result<(), String> {
        let mut state = self.state.lock().unwrap();
        forget(&mut state, id);
        self.load_accounts(&mut state)
    }

    pub fn remove(&self, provider: &str, name: &str) -> Result<(), String> {
        kept_by_app(provider)?;
        accounts::update(&self.home, |list| {
            let before = list.len();
            list.retain(|a| a.provider != provider || a.name != name);
            if list.len() == before { Err(format!("{name} is not a saved account.")) } else { Ok(()) }
        })?;
        self.reload_saved()?;
        Ok(())
    }

    /// Swaps the account with the one before (`up`) or after it among its provider's accounts of the same kind, subscriptions
    /// or API keys; at either end nothing moves.
    pub fn move_account(&self, provider: &str, name: &str, up: bool) -> Result<(), String> {
        kept_by_app(provider)?;
        accounts::update(&self.home, |list| {
            let moved = list.iter().find(|a| a.provider == provider && a.name == name).ok_or(format!("{name} is not a saved account."))?;
            let same: Vec<usize> = (0..list.len()).filter(|i| list[*i].provider == provider && list[*i].is_subscription() == moved.is_subscription()).collect();
            let at = same.iter().position(|i| list[*i].name == name).expect("the account is one of its kind");
            let neighbor = if up { at.checked_sub(1) } else { Some(at + 1) };
            if let Some(&neighbor) = neighbor.and_then(|n| same.get(n)) {
                list.swap(same[at], neighbor);
            }
            Ok(())
        })?;
        self.reload_saved()?;
        Ok(())
    }

    /// Name and provider account id of the account `likely_account` names.
    pub fn account(&self, provider: &str) -> Option<(String, Option<String>)> {
        let state = self.state.lock().unwrap();
        let account = likely_account(&state, provider)?;
        Some((account.name.clone(), account.account_id().map(String::from)))
    }

    /// After a plugin refused the account `model_id` would use until `until_ms`: marks it limited until then and picks
    /// the next account. False when the pick stays on it, as with switching off or every account over its limit.
    pub fn switch_account_until(&self, model_id: &str, until_ms: u64) -> bool {
        let catalog = self.catalog();
        let Some(model) = catalog.iter().find(|m| m.id == model_id).cloned() else { return false };
        let blocked = {
            let mut state = self.state.lock().unwrap();
            let Some(blocked) = account_for(&state, &catalog, &model).map(key) else { return false };
            let until = Instant::now() + Duration::from_millis(until_ms.saturating_sub(crate::process::now_ms()));
            state.limited.insert(blocked.clone(), until);
            blocked
        };
        matches!(self.choose(&model, false, &mut |_| {}), Ok(Choice::Use(next)) if key(&next) != blocked)
    }

    /// The account's last fetched subscription windows; None for API keys and before the first fetch.
    pub fn account_usage(&self, provider: &str, name: &str) -> Option<accounts::Usage> {
        self.state.lock().unwrap().usage.get(&format!("{provider}/{name}")).and_then(|(_, usage)| usage.clone())
    }

    /// The subscription windows of the account `model_id` would use now, a usagefleet pool included; None as in `account_usage`.
    pub fn model_usage(&self, model_id: &str) -> Option<accounts::Usage> {
        let catalog = self.catalog();
        let model = catalog.iter().find(|model| model.id == model_id)?;
        let state = self.state.lock().unwrap();
        let account = key(account_for(&state, &catalog, model)?);
        state.usage.get(&account).and_then(|(_, usage)| usage.clone())
    }

    /// Claude's window of one model comes only from the usage endpoint, never with a reply, so an open window asks for it
    /// here: rarely, because that endpoint allows a few calls per token. A failure leaves the known windows as they are.
    pub fn refresh_scoped_usage(&self, model_id: &str, on_done: impl FnOnce() + Send + 'static) {
        let catalog = self.catalog();
        let Some(model) = catalog.iter().find(|model| model.id == model_id && model.provider == "anthropic") else { return };
        let account = {
            let mut state = self.state.lock().unwrap();
            let Some(account) = account_for(&state, &catalog, model).filter(|account| account.is_oauth()).cloned() else { return };
            if state.scoped_asked.get(&key(&account)).is_some_and(|at| at.elapsed() < SCOPED_TTL) {
                return;
            }
            state.scoped_asked.insert(key(&account), Instant::now());
            account
        };
        let client = self.clone();
        std::thread::spawn(move || {
            let known = client.account_usage(&account.provider, &account.name);
            let fetched = client.fresh(account.clone()).and_then(|fresh| accounts::fetch_usage(&fresh, client.usage_base("anthropic")));
            if let Ok(usage) = fetched {
                client.keep_usage(&account, true, |now| usage.after(known.as_ref(), now, crate::process::now_ms()));
                on_done();
            }
        });
    }

    /// Provider to saved account name for each provider account id in `ids`; ids of accounts no longer saved drop out.
    pub fn account_names(&self, ids: &HashMap<String, String>) -> HashMap<String, String> {
        let state = self.state.lock().unwrap();
        let mut names = HashMap::new();
        for account in &state.accounts {
            if account.account_id().is_some_and(|id| ids.get(&account.provider).is_some_and(|wanted| wanted == id)) {
                names.insert(account.provider.clone(), account.name.clone());
            }
        }
        names
    }

    /// `agent doctor`: one line per account, `OK` with the ping time and usage or `FAIL` with the provider's error unchanged.
    pub fn doctor(&self, provider: Option<&str>) -> Vec<Result<String, String>> {
        let accounts: Vec<Account> = self.current_accounts().into_iter().filter(|a| provider.is_none_or(|p| a.provider == p)).collect();
        accounts.iter().map(|a| self.check(a).map(|line| format!("OK   {} {line}", key(a))).map_err(|error| format!("FAIL {} {error}", key(a)))).collect()
    }

    /// Runs `doctor`'s check on every account, each on its own thread, as their /account status; `on_done` runs after each.
    pub fn check_accounts(&self, on_done: impl Fn() + Clone + Send + 'static) {
        for account in self.current_accounts() {
            if !checking(&mut self.state.lock().unwrap(), &account) {
                continue;
            }
            let (client, on_done) = (self.clone(), on_done.clone());
            std::thread::spawn(move || {
                let status = match client.check(&account) {
                    Ok(_) => AccountStatus::Working,
                    Err(error) => AccountStatus::Failed(error),
                };
                let mut state = client.state.lock().unwrap();
                // Not for another login saved under this name since the check began.
                if !replaced(&state, &account) {
                    // A ping that went through outweighs an older 429.
                    if status == AccountStatus::Working {
                        state.limited.remove(&key(&account));
                    }
                    state.checks.insert(key(&account), status);
                }
                drop(state);
                on_done();
            });
        }
    }

    /// Refreshes an expired token, lists models and sends a one-token ping on the cheapest one.
    fn check(&self, account: &Account) -> Result<String, String> {
        let account = self.fresh(account.clone())?;
        if account.provider == antigravity::PROVIDER {
            // agy lists models only when signed in; a ping would spend a turn of the plan.
            let listed = self.list_models(&account)?;
            return if listed.is_empty() { Err("Not signed in.".into()) } else { Ok(format!("{} models", listed.len())) };
        }
        let request = match account.provider.as_str() {
            "openrouter" => {
                // Every key may use the public list's free models, so the ping costs nothing; a rate-limited one moves on to the next.
                let listed = fetch_models(models_agent().get(format!("{}/v1/models", self.openrouter_base)), models::parse_openrouter)?;
                let free: Vec<Model> = listed.into_iter().filter(|m| m.id.ends_with(":free")).take(4).collect();
                let (first, rest) = free.split_first().ok_or("The model list has no free model.")?;
                let mut request = plain_request(&first.id, "Reply with one word.", "ping", 1);
                request["fallbacks"] = rest.iter().map(|m| json!({"model": m.id})).collect();
                request
            }
            // OpenAI's own list names embedding and audio models too; the catalog kept the ones that run the agent.
            "openai-codex" if !account.is_oauth() => {
                let served: Vec<Model> = self.catalog().iter().filter(|m| m.provider == "openai-codex" && m.accounts.contains(&account.name)).cloned().collect();
                let newest = served.first().ok_or("The catalog lists no model of this key.")?;
                plain_request(&models::small_model(&served, newest).id, "Reply with one word.", "ping", 1)
            }
            _ => {
                let listed = self.list_models(&account)?;
                let newest = listed.first().ok_or("The model list is empty.")?;
                plain_request(&models::small_model(&listed, newest).id, "Reply with one word.", "ping", 1)
            }
        };
        let started = Instant::now();
        let ping = || self.try_send(&account, &request, &AtomicBool::new(false), &mut |_| {});
        ping().or_else(|error| if error.code == GZIP_REFUSED { ping() } else { Err(error) }).map_err(|e| e.message)?;
        let pinged = format!("{} in {:.1}s", request["model"].as_str().unwrap_or_default(), started.elapsed().as_secs_f64());
        if !account.is_oauth() && !account.is_pool() {
            return Ok(pinged);
        }
        let from_ping = if account.provider == "anthropic" || account.is_pool() { self.account_usage(&account.provider, &account.name) } else { None };
        let fetched = match from_ping {
            Some(usage) => Ok(usage),
            None => accounts::fetch_usage(&account, self.usage_base(&account.provider)),
        };
        let usage = match fetched {
            Ok(usage) => match usage.five_hour {
                Some(five_hour) => format!("5h {}, 7d {}", usage.percent(five_hour), usage.percent(usage.seven_day)),
                None => format!("7d {}", usage.percent(usage.seven_day)),
            },
            Err(error) => error,
        };
        Ok(format!("{pinged}, {usage}"))
    }
}

/// The request with the nearest the model takes where it takes no such effort, speed or access; None when it takes all.
fn fit(request: &Value, account: &Account, model: Option<&Model>) -> Option<Value> {
    let efforts = model.map_or(&[][..], |model| &model.efforts);
    let claude = account.provider == "anthropic" || (account.is_pool() && request["model"].as_str().is_some_and(models::pool_claude));
    let asked = request["output_config"]["effort"].as_str();
    let effort = asked.map(|asked| match asked {
        "persistent" if !efforts.iter().any(|effort| effort == "persistent") => "max",
        asked => asked,
    });
    let effort = effort.map(|effort| if claude && !efforts.is_empty() { codex::effort(effort, efforts) } else { effort }).filter(|effort| *effort != "none" && Some(*effort) != asked);
    let slower = request["speed"] == "ultrafast" && model.is_some_and(|model| !model.speeds.is_empty() && !model.speeds.iter().any(|speed| speed == "ultrafast"));
    let program = request["cyber_access"].as_str();
    let closed = program.is_some_and(|program| account.provider != "openai-codex" || !account.is_oauth() || !model.is_some_and(|model| model.cyber.iter().any(|known| known == program)));
    if effort.is_none() && !slower && !closed {
        return None;
    }
    let mut fitted = request.clone();
    if let Some(effort) = effort {
        fitted["output_config"]["effort"] = json!(effort);
    }
    if slower {
        fitted["speed"] = json!("fast");
    }
    if closed {
        fitted.as_object_mut().expect("a request is an object").remove("cyber_access");
    }
    Some(fitted)
}

fn moved_to(request: &mut Value, model: &Model) {
    request["model"] = json!(model.id);
    request["max_tokens"] = json!(request["max_tokens"].as_u64().unwrap_or(model.max_tokens).min(model.max_tokens));
}

/// A running check first, then a rate limit, the last check, the last usage fetch.
fn status(state: &State, account: &Account, now: Instant) -> AccountStatus {
    let key = key(account);
    let check = state.checks.get(&key);
    if check == Some(&AccountStatus::Checking) {
        return AccountStatus::Checking;
    }
    if state.limited.get(&key).is_some_and(|until| *until > now) {
        return AccountStatus::Limited;
    }
    if let Some(check) = check {
        return check.clone();
    }
    if let Some(error) = state.usage_errors.get(&key) {
        return AccountStatus::Failed(error.clone());
    }
    match state.usage.get(&key) {
        Some((_, Some(_))) => AccountStatus::Working,
        _ => AccountStatus::Unchecked,
    }
}

fn key(account: &Account) -> String {
    format!("{}/{}", account.provider, account.name)
}

/// Drops what is known of the account under `id`, a `key`.
fn forget(state: &mut State, id: &str) {
    state.limited.remove(id);
    state.usage.remove(id);
    state.usage_errors.remove(id);
    state.checks.remove(id);
    state.scoped_asked.remove(id);
}

/// Drops what is known of every account that is new, changed or gone since `old`.
fn forget_changed(state: &mut State, old: &[Account]) {
    let gone = old.iter().filter(|account| !state.accounts.contains(account));
    let changed: Vec<_> = gone.chain(state.accounts.iter().filter(|account| !old.contains(account))).map(key).collect();
    for id in changed {
        forget(state, &id);
    }
}

/// Whether another login is saved under the name `account` had when its request started: what that request says about
/// limits and usage is not about the new one. Refreshed tokens are the same login.
fn replaced(state: &State, account: &Account) -> bool {
    let now = state.accounts.iter().find(|a| a.provider == account.provider && a.name == account.name);
    now.is_some_and(|now| match (&now.secret, &account.secret) {
        (Secret::OAuth(_), Secret::OAuth(_)) => now.account_id().zip(account.account_id()).is_some_and(|(now, then)| now != then),
        (now, then) => now != then,
    })
}

/// Shows `account` as being checked, unless another login took its name since it was listed: that check would never
/// end for the new one.
fn checking(state: &mut State, account: &Account) -> bool {
    let same = !replaced(state, account);
    if same {
        state.checks.insert(key(account), AccountStatus::Checking);
    }
    same
}

/// What `pick` needs to know of each account.
fn candidates<'a>(state: &State, accounts: impl IntoIterator<Item = &'a Account>) -> Vec<Candidate> {
    let (now, now_ms) = (Instant::now(), crate::process::now_ms());
    let candidate = |account: &Account| {
        let own = state.switch_at.get(&account.provider).and_then(|names| names.get(&account.name));
        Candidate {
            usage: state.usage.get(&key(account)).and_then(|(_, usage)| usage.clone()).map(|usage| usage.at(now_ms)),
            limited: state.limited.get(&key(account)).is_some_and(|until| *until > now),
            // A shared 0 turns switching off, also for an account with a percent of its own.
            switch_at: if state.threshold <= 0.0 { 0.0 } else { own.map_or(state.threshold, |own| *own as f64) },
        }
    };
    accounts.into_iter().map(candidate).collect()
}

/// The account the next request to `provider` is likely to use: the current one, else the one `pick` gives.
/// A pinned name no longer saved, as a stale `accounts.default`, does not count.
fn likely_account<'a>(state: &'a State, provider: &str) -> Option<&'a Account> {
    likely_among(state, provider, |_| true)
}

/// As `likely_account`, among the accounts `choose` would let serve `model`.
fn account_for<'a>(state: &'a State, catalog: &[Model], model: &Model) -> Option<&'a Account> {
    likely_among(state, &model.provider, |account| models::serves(catalog, model, &account.name))
}

/// `antigravity.json` is the desktop app's: a change made here would not outlast its next write.
fn kept_by_app(provider: &str) -> Result<(), String> {
    if provider == antigravity::PROVIDER { Err("Change Antigravity accounts in ADE, under Settings → Providers.".into()) } else { Ok(()) }
}

fn likely_among<'a>(state: &'a State, provider: &str, usable: impl Fn(&Account) -> bool) -> Option<&'a Account> {
    let accounts: Vec<&Account> = state.accounts.iter().filter(|a| a.provider == provider && usable(a)).collect();
    let named = |name: Option<&String>| accounts.iter().position(|a| Some(&a.name) == name);
    if accounts.is_empty() {
        return None;
    }
    let picked = || match accounts::pick(&candidates(state, accounts.iter().copied()), state.start_on, Policy::LeastUsed, named(state.pinned.get(provider))) {
        Pick::Account(index) | Pick::OverLimit(index) => index,
        Pick::Blocked { .. } | Pick::OtherProvider => unreachable!("least-used always names an account"),
    };
    Some(accounts[named(state.current.get(provider)).unwrap_or_else(picked)])
}

pub(crate) fn models_agent() -> ureq::Agent {
    ureq::Agent::config_builder().http_status_as_error(false).timeout_global(Some(Duration::from_secs(10))).build().into()
}

/// The key in `api_key_env`; a provider without one (a local server) gets an empty key and no Authorization header.
fn custom_key(api_key_env: &str) -> Result<String, String> {
    if api_key_env.is_empty() {
        return Ok(String::new());
    }
    std::env::var(api_key_env).ok().filter(|key| !key.is_empty()).ok_or(format!("Set {api_key_env} to use this provider."))
}

/// The token headroom asks of callers off loopback; only requests routed through headroom carry it.
fn with_proxy_token(call: ureq::RequestBuilder<ureq::typestate::WithBody>, token: Option<&str>) -> ureq::RequestBuilder<ureq::typestate::WithBody> {
    match token {
        Some(token) => call.header("x-headroom-proxy-token", token),
        None => call,
    }
}

pub struct ApiError {
    pub message: String,
    pub retryable: bool,
    /// 429, or 529 that names a quota: the account is out, another one may not be.
    pub quota: bool,
    /// Anthropic's `error.details.error_code`, such as `thread_not_found`, else its `error.type`
    /// (`invalid_request_error` for a 400 without a code); empty when the error has neither. Or `GZIP_REFUSED`.
    pub code: String,
}

impl ApiError {
    pub fn retryable(message: String) -> ApiError {
        ApiError { message, retryable: true, quota: false, code: String::new() }
    }

    pub fn fatal(message: String) -> ApiError {
        ApiError { message, retryable: false, quota: false, code: String::new() }
    }
}

/// How a provider's reply stream is read.
#[derive(Debug, PartialEq)]
enum Parser {
    Messages,
    OpenAiChat,
    Codex,
}

/// How the error of a request over the server's size limit starts.
pub const TOO_LARGE: &str = "API error 413";

/// One request ready to send: its call, its body and its reply parser.
struct Outgoing {
    call: ureq::RequestBuilder<ureq::typestate::WithBody>,
    body: Value,
    parser: Parser,
    /// Appended to a connection error.
    hint: String,
    /// The body goes out gzipped, as Claude Code's does.
    gzip: bool,
}

fn pool_accepts(response: &ureq::http::Response<ureq::Body>, what: &str) -> bool {
    let accepts = response.headers().get(POOL_ACCEPTS).and_then(|value| value.to_str().ok()).unwrap_or_default();
    accepts.split(',').any(|name| name.trim() == what)
}

fn gzipped(bytes: &[u8]) -> Vec<u8> {
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    std::io::Write::write_all(&mut encoder, bytes).expect("writing to a Vec cannot fail");
    encoder.finish().expect("writing to a Vec cannot fail")
}

/// The request without Google's signed thoughts, which other providers reject or cannot use.
fn drop_google_thoughts(request: &Value) -> Value {
    let mut request = request.clone();
    drop_blocks(&mut request, is_google_thought);
    request
}

/// Removes the history's blocks that `drop` picks; true when it removed any.
fn drop_blocks(request: &mut Value, drop: fn(&Value) -> bool) -> bool {
    let mut dropped = false;
    for message in request["messages"].as_array_mut().into_iter().flatten() {
        if let Some(content) = message["content"].as_array_mut() {
            let before = content.len();
            content.retain(|block| !drop(block));
            dropped |= content.len() < before;
        }
    }
    dropped
}

/// A thought signed by a Google login this agent no longer has; sessions saved before its removal still hold them, and
/// Anthropic-format endpoints reject their signatures.
pub fn is_google_thought(block: &Value) -> bool {
    block["type"] == "thinking" && block["signature"].as_str().is_some_and(|s| ["google-gemini-cli:", "google-antigravity:"].iter().any(|p| s.starts_with(p)))
}

/// Third-party text bound for the terminal, without escapes.
pub(crate) fn shown(text: &str) -> String {
    text.trim().chars().filter(|c| !c.is_control()).take(500).collect()
}

#[cfg(test)]
mod tests;
