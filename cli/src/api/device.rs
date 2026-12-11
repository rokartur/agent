//! RFC 8628 device login, shared by GitHub Copilot and Grok: show a code, open the sign-in page, poll for the token.
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde_json::Value;

use super::oauth;

/// A started device login: the user enters `user_code` at `verification_uri`.
pub struct Device {
    pub provider: &'static str,
    pub user_code: String,
    pub verification_uri: String,
    device_code: String,
    interval: u64,
    expires_in: u64,
}

/// Asks `url` for a device code with the form `body`.
pub fn start(provider: &'static str, url: &str, body: &str) -> Result<Device, String> {
    let data = oauth::post(url, "application/x-www-form-urlencoded", body)?;
    let field = |key: &str| data[key].as_str().map(String::from).ok_or("The device code response is missing fields.".to_string());
    // The page with the code filled in, when the server offers one (xAI does, GitHub does not).
    let verification_uri = match data["verification_uri_complete"].as_str() {
        Some(uri) => uri.to_string(),
        None => field("verification_uri")?,
    };
    // Opened in the browser and shown on the terminal, so only a web page passes.
    if !verification_uri.starts_with("https://") {
        return Err("The device code response has no https sign-in page.".into());
    }
    Ok(Device {
        provider,
        user_code: field("user_code")?,
        verification_uri,
        device_code: field("device_code")?,
        interval: data["interval"].as_u64().unwrap_or(5),
        expires_in: data["expires_in"].as_u64().unwrap_or(900),
    })
}

/// Polls `token_url` until the user approves the device; returns the token response.
pub fn finish(device: &Device, token_url: &str, client_id: &str, abort: &AtomicBool) -> Result<Value, String> {
    let deadline = Instant::now() + Duration::from_secs(device.expires_in);
    let mut interval = device.interval;
    let body = oauth::form(&[("client_id", client_id), ("device_code", &device.device_code), ("grant_type", "urn:ietf:params:oauth:grant-type:device_code")]);
    loop {
        let wake = Instant::now() + Duration::from_secs(interval);
        while Instant::now() < wake {
            if abort.load(Ordering::Relaxed) {
                return Err("Login cancelled.".into());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        if Instant::now() > deadline {
            return Err("The device code expired. Start /login again.".into());
        }
        match poll(post(token_url, &body)?, interval) {
            Poll::Token(data) => return Ok(data),
            Poll::Wait(next) => interval = next,
            Poll::Failed(error) => return Err(error),
        }
    }
}

#[derive(Debug, PartialEq)]
enum Poll {
    Token(Value),
    /// Seconds until the next poll.
    Wait(u64),
    Failed(String),
}

/// RFC 8628 3.5: `slow_down` adds 5 seconds unless the server names the new interval.
fn poll(data: Value, interval: u64) -> Poll {
    if data["access_token"].is_string() {
        return Poll::Token(data);
    }
    match data["error"].as_str() {
        Some("authorization_pending") => Poll::Wait(interval),
        Some("slow_down") => Poll::Wait(data["interval"].as_u64().unwrap_or(interval + 5)),
        Some(error) => Poll::Failed(format!("Login failed: {}. Start /login again.", error.chars().filter(|c| !c.is_control()).take(100).collect::<String>())),
        None => Poll::Failed("The token response is missing fields.".into()),
    }
}

/// The token response whatever its status: GitHub answers a pending login with 200, xAI with 400 as RFC 8628 says.
fn post(url: &str, body: &str) -> Result<Value, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder().http_status_as_error(false).timeout_global(Some(Duration::from_secs(30))).build().into();
    let mut response =
        agent.post(url).header("content-type", "application/x-www-form-urlencoded").header("accept", "application/json").send(body).map_err(|e| format!("Token request failed: {e}."))?;
    let status = response.status().as_u16();
    let text = response.body_mut().read_to_string().map_err(|e| format!("Token response unreadable: {e}."))?;
    serde_json::from_str(&text).map_err(|_| format!("Token request failed ({status})."))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn polling_waits_slows_down_and_stops_on_a_denial() {
        assert_eq!(poll(json!({"access_token": "gho_1"}), 5), Poll::Token(json!({"access_token": "gho_1"})));
        assert_eq!(poll(json!({"error": "authorization_pending"}), 5), Poll::Wait(5));
        assert_eq!(poll(json!({"error": "slow_down"}), 5), Poll::Wait(10));
        assert_eq!(poll(json!({"error": "slow_down", "interval": 15}), 5), Poll::Wait(15));
        assert_eq!(poll(json!({"error": "access_denied"}), 5), Poll::Failed("Login failed: access_denied. Start /login again.".into()));
    }
}
