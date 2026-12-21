//! EXT-01: the endpoint itself. One JSON-RPC message per POST, a paired client's token on each.

use serde_json::{Value, json};

use super::*;

fn message(method: &str, params: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": "a", "method": method, "params": params})
}

#[test]
fn the_endpoint_needs_a_token_and_says_where_one_is_given() {
    let bench = bench();
    let bare = bench.send("POST", "/mcp", &[("content-type", "application/json")], message("ping", json!({})).to_string().as_bytes()).now();
    assert_eq!(bare.status, 401);
    assert_eq!(header(&bare, "www-authenticate"), Some(&*format!("Bearer resource_metadata=\"{LOCAL}/.well-known/oauth-protected-resource/mcp\"")));
    assert_eq!(json_of(&bare)["error"]["code"], "unpaired");
    // Negative: a guess, another scheme, and a paired browser's cookie are no token.
    assert_eq!(bench.rpc_raw("guess", &[], &message("ping", json!({}))).status, 401);
    let token = bench.fake.paired(READ);
    let basic = bench.send("POST", "/mcp", &[("authorization", &format!("Basic {token}"))], message("ping", json!({})).to_string().as_bytes()).now();
    assert_eq!(basic.status, 401);
    let cookie = bench.send("POST", "/mcp", &[("cookie", &format!("agent_client_1={token}"))], message("ping", json!({})).to_string().as_bytes()).now();
    assert_eq!(cookie.status, 401, "a cookie is sent by the browser, not by the client");
    assert!(bench.fake.calls().is_empty());
    // A token paired with the owner's code, without OAuth, works: the host CLI signs in this way.
    assert_eq!(bench.rpc(&token, "ping", json!({})), json!({"jsonrpc": "2.0", "id": 7, "result": {}}));
}

#[test]
fn initialize_agrees_a_version_and_declares_tools_and_events() {
    let bench = bench();
    let token = bench.fake.paired(READ);
    let hello = |version: &str| bench.rpc(&token, "initialize", json!({"protocolVersion": version, "capabilities": {}, "clientInfo": {"name": "test", "version": "1"}}))["result"].clone();
    let result = hello("2025-06-18");
    assert_eq!(result["protocolVersion"], "2025-06-18");
    assert_eq!(result["serverInfo"]["name"], "agent");
    assert_eq!(result["serverInfo"]["title"], "Agent");
    assert_eq!(result["serverInfo"]["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(result["capabilities"]["tools"], json!({"listChanged": false}));
    assert!(result["capabilities"]["extensions"]["io.modelcontextprotocol/events"].is_object(), "SEP-3415");
    assert!(result["capabilities"].get("resources").is_none() && result["capabilities"].get("prompts").is_none(), "nothing is declared that is not served");
    assert!(result["instructions"].as_str().unwrap().contains("agent_thread_list"));
    assert_eq!(hello("2026-07-28")["protocolVersion"], "2026-07-28", "the revision the events extension is written for");
    // Negative: a version this server does not speak is answered with one it does, never echoed.
    assert_eq!(hello("1999-01-01")["protocolVersion"], "2025-06-18");
    assert_eq!(bench.rpc(&token, "initialize", json!({}))["result"]["protocolVersion"], "2025-06-18");
}

#[test]
fn only_a_post_of_one_json_rpc_message_is_answered() {
    let bench = bench();
    let token = bench.fake.paired(READ);
    let bearer = format!("Bearer {token}");
    for method in ["GET", "DELETE", "PUT"] {
        let refused = bench.send(method, "/mcp", &[("authorization", &bearer)], b"").now();
        assert_eq!((refused.status, header(&refused, "allow")), (405, Some("POST")), "{method}: no session and no stream of its own");
    }
    let raw = |body: &str| bench.send("POST", "/mcp", &[("authorization", &bearer), ("content-type", "application/json")], body.as_bytes()).now();
    let broken = raw("{not json");
    assert_eq!((broken.status, json_of(&broken)["error"]["code"].as_i64()), (400, Some(-32700)));
    let batch = raw(&json!([message("ping", json!({}))]).to_string());
    assert_eq!((batch.status, json_of(&batch)["error"]["code"].as_i64()), (400, Some(-32600)), "one message per request");
    for bad in
        [json!({"id": 1, "method": "ping"}), json!({"jsonrpc": "1.0", "id": 1, "method": "ping"}), json!({"jsonrpc": "2.0", "id": 1}), json!({"jsonrpc": "2.0", "id": {"a": 1}, "method": "ping"})]
    {
        assert_eq!(json_of(&raw(&bad.to_string()))["error"]["code"], -32600, "{bad}");
    }
    let unknown = bench.rpc(&token, "resources/list", json!({}));
    assert_eq!(unknown["error"]["code"], -32601);
    assert_eq!(unknown["id"], 7);
    // A notification and a client's answer get no body.
    let noted = raw(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}).to_string());
    assert_eq!((noted.status, noted.body.len()), (202, 0));
    let answered = raw(&json!({"jsonrpc": "2.0", "id": 4, "result": {}}).to_string());
    assert_eq!(answered.status, 202);
    // A body past the limit is not read.
    let large = raw(&json!({"jsonrpc": "2.0", "id": 1, "method": "ping", "params": {"pad": "x".repeat(1024 * 1024)}}).to_string());
    assert_eq!(large.status, 413);
}

#[test]
fn the_headers_of_a_request_must_agree_with_its_body() {
    let bench = bench();
    let token = bench.fake.paired(READ);
    let ok = bench.rpc_raw(&token, &[("mcp-method", "ping"), ("mcp-protocol-version", "2026-07-28")], &message("ping", json!({})));
    assert_eq!(ok.status, 200);
    // Negative: a proxy routes by the headers, so one that disagrees with the body is refused, not guessed.
    let method = bench.rpc_raw(&token, &[("mcp-method", "tools/list")], &message("ping", json!({})));
    assert_eq!((method.status, json_of(&method)["error"]["code"].as_i64()), (400, Some(-32020)));
    let name = bench.rpc_raw(&token, &[("mcp-name", "agent_thread_read")], &message("tools/call", json!({"name": "agent_thread_list", "arguments": {}})));
    assert_eq!((name.status, json_of(&name)["error"]["code"].as_i64()), (400, Some(-32020)));
    let version = bench.rpc_raw(&token, &[("mcp-protocol-version", "1999-01-01")], &message("ping", json!({})));
    assert_eq!((version.status, json_of(&version)["error"]["code"].as_i64()), (400, Some(-32022)));
    assert!(json_of(&version)["error"]["data"]["supported"].as_array().unwrap().contains(&json!("2025-06-18")));
    assert!(bench.fake.calls().is_empty());
}
