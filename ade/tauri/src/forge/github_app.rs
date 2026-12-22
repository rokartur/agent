//! Optional GitHub App sign-in for github.com. Device and refresh grants stay
//! in this process. No account data goes into project settings or the webview.
use super::run::{Cli, Program, READ};
use serde_json::{Value, json};
use std::sync::Mutex;
use std::time::{Duration, Instant};

static LOGIN: Mutex<Login> = Mutex::new(Login::Off);

#[derive(Default)]
enum Login {
    #[default]
    Off,
    Waiting {
        device: String,
        code: String,
        next: Instant,
        interval: Duration,
        until: Instant,
    },
    Active {
        access: String,
        refresh: Option<String>,
        until: Option<Instant>,
    },
}

fn configured(flags: &str) -> Option<&str> {
    flags
        .split(',')
        .rev()
        .find_map(|part| {
            let (key, value) = part.split_once('=').unwrap_or((part, ""));
            (key.trim() == "github_app_client_id").then(|| value.trim())
        })
        .filter(|id| !id.is_empty() && id.len() <= 128 && id.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-')))
}

fn client_id() -> Option<String> {
    configured(&std::env::var("AGENT_FEATURE_FLAGS").ok()?).map(str::to_owned)
}

fn post(endpoint: &str, body: Value) -> Result<Value, String> {
    let url = format!("https://github.com/login/{endpoint}");
    let args = [
        "-q",
        "--silent",
        "--fail",
        "--max-time",
        "15",
        "--max-filesize",
        "65536",
        "--proto",
        "=https",
        "--header",
        "Accept: application/json",
        "--header",
        "Content-Type: application/json",
        "--data-binary",
        "@-",
        &url,
    ];
    let failure = "Could not reach GitHub. Check your connection and try again.";
    let result = Cli::default().run(Program::Curl, &std::env::temp_dir(), &args, Some(body.to_string().as_bytes()), READ).map_err(|_| failure)?;
    if !result.status.success() {
        return Err(failure.into());
    }
    serde_json::from_slice(&result.stdout).map_err(|_| "GitHub returned an unreadable sign-in response.".into())
}

fn field(reply: &Value, key: &str) -> Result<String, String> {
    reply[key]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 4096 && s.bytes().all(|c| c.is_ascii_graphic()))
        .map(str::to_owned)
        .ok_or_else(|| "GitHub did not accept the sign-in. Check the app’s device flow settings.".into())
}

impl Login {
    fn view(&self) -> Value {
        match self {
            Self::Waiting { code, .. } => json!({"state":"waiting", "code":code}),
            Self::Active { .. } => json!({"state":"active"}),
            Self::Off => json!({"state":"off"}),
        }
    }

    fn grant(reply: &Value, now: Instant) -> Result<Self, String> {
        let access = field(reply, "access_token")?;
        let refresh = if reply["refresh_token"].is_null() { None } else { Some(field(reply, "refresh_token")?) };
        let until = if reply["expires_in"].is_null() {
            None
        } else {
            Some(now + Duration::from_secs(reply["expires_in"].as_u64().filter(|s| *s > 0).ok_or("Invalid GitHub session lifetime.")?.min(31_536_000)))
        };
        Ok(Self::Active { access, refresh, until })
    }

    fn update(&mut self, action: &str, id: &str, now: Instant, request: impl FnOnce(&str, Value) -> Result<Value, String>) -> Result<Value, String> {
        match action {
            "cancel" => *self = Self::Off,
            "begin" if matches!(self, Self::Off) => {
                let reply = request("device/code", json!({"client_id":id}))?;
                if reply["verification_uri"] != "https://github.com/login/device" {
                    return Err("GitHub device sign-in is unavailable for this app.".into());
                }
                let interval = Duration::from_secs(reply["interval"].as_u64().unwrap_or(5).clamp(5, 900));
                let until = now + Duration::from_secs(reply["expires_in"].as_u64().unwrap_or(900).min(900));
                *self = Self::Waiting { device: field(&reply, "device_code")?, code: field(&reply, "user_code")?, next: now + interval, interval, until };
            }
            "status" | "begin" => {
                if let Self::Waiting { device, next, interval, until, .. } = self {
                    if now >= *until {
                        *self = Self::Off;
                        return Err("This code expired. Start a new sign-in.".into());
                    }
                    if now >= *next {
                        *next = now + *interval;
                        let reply = request("oauth/access_token", json!({"client_id":id, "device_code":device, "grant_type":"urn:ietf:params:oauth:grant-type:device_code"}))?;
                        match reply["error"].as_str() {
                            Some("authorization_pending") => {}
                            Some("slow_down") => {
                                *interval += Duration::from_secs(5);
                                *next = now + *interval;
                            }
                            Some(_) => {
                                *self = Self::Off;
                                return Err("GitHub did not approve this sign-in. Start again.".into());
                            }
                            None => *self = Self::grant(&reply, now)?,
                        }
                    }
                }
            }
            _ => return Err("Unknown sign-in action.".into()),
        }
        Ok(self.view())
    }

    fn token(&mut self, id: &str, now: Instant, request: impl FnOnce(&str, Value) -> Result<Value, String>) -> Result<Option<String>, String> {
        let Self::Active { access, refresh, until } = self else { return Ok(None) };
        if let Some(end) = *until
            && end <= now + Duration::from_secs(60)
        {
            if let Some(refresh) = refresh {
                let result = request("oauth/access_token", json!({"client_id":id,"refresh_token":refresh,"grant_type":"refresh_token"})).and_then(|reply| Self::grant(&reply, now));
                match result {
                    Ok(new) => {
                        *self = new;
                        return Ok(match self {
                            Self::Active { access, .. } => Some(access.clone()),
                            _ => None,
                        });
                    }
                    Err(_) if now < end => return Ok(Some(access.clone())),
                    Err(_) => {}
                }
            } else if now < end {
                return Ok(Some(access.clone()));
            }
            *self = Self::Off;
            return Err("GitHub sign-in expired. Sign in again in Source control & issues.".into());
        }
        Ok(Some(access.clone()))
    }
}

pub(super) fn token() -> Result<Option<String>, String> {
    let Some(id) = client_id() else { return Ok(None) };
    LOGIN.lock().unwrap().token(&id, Instant::now(), post)
}

pub(super) fn update(action: &str) -> Result<Value, String> {
    let Some(id) = client_id() else { return Ok(json!({"state":"disabled"})) };
    LOGIN.lock().unwrap().update(action, &id, Instant::now(), post)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_configured_device_login_can_issue_a_grant_and_public_status_omits_tokens() {
        assert_eq!(configured("a,github_app_client_id=Iv23,other=true"), Some("Iv23"));
        assert_eq!(configured("github_app_client_id=Iv23,github_app_client_id="), None);
        assert_eq!(configured("github_app_client_id"), None);
        let mut login = Login::default();
        let now = Instant::now();
        let start = login
            .update("begin", "app", now, |url, body| {
                assert_eq!(url, "device/code");
                assert_eq!(body, json!({"client_id":"app"}));
                Ok(json!({"verification_uri":"https://github.com/login/device","user_code":"ABCD-EFGH","device_code":"local-fixture","interval":5}))
            })
            .unwrap();
        assert_eq!(start, json!({"state":"waiting","code":"ABCD-EFGH"}));
        let at = |s| now + Duration::from_secs(s);
        login.update("status", "app", at(5), |_, _| Ok(json!({"error":"slow_down"}))).unwrap();
        login.update("status", "app", at(11), |_, _| panic!("polled too soon")).unwrap();
        let active = login
            .update("status", "app", at(15), |url, body| {
                assert_eq!(url, "oauth/access_token");
                assert_eq!(body["device_code"], "local-fixture");
                Ok(json!({"access_token":"sample","refresh_token":"renew","expires_in":120}))
            })
            .unwrap();
        assert_eq!(active, json!({"state":"active"}));
        assert_eq!(login.token("app", at(17), |_, _| panic!()).unwrap().as_deref(), Some("sample"));
        let next = login
            .token("app", at(80), |_, body| {
                assert_eq!(body["refresh_token"], "renew");
                Ok(json!({"access_token":"renewed"}))
            })
            .unwrap();
        assert_eq!(next.as_deref(), Some("renewed"));
        login.update("cancel", "app", at(90), |_, _| panic!()).unwrap();
        assert_eq!(login.token("app", at(91), |_, _| panic!()).unwrap(), None);
    }

    #[test]
    fn refuses_other_sign_in_destinations_and_expires_unused_codes() {
        let mut login = Login::Off;
        let now = Instant::now();
        assert!(login.update("begin", "app", now, |_, _| Ok(json!({"verification_uri":"https://other.invalid"}))).is_err());
        login.update("begin", "app", now, |_, _| Ok(json!({"verification_uri":"https://github.com/login/device","user_code":"ABCD-EFGH","device_code":"sample","expires_in":60}))).unwrap();
        assert!(login.update("status", "app", now + Duration::from_secs(60), |_, _| panic!()).is_err());
        assert_eq!(login.view(), json!({"state":"off"}));
    }
}
