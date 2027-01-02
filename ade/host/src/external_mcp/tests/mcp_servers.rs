//! Who is offered the tool that changes MCP servers, and what it hands the app.

use super::*;

fn call(bench: &Bench, client: &Client, name: &str, arguments: Value) -> Value {
    match super::super::tools::call(&bench.shared, &bench.fake, client, &json!({"name": name, "arguments": arguments})) {
        Ok(answer) => answer,
        Err(_) => panic!("{name} is not a tool"),
    }
}

#[test]
fn only_full_access_or_a_thread_reaches_a_change_of_mcp_servers() {
    let bench = bench();
    bench.fake.paired(OPERATE);
    let limited = bench.fake.clients().remove(0);
    let full = Client { max_mode: "full-access".into(), ..limited.clone() };
    let thread = Client { id: "session/s1".into(), ..limited.clone() };
    let change = json!({"name": "db", "server": {"command": "npx"}});
    let refused = call(&bench, &limited, "agent_mcp_server_update", change.clone());
    assert_eq!((&refused["isError"], &refused["structuredContent"]["code"]), (&json!(true), &json!("capability_denied")));
    assert!(bench.fake.calls().is_empty());
    for client in [&full, &thread] {
        assert_eq!(call(&bench, client, "t3_mcp_server_update", change.clone())["isError"], false);
        assert_eq!(bench.fake.calls().pop().unwrap(), ("mcp_server_update".to_string(), change.clone()));
    }
    assert_eq!(call(&bench, &limited, "t3_mcp_servers_read", json!({"projectId": "/projects/web"}))["isError"], false);
    // A forgotten server is not the null that removes one, and nobody says for themselves who asks.
    for wrong in [json!({"name": "db"}), json!({"name": "db", "server": null, "asker": {"thread": "", "max_mode": ""}})] {
        assert_eq!(call(&bench, &thread, "agent_mcp_server_update", wrong)["structuredContent"]["code"], "invalid_request");
    }
}
