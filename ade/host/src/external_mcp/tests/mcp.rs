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
