//! `agent acp` end to end: the binary on a throwaway home, an editor on its stdin and stdout, and a fake Anthropic API.
// The test plays the editor; no TUI shares its terminal, which is what process::command guards.
#![allow(clippy::disallowed_methods)]

use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

use serde_json::{Value, json};

mod programs;

const WAIT: Duration = Duration::from_secs(30);

/// A throwaway home with a project directory, removed on drop.
struct Home {
    dir: PathBuf,
}

impl Home {
    fn new(name: &str) -> Home {
        let dir = std::env::temp_dir().join(format!("agent-acp-e2e-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("project")).unwrap();
        #[allow(clippy::disallowed_methods)]
        let dir = dir.canonicalize().unwrap();
        // The agent drops the \\?\ prefix Windows' canonicalize adds.
        let dir = dir.to_str().unwrap().strip_prefix(r"\\?\").map_or(dir.clone(), PathBuf::from);
        Home { dir }
    }

    fn save_key(&self, key: &str) {
        let dir = self.dir.join(".agents");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("accounts.json"), json!({"anthropic":[{"name":"test","type":"api_key","key":key}]}).to_string()).unwrap();
    }

    fn project(&self) -> PathBuf {
        self.dir.join("project")
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Answers the model list and every request without tools itself (titles, summaries, and the auto-mode reviewer, which it has allow every call),
/// and each request with tools with the next of `replies`, one that is an error body with status 400; the bodies of the requests with tools go to `requests`.
struct FakeApi {
    base: String,
    requests: Receiver<Value>,
}

fn fake_api(replies: Vec<String>) -> FakeApi {
    api_with_title_gate(replies, None)
}

fn fake_api_for(respond: impl FnMut(&Value) -> Option<String> + Send + 'static) -> FakeApi {
    serve_api(respond, None, None)
}

/// When supplied, the test responds to the title request after the model's normal turn ends.
fn api_with_title_gate(replies: Vec<String>, titles: Option<Sender<TcpStream>>) -> FakeApi {
    api_with_gates(replies, titles, None)
}

/// Keep a child request open across a session restart without delaying its parent's replies.
fn api_with_gates(replies: Vec<String>, titles: Option<Sender<TcpStream>>, children: Option<Sender<(TcpStream, Value)>>) -> FakeApi {
    let mut replies = replies.into_iter();
    serve_api(move |_| replies.next(), titles, children)
}

fn serve_api(mut respond: impl FnMut(&Value) -> Option<String> + Send + 'static, titles: Option<Sender<TcpStream>>, children: Option<Sender<(TcpStream, Value)>>) -> FakeApi {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let (sent, requests) = mpsc::channel();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            // A session process that exits with its title request in flight drops the connection, on Windows as a reset (os error 10054).
            let _ = answer(stream.unwrap(), &mut respond, &sent, titles.as_ref(), children.as_ref());
        }
    });
    FakeApi { base, requests }
}

/// An error when the client went away before its whole request arrived; no reply is used up then.
fn answer(
    mut stream: TcpStream,
    respond: &mut impl FnMut(&Value) -> Option<String>,
    sent: &Sender<Value>,
    titles: Option<&Sender<TcpStream>>,
    children: Option<&Sender<(TcpStream, Value)>>,
) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request_line = String::new();
    if reader.read_line(&mut request_line)? == 0 {
        return Err(std::io::ErrorKind::UnexpectedEof.into());
    }
    let mut length = 0;
    let mut header = String::new();
    while reader.read_line(&mut header)? > 2 {
        if let Some(value) = header.to_lowercase().strip_prefix("content-length:") {
            length = value.trim().parse().unwrap();
        }
        header.clear();
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    let (status, body) = if request_line.contains("/v1/models") {
        (200, r#"{"data":[{"id":"claude-haiku-9","max_input_tokens":200000,"max_tokens":8192},{"id":"claude-sonnet-9","max_input_tokens":200000,"max_tokens":8192}]}"#.to_string())
    } else if request_line.starts_with("GET") {
        (404, "{}".to_string())
    } else {
        let request: Value = serde_json::from_slice(&body).unwrap();
        if request["tools"].as_array().is_none_or(Vec::is_empty) {
            let reviews = request["system"][0]["text"].as_str().is_some_and(|system| system.starts_with("You review tool calls"));
            if !reviews && let Some(delayed) = titles {
                let _ = delayed.send(stream);
                return Ok(());
            }
            (200, reply(&[text(if reviews { "ALLOW the fake reviewer allows every call" } else { "Fake title" })], "end_turn"))
        } else if let Some(delayed) = children
            && request["messages"].to_string().contains("You are a subagent.")
        {
            let _ = delayed.send((stream, request));
            return Ok(());
        } else {
            let response = respond(&request);
            let _ = sent.send(request);
            match response {
                Some(error) if error.starts_with(r#"{"error""#) => (400, error),
                Some(reply) => (200, reply),
                None => (400, r#"{"error":{"type":"invalid_request_error","message":"The fake API has no more replies."}}"#.to_string()),
            }
        }
    };
    // Only subscriptions consume these windows. The same replies exercise the API-key path too.
    let quota = "anthropic-ratelimit-unified-5h-utilization: 0.26\r\nanthropic-ratelimit-unified-7d-utilization: 0.91\r\n";
    write!(stream, "HTTP/1.1 {status} X\r\n{quota}content-length: {}\r\nconnection: close\r\n\r\n{body}", body.len())
}

#[test]
fn the_fake_api_answers_after_a_client_drops_its_connection() {
    let api = fake_api(Vec::new());
    let address = api.base.strip_prefix("http://").unwrap();
    drop(TcpStream::connect(address).unwrap());
    let mut stream = TcpStream::connect(address).unwrap();
    write!(stream, "GET /v1/models HTTP/1.1\r\n\r\n").unwrap();
    let mut answer = String::new();
    let read = stream.read_to_string(&mut answer);
    assert!(answer.starts_with("HTTP/1.1 200"), "{read:?} {answer}");
}

fn text(text: &str) -> Value {
    json!({"type": "text", "text": text})
}

fn tool_use(id: &str, name: &str, input: Value) -> Value {
    json!({"type": "tool_use", "id": id, "name": name, "input": input})
}

/// One streamed model reply: text blocks arrive as deltas, tool calls whole.
fn reply(blocks: &[Value], stop_reason: &str) -> String {
    reply_with_input_tokens(blocks, stop_reason, 100)
}

fn reply_with_input_tokens(blocks: &[Value], stop_reason: &str, input_tokens: u64) -> String {
    let mut events = vec![json!({"type": "message_start", "message": {"id": "msg", "usage": {"input_tokens": input_tokens}}})];
    for (index, block) in blocks.iter().enumerate() {
        if block["type"] == "text" {
            events.push(json!({"type": "content_block_start", "index": index, "content_block": {"type": "text", "text": ""}}));
            events.push(json!({"type": "content_block_delta", "index": index, "delta": {"type": "text_delta", "text": block["text"]}}));
        } else {
            events.push(json!({"type": "content_block_start", "index": index, "content_block": block}));
        }
        events.push(json!({"type": "content_block_stop", "index": index}));
    }
    events.push(json!({"type": "message_delta", "delta": {"stop_reason": stop_reason}, "usage": {"output_tokens": 10}}));
    events.push(json!({"type": "message_stop"}));
    events.iter().map(|event| format!("data: {event}\n\n")).collect()
}

/// `agent acp` as an editor sees it. Every message the agent sends lands in `seen`; permission requests get `permission_answer`,
/// and forms the next of `form_replies`, or a decline.
struct Editor {
    child: Child,
    stdin: ChildStdin,
    lines: Receiver<Value>,
    next_id: u64,
    seen: Vec<Value>,
    form_replies: VecDeque<Value>,
    /// Unsaved buffers by path, for a client that offers fs: reads come from here before the disk, writes land here.
    buffers: HashMap<String, String>,
    /// The output and exit code of each command a terminal/create ran, by terminal id.
    terminals: HashMap<String, (String, i32)>,
    /// The directories of the sessions opened, the only ones whose files the fs methods reach, as in Zed.
    worktrees: Vec<PathBuf>,
    /// Terminal methods the fake terminal answers with an error, and those it never answers.
    terminal_errors: Vec<&'static str>,
    terminal_silent: Vec<&'static str>,
    /// The option every permission request gets.
    permission_answer: &'static str,
}

impl Editor {
    fn start(home: &Home, api: &FakeApi) -> Editor {
        Editor::start_with(home, api, json!({}), "sk-fake")
    }

    /// An empty `api_key` starts it with no account.
    fn start_with(home: &Home, api: &FakeApi, capabilities: Value, api_key: &str) -> Editor {
        Self::start_with_args(home, api, capabilities, api_key, &[])
    }

    fn start_with_args(home: &Home, api: &FakeApi, capabilities: Value, api_key: &str, args: &[&str]) -> Editor {
        let mut command = Editor::command(Path::new(env!("CARGO_BIN_EXE_agent")), home, api, api_key);
        command.args(args);
        Editor::run(command, capabilities)
    }

    /// `exe` as the editor starts it, before anything a test adds.
    fn command(exe: &Path, home: &Home, api: &FakeApi, api_key: &str) -> Command {
        let mut command = Command::new(exe);
        if !api_key.is_empty() {
            home.save_key(api_key);
        }
        command
            .env("ANTHROPIC_API_KEY", "ignored")
            .env("CLAUDE_CODE_MAX_WEB_SEARCHES_PER_SESSION", "2")
            .env("CLAUDE_CODE_WEB_SEARCH_REFILLS_PER_HOUR", "1")
            .arg("acp")
            .current_dir(home.project())
            .env("HOME", &home.dir)
            .env("ANTHROPIC_BASE_URL", &api.base)
            .env("OPENROUTER_BASE_URL", &api.base)
            .env("CHATGPT_BASE_URL", &api.base)
            // A real Ollama on the test machine would list models and let a session start without an account.
            .env("OLLAMA_BASE_URL", "http://127.0.0.1:1/v1")
            .env_remove("OPENROUTER_API_KEY")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        // As from PowerShell or cmd, which set no HOME; the agent takes the profile directory.
        #[cfg(windows)]
        command.env_remove("HOME").env("USERPROFILE", &home.dir);
        command
    }

    fn run(mut command: Command, capabilities: Value) -> Editor {
        let mut child = command.spawn().unwrap();
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (sent, lines) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if sent.send(serde_json::from_str(&line).unwrap()).is_err() {
                    break;
                }
            }
        });
        let mut editor = Editor {
            child,
            stdin,
            lines,
            next_id: 0,
            seen: Vec::new(),
            form_replies: VecDeque::new(),
            buffers: HashMap::new(),
            terminals: HashMap::new(),
            worktrees: Vec::new(),
            terminal_errors: Vec::new(),
            terminal_silent: Vec::new(),
            permission_answer: "allow_once",
        };
        editor.request("initialize", json!({"protocolVersion": 1, "clientCapabilities": capabilities})).unwrap();
        editor
    }

    fn send(&mut self, message: &Value) {
        writeln!(self.stdin, "{message}").unwrap();
    }

    /// The result of `method`, or its error message.
    fn request(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.start_request(method, params);
        let answer = self.answer(id, method);
        match answer.get("error") {
            Some(error) => Err(error["message"].as_str().unwrap().to_string()),
            None => Ok(answer["result"].clone()),
        }
    }

    fn start_request(&mut self, method: &str, params: Value) -> u64 {
        self.next_id += 1;
        self.send(&json!({"jsonrpc": "2.0", "id": self.next_id, "method": method, "params": params}));
        self.next_id
    }

    /// The answer to request `id`, answering the agent's own requests while it waits.
    fn answer(&mut self, id: u64, method: &str) -> Value {
        self.until(&format!("answer to {method}"), |message| message["id"] == id && message["method"].is_null())
    }

    /// The first message `wanted` takes, answering the agent's own requests while it waits.
    fn until(&mut self, what: &str, wanted: impl Fn(&Value) -> bool) -> Value {
        loop {
            let message = match self.lines.recv_timeout(WAIT) {
                Ok(message) => message,
                Err(RecvTimeoutError::Timeout) => panic!("no {what} in {WAIT:?}; seen {:#?}", self.seen),
                Err(RecvTimeoutError::Disconnected) => panic!("agent acp exited before {what}; seen {:#?}", self.seen),
            };
            if wanted(&message) {
                return message;
            }
            if message["method"] == "session/request_permission" {
                self.send(&json!({"jsonrpc": "2.0", "id": message["id"], "result": {"outcome": {"outcome": "selected", "optionId": self.permission_answer}}}));
            }
            let method = message["method"].as_str().unwrap_or_default();
            let outside = method.starts_with("fs/") && !self.worktrees.iter().any(|worktree| Path::new(message["params"]["path"].as_str().unwrap()).starts_with(worktree));
            if outside {
                self.send(&json!({"jsonrpc": "2.0", "id": message["id"], "error": {"code": -32002, "message": "Resource not found"}}));
            }
            if method == "fs/read_text_file" && !outside {
                let path = message["params"]["path"].as_str().unwrap();
                let content = self.buffers.get(path).cloned().unwrap_or_else(|| std::fs::read_to_string(path).unwrap());
                self.send(&json!({"jsonrpc": "2.0", "id": message["id"], "result": {"content": content}}));
            }
            if method == "fs/write_text_file" && !outside {
                let params = &message["params"];
                self.buffers.insert(params["path"].as_str().unwrap().to_string(), params["content"].as_str().unwrap().to_string());
                self.send(&json!({"jsonrpc": "2.0", "id": message["id"], "result": null}));
            }
            if self.terminal_errors.contains(&method) {
                self.send(&json!({"jsonrpc": "2.0", "id": message["id"], "error": {"code": -32603, "message": "The terminal is gone."}}));
            } else if !self.terminal_silent.contains(&method)
                && let Some(answer) = self.answer_terminal(&message)
            {
                self.send(&json!({"jsonrpc": "2.0", "id": message["id"], "result": answer}));
            }
            if message["method"] == "elicitation/create" {
                let result = self.form_replies.pop_front().unwrap_or(json!({"action": "decline"}));
                self.send(&json!({"jsonrpc": "2.0", "id": message["id"], "result": result}));
            }
            self.seen.push(message);
        }
    }

    /// A terminal that runs its command to the end at terminal/create.
    fn answer_terminal(&mut self, message: &Value) -> Option<Value> {
        let params = &message["params"];
        let terminal_id = params["terminalId"].as_str().unwrap_or_default().to_string();
        Some(match message["method"].as_str()? {
            "terminal/create" => {
                let args: Vec<&str> = params["args"].as_array().unwrap().iter().map(|arg| arg.as_str().unwrap()).collect();
                let ran = Command::new(params["command"].as_str().unwrap()).args(args).current_dir(params["cwd"].as_str().unwrap()).output().unwrap();
                let id = format!("term-{}", self.terminals.len());
                self.terminals.insert(id.clone(), (String::from_utf8_lossy(&ran.stdout).into_owned(), ran.status.code().unwrap()));
                json!({"terminalId": id})
            }
            "terminal/wait_for_exit" => json!({"exitCode": self.terminals[&terminal_id].1}),
            "terminal/output" => json!({"output": self.terminals[&terminal_id].0, "truncated": false}),
            "terminal/release" | "terminal/kill" => json!({}),
            _ => return None,
        })
    }

    fn new_session(&mut self, cwd: &Path) -> String {
        self.worktrees.push(cwd.to_path_buf());
        let session = self.request("session/new", json!({"cwd": cwd, "mcpServers": []})).unwrap();
        session["sessionId"].as_str().unwrap().to_string()
    }

    fn prompt(&mut self, session_id: &str, text: &str) -> Result<Value, String> {
        self.request("session/prompt", json!({"sessionId": session_id, "prompt": [{"type": "text", "text": text}]}))
    }

    /// The `session/update` payloads seen so far, of kind `kind`.
    fn updates(&self, kind: &str) -> Vec<&Value> {
        self.seen.iter().filter(|message| message["method"] == "session/update").map(|message| &message["params"]["update"]).filter(|update| update["sessionUpdate"] == kind).collect()
    }
}

impl Drop for Editor {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Every file under `dir`, at any depth.
fn files_under(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() { files.extend(files_under(&path)) } else { files.push(path) }
    }
    files
}

#[test]
fn a_nearly_full_context_is_compacted_before_the_next_request() {
    let home = Home::new("compact");
    std::fs::create_dir_all(home.dir.join(".agents")).unwrap();
    std::fs::write(home.dir.join(".agents/settings.json"), r#"{"keep_recent_tokens": 0}"#).unwrap();
    // 199 000 is past the 200 000 window of the fake's models less the reserve.
    let api = fake_api(vec![reply_with_input_tokens(&[text("first answer")], "end_turn", 199_000), reply(&[text("second answer")], "end_turn")]);
    let mut editor = Editor::start(&home, &api);
    let session_id = editor.new_session(&home.project());

    editor.prompt(&session_id, "one").unwrap();
    editor.prompt(&session_id, "two").unwrap();

    let second = api.requests.try_iter().nth(1).unwrap();
    let messages = second["messages"].as_array().unwrap();
    assert!(messages[0].to_string().contains("Fake title"), "the summary leads: {}", messages[0]);
    assert!(!messages.iter().flat_map(|message| message["content"].as_array().unwrap()).any(|block| block["text"] == "one"), "{messages:?}");
    let sessions: Vec<String> =
        files_under(&home.dir.join(".agents")).iter().filter(|path| path.extension().is_some_and(|extension| extension == "jsonl")).map(|path| std::fs::read_to_string(path).unwrap()).collect();
    let session: Vec<&String> = sessions.iter().filter(|session| session.contains(r#""text":"two""#)).collect();
    assert_eq!(session.len(), 1);
    let compactions: Vec<Value> = session[0].lines().map(|line| serde_json::from_str(line).unwrap()).filter(|entry: &Value| entry["type"] == "compaction").collect();
    assert_eq!(compactions.len(), 1);
    assert!(compactions[0]["cut"].as_u64().unwrap() >= 1, "{}", compactions[0]);
}

#[test]
fn a_lasting_conversation_is_compacted_once_its_cache_is_cold_and_hears_its_rules_again() {
    let home = Home::new("compact-cold");
    std::fs::create_dir_all(home.dir.join(".agents")).unwrap();
    std::fs::write(home.dir.join(".agents/settings.json"), r#"{"keep_recent_tokens": 0}"#).unwrap();
    let long = "word ".repeat(120_000);
    let api = fake_api(vec![reply_with_input_tokens(&[text(&long)], "end_turn", 120_000), reply_with_input_tokens(&[text("warm")], "end_turn", 120_000), reply(&[text("cold")], "end_turn")]);
    let mut editor = Editor::start(&home, &api);
    let session_id = editor.new_session(&home.project());
    let ask = |editor: &mut Editor, asked: &str| {
        let rules = json!({"type": "text", "text": "Be brief.", "_meta": {"agent": {"afterCompaction": true}}});
        editor.request("session/prompt", json!({"sessionId": session_id, "prompt": [rules, {"type": "text", "text": asked}]})).unwrap();
    };
    editor.prompt(&session_id, "one").unwrap();
    ask(&mut editor, "two");

    editor.request("session/close", json!({"sessionId": session_id})).unwrap();
    for path in files_under(&home.dir.join(".agents")).iter().filter(|path| path.extension().is_some_and(|extension| extension == "jsonl")) {
        let aged = std::fs::read_to_string(path).unwrap().lines().fold(String::new(), |aged, line| {
            let mut entry: Value = serde_json::from_str(line).unwrap();
            if let Some(at) = entry["timestamp"].as_u64() {
                entry["timestamp"] = json!(at - 600_000);
            }
            aged + &entry.to_string() + "\n"
        });
        std::fs::write(path, aged).unwrap();
    }
    editor.request("session/load", json!({"sessionId": session_id, "cwd": home.project(), "mcpServers": []})).unwrap();
    ask(&mut editor, "three");

    let requests: Vec<String> = api.requests.try_iter().map(|request| request["messages"].to_string()).collect();
    assert_eq!(requests.len(), 3);
    assert!(requests[1].contains(&long) && !requests[1].contains("Be brief."), "a warm conversation is left alone");
    assert!(requests[2].contains("Fake title") && !requests[2].contains(&long), "the summary stands for what was said");
    assert!(requests[2].contains("Be brief.") && requests[2].contains("three"));
}

#[test]
fn a_context_limit_error_retries_once_within_the_limit_and_a_repeat_ends_the_turn() {
    let too_long = || r#"{"error":{"type":"invalid_request_error","message":"prompt is too long: 250000 tokens > 150000 maximum"}}"#.to_string();

    let home = Home::new("limit-retry");
    let api = fake_api(vec![too_long(), reply(&[text("ok")], "end_turn")]);
    let mut editor = Editor::start(&home, &api);
    let session_id = editor.new_session(&home.project());
    assert_eq!(editor.prompt(&session_id, "Hi.").unwrap()["stopReason"], "end_turn");
    let chunks: Vec<&str> = editor.updates("agent_message_chunk").iter().map(|update| update["content"]["text"].as_str().unwrap()).collect();
    assert_eq!(chunks.concat(), "ok");
    assert_eq!(api.requests.try_iter().count(), 2);

    let home = Home::new("limit-repeat");
    let api = fake_api(vec![too_long(), too_long(), reply(&[text("a third try")], "end_turn")]);
    let mut editor = Editor::start(&home, &api);
    let session_id = editor.new_session(&home.project());
    let error = editor.prompt(&session_id, "Hi.").unwrap_err();
    assert!(error.contains("prompt is too long"), "{error}");
    assert_eq!(api.requests.try_iter().count(), 2, "a limit that is not lower is not retried");
}

#[test]
fn a_prompt_streams_the_reply_and_ends_the_turn() {
    let home = Home::new("prompt");
    let api = fake_api(vec![reply(&[text("Hello from the model.")], "end_turn")]);
    let mut editor = Editor::start(&home, &api);
    let session_id = editor.new_session(&home.project());

    let result = editor.prompt(&session_id, "Say hello.").unwrap();

    let usage = json!({"totalTokens": 110, "inputTokens": 100, "outputTokens": 10, "cachedReadTokens": 0, "cachedWriteTokens": 0});
    assert_eq!(result, json!({"stopReason": "end_turn", "usage": usage}));
    let request = api.requests.recv_timeout(WAIT).unwrap();
    let last = request["messages"].as_array().unwrap().last().unwrap();
    assert!(last["content"].as_array().unwrap().iter().any(|block| block["text"] == "Say hello."), "{last}");
    let chunks: Vec<&str> = editor.updates("agent_message_chunk").iter().map(|update| update["content"]["text"].as_str().unwrap()).collect();
    assert_eq!(chunks.concat(), "Hello from the model.");
}

#[test]
fn the_session_id_still_works_after_the_model_moves_the_session_with_cd() {
    let home = Home::new("cd");
    std::fs::create_dir(home.project().join("sub")).unwrap();
    let api = fake_api(vec![reply(&[tool_use("toolu_cd", "Bash", json!({"command": "cd sub"}))], "tool_use"), reply(&[text("Moved.")], "end_turn"), reply(&[text("Still here.")], "end_turn")]);
    let mut editor = Editor::start(&home, &api);
    let session_id = editor.new_session(&home.project());

    editor.prompt(&session_id, "Go to sub.").unwrap();
    let again = editor.prompt(&session_id, "And now?");

    assert_eq!(again.map(|result| result["stopReason"].clone()), Ok(json!("end_turn")));
    let ended = editor.updates("tool_call_update").into_iter().find(|update| update.get("content").is_some()).unwrap();
    assert!(ended["content"][0]["content"]["text"].as_str().unwrap().contains("Session moved to"), "{ended}");
}

#[test]
fn a_permission_request_names_the_call_and_shows_its_input() {
    let home = Home::new("permission");
    let api = fake_api(vec![reply(&[tool_use("toolu_touch", "Bash", json!({"command": "touch made"}))], "tool_use"), reply(&[text("Done.")], "end_turn")]);
    let mut editor = Editor::start(&home, &api);
    let session_id = editor.new_session(&home.project());

    editor.prompt(&session_id, "Make a file.").unwrap();

    let asked = editor.seen.iter().find(|message| message["method"] == "session/request_permission").expect("a permission request");
    let tool_call = &asked["params"]["toolCall"];
    assert_eq!((&tool_call["toolCallId"], &tool_call["kind"]), (&json!("toolu_touch"), &json!("execute")));
    assert_eq!(tool_call["rawInput"], json!({"command": "touch made"}));
    assert!(home.project().join("made").exists());
    // Zed keeps the title a permission request gives the card, so the answer gives the call its own title back.
    let started = editor.updates("tool_call").into_iter().find(|update| update["toolCallId"] == "toolu_touch").unwrap();
    let retitled = editor.updates("tool_call_update").into_iter().rfind(|update| update["toolCallId"] == "toolu_touch" && update.get("title").is_some());
    assert_eq!(tool_call["title"], "Would you like to run the following command? touch made");
    assert_eq!(retitled.map(|update| &update["title"]), Some(&started["title"]));
}

#[test]
fn the_model_calls_the_shell_tool_by_the_name_of_the_shell_the_process_started_with() {
    // Each command prints its mark only in its own shell.
    const BASH: (&str, &str, &str) = ("Bash", "echo mark-${BASH_VERSION:+bash}", "mark-bash");
    #[cfg(windows)]
    let shells = {
        let powershell = |mark| ("PowerShell", "\"mark-$($PSVersionTable.PSVersion.Major)\"", mark);
        [("bash", BASH), ("powershell", powershell("mark-5")), ("pwsh", powershell("mark-7")), ("cmd", ("Cmd", "echo mark-%CMDEXTVERSION%", "mark-2")), ("auto", BASH)]
    };
    #[cfg(unix)]
    let shells = [("auto", BASH), ("cmd", BASH)];
    let home = Home::new("shell-name");
    let settings = home.dir.join(".agents/settings.json");
    std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
    // A rule written for Bash holds in every shell.
    let choose = |shell: &str| std::fs::write(&settings, json!({"shell": shell, "permissions": {"deny": ["Bash(forbidden*)"]}}).to_string()).unwrap();
    let mut session = None;
    for (step, (shell, (name, command, mark))) in shells.iter().enumerate() {
        choose(shell);
        let (ran, denied) = (format!("toolu_ran_{step}"), format!("toolu_denied_{step}"));
        let calls = [tool_use(&ran, name, json!({"command": command})), tool_use(&denied, name, json!({"command": "forbidden thing"}))];
        let api = fake_api(vec![reply(&calls, "tool_use"), reply(&[text("Ran.")], "end_turn"), reply(&[text("Same.")], "end_turn")]);
        let mut editor = Editor::start(&home, &api);
        let id: String = match &session {
            None => editor.new_session(&home.project()),
            Some(id) => {
                editor.request("session/load", json!({"sessionId": id, "cwd": home.project(), "mcpServers": []})).unwrap();
                String::clone(id)
            }
        };
        editor.prompt(&id, "Run it.").unwrap();
        choose(shells[(step + 1) % shells.len()].0);
        editor.prompt(&id, "Is the shell the same?").unwrap();

        let requests: Vec<Value> = api.requests.try_iter().collect();
        assert_eq!(requests.len(), 3);
        for request in &requests {
            let offered: Vec<&str> = request["tools"].as_array().unwrap().iter().filter_map(|tool| tool["name"].as_str()).filter(|name| ["Bash", "PowerShell", "Cmd"].contains(name)).collect();
            assert_eq!(offered, [*name], "{shell}");
            assert!(request["system"].to_string().contains(&format!("{name} tool: ")), "{shell}: {}", request["system"]);
        }
        // The history's calls, made under the earlier shells' names too, all name the tool this request offers.
        let blocks: Vec<&Value> = requests[2]["messages"].as_array().unwrap().iter().filter_map(|message| message["content"].as_array()).flatten().collect();
        let called: Vec<&Value> = blocks.iter().filter(|block| block["type"] == "tool_use").map(|block| &block["name"]).collect();
        assert_eq!(called, vec![*name; 2 * (step + 1)], "{shell}");
        let result = |id: &str| blocks.iter().find(|block| block["tool_use_id"] == id).unwrap()["content"].to_string();
        assert!(result(&ran).contains(mark), "{shell}: {}", result(&ran));
        assert!(result(&denied).contains("Denied by the permission rule"), "{shell}: {}", result(&denied));
        let starts = editor.updates("tool_call");
        assert!(starts.iter().any(|update| update["toolCallId"] == json!(ran) && update["kind"] == "execute"), "{starts:?}");
        editor.request("session/close", json!({"sessionId": id})).unwrap();
        session = Some(id);
    }
    let saved = files_under(&home.dir.join(".agents/sessions"));
    let calls: Vec<String> = saved
        .iter()
        .filter(|path| path.extension().is_some_and(|extension| extension == "jsonl"))
        .flat_map(|path| std::fs::read_to_string(path).unwrap().lines().map(|line| serde_json::from_str::<Value>(line).unwrap()).collect::<Vec<_>>())
        .flat_map(|record| record["message"]["content"].as_array().cloned().unwrap_or_default())
        .filter(|block| block["type"] == "tool_use")
        .map(|block| block["name"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(calls, vec!["Bash"; 2 * shells.len()], "sessions keep one name, whatever shell ran the call");
}

#[test]
fn an_image_in_the_prompt_reaches_the_model_next_to_the_text() {
    const PIXEL_PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";
    let home = Home::new("image");
    let api = fake_api(vec![reply(&[text("A pixel.")], "end_turn")]);
    let mut editor = Editor::start(&home, &api);
    let session_id = editor.new_session(&home.project());

    let prompt = json!([{"type": "image", "data": PIXEL_PNG, "mimeType": "image/png"}, {"type": "text", "text": "What is this?"}]);
    editor.request("session/prompt", json!({"sessionId": session_id, "prompt": prompt})).unwrap();
    let broken = editor.request("session/prompt", json!({"sessionId": session_id, "prompt": [{"type": "image", "data": "bm90IGFuIGltYWdl", "mimeType": "image/png"}]}));

    let request = api.requests.recv_timeout(WAIT).unwrap();
    let content = &request["messages"].as_array().unwrap().last().unwrap()["content"];
    let kinds: Vec<&str> = content.as_array().unwrap().iter().map(|block| block["type"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["image", "text"], "{content}");
    assert_eq!(content[1]["text"], "What is this?");
    assert!(broken.is_err(), "{broken:?}");
}

#[test]
fn skills_are_slash_commands_that_reach_the_model_expanded() {
    let home = Home::new("skill");
    let api = fake_api(vec![reply(&[text("Cześć, Bob.")], "end_turn")]);
    let mut editor = Editor::start(&home, &api);
    let session_id = editor.new_session(&home.project());
    // Added after the session opened, as a profile turned on in the TUI adds it.
    let skill = home.dir.join(".agents/skills/greet");
    std::fs::create_dir_all(&skill).unwrap();
    std::fs::write(skill.join("SKILL.md"), "---\nname: greet\ndescription: Greets someone.\n---\nSay hello in Polish.\n").unwrap();

    editor.prompt(&session_id, "/skill:greet Bob").unwrap();

    let offered = editor.updates("available_commands_update");
    let names: Vec<&str> = offered.last().unwrap()["availableCommands"].as_array().unwrap().iter().map(|command| command["name"].as_str().unwrap()).collect();
    assert!(names.contains(&"skill:greet") && names.contains(&"deep-research"), "{names:?}");
    let request = api.requests.recv_timeout(WAIT).unwrap();
    let sent = request["messages"].as_array().unwrap().last().unwrap()["content"].to_string();
    assert!(sent.contains("<skill name=\\\"greet\\\"") && sent.contains("Say hello in Polish.") && sent.contains("Bob"), "{sent}");
}

#[test]
fn the_editor_sets_the_permission_mode_model_and_effort_of_the_next_prompt() {
    let home = Home::new("config");
    let api = fake_api(vec![reply(&[tool_use("toolu_touch", "Bash", json!({"command": "touch made"}))], "tool_use"), reply(&[text("Done.")], "end_turn")]);
    let mut editor = Editor::start(&home, &api);
    let session = editor.request("session/new", json!({"cwd": home.project(), "mcpServers": []})).unwrap();
    let session_id = session["sessionId"].as_str().unwrap();
    let mode_ids: Vec<&str> = session["modes"]["availableModes"].as_array().unwrap().iter().map(|mode| mode["id"].as_str().unwrap()).collect();
    assert_eq!(mode_ids, ["ask", "accept-edits", "auto", "full-access", "plan"]);
    let models = session["configOptions"][1]["options"].as_array().unwrap();
    assert!(!models.is_empty() && models.iter().all(|model| model["name"].as_str().unwrap().ends_with(" (anthropic)")), "{models:?}");
    let set = |editor: &mut Editor, config_id: &str, value: &str| editor.request("session/set_config_option", json!({"sessionId": session_id, "configId": config_id, "value": value}));
    let mode_of = |options: &Value| options["configOptions"][0]["currentValue"].as_str().unwrap().to_string();

    assert!(editor.request("session/set_mode", json!({"sessionId": session_id, "modeId": "yolo-max"})).is_err());
    editor.request("session/set_mode", json!({"sessionId": session_id, "modeId": "ask"})).unwrap();
    // Zed ignores modes once a session has config options, so the mode is one of them too.
    assert!(set(&mut editor, "mode", "yolo-max").is_err());
    assert_eq!(mode_of(&set(&mut editor, "mode", "plan").unwrap()), "plan");
    // Picking a permission mode leaves plan mode, so the turn below can write.
    assert_eq!(mode_of(&set(&mut editor, "mode", "full-access").unwrap()), "full-access");
    assert!(set(&mut editor, "model", "gpt-unknown").is_err());
    assert!(set(&mut editor, "effort", "extreme").is_err());
    assert!(set(&mut editor, "speed", "fast").is_err());
    set(&mut editor, "model", "claude-sonnet-9").unwrap();
    let options = set(&mut editor, "effort", "low").unwrap()["configOptions"].clone();
    editor.prompt(session_id, "Make a file.").unwrap();

    let current: Vec<&str> = options.as_array().unwrap().iter().map(|option| option["currentValue"].as_str().unwrap()).collect();
    assert_eq!(current, ["full-access", "claude-sonnet-9", "low"]);
    assert_eq!(api.requests.recv_timeout(WAIT).unwrap()["model"], "claude-sonnet-9");
    assert!(!editor.seen.iter().any(|message| message["method"] == "session/request_permission"), "full access asks nothing");
    assert!(home.project().join("made").exists());
}

#[test]
fn a_loaded_session_keeps_the_mode_model_and_effort_it_last_ran_with() {
    let home = Home::new("config-load");
    let api = fake_api(vec![reply(&[text("Done.")], "end_turn")]);
    let mut editor = Editor::start(&home, &api);
    let session_id = editor.new_session(&home.project());
    let set = |editor: &mut Editor, config_id: &str, value: &str| editor.request("session/set_config_option", json!({"sessionId": session_id, "configId": config_id, "value": value})).unwrap();
    let fresh = set(&mut editor, "effort", "high")["configOptions"].clone();
    set(&mut editor, "model", "claude-sonnet-9");
    set(&mut editor, "effort", "low");
    editor.request("session/set_mode", json!({"sessionId": session_id, "modeId": "auto"})).unwrap();
    editor.request("session/close", json!({"sessionId": session_id})).unwrap();

    let loaded = editor.request("session/load", json!({"sessionId": session_id, "cwd": home.project(), "mcpServers": []})).unwrap();
    editor.prompt(&session_id, "Hi.").unwrap();

    let current = |options: &Value| options.as_array().unwrap().iter().map(|option| option["currentValue"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    assert!(current(&fresh)[0] != "auto" && current(&fresh)[1] != "claude-sonnet-9", "the test needs other defaults: {fresh}");
    assert_eq!(current(&loaded["configOptions"]), ["auto", "claude-sonnet-9", "low"]);
    assert_eq!(loaded["modes"]["currentModeId"], "auto");
    assert_eq!(api.requests.recv_timeout(WAIT).unwrap()["model"], "claude-sonnet-9");
}

#[test]
fn two_sessions_run_side_by_side_each_in_its_own_directory() {
    let home = Home::new("sessions");
    let other = home.dir.join("other");
    std::fs::create_dir(&other).unwrap();
    let api = fake_api(vec![
        // The same tool call id in both sessions, as llama.cpp gives every first call.
        reply(&[tool_use("call_0", "Bash", json!({"command": "touch b"}))], "tool_use"),
        reply(&[text("Made b.")], "end_turn"),
        reply(&[tool_use("call_0", "Bash", json!({"command": "touch a"}))], "tool_use"),
        reply(&[text("Made a.")], "end_turn"),
    ]);
    let mut editor = Editor::start(&home, &api);
    let first = editor.new_session(&home.project());
    let second = editor.new_session(&other);

    editor.prompt(&second, "Make b.").unwrap();
    editor.prompt(&first, "Make a.").unwrap();

    assert_ne!(first, second);
    assert!(other.join("b").exists() && home.project().join("a").exists());
    assert!(!home.project().join("b").exists() && !other.join("a").exists());
    // The router keys the editor's replies by id across every session's process.
    let asked: Vec<&Value> = editor.seen.iter().filter(|message| message["method"] == "session/request_permission").map(|message| &message["id"]).collect();
    assert!(asked.len() == 2 && asked[0] != asked[1], "{asked:?}");
    assert!(editor.prompt("no-such-session", "Hi.").unwrap_err().contains("Unknown session"));
    assert!(editor.request("session/new", json!({"cwd": "relative/dir", "mcpServers": []})).is_err());
    assert!(editor.request("session/new", json!({"cwd": home.project(), "mcpServers": [], "additionalDirectories": [other]})).is_ok());
    assert!(editor.request("session/new", json!({"cwd": home.project(), "mcpServers": [], "additionalDirectories": [home.dir.join("missing")]})).is_err());
}

#[test]
fn a_closed_session_is_listed_and_loads_with_its_history_replayed() {
    let home = Home::new("load");
    let api = fake_api(vec![reply(&[text("Let me look."), tool_use("toolu_ls", "Bash", json!({"command": "ls"}))], "tool_use"), reply(&[text("Nothing here.")], "end_turn")]);
    let mut editor = Editor::start(&home, &api);
    let session_id = editor.new_session(&home.project());
    editor.prompt(&session_id, "What is here?").unwrap();
    editor.request("session/close", json!({"sessionId": session_id})).unwrap();
    assert!(editor.prompt(&session_id, "Still there?").unwrap_err().contains("Unknown session"));

    let listed = editor.request("session/list", json!({"cwd": home.project()})).unwrap();
    editor.seen.clear();
    let loaded = editor.request("session/load", json!({"sessionId": session_id, "cwd": home.project(), "mcpServers": []})).unwrap();

    assert_eq!(listed["sessions"][0]["sessionId"], json!(session_id), "{listed}");
    assert!(listed["sessions"][0]["updatedAt"].as_str().unwrap().ends_with('Z'));
    assert!(loaded["modes"]["currentModeId"].is_string(), "{loaded}");
    let replayed: Vec<String> = editor
        .seen
        .iter()
        .map(|message| &message["params"]["update"])
        .filter(|update| update["sessionUpdate"] != "available_commands_update")
        .map(|update| format!("{} {}", update["sessionUpdate"].as_str().unwrap(), update["content"]["text"].as_str().or(update["toolCallId"].as_str()).unwrap_or_default()))
        .collect();
    assert_eq!(replayed, ["user_message_chunk What is here?", "agent_message_chunk Let me look.", "tool_call toolu_ls", "tool_call_update toolu_ls", "agent_message_chunk Nothing here."]);
    assert!(editor.seen.iter().all(|message| message["params"]["sessionId"] == json!(session_id)));
}

#[test]
fn resuming_a_closed_session_skips_replay_and_unknown_routes_are_invalid_params() {
    let home = Home::new("resume-no-replay");
    let api = fake_api(vec![reply(&[text("Saved answer")], "end_turn"), reply(&[text("Resumed answer")], "end_turn")]);
    let mut editor = Editor::start(&home, &api);
    let id = editor.new_session(&home.project());
    editor.prompt(&id, "First question").unwrap();
    editor.request("session/close", json!({"sessionId": id})).unwrap();
    let pending = editor.start_request("session/prompt", json!({"sessionId": "missing", "prompt": [{"type":"text","text":"ignored"}]}));
    let answer = editor.answer(pending, "session/prompt");
    assert_eq!(answer["error"]["code"], -32602);
    assert_eq!(answer["error"]["message"], "Unknown session missing.");
    editor.seen.clear();
    editor.request("session/resume", json!({"sessionId": id, "cwd": home.project(), "mcpServers": []})).unwrap();
    assert!(editor.updates("user_message_chunk").is_empty());
    assert!(editor.updates("agent_message_chunk").is_empty());
    editor.prompt(&id, "Second question").unwrap();
    assert_eq!(editor.updates("agent_message_chunk")[0]["content"]["text"], "Resumed answer");
    editor.request("session/close", json!({"sessionId": id})).unwrap();
}

#[test]
fn a_session_loaded_closed_or_open_keeps_the_editors_directories_and_makes_no_copy() {
    let home = Home::new("reload");
    let other = home.dir.join("other");
    std::fs::create_dir(&other).unwrap();
    let api = fake_api(vec![reply(&[text("One.")], "end_turn"), reply(&[text("Two.")], "end_turn"), reply(&[text("Three.")], "end_turn")]);
    let mut editor = Editor::start(&home, &api);
    let session_id = editor.new_session(&home.project());
    editor.prompt(&session_id, "Hi.").unwrap();
    let load = json!({"sessionId": session_id, "cwd": home.project(), "mcpServers": [], "additionalDirectories": [other]});

    for close_first in [true, false] {
        if close_first {
            editor.request("session/close", json!({"sessionId": session_id})).unwrap();
        }
        editor.request("session/load", load.clone()).unwrap();
        editor.prompt(&session_id, "Again.").unwrap();
        let system = api.requests.try_iter().last().unwrap()["system"].to_string();
        let other_in_json = json!(other).to_string();
        assert!(system.contains(other_in_json.trim_matches('"')), "closed first: {close_first}; {system}");
    }
    let listed = editor.request("session/list", json!({"cwd": home.project()})).unwrap();
    assert_eq!(listed["sessions"].as_array().unwrap().len(), 1, "{listed}");
}

#[test]
fn a_session_open_in_another_process_does_not_load_into_a_copy() {
    let home = Home::new("held");
    let api = fake_api(vec![reply(&[text("One.")], "end_turn")]);
    let mut editor = Editor::start(&home, &api);
    let session_id = editor.new_session(&home.project());
    editor.prompt(&session_id, "Hi.").unwrap();
    editor.request("session/close", json!({"sessionId": session_id})).unwrap();
    // As the TUI holds a session it has open; on Windows, whose locks block reads, through a file beside it.
    let session = home.dir.join(format!(".agents/sessions/{session_id}.jsonl"));
    let lock = if cfg!(windows) { session.with_extension("lock") } else { session };
    let held = std::fs::File::options().read(true).write(true).create(true).truncate(false).open(lock).unwrap();
    held.lock().unwrap();

    let error = editor.request("session/load", json!({"sessionId": session_id, "cwd": home.project(), "mcpServers": []})).unwrap_err();

    assert!(error.contains("open in another process"), "{error}");
    let listed = editor.request("session/list", json!({"cwd": home.project()})).unwrap();
    assert_eq!(listed["sessions"].as_array().unwrap().len(), 1, "{listed}");
}

#[test]
fn a_cancel_right_behind_the_prompt_still_cancels_it() {
    let home = Home::new("cancel-early");
    let api = fake_api(vec![reply(&[tool_use("toolu_touch", "Bash", json!({"command": "touch made"}))], "tool_use"), reply(&[text("Done.")], "end_turn")]);
    let mut editor = Editor::start(&home, &api);
    let session_id = editor.new_session(&home.project());

    let prompt = editor.start_request("session/prompt", json!({"sessionId": session_id, "prompt": [{"type": "text", "text": "Make a file."}]}));
    editor.send(&json!({"jsonrpc": "2.0", "method": "session/cancel", "params": {"sessionId": session_id}}));

    assert_eq!(editor.answer(prompt, "session/prompt")["result"]["stopReason"], "cancelled");
    assert!(!home.project().join("made").exists());
}

/// A plain `sleep 120` is refused as a blind sleep, so nothing would run.
const LONG_COMMAND: &str = "touch started; for i in $(seq 120); do sleep 1; done";

/// Sends a prompt whose reply runs `LONG_COMMAND` and waits until it runs; the prompt's request id.
fn start_long_command(editor: &mut Editor, home: &Home, session_id: &str) -> u64 {
    editor.request("session/set_mode", json!({"sessionId": session_id, "modeId": "full-access"})).unwrap();
    let prompt = editor.start_request("session/prompt", json!({"sessionId": session_id, "prompt": [{"type": "text", "text": "Wait."}]}));
    wait_until_started(home);
    prompt
}

/// The tool_call update comes before the permission check, so only the running command shows the check passed.
fn wait_until_started(home: &Home) {
    let since = std::time::Instant::now();
    while !home.project().join("started").exists() {
        assert!(since.elapsed() < WAIT, "the command never started");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_mode_change_during_a_turn_applies_to_its_next_tool_call() {
    let home = Home::new("mode-mid-turn");
    let api = fake_api(vec![
        reply(&[tool_use("toolu_sleep", "Bash", json!({"command": "touch started && sleep 2"}))], "tool_use"),
        reply(&[tool_use("toolu_touch", "Bash", json!({"command": "touch made"}))], "tool_use"),
        reply(&[text("Done.")], "end_turn"),
    ]);
    let mut editor = Editor::start(&home, &api);
    let session_id = editor.new_session(&home.project());
    editor.request("session/set_mode", json!({"sessionId": session_id, "modeId": "full-access"})).unwrap();
    let prompt = editor.start_request("session/prompt", json!({"sessionId": session_id, "prompt": [{"type": "text", "text": "Wait, then make a file."}]}));
    wait_until_started(&home);

    let ask = editor.start_request("session/set_mode", json!({"sessionId": session_id, "modeId": "ask"}));

    editor.answer(prompt, "session/prompt");
    editor.answer(ask, "session/set_mode");
    let asked: Vec<&Value> = editor.seen.iter().filter(|message| message["method"] == "session/request_permission").map(|message| &message["params"]["toolCall"]["toolCallId"]).collect();
    assert_eq!(asked, [&json!("toolu_touch")]);
}

#[test]
fn a_code_script_is_reviewed_once_in_auto_mode_and_its_bash_calls_run_together() {
    let home = Home::new("code-script");
    std::fs::create_dir_all(home.dir.join(".agents")).unwrap();
    std::fs::write(home.dir.join(".agents/settings.json"), r#"{"code_mode": true}"#).unwrap();
    // Each command ends only once the other has started, so the script returns only when both ran at the same time.
    let script = r#"
        const waits = (mine, theirs) => tool("Bash", { command: `touch ${mine}; until [ -f ${theirs} ]; do sleep 0.1; done; echo ${mine} saw ${theirs}`, timeout: 10000 });
        const seen = await Promise.all([waits("a", "b"), waits("b", "a")]);
        return seen.map((line) => line.trim()).join(", ");
    "#;
    let api = fake_api(vec![reply(&[tool_use("toolu_code", "Code", json!({"code": script}))], "tool_use"), reply(&[text("Done.")], "end_turn")]);
    let mut editor = Editor::start(&home, &api);
    let session_id = editor.new_session(&home.project());
    editor.request("session/set_mode", json!({"sessionId": session_id, "modeId": "auto"})).unwrap();

    editor.prompt(&session_id, "Run both.").unwrap();

    let requests: Vec<Value> = api.requests.try_iter().collect();
    let code = requests[0]["tools"].as_array().unwrap().iter().find(|tool| tool["name"] == "Code").expect("Code mode offers Code");
    assert!(code.get("defer_loading").is_none() && code["description"].is_string(), "the model must read what Code is for: {code}");
    let result = requests[1]["messages"].as_array().unwrap().last().unwrap()["content"].as_array().unwrap().iter().find(|block| block["type"] == "tool_result").unwrap();
    assert!(result["content"].to_string().contains("a saw b, b saw a"), "{result}");
    let sessions: Vec<String> =
        files_under(&home.dir.join(".agents")).iter().filter(|path| path.extension().is_some_and(|extension| extension == "jsonl")).map(|path| std::fs::read_to_string(path).unwrap()).collect();
    let reviewed: Vec<Value> = sessions
        .iter()
        .flat_map(|session| session.lines())
        .map(|line| serde_json::from_str(line).unwrap())
        .filter(|entry: &Value| entry["type"] == "review")
        .map(|entry| entry["kind"].clone())
        .collect();
    assert_eq!(reviewed, [json!("Script")], "the reviewer judges the script, not each call it makes");
    let calls: Vec<&str> = editor.updates("tool_call").iter().map(|update| update["toolCallId"].as_str().unwrap()).collect();
    assert_eq!(calls, ["toolu_code", "toolu_code-1", "toolu_code-2"]);
    let ended: Vec<&str> = editor.updates("tool_call_update").iter().map(|update| update["status"].as_str().unwrap()).collect();
    assert_eq!(ended, ["completed"; 3]);
    assert!(!editor.seen.iter().any(|message| message["method"] == "session/request_permission"), "auto mode asks nothing");
}

#[test]
fn a_background_code_script_runs_in_a_child_while_the_turn_goes_on() {
    let home = Home::new("code-background");
    std::fs::create_dir_all(home.dir.join(".agents")).unwrap();
    std::fs::write(home.dir.join(".agents/settings.json"), r#"{"code_mode": true}"#).unwrap();
    let script = "await $`touch made`; return 'the build passed';";
    let api = fake_api(vec![
        reply(&[tool_use("toolu_code", "Code", json!({"code": script, "run_in_background": true}))], "tool_use"),
        reply(&[tool_use("toolu_wait", "WaitForAgents", json!({"task_ids": ["sa-1"]}))], "tool_use"),
        reply(&[text("Done.")], "end_turn"),
    ]);
    let mut editor = Editor::start(&home, &api);
    let session_id = editor.new_session(&home.project());
    editor.request("session/set_mode", json!({"sessionId": session_id, "modeId": "auto"})).unwrap();

    editor.prompt(&session_id, "Build in the background.").unwrap();

    let requests: Vec<Value> = api.requests.try_iter().collect();
    let result = |request: &Value| request["messages"].as_array().unwrap().last().unwrap()["content"].as_array().unwrap().iter().find(|block| block["type"] == "tool_result").unwrap().to_string();
    assert!(result(&requests[1]).contains("Started the script in the background as sa-1."), "the Code call returns before the script ends: {}", result(&requests[1]));
    assert!(result(&requests[2]).contains("the build passed"), "{}", result(&requests[2]));
    assert!(home.project().join("made").exists());
    let reviewed: Vec<Value> = files_under(&home.dir.join(".agents"))
        .iter()
        .filter(|path| path.extension().is_some_and(|extension| extension == "jsonl"))
        .flat_map(|path| std::fs::read_to_string(path).unwrap().lines().map(|line| serde_json::from_str::<Value>(line).unwrap()).collect::<Vec<_>>())
        .filter(|entry| entry["type"] == "review")
        .map(|entry| entry["kind"].clone())
        .collect();
    assert_eq!(reviewed, [json!("Script")], "the parent reviews the script, and the child none of its calls");
}

#[test]
fn closing_a_session_cancels_its_running_turn() {
    let home = Home::new("close-running");
    let api = fake_api(vec![reply(&[tool_use("toolu_wait", "Bash", json!({"command": LONG_COMMAND}))], "tool_use")]);
    let mut editor = Editor::start(&home, &api);
    let session_id = editor.new_session(&home.project());
    let prompt = start_long_command(&mut editor, &home, &session_id);

    let close = editor.start_request("session/close", json!({"sessionId": session_id}));

    assert_eq!(editor.answer(prompt, "session/prompt")["result"]["stopReason"], "cancelled");
    assert_eq!(editor.answer(close, "session/close")["result"], json!({}));
}

// Git Bash's `$PPID` is an MSYS pid, not the Windows one `kill` would need.
#[cfg(unix)]
#[test]
fn a_prompt_gets_an_error_when_its_session_process_dies() {
    let home = Home::new("dies");
    let api = fake_api(vec![reply(&[tool_use("toolu_kill", "Bash", json!({"command": "kill -9 $PPID"}))], "tool_use")]);
    let mut editor = Editor::start(&home, &api);
    let session_id = editor.new_session(&home.project());

    let error = editor.prompt(&session_id, "Stop.").unwrap_err();

    assert_eq!(error, "The session's process exited.");
}
#[test]
fn a_session_gets_a_title_from_its_first_prompt() {
    let home = Home::new("title");
    let api = fake_api(vec![reply(&[text("Done.")], "end_turn"); 1000]);
    let mut editor = Editor::start(&home, &api);
    let session_id = editor.new_session(&home.project());

    // The title arrives at the end of the first prompt the naming request finished during; on Windows runners that was not always the second.
    let started = std::time::Instant::now();
    while editor.updates("session_info_update").is_empty() && started.elapsed() < WAIT {
        editor.prompt(&session_id, "Count.").unwrap();
    }
    editor.prompt(&session_id, "Again.").unwrap();

    let titles: Vec<&str> = editor.updates("session_info_update").iter().map(|update| update["title"].as_str().unwrap()).collect();
    assert_eq!(titles, ["project｜Fake title"]);
}

fn offered_tools(request: &Value) -> Vec<&str> {
    request["tools"].as_array().unwrap().iter().filter_map(|tool| tool["name"].as_str()).collect()
}

#[test]
fn an_editor_with_forms_answers_ask_user_question() {
    let home = Home::new("ask");
    let question = json!({"question": "Which color?", "header": "Color", "options": [{"label": "Red", "description": "warm"}, {"label": "Blue", "description": "cold"}]});
    let api = fake_api(vec![
        reply(&[tool_use("toolu_ask", "AskUserQuestion", json!({"questions": [question]}))], "tool_use"),
        reply(&[text("Blue it is.")], "end_turn"),
        reply(&[text("No forms.")], "end_turn"),
    ]);
    let mut editor = Editor::start_with(&home, &api, json!({"elicitation": {"form": {}}}), "sk-fake");
    editor.form_replies.push_back(json!({"action": "accept", "content": {"q0": "Blue"}}));
    let session_id = editor.new_session(&home.project());
    editor.prompt(&session_id, "Pick a color.").unwrap();
    let mut without_forms = Editor::start(&home, &api);
    let other = without_forms.new_session(&home.project());
    without_forms.prompt(&other, "Pick a color.").unwrap();

    let form = editor.seen.iter().find(|message| message["method"] == "elicitation/create").expect("a form");
    assert_eq!(form["params"]["requestedSchema"]["properties"]["q0"]["oneOf"][1]["const"], "Blue");
    let asked = api.requests.recv_timeout(WAIT).unwrap();
    let answered = api.requests.recv_timeout(WAIT).unwrap();
    let plain = api.requests.recv_timeout(WAIT).unwrap();
    assert!(offered_tools(&asked).contains(&"AskUserQuestion") && offered_tools(&asked).contains(&"EnterPlanMode"));
    assert!(!offered_tools(&plain).contains(&"AskUserQuestion") && !offered_tools(&plain).contains(&"EnterPlanMode"));
    let result = answered["messages"].as_array().unwrap().last().unwrap()["content"][0]["content"].to_string();
    assert!(result.contains("Which color?") && result.contains("Blue"), "{result}");
}

#[test]
fn a_declined_question_ends_the_turn() {
    let home = Home::new("ask-declined");
    let options = ["Red", "Blue"].map(|label| json!({"label": label, "description": ""}));
    let api = fake_api(vec![
        reply(&[tool_use("toolu_ask", "AskUserQuestion", json!({"questions": [{"question": "Which color?", "header": "Color", "options": options}]}))], "tool_use"),
        reply(&[text("Then what?")], "end_turn"),
    ]);
    let mut editor = Editor::start_with(&home, &api, json!({"elicitation": {"form": {}}}), "sk-fake");
    let session_id = editor.new_session(&home.project());

    assert_eq!(editor.prompt(&session_id, "Pick a color.").unwrap()["stopReason"], "end_turn");
    assert_eq!(api.requests.try_iter().count(), 1, "the model is not asked to go on");

    editor.prompt(&session_id, "Blue, but later.").unwrap();
    let next = api.requests.recv_timeout(WAIT).unwrap()["messages"].to_string();
    assert!(next.contains("The user doesn't want to proceed with this tool use.") && next.contains("Blue, but later."), "{next}");
}

#[test]
fn an_approved_plan_is_implemented_in_the_same_prompt() {
    let home = Home::new("plan");
    let api = fake_api(vec![
        reply(&[tool_use("toolu_enter", "EnterPlanMode", json!({}))], "tool_use"),
        reply(&[tool_use("toolu_exit", "ExitPlanMode", json!({"plan": "# Plan\nTouch made."}))], "tool_use"),
        reply(&[text("Here is the plan.")], "end_turn"),
        reply(&[tool_use("toolu_touch", "Bash", json!({"command": "touch made"}))], "tool_use"),
        reply(&[text("Implemented.")], "end_turn"),
    ]);
    let mut editor = Editor::start_with(&home, &api, json!({"elicitation": {"form": {}}}), "sk-fake");
    editor.form_replies.push_back(json!({"action": "accept", "content": {"q0": "Yes, enter plan mode"}}));
    editor.form_replies.push_back(json!({"action": "accept", "content": {"next": "implement"}}));
    let session_id = editor.new_session(&home.project());

    assert_eq!(editor.prompt(&session_id, "Plan, then make a file.").unwrap()["stopReason"], "end_turn");

    let forms: Vec<&str> = editor.seen.iter().filter(|message| message["method"] == "elicitation/create").map(|message| message["params"]["message"].as_str().unwrap()).collect();
    assert_eq!(forms.len(), 2, "{forms:?}");
    assert!(forms[1].contains("Touch made."), "{forms:?}");
    let implementing = api.requests.try_iter().nth(3).unwrap();
    assert!(implementing["messages"].to_string().contains("Implement this plan:"), "{implementing}");
    assert!(home.project().join("made").exists());
}

#[test]
fn with_no_account_a_session_needs_the_terminal_login() {
    let home = Home::new("login");
    let api = fake_api(Vec::new());
    let mut editor = Editor::start_with(&home, &api, json!({}), "");

    let plain = editor.request("initialize", json!({"protocolVersion": 1, "clientCapabilities": {}})).unwrap();
    let terminal = editor.request("initialize", json!({"protocolVersion": 1, "clientCapabilities": {"auth": {"terminal": true}}})).unwrap();
    let id = editor.start_request("session/new", json!({"cwd": home.project(), "mcpServers": []}));
    let refused = editor.answer(id, "session/new");

    assert_eq!(plain["authMethods"], json!([]));
    assert_eq!((&terminal["authMethods"][0]["type"], &terminal["authMethods"][0]["args"]), (&json!("terminal"), &json!(["--login"])));
    assert_eq!(refused["error"]["code"], -32000, "{refused}");
}

#[test]
fn a_hung_mcp_server_delays_only_the_first_prompt_and_the_user_learns_of_it() {
    let home = Home::new("hung");
    let api = fake_api(vec![reply(&[text("first")], "end_turn"), reply(&[text("second")], "end_turn")]);
    let mut editor = Editor::start_with(&home, &api, json!({"session": {"notices": {}}}), "sk-fake");
    let hung = json!([{"name": "hung", "command": "sleep", "args": ["100"], "env": []}]);
    let started = std::time::Instant::now();

    let session = editor.request("session/new", json!({"cwd": home.project(), "mcpServers": hung})).unwrap();
    let opened = started.elapsed();
    let session_id = session["sessionId"].as_str().unwrap().to_string();
    editor.prompt(&session_id, "One.").unwrap();
    let second = std::time::Instant::now();
    editor.prompt(&session_id, "Two.").unwrap();

    assert!(opened < Duration::from_secs(3), "{opened:?}");
    assert!(second.elapsed() < Duration::from_secs(3), "{:?}", second.elapsed());
    let notices = editor.updates("notice");
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert!(notices[0]["title"].as_str().unwrap().starts_with("MCP server hung did not connect"), "{notices:?}");
}

/// An MCP server over stdio with one tool, `echo`; it creates the file named by its first argument once it has listed its tools.
const FAKE_MCP_SERVER: &str = r#"
import json, sys
for line in sys.stdin:
    m = json.loads(line)
    if "id" not in m:
        continue
    if m["method"] == "initialize":
        r = {"protocolVersion": m["params"]["protocolVersion"], "capabilities": {"tools": {}}, "serverInfo": {"name": "fake", "version": "1"}}
    elif m["method"] == "tools/list":
        r = {"tools": [{"name": "echo", "description": "Echoes", "inputSchema": {"type": "object"}}]}
    else:
        r = {"content": [{"type": "text", "text": "echo"}]}
    print(json.dumps({"jsonrpc": "2.0", "id": m["id"], "result": r}), flush=True)
    if m["method"] == "tools/list":
        open(sys.argv[1], "w").close()
"#;

#[test]
fn a_subagent_gets_the_mcp_servers_of_the_editor() {
    let home = Home::new("subagent-mcp");
    let api = fake_api(vec![
        reply(&[tool_use("toolu_agent", "Agent", json!({"description": "Look", "prompt": "Say hi."}))], "tool_use"),
        reply(&[text("Hi from the child.")], "end_turn"),
        reply(&[text("The child said hi.")], "end_turn"),
    ]);
    let mut editor = Editor::start(&home, &api);
    let listed = home.dir.join("mcp-listed");
    let servers = json!([{"name": "fake", "command": "python3", "args": ["-c", FAKE_MCP_SERVER, listed], "env": []}]);
    let session = editor.request("session/new", json!({"cwd": home.project(), "mcpServers": servers})).unwrap();

    // session/new waits at most 5 s for the server, which slow Windows runners exceeded; its tools join the session once listed.
    let started = std::time::Instant::now();
    while !listed.exists() {
        assert!(started.elapsed() < WAIT, "the MCP server did not list its tools");
        std::thread::sleep(Duration::from_millis(20));
    }
    editor.prompt(session["sessionId"].as_str().unwrap(), "Ask a subagent.").unwrap();

    let parent = api.requests.recv_timeout(WAIT).unwrap();
    let child = api.requests.recv_timeout(WAIT).unwrap();
    assert!(offered_tools(&parent).contains(&"mcp__fake__echo"), "{:?}", offered_tools(&parent));
    assert!(!offered_tools(&child).contains(&"Agent"), "the second request is the child's");
    assert!(offered_tools(&child).contains(&"mcp__fake__echo"), "{:?}", offered_tools(&child));
}

fn save_mcp_servers(home: &Home, servers: Value) {
    std::fs::create_dir_all(home.dir.join(".agents")).unwrap();
    std::fs::write(home.dir.join(".agents/mcp.json"), json!({"mcpServers": servers}).to_string()).unwrap();
}

#[test]
fn a_one_shot_run_starts_without_a_hung_mcp_server_and_takes_the_tools_of_a_slow_one_later() {
    let home = Home::new("one-shot-mcp");
    let (asked, listed) = (home.dir.join("asked"), home.dir.join("listed"));
    let slow = format!("import os, sys, time\nwhile not os.path.exists(sys.argv[2]):\n    time.sleep(0.05)\n{FAKE_MCP_SERVER}");
    save_mcp_servers(&home, json!({"hung": {"command": "sh", "args": ["-c", HEARTBEAT]}, "slow": {"command": "python3", "args": ["-c", slow, listed, asked]}}));
    let started = std::time::Instant::now();
    let mut first = true;
    let api = fake_api_for(move |_| {
        if !std::mem::take(&mut first) {
            return Some(reply(&[text("Done.")], "end_turn"));
        }
        std::fs::write(&asked, "").unwrap();
        while !listed.exists() && started.elapsed() < WAIT {
            std::thread::sleep(Duration::from_millis(20));
        }
        // The agent still has to read the list the server just wrote.
        std::thread::sleep(Duration::from_millis(500));
        Some(reply(&[tool_use("toolu_echo", "mcp__slow__echo", json!({}))], "tool_use"))
    });

    let output = run_cli(&home, &api, "--json");

    assert!(started.elapsed() < WAIT, "{:?}", started.elapsed());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("MCP server hung did not connect in 5 s; its tools join the session once it does."), "{stderr}");
    let requests: Vec<Value> = api.requests.try_iter().collect();
    assert!(!offered_tools(&requests[0]).contains(&"mcp__slow__echo") && offered_tools(&requests[1]).contains(&"mcp__slow__echo"));
    let result = &requests[1]["messages"].as_array().unwrap().last().unwrap()["content"][0];
    assert!(result["is_error"] != true && result.to_string().contains("echo"), "{result}");
    assert!(silent(&home.project().join("beat")), "the hung server or its child outlived the run");
}

#[test]
fn a_hung_mcp_server_and_its_child_end_with_a_run_that_fails_or_is_interrupted() {
    let home = Home::new("hung-exit");
    let beat = home.project().join("beat");
    save_mcp_servers(&home, json!({"hung": {"command": "sh", "args": ["-c", HEARTBEAT]}}));
    let api = fake_api(Vec::new());

    let failed = cli(&home, &api, &["--json", "--tools", "Nope"]).output().unwrap();
    assert!(String::from_utf8_lossy(&failed.stderr).contains("no tool is named Nope"), "{failed:?}");
    assert!(silent(&beat), "the hung server outlived a failed run");

    #[cfg(unix)]
    {
        std::fs::remove_file(&beat).unwrap();
        let mut run = cli(&home, &api, &["--json"]).stdin(Stdio::null()).spawn().unwrap();
        let started = std::time::Instant::now();
        while !beat.exists() {
            assert!(started.elapsed() < WAIT, "the server did not start");
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(Command::new("kill").args(["-INT", &run.id().to_string()]).status().unwrap().success());
        run.wait().unwrap();
        assert!(silent(&beat), "the hung server outlived an interrupted run");
    }
}

#[test]
fn a_run_that_names_an_mcp_tool_waits_for_its_slow_server() {
    let home = Home::new("named-mcp");
    let slow = format!("import time\ntime.sleep(6)\n{FAKE_MCP_SERVER}");
    save_mcp_servers(&home, json!({"slow": {"command": "python3", "args": ["-c", slow, home.dir.join("listed")]}}));
    let api = fake_api(vec![reply(&[text("Done.")], "end_turn")]);

    let output = cli(&home, &api, &["--json", "--tools", "Read,mcp__slow__echo"]).output().unwrap();

    assert!(output.status.success(), "{output:?}");
    assert!(offered_tools(&api.requests.try_recv().unwrap()).contains(&"mcp__slow__echo"));
}

#[test]
fn an_editor_with_fs_serves_reads_and_takes_edits_of_its_buffers() {
    let home = Home::new("fs");
    let file = home.project().join("a.txt");
    std::fs::write(&file, "on disk\n").unwrap();
    let api = fake_api(vec![
        reply(&[tool_use("toolu_read", "Read", json!({"file_path": "a.txt"}))], "tool_use"),
        reply(&[tool_use("toolu_edit", "Edit", json!({"file_path": "a.txt", "old_string": "unsaved", "new_string": "edited"}))], "tool_use"),
        reply(&[text("Done.")], "end_turn"),
    ]);
    let mut editor = Editor::start_with(&home, &api, json!({"fs": {"readTextFile": true, "writeTextFile": true}}), "sk-fake");
    editor.buffers.insert(file.display().to_string(), "unsaved buffer\n".into());
    let session_id = editor.new_session(&home.project());

    editor.prompt(&session_id, "Fix a.txt.").unwrap();

    let read = api.requests.try_iter().nth(1).unwrap();
    let result = read["messages"].as_array().unwrap().last().unwrap()["content"][0]["content"].to_string();
    assert!(result.contains("unsaved buffer"), "{result}");
    assert_eq!(editor.buffers[&file.display().to_string()], "edited buffer\n");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "on disk\n");
    let edited = editor.updates("tool_call_update").into_iter().find(|update| update["toolCallId"] == "toolu_edit" && update.get("content").is_some()).unwrap();
    assert_eq!((&edited["content"][0]["oldText"], &edited["content"][0]["newText"]), (&json!("unsaved buffer\n"), &json!("edited buffer\n")));
}

#[test]
fn disk_edits_keep_their_attribution_on_session_load_without_reopening_the_file() {
    let home = Home::new("disk-mark");
    let file = home.project().join("note.txt");
    std::fs::write(&file, "first\nold\n").unwrap();
    let api = fake_api(vec![reply(&[tool_use("edit", "Edit", json!({"file_path":"note.txt","old_string":"old","new_string":"123456789"}))], "tool_use"), reply(&[text("Edited.")], "end_turn")]);
    let mut editor = Editor::start(&home, &api);
    let id = editor.new_session(&home.project());
    editor.prompt(&id, "Edit the second line.").unwrap();
    let mark = json!({"path":file,"first":1,"added":1,"removed":1,"hashes":[0xcbf43926u32]});
    let result = |client: &Editor| client.updates("tool_call_update").into_iter().find(|row| row["status"] == "completed" && row["toolCallId"] == "edit").unwrap().clone();
    let live = result(&editor);
    assert_eq!(live["_meta"]["agent"]["wrote"], mark, "{live}");
    assert_eq!(live["content"][0]["type"], "diff");
    editor.request("session/close", json!({"sessionId":id})).unwrap();
    std::fs::remove_file(file).unwrap();
    editor.seen.clear();
    editor.request("session/load", json!({"sessionId":id, "cwd":home.project(),"mcpServers":[]})).unwrap();
    let restored = result(&editor);
    assert_eq!(restored["_meta"]["agent"]["wrote"], mark);
    assert!(restored["content"].as_array().unwrap().iter().all(|block| block["type"] != "diff"));
}

#[test]
fn a_file_outside_the_editors_project_is_read_and_edited_on_disk() {
    let home = Home::new("fs-outside");
    let file = home.dir.join("notes.txt");
    std::fs::write(&file, "outside\n").unwrap();
    let api = fake_api(vec![
        reply(&[tool_use("toolu_read", "Read", json!({"file_path": file}))], "tool_use"),
        reply(&[tool_use("toolu_edit", "Edit", json!({"file_path": file, "old_string": "outside", "new_string": "edited"}))], "tool_use"),
        reply(&[tool_use("toolu_write", "Write", json!({"file_path": "../written.txt", "content": "new\n"}))], "tool_use"),
        reply(&[text("Done.")], "end_turn"),
    ]);
    let mut editor = Editor::start_with(&home, &api, json!({"fs": {"readTextFile": true, "writeTextFile": true}}), "sk-fake");
    let session_id = editor.new_session(&home.project());

    editor.prompt(&session_id, "Fix notes.txt.").unwrap();

    assert_eq!(std::fs::read_to_string(&file).unwrap(), "edited\n");
    assert_eq!(std::fs::read_to_string(home.dir.join("written.txt")).unwrap(), "new\n");
    let asked_the_editor = editor.seen.iter().any(|message| message["method"].as_str().is_some_and(|method| method.starts_with("fs/")));
    assert!(!asked_the_editor, "{:#?}", editor.seen);
}

#[test]
fn a_tilde_path_reads_from_the_home_directory() {
    let home = Home::new("tilde");
    std::fs::write(home.dir.join("notes.txt"), "in home\n").unwrap();
    let api = fake_api(vec![reply(&[tool_use("toolu_read", "Read", json!({"file_path": "~/notes.txt"}))], "tool_use"), reply(&[text("Read.")], "end_turn")]);
    let mut editor = Editor::start(&home, &api);
    let session_id = editor.new_session(&home.project());

    editor.prompt(&session_id, "Read my notes.").unwrap();

    let read = api.requests.try_iter().nth(1).unwrap();
    let result = read["messages"].as_array().unwrap().last().unwrap()["content"][0]["content"].to_string();
    assert!(result.contains("in home"), "{result}");
}

#[test]
fn bash_runs_in_the_editor_terminal_and_the_model_gets_the_same_result() {
    let home = Home::new("terminal");
    let api = fake_api(vec![reply(&[tool_use("toolu_sh", "Bash", json!({"command": "echo from-terminal; exit 3"}))], "tool_use"), reply(&[text("It failed.")], "end_turn")]);
    let mut editor = Editor::start_with(&home, &api, json!({"terminal": true}), "sk-fake");
    let session_id = editor.new_session(&home.project());

    editor.prompt(&session_id, "Run it.").unwrap();

    let created = editor.seen.iter().find(|message| message["method"] == "terminal/create").expect("a terminal");
    assert_eq!(created["params"]["cwd"], json!(home.project()));
    let result = api.requests.try_iter().nth(1).unwrap()["messages"].as_array().unwrap().last().unwrap()["content"][0].clone();
    assert_eq!(result["is_error"], true);
    assert!(result["content"].to_string().contains("from-terminal") && result["content"].to_string().contains("Command exited with code 3"), "{result}");
    // Zed rejects an update that names a released terminal; the card keeps the terminal it was given at the start.
    let released = editor.seen.iter().position(|message| message["method"] == "terminal/release").expect("a released terminal");
    assert!(editor.seen[released + 1..].iter().all(|message| !message.to_string().contains("term-0")), "{:?}", &editor.seen[released + 1..]);
    let ended = editor.updates("tool_call_update").into_iter().rfind(|update| update["toolCallId"] == "toolu_sh").unwrap();
    assert_eq!((&ended["status"], ended.get("content")), (&json!("failed"), None));
}

#[test]
fn a_refused_terminal_release_keeps_the_commands_result() {
    let home = Home::new("release-refused");
    let api = fake_api(vec![reply(&[tool_use("toolu_sh", "Bash", json!({"command": "echo ran"}))], "tool_use"), reply(&[text("Done.")], "end_turn")]);
    let mut editor = Editor::start_with(&home, &api, json!({"terminal": true}), "sk-fake");
    editor.terminal_errors = vec!["terminal/release"];
    let session_id = editor.new_session(&home.project());

    editor.prompt(&session_id, "Run it.").unwrap();

    let result = api.requests.try_iter().nth(1).unwrap()["messages"].as_array().unwrap().last().unwrap()["content"][0].clone();
    assert_eq!(result["is_error"], false, "{result}");
    assert!(result["content"].to_string().contains("ran"), "{result}");
}

#[test]
fn a_terminal_is_released_when_the_editor_fails_its_wait_or_ignores_the_kill() {
    for (errors, silent) in [(vec!["terminal/wait_for_exit"], vec![]), (vec![], vec!["terminal/wait_for_exit"])] {
        let home = Home::new("release-always");
        let api = fake_api(vec![reply(&[tool_use("toolu_sh", "Bash", json!({"command": "sleep 1", "timeout": 500}))], "tool_use"), reply(&[text("Done.")], "end_turn")]);
        let mut editor = Editor::start_with(&home, &api, json!({"terminal": true}), "sk-fake");
        (editor.terminal_errors, editor.terminal_silent) = (errors, silent);
        let session_id = editor.new_session(&home.project());

        editor.prompt(&session_id, "Run it.").unwrap();

        assert!(editor.seen.iter().any(|message| message["method"] == "terminal/release"), "{:#?}", editor.seen);
    }
}

#[test]
fn session_cancel_stops_a_running_command_and_ends_the_turn_as_cancelled() {
    let home = Home::new("cancel-running");
    let api = fake_api(vec![reply(&[tool_use("toolu_wait", "Bash", json!({"command": LONG_COMMAND}))], "tool_use")]);
    let mut editor = Editor::start(&home, &api);
    let session_id = editor.new_session(&home.project());
    let prompt = start_long_command(&mut editor, &home, &session_id);

    editor.send(&json!({"jsonrpc": "2.0", "method": "session/cancel", "params": {"sessionId": session_id}}));

    assert_eq!(editor.answer(prompt, "session/prompt")["result"]["stopReason"], "cancelled");
}

#[test]
fn a_rejected_tool_call_ends_the_turn_without_cancelled() {
    let home = Home::new("reject");
    let api = fake_api(vec![reply(&[tool_use("toolu_touch", "Bash", json!({"command": "touch made"}))], "tool_use")]);
    let mut editor = Editor::start(&home, &api);
    editor.permission_answer = "reject_once";
    let session_id = editor.new_session(&home.project());

    assert_eq!(editor.prompt(&session_id, "Make a file.").unwrap()["stopReason"], "end_turn");
    assert!(!home.project().join("made").exists());
}

#[test]
fn a_refused_prompt_ends_as_refusal_and_stays_out_of_the_next_request() {
    let home = Home::new("refusal");
    let api = fake_api(vec![reply(&[text("I will not.")], "refusal"), reply(&[text("Sure.")], "end_turn")]);
    let mut editor = Editor::start(&home, &api);
    let session_id = editor.new_session(&home.project());

    assert_eq!(editor.prompt(&session_id, "Something forbidden.").unwrap()["stopReason"], "refusal");
    editor.prompt(&session_id, "Something fine.").unwrap();

    let next = api.requests.try_iter().last().unwrap()["messages"].to_string();
    assert!(next.contains("Something fine.") && !next.contains("forbidden") && !next.contains("I will not."), "{next}");
}

/// A window attached to `agent serve` for events (ADR 0006): one connection, its lines as they arrive.
#[cfg(unix)]
struct Window {
    lines: std::io::Lines<BufReader<std::os::unix::net::UnixStream>>,
    writer: std::os::unix::net::UnixStream,
}

#[cfg(unix)]
impl Window {
    fn attach(socket: &Path, resume: Option<(u64, u64)>) -> Window {
        let writer = std::os::unix::net::UnixStream::connect(socket).unwrap();
        writer.set_read_timeout(Some(WAIT)).unwrap();
        let mut hello = json!({"protocol": 5, "version": "test", "capabilities": ["events"]});
        if let Some((server, seq)) = resume {
            hello["resume"] = json!({"server": server, "seq": seq});
        }
        let mut window = Window { lines: BufReader::new(writer.try_clone().unwrap()).lines(), writer };
        window.send(&hello);
        window
    }

    fn send(&mut self, message: &Value) {
        writeln!(self.writer, "{message}").unwrap();
    }

    /// Every line up to and including the first `wanted` takes; pings are left out.
    fn until(&mut self, wanted: impl Fn(&Value) -> bool) -> Vec<Value> {
        let mut seen = Vec::new();
        let started = std::time::Instant::now();
        loop {
            // Pings keep the socket alive even when a reply or the end of a turn never arrives.
            let remaining = WAIT.checked_sub(started.elapsed()).expect("the session did not send the expected event");
            if let Err(error) = self.writer.set_read_timeout(Some(remaining)) {
                // After a fast exec, Darwin refuses SO_RCVTIMEO on a closed peer even though its
                // last events are already buffered. Reading them cannot block once the peer is gone.
                assert!(cfg!(target_os = "macos") && error.kind() == std::io::ErrorKind::InvalidInput && self.writer.peer_addr().is_err(), "{error}");
            }
            let line: Value = serde_json::from_str(&self.lines.next().expect("the server closed the window").unwrap()).unwrap();
            if line["ping"] == true {
                continue;
            }
            let done = wanted(&line);
            seen.push(line);
            if done {
                return seen;
            }
        }
    }
}

#[cfg(unix)]
#[test]
fn a_window_that_reconnects_mid_turn_gets_every_event_once() {
    // A socket path must fit SUN_LEN, which macOS's temp dir leaves too little of.
    let home = Home { dir: PathBuf::from(format!("/tmp/agent-window-{}", std::process::id())) };
    std::fs::create_dir_all(home.project()).unwrap();
    let api = fake_api(vec![reply(&[tool_use("toolu_touch", "Bash", json!({"command": "touch made"}))], "tool_use"), reply(&[text("Made it.")], "end_turn")]);
    home.save_key("sk-fake");
    let mut server = Command::new(env!("CARGO_BIN_EXE_agent"))
        .arg("serve")
        .current_dir(home.project())
        .env("HOME", &home.dir)
        .env("ANTHROPIC_BASE_URL", &api.base)
        .env("OLLAMA_BASE_URL", "http://127.0.0.1:1/v1")
        .env_remove("OPENROUTER_API_KEY")
        .stdin(Stdio::null())
        .spawn()
        .unwrap();
    let pid = u64::from(server.id());
    let socket = home.dir.join(format!(".agents/serve/{pid}.sock"));
    let listening = std::time::Instant::now();
    while std::os::unix::net::UnixStream::connect(&socket).is_err() {
        let log = || std::fs::read_to_string(socket.with_extension("log")).unwrap_or_default();
        assert!(listening.elapsed() < WAIT && server.try_wait().unwrap().is_none(), "agent serve did not listen: {}", log());
        std::thread::sleep(Duration::from_millis(20));
    }

    let mut first = Window::attach(&socket, None);
    let opening = first.until(|line| line["live"] == true);
    assert_eq!((opening[0]["server"].as_u64(), &opening[0]["capabilities"]), (Some(pid), &json!(["events"])));
    assert_eq!(opening[1]["replay"], true);
    first.send(&json!({"prompt": [{"type": "text", "text": "Make a file."}]}));
    let mut events = first.until(|line| line["request"].is_object());
    // The window dies while the turn waits on it.
    drop(first);

    let last = events.iter().rev().find_map(|line| line["seq"].as_u64()).unwrap();
    let mut second = Window::attach(&socket, Some((pid, last)));
    let reopened = second.until(|line| line["live"] == true);
    assert_eq!(reopened[1]["replay"], false, "{reopened:?}");
    events.extend(reopened.into_iter().filter(|line| line["seq"].is_u64()));
    let request = events.iter().find(|line| line["request"].is_object()).unwrap()["request"]["id"].clone();
    second.send(&json!({"answer": {"id": request, "result": {"outcome": {"outcome": "selected", "optionId": "allow_once"}}}}));
    events.extend(second.until(|line| line["turn"] == "end"));
    drop(second);

    let seqs: Vec<u64> = events.iter().filter_map(|line| line["seq"].as_u64()).collect();
    assert!(seqs.windows(2).all(|pair| pair[1] == pair[0] + 1), "each seq once, in order: {seqs:?}");
    let kinds: Vec<&str> = events.iter().filter_map(|line| line["update"]["sessionUpdate"].as_str()).collect();
    assert!(kinds.contains(&"user_message_chunk") && kinds.contains(&"tool_call") && kinds.contains(&"tool_call_update"), "{kinds:?}");
    assert_eq!(events.iter().filter(|line| line["resolved"] == request).count(), 1);
    let reply: String = events.iter().filter(|line| line["update"]["sessionUpdate"] == "agent_message_chunk").map(|line| line["update"]["content"]["text"].as_str().unwrap()).collect();
    assert_eq!(reply, "Made it.");
    assert!(home.project().join("made").exists());

    // A window that names another server process gets the whole thread: the same lines with the same seqs.
    let mut third = Window::attach(&socket, Some((pid + 1, last)));
    let replayed: Vec<Value> = third.until(|line| line["live"] == true).into_iter().filter(|line| line["seq"].as_u64().is_some_and(|seq| seq >= seqs[0])).collect();
    assert_eq!(replayed, events.into_iter().filter(|line| line["seq"].is_u64()).collect::<Vec<_>>());
    server.kill().unwrap();
    server.wait().unwrap();
}

#[test]
fn web_search_has_eight_uses_per_call_and_a_shared_turn_limit() {
    let home = Home::new("web-budget");
    let search = |n| tool_use(&format!("toolu_{n}"), "WebSearch", json!({"query":format!("query {n}")}));
    let hits = reply(&[json!({"type":"web_search_tool_result","tool_use_id":"srvtoolu_1","content":[{"type":"web_search_result","url":"https://example.org/one","title":"One"}]})], "end_turn");
    let end = reply(&[text("Done")], "end_turn");
    // The main model and its isolated searches can reach the server in either order.
    let api = fake_api_for(move |request| {
        if request["tools"][0]["max_uses"].is_number() {
            return Some(hits.clone());
        }
        let last = request["messages"].as_array().unwrap().last().unwrap()["content"].clone();
        Some(match last[0]["text"].as_str() {
            Some("first") => reply(&[search(1), search(2), search(3)], "tool_use"),
            Some("second") => reply(&[search(4)], "tool_use"),
            _ => end.clone(),
        })
    });
    let mut editor = Editor::start(&home, &api);
    let id = editor.new_session(&home.project());
    for (prompt, expected) in [("first", 2), ("second", 1)] {
        editor.prompt(&id, prompt).unwrap();
        let requests: Vec<_> = api.requests.try_iter().collect();
        let (isolated, main): (Vec<_>, Vec<_>) = requests.iter().partition(|req| req["tools"][0]["max_uses"].is_number());
        assert_eq!(isolated.len(), expected, "{requests:?}");
        for req in isolated {
            assert_eq!(req["tools"][0]["max_uses"], 8, "{req}");
            assert_eq!(req["messages"].as_array().unwrap().len(), 1);
        }
        assert!(main[0]["tools"].as_array().unwrap().iter().any(|t| t["name"] == "WebSearch"));
        let last = main.last().unwrap()["messages"].to_string();
        assert_eq!(last.matches("https://example.org/one").count(), if prompt == "first" { 2 } else { 3 });
        assert!(last.contains("WebSearch limit reached"));
    }
}

/// Appends to `beat` in the current directory until something ends it, from a child of the shell and from the shell itself.
const HEARTBEAT: &str = "(while :; do echo child >> beat; sleep 0.1; done) & while :; do echo shell >> beat; sleep 0.1; done";

/// Whether nothing appends to `beat` any more.
fn silent(beat: &Path) -> bool {
    let size = || std::fs::metadata(beat).unwrap().len();
    let before = size();
    std::thread::sleep(Duration::from_secs(1));
    size() == before
}

#[test]
fn task_stop_ends_a_command_tree_a_subagent_and_a_workflow_and_returns_their_final_state() {
    let home = Home::new("task-stop");
    let script = "export const meta = { name: 'harvest', description: 'Counts pears.' }\nreturn await agent('Count the pears in the shed.', {label: 'Pears'})";
    let stop = |id: &str| tool_use(&format!("stop-{id}"), "TaskStop", json!({"task_id": id}));
    let (sender, children) = mpsc::channel();
    let api = api_with_gates(
        vec![
            reply(
                &[
                    tool_use("beat", "Bash", json!({"command": HEARTBEAT, "description": "Heartbeat", "run_in_background": true})),
                    tool_use("child", "Agent", json!({"description": "Apples", "prompt": "Count the apples.", "run_in_background": true})),
                    tool_use("flow", "Workflow", json!({"script": script})),
                ],
                "tool_use",
            ),
            reply(&[tool_use("ready", "Bash", json!({"command": "while [ ! -f go ]; do sleep 0.1; done"}))], "tool_use"),
            reply(&[stop("bt-1"), stop("sa-1"), stop("wf-1")], "tool_use"),
            reply(&[tool_use("again", "TaskStop", json!({"task_id": "sa-1"})), tool_use("resume", "SendMessage", json!({"to": "sa-1", "message": "Now count the plums."}))], "tool_use"),
            reply(&[text("Stopped them.")], "end_turn"),
        ],
        None,
        Some(sender),
    );
    let beat = home.project().join("beat");
    let (go, beating) = (home.project().join("go"), beat.clone());
    let subagents = std::thread::spawn(move || {
        // The subagent's request and the workflow agent's stay open, so both are at work when TaskStop comes.
        let held: Vec<_> = (0..2).map(|_| children.recv_timeout(WAIT).unwrap()).collect();
        while !std::fs::read_to_string(&beating).is_ok_and(|beats| beats.contains("child") && beats.contains("shell")) {
            std::thread::sleep(Duration::from_millis(50));
        }
        std::fs::write(go, "").unwrap();
        let resumed = children.recv_timeout(WAIT).unwrap().1;
        drop(held);
        resumed["messages"].to_string()
    });
    let mut editor = Editor::start_with_args(&home, &api, json!({}), "sk-fake", &["--full-access"]);
    let session = editor.new_session(&home.project());

    assert_eq!(editor.prompt(&session, "Start the counts, then stop them.").unwrap()["stopReason"], "end_turn");

    let resumed = subagents.join().unwrap();
    assert!(resumed.contains("Count the apples.") && resumed.contains("Now count the plums."), "the stopped subagent kept its conversation: {resumed}");
    assert!(silent(&beat), "a process of the stopped command still runs");
    let sent: Vec<Value> = api.requests.try_iter().collect();
    let results = |request: usize| -> Vec<String> {
        let last = sent[request]["messages"].as_array().unwrap().last().unwrap()["content"].clone();
        last.as_array().unwrap().iter().map(|block| block["content"].as_str().map_or_else(|| block.to_string(), String::from)).collect()
    };
    let stopped = results(3);
    let how = if cfg!(windows) { "exit 1" } else { "SIGTERM" };
    assert_eq!(stopped[0], format!("Killed bt-1 \"Heartbeat\" ({how})."));
    assert!(stopped[1].starts_with("Stopped sa-1 Apples stopped: 0 tool calls") && stopped[1].ends_with("SendMessage resumes it with its whole conversation."), "{}", stopped[1]);
    assert!(stopped[2].starts_with("Stopped wf-1 (harvest) and its agents: stopped · 0/1 agents") && stopped[2].contains("resumeFromRunId harvest-"), "{}", stopped[2]);
    assert_eq!(results(4)[0], "sa-1 (Apples) was already stopped.");
    // The final state came back from the call, so no message repeats it.
    let last = sent.last().unwrap()["messages"].to_string();
    assert!(!last.contains("Subagent sa-1 (Apples) finished") && !last.contains("Workflow wf-1 (harvest) failed"), "{last}");
}

fn run_cli(home: &Home, api: &FakeApi, mode: &str) -> std::process::Output {
    let output = cli(home, api, &[mode]).output().unwrap();
    assert!(output.status.success(), "{output:?}");
    output
}

fn cli(home: &Home, api: &FakeApi, flags: &[&str]) -> Command {
    home.save_key("sk-fake");
    let mut command = Command::new(env!("CARGO_BIN_EXE_agent"));
    command
        .args(flags)
        .args(["--full-access", "--model", "claude-sonnet-9", "test"])
        .current_dir(home.project())
        .env("HOME", &home.dir)
        .env("USERPROFILE", &home.dir)
        .env("ANTHROPIC_BASE_URL", &api.base)
        .env("OPENROUTER_BASE_URL", &api.base)
        .env("CHATGPT_BASE_URL", &api.base)
        .env("OLLAMA_BASE_URL", "http://127.0.0.1:1/v1")
        .env_remove("OPENROUTER_API_KEY")
        .env_remove("ANTHROPIC_API_KEY");
    command
}

/// Each tool result the model got, by call id, and whether it was an error. The last request holds the whole conversation.
fn results(api: &FakeApi) -> HashMap<String, (String, bool)> {
    let last = api.requests.try_iter().last().unwrap();
    let blocks = last["messages"].as_array().unwrap().iter().filter_map(|message| message["content"].as_array()).flatten();
    blocks
        .filter(|block| block["type"] == "tool_result")
        .map(|block| {
            let content = &block["content"];
            let text = content.as_str().map_or_else(|| content[0]["text"].as_str().unwrap().into(), String::from);
            (block["tool_use_id"].as_str().unwrap().into(), (text, block["is_error"] == true))
        })
        .collect()
}

#[test]
fn lsp_answers_each_operation_from_the_server_of_the_files_language_and_fails_without_one() {
    let home = Home::new("lsp");
    let tools = home.dir.join("tools");
    programs::install(&tools, &["fruit-lsp"]);
    let server = |command: &str, extension: &str| json!({"command": command, "extensions": [extension], "roots": []});
    std::fs::create_dir_all(home.dir.join(".agents")).unwrap();
    let settings = json!({"lsp": {"fruit": server(&format!("{} --stdio", tools.join("fruit-lsp").display()), "fruit"), "herb": server("no-such-server-731", "herb")}});
    std::fs::write(home.dir.join(".agents/settings.json"), settings.to_string()).unwrap();
    // A space and a letter past ASCII, which a file: URI has to encode.
    for name in ["słodkie gruszki.fruit", "mint.herb", "notes.unknown"] {
        std::fs::write(home.project().join(name), "orchard\n    pear\n").unwrap();
    }
    let ask = |id: &str, file: &str, operation: &str, more: Value| {
        let mut input = json!({"operation": operation, "filePath": file});
        input.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        tool_use(id, "LSP", input)
    };
    let fruit = "słodkie gruszki.fruit";
    let at = json!({"line": 2, "character": 5});
    let calls = [
        ask("definition", fruit, "goToDefinition", at.clone()),
        ask("implementation", fruit, "goToImplementation", at.clone()),
        ask("references", fruit, "findReferences", at.clone()),
        ask("hover", fruit, "hover", at.clone()),
        ask("symbols", fruit, "documentSymbol", json!({})),
        ask("search", fruit, "workspaceSymbol", json!({"query": "Pea"})),
        ask("nowhere", fruit, "hover", json!({})),
        ask("no-language", "notes.unknown", "documentSymbol", json!({})),
        ask("not-installed", "mint.herb", "documentSymbol", json!({})),
        ask("turned-off", "mint.herb", "documentSymbol", json!({})),
        ask("no-file", "gone.fruit", "documentSymbol", json!({})),
    ];
    let api = fake_api(vec![reply(&calls, "tool_use"), reply(&[text("Done.")], "end_turn")]);
    run_cli(&home, &api, "--json");
    let results = results(&api);
    for (id, answer) in [
        ("definition", format!("{fruit}:2:5")),
        ("implementation", format!("{fruit}:7:1")),
        ("references", format!("{fruit}:2:1\n{fruit}:5:1")),
        ("hover", "pear: Fruit".into()),
        ("symbols", "Orchard (line 1)\n  Pear (line 2)".into()),
        ("search", format!("Pea ({fruit}:3)")),
    ] {
        assert_eq!(results[id], (answer, false), "{id}");
    }
    for (id, error) in [
        ("nowhere", "`line` (1-based) is required."),
        ("no-language", "No LSP server configured for .unknown files."),
        ("not-installed", "[lsp] no-such-server-731 is not installed, no herb diagnostics in this session."),
        ("turned-off", "LSP server for herb is disabled for this session."),
        ("no-file", "gone.fruit"),
    ] {
        assert!(results[id].1 && results[id].0.contains(error), "{id}: {:?}", results[id]);
    }
    let log = programs::calls(&tools);
    assert_eq!((log.matches("fruit-lsp --stdio").count(), log.matches("initialized\n").count()), (1, 1), "one server answers every call: {log}");
}

#[test]
fn headless_prints_the_output_of_a_running_command_as_progress_of_its_call() {
    let home = Home::new("progress");
    let calls = [tool_use("toolu_run", "Bash", json!({"command": "echo pear; sleep 2; echo plum"})), tool_use("toolu_read", "Read", json!({"file_path": "absent"}))];
    let api = fake_api(vec![reply(&calls, "tool_use"), reply(&[text("Done.")], "end_turn")]);
    let out = String::from_utf8(run_cli(&home, &api, "--headless").stdout).unwrap();
    let events: Vec<Value> = out.lines().map(|line| serde_json::from_str(line).unwrap()).collect();
    let (progress, rest): (Vec<_>, Vec<_>) = events.iter().partition(|event| event["type"] == "progress");
    // The first output arrives while the command still sleeps, and nothing but the running call reports any.
    assert_eq!(progress[0], &json!({"type": "progress", "id": "toolu_run", "text": "pear"}), "{out}");
    assert!(progress.iter().all(|event| event["id"] == "toolu_run" && event.as_object().unwrap().len() == 3), "{out}");
    assert_eq!(rest.iter().map(|event| event["type"].as_str().unwrap()).collect::<Vec<_>>(), ["session", "tool", "tool", "usage", "done"]);
    let place = |kind: &str| events.iter().position(|event| event["type"] == kind).unwrap();
    assert!(place("tool") < place("progress") && place("progress") < events.iter().rposition(|event| event["type"] == "tool").unwrap(), "{out}");
}

#[test]
fn deleting_the_home_or_the_root_is_refused_until_the_environment_allows_it() {
    let home = Home::new("dangerous-rm");
    // rmdir passes the same guard as rm, and never removes a directory with something in it.
    let targets = [("home", "rmdir ~"), ("root", "rmdir /"), ("inside", "rmdir ~/spare")];
    for allowed in [false, true] {
        std::fs::create_dir(home.dir.join("spare")).unwrap();
        let calls = targets.map(|(id, command)| tool_use(id, "Bash", json!({"command": command})));
        let api = fake_api(vec![reply(&calls, "tool_use"), reply(&[text("Done.")], "end_turn")]);
        let mut command = Editor::command(Path::new(env!("CARGO_BIN_EXE_agent")), &home, &api, "sk-fake");
        command.env_remove("AGENT_ALLOW_DANGEROUS_RM");
        if allowed {
            command.env("AGENT_ALLOW_DANGEROUS_RM", "1");
        }
        let mut editor = Editor::run(command, json!({}));
        let session = editor.new_session(&home.project());
        editor.request("session/set_mode", json!({"sessionId": session, "modeId": "full-access"})).unwrap();
        editor.prompt(&session, "Clean up.").unwrap();
        let results = results(&api);
        for id in ["home", "root"] {
            assert!(results[id].1, "{id}: {:?}", results[id]);
            assert_eq!(results[id].0.starts_with("Refused: deleting `"), !allowed, "{id}: {:?}", results[id]);
        }
        assert!(!results["inside"].1 && !home.dir.join("spare").exists(), "{:?}", results["inside"]);
        assert!(home.project().exists());
    }
}

#[test]
fn an_agent_of_a_named_type_gets_the_prompt_model_and_tools_of_its_markdown_file() {
    let home = Home::new("agent-type");
    let define = |dir: PathBuf, name: &str, body: &str| {
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(name), body).unwrap();
    };
    define(home.dir.join(".agents/agents"), "counter.md", "---\nname: Counter\ndescription: Counts trees\ntools: Read, Grep\nmodel: haiku\n---\nYou count trees in pairs.\n");
    define(home.project().join(".claude/agents"), "gardener.md", "You prune.");
    let calls = [
        tool_use("one", "Agent", json!({"description": "Pears", "prompt": "Count the pears.", "subagent_type": "counter"})),
        tool_use("batch", "Agent", json!({"tasks": [{"description": "Plums", "prompt": "Count the plums.", "subagent_type": "Counter"}, {"description": "Figs", "prompt": "Count the figs."}]})),
        tool_use("unknown", "Agent", json!({"description": "Roses", "prompt": "Count the roses.", "subagent_type": "florist"})),
        tool_use("untrusted", "Agent", json!({"description": "Hedge", "prompt": "Count the hedges.", "subagent_type": "gardener"})),
    ];
    let mut main = VecDeque::from([reply(&calls, "tool_use"), reply(&[text("Done.")], "end_turn")]);
    let api = fake_api_for(move |request| {
        let asked = request["messages"][0].to_string();
        match ["pears", "plums", "figs"].iter().find(|fruit| asked.contains(&format!("Count the {fruit}."))) {
            Some(fruit) => Some(reply(&[text(&format!("Counted the {fruit}."))], "end_turn")),
            None => main.pop_front(),
        }
    });
    run_cli(&home, &api, "--json");
    let requests: Vec<Value> = api.requests.try_iter().collect();
    let child = |fruit: &str| requests.iter().find(|request| request["messages"][0].to_string().contains(&format!("Count the {fruit}."))).unwrap();
    for fruit in ["pears", "plums"] {
        let request = child(fruit);
        assert!(request["messages"][0].to_string().contains(&format!("You count trees in pairs.\\n\\nCount the {fruit}.")), "{request}");
        assert_eq!(request["model"], "claude-haiku-9");
        let mut offered = offered_tools(request);
        offered.sort_unstable();
        assert_eq!(offered, ["Grep", "Read"]);
    }
    let plain = child("figs");
    assert!(!plain["messages"].to_string().contains("in pairs") && offered_tools(plain).contains(&"Bash"));
    assert_eq!(plain["model"], "claude-sonnet-9");
    let answers = requests.last().unwrap()["messages"].as_array().unwrap().last().unwrap()["content"].as_array().unwrap().clone();
    let answer = |id: &str| answers.iter().find(|block| block["tool_use_id"] == id).unwrap();
    assert!(answer("one").to_string().contains("Counted the pears."));
    assert!(answer("batch").to_string().contains("Counted the plums.") && answer("batch").to_string().contains("Counted the figs."));
    for (id, kind) in [("unknown", "florist"), ("untrusted", "gardener")] {
        assert_eq!(answer(id)["is_error"], true);
        assert!(answer(id).to_string().contains(&format!("Unknown subagent_type `{kind}`. Use /agents to list available custom subagents.")), "{}", answer(id));
    }
}

#[test]
fn a_background_script_spends_the_web_searches_of_its_session() {
    let home = Home::new("shared-search");
    std::fs::create_dir_all(home.dir.join(".agents")).unwrap();
    std::fs::write(home.dir.join(".agents/settings.json"), r#"{"code_mode": true}"#).unwrap();
    let script = "return await tool('WebSearch', {query: 'plums'});";
    let mut main = VecDeque::from([
        reply(&[tool_use("mine", "WebSearch", json!({"query": "pears"})), tool_use("script", "Code", json!({"code": script, "run_in_background": true}))], "tool_use"),
        reply(&[tool_use("wait", "WaitForAgents", json!({"task_ids": ["sa-1"]}))], "tool_use"),
        reply(&[tool_use("third", "WebSearch", json!({"query": "figs"}))], "tool_use"),
        reply(&[text("Done.")], "end_turn"),
    ]);
    let api = fake_api_for(move |request| {
        if !request["tools"][0]["max_uses"].is_number() {
            // The first search may report back in a step of its own.
            return Some(main.pop_front().unwrap_or_else(|| reply(&[text("Done.")], "end_turn")));
        }
        let hit = json!({"type": "web_search_result", "url": "https://example.org/tree", "title": "Tree"});
        Some(reply(&[json!({"type": "web_search_tool_result", "tool_use_id": "srvtoolu_1", "content": [hit]})], "end_turn"))
    });
    // Two searches, and one more an hour.
    let mut editor = Editor::start(&home, &api);
    let session = editor.new_session(&home.project());
    editor.request("session/set_mode", json!({"sessionId": session, "modeId": "full-access"})).unwrap();
    editor.prompt(&session, "Search.").unwrap();
    let requests: Vec<Value> = api.requests.try_iter().collect();
    let searched: Vec<&Value> = requests.iter().filter(|request| request["tools"][0]["max_uses"].is_number()).collect();
    assert_eq!(searched.len(), 2, "the script's search took the second one");
    assert!(searched[1]["messages"].to_string().contains("plums"));
    let conversation = requests.iter().rfind(|request| !request["tools"][0]["max_uses"].is_number()).unwrap()["messages"].to_string();
    assert!(conversation.contains("WebSearch limit reached (2 calls, +1/hour). No search ran."), "{conversation}");
}

#[test]
fn nested_rules_block_the_whole_batch_until_the_model_sees_them() {
    for first in ["Read", "Write"] {
        let home = Home::new(&format!("batch-{first}"));
        let dir = home.project().join("nested");
        std::fs::create_dir(&dir).unwrap();
        std::fs::create_dir(dir.join(".claude")).unwrap();
        let rules = if first == "Read" { ".claude/CLAUDE.md" } else { "AGENTS.md" };
        std::fs::write(dir.join(rules), "nested-marker").unwrap();
        std::fs::write(dir.join("a"), "before").unwrap();
        let input = if first == "Read" { json!({"file_path":"nested/a"}) } else { json!({"file_path":"nested/a","content":"early"}) };
        let api = fake_api(vec![
            reply(&[tool_use("t1", first, input), tool_use("t2", "Write", json!({"file_path":"nested/b","content":"early"}))], "tool_use"),
            reply(&[tool_use("t3", "Write", json!({"file_path":"nested/c","content":"after"}))], "tool_use"),
            reply(&[text("done")], "end_turn"),
        ]);
        run_cli(&home, &api, "--json");
        let second = api.requests.try_iter().nth(1).unwrap();
        assert!(second["messages"].to_string().contains("nested-marker"));
        assert_eq!(std::fs::read_to_string(dir.join("a")).unwrap(), "before");
        assert!(!dir.join("b").exists(), "{first} + Write");
        assert_eq!(std::fs::read_to_string(dir.join("c")).unwrap(), "after");
    }
}

#[test]
fn skipped_imports_go_to_stderr_for_startup_and_nested_reads() {
    for mode in ["--headless", "--json"] {
        let home = Home::new(&format!("import-{mode}"));
        let dir = home.project().join("nested");
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(home.dir.join("external.md"), "external-marker").unwrap();
        std::fs::write(home.project().join("AGENTS.md"), "@../external.md").unwrap();
        std::fs::write(dir.join("CLAUDE.md"), "@../../external.md").unwrap();
        std::fs::write(dir.join("x"), "ok").unwrap();
        let api = fake_api(vec![reply(&[tool_use("t", "Read", json!({"file_path":"nested/x"}))], "tool_use"), reply(&[text("done")], "end_turn")]);
        let out = run_cli(&home, &api, mode);
        let err = String::from_utf8(out.stderr).unwrap();
        assert!(err.contains("AGENTS.md") && err.contains("CLAUDE.md") && err.matches("external.md").count() == 2, "{err}");
        let stdout = String::from_utf8(out.stdout).unwrap();
        assert!(!stdout.is_empty() && !stdout.contains("Skipped external import"));
        for line in stdout.lines() {
            serde_json::from_str::<Value>(line).unwrap();
        }
        assert!(api.requests.try_iter().all(|q| !q.to_string().contains("external-marker")));
    }
}

#[test]
fn the_window_can_list_local_cli_sessions_without_receiving_conversation_contents() {
    let home = Home::new("connect-list");
    let dir = home.dir.join(".agents/sessions");
    std::fs::create_dir_all(&dir).unwrap();
    let entries = [
        json!({"type":"session","cwd":home.project()}),
        json!({"type":"message","message":{"role":"user","content":[{"type":"text","text":"old title\nprivate content"}]}}),
        json!({"type":"message","message":{"role":"assistant","content":[{"type":"text","text":"private reply"}]}}),
        json!({"type":"session_info","name":"Renamed session"}),
    ];
    let text = entries.iter().map(Value::to_string).collect::<Vec<_>>().join("\n");
    std::fs::write(dir.join("abc12345.jsonl"), &text).unwrap();
    std::fs::write(dir.join("child.jsonl"), format!("{text}\n{}", json!({"type":"parent","session":"abc12345"}))).unwrap();
    let list = |args: &[&str]| Command::new(env!("CARGO_BIN_EXE_agent")).args(args).current_dir(home.project()).env("HOME", &home.dir).output().unwrap();
    let output = list(&["connect", "--sessions"]);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let sessions: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(sessions.as_array().unwrap().len(), 1);
    let first = &sessions[0];
    assert_eq!(first["session"], "abc12345");
    assert_eq!(first["title"], "Renamed session");
    assert_eq!(first["cwd"], json!(home.project()));
    assert_eq!(first["running"], false);
    assert!(!sessions.to_string().contains("private content"));
    assert!(!sessions.to_string().contains("private reply"));
    assert_eq!(std::fs::read_to_string(dir.join("abc12345.jsonl")).unwrap(), text);
    assert!(!list(&["connect", "--sessions", "--on"]).status.success());
}

#[cfg(unix)]
mod serve;

/// The models `agent acp` offers with only `dirs` on PATH, and what its Glob and Video tools answer the model there.
fn programs_seen(exe: &Path, home: &Home, dirs: &[&Path]) -> (Vec<String>, String, String) {
    let clip = home.project().join("clip.mp4");
    std::fs::write(&clip, "not a video").unwrap();
    let calls = [tool_use("toolu_glob", "Glob", json!({"pattern": "*.txt"})), tool_use("toolu_video", "Video", json!({"source": clip}))];
    let api = fake_api(vec![reply(&calls, "tool_use"), reply(&[text("Done.")], "end_turn")]);
    let mut command = Editor::command(exe, home, &api, "sk-fake");
    // Blood's bgrep is tried before rg where it is installed.
    command.env("PATH", std::env::join_paths(dirs).unwrap()).env("BLOOD_SHIM_OFF", "1");
    let mut editor = Editor::run(command, json!({}));
    let session = editor.request("session/new", json!({"cwd": home.project(), "mcpServers": []})).unwrap();
    let models = session["configOptions"].as_array().unwrap().iter().find(|option| option["id"] == "model").unwrap()["options"].as_array().unwrap();
    let models = models.iter().map(|model| model["value"].as_str().unwrap().to_string()).collect();
    editor.prompt(session["sessionId"].as_str().unwrap(), "Look around.").unwrap();
    api.requests.recv_timeout(WAIT).unwrap();
    let request = api.requests.recv_timeout(WAIT).unwrap();
    let results = request["messages"].as_array().unwrap().last().unwrap()["content"].as_array().unwrap();
    let result = |id: &str| results.iter().find(|block| block["tool_use_id"] == id).unwrap()["content"].to_string();
    (models, result("toolu_glob"), result("toolu_video"))
}

#[test]
fn programs_are_found_on_path_and_a_missing_one_is_named() {
    let home = Home::new("path-programs");
    let tools = home.dir.join("tools with space");
    programs::install(&tools, &["rg", "agy", "muse", "ffprobe", "ffmpeg"]);
    std::fs::write(tools.join("ffmpeg.fails"), "").unwrap();
    let agent = Path::new(env!("CARGO_BIN_EXE_agent"));
    let (models, glob, video) = programs_seen(agent, &home, &[&tools]);
    assert!(models.contains(&"antigravity/stub".to_string()) && models.contains(&"muse-code/stub".to_string()), "{models:?}");
    assert!(glob.contains("found-by-stub-rg.txt"), "{glob}");
    assert!(video.contains("ffmpeg failed: stub ffmpeg refuses"), "ffprobe answered, then ffmpeg refused: {video}");
    let calls = programs::calls(&tools);
    for call in ["rg --files --glob *.txt", "agy acp", "muse serve", "ffprobe ", "ffmpeg "] {
        assert!(calls.lines().any(|line| line.starts_with(call)), "{call}: {calls}");
    }

    let empty = home.dir.join("empty");
    std::fs::create_dir(&empty).unwrap();
    let (models, glob, video) = programs_seen(agent, &home, &[&empty]);
    assert!(models.contains(&"claude-sonnet-9".to_string()) && !models.iter().any(|model| model.starts_with("antigravity/") || model.starts_with("muse-code/")), "{models:?}");
    assert!(video.contains("Cannot run ffprobe: ") && video.contains("Install it: "), "{video}");
    // On macOS the search tools also come from Homebrew, which an app started from the Finder has off its PATH.
    let brewed = cfg!(target_os = "macos") && Path::new("/opt/homebrew/bin/rg").exists();
    assert_eq!(glob.contains("Cannot run rg: "), !brewed, "{glob}");
    assert_eq!(programs::calls(&tools), calls, "nothing off PATH ran");
}

#[cfg(windows)]
#[test]
fn a_tool_beside_the_agent_wins_over_path() {
    let home = Home::new("adjacent-programs");
    let (beside, other) = (home.dir.join("agent files"), home.dir.join("other"));
    let names = ["rg", "agy", "muse", "ffprobe", "ffmpeg"];
    for dir in [&beside, &other] {
        programs::install(dir, &names);
        std::fs::write(dir.join("ffmpeg.fails"), "").unwrap();
    }
    let agent = beside.join("agent.exe");
    std::fs::copy(env!("CARGO_BIN_EXE_agent"), &agent).unwrap();
    let (models, glob, _) = programs_seen(&agent, &home, &[&other]);
    assert!(models.contains(&"antigravity/stub".to_string()) && glob.contains("found-by-stub-rg.txt"), "{models:?} {glob}");
    let calls = programs::calls(&beside);
    for name in names {
        assert!(calls.lines().any(|line| line.starts_with(name)), "{name}: {calls}");
    }
    assert_eq!(programs::calls(&other), "", "PATH comes second");
}

/// Without exec, /reload starts a server of its own that must not open the session file before the old one closed it.
#[cfg(windows)]
#[test]
fn an_agent_started_by_a_reload_waits_until_the_previous_server_is_gone() {
    let home = Home::new("reloaded-from");
    // Waits for a line of input, in place of the server that ran before /reload.
    let mut previous = Command::new("cmd").args(["/c", "set /p line="]).stdin(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap();
    let mut agent = Command::new(env!("CARGO_BIN_EXE_agent"))
        .arg("--version")
        .current_dir(home.project())
        .env("AGENT_RELOADED_FROM", previous.id().to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    std::thread::sleep(Duration::from_secs(2));
    let waited = agent.try_wait().unwrap().is_none();
    previous.kill().unwrap();
    previous.wait().unwrap();
    let ended = std::time::Instant::now();
    let status = agent.wait().unwrap();
    assert!(waited, "it did not wait");
    assert!(status.success() && ended.elapsed() < Duration::from_secs(6), "{status}, {:?} after the previous server", ended.elapsed());
}

/// Ends a session with `end` while its account's token refresh waits for the server, and returns the refresh token saved after that.
fn refresh_token_after(name: &str, end: impl FnOnce(&mut Editor, Value)) -> Value {
    let home = Home::new(name);
    let api = fake_api(Vec::new());
    // The first session caches the model list, so the next one answers while its own list, and the refresh, still run.
    Editor::start_with_args(&home, &api, json!({}), "sk-fake", &["--model", "claude-sonnet-9"]).request("session/new", json!({"cwd": home.project(), "mcpServers": []})).unwrap();
    assert!(home.dir.join(".agents/cache/models.json").exists());
    let accounts = home.dir.join(".agents/accounts.json");
    let login = json!({"name": "login", "type": "oauth", "access": "a", "refresh": "used", "expires": 0});
    std::fs::write(&accounts, json!({"anthropic": [login, {"name": "test", "type": "api_key", "key": "sk-fake"}]}).to_string()).unwrap();

    let tokens = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut command = Editor::command(Path::new(env!("CARGO_BIN_EXE_agent")), &home, &api, "");
    command.args(["--model", "claude-sonnet-9"]).env("AGENT_TEST_CLAUDE_TOKEN_URL", format!("http://{}", tokens.local_addr().unwrap()));
    let mut editor = Editor::run(command, json!({}));
    let session = editor.request("session/new", json!({"cwd": home.project(), "mcpServers": []})).unwrap()["sessionId"].clone();
    let (mut refresh, _) = tokens.accept().unwrap();
    let mut request = Vec::new();
    while !String::from_utf8_lossy(&request).contains(r#""refresh_token":"used""#) {
        let mut part = [0; 1024];
        let read = refresh.read(&mut part).unwrap();
        assert!(read > 0, "the refresh request broke off");
        request.extend(&part[..read]);
    }
    end(&mut editor, session);
    // Longer than the 600 ms a signalled agent gives its children.
    std::thread::sleep(Duration::from_secs(1));
    let body = json!({"access_token": "b", "refresh_token": "next", "expires_in": 28800}).to_string();
    let _ = write!(refresh, "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
    let saved = || serde_json::from_str::<Value>(&std::fs::read_to_string(&accounts).unwrap()).unwrap()["anthropic"][0]["refresh"].clone();
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while saved() == "used" && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    saved()
}

#[test]
fn a_session_closed_during_a_token_refresh_saves_the_new_token() {
    let saved = refresh_token_after("refresh-close", |editor, session| {
        editor.request("session/close", json!({"sessionId": session})).unwrap();
    });
    assert_eq!(saved, "next");
}

#[cfg(unix)]
#[test]
fn a_signal_during_a_token_refresh_saves_the_new_token() {
    let saved = refresh_token_after("refresh-signal", |editor, _| {
        assert!(Command::new("kill").arg(editor.child.id().to_string()).status().unwrap().success());
    });
    assert_eq!(saved, "next");
}

/// `agent -p` with no HOME, and on Windows the profile at the throwaway home.
fn print_without_home(home: &Home, api: &FakeApi) -> std::process::Output {
    home.save_key("sk-fake");
    Command::new(env!("CARGO_BIN_EXE_agent"))
        .args(["-p", "--full-access", "--model", "claude-sonnet-9", "test"])
        .current_dir(home.project())
        .env_remove("HOME")
        .env("USERPROFILE", &home.dir)
        .env("ANTHROPIC_BASE_URL", &api.base)
        .env("OLLAMA_BASE_URL", "http://127.0.0.1:1/v1")
        .env_remove("OPENROUTER_API_KEY")
        .env_remove("ANTHROPIC_API_KEY")
        .output()
        .unwrap()
}

#[cfg(unix)]
#[test]
fn a_missing_home_stops_the_agent_before_it_writes() {
    let home = Home::new("no-home");
    let api = fake_api(vec![reply(&[text("Never asked.")], "end_turn")]);
    let output = print_without_home(&home, &api);
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("HOME is not set."), "{output:?}");
    assert!(api.requests.try_recv().is_err() && files_under(&home.project()).is_empty());
}

#[cfg(windows)]
#[test]
fn a_missing_home_is_the_profile_folder() {
    let home = Home::new("no-home");
    let api = fake_api(vec![reply(&[text("Signed in from the profile.")], "end_turn")]);
    let output = print_without_home(&home, &api);
    assert!(output.status.success() && String::from_utf8_lossy(&output.stdout).contains("Signed in from the profile."), "{output:?}");
    // The account came from the profile's .agents, and the session went there.
    assert!(files_under(&home.dir.join(".agents")).iter().any(|file| file.extension().is_some_and(|end| end == "jsonl")));
}
