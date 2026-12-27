//! What the process was started with, read once at start. Tests build their own, so none of them reads the real
//! environment, home, settings or policy.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde_json::Value;

/// The variables the module reads besides the `AGENT_` and `OTEL_` ones: the rest of the environment is not kept.
/// The last three say where an agent CLI keeps its state, for `triage` when that agent fails to start.
const KEPT: &[&str] = &["DO_NOT_TRACK", "T3CODE_TELEMETRY_ENABLED", "PATH", "PATHEXT", "USER", "LOGNAME", "USERNAME", "COMPUTERNAME", "HOSTNAME", "CLAUDE_CONFIG_DIR", "CODEX_HOME", "GEMINI_HOME"];
const KEPT_PREFIXES: &[&str] = &["AGENT_", "OTEL_", "T3CODE_OTLP_"];

#[derive(Clone, Debug, Default)]
pub struct Env {
    /// The app's store root, `~/.agents/app`.
    pub root: PathBuf,
    pub home: PathBuf,
    pub vars: BTreeMap<String, String>,
    pub version: String,
    pub pid: u32,
    /// The machine's name, looked up on first use: only a report's scrubbing needs it.
    pub host: OnceLock<String>,
}

impl Env {
    pub fn from_process(root: &Path) -> Env {
        let kept = |name: &str| KEPT.contains(&name) || super::telemetry::CI_VARIABLES.contains(&name) || KEPT_PREFIXES.iter().any(|prefix| name.starts_with(prefix));
        let vars = std::env::vars_os().filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?))).filter(|(name, _)| kept(name)).collect();
        Env { root: root.to_path_buf(), home: std::env::home_dir().unwrap_or_default(), vars, version: env!("CARGO_PKG_VERSION").to_string(), pid: std::process::id(), host: OnceLock::new() }
    }

    /// A variable's value without the space around it; None when it is unset or empty.
    pub fn var(&self, name: &str) -> Option<&str> {
        self.vars.get(name).map(|value| value.trim()).filter(|value| !value.is_empty())
    }

    /// Whether a variable switches something on (`Some(true)`), off (`Some(false)`), or says neither.
    pub fn flag(&self, name: &str) -> Option<bool> {
        match self.var(name)?.to_ascii_lowercase().as_str() {
            "1" | "true" | "yes" | "on" | "y" => Some(true),
            "0" | "false" | "no" | "off" | "n" => Some(false),
            _ => None,
        }
    }

    pub fn user(&self) -> Option<String> {
        ["USER", "LOGNAME", "USERNAME"].iter().find_map(|name| self.var(name)).map(str::to_string).or_else(|| self.home.file_name().map(|name| name.to_string_lossy().into_owned()))
    }

    pub fn host(&self) -> &str {
        self.host.get_or_init(|| {
            if let Some(name) = self.var("COMPUTERNAME").or_else(|| self.var("HOSTNAME")) {
                return name.to_string();
            }
            if let Some(name) = std::fs::read_to_string("/etc/hostname").ok().map(|name| name.trim().to_string()).filter(|name| !name.is_empty()) {
                return name;
            }
            if !cfg!(unix) {
                return String::new();
            }
            let output = std::process::Command::new("hostname").stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output();
            output.ok().filter(|output| output.status.success()).map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string()).unwrap_or_default()
        })
    }

    /// The program named `name` on `PATH`, as the shell would find it.
    pub fn program(&self, name: &str) -> Option<PathBuf> {
        let extensions: Vec<String> = if cfg!(windows) { self.var("PATHEXT").unwrap_or(".COM;.EXE;.BAT;.CMD").split(';').map(str::to_string).collect() } else { vec![String::new()] };
        std::env::split_paths(self.var("PATH")?)
            .filter(|dir| dir.is_absolute())
            .flat_map(|dir| extensions.iter().map(move |extension| dir.join(format!("{name}{extension}"))))
            .find(|path| path.is_file())
    }
}

/// The two settings layers the module reads: `settings.json` as written and the settings `policy.json` locks.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layers {
    pub user: Value,
    pub policy: Value,
    /// Who set the policy.
    pub owner: String,
}

impl Layers {
    pub fn of(store: &ade_core::store::Store) -> Layers {
        let layers = store.layers("");
        Layers { user: layers.user, policy: layers.policy, owner: store.policy.owner() }
    }

    /// The layers as the files hold them, for a command that runs without the window. A file that cannot be read is
    /// an error: a policy the command cannot read must not read as no policy.
    pub fn from_files(root: &Path, policy: &Path) -> Result<Layers, String> {
        let user = ade_core::store::read_json::<Value>(&root.join("settings.json"))?.unwrap_or_default();
        let policy = ade_core::policy::read(policy)?;
        Ok(Layers { user, owner: policy.owner(), policy: policy.settings })
    }
}

#[cfg(test)]
pub mod test_support {
    use super::*;

    /// An environment over a temporary root with exactly `vars`: nothing of the machine's own leaks in.
    pub fn env(root: &Path, vars: &[(&str, &str)]) -> Env {
        Env {
            root: root.to_path_buf(),
            home: PathBuf::from("/Users/fake-user"),
            vars: vars.iter().map(|(name, value)| (name.to_string(), value.to_string())).collect(),
            version: "9.9.9".into(),
            pid: std::process::id(),
            host: OnceLock::from("fake-host".to_string()),
        }
    }

    /// A new folder under the system's temporary one, named for the test. Every call makes its own, so tests that run
    /// side by side never share one, even when a helper asks for the same name in each of them.
    pub fn scratch(name: &str) -> PathBuf {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let call = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("ade-t3-6517-diag-{name}-{}-{call}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::*;

    #[test]
    fn a_variable_is_trimmed_and_a_flag_reads_the_usual_words() {
        let root = scratch("env");
        let env = env(&root, &[("A", " yes "), ("B", "0"), ("C", "maybe"), ("D", "  ")]);
        assert_eq!(env.var("A"), Some("yes"));
        assert_eq!(env.var("D"), None);
        assert_eq!((env.flag("A"), env.flag("B"), env.flag("C"), env.flag("D"), env.flag("E")), (Some(true), Some(false), None, None, None));
        assert_eq!(env.user().as_deref(), Some("fake-user"));
        assert_eq!(env.host(), "fake-host");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_program_is_found_only_in_an_absolute_folder_of_path() {
        let root = scratch("env-path");
        let tool = root.join(if cfg!(windows) { "fake-tool.EXE" } else { "fake-tool" });
        std::fs::write(&tool, "").unwrap();
        let path = std::env::join_paths([std::path::PathBuf::from("relative"), root.clone()]).unwrap().into_string().unwrap();
        let env = env(&root, &[("PATH", &path)]);
        assert_eq!(env.program("fake-tool"), Some(tool));
        assert_eq!(env.program("missing-tool"), None);
        let _ = std::fs::remove_dir_all(&root);
    }
}
