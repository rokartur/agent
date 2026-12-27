//! Session-only ACP tool. No filesystem, network or connection back to the app.
//! The client carries the resource to the same transcript as the tool result.
use serde_json::{Value, json};
use std::io::{BufRead, Read, Write};

pub const FLAG: &str = "--visual-mcp";
const NAME: &str = "ade-visual";
const VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

pub fn server() -> Option<Value> {
    let exe = std::env::current_exe().ok()?;
    Some(json!({"name":NAME, "command":exe.to_str()?, "args":[FLAG], "env":[]}))
}

pub fn run() {
    let mut input = std::io::stdin().lock();
    let mut output = std::io::stdout().lock();
    loop {
        let mut line = Vec::new();
        if !matches!(input.by_ref().take(128 << 10).read_until(b'\n', &mut line), Ok(1..)) || !line.ends_with(b"\n") {
            break;
        }
        let reply = match serde_json::from_slice(&line) {
            Ok(request) => handle(&request),
            Err(_) => Some(json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Parse error"}})),
        };
        if let Some(reply) = reply
            && writeln!(output, "{reply}").and_then(|()| output.flush()).is_err()
        {
            break;
        }
    }
}

fn handle(request: &Value) -> Option<Value> {
    let id = request.get("id").filter(|id| id.is_string() || id.is_number())?;
    let params = &request["params"];
    let result = match request["method"].as_str()? {
        "initialize" => {
            let version = VERSIONS.into_iter().find(|v| params["protocolVersion"] == *v).unwrap_or(VERSIONS[0]);
            json!({"protocolVersion":version,"capabilities":{"tools":{}},"serverInfo":{"name":NAME,"version":env!("CARGO_PKG_VERSION")}})
        }
        "ping" => json!({}),
        "tools/list" => json!({"tools":[{
            "name":"html_render",
            "description":"Show a self-contained HTML or SVG visual in this chat. Inline styles and data images. Full access can display workspace PNG, JPEG, GIF and WebP paths. No scripts or external URLs. Limit 48 KiB of JSON-encoded HTML.",
            "inputSchema":{"type":"object","properties":{"html":{"type":"string","minLength":1,"maxLength":49152}},"required":["html"],"additionalProperties":false}
        }]}),
        "tools/call" if params["name"] == "html_render" => {
            let args = &params["arguments"];
            // Leave room for the tool envelope in the 64 KiB persisted event.
            if let Some(html) = args["html"].as_str()
                && !html.trim().is_empty()
                && args.as_object().is_some_and(|obj| obj.len() == 1)
                && args["html"].to_string().len() <= (48 << 10) + 2
            {
                json!({"content":[{"type":"resource","resource":{"mimeType":"text/html","uri":"ade-visual://reply/index.html","text":html}}]})
            } else {
                json!({"isError":true,"content":[{"type":"text","text":"Provide only a nonempty html string up to 48 KiB encoded."}]})
            }
        }
        "tools/call" => return Some(json!({"jsonrpc":"2.0","id":id,"error":{"code":-32602,"message":"Unknown tool"}})),
        _ => return Some(json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"Method not found"}})),
    };
    Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_inline_visuals_fit_for_history() {
        let render = |args: Value| handle(&json!({"id":1,"method":"tools/call","params":{"name":"html_render","arguments":args}})).unwrap();
        assert_eq!(render(json!({"html":"<p>x</p>"}))["result"]["content"][0]["resource"]["text"], "<p>x</p>");
        for args in [json!({"path":"/tmp/test"}), json!({"html":"  "}), json!({"html":"a","path":"x"}), json!({"html":"\n".repeat(25000)})] {
            assert_eq!(render(args)["result"]["isError"], true);
        }
        assert!(handle(&json!({"method":"notifications/initialized"})).is_none());
    }
}
