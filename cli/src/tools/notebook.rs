use serde_json::{Value, json};
use std::path::Path;

use super::check_target;
use super::hashline::{self, str_arg};

/// Edits a Jupyter notebook (`.ipynb`) cell: `replace` (default), `insert`, or `delete`.
pub fn edit(input: &Value, cwd: &Path, editor: Option<&dyn hashline::EditorFiles>) -> Result<String, String> {
    let path = hashline::resolve(cwd, str_arg(input, "notebook_path")?);
    check_target(&path)?;
    let raw = match editor.filter(|e| e.serves(&path)) {
        Some(editor) => editor.read(&path)?,
        None => std::fs::read_to_string(&path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?,
    };
    let mut notebook: Value = serde_json::from_str(&raw).map_err(|e| format!("{} is not valid notebook JSON: {e}", path.display()))?;
    let cells = notebook["cells"].as_array_mut().ok_or_else(|| format!("{} has no `cells` array.", path.display()))?;
    let mode = input["edit_mode"].as_str().unwrap_or("replace");
    let cell_id = input["cell_id"].as_str().filter(|s| !s.is_empty());
    let cell_number = input["cell_number"].as_u64().map(|n| n as usize);

    let find_index = |cells: &[Value]| -> Result<usize, String> {
        if let Some(id) = cell_id {
            cells.iter().position(|c| c["id"].as_str() == Some(id)).ok_or_else(|| format!("No cell with id \"{id}\" in {}.", path.display()))
        } else if let Some(n) = cell_number {
            if n < cells.len() { Ok(n) } else { Err(format!("cell_number {n} is out of range ({} cells).", cells.len())) }
        } else {
            Err("Provide `cell_id` or `cell_number`.".into())
        }
    };

    let summary = match mode {
        "replace" => {
            let idx = find_index(cells)?;
            let source = str_arg(input, "new_source")?;
            let cell = cells[idx].as_object_mut().ok_or("Cell is not a JSON object.")?;
            cell.insert("source".into(), to_source_lines(source));
            if let Some(kind) = input["cell_type"].as_str() {
                cell.insert("cell_type".into(), json!(kind));
                if kind == "markdown" {
                    cell.remove("outputs");
                    cell.remove("execution_count");
                } else {
                    cell.entry("outputs").or_insert_with(|| json!([]));
                    cell.entry("execution_count").or_insert(Value::Null);
                }
            }
            format!("Replaced cell {idx} in {}.", path.display())
        }
        "insert" => {
            let source = str_arg(input, "new_source")?;
            let kind = input["cell_type"].as_str().unwrap_or("code");
            let idx = if let Some(id) = cell_id {
                cells.iter().position(|c| c["id"].as_str() == Some(id)).ok_or_else(|| format!("No cell with id \"{id}\" in {}.", path.display()))? + 1
            } else if let Some(n) = cell_number {
                n.min(cells.len())
            } else {
                0
            };
            let id = format!("cell-{}", crate::api::oauth::random_hex(4));
            let mut cell = json!({
                "id": id,
                "cell_type": kind,
                "metadata": {},
                "source": to_source_lines(source),
            });
            if kind == "code" {
                cell["execution_count"] = Value::Null;
                cell["outputs"] = json!([]);
            }
            cells.insert(idx, cell);
            format!("Inserted {kind} cell at index {idx} (id {id}) in {}.", path.display())
        }
        "delete" => {
            let idx = find_index(cells)?;
            cells.remove(idx);
            format!("Deleted cell {idx} from {}.", path.display())
        }
        other => return Err(format!("Unknown edit_mode \"{other}\". Use replace, insert, or delete.")),
    };

    let mut formatted = serde_json::to_string_pretty(&notebook).map_err(|e| format!("Cannot serialize notebook: {e}"))?;
    formatted.push('\n');
    match editor.filter(|e| e.serves(&path)) {
        Some(editor) => editor.write(&path, &formatted)?,
        None => hashline::replace_file(&path, formatted.as_bytes())?,
    }
    Ok(summary)
}

/// Splits source text into Jupyter's line-array format (every line except the last ends in `\n`).
fn to_source_lines(source: &str) -> Value {
    if source.is_empty() {
        return json!([]);
    }
    let normalized = source.replace("\r\n", "\n");
    let lines: Vec<&str> = normalized.split_inclusive('\n').collect();
    json!(lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notebook_edit_replaces_inserts_and_deletes_cells() {
        let dir = std::env::temp_dir().join(format!("agent-nb-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let nb = dir.join("demo.ipynb");
        let initial = json!({
            "cells": [{"id": "c1", "cell_type": "code", "metadata": {}, "execution_count": null, "outputs": [], "source": ["x = 1\n"]}],
            "metadata": {},
            "nbformat": 4,
            "nbformat_minor": 5
        });
        std::fs::write(&nb, serde_json::to_string_pretty(&initial).unwrap()).unwrap();

        edit(&json!({"notebook_path": "demo.ipynb", "cell_id": "c1", "new_source": "x = 2\ny = 3"}), &dir, None).unwrap();
        let after: Value = serde_json::from_str(&std::fs::read_to_string(&nb).unwrap()).unwrap();
        assert_eq!(after["cells"][0]["source"], json!(["x = 2\n", "y = 3"]));

        edit(&json!({"notebook_path": "demo.ipynb", "cell_id": "c1", "edit_mode": "insert", "cell_type": "markdown", "new_source": "# Title"}), &dir, None).unwrap();
        let after: Value = serde_json::from_str(&std::fs::read_to_string(&nb).unwrap()).unwrap();
        assert_eq!(after["cells"].as_array().unwrap().len(), 2);
        assert_eq!(after["cells"][1]["cell_type"], "markdown");
        assert_eq!(after["cells"][1]["source"], json!(["# Title"]));

        edit(&json!({"notebook_path": "demo.ipynb", "cell_number": 0, "edit_mode": "delete"}), &dir, None).unwrap();
        let after: Value = serde_json::from_str(&std::fs::read_to_string(&nb).unwrap()).unwrap();
        assert_eq!(after["cells"].as_array().unwrap().len(), 1);
        assert_eq!(after["cells"][0]["cell_type"], "markdown");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
