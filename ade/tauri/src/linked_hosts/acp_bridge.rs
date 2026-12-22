//! ACP clients can speak to the existing external MCP listener over stdio.
//! The client supplies its own grant. There is no lookup of linked-host credentials.
use super::{
    address,
    wire::{Call, Net, Transport},
};
use serde_json::{Value, json};
use std::io::{BufRead, Read, Write};
use std::time::Duration;

const LIMIT: u64 = 1 << 20;
const UNAVAILABLE: &str = "The MCP endpoint did not return a valid response.";

struct Bridge {
    origin: address::Origin,
    token: String,
    deferred: bool,
    net: Net,
}

impl Bridge {
    fn new(url: &str, authorization: &str, exposure: &str) -> Result<Self, &'static str> {
        let origin = address::parse(url.strip_suffix("/mcp").ok_or("Expected an MCP URL ending in /mcp.")?).map_err(|_| "Invalid MCP URL.")?;
        if !origin.https && !origin.loopback() {
            return Err("Use HTTPS or a loopback MCP URL.");
        }
        let token = authorization
            .strip_prefix("Bearer ")
            .filter(|s| !s.is_empty() && s.len() <= 4096 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"-._~+/=".contains(&b)))
            .ok_or("Expected an MCP bearer grant.")?;
        let deferred = match exposure {
            "" | "direct" => false,
            "deferred-proxy" => true,
            _ => return Err("Invalid MCP tool exposure."),
        };
        Ok(Self { origin, token: token.to_string(), deferred, net: Net::new() })
    }

    fn send(&self, message: Value) -> Result<Option<Value>, &'static str> {
        let id = message.get("id").cloned();
        if message.to_string().len() > LIMIT as usize {
            return Err("MCP request exceeds 1 MiB.");
        }
        let mut call = Call::post("/mcp", message).with_token(&self.token);
        call.deferred = self.deferred;
        let reply = self.net.send(&self.origin, &call, Duration::from_secs(60)).map_err(|_| UNAVAILABLE)?;
        if matches!(reply.status, 401 | 403) {
            return Err("MCP access was refused. Check pairing and permissions.");
        }
        if reply.status == 202 && id.is_none() {
            return Ok(None);
        }
        let value = reply.json();
        if value["jsonrpc"] != "2.0" || value.get("id") != id.as_ref() || value.get("result").is_some() == value.get("error").is_some() {
            return Err(UNAVAILABLE);
        }
        Ok(Some(value))
    }

    fn run(&self, args: &[String]) -> Result<(), &'static str> {
        let mut output = std::io::stdout().lock();
        let mut print = |value: &Value| writeln!(output, "{value}").and_then(|_| output.flush()).map_err(|_| "Cannot write MCP output.");
        if let [name, arguments] = args {
            let args: Value = serde_json::from_str(arguments).map_err(|_| "Expected JSON tool arguments.")?;
            if !args.is_object() {
                return Err("Expected a JSON object for tool arguments.");
            }
            let response = self.send(json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":name,"arguments":args}}))?.ok_or(UNAVAILABLE)?;
            let result = response.get("result").ok_or("MCP call refused. Check the tool and arguments.")?;
            return print(result);
        }
        let mut input = std::io::stdin().lock();
        loop {
            let mut line = Vec::new();
            let count = input.by_ref().take(LIMIT + 2).read_until(b'\n', &mut line).map_err(|_| "Cannot read MCP input.")?;
            if count == 0 {
                return Ok(());
            }
            if line.last() == Some(&b'\n') {
                line.pop();
            }
            if line.last() == Some(&b'\r') {
                line.pop();
            }
            if line.len() > LIMIT as usize {
                return Err("MCP request exceeds 1 MiB.");
            }
            if line.iter().all(u8::is_ascii_whitespace) {
                continue;
            }
            let Ok(message) = serde_json::from_slice::<Value>(&line) else {
                print(&json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Invalid JSON."}}))?;
                continue;
            };
            let id = message.get("id").cloned();
            match self.send(message) {
                Ok(Some(reply)) => print(&reply)?,
                Ok(None) => {}
                Err(message) => {
                    if let Some(id) = id {
                        print(&json!({"jsonrpc":"2.0","id":id,"error":{"code":-32000,"message":message}}))?
                    }
                }
            }
        }
    }
}

pub fn cli(args: &[String]) -> Option<i32> {
    let single = match args.get(1)?.as_str() {
        "acp-mcp-call" => true,
        "acp-mcp-bridge" => false,
        _ => return None,
    };
    if args.len() != if single { 4 } else { 2 } {
        eprintln!("Usage: acp-mcp-bridge | acp-mcp-call TOOL ARGUMENTS_JSON");
        return Some(2);
    }
    let env = |name| std::env::var(name).unwrap_or_default();
    let result = Bridge::new(&env("AGENT_ACP_MCP_ENDPOINT"), &env("AGENT_ACP_MCP_AUTHORIZATION"), &env("AGENT_ACP_MCP_TOOL_EXPOSURE")).and_then(|bridge| bridge.run(&args[2..]));
    Some(match result {
        Ok(()) => 0,
        Err(message) => {
            eprintln!("{message}");
            1
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bridge_accepts_only_mcp_routes_and_single_line_grants() {
        for url in ["http://100.64.0.1/mcp", "https://example.com/other", "https://name@example.com/mcp", "https://example.com/mcp?a=b"] {
            assert!(Bridge::new(url, "Bearer fixture", "").is_err());
        }
        assert!(Bridge::new("https://example.com/mcp", "Bearer fixture\r\nOther: value", "").is_err());
        assert!(Bridge::new("http://127.0.0.1:1234/mcp", "Bearer fixture", "deferred-proxy").unwrap().deferred);
    }
}
