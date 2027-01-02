//! A stdio tools gateway for approved, signed-in global HTTP servers. Neither the
//! launch arguments nor the MCP handshake contains a bearer or refresh token.
use super::{
    client::{Client, Launch, NEVER},
    config, managed, oauth, vault,
};
use serde_json::{Value, json};
use std::io::{BufRead, Read, Write};
use std::path::Path;
const CLOSED: &str = "The MCP gateway is off, the login expired, or this project or server is no longer approved.";
const MANAGED: &str = "The managed policy of this computer turned the MCP gateway off.";

/// The approved entry's address and its headers as written, before any variable or saved secret is resolved.
fn approved(home: &Path, cwd: &Path, name: &str) -> Result<(String, Value), String> {
    if managed::denies_gateway() {
        return Err(MANAGED.into());
    }
    let read = |file: &str| -> Result<Value, String> { serde_json::from_slice(&std::fs::read(home.join(".agents").join(file)).map_err(|_| CLOSED)?).map_err(|_| CLOSED.into()) };
    let device = read("app/settings.json")?;
    let settings = read("settings.json")?;
    let servers = read("mcp.json")?;
    let entry = &servers["mcpServers"][name];
    let url = entry["url"].as_str().ok_or(CLOSED)?;
    let trusted: Vec<String> = serde_json::from_value(settings["trusted_projects"].clone()).map_err(|_| CLOSED)?;
    let disabled = |list: &Value| list.as_array().is_some_and(|items| items.iter().any(|s| s == name));
    if device["mcpGatewayEnabled"] != true
        || device["mcpGatewayServers"][name] != url
        || disabled(&device["disabledAgentMcpServers"])
        || disabled(&settings["disabled_mcp"])
        || !crate::agent::prompt::is_trusted(&trusted, cwd)
        || entry["enabled"] == false
        || !entry["command"].is_null()
        || url.contains(['@', '?', '#', '$', '\\'])
        || url.chars().any(char::is_whitespace)
        || !(url.starts_with("https://") || oauth::origin(url).strip_prefix("http://127.0.0.1:").is_some_and(|port| port.parse::<u16>().is_ok()))
        || !oauth::logged_in(&oauth::read(home).map_err(|_| CLOSED)?, url)
    {
        return Err(CLOSED.into());
    }
    Ok((url.to_string(), entry["headers"].clone()))
}

/// The launch the MCP client itself would use, so a server that asks for more than the login gets it here too.
fn launch(home: &Path, name: &str, url: &str, headers: &Value) -> Result<Launch, String> {
    let launch = config::server(name, &json!({"url": url, "headers": headers}), home, &|key| std::env::var(key).ok())?;
    vault::resolve(launch, home, None, name)
}

pub(crate) fn serve(name: &str) -> Result<(), String> {
    let home = crate::home()?;
    let cwd = std::env::current_dir().map_err(|_| CLOSED)?;
    let server = approved(&home, &cwd, name)?;
    run_protocol(name, &home, &cwd, server)
}

fn run_protocol(name: &str, home: &Path, cwd: &Path, server: (String, Value)) -> Result<(), String> {
    let mut upstream = None;
    let mut input = std::io::stdin().lock();
    let mut out = std::io::stdout().lock();
    loop {
        let mut line = String::new();
        const LIMIT: u64 = 8 * 1024 * 1024;
        if (&mut input).take(LIMIT).read_line(&mut line).map_err(|_| CLOSED)? == 0 {
            return Ok(());
        }
        if line.len() >= LIMIT as usize {
            return Err("MCP request too large.".into());
        }
        let request: Value = serde_json::from_str(&line).map_err(|_| "Invalid MCP request.")?;
        let Some(id) = request.get("id").filter(|id| id.is_string() || id.is_number()) else {
            continue;
        };
        if approved(home, cwd, name)? != server {
            return Err(CLOSED.into());
        }
        let method = request["method"].as_str().unwrap_or_default();
        let params = &request["params"];
        let result = match method {
            "initialize" if upstream.is_none() => {
                let connected =
                    launch(home, name, &server.0, &server.1).and_then(|launch| Client::connect(&launch, home, &NEVER, |_| {})).map_err(|_| "MCP server unavailable. Check its login and headers.")?;
                upstream = Some(connected);
                Ok(json!({"protocolVersion":"2025-06-18","capabilities":{"tools":{}},"serverInfo":{"name":"ade-mcp-gateway","version":env!("CARGO_PKG_VERSION")}}))
            }
            "ping" => Ok(json!({})),
            "tools/list" if let Some((_, tools)) = &upstream => Ok(json!({"tools":tools})),
            "tools/call"
                if let Some((client, tools)) = &upstream
                    && let Some(tool) = params["name"].as_str()
                    && tools.iter().any(|row| row["name"] == tool) =>
            {
                let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
                client.gateway_call(tool, &args).map_err(|_| (-32603, "MCP tool request failed."))
            }
            _ => Err((-32601, "Unsupported MCP operation.")),
        };
        let reply = match result {
            Ok(value) => json!({"jsonrpc":"2.0","id":id,"result":value}),
            Err((code, message)) => json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}}),
        };
        writeln!(out, "{reply}").and_then(|_| out.flush()).map_err(|_| CLOSED)?;
    }
}
