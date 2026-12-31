use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::borrow::Cow;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use super::editor::Editor;
use super::list;
use super::render::{BRIGHT, Line, MUTED, span, wrap};
use crate::api::AccountView;
use crate::api::accounts::{Account, Secret};
use crate::api::device::Device;
use crate::api::oauth::{self, Pending, Tokens};
use crate::api::{copilot, models, xai};
use crate::plugins::Provider;

const KINDS: [&str; 2] = ["Account (subscription)", "API key"];
const METHODS: [Method; 7] = [Method::ClaudeMax, Method::AnthropicKey, Method::OpenAiKey, Method::OpenRouterKey, Method::Codex, Method::Copilot, Method::Grok];

#[derive(Clone, PartialEq, Debug)]
enum Method {
    ClaudeMax,
    AnthropicKey,
    OpenAiKey,
    OpenRouterKey,
    /// A key for one of `models::PRESETS`.
    PresetKey(&'static str),
    Codex,
    Copilot,
    Grok,
    /// A usagefleet server a plugin offers.
    Pool(Provider),
}

impl Method {
    fn label(&self) -> Cow<'_, str> {
        let label = match self {
            Method::ClaudeMax => "Claude Pro/Max",
            Method::AnthropicKey => "Anthropic API key",
            Method::OpenAiKey => "OpenAI API key (Codex models)",
            Method::OpenRouterKey => "OpenRouter API key",
            Method::Codex => "ChatGPT Plus/Pro (Codex)",
            Method::Copilot => "GitHub Copilot",
            Method::Grok => "Grok (SuperGrok or X Premium+)",
            Method::Pool(provider) => &provider.name,
            Method::PresetKey(name) => return format!("{name} API key").into(),
        };
        label.into()
    }

    fn is_api_key(&self) -> bool {
        matches!(self, Method::AnthropicKey | Method::OpenAiKey | Method::OpenRouterKey | Method::PresetKey(_))
    }
}

/// The /login panel: pick account or API key, search and pick a method, sign in or paste a key, then name the account.
/// `providers` are the methods plugins offer, besides the built-in ones.
pub enum Login {
    Kind {
        index: usize,
        providers: Vec<Provider>,
    },
    Choose {
        api: bool,
        query: Editor,
        index: usize,
        providers: Vec<Provider>,
    },
    /// The user pastes the `code#state` Anthropic's sign-in ends on.
    PasteCode {
        provider: &'static str,
        cancel: Arc<AtomicBool>,
        pending: Pending,
        input: Editor,
    },
    /// The usagefleet server whose pool the device token of the next step opens.
    PoolUrl {
        input: Editor,
    },
    /// `pool_url` is set when the key is a usagefleet device token.
    ApiKey {
        provider: &'static str,
        title: String,
        input: Editor,
        pool_url: Option<String>,
    },
    /// A token exchange, the Codex browser callback or a device poll is running; Esc sets `cancel`.
    /// `url` is the sign-in page, `code` what a device login asks the user to enter there.
    Waiting {
        cancel: Arc<AtomicBool>,
        url: Option<String>,
        code: Option<String>,
    },
    /// `overwrite` is set once the user confirmed replacing the saved account with the typed name.
    Name {
        provider: &'static str,
        secret: Secret,
        input: Editor,
        overwrite: bool,
    },
}

type Exchange = Box<dyn FnOnce(&AtomicBool) -> Result<Tokens, String> + Send>;

/// What the app does after a key.
pub enum Action {
    None,
    Close,
    /// Copies the sign-in URL to the clipboard.
    Copy(String),
    /// Runs `exchange` off the UI thread with `cancel`, then hands its result to `finished`.
    Exchange {
        provider: &'static str,
        cancel: Arc<AtomicBool>,
        exchange: Exchange,
    },
    Save(Account),
    /// Asks `provider` (Copilot or Grok) for a device code off the UI thread, then hands it to `device`.
    StartDevice {
        provider: &'static str,
        cancel: Arc<AtomicBool>,
    },
}

impl Login {
    /// Stops a running exchange, so the Codex callback frees 127.0.0.1:1455 for the next /login.
    pub fn cancel(&self) {
        if let Login::Waiting { cancel, .. } | Login::PasteCode { cancel, .. } = self {
            cancel.store(true, Ordering::Relaxed);
        }
    }

    pub fn key(&mut self, key: KeyEvent) -> Action {
        let code = key.code;
        if code == KeyCode::Char('y') && key.modifiers.contains(KeyModifiers::CONTROL) {
            return self.url().map_or(Action::None, |url| Action::Copy(url.to_string()));
        }
        if code == KeyCode::Esc {
            if let Login::Choose { api, providers, .. } = self {
                *self = Login::Kind { index: *api as usize, providers: std::mem::take(providers) };
                return Action::None;
            }
            self.cancel();
            return Action::Close;
        }
        match self {
            Login::Kind { index, providers } => match code {
                KeyCode::Up => *index = index.saturating_sub(1),
                KeyCode::Down => *index = (*index + 1).min(KINDS.len() - 1),
                KeyCode::Enter => *self = Login::Choose { api: *index == 1, query: Editor::new(), index: 0, providers: std::mem::take(providers) },
                _ => {}
            },
            Login::Choose { api, query, index, providers } => match code {
                KeyCode::Up => *index = index.saturating_sub(1),
                KeyCode::Down => *index = (*index + 1).min(methods(*api, query, providers).len().saturating_sub(1)),
                KeyCode::Enter => return self.choose(),
                _ => {
                    if query.edit_key(key) {
                        *index = 0;
                    }
                }
            },
            Login::Waiting { .. } => {}
            Login::Name { input, overwrite, .. } => match code {
                KeyCode::Enter if !input.text().trim().is_empty() => return self.submit(),
                _ => {
                    let before = input.text();
                    input.edit_key(key);
                    *overwrite &= input.text() == before;
                }
            },
            Login::PasteCode { input, .. } | Login::ApiKey { input, .. } | Login::PoolUrl { input } => match code {
                KeyCode::Enter if !input.text().trim().is_empty() => return self.submit(),
                _ => _ = input.edit_key(key),
            },
        }
        Action::None
    }

    pub fn paste(&mut self, text: &str) {
        if let Login::Choose { query, index, .. } = self {
            query.insert(text.trim());
            *index = 0;
        } else if let Login::Name { input, overwrite, .. } = self {
            input.insert(text.trim());
            *overwrite = false;
        } else if let Login::PasteCode { input, .. } | Login::ApiKey { input, .. } | Login::PoolUrl { input } = self {
            input.insert(text.trim());
        }
    }

    /// An exchange ended. Tokens move on to naming the account; after Esc, or from an older /login, the result is dropped.
    pub fn finished(&mut self, provider: &'static str, exchange_cancel: &Arc<AtomicBool>, result: Result<Tokens, String>) -> Result<(), String> {
        if exchange_cancel.load(Ordering::Relaxed) || !matches!(self, Login::Waiting { cancel, .. } | Login::PasteCode { cancel, .. } if Arc::ptr_eq(cancel, exchange_cancel)) {
            return Ok(());
        }
        let name = match provider {
            "anthropic" => "claude",
            copilot::PROVIDER => "copilot",
            xai::PROVIDER => "grok",
            _ => "codex",
        };
        *self = Login::Name { provider, secret: Secret::OAuth(result?), input: Editor::from_text(name), overwrite: false };
        Ok(())
    }

    /// Shows the device code, opens its sign-in page and polls until the user approves it.
    pub fn device(&mut self, start_cancel: &Arc<AtomicBool>, device: Device) -> Action {
        let Login::Waiting { cancel, url, code } = self else { return Action::None };
        if start_cancel.load(Ordering::Relaxed) || !Arc::ptr_eq(cancel, start_cancel) {
            return Action::None;
        }
        oauth::open_browser(&device.verification_uri);
        *url = Some(device.verification_uri.clone());
        *code = Some(device.user_code.clone());
        let provider = device.provider;
        let exchange: Exchange = if provider == xai::PROVIDER { Box::new(move |cancel| xai::finish(&device, cancel)) } else { Box::new(move |cancel| copilot::finish(&device, None, cancel)) };
        Action::Exchange { provider, cancel: cancel.clone(), exchange }
    }

    /// On the naming step, true when the typed name is taken for its provider and the user has not confirmed replacing
    /// that account yet; the call is the confirmation, so the next Enter saves over it.
    pub fn ask_overwrite(&mut self, accounts: &[AccountView]) -> bool {
        let Login::Name { provider, input, overwrite, .. } = self else { return false };
        let name = input.text();
        let taken = accounts.iter().any(|account| account.provider == *provider && account.name == name.trim());
        if !taken || *overwrite {
            return false;
        }
        *overwrite = true;
        true
    }

    fn choose(&mut self) -> Action {
        let Login::Choose { api, query, index, providers } = self else { return Action::None };
        let Some(method) = methods(*api, query, providers).into_iter().nth(*index) else { return Action::None };
        match method {
            Method::ClaudeMax => {
                let pending = oauth::start_claude("claudeai");
                let url = pending.url.clone();
                oauth::open_browser(&url);
                *self = Login::PasteCode { provider: "anthropic", cancel: Arc::default(), pending, input: Editor::new() };
                Action::None
            }
            Method::AnthropicKey => {
                *self = Login::ApiKey { provider: "anthropic", title: method.label().into(), input: Editor::new(), pool_url: None };
                Action::None
            }
            Method::OpenAiKey => {
                *self = Login::ApiKey { provider: "openai-codex", title: method.label().into(), input: Editor::new(), pool_url: None };
                Action::None
            }
            Method::OpenRouterKey => {
                *self = Login::ApiKey { provider: "openrouter", title: method.label().into(), input: Editor::new(), pool_url: None };
                Action::None
            }
            Method::PresetKey(provider) => {
                *self = Login::ApiKey { provider, title: method.label().into(), input: Editor::new(), pool_url: None };
                Action::None
            }
            Method::Pool(provider) => {
                *self = Login::PoolUrl { input: Editor::from_text(&provider.url) };
                Action::None
            }
            Method::Codex => {
                let pending = oauth::start_codex();
                let url = pending.url.clone();
                oauth::open_browser(&url);
                let cancel = Arc::new(AtomicBool::new(false));
                *self = Login::Waiting { cancel: cancel.clone(), url: Some(url), code: None };
                Action::Exchange { provider: "openai-codex", cancel, exchange: Box::new(move |cancel| oauth::finish_codex(&pending, None, cancel)) }
            }
            Method::Copilot | Method::Grok => {
                let cancel = Arc::new(AtomicBool::new(false));
                *self = Login::Waiting { cancel: cancel.clone(), url: None, code: None };
                Action::StartDevice { provider: if method == Method::Grok { xai::PROVIDER } else { copilot::PROVIDER }, cancel }
            }
        }
    }

    fn submit(&mut self) -> Action {
        let cancel = Arc::new(AtomicBool::new(false));
        match std::mem::replace(self, Login::Waiting { cancel: cancel.clone(), url: None, code: None }) {
            Login::PasteCode { provider, cancel: listener, pending, input } => {
                listener.store(true, Ordering::Relaxed);
                let code = input.text();
                let exchange: Exchange = Box::new(move |_| oauth::finish_claude(&pending, &code));
                Action::Exchange { provider, cancel, exchange }
            }
            Login::PoolUrl { input } => {
                let pool_url = Some(input.text().trim().trim_end_matches('/').to_string());
                *self = Login::ApiKey { provider: crate::api::accounts::POOL, title: "UsageFleet device token".into(), input: Editor::new(), pool_url };
                Action::None
            }
            Login::ApiKey { provider, input, pool_url, .. } => {
                let key = input.text().trim().to_string();
                let (name, secret) = match pool_url {
                    Some(url) => ("usagefleet", Secret::Pool { url, token: key }),
                    None => (if matches!(provider, "anthropic" | "openai-codex") { "api" } else { provider }, Secret::ApiKey(key)),
                };
                *self = Login::Name { provider, secret, input: Editor::from_text(name), overwrite: false };
                Action::None
            }
            Login::Name { provider, secret, input, .. } => Action::Save(Account { provider: provider.into(), name: input.text().trim().into(), secret }),
            other => {
                *self = other;
                Action::None
            }
        }
    }

    pub fn render(&self, width: usize, max_rows: usize) -> Vec<Line> {
        let (title, rows, hint): (std::borrow::Cow<str>, _, _) = match self {
            Login::Kind { .. } => {
                let rows = KINDS.iter().map(|c| list::Row { left: c.to_string(), right: Vec::new() }).collect();
                ("Login: add an account or an API key?".into(), rows, "↑↓ navigate     enter choose     esc close")
            }
            Login::Choose { api, query, providers, .. } => {
                let rows = methods(*api, query, providers).iter().map(|method| list::Row { left: method.label().to_string(), right: Vec::new() }).collect();
                (KINDS[*api as usize].into(), rows, "type to search     ↑↓ navigate     enter choose     esc back")
            }
            Login::PasteCode { input, .. } => {
                ("Claude login".into(), vec![field("Code", input.field(Some('•')))], "paste the code#state shown after sign-in     enter continue     ctrl+y copy link     esc cancel")
            }
            Login::PoolUrl { input } => ("UsageFleet server".into(), vec![field("URL", input.field(None))], "the server that holds the pool     enter continue     esc cancel"),
            Login::ApiKey { title, input, .. } => (title.as_str().into(), vec![field("Key", input.field(Some('•')))], "paste the key     enter continue     esc cancel"),
            Login::Waiting { url, code, .. } => (
                "Login".into(),
                match code {
                    Some(code) => vec![field("Enter this code on the sign-in page", code.clone())],
                    None => vec![list::Row { left: "Waiting for the sign-in to finish…".into(), right: Vec::new() }],
                },
                if url.is_some() { "ctrl+y copy link     esc cancel" } else { "esc cancel" },
            ),
            Login::Name { input, overwrite: false, .. } => ("Account name".into(), vec![field("Name", input.field(None))], "enter save     esc cancel"),
            Login::Name { input, overwrite: true, .. } => {
                (format!("An account named {} already exists", input.text().trim()).into(), vec![field("Name", input.field(None))], "enter overwrite     edit the name to keep both     esc cancel")
            }
        };
        let selected = if let Login::Kind { index, .. } | Login::Choose { index, .. } = self { *index } else { 0 };
        let search = if let Login::Choose { query, .. } = self { Some(query.field(None)) } else { None };
        let view = list::List { title: title.into(), tabs: &[], tab: 0, search, rows: &rows, selected, empty: "No matching login methods.", hint };
        let mut lines = view.render(width, max_rows);
        if let Some(url) = self.url() {
            // The whole link, wrapped, so it can be read or copied even when the browser did not open.
            let link = wrap(&[span("Sign in at: ", MUTED), span(url, BRIGHT.bold())], width, &Vec::new());
            let hint = lines.len().saturating_sub(1);
            lines.splice(hint..hint, link);
        }
        lines
    }

    /// The sign-in page of the current step, if it has one.
    fn url(&self) -> Option<&str> {
        match self {
            Login::PasteCode { pending, .. } => Some(&pending.url),
            Login::Waiting { url, .. } => url.as_deref(),
            _ => None,
        }
    }
}

/// Methods of the chosen kind whose label matches the search query, see `list::search`.
fn methods(api: bool, query: &Editor, providers: &[Provider]) -> Vec<Method> {
    let presets = models::PRESETS.iter().filter(|preset| !preset.api_key_env.is_empty()).map(|preset| Method::PresetKey(preset.name));
    let all = METHODS.into_iter().chain(presets).chain(providers.iter().cloned().map(Method::Pool));
    let kind = all.filter(|method| method.is_api_key() == api);
    list::search(kind, query.text().trim(), |method| method.label().to_string())
}

fn field(label: &str, value: String) -> list::Row {
    list::Row { left: label.into(), right: vec![span(value, BRIGHT.bold())] }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn api_key_is_masked_then_named_and_saved() {
        let mut login = Login::Kind { index: 0, providers: Vec::new() };
        login.key(KeyCode::Down.into());
        login.key(KeyCode::Enter.into());
        login.paste("ANTH");
        login.key(KeyCode::Enter.into());
        login.paste(" sk-ant-123 ");
        let shown: String = login.render(80, 8).iter().flatten().map(|s| s.text.as_str()).collect();
        assert!(!shown.contains("sk-ant") && shown.contains(&format!("{}{}", "•".repeat(10), super::super::render::CURSOR)));
        login.key(KeyCode::Enter.into());
        login.key(KeyCode::Backspace.into());
        login.key(KeyCode::Char('2').into());
        let Action::Save(account) = login.key(KeyCode::Enter.into()) else { panic!("expected a save") };
        assert_eq!((account.provider.as_str(), account.name.as_str()), ("anthropic", "ap2"));
        assert!(matches!(account.secret, Secret::ApiKey(key) if key == "sk-ant-123"));
    }

    #[test]
    fn a_plugins_usagefleet_server_is_saved_as_a_usagefleet_account_with_its_url_and_token() {
        let providers = vec![Provider { name: "UsageFleet (Proxy)".into(), url: "https://usagefleet.com".into() }];
        let mut login = Login::Kind { index: 0, providers };
        login.key(KeyCode::Enter.into());
        login.paste("proxy");
        login.key(KeyCode::Enter.into());
        for _ in "https://usagefleet.com".chars() {
            login.key(KeyCode::Backspace.into());
        }
        login.paste("https://fleet.example/ ");
        login.key(KeyCode::Enter.into());
        login.paste("uf_123");
        let shown: String = login.render(80, 8).iter().flatten().map(|s| s.text.as_str()).collect();
        assert!(!shown.contains("uf_123"), "{shown}");
        login.key(KeyCode::Enter.into());
        let Action::Save(account) = login.key(KeyCode::Enter.into()) else { panic!("expected a save") };
        assert_eq!((account.provider.as_str(), account.name.as_str()), ("usagefleet", "usagefleet"));
        assert_eq!(account.secret, Secret::Pool { url: "https://fleet.example".into(), token: "uf_123".into() });
    }

    #[test]
    fn openrouter_key_is_saved_as_an_openrouter_account() {
        let mut login = Login::Kind { index: 1, providers: Vec::new() };
        login.key(KeyCode::Enter.into());
        login.paste("openrouter");
        login.key(KeyCode::Enter.into());
        login.paste("sk-or-1");
        login.key(KeyCode::Enter.into());
        let saved = |provider: &str| AccountView {
            provider: provider.into(),
            name: "openrouter".into(),
            oauth: false,
            account_id: None,
            usage: None,
            current: false,
            pinned: false,
            status: crate::api::AccountStatus::Unchecked,
        };
        assert!(!login.ask_overwrite(&[saved("anthropic")]));
        let Action::Save(account) = login.key(KeyCode::Enter.into()) else { panic!("expected a save") };
        assert_eq!((account.provider.as_str(), account.name.as_str()), ("openrouter", "openrouter"));
    }

    #[test]
    fn openai_key_is_saved_as_an_openai_codex_account() {
        let mut login = Login::Kind { index: 1, providers: Vec::new() };
        login.key(KeyCode::Enter.into());
        login.paste("openai api");
        login.key(KeyCode::Enter.into());
        login.paste(" sk-proj-1 ");
        login.key(KeyCode::Enter.into());
        let Action::Save(account) = login.key(KeyCode::Enter.into()) else { panic!("expected a save") };
        assert_eq!((account.provider.as_str(), account.name.as_str()), ("openai-codex", "api"));
        assert!(matches!(account.secret, Secret::ApiKey(key) if key == "sk-proj-1"));
    }

    #[test]
    fn a_preset_key_is_saved_under_the_presets_name() {
        let mut login = Login::Kind { index: 1, providers: Vec::new() };
        login.key(KeyCode::Enter.into());
        login.paste("deepseek");
        login.key(KeyCode::Enter.into());
        login.paste("sk-deep");
        login.key(KeyCode::Enter.into());
        let Action::Save(account) = login.key(KeyCode::Enter.into()) else { panic!("expected a save") };
        assert_eq!((account.provider.as_str(), account.name.as_str()), ("deepseek", "deepseek"));
        assert!(!methods(true, &Editor::new(), &[]).contains(&Method::PresetKey("ollama")));
    }

    #[test]
    fn a_taken_name_saves_only_after_confirming_and_editing_asks_again() {
        let mut login = Login::Name { provider: "openrouter", secret: Secret::ApiKey("sk-or-2".into()), input: Editor::from_text("work"), overwrite: false };
        let saved = [AccountView {
            provider: "openrouter".into(),
            name: "work".into(),
            oauth: false,
            account_id: None,
            usage: None,
            current: false,
            pinned: false,
            status: crate::api::AccountStatus::Unchecked,
        }];
        assert!(login.ask_overwrite(&saved));
        login.key(KeyCode::Char('2').into());
        login.key(KeyCode::Backspace.into());
        assert!(login.ask_overwrite(&saved));
        assert!(!login.ask_overwrite(&saved));
        let Action::Save(account) = login.key(KeyCode::Enter.into()) else { panic!("expected a save") };
        assert_eq!(account.name, "work");
    }

    #[test]
    fn both_login_kinds_show_empty_results_and_escape_cancels_the_device_exchange() {
        let render = |login: &Login| login.render(100, 10).iter().flatten().map(|s| s.text.as_str()).collect::<String>();
        for index in 0..=1 {
            let mut login = Login::Kind { index, providers: vec![] };
            login.key(KeyCode::Enter.into());
            login.paste("no such method xyz");
            assert!(render(&login).contains("No matching login methods."));
            assert!(matches!(login.key(KeyCode::Enter.into()), Action::None));
            login.key(KeyCode::Esc.into());
            assert!(matches!(login,Login::Kind{index:i,..} if i==index));
        }
        for (search, expected) in [("GitHub", copilot::PROVIDER), ("Grok", xai::PROVIDER)] {
            let mut login = Login::Kind { index: 0, providers: vec![] };
            login.key(KeyCode::Enter.into());
            login.paste(search);
            let Action::StartDevice { provider, cancel } = login.key(KeyCode::Enter.into()) else { panic!("device sign-in") };
            assert_eq!(provider, expected);
            if let Login::Waiting { code, .. } = &mut login {
                *code = Some("EXAMPLE".into());
            }
            assert!(render(&login).contains("Enter this code on the sign-in page"));
            assert!(matches!(login.key(KeyCode::Esc.into()), Action::Close));
            assert!(cancel.load(Ordering::Relaxed));
            assert!(login.finished(provider, &cancel, Err("late response".into())).is_ok());
            assert!(matches!(login, Login::Waiting { .. }));
        }
    }

    #[test]
    fn account_search_filters_and_esc_goes_back() {
        let mut login = Login::Kind { index: 0, providers: Vec::new() };
        login.key(KeyCode::Enter.into());
        let Login::Choose { api, query, providers, .. } = &login else { panic!("expected the method list") };
        assert_eq!(methods(*api, query, providers), [Method::ClaudeMax, Method::Codex, Method::Copilot, Method::Grok]);
        login.paste("codex");
        let Login::Choose { api, query, providers, .. } = &login else { panic!("expected the method list") };
        assert_eq!(methods(*api, query, providers), [Method::Codex]);
        login.key(KeyCode::Esc.into());
        assert!(matches!(login, Login::Kind { index: 0, .. }));
    }

    #[test]
    fn sign_in_link_is_shown_whole_in_the_panel_and_copied_with_ctrl_y() {
        let url = format!("https://auth.example/{}", "x".repeat(150));
        let mut login = Login::Waiting { cancel: Arc::default(), url: Some(url.clone()), code: Some("AB12-CD34".into()) };
        let shown: String = login.render(60, 8).iter().flatten().map(|s| s.text.as_str()).collect();
        assert!(shown.contains(&url) && shown.contains("AB12-CD34"));
        let ctrl_y = KeyEvent::new(KeyCode::Char('y'), KeyModifiers::CONTROL);
        assert!(matches!(login.key(ctrl_y), Action::Copy(copied) if copied == url));
    }

    #[test]
    fn an_older_exchange_finishing_leaves_the_new_login_waiting() {
        let current = Arc::default();
        let mut login = Login::Waiting { cancel: Arc::clone(&current), url: None, code: None };
        assert_eq!(login.finished("openai-codex", &Arc::default(), Err("cancelled".into())), Ok(()));
        assert!(matches!(login, Login::Waiting { .. }));
        assert_eq!(login.finished("openai-codex", &current, Err("denied".into())), Err("denied".into()));
    }
}
