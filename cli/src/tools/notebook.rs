use serde_json::{Value, json};
use std::path::Path;

use super::check_target;
use super::hashline::{self, Anchors, str_arg};

/// Edits a Jupyter notebook (`.ipynb`) cell: `replace` (default), `insert`, or `delete`.
pub fn edit(input: &Value, cwd: &Path, anchors: &mut Anchors) -> Result<String, String> {
    let editor = anchors.editor.as_deref();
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

    // The indent the file has (Jupyter writes one space), so the untouched cells keep their lines.
    let indent = raw.lines().nth(1).map_or(" ", |line| &line[..line.len() - line.trim_start().len()]);
    let pretty = serde_json::to_string_pretty(&notebook).map_err(|e| format!("Cannot serialize notebook: {e}"))?;
    let reindent = |line: &str| {
        let text = line.trim_start_matches(' ');
        format!("{}{text}\n", indent.repeat((line.len() - text.len()) / 2))
    };
    let formatted: String = pretty.lines().map(reindent).collect();
    match editor.filter(|e| e.serves(&path)) {
        Some(editor) => editor.write(&path, &formatted)?,
        None => {
            hashline::replace_file(&path, formatted.as_bytes())?;
            anchors.wrote = hashline::write_mark(&crate::process::canonicalize(&path).unwrap_or(path), &raw, &formatted);
        }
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
            "cells": [{"id": "c1", "cell_type": "code", "metadata": {}, "execution_count": 3, "outputs": [{"output_type": "stream"}], "source": ["x = 1\n"]}],
            "metadata": {"kernelspec": {"name": "python3"}},
            "nbformat": 4,
            "nbformat_minor": 5
        });
        // Jupyter indents by one space.
        let jupyter = |notebook: &Value| serde_json::to_string_pretty(notebook).unwrap().replace("  ", " ") + "\n";
        std::fs::write(&nb, jupyter(&initial)).unwrap();
        let mut anchors = Anchors::new("s");
        let mut run = |input: Value| {
            let mut input = input;
            input["notebook_path"] = json!("demo.ipynb");
            let result = edit(&input, &dir, &mut anchors);
            (result, anchors.wrote.take(), serde_json::from_str::<Value>(&std::fs::read_to_string(&nb).unwrap()).unwrap())
        };
        let cells = |notebook: &Value| {
            let cells = notebook["cells"].as_array().unwrap().iter();
            cells.map(|cell| (cell["cell_type"].as_str().unwrap().to_string(), cell["source"].as_array().unwrap().iter().filter_map(Value::as_str).collect::<String>())).collect::<Vec<_>>()
        };
        let list = |rows: &[(&str, &str)]| rows.iter().map(|(kind, source)| (kind.to_string(), source.to_string())).collect::<Vec<_>>();

        let (replaced, mark, after) = run(json!({"cell_id": "c1", "new_source": "x = 2\ny = 3"}));
        assert!(replaced.unwrap().starts_with("Replaced cell 0 in "));
        assert_eq!(after["cells"][0]["source"], json!(["x = 2\n", "y = 3"]));
        assert_eq!((&after["metadata"], &after["nbformat"]), (&initial["metadata"], &initial["nbformat"]));
        assert_eq!((mark.as_ref().unwrap()["removed"].as_u64(), mark.unwrap()["added"].as_u64()), (Some(1), Some(2)), "only the source lines are the agent's");
        assert_eq!(std::fs::read_to_string(&nb).unwrap(), jupyter(&after));

        // After the cell an id names, before the cell a number names, and first with neither.
        run(json!({"cell_id": "c1", "edit_mode": "insert", "cell_type": "markdown", "new_source": "# After"})).0.unwrap();
        run(json!({"cell_number": 1, "edit_mode": "insert", "new_source": "between"})).0.unwrap();
        let (_, _, after) = run(json!({"edit_mode": "insert", "cell_type": "markdown", "new_source": "# First"}));
        assert_eq!(cells(&after), list(&[("markdown", "# First"), ("code", "x = 2\ny = 3"), ("code", "between"), ("markdown", "# After")]));
        assert_eq!((&after["cells"][2]["outputs"], &after["cells"][2]["execution_count"]), (&json!([]), &Value::Null));
        assert!(after["cells"][3].get("outputs").is_none());

        // A code cell turned to markdown drops its outputs, and gets them back as code.
        let (_, _, after) = run(json!({"cell_number": 1, "cell_type": "markdown", "new_source": "text"}));
        assert!(after["cells"][1]["cell_type"] == "markdown" && after["cells"][1].get("outputs").is_none() && after["cells"][1].get("execution_count").is_none());
        let (_, _, after) = run(json!({"cell_id": "c1", "cell_type": "code", "new_source": "x = 4"}));
        assert_eq!((&after["cells"][1]["cell_type"], &after["cells"][1]["outputs"]), (&json!("code"), &json!([])));

        run(json!({"cell_id": "c1", "edit_mode": "delete"})).0.unwrap();
        let (_, _, after) = run(json!({"cell_number": 0, "edit_mode": "delete"}));
        assert_eq!(cells(&after), list(&[("code", "between"), ("markdown", "# After")]));

        for (input, error) in [
            (json!({"new_source": "x"}), "Provide `cell_id` or `cell_number`."),
            (json!({"cell_number": 9, "new_source": "x"}), "cell_number 9 is out of range (2 cells)."),
            (json!({"cell_id": "c1", "edit_mode": "delete"}), "No cell with id \"c1\""),
            (json!({"cell_number": 0}), "new_source"),
        ] {
            let (result, mark, unchanged) = run(input);
            assert!(result.unwrap_err().contains(error), "{error}");
            assert!(mark.is_none() && unchanged == after);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
