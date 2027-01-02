use super::*;

/// What the accounts' model lists answered, with one error per list that failed.
#[derive(Default)]
pub struct Listing {
    pub(crate) models: Vec<Model>,
    pub(crate) errors: Vec<String>,
    /// Counts the loads of this process from 1, in the order they read the accounts.
    pub(crate) load: u64,
}

impl Client {
    /// Builds the model catalog live from every account's model list; returns one error per list that failed.
    pub fn load_catalog(&self) -> Vec<String> {
        self.adopt(self.fetch_catalog())
    }

    /// Takes a listing into use and returns its errors. An account whose list failed keeps the models it has in the
    /// catalog. A listing older than the one in use changes nothing: it can name an account removed since.
    pub fn adopt(&self, mut listing: Listing) -> Vec<String> {
        let mut state = self.state.lock().unwrap();
        if listing.load <= state.catalog_held {
            return Vec::new();
        }
        state.catalog_held = listing.load;
        if !listing.errors.is_empty() {
            keep_unlisted(&mut listing.models, &self.catalog(), &listing.errors);
        }
        *self.catalog.write().unwrap() = listing.models.into();
        listing.errors
    }

    /// The live lists, saved to the cache when complete; the catalog in use stays as it is.
    pub fn fetch_catalog(&self) -> Listing {
        let mut state = self.state.lock().unwrap();
        state.catalog_loads += 1;
        let load = state.catalog_loads;
        // An account removed in the app must not start agy once more to list its models.
        self.load_antigravity(&mut state);
        let show_router = state.accounts.iter().any(|a| a.provider == "openrouter");
        let mut custom_providers = state.custom_providers.clone();
        // A saved key is enough to use a preset; `custom_providers` need not name it.
        for account in &state.accounts {
            if !custom_providers.iter().any(|p| p.name == account.provider) {
                custom_providers.extend(crate::settings::preset(&account.provider));
            }
        }
        let (keys, accounts): (Vec<Account>, Vec<Account>) = state.accounts.iter().filter(|a| a.provider != "openrouter").cloned().partition(|a| custom_providers.iter().any(|p| p.name == a.provider));
        let agy_off = state.agy_off;
        drop(state);
        // Installed agy lists its models without /login: it signs in itself. Unit tests must not reach the developer's agy.
        // With accounts saved for it, each lists its own below.
        let own_agy = !agy_off && !accounts.iter().any(|a| a.provider == antigravity::PROVIDER) && crate::process::installed(antigravity::PROGRAM) && !cfg!(test);
        // Native catalogs lack prices. Keep the public rates without offering unconfigured routes.
        let need_rates = own_agy || accounts.iter().any(|a| matches!(a.provider.as_str(), "anthropic" | "openai-codex" | antigravity::PROVIDER | accounts::POOL));
        let detect_ollama = !custom_providers.iter().any(|p| p.name == OLLAMA);
        if detect_ollama {
            custom_providers.push(self.detected_ollama());
        }
        // One request per account, about 0.3-0.7 s each; in parallel the load waits only for the slowest.
        let (openrouter, agy, muse, listed, custom_listed) = std::thread::scope(|scope| {
            let openrouter = (show_router || need_rates).then(|| scope.spawn(|| fetch_models(models_agent().get(format!("{}/v1/models", self.openrouter_base)), models::parse_openrouter)));
            let agy = scope.spawn(move || own_agy.then(|| antigravity::models(&antigravity::Profile::default())));
            let muse = scope.spawn(|| (crate::process::installed(muse::PROGRAM) && !cfg!(test)).then(muse::models));
            let lists: Vec<_> = accounts.iter().map(|account| scope.spawn(|| self.list_models(account))).collect();
            let custom_lists: Vec<_> = custom_providers.iter().map(|provider| scope.spawn(|| listed_by_keys(provider, &keys))).collect();
            (
                openrouter.map(|task| task.join().expect("model list thread")).unwrap_or_else(|| Ok(Vec::new())),
                agy.join().expect("model list thread"),
                muse.join().expect("model list thread"),
                lists.into_iter().map(|l| l.join().expect("model list thread")).collect::<Vec<_>>(),
                custom_lists.into_iter().map(|l| l.join().expect("model list thread")).collect::<Vec<_>>(),
            )
        });
        let mut catalog = Vec::new();
        let mut errors = Vec::new();
        match openrouter {
            Ok(models) => {
                // ade prices old usage from this: `models.json` drops a model once no account lists it.
                if !models.is_empty() {
                    save(&self.catalog_cache().with_file_name("prices.json"), &models);
                }
                catalog.extend(models);
            }
            Err(error) if show_router => errors.push(format!("openrouter: {error}")),
            Err(_) => {}
        }
        match agy {
            Some(Ok(models)) => catalog.extend(models),
            Some(Err(error)) => errors.push(format!("{}: {error}", antigravity::PROVIDER)),
            None => {}
        }
        match muse {
            Some(Ok(models)) => catalog.extend(models),
            Some(Err(error)) => errors.push(format!("{}: {error}", muse::PROVIDER)),
            None => {}
        }
        // API keys come last, so a model a ChatGPT login also lists keeps that list's sizes and efforts.
        let (keys, logins): (Vec<_>, Vec<_>) = accounts.iter().zip(listed).partition(|(account, _)| account.provider == "openai-codex" && !account.is_oauth());
        for (account, list) in logins.into_iter().chain(keys) {
            match list {
                Ok(models) if account.provider == "openai-codex" && !account.is_oauth() => {
                    if !catalog.iter().any(|m| m.provider == "openrouter") {
                        errors.push(format!("{}: OpenRouter's model list, which picks and sizes OpenAI API models, did not load.", key(account)));
                    }
                    let models = models::sized_by_router(models, &catalog);
                    models::merge(&mut catalog, models, &account.name);
                }
                Ok(models) => models::merge(&mut catalog, models, &account.name),
                Err(error) => errors.push(format!("{}: {error}", key(account))),
            }
        }
        models::pool_as_codex(&mut catalog);
        for (provider, (list, failed)) in custom_providers.iter().zip(custom_listed) {
            errors.extend(failed);
            match list {
                Ok(mut models) => {
                    // A provider named like an OpenRouter vendor (deepseek, openai) lists the same ids; the direct one wins,
                    // with the twin's sizes where its list gave none (OpenAI's `GET /models` lists no sizes).
                    for model in &mut models {
                        let Some(twin) = catalog.iter().find(|known| known.id == model.id) else { continue };
                        if model.context_window == models::DEFAULT_CONTEXT_WINDOW && model.max_tokens == models::DEFAULT_MAX_TOKENS {
                            (model.context_window, model.max_tokens) = (twin.context_window, twin.max_tokens);
                        }
                    }
                    catalog.retain(|known| !models.iter().any(|model| model.id == known.id));
                    catalog.extend(models);
                }
                // Ollama not running: nothing to list, and the cache is still worth saving.
                Err(_) if detect_ollama && provider.name == OLLAMA => {}
                Err(error) => errors.push(format!("{}: {error}", provider.name)),
            }
        }
        if show_router {
            catalog.extend(models::free_routers(&catalog));
        } else {
            let (rates, mut available): (Vec<_>, Vec<_>) = catalog.into_iter().partition(|m| m.provider == "openrouter");
            for model in &mut available {
                if model.price.is_none() {
                    model.price = models::price(&rates, &model.id).cloned();
                }
            }
            catalog = available;
        }
        // Only a complete load is saved: a list that failed would drop its account's models from the next start.
        if errors.is_empty() && load > self.state.lock().unwrap().catalog_held {
            save(&self.catalog_cache(), &catalog);
        }
        Listing { models: catalog, errors, load }
    }

    /// Sets the catalog the last complete load saved, so the first request need not wait for the lists.
    /// False, leaving the catalog empty, when there is none or it does not list `model`.
    pub fn load_cached_catalog(&self, model: &str) -> bool {
        let Some(mut catalog) = std::fs::read_to_string(self.catalog_cache()).ok().and_then(|text| models::from_cache(&text)) else { return false };
        let state = self.state.lock().unwrap();
        // A catalog can outlive an installed CLI. Check PATH once per program,
        // without spawning either one on the cached path.
        let mut agy = None;
        let mut muse = None;
        catalog.retain_mut(|m| {
            let by_accounts = !m.accounts.is_empty();
            m.accounts.retain(|name| state.accounts.iter().any(|a| a.provider == m.provider && a.name == *name));
            if by_accounts && m.accounts.is_empty() {
                return false;
            }
            match m.provider.as_str() {
                antigravity::PROVIDER => !state.agy_off && *agy.get_or_insert_with(|| crate::process::installed(antigravity::PROGRAM)),
                muse::PROVIDER => *muse.get_or_insert_with(|| crate::process::installed(muse::PROGRAM)),
                "openrouter" => state.accounts.iter().any(|a| a.provider == "openrouter"),
                accounts::POOL => m.id.matches('/').count() >= 2,
                provider => by_accounts || provider == OLLAMA || models::PROVIDERS.contains(&provider) || state.custom_providers.iter().any(|p| p.name == provider),
            }
        });
        drop(state);
        if !catalog.iter().any(|m| m.id == model) {
            return false;
        }
        *self.catalog.write().unwrap() = catalog.into();
        true
    }

    fn catalog_cache(&self) -> PathBuf {
        self.home.join(".agents/cache/models.json")
    }

    /// Empty until load_catalog finishes.
    pub fn catalog(&self) -> Arc<[Model]> {
        self.catalog.read().unwrap().clone()
    }

    /// The models this account can use right now; see models-endpoints.md.
    pub(super) fn list_models(&self, account: &Account) -> Result<Vec<Model>, String> {
        // A removed sign-in (google-antigravity, google-gemini-cli) has no refresh either, so this comes first.
        if account.is_oauth() && !["anthropic", "openai-codex", copilot::PROVIDER, xai::PROVIDER].contains(&account.provider.as_str()) {
            return Err(format!("{} accounts are no longer supported. Remove this account with /logout.", account.provider));
        }
        if let Secret::Agy(profile) = &account.secret {
            return antigravity::models(profile);
        }
        if let (Secret::ApiKey(key), Some(custom)) = (&account.secret, self.custom_provider(&account.provider)) {
            return custom_models(&custom, key);
        }
        let account = self.fresh(account.clone())?;
        let http = models_agent();
        let request = match (&account.secret, account.provider.as_str()) {
            (Secret::ApiKey(key), "anthropic") => http.get(format!("{}/v1/models?limit=1000", self.anthropic_base)).header("anthropic-version", "2023-06-01").header("x-api-key", key),
            (Secret::Pool { url, token }, _) => {
                let list = format!("{url}/api/v1/pool/v1/models");
                let first = ask_models(http.get(&list).header("x-api-key", token))?;
                // The pool's first answer to this process, so a session's first request can already go by it.
                self.keep_pool_accepts(url, &first);
                let mut listed = read_models(first, models::parse_pool_openai)?;
                // Only Anthropic's own list gives a Claude model's context window and async tools.
                if listed.iter().any(|m| models::pool_claude(&m.id)) {
                    listed.retain(|m| !models::pool_claude(&m.id));
                    let claude = fetch_models(http.get(&list).header("anthropic-version", "2023-06-01").header("x-api-key", token), models::parse_pool)?;
                    listed.splice(0..0, claude);
                }
                return Ok(listed);
            }
            (Secret::OAuth(tokens), "anthropic") => http
                .get(format!("{}/v1/models?limit=1000", self.anthropic_base))
                .header("anthropic-version", "2023-06-01")
                .header("authorization", format!("Bearer {}", tokens.access))
                .header("anthropic-beta", "oauth-2025-04-20"),
            (Secret::OAuth(tokens), copilot::PROVIDER) => {
                let mut request = http.get(format!("{}/models", copilot::base_url(&tokens.access, tokens.enterprise.as_deref()))).header("authorization", format!("Bearer {}", tokens.access));
                for (name, value) in copilot::HEADERS {
                    request = request.header(name, value);
                }
                return fetch_models(request, copilot::parse_models);
            }
            (Secret::OAuth(tokens), xai::PROVIDER) => {
                return fetch_models(http.get(format!("{}/models", self.xai_base)).header("authorization", format!("Bearer {}", tokens.access)), xai::parse_models);
            }
            (Secret::OAuth(tokens), "openai-codex") => http
                // Codex gates new models by client_version; 0.177.4 exposes GPT-6.3 Astra.
                .get(format!("{}/codex/models?client_version=0.177.4", self.chatgpt_base))
                .header("authorization", format!("Bearer {}", tokens.access))
                .header("chatgpt-account-id", tokens.account_id.as_deref().unwrap_or_default()),
            (Secret::ApiKey(key), "openai-codex") => {
                return fetch_models(http.get(format!("{}/models", self.openai_base)).header("authorization", format!("Bearer {key}")), models::parse_openai_api);
            }
            (Secret::ApiKey(_) | Secret::Agy(_), provider) => return Err(format!("{provider} accounts need /login, not an API key.")),
            (Secret::OAuth(_), provider) => return Err(format!("{provider} accounts are no longer supported. Remove this account with /logout.")),
        };
        let parse = if account.provider == "anthropic" { models::parse_anthropic } else { models::parse_codex };
        fetch_models(request, parse)
    }
}

fn save(path: &Path, models: &[Model]) {
    let _ = std::fs::create_dir_all(path.parent().expect("the cache is under ~/.agents"));
    let _ = accounts::write_private(path, &models::to_cache(models));
}

/// Adds to `models` what `catalog` has from the providers and accounts that `errors` name.
fn keep_unlisted(models: &mut Vec<Model>, catalog: &[Model], errors: &[String]) {
    let failed = |name: &str| errors.iter().any(|error| error.strip_prefix(name).is_some_and(|rest| rest.starts_with(": ")));
    for known in catalog {
        let accounts: Vec<String> = known.accounts.iter().filter(|name| failed(&format!("{}/{name}", known.provider))).cloned().collect();
        if accounts.is_empty() && !failed(&known.provider) {
            continue;
        }
        match models.iter_mut().find(|m| m.id == known.id) {
            Some(listed) if listed.provider == known.provider => {
                for name in accounts {
                    if !listed.accounts.contains(&name) {
                        listed.accounts.push(name);
                    }
                }
            }
            // As in `fetch_catalog`: a direct provider's model replaces OpenRouter's with the same id.
            Some(listed) if listed.provider == "openrouter" => *listed = Model { accounts, ..known.clone() },
            Some(_) => {}
            None => models.push(Model { accounts, ..known.clone() }),
        }
    }
}

/// The provider's models with each saved key that lists them, plus one error per key that failed; without a saved key
/// the one in its variable lists them.
fn listed_by_keys(provider: &CustomProvider, keys: &[Account]) -> (Result<Vec<Model>, String>, Vec<String>) {
    let mut keys = keys.iter().filter(|account| account.provider == provider.name).peekable();
    if keys.peek().is_none() {
        // Models named in settings need no key to be listed.
        let key = if provider.models.is_empty() { custom_key(&provider.api_key_env) } else { Ok(String::new()) };
        return (key.and_then(|key| custom_models(provider, &key)), Vec::new());
    }
    let mut models = Vec::new();
    let mut errors = Vec::new();
    for account in keys {
        let Secret::ApiKey(key) = &account.secret else { continue };
        match custom_models(provider, key) {
            Ok(listed) => models::merge(&mut models, listed, &account.name),
            Err(error) => errors.push(format!("{}: {error}", super::key(account))),
        }
    }
    (Ok(models), errors)
}

/// The models `custom_providers` lists, or the server's `GET /models` when it lists none.
fn custom_models(provider: &CustomProvider, key: &str) -> Result<Vec<Model>, String> {
    if provider.models.is_empty() {
        let request = match provider.api {
            CustomApi::OpenAi | CustomApi::Responses if key.is_empty() => models_agent().get(format!("{}/models", provider.base_url)),
            CustomApi::OpenAi | CustomApi::Responses => models_agent().get(format!("{}/models", provider.base_url)).header("authorization", format!("Bearer {key}")),
            CustomApi::Anthropic => models_agent().get(format!("{}/v1/models", provider.base_url)).header("anthropic-version", "2023-06-01").header("x-api-key", key),
        };
        if provider.name == meta::PRESET {
            return fetch_models(request, meta::parse_models);
        }
        return fetch_models(request, |body| models::parse_openai(&provider.name, body));
    }
    let listed = provider.models.iter().map(|m| Model {
        provider: provider.name.clone(),
        id: format!("{}/{}", provider.name, m.id),
        name: m.id.clone(),
        context_window: m.context_window,
        max_tokens: m.max_tokens,
        accounts: Vec::new(),
        price: None,
        async_tools: false,
        ..Model::default()
    });
    Ok(listed.collect())
}

pub(super) fn fetch_models(request: ureq::RequestBuilder<ureq::typestate::WithoutBody>, parse: impl Fn(&Value) -> Vec<Model>) -> Result<Vec<Model>, String> {
    read_models(ask_models(request)?, parse)
}

fn ask_models(request: ureq::RequestBuilder<ureq::typestate::WithoutBody>) -> Result<ureq::http::Response<ureq::Body>, String> {
    // Asked for here only: ureq's `gzip` feature would ask on streamed replies too, which a proxy may then hold back.
    request.header("accept-encoding", "gzip").call().map_err(|e| format!("Model list request failed: {e}."))
}

fn read_models(mut response: ureq::http::Response<ureq::Body>, parse: impl Fn(&Value) -> Vec<Model>) -> Result<Vec<Model>, String> {
    if response.headers().get("content-encoding").is_some_and(|encoding| encoding.as_bytes().eq_ignore_ascii_case(b"gzip")) {
        // As a body again, so `read_to_string` counts its 10 MB limit in decoded bytes.
        response = response.map(|body| ureq::Body::builder().reader(flate2::read::MultiGzDecoder::new(body.into_reader())));
    }
    let status = response.status().as_u16();
    if status != 200 {
        let text = response.body_mut().read_to_string().unwrap_or_default();
        let body: Value = serde_json::from_str(&text).unwrap_or_default();
        // The provider's own words, as "Incorrect API key provided", say what to do; a proxy's HTML page does not.
        return Err(match super::shown(body["error"]["message"].as_str().unwrap_or(&text)) {
            reason if reason.is_empty() || reason.starts_with('<') => format!("Model list request failed ({status})."),
            reason => format!("Model list request failed ({status}): {reason}"),
        });
    }
    let text = response.body_mut().read_to_string().map_err(|e| format!("Model list request failed: {e}."))?;
    let body: Value = serde_json::from_str(&text).map_err(|e| format!("Model list is not JSON: {e}."))?;
    Ok(parse(&body))
}
