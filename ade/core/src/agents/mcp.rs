//! Expand user-configured ACP servers only at session launch. Keep the saved templates intact.
use serde_json::Value;

pub fn check_reserved(name: &str) -> Result<(), String> {
    if ["t3-code", "t3-code-direct"].iter().any(|reserved| name.trim().eq_ignore_ascii_case(reserved)) {
        return Err("This MCP server name is reserved.".into());
    }
    Ok(())
}

pub fn expand(text: &str, env: &dyn Fn(&str) -> Option<String>) -> Result<String, String> {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find("${") {
        let Some(end) = rest[start..].find('}') else { break };
        out.push_str(&rest[..start]);
        let inner = &rest[start + 2..start + end];
        let (key, default) = inner.split_once(":-").map_or((inner, None), |(key, value)| (key, Some(value)));
        let name = key.strip_prefix("env:").unwrap_or(key);
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            return Err("(invalid reference)".into());
        }
        let value = env(name).or_else(|| default.map(String::from)).ok_or_else(|| name.to_owned())?;
        out.push_str(&value);
        rest = &rest[start + end + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

pub(super) fn resolve(mut server: Value, env: &dyn Fn(&str) -> Option<String>) -> Result<Value, String> {
    let replace = |value: &mut Value| -> Result<(), String> {
        if let Value::String(text) = value {
            *text = expand(text, env)?;
        }
        Ok(())
    };
    for key in ["command", "url"] {
        if let Some(value) = server.get_mut(key) {
            replace(value)?;
        }
    }
    for key in ["args", "env", "headers"] {
        if let Some(items) = server.get_mut(key).and_then(Value::as_array_mut) {
            for item in items {
                if key == "args" {
                    replace(item)?;
                } else if let Some(value) = item.get_mut("value") {
                    replace(value)?;
                }
            }
        }
    }
    Ok(server)
}

pub(super) fn configured(servers: &[Value]) -> Vec<Value> {
    servers
        .iter()
        .filter_map(|server| match resolve(server.clone(), &|name| std::env::var(name).ok()) {
            Ok(server) => Some(server),
            Err(name) => {
                let id = server["name"].as_str().unwrap_or("unnamed");
                eprintln!("Skipping MCP server {id:?}: missing environment variable {name}");
                None
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn resolves_only_values_and_rejects_partial_servers() {
        let env = |name: &str| (name == "HOST").then(|| "example.test".to_owned());
        let template = json!({"name":"example","url":"https://${env:HOST}/${PATH_SEGMENT:-api}","headers":[{"name":"X-Host","value":"${HOST}"}]});
        let server = resolve(template.clone(), &env).unwrap();
        assert_eq!(server["url"], "https://example.test/api");
        assert_eq!(server["headers"][0]["value"], "example.test");
        assert_eq!(resolve(template, &|_| None).unwrap_err(), "HOST");
        assert_eq!(resolve(json!({"command":"${HOST}","env":[{"name":"X","value":"secret-${ABSENT}"}]}), &env).unwrap_err(), "ABSENT");
        assert!(check_reserved("T3-Code-Direct").is_err());
        assert!(crate::settings_page::mcp_server("t3-code", "foo").is_err());
    }
}
