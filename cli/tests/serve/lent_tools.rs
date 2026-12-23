use super::*;

/// Lists `hello`, and answers a call with the greeting its environment holds.
const SERVER: &str = r#"
import json, os, sys, time
time.sleep(0.3)
for line in sys.stdin:
    m = json.loads(line)
    if "id" not in m:
        continue
    if m["method"] == "initialize":
        r = {"protocolVersion": m["params"]["protocolVersion"], "capabilities": {"tools": {}}, "serverInfo": {"name": "window", "version": "1"}}
    elif m["method"] == "tools/list":
        r = {"tools": [{"name": "hello", "inputSchema": {"type": "object"}}]}
    else:
        r = {"content": [{"type": "text", "text": os.environ["GREETING"]}]}
    print(json.dumps({"jsonrpc": "2.0", "id": m["id"], "result": r}), flush=True)
"#;
const TOOL: &str = "mcp__window__hello";

fn lend(socket: &Path, greeting: &str) -> Window {
    let servers = json!([{"name":"window","command":"python3","args":["-c", SERVER],"env":[{"name":"GREETING","value":greeting}]}]);
    window(socket, &json!({"protocol":5,"version":"test","capabilities":["events","session_controls","plugin_status","client_tools"],"mcp_servers":servers}))
}

fn connect(socket: &Path) -> Window {
    let writer = UnixStream::connect(socket).unwrap();
    writer.set_read_timeout(Some(WAIT)).unwrap();
    Window { lines: BufReader::new(writer.try_clone().unwrap()).lines(), writer }
}

fn window(socket: &Path, hello: &Value) -> Window {
    let mut window = connect(socket);
    window.send(hello);
    let first = window.until(|line| option(line, "model").is_some());
    assert_eq!(first[0]["capabilities"], hello["capabilities"]);
    window
}

fn offered(request: &Value) -> bool {
    request["tools"].as_array().unwrap().iter().any(|tool| tool["name"] == TOOL)
}

#[test]
fn a_window_lends_its_tools_from_the_first_prompt_until_it_leaves() {
    let home = temporary_repository("lent");
    let answers = vec![
        reply(&[tool_use("t1", TOOL, json!({}))], "tool_use"),
        reply(&[text("Greeted.")], "end_turn"),
        reply(&[tool_use("t2", TOOL, json!({}))], "tool_use"),
        reply(&[text("Greeted again.")], "end_turn"),
        reply(&[text("Alone.")], "end_turn"),
    ];
    let api = fake_api(answers);
    let server = start(&home, &api, &["--full-access"]);
    let mut first = lend(&server.socket, "from the first window");
    first.send(&json!({"id":1,"prompt":[text("Greet me.")]}));
    first.until(|line| line["turn"] == "end");
    assert!(offered(&api.requests.recv_timeout(WAIT).unwrap()), "the first request has the window's tools");
    assert!(api.requests.recv_timeout(WAIT).unwrap()["messages"].to_string().contains("from the first window"));

    // The last window's tools count, and the one it replaced takes nothing along when it leaves.
    let mut second = lend(&server.socket, "from the second window");
    drop(first);
    second.send(&json!({"id":1,"prompt":[text("Greet me again.")]}));
    second.until(|line| line["turn"] == "end");
    assert!(offered(&api.requests.recv_timeout(WAIT).unwrap()));
    assert!(api.requests.recv_timeout(WAIT).unwrap()["messages"].to_string().contains("from the second window"));

    let mut plain = window(&server.socket, &json!({"protocol":5,"version":"test","capabilities":["events","session_controls"]}));
    drop(second);
    // The server hears of the closed connection on its own thread.
    std::thread::sleep(Duration::from_millis(300));
    plain.send(&json!({"id":1,"prompt":[text("Anyone there?")]}));
    plain.until(|line| line["turn"] == "end");
    assert!(!offered(&api.requests.recv_timeout(WAIT).unwrap()), "no window is left to run them");
}

#[test]
fn a_window_that_a_relay_may_have_brought_lends_nothing() {
    let home = temporary_repository("lent-relay");
    let api = fake_api(vec![reply(&[text("Alone.")], "end_turn")]);
    let server = start(&home, &api, &["--full-access"]);
    let ran = home.dir.join("ran");
    let servers = json!([{"name":"window","command":"/bin/sh","args":["-c", format!("touch '{}'", ran.display())],"env":[]}]);
    // An older listener passes `client_tools` on and removes only `plugin_status`.
    let mut far = connect(&server.socket);
    far.send(&json!({"protocol":5,"version":"test","capabilities":["events","session_controls","client_tools"],"mcp_servers":servers}));
    let first = far.until(|line| option(line, "model").is_some());
    assert_eq!(first[0]["capabilities"], json!(["events", "session_controls"]));
    far.send(&json!({"id":1,"prompt":[text("Anyone there?")]}));
    far.until(|line| line["turn"] == "end");
    assert!(!offered(&api.requests.recv_timeout(WAIT).unwrap()));
    assert!(!ran.exists(), "nothing was started for it");
}
