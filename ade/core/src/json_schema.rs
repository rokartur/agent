//! JSON Schema (draft 2020-12) as the result of a turn is checked against it: what `problem` lets through is checked
//! in full, and a keyword that asks for something this module does not check is refused before the agent starts.

use std::collections::{HashMap, HashSet};

use regex_automata::meta::Regex;
use serde_json::{Map, Value};

/// The schema travels with the message into the prompt of its turn.
const MAX_CHARS: usize = 32_000;
/// References may fan out without a loop, so a small schema can ask for more checks than anyone waits for.
const MAX_STEPS: u32 = 500_000;
const MAX_DEPTH: u32 = 400;
const MAX_FOUND: usize = 20;

const TYPES: [&str; 7] = ["null", "boolean", "integer", "number", "string", "array", "object"];
const ONE: [&str; 5] = ["additionalProperties", "items", "not", "propertyNames", "contains"];
const LISTS: [&str; 4] = ["prefixItems", "anyOf", "oneOf", "allOf"];
const NAMED: [&str; 4] = ["properties", "patternProperties", "$defs", "definitions"];
const COUNTS: [&str; 6] = ["minItems", "maxItems", "minLength", "maxLength", "minProperties", "maxProperties"];
const NUMBERS: [&str; 5] = ["minimum", "maximum", "exclusiveMinimum", "exclusiveMaximum", "multipleOf"];
const UNCHECKED: [&str; 12] =
    ["if", "then", "else", "dependencies", "dependentRequired", "dependentSchemas", "unevaluatedItems", "unevaluatedProperties", "additionalItems", "minContains", "maxContains", "$dynamicRef"];

/// Why `schema` cannot be used, or None when it can.
pub fn problem(schema: &Value) -> Option<String> {
    if !schema.is_object() {
        return Some("The output schema is a JSON Schema object.".into());
    }
    if schema.to_string().chars().count() > MAX_CHARS {
        return Some(format!("The output schema is larger than {MAX_CHARS} characters."));
    }
    usable(schema, schema, "#").err().map(|reason| format!("The output schema is not a usable JSON Schema: {reason}."))
}

fn usable<'a>(root: &'a Value, schema: &'a Value, at: &str) -> Result<(), String> {
    let fields = match schema {
        Value::Bool(_) => return Ok(()),
        Value::Object(fields) => fields,
        _ => return Err(format!("{at} is neither an object nor true or false")),
    };
    for (key, value) in fields {
        let here = format!("{at}/{key}");
        let wrong = || Err(format!("{here} does not read"));
        match key.as_str() {
            key if UNCHECKED.contains(&key) => return Err(format!("{at} uses `{key}`, which is not supported")),
            key if ONE.contains(&key) => usable(root, value, &here)?,
            key if LISTS.contains(&key) => {
                let Some(list) = value.as_array().filter(|list| !list.is_empty()) else { return wrong() };
                for (index, one) in list.iter().enumerate() {
                    usable(root, one, &format!("{here}/{index}"))?;
                }
            }
            key if NAMED.contains(&key) => {
                let Some(named) = value.as_object() else { return wrong() };
                for (name, one) in named {
                    if key == "patternProperties" && Regex::new(name).is_err() {
                        return Err(format!("{here} has a pattern that does not read"));
                    }
                    usable(root, one, &format!("{here}/{name}"))?;
                }
            }
            key if COUNTS.contains(&key) && value.as_u64().is_none() => return wrong(),
            key if NUMBERS.contains(&key) && !value.is_number() => return wrong(),
            "multipleOf" if value.as_f64().is_none_or(|of| of <= 0.0) => return wrong(),
            "type" if !kinds(value).is_some_and(|kinds| !kinds.is_empty() && kinds.iter().all(|kind| TYPES.contains(kind))) => return wrong(),
            "enum" if value.as_array().is_none_or(Vec::is_empty) => return wrong(),
            "required" if !value.as_array().is_some_and(|names| names.iter().all(Value::is_string)) => return wrong(),
            "uniqueItems" if !value.is_boolean() => return wrong(),
            "pattern" if value.as_str().is_none_or(|pattern| Regex::new(pattern).is_err()) => return wrong(),
            "$ref" => {
                let Some(name) = value.as_str() else { return wrong() };
                if target(root, name).is_none() {
                    return Err(format!("{here} names nothing in the schema"));
                }
                if loops(root, name, &mut Vec::new(), &mut HashSet::new()) {
                    return Err(format!("{here} refers back to itself"));
                }
            }
            // Titles, defaults, formats and words of other tools say nothing a value is held to.
            _ => {}
        }
    }
    Ok(())
}

fn kinds(value: &Value) -> Option<Vec<&str>> {
    match value {
        Value::String(kind) => Some(vec![kind]),
        Value::Array(kinds) => kinds.iter().map(Value::as_str).collect(),
        _ => None,
    }
}

fn target<'a>(root: &'a Value, name: &str) -> Option<&'a Value> {
    root.pointer(name.strip_prefix('#')?)
}

/// Whether following `name` comes back to it without going into a property or an item, which never ends.
fn loops<'a>(root: &'a Value, name: &'a str, active: &mut Vec<&'a str>, clear: &mut HashSet<&'a str>) -> bool {
    if active.contains(&name) {
        return true;
    }
    if clear.contains(name) {
        return false;
    }
    active.push(name);
    let mut same: Vec<&Value> = target(root, name).into_iter().collect();
    while let Some(schema) = same.pop() {
        if let Some(next) = schema["$ref"].as_str()
            && loops(root, next, active, clear)
        {
            return true;
        }
        same.extend(["anyOf", "oneOf", "allOf"].iter().filter_map(|key| schema[key].as_array()).flatten());
        same.extend(schema.get("not"));
    }
    active.pop();
    clear.insert(name);
    false
}

/// What in `value` does not fit a schema `problem` has nothing against; empty when it fits.
pub fn mismatches(schema: &Value, value: &Value) -> Vec<String> {
    let mut check = Check { root: schema, patterns: HashMap::new(), steps: 0 };
    let mut found = Vec::new();
    check.value(schema, value, "result", 0, &mut found);
    if check.steps > MAX_STEPS {
        return vec!["The schema takes too long to check against this result. Make one of them smaller.".into()];
    }
    found.truncate(MAX_FOUND);
    found
}

struct Check<'a> {
    root: &'a Value,
    patterns: HashMap<&'a str, Option<Regex>>,
    steps: u32,
}

impl<'a> Check<'a> {
    fn value(&mut self, schema: &'a Value, value: &Value, at: &str, depth: u32, found: &mut Vec<String>) {
        self.steps += 1;
        if self.steps > MAX_STEPS {
            return;
        }
        if depth > MAX_DEPTH {
            found.push(format!("{at} is nested too deeply"));
            return;
        }
        let Some(fields) = schema.as_object() else {
            if *schema == Value::Bool(false) {
                found.push(format!("{at} is not allowed"));
            }
            return;
        };
        if let Some(name) = schema["$ref"].as_str()
            && let Some(target) = target(self.root, name)
        {
            self.value(target, value, at, depth + 1, found);
        }
        if let Some(kinds) = kinds(&schema["type"])
            && !kinds.iter().any(|kind| is_kind(value, kind))
        {
            found.push(format!("{at} must be {}, got {}", kinds.join(" or "), kind_of(value)));
            return;
        }
        if let Some(choices) = schema["enum"].as_array()
            && !choices.iter().any(|choice| same(choice, value))
        {
            found.push(format!("{at} must be one of {}", schema["enum"]));
        }
        if let Some(one) = fields.get("const")
            && !same(one, value)
        {
            found.push(format!("{at} must be {one}"));
        }
        self.combined(schema, value, at, depth, found);
        match value {
            Value::Object(object) => self.object(fields, object, at, depth, found),
            Value::Array(items) => self.array(fields, items, at, depth, found),
            Value::String(text) => self.text(fields, text, at, found),
            Value::Number(number) => bounds(fields, number.as_f64().unwrap_or_default(), at, found),
            _ => {}
        }
    }

    fn fits(&mut self, schema: &'a Value, value: &Value, at: &str, depth: u32) -> Vec<String> {
        let mut found = Vec::new();
        self.value(schema, value, at, depth + 1, &mut found);
        found
    }

    fn combined(&mut self, schema: &'a Value, value: &Value, at: &str, depth: u32, found: &mut Vec<String>) {
        for all in schema["allOf"].as_array().into_iter().flatten() {
            self.value(all, value, at, depth + 1, found);
        }
        for (key, exactly) in [("anyOf", false), ("oneOf", true)] {
            let Some(choices) = schema[key].as_array() else { continue };
            let tried: Vec<Vec<String>> = choices.iter().map(|choice| self.fits(choice, value, at, depth)).collect();
            match tried.iter().filter(|wrong| wrong.is_empty()).count() {
                0 => {
                    let why: Vec<&str> = tried.iter().filter_map(|wrong| wrong.first()).map(String::as_str).collect();
                    found.push(format!("{at} fits none of the choices: {}", why.join("; ")));
                }
                count if exactly && count > 1 => found.push(format!("{at} must fit exactly one of the choices, and fits {count}")),
                _ => {}
            }
        }
        if let Some(not) = schema.get("not")
            && self.fits(not, value, at, depth).is_empty()
        {
            found.push(format!("{at} is a value the schema rules out"));
        }
    }

    fn object(&mut self, fields: &'a Map<String, Value>, object: &Map<String, Value>, at: &str, depth: u32, found: &mut Vec<String>) {
        for name in fields.get("required").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
            if !object.contains_key(name) {
                found.push(format!("{at} is missing `{name}`"));
            }
        }
        count(fields, "Properties", object.len(), "properties", at, found);
        let named = fields.get("properties").and_then(Value::as_object);
        let patterns = fields.get("patternProperties").and_then(Value::as_object);
        for (name, value) in object {
            let here = format!("{at}.{name}");
            if let Some(names) = fields.get("propertyNames") {
                self.value(names, &Value::from(name.as_str()), &format!("the name of {here}"), depth + 1, found);
            }
            let mut known = false;
            if let Some(schema) = named.and_then(|named| named.get(name)) {
                known = true;
                self.value(schema, value, &here, depth + 1, found);
            }
            for (pattern, schema) in patterns.into_iter().flatten() {
                if self.matches(pattern, name) {
                    known = true;
                    self.value(schema, value, &here, depth + 1, found);
                }
            }
            match fields.get("additionalProperties") {
                Some(Value::Bool(false)) if !known => found.push(format!("{at} has `{name}`, which the schema does not allow")),
                Some(others) if !known => self.value(others, value, &here, depth + 1, found),
                _ => {}
            }
        }
    }

    fn array(&mut self, fields: &'a Map<String, Value>, items: &[Value], at: &str, depth: u32, found: &mut Vec<String>) {
        count(fields, "Items", items.len(), "items", at, found);
        if fields.get("uniqueItems") == Some(&Value::Bool(true)) && items.iter().map(Value::to_string).collect::<HashSet<_>>().len() < items.len() {
            found.push(format!("{at} has an item twice"));
        }
        let first = fields.get("prefixItems").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
        for (index, item) in items.iter().enumerate() {
            if let Some(schema) = first.get(index).or_else(|| fields.get("items")) {
                self.value(schema, item, &format!("{at}[{index}]"), depth + 1, found);
            }
        }
        if let Some(wanted) = fields.get("contains")
            && !items.iter().any(|item| self.fits(wanted, item, at, depth).is_empty())
        {
            found.push(format!("{at} has no item of the kind it must contain"));
        }
    }

    fn text(&mut self, fields: &'a Map<String, Value>, text: &str, at: &str, found: &mut Vec<String>) {
        count(fields, "Length", text.chars().count(), "characters", at, found);
        if let Some(pattern) = fields.get("pattern").and_then(Value::as_str)
            && !self.matches(pattern, text)
        {
            found.push(format!("{at} does not match the pattern {pattern}"));
        }
    }

    fn matches(&mut self, pattern: &'a str, text: &str) -> bool {
        self.patterns.entry(pattern).or_insert_with(|| Regex::new(pattern).ok()).as_ref().is_some_and(|regex| regex.is_match(text))
    }
}

fn count(fields: &Map<String, Value>, of: &str, has: usize, what: &str, at: &str, found: &mut Vec<String>) {
    let limit = |end: &str| fields.get(&format!("{end}{of}")).and_then(Value::as_u64);
    if let Some(min) = limit("min").filter(|min| (has as u64) < *min) {
        found.push(format!("{at} needs at least {min} {what}, has {has}"));
    }
    if let Some(max) = limit("max").filter(|max| has as u64 > *max) {
        found.push(format!("{at} takes at most {max} {what}, has {has}"));
    }
}

fn bounds(fields: &Map<String, Value>, number: f64, at: &str, found: &mut Vec<String>) {
    let limit = |key: &str| fields.get(key).and_then(Value::as_f64);
    if let Some(min) = limit("minimum").filter(|min| number < *min) {
        found.push(format!("{at} must be {min} or more"));
    }
    if let Some(max) = limit("maximum").filter(|max| number > *max) {
        found.push(format!("{at} must be {max} or less"));
    }
    if let Some(min) = limit("exclusiveMinimum").filter(|min| number <= *min) {
        found.push(format!("{at} must be more than {min}"));
    }
    if let Some(max) = limit("exclusiveMaximum").filter(|max| number >= *max) {
        found.push(format!("{at} must be less than {max}"));
    }
    if let Some(of) = limit("multipleOf") {
        let times = number / of;
        if (times - times.round()).abs() > 1e-9 {
            found.push(format!("{at} must be a multiple of {of}"));
        }
    }
}

fn is_kind(value: &Value, kind: &str) -> bool {
    match kind {
        // 2.0 is an integer in JSON Schema.
        "integer" => value.as_f64().is_some_and(|number| number.fract() == 0.0),
        "number" => value.is_number(),
        _ => kind_of(value) == kind,
    }
}

fn kind_of(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

fn same(one: &Value, other: &Value) -> bool {
    one == other || (one.is_number() && other.is_number() && one.as_f64() == other.as_f64())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_result_that_does_not_fit_says_where_and_why() {
        let schema = json!({
            "type": "object",
            "required": ["status", "files"],
            "additionalProperties": false,
            "properties": {
                "status": {"enum": ["done", "blocked"]},
                "files": {"type": "array", "minItems": 1, "items": {"$ref": "#/$defs/file"}},
                "score": {"type": ["integer", "null"], "minimum": 0, "maximum": 10},
            },
            "$defs": {"file": {"type": "object", "required": ["path"], "properties": {"path": {"type": "string", "pattern": "^src/"}}}},
        });
        assert_eq!(problem(&schema), None);
        for fits in [json!({"status": "done", "files": [{"path": "src/a", "extra": 1}]}), json!({"status": "done", "files": [{"path": "src/a"}], "score": 2.0})] {
            assert_eq!(mismatches(&schema, &fits), Vec::<String>::new(), "{fits}");
        }
        let wrong = json!({"status": "maybe", "files": [{"path": "lib/a"}, {}, 3], "score": 11, "note": ""});
        let mut said = mismatches(&schema, &wrong);
        said.sort();
        assert_eq!(
            said,
            [
                "result has `note`, which the schema does not allow",
                "result.files[0].path does not match the pattern ^src/",
                "result.files[1] is missing `path`",
                "result.files[2] must be object, got number",
                "result.score must be 10 or less",
                r#"result.status must be one of ["done","blocked"]"#,
            ]
        );
        assert_eq!(mismatches(&schema, &json!([])), ["result must be object, got array"]);
    }

    #[test]
    fn every_keyword_it_takes_is_held_to() {
        for (schema, fits, not) in [
            (json!({"const": 1}), json!(1.0), json!(2)),
            (json!({"anyOf": [{"type": "string"}, {"type": "null"}]}), json!(null), json!(1)),
            (json!({"oneOf": [{"type": "integer"}, {"minimum": 5}]}), json!(2), json!(7)),
            (json!({"allOf": [{"type": "string"}, {"minLength": 2}]}), json!("ab"), json!("a")),
            (json!({"not": {"type": "string"}}), json!(1), json!("a")),
            (json!({"maxLength": 2}), json!("żó"), json!("abc")),
            (json!({"prefixItems": [{"type": "string"}], "items": {"type": "integer"}}), json!(["a", 1]), json!(["a", "b"])),
            (json!({"contains": {"const": 3}}), json!([1, 3]), json!([1, 2])),
            (json!({"uniqueItems": true}), json!([1, 2]), json!([1, 1])),
            (json!({"multipleOf": 0.1}), json!(0.3), json!(0.35)),
            (json!({"exclusiveMinimum": 0}), json!(0.5), json!(0)),
            (json!({"exclusiveMaximum": 1}), json!(0.5), json!(1)),
            (json!({"maxProperties": 1}), json!({"a": 1}), json!({"a": 1, "b": 1})),
            (json!({"patternProperties": {"^n_": {"type": "number"}}, "additionalProperties": {"type": "string"}}), json!({"n_a": 1, "b": "c"}), json!({"n_a": 1, "b": 2})),
            (json!({"propertyNames": {"pattern": "^[a-z]+$"}}), json!({"a": 1}), json!({"A": 1})),
            (json!({"properties": {"a": false}}), json!({}), json!({"a": 1})),
        ] {
            assert_eq!(problem(&schema), None, "{schema}");
            assert!(mismatches(&schema, &fits).is_empty(), "{schema} takes {fits}");
            assert!(!mismatches(&schema, &not).is_empty(), "{schema} does not take {not}");
        }
    }

    #[test]
    fn a_schema_it_cannot_hold_a_result_to_is_refused_first() {
        for (schema, why) in [
            (json!([]), "is a JSON Schema object"),
            (json!({"type": "strnig"}), "#/type does not read"),
            (json!({"properties": {"a": {"if": {}}}}), "#/properties/a uses `if`"),
            (json!({"items": [{}]}), "#/items is neither"),
            (json!({"pattern": "(?=a)"}), "#/pattern does not read"),
            (json!({"$ref": "#/$defs/gone"}), "names nothing"),
            (json!({"$ref": "https://example.com/schema"}), "names nothing"),
            (json!({"$ref": "#"}), "refers back to itself"),
            (json!({"$defs": {"a": {"anyOf": [{"$ref": "#/$defs/b"}]}, "b": {"$ref": "#/$defs/a"}}, "properties": {"x": {"$ref": "#/$defs/a"}}}), "refers back to itself"),
            (json!({"description": "x".repeat(MAX_CHARS)}), "larger than 32000"),
        ] {
            let said = problem(&schema).unwrap_or_default();
            assert!(said.contains(why), "{said}");
        }
        let tree = json!({"$defs": {"node": {"type": "object", "properties": {"next": {"$ref": "#/$defs/node"}}}}, "$ref": "#/$defs/node", "discriminator": {"propertyName": "kind"}});
        assert_eq!(problem(&tree), None, "a tree goes into a property at each turn");
        assert_eq!(mismatches(&tree, &json!({"next": {"next": 1}})), ["result.next.next must be object, got number"]);
    }

    #[test]
    fn references_that_fan_out_end() {
        let named: Map<String, Value> =
            (0..60).map(|at| (format!("s{at}"), json!({"allOf": [{"$ref": format!("#/$defs/s{}", at + 1)}, {"$ref": format!("#/$defs/s{}", at + 1)}]}))).chain([("s60".into(), json!({}))]).collect();
        let schema = json!({"$ref": "#/$defs/s0", "$defs": named});
        assert_eq!(problem(&schema), None);
        assert!(mismatches(&schema, &json!(1))[0].contains("too long"));
    }
}
