//! A Jupyter notebook as its cells (`file-preview-notebook.ts`). What would run in one (HTML, JavaScript, widgets) never
//! does: its plain text stands in.

use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Output {
    Text(String),
    /// A picture's type and bytes.
    Image(&'static str, Vec<u8>),
    Error(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CellKind {
    Markdown,
    Code,
    Raw,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cell {
    pub kind: CellKind,
    pub source: String,
    pub outputs: Vec<Output>,
    pub count: Option<i64>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Notebook {
    pub language: String,
    pub cells: Vec<Cell>,
}

fn joined(value: &Value) -> String {
    match value {
        Value::Array(parts) => parts.iter().map(|part| part.as_str().unwrap_or_default()).collect(),
        Value::String(text) => text.clone(),
        _ => String::new(),
    }
}

/// `text` without the colors of a terminal.
fn strip_ansi(text: &str) -> String {
    let mut parts = text.split("\u{1b}[");
    let mut plain = parts.next().unwrap_or_default().to_string();
    for part in parts {
        let end = part.find(|char: char| !char.is_ascii_digit() && char != ';').unwrap_or(part.len());
        match part[end..].strip_prefix('m') {
            Some(rest) => plain.push_str(rest),
            None => plain.extend(["\u{1b}[", part]),
        }
    }
    plain
}

fn output(raw: &Value) -> Option<Output> {
    match raw["output_type"].as_str()? {
        "stream" => Some(Output::Text(joined(&raw["text"]))),
        "error" => {
            let text = match &raw["traceback"] {
                Value::Array(lines) => lines.iter().map(|line| line.as_str().map_or_else(|| line.to_string(), str::to_string)).collect::<Vec<_>>().join("\n"),
                _ => format!("{}: {}", joined(&raw["ename"]), joined(&raw["evalue"])),
            };
            Some(Output::Error(strip_ansi(&text)))
        }
        "execute_result" | "display_data" => {
            use base64::Engine as _;
            let data = &raw["data"];
            for mime in ["image/png", "image/jpeg", "image/gif"] {
                let value: String = joined(&data[mime]).split_whitespace().collect();
                if let Some(bytes) = (!value.is_empty()).then(|| base64::engine::general_purpose::STANDARD.decode(value).ok()).flatten() {
                    return Some(Output::Image(mime, bytes));
                }
            }
            let svg = joined(&data["image/svg+xml"]);
            if !svg.is_empty() {
                return Some(Output::Image("image/svg+xml", svg.into_bytes()));
            }
            let text = [&data["text/plain"], &data["text/markdown"]].into_iter().map(joined).find(|text| !text.is_empty());
            text.or_else(|| data.get("text/html").map(|_| "[HTML output is not shown]".to_string())).map(Output::Text)
        }
        _ => None,
    }
}

pub fn parse(text: &str) -> Result<Notebook, &'static str> {
    let raw: Value = serde_json::from_str(text).map_err(|_| "This file is not a Jupyter notebook: it is not valid JSON.")?;
    let cells = raw["cells"].as_array().ok_or("This file is not a Jupyter notebook: it has no cells.")?;
    let metadata = &raw["metadata"];
    let language = metadata["language_info"]["name"].as_str().or(metadata["kernelspec"]["language"].as_str()).unwrap_or("python").to_string();
    let cells = cells
        .iter()
        .map(|cell| Cell {
            kind: match cell["cell_type"].as_str() {
                Some("markdown") => CellKind::Markdown,
                Some("code") => CellKind::Code,
                _ => CellKind::Raw,
            },
            source: joined(&cell["source"]),
            outputs: cell["outputs"].as_array().into_iter().flatten().filter_map(output).collect(),
            count: cell["execution_count"].as_i64(),
        })
        .collect();
    Ok(Notebook { language, cells })
}
