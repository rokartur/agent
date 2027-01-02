use serde_json::{Value, json};

use crate::settings::{COMMON_LEVELS, CYBER_ACCESS, DEFAULT_MODEL, PREVIOUS_DEFAULT_MODEL, THINKING_LEVELS};

/// The Codex model list has no output limit; every Codex model takes this many.
const CODEX_MAX_TOKENS: u64 = 128_000;

/// The providers this agent can talk to.
pub const PROVIDERS: [&str; 6] = ["anthropic", "openai-codex", "openrouter", "github-copilot", "xai-grok", super::accounts::POOL];
pub struct Preset {
    pub name: &'static str,
    pub base_url: &'static str,
    /// Empty for local servers, which take no key.
    pub api_key_env: &'static str,
}

/// OpenAI-compatible providers `custom_providers` can name without a `base_url`; URLs and variables as jcode and pi use them.
pub const PRESETS: [Preset; 42] = [
    Preset { name: "openai", base_url: "https://api.openai.com/v1", api_key_env: "OPENAI_API_KEY" },
    Preset { name: "groq", base_url: "https://api.groq.com/openai/v1", api_key_env: "GROQ_API_KEY" },
    Preset { name: "cerebras", base_url: "https://api.cerebras.ai/v1", api_key_env: "CEREBRAS_API_KEY" },
    Preset { name: "mistral", base_url: "https://api.mistral.ai/v1", api_key_env: "MISTRAL_API_KEY" },
    Preset { name: "xai", base_url: "https://api.x.ai/v1", api_key_env: "XAI_API_KEY" },
    Preset { name: "meta", base_url: "https://api.meta.ai/v1", api_key_env: "MODEL_API_KEY" },
    Preset { name: "deepseek", base_url: "https://api.deepseek.com", api_key_env: "DEEPSEEK_API_KEY" },
    Preset { name: "together", base_url: "https://api.together.xyz/v1", api_key_env: "TOGETHER_API_KEY" },
    Preset { name: "fireworks", base_url: "https://api.fireworks.ai/inference/v1", api_key_env: "FIREWORKS_API_KEY" },
    Preset { name: "deepinfra", base_url: "https://api.deepinfra.com/v1/openai", api_key_env: "DEEPINFRA_API_KEY" },
    Preset { name: "novita", base_url: "https://api.novita.ai/openai", api_key_env: "NOVITA_API_KEY" },
    Preset { name: "perplexity", base_url: "https://api.perplexity.ai", api_key_env: "PERPLEXITY_API_KEY" },
    Preset { name: "huggingface", base_url: "https://router.huggingface.co/v1", api_key_env: "HF_TOKEN" },
    Preset { name: "nvidia", base_url: "https://integrate.api.nvidia.com/v1", api_key_env: "NVIDIA_API_KEY" },
    Preset { name: "baseten", base_url: "https://inference.baseten.co/v1", api_key_env: "BASETEN_API_KEY" },
    Preset { name: "nebius", base_url: "https://api.tokenfactory.nebius.com/v1", api_key_env: "NEBIUS_API_KEY" },
    Preset { name: "scaleway", base_url: "https://api.scaleway.ai/v1", api_key_env: "SCALEWAY_API_KEY" },
    Preset { name: "stackit", base_url: "https://api.openai-compat.model-serving.eu01.onstackit.cloud/v1", api_key_env: "STACKIT_API_KEY" },
    Preset { name: "chutes", base_url: "https://llm.chutes.ai/v1", api_key_env: "CHUTES_API_KEY" },
    Preset { name: "cortecs", base_url: "https://api.cortecs.ai/v1", api_key_env: "CORTECS_API_KEY" },
    Preset { name: "fpt", base_url: "https://mkp-api.fptcloud.com", api_key_env: "FPT_API_KEY" },
    Preset { name: "firmware", base_url: "https://app.frogbot.ai/api/v1", api_key_env: "FIRMWARE_API_KEY" },
    Preset { name: "302ai", base_url: "https://api.302.ai/v1", api_key_env: "302AI_API_KEY" },
    Preset { name: "conifer", base_url: "https://api.conifer.build/v1", api_key_env: "CONIFER_API_KEY" },
    Preset { name: "celeris", base_url: "https://inference.celeris.ai/celeris-1/v1", api_key_env: "CELERIS_API_KEY" },
    Preset { name: "orcarouter", base_url: "https://api.orcarouter.ai/v1", api_key_env: "ORCAROUTER_API_KEY" },
    Preset { name: "vercel-ai-gateway", base_url: "https://ai-gateway.vercel.sh/v1", api_key_env: "AI_GATEWAY_API_KEY" },
    Preset { name: "opencode", base_url: "https://opencode.ai/inference/v1", api_key_env: "OPENCODE_API_KEY" },
    Preset { name: "opencode-go", base_url: "https://opencode.ai/inference/go/v1", api_key_env: "OPENCODE_API_KEY" },
    Preset { name: "moonshotai", base_url: "https://api.moonshot.ai/v1", api_key_env: "MOONSHOT_API_KEY" },
    Preset { name: "moonshotai-cn", base_url: "https://api.moonshot.cn/v1", api_key_env: "MOONSHOT_API_KEY" },
    Preset { name: "kimi-coding", base_url: "https://api.kimi.com/coding/v1", api_key_env: "KIMI_API_KEY" },
    Preset { name: "zai", base_url: "https://api.z.ai/api/coding/paas/v4", api_key_env: "ZAI_API_KEY" },
    Preset { name: "zai-coding-cn", base_url: "https://open.bigmodel.cn/api/coding/paas/v4", api_key_env: "ZAI_CODING_CN_API_KEY" },
    Preset { name: "minimax", base_url: "https://api.minimax.io/v1", api_key_env: "MINIMAX_API_KEY" },
    Preset { name: "minimax-cn", base_url: "https://api.minimaxi.com/v1", api_key_env: "MINIMAX_CN_API_KEY" },
    Preset { name: "alibaba-coding-plan", base_url: "https://coding-intl.dashscope.aliyuncs.com/v1", api_key_env: "BAILIAN_CODING_PLAN_API_KEY" },
    Preset { name: "qwen-token-plan", base_url: "https://token-plan.ap-southeast-1.maas.aliyuncs.com/compatible-mode/v1", api_key_env: "QWEN_TOKEN_PLAN_API_KEY" },
    Preset { name: "xiaomi", base_url: "https://api.xiaomimimo.com/v1", api_key_env: "XIAOMI_API_KEY" },
    Preset { name: "ant-ling", base_url: "https://api.ant-ling.com/v1", api_key_env: "ANT_LING_API_KEY" },
    Preset { name: "ollama", base_url: "http://127.0.0.1:11434/v1", api_key_env: "" },
    Preset { name: "lmstudio", base_url: "http://127.0.0.1:1234/v1", api_key_env: "" },
];
/// For a custom provider's model whose list gives no window; Ollama's `/v1/models` never does.
pub const DEFAULT_CONTEXT_WINDOW: u64 = 32_768;
pub const DEFAULT_MAX_TOKENS: u64 = 16_384;

/// OpenRouter's routers (`openrouter/auto`) list no output limit.
const OPENROUTER_MAX_TOKENS: u64 = 32_000;

#[derive(Clone, Default)]
pub struct Model {
    pub provider: String,
    pub id: String,
    pub name: String,
    pub context_window: u64,
    pub max_tokens: u64,
    /// Names of the accounts whose live model list has this model; empty for OpenRouter's public list.
    pub accounts: Vec<String>,
    /// OpenRouter's list price; None elsewhere, since Anthropic and OpenAI list none (see `price`).
    pub price: Option<Price>,
    /// Anthropic's `capabilities.async_tools.supported`: a call can answer `status: "running"` and send its result later.
    pub async_tools: bool,
    /// Codex's `supported_reasoning_levels`; empty where the list gives none.
    pub efforts: Vec<String>,
    pub default_effort: Option<String>,
    /// The `SPEEDS` above standard that Codex's list gives the model; empty where the list gives none.
    pub speeds: Vec<String>,
    /// The Cyber Access programs Codex's list lets this account choose: `standard`, `daybreak_blue`, `daybreak_red`.
    pub cyber: Vec<String>,
}

/// The agent's levels the model lists, `none` as `off`; every common one when the list gives none.
pub fn levels(model: Option<&Model>) -> Vec<&'static str> {
    let listed = |level: &&str| model.is_some_and(|model| model.efforts.iter().any(|effort| effort == level || (*level == "off" && effort == "none")));
    let levels: Vec<_> = THINKING_LEVELS.into_iter().filter(listed).collect();
    if levels.is_empty() { COMMON_LEVELS.to_vec() } else { levels }
}

/// The highest of `levels` up to `asked`, else the lowest, like `codex::effort`. What asks for a little reasoning gets
/// the least there is, not none.
pub fn nearest(levels: &[&'static str], asked: &str) -> &'static str {
    let rank = |value: &str| THINKING_LEVELS.iter().position(|level| *level == value);
    let asked = if asked == "minimal" && !levels.contains(&asked) { "low" } else { asked };
    levels.iter().rev().copied().find(|level| rank(level) <= rank(asked)).unwrap_or(levels[0])
}

#[derive(Clone, PartialEq, Debug)]
pub struct Price {
    pub base: Rates,
    /// OpenRouter's `overrides` as (min prompt tokens, rates): Haiku 5.5 costs 5x from 100k, GPT models 2x from 272k.
    pub long_prompt: Vec<(u64, Rates)>,
}

/// Dollars per token.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Rates {
    pub input: f64,
    pub output: f64,
    pub cache_read: f64,
    pub cache_write: f64,
}

/// Adds one account's live list to the catalog, so each model knows every account that can use it.
pub fn merge(catalog: &mut Vec<Model>, listed: Vec<Model>, account: &str) {
    for model in listed {
        match catalog.iter_mut().find(|m| m.provider == model.provider && m.id == model.id) {
            Some(known) => {
                known.accounts.push(account.into());
                for (kept, more) in [(&mut known.speeds, model.speeds), (&mut known.cyber, model.cyber)] {
                    kept.extend(more.into_iter().filter(|value| !kept.contains(value)).collect::<Vec<_>>());
                }
            }
            None => catalog.push(Model { accounts: vec![account.into()], ..model }),
        }
    }
}

/// Whether the account may get requests for this model. An account no list came from (a failed fetch,
/// a /login after startup, any OpenRouter key) is unchecked, so the API decides.
pub fn serves(catalog: &[Model], model: &Model, account: &str) -> bool {
    let checked = catalog.iter().any(|m| m.provider == model.provider && m.accounts.iter().any(|a| a == account));
    !checked || model.accounts.iter().any(|a| a == account)
}

/// Anthropic's `GET /v1/models`, newest first.
pub fn parse_anthropic(body: &Value) -> Vec<Model> {
    let mut models = Vec::new();
    for m in body["data"].as_array().into_iter().flatten() {
        let (Some(id), Some(context_window), Some(max_tokens)) = (m["id"].as_str(), m["max_input_tokens"].as_u64(), m["max_tokens"].as_u64()) else { continue };
        let name = m["display_name"].as_str().unwrap_or(id);
        let capabilities = &m["capabilities"];
        let async_tools = capabilities["async_tools"]["supported"] == true;
        let mut efforts: Vec<String> = Vec::new();
        if capabilities["effort"]["supported"] == true {
            efforts.extend((capabilities["thinking"]["types"]["disabled"]["supported"] != false).then(|| "none".into()));
            efforts.extend(["low", "medium", "high", "xhigh", "max"].into_iter().filter(|level| capabilities["effort"][level]["supported"] == true).map(String::from));
        }
        models.push(Model { provider: "anthropic".into(), id: id.into(), name: name.into(), context_window, max_tokens, accounts: Vec::new(), price: None, async_tools, efforts, ..Model::default() });
    }
    models
}

/// A usagefleet pool's Anthropic list, as `usagefleet/<provider>/<id>` so its models stay apart from an Anthropic account's.
pub fn parse_pool(body: &Value) -> Vec<Model> {
    let pool = super::accounts::POOL;
    parse_anthropic(body).into_iter().map(|m| Model { provider: pool.into(), id: format!("{pool}/claude/{}", m.id), ..m }).collect()
}

/// A usagefleet pool's OpenAI list, as `usagefleet/<provider>/<id>`: the server lists only providers with an account in the pool.
/// Claude's entries carry no context window; `list_models` swaps them for Anthropic's list.
pub fn parse_pool_openai(body: &Value) -> Vec<Model> {
    let pool = super::accounts::POOL;
    let mut models = Vec::new();
    for m in body["data"].as_array().into_iter().flatten() {
        let Some(id) = m["id"].as_str() else { continue };
        let listed = m["context_window"].as_u64();
        let Some(owner) = m["owned_by"].as_str() else { continue };
        let (context_window, max_tokens) = match owner {
            "claude" => (DEFAULT_CONTEXT_WINDOW, DEFAULT_MAX_TOKENS),
            "codex" => (listed.unwrap_or(DEFAULT_CONTEXT_WINDOW), CODEX_MAX_TOKENS),
            "grok" if !super::xai::NOT_CHAT.iter().any(|prefix| id.starts_with(prefix)) => (listed.unwrap_or(super::xai::CONTEXT_WINDOW), super::xai::MAX_TOKENS),
            _ => continue,
        };
        models.push(Model {
            provider: pool.into(),
            id: format!("{pool}/{owner}/{id}"),
            name: id.into(),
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

/// The pool API expects the upstream id even when resuming an old session.
pub fn pool_id(id: &str) -> Option<&str> {
    let tail = id.strip_prefix("usagefleet/")?;
    Some(match tail.split_once('/') {
        Some(("claude" | "codex" | "grok", model)) => model,
        _ => tail,
    })
}

pub fn upgrade_pool_id(id: &str) -> String {
    let Some(model) = id.strip_prefix("usagefleet/").filter(|m| !m.is_empty() && !m.contains('/')) else { return id.into() };
    let owner = if model.starts_with("claude") {
        "claude"
    } else if model.starts_with("grok") {
        "grok"
    } else {
        "codex"
    };
    format!("usagefleet/{owner}/{model}")
}

/// Whether a pool model goes to the pool's Messages route; the server picks the provider by the same prefix.
pub fn pool_claude(id: &str) -> bool {
    pool_id(id).unwrap_or(id).starts_with("claude")
}

/// Codex's `GET /codex/models`, in picker order; hidden models are internal.
pub fn parse_codex(body: &Value) -> Vec<Model> {
    let mut models = Vec::new();
    for m in body["models"].as_array().into_iter().flatten() {
        let (Some(id), Some(context_window)) = (m["slug"].as_str(), m["context_window"].as_u64()) else { continue };
        if m["visibility"] != "list" {
            continue;
        }
        let name = m["display_name"].as_str().unwrap_or(id);
        let tiers = m["service_tiers"].as_array().filter(|tiers| !tiers.is_empty()).or(m["additional_speed_tiers"].as_array());
        let tiers: Vec<&str> = tiers.into_iter().flatten().filter_map(|tier| tier["id"].as_str().or(tier.as_str())).collect();
        let speeds = [("fast", ["priority", "fast"]), ("ultrafast", ["ultrafast", "ultrafast"])].into_iter().filter(|(_, ids)| ids.iter().any(|id| tiers.contains(id)));
        let cyber = m["available_access_programs"]["cyber"].as_array().into_iter().flatten().filter_map(Value::as_str);
        let cyber = CYBER_ACCESS.into_iter().filter(|program| !program.is_empty() && cyber.clone().any(|listed| listed == *program));
        let efforts = m["supported_reasoning_levels"].as_array().into_iter().flatten().filter_map(|level| Some(level["effort"].as_str()?.to_string())).collect();
        models.push(Model {
            provider: "openai-codex".into(),
            id: id.into(),
            name: name.into(),
            context_window,
            max_tokens: CODEX_MAX_TOKENS,
            accounts: Vec::new(),
            price: None,
            async_tools: false,
            default_effort: m["default_reasoning_level"].as_str().map(String::from),
            efforts,
            speeds: speeds.map(|(speed, _)| speed.into()).collect(),
            cyber: cyber.map(String::from).collect(),
        });
    }
    models
}

/// A pool lists no efforts for its Codex models, which are the ones a ChatGPT login lists.
pub fn pool_as_codex(catalog: &mut [Model]) {
    let known: Vec<Model> = catalog.iter().filter(|m| m.provider == "openai-codex").cloned().collect();
    for model in catalog.iter_mut().filter(|m| m.provider == super::accounts::POOL && m.efforts.is_empty()) {
        if let Some(twin) = known.iter().find(|m| pool_id(&model.id) == Some(&m.id)) {
            (model.efforts, model.default_effort, model.speeds) = (twin.efforts.clone(), twin.default_effort.clone(), twin.speeds.clone());
        }
    }
}

/// OpenRouter's `GET /v1/models`, newest first; models without tool calling cannot run the agent.
pub fn parse_openrouter(body: &Value) -> Vec<Model> {
    let mut models = Vec::new();
    for m in body["data"].as_array().into_iter().flatten() {
        let (Some(id), Some(context_window)) = (m["id"].as_str(), m["context_length"].as_u64()) else { continue };
        if !m["supported_parameters"].as_array().is_some_and(|p| p.iter().any(|p| p == "tools")) {
            continue;
        }
        let name = m["name"].as_str().unwrap_or(id);
        let max_tokens = m["top_provider"]["max_completion_tokens"].as_u64().unwrap_or(OPENROUTER_MAX_TOKENS);
        models.push(Model {
            provider: "openrouter".into(),
            id: id.into(),
            name: name.into(),
            context_window,
            max_tokens,
            accounts: Vec::new(),
            price: openrouter_price(&m["pricing"]),
            async_tools: false,
            ..Model::default()
        });
    }
    models
}

/// An OpenAI-compatible `GET /models` as `<provider>/<id>`; `context_length` is a common extension, not the standard.
pub fn parse_openai(provider: &str, body: &Value) -> Vec<Model> {
    let mut models = Vec::new();
    for m in body["data"].as_array().into_iter().flatten() {
        let Some(id) = m["id"].as_str() else { continue };
        let context_window = m["context_length"].as_u64().or(m["context_window"].as_u64()).unwrap_or(DEFAULT_CONTEXT_WINDOW);
        models.push(Model {
            provider: provider.into(),
            id: format!("{provider}/{id}"),
            name: id.into(),
            context_window,
            max_tokens: DEFAULT_MAX_TOKENS,
            accounts: Vec::new(),
            price: None,
            async_tools: false,
            ..Model::default()
        });
    }
    models
}

/// OpenAI's own `GET /models` behind an API key, with bare ids like the ChatGPT list's.
pub fn parse_openai_api(body: &Value) -> Vec<Model> {
    parse_openai("openai-codex", body).into_iter().map(|m| Model { id: m.name.clone(), ..m }).collect()
}

/// OpenAI's list names embedding, audio and image models and no sizes: keeps the ids a ChatGPT login
/// or OpenRouter (with tool calling) lists, at OpenRouter's sizes.
pub fn sized_by_router(listed: Vec<Model>, catalog: &[Model]) -> Vec<Model> {
    let mut models = Vec::new();
    for model in listed {
        if catalog.iter().any(|m| m.provider == model.provider && m.id == model.id) {
            models.push(model);
            continue;
        }
        let routed = format!("openai/{}", model.id);
        let Some(twin) = catalog.iter().find(|m| m.provider == "openrouter" && m.id == routed) else { continue };
        models.push(Model { context_window: twin.context_window, max_tokens: twin.max_tokens, ..model });
    }
    models
}

/// None for routers like `openrouter/auto`, which list -1 since the routed model decides.
fn openrouter_price(pricing: &Value) -> Option<Price> {
    let mut long_prompt = Vec::new();
    for tier in pricing["overrides"].as_array().into_iter().flatten() {
        long_prompt.push((tier["min_prompt_tokens"].as_u64()?, openrouter_rates(tier)?));
    }
    Some(Price { base: openrouter_rates(pricing)?, long_prompt })
}

fn openrouter_rates(pricing: &Value) -> Option<Rates> {
    let rate = |key: &str| pricing[key].as_str()?.parse::<f64>().ok().filter(|rate| rate.is_finite());
    let (input, output) = (rate("prompt")?, rate("completion")?);
    if input < 0.0 || output < 0.0 {
        return None;
    }
    // Models without cache rates report no cache tokens, so the fallback only matters if that changes.
    Some(Rates { input, output, cache_read: rate("input_cache_read").unwrap_or(input), cache_write: rate("input_cache_write").unwrap_or(input) })
}

/// The price of a model id from usage records. Native Anthropic, Codex and Antigravity models take their OpenRouter twin's,
/// `claude-opus-5-5` from `anthropic/claude-opus-5.5`, since their own model lists have no prices.
pub fn price<'a>(catalog: &'a [Model], id: &str) -> Option<&'a Price> {
    if let Some(price) = catalog.iter().find(|m| m.id == id).and_then(|m| m.price.as_ref()) {
        return Some(price);
    }
    let dashed = pool_id(id).or(id.strip_prefix("antigravity/")).unwrap_or(id).replace('.', "-");
    let twin = |listed: &str| ["anthropic/", "openai/", "google/"].iter().any(|vendor| listed.strip_prefix(vendor).is_some_and(|name| name.replace('.', "-") == dashed));
    catalog.iter().find(|m| m.provider == "openrouter" && (m.id == id || twin(&m.id)))?.price.as_ref()
}

/// Our OpenRouter routers as (id, name): each sends a request to the `:free` models of `free_route`.
const FREE_ROUTERS: [(&str, &str); 2] = [("clef/auto", "clef/auto (free)"), ("clef-flash/auto", "clef-flash/auto (free)")];
/// The id words that mark a small, fast model, like `nemotron-3.5-lightning` or `laguna-xs-2.1`.
const FLASH_WORDS: [&str; 7] = ["flash", "lightning", "lite", "mini", "nano", "small", "xs"];

/// A catalog entry per router that has free models, sized to fit every model it can land on.
pub fn free_routers(catalog: &[Model]) -> Vec<Model> {
    let mut routers = Vec::new();
    for (id, name) in FREE_ROUTERS {
        let route = free_route(catalog, id);
        let (Some(context_window), Some(max_tokens)) = (route.iter().map(|m| m.context_window).min(), route.iter().map(|m| m.max_tokens).min()) else { continue };
        routers.push(Model { provider: "openrouter".into(), id: id.into(), name: name.into(), context_window, max_tokens, accounts: Vec::new(), price: None, async_tools: false, ..Model::default() });
    }
    routers
}

/// The free models a router tries, biggest context first: `clef-flash` the small fast ones, `clef` the rest.
/// Empty for a model that is no router. Four, since OpenRouter's Messages `fallbacks` takes at most 3 after the first.
pub fn free_route<'a>(catalog: &'a [Model], router: &str) -> Vec<&'a Model> {
    if !FREE_ROUTERS.iter().any(|(id, _)| *id == router) {
        return Vec::new();
    }
    let flash = router == "clef-flash/auto";
    let mut route: Vec<&Model> = catalog.iter().filter(|m| m.provider == "openrouter" && m.id.ends_with(":free") && is_flash(m) == flash).collect();
    route.sort_by_key(|m| std::cmp::Reverse(m.context_window));
    route.truncate(4);
    route
}

fn is_flash(model: &Model) -> bool {
    let name = model.id.rsplit('/').next().unwrap_or_default().trim_end_matches(":free");
    name.split('-').any(|word| FLASH_WORDS.contains(&word))
}

/// The catalog as the cache file stores it.
pub fn to_cache(catalog: &[Model]) -> String {
    let rates = |r: &Rates| json!([r.input, r.output, r.cache_read, r.cache_write]);
    let models: Vec<Value> = catalog
        .iter()
        .map(|m| {
            let price = m.price.as_ref().map(|p| json!({"base": rates(&p.base), "long_prompt": p.long_prompt.iter().map(|(from, r)| json!([from, rates(r)])).collect::<Vec<_>>()}));
            json!({"provider": m.provider, "id": m.id, "name": m.name, "context_window": m.context_window, "max_tokens": m.max_tokens, "accounts": m.accounts, "price": price, "async_tools": m.async_tools, "default_effort": m.default_effort, "efforts": m.efforts, "speeds": m.speeds, "cyber": m.cyber})
        })
        .collect();
    Value::Array(models).to_string()
}

/// The catalog `to_cache` wrote; None when the file is not one, or an older version wrote it without a field of today.
pub fn from_cache(text: &str) -> Option<Vec<Model>> {
    let rates = |v: &Value| Some(Rates { input: v[0].as_f64()?, output: v[1].as_f64()?, cache_read: v[2].as_f64()?, cache_write: v[3].as_f64()? });
    let words = |value: &Value| value.as_array()?.iter().map(|word| word.as_str().map(String::from)).collect::<Option<Vec<_>>>();
    let mut catalog = Vec::new();
    for m in serde_json::from_str::<Value>(text).ok()?.as_array()? {
        let price = match &m["price"] {
            Value::Null => None,
            p => Some(Price { base: rates(&p["base"])?, long_prompt: p["long_prompt"].as_array()?.iter().map(|tier| Some((tier[0].as_u64()?, rates(&tier[1])?))).collect::<Option<_>>()? }),
        };
        catalog.push(Model {
            provider: m["provider"].as_str()?.into(),
            id: m["id"].as_str()?.into(),
            name: m["name"].as_str()?.into(),
            context_window: m["context_window"].as_u64()?,
            max_tokens: m["max_tokens"].as_u64()?,
            accounts: words(&m["accounts"])?,
            price,
            async_tools: m["async_tools"] == true,
            default_effort: m["default_effort"].as_str().map(String::from),
            efforts: words(&m["efforts"])?,
            speeds: words(&m["speeds"])?,
            cyber: words(&m["cyber"])?,
        });
    }
    Some(catalog)
}

/// The default Claude model, or the one before it when the accounts do not list the new one.
pub fn default_claude(catalog: &[Model]) -> Option<&Model> {
    [DEFAULT_MODEL, PREVIOUS_DEFAULT_MODEL].into_iter().find_map(|id| catalog.iter().find(|m| m.id == id))
}

/// The provider's newest small model (haiku, luna), used for summaries and permission reviews; `model` itself when its provider lists none.
pub fn small_model<'a>(catalog: &'a [Model], model: &'a Model) -> &'a Model {
    catalog.iter().find(|m| m.provider == model.provider && is_small(m)).unwrap_or(model)
}

fn is_small(model: &Model) -> bool {
    model.id.contains("haiku") || model.id.contains("luna")
}

/// Footer label: "Claude Opus 5.5" becomes "anthropic/opus-5-5", since one model can come from several providers.
/// OpenRouter shows the id, since names like "Auto Router" hide whose model it is.
pub fn short_label(model: &Model) -> String {
    format!("{}/{}", model.provider, short_name(model).replace([' ', '.'], "-"))
}

/// "Claude Opus 5.5" becomes "opus 5.5"; OpenRouter keeps the id, as in `short_label`.
pub fn short_name(model: &Model) -> String {
    if model.provider == "openrouter" {
        return model.id.clone();
    }
    let lower = model.name.to_lowercase();
    lower.strip_prefix("claude ").unwrap_or(&lower).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(provider: &str, id: &str) -> Model {
        Model { provider: provider.into(), id: id.into(), name: id.into(), context_window: 1, max_tokens: 1, accounts: Vec::new(), price: None, async_tools: false, ..Model::default() }
    }

    #[test]
    fn the_cached_catalog_reads_back_as_it_was_saved() {
        let rates = Rates { input: 1e-7, output: 5e-7, cache_read: 1e-8, cache_write: 1.25e-7 };
        let priced = Model { accounts: vec!["work".into()], price: Some(Price { base: rates, long_prompt: vec![(100_000, rates)] }), ..model("openrouter", "a/b") };
        let codex = Model { efforts: vec!["low".into(), "max".into()], ..model("openai-codex", "gpt-6-luna") };
        let catalog = vec![priced, codex];
        let back = from_cache(&to_cache(&catalog)).unwrap();
        assert_eq!(back.len(), 2);
        assert_eq!((back[0].id.as_str(), back[0].accounts.as_slice(), back[0].price.as_ref()), ("a/b", &["work".to_string()][..], catalog[0].price.as_ref()));
        assert_eq!((back[1].price.as_ref(), &back[1].efforts), (None, &catalog[1].efforts));
        assert!(from_cache("{\"not\": \"a list\"}").is_none());
    }

    #[test]
    fn an_openai_model_list_prefixes_ids_and_reads_either_context_field() {
        let body = json!({"data": [{"id": "a", "context_length": 8192}, {"id": "b", "context_window": 4096}, {"id": "c"}, {"object": "model"}]});
        let models = parse_openai("groq", &body);
        let listed: Vec<_> = models.iter().map(|m| (m.id.as_str(), m.name.as_str(), m.context_window)).collect();
        assert_eq!(listed, [("groq/a", "a", 8192), ("groq/b", "b", 4096), ("groq/c", "c", DEFAULT_CONTEXT_WINDOW)]);
    }

    #[test]
    fn small_model_falls_back_to_the_model_itself_and_labels_are_short() {
        let opus = Model { name: "Claude Opus 5.5".into(), ..model("anthropic", "claude-opus-5-5") };
        let terra = model("openai-codex", "gpt-5.6-terra");
        let models = [opus.clone(), model("anthropic", "claude-haiku-5-5"), terra.clone()];
        assert_eq!(short_label(&opus), "anthropic/opus-5-5");
        assert_eq!(small_model(&models, &opus).id, "claude-haiku-5-5");
        assert_eq!(small_model(&models, &terra).id, "gpt-5.6-terra");
        let router = Model { name: "Auto Router".into(), ..model("openrouter", "openrouter/auto") };
        assert_eq!(short_label(&router), "openrouter/openrouter/auto");
    }

    #[test]
    fn only_accounts_that_list_a_model_serve_it() {
        let mut catalog = Vec::new();
        merge(&mut catalog, vec![model("openai-codex", "gpt-6-luna"), model("openai-codex", "gpt-6-sol")], "pro");
        merge(&mut catalog, vec![model("openai-codex", "gpt-6-luna")], "plus");
        let (luna, sol) = (&catalog[0], &catalog[1]);
        assert_eq!(luna.accounts, ["pro", "plus"]);
        assert!(serves(&catalog, sol, "pro"));
        assert!(!serves(&catalog, sol, "plus"));
        assert!(serves(&catalog, sol, "logged-in-later"));
    }

    #[test]
    fn openrouter_list_keeps_tool_models_and_defaults_a_missing_output_limit() {
        let body = json!({"data": [
            {"id": "anthropic/claude-haiku-5.5", "name": "Anthropic: Claude Haiku 5.5", "context_length": 1000000, "top_provider": {"max_completion_tokens": 128000}, "supported_parameters": ["tools"], "pricing": {"prompt": "0.0000001", "completion": "0.0000005", "input_cache_read": "0.00000001", "input_cache_write": "0.000000125", "overrides": [{"min_prompt_tokens": 100000, "prompt": "0.0000005", "completion": "0.0000025", "input_cache_read": "0.00000005", "input_cache_write": "0.000000625"}]}},
            {"id": "openrouter/auto", "name": "Auto Router", "context_length": 2000000, "top_provider": {"max_completion_tokens": null}, "supported_parameters": ["tools"], "pricing": {"prompt": "-1", "completion": "-1"}},
            {"id": "moondream/moondream3-preview", "context_length": 32000, "top_provider": {}, "supported_parameters": ["temperature"]}
        ]});
        let models = parse_openrouter(&body);
        let ids: Vec<(&str, u64)> = models.iter().map(|m| (m.id.as_str(), m.max_tokens)).collect();
        assert_eq!(ids, [("anthropic/claude-haiku-5.5", 128000), ("openrouter/auto", OPENROUTER_MAX_TOKENS)]);
        assert!(models.iter().all(|m| m.provider == "openrouter"));

        let haiku = Price {
            base: Rates { input: 1e-7, output: 5e-7, cache_read: 1e-8, cache_write: 1.25e-7 },
            long_prompt: vec![(100_000, Rates { input: 5e-7, output: 2.5e-6, cache_read: 5e-8, cache_write: 6.25e-7 })],
        };
        assert_eq!(price(&models, "claude-haiku-5-5"), Some(&haiku));
        assert_eq!(price(&models, "usagefleet/claude/claude-haiku-5-5"), Some(&haiku));
        assert_eq!(price(&models, "anthropic/claude-haiku-5.5"), Some(&haiku));
        assert_eq!(price(&models, "antigravity/claude-haiku-5-5"), Some(&haiku));
        assert_eq!(price(&[Model { id: "google/gemini-4-neon".into(), ..models[0].clone() }], "antigravity/gemini-4-neon"), Some(&haiku));
        assert_eq!(price(&models, "openrouter/auto"), None);
        assert_eq!(price(&models, "claude-haiku-5"), None);
    }

    #[test]
    fn free_routers_split_free_models_into_flash_and_the_rest() {
        let free = |id: &str, context_window: u64| Model { context_window, ..model("openrouter", id) };
        let catalog = [
            free("liquid/lfm-2.5-2.6b:free", 65536),
            free("nvidia/nemotron-3-ultra:free", 1000000),
            free("nvidia/nemotron-3.5-lightning:free", 1000000),
            free("poolside/laguna-xs-2.1:free", 262144),
            model("openrouter", "anthropic/claude-haiku-5.5"),
            model("anthropic", "claude-mini:free"),
        ];
        let ids = |router: &str| free_route(&catalog, router).iter().map(|m| m.id.as_str()).collect::<Vec<_>>();
        assert_eq!(ids("clef/auto"), ["nvidia/nemotron-3-ultra:free", "liquid/lfm-2.5-2.6b:free"]);
        assert_eq!(ids("clef-flash/auto"), ["nvidia/nemotron-3.5-lightning:free", "poolside/laguna-xs-2.1:free"]);
        assert!(ids("anthropic/claude-haiku-5.5").is_empty());
        let clef = &free_routers(&catalog)[0];
        assert_eq!((clef.id.as_str(), clef.name.as_str(), clef.context_window), ("clef/auto", "clef/auto (free)", 65536));
    }

    #[test]
    fn codex_list_skips_hidden_models() {
        let body = json!({"models": [
            {"slug": "gpt-6-luna", "display_name": "GPT-6-Luna", "context_window": 272000, "visibility": "list", "supported_reasoning_levels": [{"effort": "low", "description": "Fast"}, {"effort": "max"}]},
            {"slug": "codex-auto-review", "context_window": 272000, "visibility": "hide"},
        ]});
        let listed: Vec<(String, Vec<String>)> = parse_codex(&body).into_iter().map(|m| (m.id, m.efforts)).collect();
        assert_eq!(listed, [("gpt-6-luna".to_string(), vec!["low".to_string(), "max".to_string()])]);
    }

    #[test]
    fn codex_lists_the_speeds_and_the_access_of_each_model() {
        let body = json!({"models": [
            {"slug": "sol", "context_window": 1, "visibility": "list", "service_tiers": [{"id": "priority"}, {"id": "ultrafast"}], "available_access_programs": {"cyber": ["standard", "daybreak_red", "later"]}},
            {"slug": "luna", "context_window": 1, "visibility": "list", "additional_speed_tiers": ["fast"], "available_access_programs": {"cyber": ["standard"]}},
            {"slug": "terra", "context_window": 1, "visibility": "list"},
        ]});
        let listed = from_cache(&to_cache(&parse_codex(&body))).unwrap();
        let of = |at: usize| (listed[at].speeds.join(" "), listed[at].cyber.join(" "));
        assert_eq!([of(0), of(1), of(2)], [("fast ultrafast", "standard daybreak_red"), ("fast", "standard"), ("", "")].map(|(speeds, cyber)| (speeds.to_string(), cyber.to_string())));

        let mut catalog = listed.clone();
        let second = Model { cyber: vec!["daybreak_blue".into()], speeds: vec!["fast".into()], ..catalog[1].clone() };
        merge(&mut catalog, vec![second], "second");
        assert_eq!((catalog[1].cyber.len(), catalog[1].speeds.len()), (2, 1));
    }

    #[test]
    fn claude_lists_the_efforts_it_takes() {
        let yes = json!({"supported": true});
        let body = json!({"data": [
            {"id": "claude-a", "max_input_tokens": 1, "max_tokens": 1, "capabilities": {"effort": {"supported": true, "low": yes, "high": yes, "xhigh": {"supported": false}, "max": yes}, "thinking": {"types": {"disabled": {"supported": false}}}}},
            {"id": "claude-b", "max_input_tokens": 1, "max_tokens": 1, "capabilities": {"effort": {"supported": true, "low": yes, "medium": yes}}},
            {"id": "claude-c", "max_input_tokens": 1, "max_tokens": 1},
        ]});
        let listed = parse_anthropic(&body);
        assert_eq!(levels(Some(&listed[0])), ["low", "high", "max"]);
        assert_eq!(levels(Some(&listed[1])), ["off", "low", "medium"]);
        assert_eq!(levels(Some(&listed[2])), COMMON_LEVELS);
        assert_eq!([nearest(&levels(Some(&listed[1])), "minimal"), nearest(&levels(Some(&listed[0])), "persistent"), nearest(&levels(Some(&listed[0])), "off")], ["low", "max", "low"]);
    }

    #[test]
    fn a_pools_codex_model_has_the_efforts_a_login_lists() {
        let mut catalog = vec![Model { efforts: vec!["ultra".into()], ..model("openai-codex", "gpt") }, model("usagefleet", "usagefleet/codex/gpt"), model("usagefleet", "usagefleet/codex/other")];
        pool_as_codex(&mut catalog);
        assert_eq!((catalog[1].efforts.as_slice(), catalog[2].efforts.is_empty()), (["ultra".to_string()].as_slice(), true));
    }
}
