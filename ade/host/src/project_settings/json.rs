//! JSON that keeps the order of its keys, so a script saved into `t3.json` changes only that script's lines. The
//! standard `serde_json::Value` sorts keys; this does not, and keeps numbers as written.

use serde_json::Value;

#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Null,
    Bool(bool),
    Number(String),
    String(String),
    Array(Vec<Node>),
    Object(Vec<(String, Node)>),
}

/// The deepest nesting read; `serde_json` stops at 128, so a file in range for it never reaches this.
const DEPTH: usize = 128;

pub fn parse(text: &str) -> Result<Node, String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    // The grammar first, by the same reader Agent reads the file with: what it rejects is never half-understood here.
    serde_json::from_str::<Value>(text).map_err(|error| error.to_string())?;
    let mut reader = Reader { text: text.as_bytes(), at: 0 };
    let node = reader.value(0)?;
    reader.space();
    if reader.at != text.len() {
        return Err("text after the value".into());
    }
    Ok(node)
}

struct Reader<'a> {
    text: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn space(&mut self) {
        while self.text.get(self.at).is_some_and(|byte| matches!(byte, b' ' | b'\t' | b'\n' | b'\r')) {
            self.at += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.text.get(self.at).copied()
    }

    fn value(&mut self, depth: usize) -> Result<Node, String> {
        if depth > DEPTH {
            return Err("nested too deeply".into());
        }
        self.space();
        match self.peek().ok_or("the text ends early")? {
            b'{' => {
                self.at += 1;
                let mut keys: Vec<(String, Node)> = Vec::new();
                loop {
                    self.space();
                    if self.peek() == Some(b'}') {
                        self.at += 1;
                        return Ok(Node::Object(keys));
                    }
                    if !keys.is_empty() {
                        self.expect(b',')?;
                        self.space();
                    }
                    let key = self.string()?;
                    if keys.iter().any(|(known, _)| *known == key) {
                        return Err(format!("the key \"{key}\" is there twice, so it is not clear which one counts"));
                    }
                    self.space();
                    self.expect(b':')?;
                    let value = self.value(depth + 1)?;
                    keys.push((key, value));
                }
            }
            b'[' => {
                self.at += 1;
                let mut items = Vec::new();
                loop {
                    self.space();
                    if self.peek() == Some(b']') {
                        self.at += 1;
                        return Ok(Node::Array(items));
                    }
                    if !items.is_empty() {
                        self.expect(b',')?;
                    }
                    items.push(self.value(depth + 1)?);
                }
            }
            b'"' => Ok(Node::String(self.string()?)),
            b't' => self.word("true", Node::Bool(true)),
            b'f' => self.word("false", Node::Bool(false)),
            b'n' => self.word("null", Node::Null),
            _ => {
                let start = self.at;
                while self.peek().is_some_and(|byte| matches!(byte, b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9')) {
                    self.at += 1;
                }
                if start == self.at {
                    return Err(format!("unexpected character at byte {start}"));
                }
                Ok(Node::Number(String::from_utf8_lossy(&self.text[start..self.at]).into_owned()))
            }
        }
    }

    fn expect(&mut self, byte: u8) -> Result<(), String> {
        if self.peek() != Some(byte) {
            return Err(format!("expected {:?} at byte {}", byte as char, self.at));
        }
        self.at += 1;
        Ok(())
    }

    fn word(&mut self, word: &str, node: Node) -> Result<Node, String> {
        if !self.text[self.at..].starts_with(word.as_bytes()) {
            return Err(format!("unexpected text at byte {}", self.at));
        }
        self.at += word.len();
        Ok(node)
    }

    fn string(&mut self) -> Result<String, String> {
        let start = self.at;
        self.expect(b'"')?;
        loop {
            match self.peek().ok_or("a string is not closed")? {
                b'"' => break,
                b'\\' => self.at += 2,
                _ => self.at += 1,
            }
        }
        self.at += 1;
        let literal = std::str::from_utf8(self.text.get(start..self.at).ok_or("a string is not closed")?).map_err(|error| error.to_string())?;
        serde_json::from_str::<String>(literal).map_err(|error| error.to_string())
    }
}

/// Two-space indent, a newline at the end: how `JSON.stringify(value, null, 2)` writes it.
pub fn print(node: &Node) -> String {
    let mut out = String::new();
    write(node, 0, &mut out);
    out.push('\n');
    out
}

fn write(node: &Node, level: usize, out: &mut String) {
    let pad = |out: &mut String, level: usize| out.push_str(&"  ".repeat(level));
    match node {
        Node::Null => out.push_str("null"),
        Node::Bool(value) => out.push_str(if *value { "true" } else { "false" }),
        Node::Number(text) => out.push_str(text),
        Node::String(text) => out.push_str(&serde_json::to_string(text).expect("a string serializes")),
        Node::Array(items) if items.is_empty() => out.push_str("[]"),
        Node::Object(keys) if keys.is_empty() => out.push_str("{}"),
        Node::Array(items) => {
            out.push_str("[\n");
            for (n, item) in items.iter().enumerate() {
                pad(out, level + 1);
                write(item, level + 1, out);
                out.push_str(if n + 1 < items.len() { ",\n" } else { "\n" });
            }
            pad(out, level);
            out.push(']');
        }
        Node::Object(keys) => {
            out.push_str("{\n");
            for (n, (key, value)) in keys.iter().enumerate() {
                pad(out, level + 1);
                out.push_str(&serde_json::to_string(key).expect("a string serializes"));
                out.push_str(": ");
                write(value, level + 1, out);
                out.push_str(if n + 1 < keys.len() { ",\n" } else { "\n" });
            }
            pad(out, level);
            out.push('}');
        }
    }
}

impl Node {
    pub fn get(&self, key: &str) -> Option<&Node> {
        match self {
            Node::Object(keys) => keys.iter().find(|(known, _)| known == key).map(|(_, value)| value),
            _ => None,
        }
    }

    pub fn get_mut(&mut self, key: &str) -> Option<&mut Node> {
        match self {
            Node::Object(keys) => keys.iter_mut().find(|(known, _)| known == key).map(|(_, value)| value),
            _ => None,
        }
    }

    /// Replaces the value of `key` where it stands, or appends the key. Not an object: nothing happens.
    pub fn set(&mut self, key: &str, value: Node) {
        let Node::Object(keys) = self else { return };
        match keys.iter_mut().find(|(known, _)| known == key) {
            Some((_, slot)) => *slot = value,
            None => keys.push((key.to_string(), value)),
        }
    }

    pub fn remove(&mut self, key: &str) -> bool {
        let Node::Object(keys) = self else { return false };
        let before = keys.len();
        keys.retain(|(known, _)| known != key);
        keys.len() != before
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Node::String(text) => Some(text),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Node::Bool(value) => Some(*value),
            _ => None,
        }
    }

    pub fn to_value(&self) -> Value {
        match self {
            Node::Null => Value::Null,
            Node::Bool(value) => Value::Bool(*value),
            Node::Number(text) => serde_json::from_str(text).unwrap_or(Value::Null),
            Node::String(text) => Value::String(text.clone()),
            Node::Array(items) => Value::Array(items.iter().map(Node::to_value).collect()),
            Node::Object(keys) => Value::Object(keys.iter().map(|(key, value)| (key.clone(), value.to_value())).collect()),
        }
    }
}
