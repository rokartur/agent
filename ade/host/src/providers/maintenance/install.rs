//! Who installed an agent's CLI, and so what updates it: a package manager, the CLI's own updater, or a command that
//! only the user may run. Everything is read from where the program lies; nothing of a project has a say in it.
use crate::providers::{antigravity, probe::Ran};
use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
    time::Duration,
};

pub struct Cli {
    pub id: &'static str,
    pub name: &'static str,
    pub program: &'static str,
    /// Its npm package; empty for a CLI that has none.
    pub package: &'static str,
    /// The providers that run it.
    pub providers: &'static [&'static str],
}

const fn cli(id: &'static str, name: &'static str, program: &'static str, package: &'static str, providers: &'static [&'static str]) -> Cli {
    Cli { id, name, program, package, providers }
}

pub const CLIS: &[Cli] = &[
    cli("codex", "Codex", "codex", "@openai/codex", &["codex", "codex-terminal"]),
    cli("claudeAgent", "Claude Agent ACP bridge", "claude-agent-acp", "@agentclientprotocol/claude-agent-acp", &["claudeAgent"]),
    cli("claude-terminal", "Claude Code", "claude", "@anthropic-ai/claude-code", &["claude-terminal", "claudeAgent"]),
    cli("opencode", "OpenCode", "opencode", "opencode-ai", &["opencode"]),
    cli("antigravity", "Antigravity", "agy", "", &["antigravity"]),
    cli("kiro", "Kiro", "kiro-cli", "", &["kiro"]),
    cli("fx", "fx", "fx", "", &["fx"]),
    cli("muse", "Muse Code", "muse", "", &["muse"]),
    cli("pi", "Pi", "pi", "@earendil-works/pi-coding-agent", &["pi"]),
    cli("cursor-acp", "Cursor", "cursor-agent", "", &["cursor-acp"]),
    cli("gemini", "Gemini CLI", "gemini", "@google/gemini-cli", &["gemini"]),
    cli("copilot", "GitHub Copilot", "copilot", "@github/copilot", &["copilot"]),
    cli("qwen", "Qwen Code", "qwen", "@qwen-code/qwen-code", &["qwen"]),
    cli("auggie", "Auggie CLI", "auggie", "@augmentcode/auggie", &["auggie"]),
    cli("cline", "Cline", "cline", "cline", &["cline"]),
    cli("goose", "goose", "goose", "", &["goose"]),
    cli("vibe", "Mistral Vibe", "vibe-acp", "", &["vibe"]),
];

type Locate<'a> = &'a (dyn Fn(&str) -> Option<PathBuf> + Sync);
type Var<'a> = &'a (dyn Fn(&str) -> Option<String> + Sync);
type Run<'a> = &'a (dyn Fn(&Path, &[&str], &[(String, String)], Duration) -> Result<Ran, String> + Sync);
type Fetch<'a> = &'a (dyn Fn(&str) -> Result<String, String> + Sync);

/// The computer the CLIs are on, as far as their updates need it.
pub struct Machine<'a> {
    pub home: &'a Path,
    /// Where the app keeps its files, the runtimes it installed among them.
    pub root: &'a Path,
    pub locate: Locate<'a>,
    pub var: Var<'a>,
    pub run: Run<'a>,
    pub fetch: Fetch<'a>,
}

/// Where the newest version is read.
#[derive(Debug, PartialEq)]
pub enum Feed {
    Unknown,
    /// `npm view`, which says when a version came out as well.
    Npm(&'static str),
    /// npm's registry without npm.
    Tags(&'static str),
    Brew {
        brew: PathBuf,
        name: String,
        cask: bool,
    },
    Winget {
        winget: PathBuf,
        id: String,
    },
    /// A page whose first line is the version.
    Text(String),
    Codex,
    Muse,
    Antigravity,
}

#[derive(Debug, PartialEq)]
pub struct Update {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    /// Installs exactly this package's version, so a failed update can put the one before it back.
    pub package: Option<&'static str>,
}

#[derive(Debug, PartialEq)]
pub struct Install {
    /// What the page calls it.
    pub source: &'static str,
    pub feed: Feed,
    pub update: Option<Update>,
    /// What the user runs where the app runs nothing; empty when it is not known.
    pub command: String,
    /// The npm package's folder, whose package.json names the version.
    pub package: Option<PathBuf>,
    /// What an update replaces: Windows refuses that while a program in it runs.
    pub replaces: PathBuf,
}

const REGISTRY: &str = "--registry=https://registry.npmjs.org/";
const LOOK: Duration = Duration::from_secs(20);

fn slashed(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/").trim_start_matches("//?/").to_lowercase()
}

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|arg| arg.to_string()).collect()
}

/// A name taken from a path and handed to a package manager is never read as an option.
fn plain(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('-') && name.len() < 128 && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_' | b'@' | b'+'))
}

/// The program as the user's `PATH` has it, and where it leads.
struct Found<'a> {
    cli: &'a Cli,
    path: &'a Path,
    real: PathBuf,
    /// Both as lower case text with `/`, whatever the system.
    at: [String; 2],
}

impl Found<'_> {
    fn within(&self, folder: &str) -> bool {
        self.at.iter().any(|at| at.contains(folder))
    }

    fn manual(&self, source: &'static str, command: String) -> Install {
        let feed = if self.cli.package.is_empty() { Feed::Unknown } else { Feed::Tags(self.cli.package) };
        Install { source, feed, update: None, command, package: self.package(), replaces: self.real.clone() }
    }

    fn updated(&self, source: &'static str, feed: Feed, program: PathBuf, args: Vec<String>, env: Vec<(String, String)>) -> Install {
        let command = std::iter::once(self.cli.program.to_string()).chain(args.iter().cloned()).collect::<Vec<_>>().join(" ");
        Install { source, feed, update: Some(Update { program, args, env, package: None }), command, package: None, replaces: self.real.clone() }
    }

    /// The folder of its npm package, when the program lies in it.
    fn package(&self) -> Option<PathBuf> {
        let own = Path::new("node_modules").join(self.cli.package);
        let inside = (!self.cli.package.is_empty()).then(|| self.real.ancestors().find(|folder| folder.ends_with(&own)).map(Path::to_path_buf)).flatten();
        // npm on Windows puts `codex.cmd` beside the `node_modules` it starts.
        let beside = self.path.parent().map(|folder| folder.join(&own)).filter(|_| cfg!(windows) && !self.cli.package.is_empty());
        inside.or(beside).filter(|folder| folder.join("package.json").is_file())
    }

    /// Whether the program is a small script that starts the CLI's npm package, as pnpm and Yarn write them.
    fn starts_package(&self) -> bool {
        let text = std::fs::metadata(&self.real).ok().filter(|meta| meta.len() < 65536).and_then(|_| std::fs::read_to_string(&self.real).ok()).unwrap_or_default();
        !self.cli.package.is_empty() && (self.package().is_some() || text.replace('\\', "/").contains(&format!("node_modules/{}/", self.cli.package)))
    }
}

pub fn recognise(cli: &Cli, path: &Path, machine: &Machine) -> Install {
    let real = ade_core::workspace::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let found = Found { cli, path, at: [slashed(path), slashed(&real)], real };
    managed(&found, machine)
        .or_else(|| system(&found, machine))
        .or_else(|| own(&found, machine))
        .or_else(|| javascript(&found, machine))
        .or_else(|| homebrew(&found, machine))
        .unwrap_or_else(|| rest(&found))
}

/// A runtime this app installed in its own folder.
fn managed(found: &Found, machine: &Machine) -> Option<Install> {
    let root = ade_core::workspace::canonicalize(machine.root).ok()?;
    let inside = found.real.starts_with(&root) && found.cli.id == "antigravity";
    inside.then(|| Install { source: "Agent", feed: Feed::Antigravity, update: None, command: String::new(), package: None, replaces: found.real.clone() })
}

/// The package managers of the system, which know the program by a name of their own.
fn system(found: &Found, machine: &Machine) -> Option<Install> {
    if let Some(install) = winget(found, machine) {
        return Some(install);
    }
    if found.within("/scoop/shims/") || found.within("/scoop/apps/") {
        return Some(found.manual("Scoop", format!("scoop update {}", scoop_name(found))));
    }
    if found.within("/chocolatey/") {
        return Some(found.manual("Chocolatey", if found.cli.program == "claude" { "choco upgrade claude-code".into() } else { String::new() }));
    }
    let node = found.package().is_some() && (found.within("/mise/installs/node/") || found.within("/mise/installs/bun/"));
    if (found.within("/mise/shims/") || found.within("/mise/installs/")) && !node {
        return Some(found.manual("mise", format!("mise upgrade {}", mise_tool(found))).trimmed());
    }
    if found.at.iter().any(|at| at.starts_with("/nix/store/")) {
        return Some(found.manual("Nix", String::new()));
    }
    macports(found, machine)
}

impl Install {
    fn trimmed(mut self) -> Self {
        self.command.truncate(self.command.trim_end().len());
        self
    }
}

fn scoop_name(found: &Found) -> String {
    let app = found.at.iter().find_map(|at| at.split_once("/scoop/apps/")).and_then(|(_, rest)| rest.split('/').next()).filter(|name| plain(name));
    app.unwrap_or(found.cli.program).to_string()
}

fn mise_tool(found: &Found) -> String {
    let tool = found.at.iter().find_map(|at| at.split_once("/mise/installs/")).and_then(|(_, rest)| rest.split('/').next()).filter(|name| plain(name) && !name.contains("npm-"));
    tool.unwrap_or_default().to_string()
}

/// `…\WinGet\Packages\Anthropic.ClaudeCode_Microsoft.Winget.Source_8wekyb3d8bbwe\claude.exe`.
fn winget(found: &Found, machine: &Machine) -> Option<Install> {
    let real = found.real.to_string_lossy().replace('\\', "/");
    let parts: Vec<&str> = real.split('/').collect();
    let at = parts.windows(2).position(|pair| pair[0].eq_ignore_ascii_case("winget") && pair[1].eq_ignore_ascii_case("packages"))?;
    let id = parts.get(at + 2)?.split('_').next().filter(|id| plain(id))?.to_string();
    let program = (machine.locate)("winget")?;
    let feed = Feed::Winget { winget: program.clone(), id: id.clone() };
    let command = format!("winget upgrade --id {id} --exact");
    // One installed for every account needs an administrator, whom only the user can ask.
    let update = found.at[1].contains("/appdata/local/").then(|| Update {
        program,
        args: args(&["upgrade", "--id", &id, "--exact", "--silent", "--accept-source-agreements", "--accept-package-agreements", "--disable-interactivity"]),
        env: Vec::new(),
        package: None,
    });
    Some(Install { source: "winget", feed, update, command, package: None, replaces: found.real.clone() })
}

fn macports(found: &Found, machine: &Machine) -> Option<Install> {
    if !found.at.iter().any(|at| at.starts_with("/opt/local/")) || found.package().is_some() {
        return None;
    }
    let owner = (machine.run)(Path::new("/opt/local/bin/port"), &["-q", "provides", &found.path.to_string_lossy()], &[], LOOK).ok()?;
    let name = owner.stdout.trim().rsplit(':').next().map(str::trim).filter(|name| owner.ok() && plain(name)).unwrap_or_default().to_string();
    Some(found.manual("MacPorts", if name.is_empty() { String::new() } else { format!("sudo port upgrade {name}") }))
}

const OWN: &str = "own installer";

/// A CLI that lies where its own installer puts it, and can update itself there.
fn own(found: &Found, machine: &Machine) -> Option<Install> {
    let run = |feed: Feed, list: &[&str], env: Vec<(String, String)>| Some(found.updated(OWN, feed, found.path.to_path_buf(), args(list), env));
    match found.cli.program {
        "claude" if found.within("/.local/share/claude/") || found.within("/claude/versions/") || found.at.iter().any(|at| at.ends_with("/.local/bin/claude.exe")) => {
            run(Feed::Text(format!("https://downloads.claude.ai/claude-code-releases/{}", claude_channel(machine))), &["update"], Vec::new())
        }
        "codex" if found.at[1].contains("/packages/standalone/") => {
            let real = found.real.to_string_lossy();
            let home = &real[..real.replace('\\', "/").find("/packages/standalone/")?];
            run(Feed::Codex, &["update"], vec![("CODEX_HOME".into(), home.into())])
        }
        "opencode" if found.within("/.opencode/bin/") => run(Feed::Tags(found.cli.package), &["upgrade", "--method", "curl"], Vec::new()),
        "muse" if launcher(&found.real) => {
            let env = [("MUSE_NO_AUTO_UPDATE", "0"), ("MUSE_SYNC_UPDATE", "1"), ("MUSE_UPDATE_INTERVAL_SECONDS", "0")];
            let mut install = run(Feed::Muse, &["--version"], env.map(|(name, value)| (name.to_string(), value.to_string())).to_vec())?;
            install.command = "MUSE_SYNC_UPDATE=1 muse --version".into();
            Some(install)
        }
        _ => None,
    }
}

/// Muse Code's launcher has no command that updates: with its own variables set, any start does it first.
fn launcher(path: &Path) -> bool {
    let small = std::fs::metadata(path).is_ok_and(|meta| meta.len() <= 128 * 1024);
    small && std::fs::read_to_string(path).is_ok_and(|text| text.contains("muse-code/launcher-") && text.contains("MUSE_SYNC_UPDATE"))
}

fn claude_channel(machine: &Machine) -> &'static str {
    let folder = (machine.var)("CLAUDE_CONFIG_DIR").map_or_else(|| machine.home.join(".claude"), PathBuf::from);
    let settings = std::fs::read(folder.join("settings.json")).ok().and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok()).unwrap_or_default();
    if settings["autoUpdatesChannel"] == "stable" { "stable" } else { "latest" }
}

/// An npm package that a JavaScript package manager installed for the whole computer.
fn javascript(found: &Found, machine: &Machine) -> Option<Install> {
    let package = found.cli.package;
    if package.is_empty() {
        return None;
    }
    let pinned = |source: &'static str, name: &str, beside: Option<PathBuf>, list: Vec<String>, env: Vec<(String, String)>, command: String| {
        let program = beside.filter(|program| program.is_file()).or_else(|| (machine.locate)(name));
        let folder = found.package();
        let replaces = folder.clone().unwrap_or_else(|| found.real.clone());
        let feed = if source == "npm" { Feed::Npm(package) } else { Feed::Tags(package) };
        Install { source, feed, update: program.map(|program| Update { program, args: list, env, package: Some(package) }), command, package: folder, replaces }
    };
    if found.within("/.volta/bin/") || found.within("/volta/bin/") {
        return Some(pinned("Volta", "volta", None, args(&["install"]), Vec::new(), format!("volta install {package}")));
    }
    if found.within("/.bun/bin/") || found.within("/.bun/install/global/") {
        let up = if found.at[0].contains("/.bun/bin/") { found.path } else { &found.real };
        let home = up.ancestors().find(|folder| folder.file_name() == Some(".bun".as_ref()))?;
        let own = home.join("bin").join(if cfg!(windows) { "bun.exe" } else { "bun" });
        return Some(pinned("bun", "bun", Some(own), args(&["add", "--global"]), vec![("BUN_INSTALL".into(), home.to_string_lossy().into_owned())], format!("bun add --global {package}")));
    }
    if found.within("/pnpm/") && found.starts_package() {
        let pnpm = (machine.locate)("pnpm");
        let version = pnpm.as_deref().and_then(|pnpm| (machine.run)(pnpm, &["--version"], &[], LOOK).ok()).and_then(|ran| numbers(ran.stdout.trim()));
        let mut list = args(&["add", "--global"]);
        // pnpm 10 runs no install script without this, and a version before 10.4 refuses the flag.
        if version.is_some_and(|version| version.as_slice() >= &[10, 4][..]) {
            list.push(format!("--allow-build={package}"));
        }
        return Some(pinned("pnpm", "pnpm", None, list, Vec::new(), format!("pnpm add --global {package}")));
    }
    if (found.within("/yarn/global/") || found.within("/.yarn/bin/") || found.within("/yarn/bin/")) && found.starts_package() {
        return Some(pinned("Yarn", "yarn", None, args(&["global", "add"]), Vec::new(), format!("yarn global add {package}")));
    }
    let folder = found.package()?;
    let modules = folder.ancestors().nth(Path::new(package).components().count())?;
    // A `node_modules` without npm's `lib` above it belongs to a project.
    let prefix = modules.parent().filter(|up| cfg!(windows) || up.ends_with("lib")).map(|up| if cfg!(windows) { up } else { up.parent().unwrap_or(up) })?;
    if keg(&found.real).is_some_and(|(_, name, _)| !name.starts_with("node")) {
        return None;
    }
    let scripts = if found.cli.id == "pi" { "--ignore-scripts".to_string() } else { format!("--allow-scripts={package}") };
    let mut list = args(&["install", "--global", "--prefix", &prefix.to_string_lossy(), "--no-audit", "--no-fund", REGISTRY]);
    list.push(scripts);
    let beside = if cfg!(windows) { prefix.join("npm.cmd") } else { prefix.join("bin/npm") };
    Some(pinned("npm", "npm", Some(beside), list, Vec::new(), format!("npm install --global {package}")))
}

/// `<prefix>/Cellar/<formula>/…` or `<prefix>/Caskroom/<cask>/…`: the prefix, the name, and whether it is a cask.
fn keg(real: &Path) -> Option<(PathBuf, String, bool)> {
    let mut up = real.ancestors();
    let mut below = real;
    let folder = up.find(|folder| {
        let hit = folder.ends_with("Cellar") || folder.ends_with("Caskroom");
        if !hit {
            below = folder;
        }
        hit
    })?;
    let name = below.file_name()?.to_str().filter(|name| plain(name))?.to_string();
    Some((folder.parent()?.to_path_buf(), name, folder.ends_with("Caskroom")))
}

fn homebrew(found: &Found, machine: &Machine) -> Option<Install> {
    let (prefix, name, cask) = keg(&found.real)?;
    let kind: &[&str] = if cask { &["--cask"] } else { &[] };
    let list = [&["upgrade"], kind, &[name.as_str()]].concat();
    let command = format!("brew {}", list.join(" "));
    let brew = Some(prefix.join("bin/brew")).filter(|brew| brew.is_file()).or_else(|| (machine.locate)("brew"));
    let feed = brew.clone().map_or(Feed::Unknown, |brew| Feed::Brew { brew, name: name.clone(), cask });
    let update = brew.map(|program| Update { program, args: args(&list), env: brew_env(), package: None });
    Some(Install { source: "Homebrew", feed, update, command, package: None, replaces: found.real.clone() })
}

/// The check has just refreshed Homebrew's list; a second refresh could offer another version than the one confirmed.
fn brew_env() -> Vec<(String, String)> {
    ["HOMEBREW_NO_AUTO_UPDATE", "HOMEBREW_NO_ENV_HINTS"].map(|name| (name.to_string(), "1".to_string())).to_vec()
}

/// A program that no manager claims. Three CLIs can update themselves wherever they lie.
fn rest(found: &Found) -> Install {
    let run = |feed: Feed, list: &[&str]| found.updated(OWN, feed, found.path.to_path_buf(), args(list), Vec::new());
    // One in a `node_modules` not recognised above belongs to a project or another package.
    let loose = !found.within("/node_modules/");
    let packaged = cfg!(target_os = "linux") && (found.at[1].starts_with("/usr/bin/") || found.at[1].starts_with("/usr/lib/"));
    match found.cli.program {
        _ if packaged => found.manual("system packages", String::new()),
        "copilot" if loose => run(Feed::Tags(found.cli.package), &["--no-auto-update", "update"]),
        "pi" if loose && !found.real.parent().is_some_and(|folder| folder.join("export-html").is_dir()) => run(Feed::Tags(found.cli.package), &["update", "--self"]),
        "fx" if loose && !old_darwin() => run(Feed::Text("https://releases.fx.sh/latest.txt".into()), &["upgrade"]),
        "agy" => Install { feed: Feed::Antigravity, ..found.manual(OWN, "agy update".into()) },
        "kiro-cli" => found.manual(OWN, "kiro-cli update".into()),
        "cursor-agent" => found.manual(OWN, "cursor-agent update".into()),
        "goose" => found.manual(OWN, "goose update".into()),
        "vibe-acp" if found.within("/uv/tools/") => found.manual("uv", "uv tool upgrade mistral-vibe".into()),
        _ => found.manual("unknown", String::new()),
    }
}

/// fx after 0.0.13 needs macOS 15, Darwin 24, and its own updater does not look.
fn old_darwin() -> bool {
    cfg!(target_os = "macos") && sysinfo::System::kernel_version().and_then(|version| version.split('.').next()?.parse::<u32>().ok()).is_some_and(|major| major < 24)
}

/// The numbers of a release, for comparing; none for a prerelease or for text that is no version, so what passes can
/// stand in a command. Muse Code writes `1.2.3-R4.1`.
pub fn numbers(text: &str) -> Option<Vec<u64>> {
    let known = text.len() < 48 && text.contains('.') && text.starts_with(|first: char| first.is_ascii_digit()) && text.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | 'R'));
    let mut numbers = known.then(|| text.split(['.', '-', 'R']).filter(|part| !part.is_empty()).map(str::parse).collect::<Result<Vec<u64>, _>>().ok()).flatten()?;
    while numbers.last() == Some(&0) {
        numbers.pop();
    }
    Some(numbers)
}

/// The newest version and when it came out, in milliseconds, where the source says.
#[derive(Debug, PartialEq)]
pub struct Released {
    pub version: String,
    pub at: Option<u64>,
}

/// Homebrew lets one update of its list run at a time.
static BREW: Mutex<()> = Mutex::new(());

/// The newest version `feed` offers. None when it is not known where to ask.
pub fn newest(feed: &Feed, machine: &Machine) -> Result<Option<Released>, String> {
    let version = match feed {
        Feed::Unknown => return Ok(None),
        Feed::Npm(package) => return npm_release(package, machine).map(Some),
        Feed::Tags(package) => {
            let tags = json((machine.fetch)(&format!("https://registry.npmjs.org/-/package/{}/dist-tags", package.replace('/', "%2f")))?)?;
            tags["latest"].as_str().map(str::to_string)
        }
        Feed::Text(url) => (machine.fetch)(url)?.lines().next().map(|line| line.trim().trim_start_matches('v').to_string()),
        Feed::Codex => json((machine.fetch)("https://releases.openai.com/codex/channels/latest")?)?["tag_name"].as_str().map(|tag| tag.trim_start_matches("rust-v").to_string()),
        Feed::Muse => json((machine.fetch)("https://api.meta.ai/muse-code/channels/muse-stable")?)?["version"].as_str().map(str::to_string),
        Feed::Antigravity => json((machine.fetch)(&antigravity::feed()?)?)?["version"].as_str().map(str::to_string),
        Feed::Brew { brew, name, cask } => brew_release(brew, name, *cask, machine)?,
        Feed::Winget { winget, id } => winget_release(winget, id, machine)?,
    };
    match version {
        Some(version) if numbers(&version).is_some() => Ok(Some(Released { version, at: None })),
        _ => Err("The newest version could not be read.".into()),
    }
}

fn json(text: String) -> Result<Value, String> {
    serde_json::from_str(&text).map_err(|_| "The newest version could not be read.".into())
}

fn asked(ran: Ran, name: &str) -> Result<String, String> {
    if ran.ok() { Ok(ran.stdout) } else { Err(format!("{name}: {}", ran.said())) }
}

fn npm_release(package: &str, machine: &Machine) -> Result<Released, String> {
    let npm = (machine.locate)("npm").ok_or("npm is not installed.")?;
    let release = json(asked((machine.run)(&npm, &["view", package, "version", "time", "--json", REGISTRY], &[], LOOK)?, "npm")?)?;
    let version = release["version"].as_str().filter(|version| numbers(version).is_some()).ok_or("npm did not report a release.")?;
    Ok(Released { version: version.to_string(), at: release["time"][version].as_str().and_then(crate::usage::rfc3339_ms) })
}

fn brew_release(brew: &Path, name: &str, cask: bool, machine: &Machine) -> Result<Option<String>, String> {
    let _one = BREW.lock().unwrap();
    // `brew info` reads the list on this computer. A refresh that fails leaves the one from before.
    if (machine.var)("HOMEBREW_NO_AUTO_UPDATE").is_none() {
        let _ = (machine.run)(brew, &["update", "--auto-update"], &[], Duration::from_secs(60));
    }
    let info = json(asked((machine.run)(brew, &["info", "--json=v2", if cask { "--cask" } else { "--formula" }, name], &brew_env(), LOOK)?, "brew")?)?;
    let version = if cask { &info["casks"][0]["version"] } else { &info["formulae"][0]["versions"]["stable"] };
    // A cask may add its build after a comma, and one named `latest` has no version to compare.
    Ok(version.as_str().and_then(|version| version.split(',').next()).map(str::to_string))
}

/// `winget show --versions` lists them under a line of dashes, newest first, whatever the system's language.
fn winget_release(winget: &Path, id: &str, machine: &Machine) -> Result<Option<String>, String> {
    let list = ["show", "--id", id, "--exact", "--versions", "--accept-source-agreements", "--disable-interactivity"];
    let shown = asked((machine.run)(winget, &list, &[], LOOK)?, "winget")?;
    Ok(shown.lines().map(str::trim).skip_while(|line| !line.starts_with("---")).nth(1).map(str::to_string))
}
