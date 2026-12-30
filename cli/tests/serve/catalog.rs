use super::*;

#[test]
fn a_session_answers_on_the_cached_catalog_and_leaves_a_removed_model_once_the_lists_arrive() {
    let home = temporary_repository("catalog");
    let api = fake_api(vec![reply(&[text("Early.")], "end_turn"), reply(&[text("Late.")], "end_turn")]);
    let cache = home.dir.join(".agents/cache");
    std::fs::create_dir_all(&cache).unwrap();
    let removed = json!({"provider":"anthropic","id":"claude-gone","name":"Gone","context_window":200000,"max_tokens":8192,"accounts":["test"],"price":null,"async_tools":false,"default_effort":null,"efforts":[],"speeds":[],"cyber":[]});
    std::fs::write(cache.join("models.json"), json!([removed]).to_string()).unwrap();
    // The lists are complete only with OpenRouter's rates, which this server holds back.
    let rates = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", rates.local_addr().unwrap());
    let server = start_command(&home, local_agent(&home, &api).env("OPENROUTER_BASE_URL", base).args(["serve", "--ask", "--model", "claude-gone"]));
    let (held, _) = rates.accept().unwrap();

    let (mut window, opening) = Window::managed(&server.socket, None);
    assert_eq!(option(opening.last().unwrap(), "model").unwrap()["currentValue"], "claude-gone");
    window.send(&json!({"id":1,"prompt":[text("Before the lists.")]}));
    window.until(|line| line["turn"] == "end");
    assert_eq!(api.requests.recv_timeout(WAIT).unwrap()["model"], "claude-gone");

    drop((held, rates));
    let moved = window.until(|line| option(line, "model").is_some_and(|model| model["currentValue"] == "claude-haiku-9"));
    assert!(json!(moved).to_string().contains("claude-gone is not on any account's model list; using claude-haiku-9."), "{moved:?}");
    window.send(&json!({"id":2,"prompt":[text("After the lists.")]}));
    window.until(|line| line["turn"] == "end");
    assert_eq!(api.requests.recv_timeout(WAIT).unwrap()["model"], "claude-haiku-9");
}
