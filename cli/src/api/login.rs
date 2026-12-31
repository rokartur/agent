//! `agent --login-stdio`: the sign-ins of `/login` for ADE, which shows them in a dialog of its own. The first line of
//! stdin names the account, the first line of stdout has the page to open, and stdin closing cancels.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::{Value, json};

use super::accounts::{self, Account, Secret};
use super::{copilot, oauth, xai};

struct Asked {
    provider: String,
    name: String,
    /// Signs a saved subscription in again instead of adding one.
    replace: bool,
}

/// The localhost address ChatGPT's page could not load, as the callback reads it.
fn callback(pasted: &str) -> String {
    pasted.trim().replacen("http://localhost:", "http://127.0.0.1:", 1)
}

pub fn login_stdio() -> Result<(), String> {
    let home = crate::home()?;
    let line: Value = serde_json::from_str(&next_line()?).map_err(|_| "Name the provider and the account to sign in.")?;
    let text = |key: &str| line[key].as_str().unwrap_or_default().trim().to_string();
    let asked = Asked { provider: text("provider"), name: text("name"), replace: line["replace"] == true };
    // Before the browser opens: a taken name must not cost the user a finished sign-in.
    check(&accounts::load(&home)?, &asked)?;
    let method = text("method");
    let cancel = Arc::new(AtomicBool::new(false));
    let tokens = if asked.provider == "anthropic" {
        let pending = oauth::start_claude(&method);
        show(&pending.url, None);
        let tokens = oauth::finish_claude(&pending, &next_line()?)?;
        if method == "console" {
            return save(&home, &asked, Secret::ApiKey(oauth::claude_console_key(&tokens.access)?));
        }
        tokens
    } else {
        let closed = cancel.clone();
        let (paste, pasted) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            while let Ok(line) = next_line() {
                let _ = paste.send(callback(&line));
            }
            closed.store(true, Ordering::Relaxed);
        });
        match asked.provider.as_str() {
            "openai-codex" => {
                let pending = oauth::start_codex();
                show(&pending.url, None);
                oauth::finish_codex(&pending, Some(&pasted), &cancel)?
            }
            copilot::PROVIDER => {
                let host = match method.as_str() {
                    "enterprise" => Some(copilot::enterprise_host(&text("host")).ok_or("Enter an address that ends in .ghe.com, such as acme.ghe.com.")?),
                    _ => None,
                };
                let device = copilot::start(host.as_deref())?;
                show(&device.verification_uri, Some(&device.user_code));
                copilot::finish(&device, host.as_deref(), &cancel)?
            }
            xai::PROVIDER => {
                let device = xai::start()?;
                show(&device.verification_uri, Some(&device.user_code));
                xai::finish(&device, &cancel)?
            }
            other => return Err(format!("{other} has no subscription to sign in to.")),
        }
    };
    save(&home, &asked, Secret::OAuth(tokens))
}

fn next_line() -> Result<String, String> {
    let mut line = String::new();
    match std::io::stdin().read_line(&mut line) {
        Ok(read) if read > 0 => Ok(line),
        _ => Err("Login cancelled.".into()),
    }
}

fn show(url: &str, code: Option<&str>) {
    println!("{}", json!({"url": url, "code": code}));
}

fn check(saved: &[Account], asked: &Asked) -> Result<(), String> {
    if asked.name.is_empty() {
        return Err("Enter an account name.".into());
    }
    match saved.iter().find(|account| account.provider == asked.provider && account.name == asked.name) {
        Some(account) if !asked.replace || !account.is_oauth() => Err(format!("An account named {} already exists.", asked.name)),
        None if asked.replace => Err(format!("{} is not a saved account.", asked.name)),
        _ => Ok(()),
    }
}

/// An account signed in again keeps its place in the order.
fn save(home: &Path, asked: &Asked, secret: Secret) -> Result<(), String> {
    accounts::update(home, |list| {
        // Another process may have saved the name while the browser was open.
        check(list, asked)?;
        let account = Account { provider: asked.provider.clone(), name: asked.name.clone(), secret };
        match list.iter_mut().find(|old| old.provider == account.provider && old.name == account.name) {
            Some(old) => *old = account,
            None => list.push(account),
        }
        Ok(())
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pasted_localhost_page_finishes_a_chatgpt_sign_in() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (paste, pasted) = std::sync::mpsc::channel();
        paste.send(callback(&format!(" http://localhost:{port}/auth/callback?code=ok&state=nonce\n"))).unwrap();
        assert_eq!(oauth::callback_with_paste(&listener, "/auth/callback?", "nonce", &AtomicBool::new(false), Some(&pasted)).unwrap(), "ok");
    }

    #[test]
    fn a_new_sign_in_replaces_only_the_subscription_it_was_asked_to() {
        let home = std::env::temp_dir().join(format!("agent-login-stdio-{}", std::process::id()));
        std::fs::create_dir_all(home.join(".agents")).unwrap();
        let asked = |name: &str, replace| Asked { provider: "anthropic".into(), name: name.into(), replace };
        let tokens = |access: &str| Secret::OAuth(oauth::Tokens { access: access.into(), refresh: "r".into(), expires: 1, account_id: None, enterprise: None });
        accounts::update(&home, |list| {
            list.push(Account { provider: "anthropic".into(), name: "key".into(), secret: Secret::ApiKey("sk".into()) });
            Ok(())
        })
        .unwrap();
        save(&home, &asked("work", false), tokens("old")).unwrap();
        save(&home, &asked("home", false), tokens("other")).unwrap();

        let saved = accounts::load(&home).unwrap();
        assert!(check(&saved, &asked("work", false)).is_err());
        assert!(check(&saved, &asked("work", true)).is_ok());
        assert!(check(&saved, &asked("key", true)).is_err());
        assert!(check(&saved, &asked("new", false)).is_ok());
        assert!(check(&saved, &asked("gone", true)).is_err());
        assert!(check(&saved, &asked("", false)).is_err());

        save(&home, &asked("work", true), tokens("new")).unwrap();
        assert!(save(&home, &asked("key", true), tokens("new")).is_err());
        assert!(save(&home, &asked("home", false), tokens("new")).is_err());
        let saved: Vec<(String, String)> = accounts::load(&home)
            .unwrap()
            .into_iter()
            .map(|account| match account.secret {
                Secret::OAuth(tokens) => (account.name, tokens.access),
                _ => (account.name, "key".into()),
            })
            .collect();
        assert_eq!(saved, [("key", "key"), ("work", "new"), ("home", "other")].map(|(name, access)| (name.to_string(), access.to_string())));
        std::fs::remove_dir_all(&home).unwrap();
    }
}
