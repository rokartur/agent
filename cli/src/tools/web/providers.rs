use super::html::{decode, strip_tags};
use super::{Hit, Page, host, http_agent};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::Duration;

const SEARCH_TIMEOUT: Duration = Duration::from_secs(30);
const MS_PER_DAY: u64 = 86_400_000;
const DDG_DEFAULT_URL: &str = "https://html.duckduckgo.com/html/";
const USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

/// Default local search chain: optional SearXNG first when configured, DuckDuckGo as zero-config fallback.
pub const PROVIDERS: [&str; 2] = ["searxng", "ddg"];

pub struct Query<'a> {
    pub remaining: &'a std::sync::atomic::AtomicUsize,
    pub text: &'a str,
    pub num_results: usize,
    pub recency: Option<Recency>,
    pub domains: &'a [String],
    pub category: Option<&'a str>,
}

impl Query<'_> {
    /// How many hits to read from a reply: with a domain filter all of them, since some of the first may not pass it.
    fn read_limit(&self) -> usize {
        if self.domains.is_empty() { self.num_results } else { usize::MAX }
    }
}

#[derive(Debug, Default)]
pub struct Response {
    pub answer: String,
    pub results: Vec<Hit>,
    pub inline: Vec<Page>,
    pub providers: Vec<String>,
}

/// `~/.agents/web-search.json` for one tool call.
pub struct Config {
    path: PathBuf,
    /// The providers "auto" and "all" try, in order.
    order: Vec<&'static str>,
    settings: Value,
}

/// A missing file is an empty config (DuckDuckGo still works with zero configuration).
pub fn load_config(path: &Path, order: Vec<&'static str>) -> Result<Config, String> {
    let settings = match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| format!("{} is not valid JSON: {e}", path.display()))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => json!({}),
        Err(e) => return Err(format!("Cannot read {}: {e}", path.display())),
    };
    Ok(Config { path: path.to_path_buf(), order, settings })
}

/// Runs `query` against the providers `requested` names: "auto" (or absent), "all", one name, or a list.
pub fn search(config: &Config, requested: &Value, query: &Query) -> Result<Response, String> {
    let requested = match requested {
        Value::Null => Value::from("auto"),
        Value::String(s) if s.trim().is_empty() => Value::from("auto"),
        other => other.clone(),
    };
    if let Some(list) = requested.as_array() {
        let mut names = Vec::new();
        for name in list {
            names.push(known(name.as_str().unwrap_or_default())?);
        }
        if names.is_empty() {
            return Err(format!("The provider list is empty. Use auto, all, or one of: {}.", PROVIDERS.join(", ")));
        }
        return search_parallel(config, &names, query, "Selected-provider");
    }
    match requested.as_str().unwrap_or_default().trim().to_lowercase().as_str() {
        "auto" => search_auto(config, query),
        "all" => {
            let available: Vec<&str> = config.order.iter().copied().filter(|p| is_configured(&config.settings, p)).collect();
            search_parallel(config, &available, query, "All-provider")
        }
        name => {
            let name = known(name)?;
            let mut response = search_one(config, name, query)?;
            response.providers = vec![name.to_string()];
            Ok(response)
        }
    }
}

fn known(name: &str) -> Result<&'static str, String> {
    let name = name.trim().to_lowercase();
    PROVIDERS.into_iter().find(|p| *p == name).ok_or_else(|| format!("Unknown provider \"{name}\". Use auto, all, or one of: {}.", PROVIDERS.join(", ")))
}

/// Configured provider goes first, then the order from `/settings`; unconfigured SearXNG is skipped and empty answers fall through.
fn search_auto(config: &Config, query: &Query) -> Result<Response, String> {
    let configured = config.settings["searchProvider"].as_str().or(config.settings["provider"].as_str()).and_then(|name| known(name).ok());
    let mut order: Vec<&str> = configured.into_iter().collect();
    order.extend(config.order.iter().copied().filter(|p| Some(*p) != configured));
    let mut errors = Vec::new();
    let mut first_empty = None;
    for provider in order {
        if !is_configured(&config.settings, provider) {
            continue;
        }
        match search_one(config, provider, query) {
            Ok(mut response) => {
                response.providers = vec![provider.to_string()];
                if !response.results.is_empty() || !response.answer.trim().is_empty() {
                    return Ok(response);
                }
                first_empty.get_or_insert(response);
            }
            Err(e) => errors.push(format!("{}: {e}", label(provider))),
        }
    }
    if let Some(response) = first_empty {
        return Ok(response);
    }
    Err(format!("Auto provider search failed:\n  - {}", errors.join("\n  - ")))
}

fn search_parallel(config: &Config, providers: &[&'static str], query: &Query, kind: &str) -> Result<Response, String> {
    let outcomes: Vec<(&str, Result<Response, String>)> = std::thread::scope(|scope| {
        let handles: Vec<_> = providers.iter().map(|p| (*p, scope.spawn(move || search_one(config, p, query)))).collect();
        handles.into_iter().map(|(p, handle)| (p, handle.join().unwrap_or_else(|_| Err("search thread panicked".into())))).collect()
    });
    let mut merged = Response::default();
    let mut sections = Vec::new();
    let mut failures = Vec::new();
    for (provider, outcome) in outcomes {
        match outcome {
            Ok(response) => {
                let answer = if response.answer.is_empty() { "(No answer text returned.)" } else { &response.answer };
                sections.push(format!("## {}\n\n{answer}", label(provider)));
                for hit in response.results {
                    if !merged.results.iter().any(|h| h.url == hit.url) {
                        merged.results.push(hit);
                    }
                }
                for page in response.inline {
                    if !merged.inline.iter().any(|p| p.url == page.url) {
                        merged.inline.push(page);
                    }
                }
                merged.providers.push(provider.to_string());
            }
            Err(e) => failures.push(format!("{}: {e}", label(provider))),
        }
    }
    if merged.providers.is_empty() {
        return Err(format!("{kind} search failed:\n  - {}", failures.join("\n  - ")));
    }
    if !failures.is_empty() {
        let lines: Vec<String> = failures.iter().map(|f| format!("- {f}")).collect();
        sections.push(format!("## Provider errors\n\n{}", lines.join("\n")));
    }
    merged.answer = sections.join("\n\n");
    Ok(merged)
}

fn search_one(config: &Config, provider: &str, query: &Query) -> Result<Response, String> {
    use std::sync::atomic::Ordering::Relaxed;
    query.remaining.try_update(Relaxed, Relaxed, |n| n.checked_sub(1)).map_err(|_| "WebSearch reached eight backend searches")?;
    let result = match provider {
        "searxng" => searxng(config, query),
        "ddg" => ddg(&config.settings, query),
        other => unreachable!("{other} is not in PROVIDERS"),
    };
    result
        .map(|mut response| {
            if !query.domains.is_empty() {
                let (allowed, blocked) = split_domains(query.domains);
                response.results.retain(|hit| accepts_domain(&hit.url, &allowed, &blocked));
                response.inline.retain(|page| accepts_domain(&page.url, &allowed, &blocked));
                response.results.truncate(query.num_results);
            }
            response
        })
        .map_err(|e| e.chars().take(400).collect())
}

pub fn label(provider: &str) -> &'static str {
    match provider {
        "searxng" => "SearXNG",
        "ddg" => "DuckDuckGo",
        other => unreachable!("{other} is not in PROVIDERS"),
    }
}

fn is_configured(settings: &Value, provider: &str) -> bool {
    match provider {
        "searxng" => searxng_raw_url(settings).is_some(),
        "ddg" => true,
        _ => false,
    }
}

fn searxng_raw_url(settings: &Value) -> Option<String> {
    if let Ok(value) = std::env::var("SEARXNG_URL")
        && !value.trim().is_empty()
    {
        return Some(value);
    }
    settings["searxngUrl"].as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from)
}

fn validate_url(raw: &str, field: &str) -> Result<String, String> {
    let trimmed = raw.trim().trim_end_matches('/');
    let valid = (trimmed.starts_with("https://") || trimmed.starts_with("http://")) && host(trimmed).is_some();
    if !valid {
        return Err(format!("{field} must be an absolute HTTP(S) URL"));
    }
    Ok(trimmed.to_string())
}

fn searxng(config: &Config, query: &Query) -> Result<Response, String> {
    let Some(raw) = searxng_raw_url(&config.settings) else {
        return Err(format!("SearXNG is not configured (set SEARXNG_URL or searxngUrl in {}).", config.path.display()));
    };
    let base = validate_url(&raw, "searxngUrl")?;
    let text = with_domains(query.text, query.domains);
    let mut url = format!("{base}/search?q={}&format=json", crate::api::oauth::percent_encode(&text));
    if let Some(range) = query.recency.map(Recency::as_str) {
        url.push_str(&format!("&time_range={range}"));
    }
    if let Some(category) = query.category.map(str::trim).filter(|c| !c.is_empty()) {
        url.push_str(&format!("&categories={}", crate::api::oauth::percent_encode(category)));
    }
    let agent = http_agent(SEARCH_TIMEOUT);
    let response = agent.get(&url).header("accept", "application/json").header("user-agent", USER_AGENT).call().map_err(|e| format!("SearXNG request failed: {e}"))?;
    let status = response.status().as_u16();
    let body = response.into_body().read_to_string().map_err(|e| format!("SearXNG read failed: {e}"))?;
    if status >= 400 || (300..400).contains(&status) {
        return Err(format!("SearXNG API error {status}: {}", body.chars().take(200).collect::<String>()));
    }
    let data: Value = serde_json::from_str(&body).map_err(|e| format!("SearXNG returned invalid JSON: {e}"))?;
    Ok(parse_searxng(&data, query.read_limit()))
}

fn parse_searxng(data: &Value, num_results: usize) -> Response {
    let mut results = Vec::new();
    for item in data["results"].as_array().into_iter().flatten() {
        let Some(url) = item["url"].as_str().map(str::trim).filter(|u| !u.is_empty()) else { continue };
        if results.iter().any(|h: &Hit| h.url == url) {
            continue;
        }
        let title = item["title"].as_str().map(|t| clean_text(&decode(&strip_tags(t)))).filter(|t| !t.is_empty()).unwrap_or_else(|| url.to_string());
        let snippet = item["content"].as_str().map(|s| clean_text(&decode(&strip_tags(s)))).unwrap_or_default();
        results.push(Hit { title, url: url.to_string(), snippet });
        if results.len() >= num_results {
            break;
        }
    }
    let answers: Vec<String> =
        data["answers"].as_array().into_iter().flatten().filter_map(|a| a.as_str().or_else(|| a["answer"].as_str())).map(|s| clean_text(&decode(&strip_tags(s)))).filter(|s| !s.is_empty()).collect();
    Response { answer: answers.join("\n\n"), results, ..Response::default() }
}

fn ddg_url(settings: &Value) -> Result<String, String> {
    if let Ok(value) = std::env::var("DDG_BASE_URL")
        && !value.trim().is_empty()
    {
        return validate_url(&value, "DDG_BASE_URL");
    }
    if let Some(value) = settings["ddgBaseUrl"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
        return validate_url(value, "ddgBaseUrl");
    }
    Ok(DDG_DEFAULT_URL.to_string())
}

fn ddg(settings: &Value, query: &Query) -> Result<Response, String> {
    let endpoint = ddg_url(settings)?;
    let text = with_domains(query.text, query.domains);
    let mut form = format!("q={}", crate::api::oauth::percent_encode(&text));
    if let Some(df) = query.recency.map(Recency::ddg) {
        form.push_str(&format!("&df={df}"));
    }
    let agent = http_agent(SEARCH_TIMEOUT);
    let response = agent
        .post(&endpoint)
        .header("content-type", "application/x-www-form-urlencoded")
        .header("accept", "text/html,application/xhtml+xml")
        .header("accept-language", "en-US,en;q=0.9")
        .header("user-agent", USER_AGENT)
        .send(form)
        .map_err(|e| format!("DuckDuckGo request failed: {e}"))?;
    let status = response.status().as_u16();
    let body = response.into_body().read_to_string().map_err(|e| format!("DuckDuckGo read failed: {e}"))?;
    if status >= 400 || status == 202 || (300..400).contains(&status) {
        return Err(format!("DuckDuckGo returned status {status} (rate limited or blocked)."));
    }
    parse_ddg_html(&body, query.read_limit())
}

/// Extracts search hits from DuckDuckGo's `/html/` page, detecting bot challenges cleanly.
fn parse_ddg_html(html: &str, num_results: usize) -> Result<Response, String> {
    if html.contains("anomaly-modal") || html.contains("id=\"challenge-form\"") {
        return Err("DuckDuckGo returned a bot-verification challenge; try again later or configure SearXNG (SEARXNG_URL).".into());
    }
    let mut results = Vec::new();
    let mut pos = 0;
    while results.len() < num_results {
        let Some(rel) = html[pos..].find("result__a") else { break };
        let marker = pos + rel;
        let Some(tag_start) = html[..marker].rfind('<') else {
            pos = marker + "result__a".len();
            continue;
        };
        let Some(tag_end_rel) = html[tag_start..].find('>') else { break };
        let open_tag = &html[tag_start..tag_start + tag_end_rel + 1];
        let body_start = tag_start + tag_end_rel + 1;
        let Some(close_rel) = html[body_start..].find("</a>") else { break };
        let raw_title = &html[body_start..body_start + close_rel];
        let after_link = body_start + close_rel + "</a>".len();

        let next_result = html[after_link..].find("result__a").map_or(html.len(), |n| after_link + n);
        let chunk = &html[after_link..next_result];
        let snippet = extract_class_text(chunk, "result__snippet").unwrap_or_default();

        if let Some(href) = extract_attr(open_tag, "href") {
            let url = unwrap_ddg_url(&decode(&href));
            let title = clean_text(&decode(&strip_tags(raw_title)));
            if (url.starts_with("http://") || url.starts_with("https://")) && !results.iter().any(|h: &Hit| h.url == url) {
                results.push(Hit { title: if title.is_empty() { url.clone() } else { title }, url, snippet });
            }
        }
        pos = after_link;
    }
    Ok(Response { results, ..Response::default() })
}

fn extract_class_text(html: &str, class: &str) -> Option<String> {
    let idx = html.find(class)?;
    let start = html[..idx].rfind('<')?;
    let tag_end = html[start..].find('>')? + start + 1;
    let tag_name: String = html[start + 1..].chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
    let close = format!("</{tag_name}>");
    let end = html[tag_end..].find(&close)? + tag_end;
    Some(clean_text(&decode(&strip_tags(&html[tag_end..end]))))
}

fn extract_attr(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let mut from = 0;
    while let Some(found) = lower[from..].find(name) {
        let start = from + found;
        from = start + name.len();
        let before_ok = lower[..start].ends_with(|c: char| c.is_whitespace());
        let after = lower[from..].trim_start();
        if !before_ok || !after.starts_with('=') {
            continue;
        }
        let value = tag[tag.len() - after.len() + 1..].trim_start();
        return Some(match value.chars().next() {
            Some(quote @ ('"' | '\'')) => value[1..].split(quote).next().unwrap_or_default().to_string(),
            _ => value.split(|c: char| c.is_whitespace() || c == '>').next().unwrap_or_default().to_string(),
        });
    }
    None
}

/// Unwraps DuckDuckGo redirect links (`//duckduckgo.com/l/?uddg=https%3A%2F%2F...&rut=...`).
fn unwrap_ddg_url(href: &str) -> String {
    let normalized = if href.starts_with("//") { format!("https:{href}") } else { href.to_string() };
    if let Some(query) = normalized.split_once('?').map(|(_, q)| q) {
        for pair in query.split('&') {
            if let Some(encoded) = pair.strip_prefix("uddg=") {
                let decoded = percent_decode(encoded);
                if decoded.starts_with("http://") || decoded.starts_with("https://") {
                    return decoded;
                }
            }
        }
    }
    normalized
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3])
            && let Ok(byte) = u8::from_str_radix(hex, 16)
        {
            out.push(byte);
            i += 3;
            continue;
        }
        out.push(if bytes[i] == b'+' { b' ' } else { bytes[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn clean_text(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn with_domains(query: &str, domains: &[String]) -> String {
    let (allowed, blocked) = split_domains(domains);
    let mut parts = vec![query.trim().to_string()];
    if !allowed.is_empty() {
        let sites: Vec<String> = allowed.iter().map(|d| format!("site:{d}")).collect();
        parts.push(if sites.len() == 1 { sites[0].clone() } else { format!("({})", sites.join(" OR ")) });
    }
    for domain in blocked {
        parts.push(format!("-site:{domain}"));
    }
    parts.into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" ")
}

fn accepts_domain(url: &str, allowed: &[String], blocked: &[String]) -> bool {
    let Some(host) = super::host(url) else { return false };
    let host = host.trim_end_matches('.');
    let matches = |domain: &String| host == domain || host.strip_suffix(domain).is_some_and(|prefix| prefix.ends_with('.'));
    (allowed.is_empty() || allowed.iter().any(matches)) && !blocked.iter().any(matches)
}

fn split_domains(domains: &[String]) -> (Vec<String>, Vec<String>) {
    let (mut allowed, mut blocked) = (Vec::new(), Vec::new());
    for raw in domains {
        let exclude = raw.trim().starts_with('-');
        let Some(domain) = normalize_domain(raw) else { continue };
        let target = if exclude { &mut blocked } else { &mut allowed };
        if !target.contains(&domain) {
            target.push(domain);
        }
    }
    (allowed, blocked)
}

fn normalize_domain(raw: &str) -> Option<String> {
    let cleaned = raw.trim().trim_start_matches('-').trim();
    let without_scheme = cleaned.split_once("://").map_or(cleaned, |(_, rest)| rest);
    let domain = without_scheme.split(['/', '?', '#']).next().unwrap_or_default().trim_start_matches("*.").trim_end_matches('.').to_lowercase();
    (domain.contains('.') && !domain.is_empty()).then_some(domain)
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Recency {
    Day,
    Week,
    Month,
    Year,
}

impl Recency {
    pub fn parse(value: &str) -> Option<Recency> {
        match value {
            "day" => Some(Recency::Day),
            "week" => Some(Recency::Week),
            "month" => Some(Recency::Month),
            "year" => Some(Recency::Year),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Recency::Day => "day",
            Recency::Week => "week",
            Recency::Month => "month",
            Recency::Year => "year",
        }
    }

    fn ddg(self) -> &'static str {
        match self {
            Recency::Day => "d",
            Recency::Week => "w",
            Recency::Month => "m",
            Recency::Year => "y",
        }
    }
}

pub(crate) fn iso_from_ms(ms: u64) -> String {
    let (day_count, ms_of_day) = (ms / MS_PER_DAY, ms % MS_PER_DAY);
    // Hinnant's civil_from_days.
    let z = day_count as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    let (h, m, s, milli) = (ms_of_day / 3_600_000, ms_of_day / 60_000 % 60, ms_of_day / 1000 % 60, ms_of_day % 1000);
    format!("{year:04}-{month:02}-{day:02}T{h:02}:{m:02}:{s:02}.{milli:03}Z")
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    #[test]
    fn domains_normalize_and_split() {
        assert_eq!(normalize_domain(" -https://Docs.RS/serde "), Some("docs.rs".into()));
        assert_eq!(normalize_domain("example.com/path"), Some("example.com".into()));
        assert_eq!(normalize_domain("localhost"), None);
        let (allowed, blocked) = split_domains(&["a.com".into(), "-b.org".into(), "a.com".into()]);
        assert_eq!(allowed, ["a.com"]);
        assert_eq!(blocked, ["b.org"]);
        assert!(accepts_domain("https://docs.a.com/path", &allowed, &blocked));
        assert!(!accepts_domain("https://nota.com", &allowed, &blocked));
        assert!(!accepts_domain("https://www.b.org/path", &[], &blocked));
        assert_eq!(with_domains("rust", &["docs.rs".into(), "-medium.com".into()]), "rust site:docs.rs -site:medium.com");
    }

    #[test]
    fn url_validation_rejects_relative_values() {
        assert_eq!(validate_url("searx.local/search", "searxngUrl").unwrap_err(), "searxngUrl must be an absolute HTTP(S) URL");
        assert_eq!(validate_url("http://127.0.0.1:8080/", "searxngUrl").unwrap(), "http://127.0.0.1:8080");
    }

    #[test]
    fn searxng_parses_results_and_answers() {
        let data = json!({
            "answers": ["42"],
            "results": [
                {"title": "<b>Rust</b>", "url": "https://rust-lang.org", "content": "Fast &amp; safe"},
                {"title": "Dup", "url": "https://rust-lang.org", "content": "ignored"},
                {"title": "Docs", "url": "https://docs.rs", "content": "Crate docs"}
            ]
        });
        let response = parse_searxng(&data, 5);
        assert_eq!(response.answer, "42");
        let hits: Vec<(&str, &str, &str)> = response.results.iter().map(|h| (h.title.as_str(), h.url.as_str(), h.snippet.as_str())).collect();
        assert_eq!(hits, [("Rust", "https://rust-lang.org", "Fast & safe"), ("Docs", "https://docs.rs", "Crate docs")]);
    }

    #[test]
    fn ddg_parses_results_and_unwraps_redirect_urls() {
        let html = r#"
            <div class="result">
                <a class="result__a" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Frust-lang.org%2F&amp;rut=abc">Rust &amp; Friends</a>
                <a class="result__snippet">Systems <b>programming</b> language.</a>
            </div>
            <div class="result">
                <a class="result__a" href="https://docs.rs">Docs.rs</a>
                <div class="result__snippet">Rust crate documentation.</div>
            </div>
        "#;
        let response = parse_ddg_html(html, 5).unwrap();
        let hits: Vec<(&str, &str, &str)> = response.results.iter().map(|h| (h.title.as_str(), h.url.as_str(), h.snippet.as_str())).collect();
        assert_eq!(hits, [("Rust & Friends", "https://rust-lang.org/", "Systems programming language."), ("Docs.rs", "https://docs.rs", "Rust crate documentation.")]);
    }

    #[test]
    fn ddg_reports_bot_challenge() {
        let html = r#"<form id="challenge-form"><div class="anomaly-modal__mask">Bot check</div></form>"#;
        let error = parse_ddg_html(html, 5).unwrap_err();
        assert!(error.contains("bot-verification challenge"), "{error}");
    }

    #[test]
    fn searxng_fails_clearly_when_unconfigured() {
        if std::env::var("SEARXNG_URL").is_ok() {
            return;
        }
        let config = Config { path: PathBuf::from("/cfg.json"), order: PROVIDERS.to_vec(), settings: json!({}) };
        let query = Query { remaining: &std::sync::atomic::AtomicUsize::new(8), text: "q", num_results: 5, recency: None, domains: &[], category: None };
        let error = search(&config, &json!("searxng"), &query).unwrap_err();
        assert!(error.contains("SEARXNG_URL"), "{error}");
    }

    /// A provider that answers one request with `body`; the receiver gets that request's first line and its form body.
    pub fn provider(body: &str) -> (String, std::sync::mpsc::Receiver<(String, String)>) {
        use std::io::{BufRead, Read, Write};
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", server.local_addr().unwrap());
        let (sent, requests) = std::sync::mpsc::channel();
        let body = body.to_string();
        std::thread::spawn(move || {
            let (mut stream, _) = server.accept().unwrap();
            let mut reader = std::io::BufReader::new(&stream);
            let (mut first, mut header, mut length) = (String::new(), String::new(), 0);
            reader.read_line(&mut first).unwrap();
            while reader.read_line(&mut header).unwrap() > 2 {
                if let Some(value) = header.to_lowercase().strip_prefix("content-length:") {
                    length = value.trim().parse().unwrap();
                }
                header.clear();
            }
            let mut form = vec![0; length];
            reader.read_exact(&mut form).unwrap();
            sent.send((first.trim().to_string(), String::from_utf8(form).unwrap())).unwrap();
            _ = write!(stream, "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
        });
        (base, requests)
    }

    #[test]
    fn searxng_receives_time_domain_and_category_filters() {
        if std::env::var("SEARXNG_URL").is_ok() {
            return;
        }
        let results = json!({"results": [
            {"title": "Elsewhere", "url": "https://example.com/a", "content": ""},
            {"title": "Blocked", "url": "https://old.example.org/b", "content": ""},
            {"title": "One", "url": "https://example.org/1", "content": "first"},
            {"title": "Two", "url": "https://docs.example.org/2", "content": "second"},
            {"title": "Three", "url": "https://example.org/3", "content": "third"},
        ]});
        for (recency, sent_as) in [(Recency::Day, "day"), (Recency::Week, "week"), (Recency::Month, "month"), (Recency::Year, "year")] {
            let (base, requests) = provider(&results.to_string());
            let config = Config { path: PathBuf::from("/cfg.json"), order: PROVIDERS.to_vec(), settings: json!({"searxngUrl": base}) };
            let domains = ["example.org".to_string(), "-old.example.org".to_string()];
            let query = Query { remaining: &std::sync::atomic::AtomicUsize::new(8), text: "pears & plums", num_results: 2, recency: Some(recency), domains: &domains, category: Some("news") };
            let response = search(&config, &json!("searxng"), &query).unwrap();
            let request = requests.recv().unwrap().0;
            let q = "pears%20%26%20plums%20site%3Aexample.org%20-site%3Aold.example.org";
            assert_eq!(request, format!("GET /search?q={q}&format=json&time_range={sent_as}&categories=news HTTP/1.1"));
            // Hits outside the filter do not use up the two asked for.
            assert_eq!(response.results.iter().map(|hit| hit.title.as_str()).collect::<Vec<_>>(), ["One", "Two"]);
        }
    }

    #[test]
    fn ddg_receives_the_time_and_domain_filters() {
        if std::env::var("DDG_BASE_URL").is_ok() {
            return;
        }
        let page = r#"<a class="result__a" href="https://example.com">Elsewhere</a><a class="result__a" href="https://example.org/1">One</a>"#;
        for (recency, sent_as) in [(Recency::Day, "d"), (Recency::Week, "w"), (Recency::Month, "m"), (Recency::Year, "y")] {
            let (base, requests) = provider(page);
            let config = Config { path: PathBuf::from("/cfg.json"), order: PROVIDERS.to_vec(), settings: json!({"ddgBaseUrl": base}) };
            let query = Query { remaining: &std::sync::atomic::AtomicUsize::new(8), text: "pears", num_results: 1, recency: Some(recency), domains: &["example.org".into()], category: None };
            let response = search(&config, &json!("ddg"), &query).unwrap();
            assert_eq!(requests.recv().unwrap().1, format!("q=pears%20site%3Aexample.org&df={sent_as}"));
            assert_eq!(response.results.iter().map(|hit| hit.title.as_str()).collect::<Vec<_>>(), ["One"]);
        }
    }

    #[test]
    fn auto_falls_back_from_failing_searxng_to_ddg() {
        let (ddg_base, _requests) = provider(r#"<a class="result__a" href="https://example.org">Example</a><a class="result__snippet">Fallback hit</a>"#);
        let config = Config { path: PathBuf::from("/cfg.json"), order: PROVIDERS.to_vec(), settings: json!({"searxngUrl": "http://127.0.0.1:1", "ddgBaseUrl": ddg_base}) };
        let query = Query { remaining: &std::sync::atomic::AtomicUsize::new(8), text: "test", num_results: 5, recency: None, domains: &[], category: None };
        let response = search(&config, &Value::Null, &query).unwrap();
        assert_eq!(response.providers, ["ddg"]);
        assert_eq!(response.results.len(), 1);
        assert_eq!(response.results[0].url, "https://example.org");
    }

    #[test]
    fn iso_dates_match_js() {
        assert_eq!(iso_from_ms(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(iso_from_ms(1_709_210_096_789), "2024-02-29T12:34:56.789Z");
    }
}
