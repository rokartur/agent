//! The session's events for windows (ADR 0006): each agent event as the ACP update `agent acp` sends for it, one
//! `{"seq": n, ..}` line each. `seq` counts from 0 for this process, and the lines stay in memory, so a window that
//! reconnects gets every line it missed, once.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use super::server::Watcher;
use crate::acp::Turn;
use crate::agent::Event;
use crate::tools::todo::Todos;

pub struct Stream {
    turn: Turn,
    todos: Arc<Mutex<Todos>>,
    session: String,
    /// Every line since the last reset; `first` is the seq of `lines[0]`.
    lines: Vec<String>,
    first: u64,
    watchers: Vec<Watcher>,
    /// The permission or question waiting for an answer, by the id its request line carries.
    pub waiting: Option<String>,
}

impl Stream {
    pub fn new(todos: Arc<Mutex<Todos>>) -> Stream {
        Stream { turn: Turn::default(), todos, session: String::new(), lines: Vec::new(), first: 0, watchers: Vec::new(), waiting: None }
    }

    pub fn watching(&self) -> bool {
        !self.watchers.is_empty()
    }

    /// Starts over from a saved history (start, /resume, a rewind, /clear): each watcher draws the replay in place of
    /// what it showed. A user's text starts a turn, which ends at the next one.
    pub fn reset(&mut self, session: &str, messages: &[Value], cwd: PathBuf, context_window: u64) {
        self.first += self.lines.len() as u64;
        self.lines.clear();
        self.session = session.to_string();
        self.waiting = None;
        self.turn = Turn::replaying(cwd, self.todos.clone(), context_window);
        let mut open = false;
        for message in messages {
            let content = message["content"].as_array();
            let prompt = message["role"] == "user" && !content.into_iter().flatten().any(|block| block["type"] == "tool_result");
            if prompt && open {
                self.record(json!({"turn": "end", "stopReason": "end_turn"}));
            }
            for update in self.turn.message_updates(message) {
                self.record(json!({"update": update}));
            }
            if prompt {
                self.record(json!({"turn": "start"}));
                open = true;
            }
        }
        if open {
            self.record(json!({"turn": "end", "stopReason": "end_turn"}));
        }
        for watcher in &self.watchers {
            self.replay_to(watcher);
        }
    }

    /// A window that names this process and a seq of the lines since the last reset gets the lines after it; any
    /// other gets the replay, so one that missed a reset draws it.
    pub fn watch(&mut self, watcher: Watcher, resume: Option<(u64, u64)>) {
        let next = self.first + self.lines.len() as u64;
        match resume {
            Some((server, seq)) if server == u64::from(std::process::id()) && (self.first..next).contains(&seq) => {
                watcher.send(&json!({"session": self.session, "replay": false}).to_string());
                for line in &self.lines[(seq + 1 - self.first) as usize..] {
                    watcher.send(line);
                }
                watcher.send(&json!({"live": true}).to_string());
            }
            _ => self.replay_to(&watcher),
        }
        self.watchers.push(watcher);
    }

    pub fn unwatch(&mut self, id: u64) {
        self.watchers.retain(|watcher| watcher.id != id);
    }

    pub fn event(&mut self, event: &Event) {
        match event {
            Event::Permission { call, request, .. } => {
                let tool_call = self.turn.permission_tool_call(call.as_deref(), request);
                let id = self.request_id("permission");
                let params = crate::acp::permission_params(&self.session, &tool_call);
                self.push(json!({"request": {"id": id, "method": "session/request_permission", "params": params}}));
            }
            Event::Ask { questions, .. } => {
                let message = questions.iter().map(|question| question.question.as_str()).collect::<Vec<_>>().join("\n");
                let id = self.request_id("question");
                let params = json!({"sessionId": self.session, "mode": "form", "message": message, "requestedSchema": crate::acp::question_form(questions)});
                self.push(json!({"request": {"id": id, "method": "elicitation/create", "params": params}}));
            }
            event => {
                for update in self.turn.session_updates(event) {
                    self.push(json!({"update": update}));
                }
            }
        }
    }

    /// The waiting request got its answer, from any client: every window closes it.
    pub fn resolve(&mut self) {
        if let Some(id) = self.waiting.take() {
            self.push(json!({"resolved": id}));
        }
    }

    /// A prompt starts a turn; `by` is the window that sent it, so that window does not show it twice.
    pub fn turn_start(&mut self, prompt: Option<&str>, by: Option<u64>) {
        if let Some(text) = prompt {
            self.push(json!({"update": {"sessionUpdate": "user_message_chunk", "content": {"type": "text", "text": text}}}));
        }
        self.push(json!({"turn": "start", "by": by}));
    }

    pub fn turn_end(&mut self, cancelled: bool, error: Option<&str>) {
        let stop_reason = self.turn.stop_reason(cancelled);
        self.push(json!({"turn": "end", "stopReason": stop_reason, "error": error}));
    }

    /// Unique in this process: the seq its request line gets.
    fn request_id(&mut self, kind: &str) -> String {
        let id = format!("{kind}-{}", self.first + self.lines.len() as u64);
        self.waiting = Some(id.clone());
        id
    }

    fn replay_to(&self, watcher: &Watcher) {
        watcher.send(&json!({"session": self.session, "replay": true}).to_string());
        for line in &self.lines {
            watcher.send(line);
        }
        watcher.send(&json!({"live": true}).to_string());
    }

    fn push(&mut self, value: Value) {
        let line = self.record(value);
        for watcher in &self.watchers {
            watcher.send(&line);
        }
    }

    fn record(&mut self, mut value: Value) -> String {
        value["seq"] = json!(self.first + self.lines.len() as u64);
        let line = value.to_string();
        self.lines.push(line.clone());
        line
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::Receiver;

    fn received(lines: &Receiver<String>) -> Vec<Value> {
        lines.try_iter().map(|line| serde_json::from_str(&line).unwrap()).collect()
    }

    fn stream_with_history() -> Stream {
        let mut stream = Stream::new(Arc::default());
        let messages = [json!({"role": "user", "content": "hi"}), json!({"role": "assistant", "content": [{"type": "text", "text": "hello"}]})];
        stream.reset("s1", &messages, PathBuf::from("/tmp"), 0);
        stream
    }

    #[test]
    fn a_new_window_gets_the_history_as_a_replay_and_then_each_event() {
        let mut stream = stream_with_history();
        let (watcher, lines) = Watcher::fake(1);
        stream.watch(watcher, None);
        stream.event(&Event::Text("more".into()));
        let got = received(&lines);
        assert_eq!(got[0], json!({"session": "s1", "replay": true}));
        let kinds: Vec<Value> = got[1..].iter().map(|line| line["update"]["sessionUpdate"].clone()).collect();
        assert_eq!(kinds[..4], [json!("user_message_chunk"), Value::Null, json!("agent_message_chunk"), Value::Null]);
        assert_eq!((got[2]["turn"].as_str(), got[4]["turn"].as_str()), (Some("start"), Some("end")));
        assert_eq!(got[5], json!({"live": true}));
        assert_eq!((got[6]["seq"].as_u64(), got[6]["update"]["content"]["text"].as_str()), (Some(4), Some("more")));
    }

    #[test]
    fn a_window_that_reconnects_gets_each_missed_line_once() {
        let mut stream = stream_with_history();
        let pid = u64::from(std::process::id());
        for text in ["a", "b", "c"] {
            stream.event(&Event::Text(text.into()));
        }
        let (watcher, lines) = Watcher::fake(1);
        stream.watch(watcher, Some((pid, 4)));
        let got = received(&lines);
        assert_eq!(got[0], json!({"session": "s1", "replay": false}));
        let seqs: Vec<u64> = got[1..got.len() - 1].iter().map(|line| line["seq"].as_u64().unwrap()).collect();
        assert_eq!(seqs, [5, 6]);
        // Another process, or a seq from before a reset, gets the replay.
        for resume in [Some((pid + 1, 4)), Some((pid, 99))] {
            let (watcher, lines) = Watcher::fake(2);
            stream.watch(watcher, resume);
            assert_eq!(received(&lines)[0]["replay"], true);
        }
        stream.reset("s2", &[], PathBuf::from("/tmp"), 0);
        let (watcher, lines) = Watcher::fake(3);
        stream.watch(watcher, Some((pid, 6)));
        assert_eq!(received(&lines)[0], json!({"session": "s2", "replay": true}));
    }

    #[test]
    fn a_permission_waits_until_one_answer_resolves_it() {
        let mut stream = stream_with_history();
        let (watcher, lines) = Watcher::fake(1);
        stream.watch(watcher, None);
        let request = crate::agent::permissions::Request { kind: crate::agent::permissions::Kind::Command, question: "Run", detail: "ls".into(), grant: "ls".into() };
        stream.event(&Event::Permission { call: None, request, reply: std::sync::mpsc::channel().0 });
        let id = stream.waiting.clone().unwrap();
        stream.resolve();
        stream.resolve();
        let got = received(&lines);
        let request = got.iter().find(|line| line["request"].is_object()).unwrap();
        assert_eq!((request["request"]["id"].as_str(), request["request"]["method"].as_str()), (Some(id.as_str()), Some("session/request_permission")));
        assert_eq!(got.iter().filter(|line| line["resolved"] == id.as_str()).count(), 1);
    }
}
