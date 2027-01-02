//! "Found in your agents" (T3's `AgentMcpServers`): the MCP servers other agents load from their own config files, so
//! the page can offer to add them to the Agent CLI's `mcp.json`. Read only: no agent's file is ever written. A plain
//! `${NAME}` reference comes along; a value written into the file does not, and the form asks for it again.

use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::Value;

use super::files;
use super::mcp::{self, McpPair, McpSpecView, McpTransport, McpValue};

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct FoundServer {
    /// The agents whose files name this exact server.
    pub agents: Vec<String>,
    pub files: Vec<String>,
    pub name: String,
    /// The one project folder the server applies to, for Claude's per-project servers.
    pub project: Option<String>,
    pub transport: McpTransport,
    pub target: String,
    /// Why the Agent CLI cannot run it, such as SSE.
    pub unsupported: Option<String>,
    pub disabled: bool,
    /// A server of this name is already in the Agent CLI's files.
    pub added: bool,
    /// Variables and headers whose values stayed behind and must be entered again.
    pub values_to_enter: Vec<String>,
    /// Keys of the entry the Agent CLI does not read.
    pub dropped: Vec<String>,
    /// The form's starting values.
    pub draft: McpSpecView,
}

struct Source {
    agent: &'static str,
    path: PathBuf,
    parse: fn(&str) -> Result<Vec<Found>, String>,
}

struct Found {
    name: String,
    project: Option<String>,
    spec: McpSpecView,
    unsupported: Option<String>,
    disabled: bool,
    values_to_enter: Vec<String>,
    dropped: Vec<String>,
}

fn sources(home: &Path, env: &dyn Fn(&str) -> Option<String>) -> Vec<Source> {
    let dir = |variable: &str, fallback: &str| env(variable).map(|value| value.trim().to_string()).filter(|value| !value.is_empty()).map_or_else(|| home.join(fallback), PathBuf::from);
    // Without CLAUDE_CONFIG_DIR, Claude keeps .claude.json in the home folder, not ~/.claude.
    let claude = env("CLAUDE_CONFIG_DIR").filter(|value| !value.trim().is_empty()).map_or_else(|| home.to_path_buf(), |dir| PathBuf::from(dir.trim()));
    vec![
        Source { agent: "Claude", path: claude.join(".claude.json"), parse: parse_claude },
        Source { agent: "Codex", path: dir("CODEX_HOME", ".codex").join("config.toml"), parse: parse_codex },
        Source { agent: "Cursor", path: home.join(".cursor/mcp.json"), parse: parse_mcp_servers },
        Source { agent: "Kiro", path: home.join(".kiro/settings/mcp.json"), parse: parse_mcp_servers },
        Source { agent: "Antigravity", path: home.join(".gemini/antigravity/mcp_config.json"), parse: parse_mcp_servers },
        Source { agent: "fx", path: dir("FX_HOME", ".fx").join("mcp.json"), parse: parse_mcp_servers },
    ]
}

/// The servers, one row per distinct server, and the error of each file that could not be read.
pub fn found(home: &Path, known: &[String], env: &dyn Fn(&str) -> Option<String>) -> (Vec<FoundServer>, Vec<String>) {
    let mut rows: Vec<FoundServer> = Vec::new();
    let mut errors = Vec::new();
    for source in sources(home, env) {
        let text = match std::fs::read_to_string(&source.path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => {
                errors.push(format!("Cannot read {}: {e}", source.path.display()));
                continue;
            }
        };
        let servers = match (source.parse)(&text) {
            Ok(servers) => servers,
            Err(e) => {
                errors.push(format!("{} could not be read: {e}", source.path.display()));
                continue;
            }
        };
        for server in servers {
            let target = mcp::target(&server.spec);
            let file = source.path.display().to_string();
            if let Some(row) = rows.iter_mut().find(|row| row.name == server.name && row.target == target && row.draft == server.spec && row.project == server.project) {
                if !row.agents.iter().any(|agent| agent == source.agent) {
                    row.agents.push(source.agent.to_string());
                }
                if !row.files.contains(&file) {
                    row.files.push(file);
                }
                continue;
            }
            rows.push(FoundServer {
                agents: vec![source.agent.to_string()],
                files: vec![file],
                added: known.contains(&server.name),
                transport: server.spec.transport,
                target,
                name: server.name,
                project: server.project,
                unsupported: server.unsupported,
                disabled: server.disabled,
                values_to_enter: server.values_to_enter,
                dropped: server.dropped,
                draft: server.spec,
            });
        }
    }
    (rows, errors)
}

/// A value that comes along, as the Agent CLI writes it: `${env:NAME}` becomes `${NAME}`.
fn carried(value: &str) -> Option<String> {
    (value.is_empty() || mcp::is_reference(value)).then(|| value.replace("${env:", "${"))
}

fn variables(record: Option<&Value>, to_enter: &mut Vec<String>, label: impl Fn(&str) -> String) -> Vec<McpPair> {
    let mut out = Vec::new();
    for (name, value) in record.and_then(Value::as_object).into_iter().flatten() {
        let Some(value) = value.as_str() else { continue };
        match carried(value) {
            Some(value) => out.push(McpPair { name: name.clone(), value, hidden: false }),
            None => {
                to_enter.push(label(name));
                out.push(McpPair { name: name.clone(), value: String::new(), hidden: true });
            }
        }
    }
    out
}

fn spec(transport: McpTransport) -> McpSpecView {
    McpSpecView {
        transport,
        command: String::new(),
        args: Vec::new(),
        cwd: String::new(),
        env: Vec::new(),
        url: String::new(),
        url_hidden: false,
        headers: Vec::new(),
        enabled: true,
        eager: false,
        extra_keys: Vec::new(),
    }
}

fn strings(value: Option<&Value>) -> Vec<String> {
    value.map(files::strings).unwrap_or_default()
}

/// The `mcpServers` shape Claude, Cursor, Kiro, Antigravity and fx share.
fn json_entry(name: &str, entry: &Value, project: Option<String>) -> Option<Found> {
    const KEYS: [&str; 10] = ["type", "command", "args", "env", "url", "serverUrl", "httpUrl", "headers", "disabled", "enabled"];
    let entry = entry.as_object()?;
    let dropped = entry.keys().filter(|key| !KEYS.contains(&key.as_str())).cloned().collect();
    let disabled = if entry.contains_key("enabled") { entry["enabled"] == false } else { entry.get("disabled") == Some(&Value::Bool(true)) };
    let mut to_enter = Vec::new();
    if let Some(command) = entry.get("command").and_then(Value::as_str) {
        let mut view = spec(McpTransport::Stdio);
        view.command = command.to_string();
        view.args = strings(entry.get("args")).into_iter().map(|value| McpValue { value, hidden: false }).collect();
        view.env = variables(entry.get("env"), &mut to_enter, str::to_string);
        return Some(Found { name: name.to_string(), project, spec: view, unsupported: None, disabled, values_to_enter: to_enter, dropped });
    }
    let url = ["url", "serverUrl", "httpUrl"].iter().find_map(|key| entry.get(*key).and_then(Value::as_str))?;
    // Claude's WebSocket servers are no HTTP ones, and the Agent CLI has no transport for them.
    if entry.get("type").and_then(Value::as_str) == Some("ws") {
        return None;
    }
    let mut view = spec(McpTransport::Http);
    view.url = url.to_string();
    let unsupported = (entry.get("type").and_then(Value::as_str) == Some("sse")).then(|| "Uses SSE, which Agent doesn't support.".to_string());
    if unsupported.is_some() {
        view.transport = McpTransport::Unsupported;
    }
    view.headers = variables(entry.get("headers"), &mut to_enter, |header| format!("{header} header"));
    hide_url(&mut view, &mut to_enter);
    Some(Found { name: name.to_string(), project, spec: view, unsupported, disabled, values_to_enter: to_enter, dropped })
}

/// The URL itself can hold a key; such a URL is entered again.
fn hide_url(view: &mut McpSpecView, to_enter: &mut Vec<String>) {
    (view.url, view.url_hidden) = mcp::masked_url(&view.url);
    if view.url_hidden {
        to_enter.push("URL".to_string());
    }
}

fn json_servers(servers: Option<&Value>, project: Option<&str>) -> Vec<Found> {
    servers.and_then(Value::as_object).into_iter().flatten().filter_map(|(name, entry)| json_entry(name, entry, project.map(String::from))).collect()
}

fn parse_json(text: &str) -> Result<Value, String> {
    serde_json::from_str(&strip_jsonc(text)).map_err(|e| e.to_string())
}

fn parse_mcp_servers(text: &str) -> Result<Vec<Found>, String> {
    Ok(json_servers(parse_json(text)?.get("mcpServers"), None))
}

/// Claude's `.claude.json`: the user's servers, then each project's own.
fn parse_claude(text: &str) -> Result<Vec<Found>, String> {
    let file = parse_json(text)?;
    let mut out = json_servers(file.get("mcpServers"), None);
    for (folder, project) in file.get("projects").and_then(Value::as_object).into_iter().flatten() {
        out.extend(json_servers(project.get("mcpServers"), Some(folder)));
    }
    Ok(out)
}

pub(super) fn codex_names(text: &str) -> Result<std::collections::BTreeSet<String>, String> {
    let file = toml::parse(text).map_err(|_| "Cannot check disabled MCP servers in Codex config.toml.")?;
    Ok(file["mcp_servers"].as_object().into_iter().flatten().filter(|(_, row)| row.is_object()).map(|(key, _)| key.clone()).collect())
}

/// Codex's `[mcp_servers.<name>]` tables.
fn parse_codex(text: &str) -> Result<Vec<Found>, String> {
    const KEYS: [&str; 9] = ["command", "args", "env", "env_vars", "url", "bearer_token_env_var", "http_headers", "env_http_headers", "enabled"];
    let file = toml::parse(text)?;
    let mut out = Vec::new();
    for (name, entry) in file.get("mcp_servers").and_then(Value::as_object).into_iter().flatten() {
        let Some(entry) = entry.as_object() else { continue };
        let dropped = entry.keys().filter(|key| !KEYS.contains(&key.as_str())).cloned().collect();
        let disabled = entry.get("enabled") == Some(&Value::Bool(false));
        let mut to_enter = Vec::new();
        // Names Codex passes through from its own environment; an empty default keeps the server when one is unset.
        let passed: Vec<McpPair> = entry
            .get("env_vars")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|item| item.as_str().or_else(|| item.get("name")?.as_str()))
            .map(|variable| McpPair { name: variable.to_string(), value: format!("${{{variable}:-}}"), hidden: false })
            .collect();
        if let Some(command) = entry.get("command").and_then(Value::as_str) {
            let mut view = spec(McpTransport::Stdio);
            view.command = command.to_string();
            view.args = strings(entry.get("args")).into_iter().map(|value| McpValue { value, hidden: false }).collect();
            view.env = first_by_name(variables(entry.get("env"), &mut to_enter, str::to_string).into_iter().chain(passed).collect(), false);
            out.push(Found { name: name.clone(), project: None, spec: view, unsupported: None, disabled, values_to_enter: to_enter, dropped });
            continue;
        }
        let Some(url) = entry.get("url").and_then(Value::as_str) else { continue };
        let mut view = spec(McpTransport::Http);
        view.url = url.to_string();
        let mut headers = variables(entry.get("http_headers"), &mut to_enter, |header| format!("{header} header"));
        if let Some(bearer) = entry.get("bearer_token_env_var").and_then(Value::as_str) {
            headers.push(McpPair { name: "Authorization".into(), value: format!("Bearer ${{{bearer}}}"), hidden: false });
        }
        for (header, variable) in entry.get("env_http_headers").and_then(Value::as_object).into_iter().flatten() {
            if let Some(variable) = variable.as_str() {
                headers.push(McpPair { name: header.clone(), value: format!("${{{variable}:-}}"), hidden: false });
            }
        }
        view.headers = first_by_name(headers, true);
        hide_url(&mut view, &mut to_enter);
        out.push(Found { name: name.clone(), project: None, spec: view, unsupported: None, disabled, values_to_enter: to_enter, dropped });
    }
    Ok(out)
}

/// One pair per name, the first winning: a value written out beats one passed through.
fn first_by_name(pairs: Vec<McpPair>, ignore_case: bool) -> Vec<McpPair> {
    let mut seen: Vec<String> = Vec::new();
    pairs
        .into_iter()
        .filter(|pair| {
            let key = if ignore_case { pair.name.to_ascii_lowercase() } else { pair.name.clone() };
            if seen.contains(&key) {
                return false;
            }
            seen.push(key);
            true
        })
        .collect()
}

/// JSON with `//` and `/* */` comments and trailing commas, as Cursor and Kiro accept, made plain JSON.
pub fn strip_jsonc(text: &str) -> String {
    let chars: Vec<char> = text.trim_start_matches('\u{feff}').chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    let mut in_string = false;
    while i < chars.len() {
        let c = chars[i];
        if in_string {
            out.push(c);
            if c == '\\' && i + 1 < chars.len() {
                out.push(chars[i + 1]);
                i += 2;
                continue;
            }
            if c == '"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        match (c, chars.get(i + 1)) {
            ('"', _) => {
                in_string = true;
                out.push(c);
                i += 1;
            }
            ('/', Some('/')) => {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
            }
            ('/', Some('*')) => {
                i += 2;
                while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                    i += 1;
                }
                i += 2;
            }
            (',', _) => {
                let next = chars[i + 1..].iter().find(|c| !c.is_whitespace());
                if !matches!(next, Some('}') | Some(']')) {
                    out.push(c);
                }
                i += 1;
            }
            _ => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

/// Enough TOML for Codex's `config.toml`: tables, dotted keys, strings, numbers, booleans, arrays and inline tables.
/// Arrays of tables (`[[x]]`) and dates are skipped; a syntax error fails the file, so nothing is half read.
pub mod toml {
    use serde_json::{Map, Value};

    pub fn parse(text: &str) -> Result<Value, String> {
        let mut parser = Parser { chars: text.trim_start_matches('\u{feff}').chars().collect(), at: 0, line: 1 };
        parser.document()
    }

    struct Parser {
        chars: Vec<char>,
        at: usize,
        line: usize,
    }

    impl Parser {
        fn peek(&self) -> Option<char> {
            self.chars.get(self.at).copied()
        }

        fn bump(&mut self) -> Option<char> {
            let c = self.peek()?;
            self.at += 1;
            if c == '\n' {
                self.line += 1;
            }
            Some(c)
        }

        fn error(&self, what: &str) -> String {
            format!("line {}: {what}", self.line)
        }

        fn spaces(&mut self) {
            while matches!(self.peek(), Some(' ' | '\t')) {
                self.bump();
            }
        }

        /// Spaces, newlines and comments, between array items and between statements.
        fn blank(&mut self) {
            loop {
                match self.peek() {
                    Some(' ' | '\t' | '\r' | '\n') => _ = self.bump(),
                    Some('#') => {
                        while self.peek().is_some_and(|c| c != '\n') {
                            self.bump();
                        }
                    }
                    _ => return,
                }
            }
        }

        fn end_of_line(&mut self) -> Result<(), String> {
            self.spaces();
            if self.peek() == Some('#') {
                while self.peek().is_some_and(|c| c != '\n') {
                    self.bump();
                }
            }
            match self.peek() {
                None | Some('\n') => Ok(()),
                Some('\r') if self.chars.get(self.at + 1) == Some(&'\n') => Ok(()),
                _ => Err(self.error("expected the end of the line")),
            }
        }

        fn document(&mut self) -> Result<Value, String> {
            let mut root = Map::new();
            // None while inside an array of tables, which is skipped.
            let mut table: Option<Vec<String>> = Some(Vec::new());
            loop {
                self.blank();
                let Some(c) = self.peek() else { break };
                if c == '[' {
                    self.bump();
                    let array = self.peek() == Some('[');
                    if array {
                        self.bump();
                    }
                    self.spaces();
                    let path = self.key()?;
                    self.spaces();
                    for _ in 0..if array { 2 } else { 1 } {
                        if self.bump() != Some(']') {
                            return Err(self.error("expected ] after the table name"));
                        }
                    }
                    self.end_of_line()?;
                    table = if array {
                        None
                    } else {
                        table_at(&mut root, &path).ok_or_else(|| self.error("a table name is already a value"))?;
                        Some(path)
                    };
                    continue;
                }
                let key = self.key()?;
                self.spaces();
                if self.bump() != Some('=') {
                    return Err(self.error("expected = after the key"));
                }
                self.spaces();
                let value = self.value()?;
                self.end_of_line()?;
                if let Some(table) = &table {
                    let (last, parents) = key.split_last().expect("a key has a part");
                    let path: Vec<String> = table.iter().chain(parents).cloned().collect();
                    table_at(&mut root, &path).ok_or_else(|| self.error("a dotted key crosses a value"))?.insert(last.clone(), value);
                }
            }
            Ok(Value::Object(root))
        }

        fn key(&mut self) -> Result<Vec<String>, String> {
            let mut parts = Vec::new();
            loop {
                self.spaces();
                let part = match self.peek() {
                    Some('"') => self.basic_string()?,
                    Some('\'') => self.literal_string()?,
                    _ => {
                        let mut part = String::new();
                        while let Some(c) = self.peek().filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-') {
                            part.push(c);
                            self.bump();
                        }
                        if part.is_empty() {
                            return Err(self.error("expected a key"));
                        }
                        part
                    }
                };
                parts.push(part);
                self.spaces();
                if self.peek() != Some('.') {
                    return Ok(parts);
                }
                self.bump();
            }
        }

        fn value(&mut self) -> Result<Value, String> {
            match self.peek() {
                Some('"') if self.chars[self.at..].starts_with(&['"', '"', '"']) => self.multiline('"').map(Value::String),
                Some('\'') if self.chars[self.at..].starts_with(&['\'', '\'', '\'']) => self.multiline('\'').map(Value::String),
                Some('"') => self.basic_string().map(Value::String),
                Some('\'') => self.literal_string().map(Value::String),
                Some('[') => {
                    self.bump();
                    let mut items = Vec::new();
                    loop {
                        self.blank();
                        if self.peek() == Some(']') {
                            self.bump();
                            return Ok(Value::Array(items));
                        }
                        items.push(self.value()?);
                        self.blank();
                        match self.bump() {
                            Some(',') => {}
                            Some(']') => return Ok(Value::Array(items)),
                            _ => return Err(self.error("expected , or ] in an array")),
                        }
                    }
                }
                Some('{') => {
                    self.bump();
                    let mut table = Map::new();
                    self.spaces();
                    if self.peek() == Some('}') {
                        self.bump();
                        return Ok(Value::Object(table));
                    }
                    loop {
                        let key = self.key()?;
                        self.spaces();
                        if self.bump() != Some('=') {
                            return Err(self.error("expected = in an inline table"));
                        }
                        self.spaces();
                        let value = self.value()?;
                        let (last, parents) = key.split_last().expect("a key has a part");
                        table_at(&mut table, parents).ok_or_else(|| self.error("a dotted key crosses a value"))?.insert(last.clone(), value);
                        self.spaces();
                        match self.bump() {
                            Some(',') => self.spaces(),
                            Some('}') => return Ok(Value::Object(table)),
                            _ => return Err(self.error("expected , or } in an inline table")),
                        }
                    }
                }
                Some(_) => {
                    let mut word = String::new();
                    while let Some(c) = self.peek().filter(|c| !matches!(c, ',' | ']' | '}' | '#') && !c.is_whitespace()) {
                        word.push(c);
                        self.bump();
                    }
                    match word.as_str() {
                        "true" => Ok(Value::Bool(true)),
                        "false" => Ok(Value::Bool(false)),
                        "" => Err(self.error("expected a value")),
                        _ => Ok(word.replace('_', "").parse::<i64>().map(Value::from).or_else(|_| word.parse::<f64>().map(Value::from)).unwrap_or(Value::String(word))),
                    }
                }
                None => Err(self.error("expected a value")),
            }
        }

        fn basic_string(&mut self) -> Result<String, String> {
            self.bump();
            let mut out = String::new();
            loop {
                match self.bump() {
                    Some('"') => return Ok(out),
                    Some('\\') => out.push(self.escape()?),
                    Some('\n') | None => return Err(self.error("a string is not closed")),
                    Some(c) => out.push(c),
                }
            }
        }

        fn escape(&mut self) -> Result<char, String> {
            let hex = |parser: &mut Parser, digits: usize| -> Result<char, String> {
                let text: String = (0..digits).filter_map(|_| parser.bump()).collect();
                u32::from_str_radix(&text, 16).ok().and_then(char::from_u32).ok_or_else(|| parser.error("a bad \\u escape"))
            };
            match self.bump() {
                Some('n') => Ok('\n'),
                Some('t') => Ok('\t'),
                Some('r') => Ok('\r'),
                Some('b') => Ok('\u{8}'),
                Some('f') => Ok('\u{c}'),
                Some('e') => Ok('\u{1b}'),
                Some('"') => Ok('"'),
                Some('\\') => Ok('\\'),
                Some('u') => hex(self, 4),
                Some('U') => hex(self, 8),
                _ => Err(self.error("an unknown escape")),
            }
        }

        fn literal_string(&mut self) -> Result<String, String> {
            self.bump();
            let mut out = String::new();
            loop {
                match self.bump() {
                    Some('\'') => return Ok(out),
                    Some('\n') | None => return Err(self.error("a string is not closed")),
                    Some(c) => out.push(c),
                }
            }
        }

        fn multiline(&mut self, quote: char) -> Result<String, String> {
            for _ in 0..3 {
                self.bump();
            }
            // A newline right after the opening quotes is not part of the string.
            if self.peek() == Some('\n') {
                self.bump();
            }
            let mut out = String::new();
            loop {
                if self.chars[self.at..].starts_with(&[quote, quote, quote]) {
                    for _ in 0..3 {
                        self.bump();
                    }
                    return Ok(out);
                }
                match self.bump() {
                    Some('\\') if quote == '"' => {
                        if matches!(self.peek(), Some('\n' | ' ' | '\t' | '\r')) {
                            while matches!(self.peek(), Some('\n' | ' ' | '\t' | '\r')) {
                                self.bump();
                            }
                        } else {
                            out.push(self.escape()?);
                        }
                    }
                    Some(c) => out.push(c),
                    None => return Err(self.error("a string is not closed")),
                }
            }
        }
    }

    /// The table at `path` under `root`, made on the way.
    fn table_at<'a>(root: &'a mut Map<String, Value>, path: &[String]) -> Option<&'a mut Map<String, Value>> {
        let mut table = root;
        for part in path {
            let next = table.entry(part.clone()).or_insert_with(|| Value::Object(Map::new()));
            table = next.as_object_mut()?;
        }
        Some(table)
    }
}

/// What a test checks of one parsed server: its name, its draft, the values to enter and why it is unsupported.
#[cfg(test)]
pub(super) type Parsed = (String, McpSpecView, Vec<String>, Option<String>);

#[cfg(test)]
pub(super) fn parse_for_test(agent: &str, text: &str) -> Result<Vec<Parsed>, String> {
    let parse: fn(&str) -> Result<Vec<Found>, String> = match agent {
        "claude" => parse_claude,
        "codex" => parse_codex,
        _ => parse_mcp_servers,
    };
    Ok(parse(text)?.into_iter().map(|found| (found.name, found.spec, found.values_to_enter, found.unsupported)).collect())
}
