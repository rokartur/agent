//! What the welcome page and the host exchange. `onboarding_bindings_match_the_rust_types` also writes these types to
//! `ade/web/src/onboarding-bindings.ts`, so the phone page reads the same shapes.

use serde::{Deserialize, Serialize};

/// What `/` shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    /// The welcome page: nothing is set up yet.
    Wizard,
    /// The workspace.
    App,
}

/// What `/` shows and what the welcome page keeps between launches.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct OnboardingState {
    pub decision: Decision,
    /// When the user finished the welcome page, ISO-8601; null until then.
    pub completed_at: Option<String>,
    /// The user dismissed the GitHub star prompt in some window.
    pub star_dismissed: bool,
    /// The found projects the user picked to import; null until they pick.
    pub selection: Option<ImportSelection>,
}

/// The projects picked to import: `keys` among the `known_keys` the user has seen, or none when they opted out.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ImportSelection {
    pub known_keys: Vec<String>,
    pub keys: Vec<String>,
    pub opted_out: bool,
}

/// The projects found in the agents' session history.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct ProjectScan {
    pub candidates: Vec<ProjectCandidate>,
    /// A budget ran out: some session files were not looked at, so some projects or conversations may be missing.
    pub truncated: bool,
}

/// A folder the user worked in with an agent.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct ProjectCandidate {
    pub path: String,
    pub title: String,
    /// The repository, when the folder is a Git checkout.
    pub git: Option<ProjectGit>,
    pub thread_count: u32,
    /// The newest session's last change, in milliseconds since the Unix epoch.
    pub last_active_at: u64,
    /// The agents whose history names it: `claudeAgent`, `codex`, `pi`.
    pub sources: Vec<String>,
    /// Agent already has the folder as a project.
    pub added: bool,
}

/// A checkout's origin.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct ProjectGit {
    /// The key two checkouts of one repository share, such as `github.com/owner/name`.
    pub remote_key: Option<String>,
    /// The repository's path on its host, such as `owner/name`.
    pub repository: Option<String>,
}

/// What importing one project did.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct ImportOutcome {
    /// The project's path, as Agent keeps it.
    pub project: String,
    /// The project was not in Agent before.
    pub added: bool,
    pub imported: u32,
    /// Conversations that could not be imported: unreadable, too large, beyond the batch's budget, or not one the
    /// importer can show.
    pub skipped: u32,
    /// Conversations Agent already had.
    pub already: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum InstallPhase {
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

/// An install the welcome page started.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct InstallState {
    /// The provider's id.
    pub id: String,
    pub phase: InstallPhase,
    /// The line it runs, the one Settings → Providers shows.
    pub command: String,
    /// The installer's newest output lines, colour codes removed and secrets masked.
    pub output: Vec<String>,
    pub exit_code: Option<i32>,
    /// When it did not succeed: what happened, what was kept and how to go on.
    pub message: String,
    pub started_at: u64,
    pub ended_at: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum AuthPhase {
    /// The agent's CLI is starting the sign-in.
    Starting,
    /// It waits for the user: a page to open, a code or a key.
    Waiting,
    /// It checks the sign-in.
    Verifying,
    Succeeded,
    Failed,
    Cancelled,
}

/// A way to sign in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct AuthMethod {
    pub id: String,
    pub name: String,
}

/// A field the user fills in to sign in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct CredentialField {
    pub name: String,
    pub label: String,
    pub secret: bool,
}

/// What the sign-in waits for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AuthInteraction {
    /// A sign-in page. Rust opens it only when the user asks (`onboarding_auth_open`).
    Browser {
        url: String,
        host: String,
        /// The page shows a code to paste back here when it is done.
        accepts_code: bool,
        /// The code to enter on the page; empty when it asks for none.
        user_code: String,
        /// The user opened it.
        opened: bool,
    },
    Credentials {
        fields: Vec<CredentialField>,
    },
    /// The computer has no keychain: whether the login may go in a plain file.
    PlainFile,
}

/// A sign-in the welcome page started with the agent's own CLI.
#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct AuthFlow {
    pub id: String,
    /// The provider's id: `claudeAgent`, `codex`, `antigravity` or `copilot`.
    pub provider: String,
    pub method: String,
    /// Every way this provider signs in here.
    pub methods: Vec<AuthMethod>,
    pub phase: AuthPhase,
    pub interaction: Option<AuthInteraction>,
    /// When it failed: what happened and how to go on.
    pub message: String,
}

/// What the user gives a waiting sign-in. It never reaches a log.
#[derive(Clone, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AuthInput {
    /// The code the sign-in page showed.
    Code {
        code: String,
    },
    Credentials {
        values: Vec<CredentialValue>,
    },
    PlainFile {
        allow: bool,
    },
}

impl std::fmt::Debug for AuthInput {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            AuthInput::Code { .. } => "AuthInput::Code(…)",
            AuthInput::Credentials { .. } => "AuthInput::Credentials(…)",
            AuthInput::PlainFile { .. } => "AuthInput::PlainFile",
        })
    }
}

#[derive(Clone, Deserialize, specta::Type)]
pub struct CredentialValue {
    pub name: String,
    pub value: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum StarAction {
    /// Whether the GitHub CLI's account starred the repository already, before the prompt asks: a star dismisses it.
    /// Fails when `gh` cannot tell, and the prompt does not ask.
    Check,
    /// Close the prompt in every window, for good.
    Dismiss,
    /// Star Agent's repository with the GitHub CLI's sign-in, or open its page when that cannot.
    Star,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct StarOutcome {
    pub dismissed: bool,
    /// The GitHub CLI starred the repository.
    pub starred: bool,
    /// The repository's page opened in the browser instead.
    pub opened: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    const BINDINGS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../web/src/onboarding-bindings.ts");

    /// The web's types for this module follow the Rust ones: `UPDATE_BINDINGS=1 cargo test -p ade-host` rewrites them.
    #[test]
    fn onboarding_bindings_match_the_rust_types() {
        let types = specta_util::Remapper::new().dangerous_bigints_as_number().remap_types(
            specta::Types::default()
                .register::<OnboardingState>()
                .register::<ImportSelection>()
                .register::<ProjectScan>()
                .register::<ImportOutcome>()
                .register::<InstallState>()
                .register::<AuthFlow>()
                .register::<AuthInput>()
                .register::<StarAction>()
                .register::<StarOutcome>(),
        );
        let header = "// `UPDATE_BINDINGS=1 cargo test -p ade-host` regenerates this file from the Rust types of `ade/host/src/onboarding/types.rs`.";
        let bindings = specta_typescript::Typescript::default().header(header).export(&types, specta_serde::PhasesFormat).unwrap();
        if std::env::var_os("UPDATE_BINDINGS").is_some() {
            std::fs::write(BINDINGS, &bindings).unwrap();
        }
        // The web's formatter rewrites the file: layout and separators are not compared.
        let plain = |text: &str| text.chars().filter(|c| !c.is_whitespace() && !matches!(c, ',' | ';' | '|' | '*' | '/')).collect::<String>();
        assert!(
            plain(&std::fs::read_to_string(BINDINGS).unwrap_or_default()) == plain(&bindings),
            "ade/web/src/onboarding-bindings.ts is stale: run UPDATE_BINDINGS=1 cargo test -p ade-host, then oxfmt on it"
        );
    }

    #[test]
    fn the_page_reads_snake_case_and_tagged_unions() {
        let flow = AuthFlow {
            id: "f".into(),
            provider: "claudeAgent".into(),
            method: "claudeai".into(),
            methods: vec![AuthMethod { id: "claudeai".into(), name: "Claude subscription".into() }],
            phase: AuthPhase::Waiting,
            interaction: Some(AuthInteraction::Browser { url: "https://claude.ai/x".into(), host: "claude.ai".into(), accepts_code: true, user_code: String::new(), opened: false }),
            message: String::new(),
        };
        let json = serde_json::to_value(&flow).unwrap();
        assert_eq!(json["phase"], "waiting");
        assert_eq!(json["interaction"], serde_json::json!({"kind": "browser", "url": "https://claude.ai/x", "host": "claude.ai", "accepts_code": true, "user_code": "", "opened": false}));
        let input: AuthInput = serde_json::from_value(serde_json::json!({"kind": "code", "code": "abc"})).unwrap();
        assert!(matches!(&input, AuthInput::Code { code } if code == "abc"));
        assert_eq!(format!("{input:?}"), "AuthInput::Code(…)", "a code never reaches a log");
        assert_eq!(serde_json::from_value::<StarAction>(serde_json::json!("dismiss")).unwrap(), StarAction::Dismiss);
    }
}
