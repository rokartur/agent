//! Copilot's own login: who is signed in, what is left of their plan, and signing in and out. The CLI keeps the login, so
//! no token reaches ADE.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use super::super::codex::bounded_probe;
use super::super::rpc::{self, Rpc};
use super::models::{AUTO, Catalog, Picked};
use super::{INCOMPATIBLE, Launch, NOT_SIGNED_IN, answered, connect, discard, environment, explain, isolated, text, within};
use crate::event::{Choice, Limit, Limits};

const NO_ACCESS: &str = "This GitHub account cannot use GitHub Copilot.";
const OTHER_LOGIN: &str = "GitHub Copilot uses the login of the GitHub CLI or a GitHub token here. Sign out where that login is kept.";
const COULD_NOT_FINISH: &str = "GitHub Copilot could not finish sign-in. Start again.";

/// What Copilot says of its login without opening a session. A step that fails leaves its part empty and says why in
/// `failures`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Probe {
    pub version: String,
    pub signed_in: bool,
    /// Copilot keeps the login itself, so it can sign out of it. One of `gh` or of a token it cannot.
    pub own_login: bool,
    pub login: String,
    pub plan: String,
    pub models: Vec<Choice>,
    pub limits: Option<Limits>,
    /// What keeps the account from using Copilot.
    pub refused: String,
    pub failures: Vec<String>,
}

/// Starts `command`, Copilot's server, reads the account, its models and its limits, and stops it.
pub async fn probe(command: &[String], launch: &Launch, cwd: &str, deadline: Duration, catalog: bool) -> Result<Probe, String> {
    let launch = Launch { env: environment(launch), ..Launch::default() };
    let own_token = launch.env.iter().any(|(name, value)| is_token(name) && !value.trim().is_empty());
    let (probed, late) = bounded_probe(command, &launch, cwd, deadline, async |rpc| read(rpc, catalog, own_token).await).await;
    if late { Err("GitHub Copilot CLI took too long to answer. Refresh its status to try again.".into()) } else { probed }
}

/// Whether `name` is a variable with a GitHub token, which Copilot puts before any login it keeps.
pub fn is_token(name: &str) -> bool {
    ["COPILOT_GITHUB_TOKEN", "GH_TOKEN", "GITHUB_TOKEN"].iter().any(|token| name.eq_ignore_ascii_case(token))
}

async fn read(rpc: &Rpc, catalog: bool, own_token: bool) -> Result<Probe, String> {
    connect(rpc).await?;
    let mut probe = Probe { version: text(&answered(rpc.request("status.get", json!({}))).await?["version"]), ..Probe::default() };
    let auth = answered(rpc.request("auth.getStatus", json!({}))).await?;
    probe.signed_in = auth["isAuthenticated"] == true;
    probe.own_login = probe.signed_in && auth["authType"] == "user";
    probe.login = text(&auth["login"]).trim().into();
    if !probe.signed_in {
        if own_token {
            probe.refused = "GitHub Copilot did not accept this provider's GitHub token. Check it under Environment variables.".into();
        }
        return Ok(probe);
    }
    let asked = ["account.getQuota", "account.getCurrentAuth"].map(|method| rpc.request(method, json!({})));
    let listed = catalog.then(|| rpc.request("models.list", json!({})));
    let [quota, account] = asked;
    let account = answered(account).await.unwrap_or_default();
    let user = &account["authInfo"]["copilotUser"];
    probe.plan = plan(user["copilot_plan"].as_str().unwrap_or_default());
    match answered(quota).await {
        Ok(quota) => probe.limits = limits(&quota, &account, crate::store::now_ms() / 1000),
        Err(error) => probe.failures.push(format!("account.getQuota: {error}")),
    }
    let Some(listed) = listed else { return Ok(probe) };
    let listed = answered(listed).await;
    let none = listed.as_ref().is_err() || listed.as_ref().is_ok_and(|listed| listed["models"].as_array().is_none_or(Vec::is_empty));
    if none && user["chat_enabled"] == false {
        let step = if user["can_signup_for_limited"] == true { "Sign up at https://github.com/features/copilot, then refresh." } else { "Check your plan, or ask your company for access." };
        probe.refused = format!("{NO_ACCESS} {step}");
        return Ok(probe);
    }
    match listed {
        Ok(listed) => {
            let options = Catalog::new(&listed, Vec::new()).options(&Picked { model: AUTO.into(), ..Picked::default() });
            probe.models = options.into_iter().filter(|option| option.id == "model").flat_map(|option| option.choices).collect();
        }
        Err(error) => probe.failures.push(format!("models.list: {error}")),
    }
    Ok(probe)
}

fn plan(id: &str) -> String {
    match id {
        "free" => "Copilot Free",
        "individual" => "Copilot Pro",
        "individual_pro" => "Copilot Pro+",
        "individual_max" => "Copilot Max",
        "access_pay_as_you_go" => "Copilot Access",
        "business" => "Copilot Business",
        "enterprise" => "Copilot Enterprise",
        other => other,
    }
    .into()
}

/// The allowances the account can run out of, from `account.getQuota` and the reset `account.getCurrentAuth` names. None
/// for a plan without any. `now` is in seconds.
pub(super) fn limits(quota: &Value, account: &Value, now: u64) -> Option<Limits> {
    let user = &account["authInfo"]["copilotUser"];
    let reset = user["quota_reset_date_utc"].as_str().or(user["quota_reset_date"].as_str());
    let window = |(id, window): (&str, &str)| {
        let quota = &quota["quotaSnapshots"][id];
        // A plan that includes none of these would show as used up.
        if !quota.is_object() || quota["isUnlimitedEntitlement"] == true || quota["entitlementRequests"] == 0 {
            return None;
        }
        // An older CLI puts the time of the reading into `resetDate`.
        let resets_at = [quota["resetDate"].as_str(), reset].into_iter().flatten().filter_map(seconds).find(|at| *at > now).unwrap_or_default();
        Some(Limit { window: window.into(), used: (100. - quota["remainingPercentage"].as_f64()?).clamp(0., 100.), resets_at })
    };
    // Completions in an editor are counted too, which the CLI never spends.
    let windows: Vec<Limit> = [("premium_interactions", "30d"), ("chat", "30d chat")].into_iter().filter_map(window).collect();
    (!windows.is_empty()).then(|| Limits { windows, ..Limits::default() })
}

fn seconds(date: &str) -> Option<u64> {
    let at = date.parse::<jiff::Timestamp>().or_else(|_| format!("{date}T00:00:00Z").parse()).ok()?;
    u64::try_from(at.as_second()).ok()
}

/// The company address someone typed, such as `acme.ghe.com` or a link to it. Copilot signs in on github.com and there
/// only, not on a GitHub server of one's own.
pub fn enterprise_host(typed: &str) -> Option<String> {
    let typed = typed.trim().to_ascii_lowercase();
    let host = typed.strip_prefix("https://").or(typed.strip_prefix("http://")).unwrap_or(&typed);
    let host = host.split('/').next()?;
    let company = host.strip_suffix(".ghe.com")?;
    let plain = !company.is_empty() && !company.starts_with('-') && !company.ends_with('-') && company.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-');
    plain.then(|| host.to_string())
}

/// What the sign-in needs next.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Open {
        url: String,
    },
    Code {
        url: String,
        code: String,
    },
    /// The system has no keychain: the login would be kept in a plain file.
    PlainFile,
    Done {
        account: String,
    },
}

/// A sign-in on a server of its own, which saves the login. Dropping it ends both.
pub struct SignIn {
    rpc: Arc<Rpc>,
    flow: String,
    cwd: String,
    /// Another account is signed in, or may be, and Copilot would stay on it.
    replaces: bool,
}

impl SignIn {
    /// Starts a sign-in on github.com, or on the company's `host`.
    pub async fn begin(command: &[String], launch: &Launch, cwd: &str, host: Option<&str>) -> Result<SignIn, String> {
        let (rpc, stdout) = Rpc::spawn(command, cwd, &environment(launch))?;
        let rpc = Arc::new(rpc);
        let (reader, (events, _unread)) = (rpc.clone(), async_channel::unbounded());
        std::thread::spawn(move || rpc::read(&reader, stdout, &events, |_| None));
        let mut sign_in = SignIn { rpc, flow: String::new(), cwd: cwd.into(), replaces: true };
        connect(&sign_in.rpc).await?;
        if let Ok(before) = answered(sign_in.rpc.request("auth.getStatus", json!({}))).await {
            sign_in.replaces = before["authType"] == "user";
        }
        let request = match host {
            Some(host) => json!({"kind": "gitHubEnterpriseCloud", "host": host, "method": "web"}),
            None => json!({"kind": "gitHub", "method": "web"}),
        };
        let begun = rpc::result(sign_in.rpc.request("account.authenticate.begin", request)).await.map_err(|_| COULD_NOT_FINISH)?;
        sign_in.flow = begun["flowId"].as_str().filter(|flow| !flow.is_empty()).ok_or(COULD_NOT_FINISH)?.into();
        Ok(sign_in)
    }

    /// Waits for the next step; after `Open` and `Code` that is until the user is done on the page. `plain_file` answers
    /// `PlainFile` only.
    pub async fn advance(&self, plain_file: Option<bool>) -> Result<Step, String> {
        let mut params = json!({"flowId": self.flow});
        if let Some(allow) = plain_file {
            params["allowPlaintext"] = allow.into();
        }
        let step = rpc::result(self.rpc.request("account.authenticate.advance", params)).await.map_err(|_| COULD_NOT_FINISH)?;
        let page = |key: &str| match step[key].as_str().filter(|url| url::Url::parse(url).is_ok_and(|url| url.scheme() == "https" && url.host().is_some())) {
            Some(url) => Ok(url.to_string()),
            None => Err("GitHub Copilot returned an invalid sign-in link."),
        };
        match step["kind"].as_str().unwrap_or_default() {
            "open-url" => Ok(Step::Open { url: page("url")? }),
            "device-code" => Ok(Step::Code { url: page("verificationUri")?, code: text(&step["userCode"]) }),
            "plaintext-consent-required" => Ok(Step::PlainFile),
            "completed" => Ok(Step::Done { account: text(&step["account"]["accountId"]) }),
            "failed" => Err(failure(&text(&step["reason"]), &text(&step["message"])).into()),
            _ => Err(COULD_NOT_FINISH.into()),
        }
    }

    /// Makes `account` the one Copilot uses: signing in alone leaves it on the one it had.
    pub async fn select(&self, account: &str) -> Result<(), String> {
        if !self.replaces {
            return Ok(());
        }
        let selected = async {
            // Only a session can select an account, and Copilot remembers the choice.
            let session = isolated(&self.rpc, &self.cwd).await?;
            let selected = answered(self.rpc.request("session.account.setActive", json!({"sessionId": session, "accountId": account}))).await;
            discard(&self.rpc, &session).await;
            selected
        };
        selected.await.map(drop).map_err(|_| "Signed in, but GitHub Copilot is still on the previous account. Try again.".into())
    }
}

impl Drop for SignIn {
    fn drop(&mut self) {
        self.rpc.kill();
    }
}

/// Most failures come as `other`, so only Copilot's text tells them apart. It is never shown.
fn failure(reason: &str, message: &str) -> &'static str {
    let said = message.to_lowercase();
    match reason {
        "storage-declined" => "GitHub Copilot did not save this sign-in, so nothing changed.",
        "tenant-denied" => "Your company does not allow this sign-in.",
        _ if said.contains("access_denied") => "The sign-in was declined on GitHub. Start again.",
        _ if said.contains("expired") => "The sign-in expired. Start again.",
        "github-verification-unavailable" => "GitHub Copilot could not reach GitHub. Check the connection, then start again.",
        _ if said.contains("error sending request") || said.contains("request failed") => "GitHub Copilot could not reach GitHub. Check the connection, then start again.",
        _ => COULD_NOT_FINISH,
    }
}

/// Removes the login Copilot keeps. It refuses one of `gh` or of a token.
pub async fn sign_out(command: &[String], launch: &Launch, cwd: &str) -> Result<(), String> {
    let launch = Launch { env: environment(launch), ..Launch::default() };
    let deadline = Duration::from_secs(30);
    let (done, late) = bounded_probe(command, &launch, cwd, deadline, async |rpc| {
        connect(rpc).await?;
        let login = answered(rpc.request("auth.getStatus", json!({}))).await?;
        if login["isAuthenticated"] == true && login["authType"] != "user" {
            return Err(OTHER_LOGIN.into());
        }
        rpc::result(within(rpc.request("account.logoutCurrent", json!({})), deadline)).await
    })
    .await;
    match done {
        Ok(_) => Ok(()),
        _ if late => Err("GitHub Copilot did not finish signing out in time.".into()),
        Err(error) if error == INCOMPATIBLE || error == OTHER_LOGIN => Err(error),
        // Copilot asks the keychain to forget even a login it had to keep in its own file.
        Err(error) if ["keychain", "keyring"].iter().any(|word| error.to_lowercase().contains(word)) => {
            let home = launch.var("COPILOT_HOME").unwrap_or("~/.copilot");
            Err(format!("GitHub Copilot cannot remove its saved login on a computer without a system keychain. Remove it from config.json in Copilot's folder ({home})."))
        }
        Err(error) if explain(error.clone()) == NOT_SIGNED_IN => Ok(()),
        Err(_) => Err("GitHub Copilot could not sign out. Try again.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_company_address_is_taken_only_under_ghe_com() {
        for (typed, host) in [(" Acme.GHE.com ", "acme.ghe.com"), ("https://acme-eu.ghe.com/login?x", "acme-eu.ghe.com")] {
            assert_eq!(enterprise_host(typed).as_deref(), Some(host));
        }
        for typed in ["github.com", "ghe.com", ".ghe.com", "-a.ghe.com", "a.b.ghe.com", "acme.ghe.com.evil.dev", "evil.dev/acme.ghe.com", "a@b.ghe.com", "acme.ghe.com:8443", ""] {
            assert_eq!(enterprise_host(typed), None, "{typed}");
        }
    }

    #[test]
    fn a_plan_shows_only_the_allowances_it_can_run_out_of() {
        let quota = json!({"quotaSnapshots": {
            "premium_interactions": {"entitlementRequests": 300, "remainingPercentage": 62.5, "resetDate": "2026-01-10T00:00:00Z"},
            "chat": {"isUnlimitedEntitlement": true, "entitlementRequests": -1, "remainingPercentage": 100},
            "completions": {"entitlementRequests": 10, "remainingPercentage": 1}
        }});
        let account = json!({"authInfo": {"copilotUser": {"quota_reset_date": "2026-02-01"}}});
        let now = seconds("2026-01-15T00:00:00Z").unwrap();
        let read = limits(&quota, &account, now).unwrap();
        assert_eq!(read.windows, [Limit { window: "30d".into(), used: 37.5, resets_at: seconds("2026-02-01T00:00:00Z").unwrap() }], "a reset in the past is the time of the reading");
        assert_eq!(limits(&json!({"quotaSnapshots": {"premium_interactions": {"entitlementRequests": 0, "remainingPercentage": 0}}}), &account, now), None);
    }

    #[test]
    fn a_failed_sign_in_says_what_happened_in_words_of_ades_own() {
        assert_eq!(failure("other", "oauth: access_denied"), "The sign-in was declined on GitHub. Start again.");
        assert_eq!(failure("other", "error sending request for url"), "GitHub Copilot could not reach GitHub. Check the connection, then start again.");
        assert_eq!(failure("other", "panic: token ghu_123"), COULD_NOT_FINISH);
    }
}
