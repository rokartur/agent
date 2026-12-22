//! Plugin summaries belong only to unrestricted local windows, after live.
use super::*;

fn orchard(home: &Home) {
    let dir = home.dir.join(".agents/plugins/orchard");
    std::fs::create_dir_all(&dir).unwrap();
    let account = json!({"name":"Local pool","type":"oauth","access":"fixture-local","refresh":"unused-fixture","expires":u64::MAX,"accountId":"fixture-account"});
    std::fs::write(home.dir.join(".agents/accounts.json"), json!({"anthropic":[account]}).to_string()).unwrap();
    let manifest = json!({"version":"1.0.0","command":["sh","demo.sh"],"commands":[{"name":"orchard"}]});
    std::fs::write(dir.join("plugin.json"), manifest.to_string()).unwrap();
    std::fs::write(
        dir.join("demo.sh"),
        r#"while read -r line; do
    case "$line" in
      *'"method":"command"'*)
        id=$(printf '%s\n' "$line" | sed 's/.*"id":\([0-9]*\).*/\1/')
        case "$line" in
          *'"args":"clear"'*)
            echo '{"method":"ui.setStatus","params":{"text":null}}'
            echo '{"method":"ui.setAccountLabels","params":{"labels":{}}}';;
          *'"args":"private"'*)
            echo '{"method":"ui.setStatus","params":{"text":[{"text":"sk-"},{"text":"secret-value"}]}}'
            echo '{"method":"ui.setStatus","params":{"text":"id 45678901-23ab-4cde-8fed-1234567890ab"}}'
            echo '{"method":"ui.setAccountLabels","params":{"labels":{"fixture-account":"API_KEY=never-return-this"}}}'
            echo '{"method":"ui.setStatus","params":{"text":"fixture-account"}}';;
          *)
            echo '{"method":"ui.setStatus","params":{"text":[{"text":"5h "},{"text":"18%","tone":"ok"},{"text":" 53%","tone":"warn"},{"text":" 95%","tone":"error"}]}}'
            echo '{"method":"ui.setAccountLabels","params":{"labels":{"fixture-account":"Pear","unknown-id":"Missing account"}}}';;
        esac
        printf '%s\n' '{"id":'"$id"',"result":{"text":"Applied"}}';;
    esac
done"#,
    )
    .unwrap();
}

fn act(window: &mut Window, text: &str) -> Vec<Value> {
    let events = window.control(json!({"id":8,"method":"command","text":text}));
    assert_eq!(events.last().unwrap()["control"]["result"]["text"], "Applied");
    events
}

fn status(events: &[Value]) -> Vec<&Value> {
    let mut result = Vec::new();
    for frame in events.iter().filter(|line| line.get("plugin_status").is_some()) {
        assert_eq!(frame.as_object().unwrap().len(), 1);
        for hidden in ["fixture-account", "unknown-id", "API_KEY", "never-return-this", "secret-value", "45678901-23ab", "Missing account"] {
            assert!(!frame.to_string().contains(hidden));
        }
        result.push(&frame["plugin_status"]);
    }
    result
}

#[test]
fn the_current_status_and_labels_are_replaced_without_ids_secrets_or_history() {
    let home = temporary_repository("status");
    orchard(&home);
    let api = fake_api(vec![]);
    let server = start(&home, &api, &["--ask"]);
    let (mut owner, _) = Window::extended(&server.socket, "plugin_status");
    let (mut old, _) = Window::extended(&server.socket, "plugin_panels");
    let current = json!([{"plugin":"orchard","parts":[{"text":"5h ","tone":""},{"text":"18%","tone":"ok"},{"text":" 53%","tone":"warn"},{"text":" 95%","tone":"error"}],
        "labels":[{"provider":"anthropic","account":"Local pool","label":"Pear"}]}]);
    assert_eq!(status(&act(&mut owner, "/orchard")).last(), Some(&&current));
    assert!(status(&act(&mut old, "/orchard")).is_empty());
    let (mut second, mut first) = Window::extended(&server.socket, "plugin_status");
    first.extend(second.control(json!({"method":"command","id":9,"text":"/session"})));
    let live = first.iter().position(|line| line["live"] == true).unwrap();
    assert!(status(&first[..=live]).is_empty());
    assert_eq!(status(&first[live + 1..]), [&current]);
    assert!(status(&act(&mut owner, "/orchard")).is_empty());
    assert_eq!(status(&act(&mut owner, "/orchard clear")).last(), Some(&&json!([])));
    status(&act(&mut owner, "/orchard private"));
    let (mut reconnected, mut events) = Window::extended(&server.socket, "plugin_status");
    events.extend(reconnected.control(json!({"method":"command","id":9,"text":"/session"})));
    assert_eq!(status(&events), [&json!([])]);
    let id = first[1]["session"].as_str().unwrap();
    let journal = std::fs::read_to_string(home.dir.join(format!(".agents/sessions/{id}.jsonl"))).unwrap();
    assert!(!journal.contains("plugin_status") && !journal.contains("Pear") && !journal.contains("95%"));
}

#[test]
fn private_and_mode_limited_windows_cannot_receive_plugin_status() {
    let home = temporary_repository("pstatus");
    orchard(&home);
    let api = fake_api(vec![]);
    for private in [false, true] {
        let server = start(&home, &api, if private { &["--no-session", "--ask"] } else { &["--ask"] });
        let writer = UnixStream::connect(&server.socket).unwrap();
        writer.set_read_timeout(Some(WAIT)).unwrap();
        let mut window = Window { lines: BufReader::new(writer.try_clone().unwrap()).lines(), writer };
        let mut hello = json!({"protocol":5,"capabilities":["events","session_controls","mode_limit","plugin_status"]});
        if !private {
            hello["max_mode"] = json!("full-access");
        }
        window.send(&hello);
        let mut events = window.until(|line| option(line, "model").is_some());
        if !private {
            assert_eq!(events[0]["capabilities"], json!(["events", "session_controls", "mode_limit"]));
        }
        events.extend(act(&mut window, "/orchard"));
        events.extend(window.control(json!({"method":"command","id":9,"text":"/session"})));
        assert!(status(&events).is_empty());
    }
}
