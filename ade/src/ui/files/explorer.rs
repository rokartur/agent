//! The file tree's model: its nodes from the listing's paths, the mentions a dragged row carries, the crumbs over a
//! file and the git status a folder rolls up from its files (`file-explorer.ts`).

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};

use gpui_kit::SharedString;

/// `@path` for a row of the tree, a folder's trailing `/` dropped; None for the root.
pub fn mention(path: &str) -> Option<String> {
    let relative = path.trim_matches('/');
    (!relative.is_empty()).then(|| format!("@{relative}"))
}

/// The mentions a drag from `path` carries: the selection when the row is in it, else the row alone.
pub fn dragged(path: &str, selection: &[String]) -> String {
    let one = [path.to_string()];
    let dragged = if selection.iter().any(|selected| selected == path) { selection } else { &one };
    dragged.iter().filter_map(|path| mention(path)).collect::<Vec<_>>().join(" ")
}

/// What a drop of `value` adds at the end of `draft`; None for anything but mentions of paths inside the folder. The
/// CLI reads `@paths`, so a drop never brings another line or an absolute path.
pub fn mention_suffix(draft: &str, value: &str) -> Option<String> {
    let paths = value.strip_prefix('@').filter(|_| !value.contains(['\r', '\n', '\0']))?;
    for path in paths.split(" @") {
        let drive = path.as_bytes().first().is_some_and(u8::is_ascii_alphabetic) && path.as_bytes().get(1) == Some(&b':');
        if path.is_empty() || drive || path.split(['\\', '/']).any(|part| matches!(part, "" | "." | "..")) {
            return None;
        }
    }
    let gap = if draft.is_empty() || draft.ends_with(char::is_whitespace) { "" } else { " " };
    Some(format!("{gap}{value} "))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Crumb {
    pub label: String,
    pub path: String,
}

/// From the session's folder to `path`; the crumb of a folder ends in `/`, as its id in the tree does.
pub fn breadcrumbs(root: &str, path: &str) -> Vec<Crumb> {
    let mut crumbs = vec![Crumb { label: root.into(), path: String::new() }];
    let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    for (index, part) in parts.iter().enumerate() {
        let prefix = parts[..=index].join("/");
        let file = index == parts.len() - 1 && !path.ends_with('/');
        crumbs.push(Crumb { label: part.to_string(), path: if file { prefix } else { format!("{prefix}/") } });
    }
    crumbs
}

/// Strongest first: a conflict outweighs an edit, an edit a deletion.
const SEVERITY: &str = "!MDAU";

/// The strongest status of anything under each folder, by the folder's id.
pub fn folder_statuses(changes: &HashMap<String, String>) -> HashMap<String, String> {
    let rank = |status: &str| SEVERITY.find(status).unwrap_or(SEVERITY.len());
    let mut found: HashMap<String, String> = HashMap::new();
    for (path, status) in changes {
        for (slash, _) in path.match_indices('/') {
            let best = found.entry(path[..=slash].to_string()).or_insert_with(|| status.clone());
            if rank(status) < rank(best) {
                *best = status.clone();
            }
        }
    }
    found
}

/// The word a status letter stands for.
pub fn status_label(status: &str) -> &str {
    match status {
        "A" => "Added",
        "M" => "Modified",
        "D" => "Deleted",
        "U" => "Untracked",
        "!" => "Conflicted",
        other => other,
    }
}

/// The paths that hold every word of `query`, case aside.
pub fn filter(paths: &[String], query: &str) -> Vec<String> {
    let query = query.to_lowercase();
    let words: Vec<&str> = query.split_whitespace().collect();
    paths
        .iter()
        .filter(|path| {
            let path = path.to_lowercase();
            words.iter().all(|word| path.contains(word))
        })
        .cloned()
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    /// The path; a folder's ends in `/`.
    pub id: SharedString,
    pub label: SharedString,
    /// None for a file.
    pub children: Option<Vec<Node>>,
}

#[derive(Default)]
struct Folder<'a> {
    folders: BTreeMap<&'a str, Folder<'a>>,
    files: Vec<&'a str>,
}

/// `paths` as nested nodes, folders first, each level by name.
pub fn tree(paths: &[String]) -> Vec<Node> {
    let mut root = Folder::default();
    for path in paths {
        let (folders, file) = path.rsplit_once('/').map_or((None, path.as_str()), |(folders, file)| (Some(folders), file));
        let mut folder = &mut root;
        for part in folders.into_iter().flat_map(|folders| folders.split('/')) {
            folder = folder.folders.entry(part).or_default();
        }
        if !file.is_empty() {
            folder.files.push(file);
        }
    }
    nodes(root, "")
}

fn nodes(folder: Folder, prefix: &str) -> Vec<Node> {
    let mut folders: Vec<_> = folder.folders.into_iter().collect();
    folders.sort_by(|a, b| natural(a.0, b.0));
    let mut files = folder.files;
    files.sort_by(|a, b| natural(a, b));
    let folders = folders.into_iter().map(|(name, inner)| {
        let id = format!("{prefix}{name}/");
        let children = nodes(inner, &id);
        Node { id: id.into(), label: name.to_string().into(), children: Some(children) }
    });
    folders.chain(files.into_iter().map(|name| Node { id: format!("{prefix}{name}").into(), label: name.to_string().into(), children: None })).collect()
}

/// A row the tree shows: its node and how deep it lies, 1 for the top.
pub struct Row<'a> {
    pub node: &'a Node,
    pub depth: usize,
}

/// The rows in the order they show; shift, the arrows and a drag work on these, never on a hidden one.
pub fn rows<'a>(nodes: &'a [Node], expanded: &HashSet<SharedString>) -> Vec<Row<'a>> {
    fn visit<'a>(nodes: &'a [Node], depth: usize, expanded: &HashSet<SharedString>, rows: &mut Vec<Row<'a>>) {
        for node in nodes {
            rows.push(Row { node, depth });
            if let Some(children) = node.children.as_ref().filter(|_| expanded.contains(&node.id)) {
                visit(children, depth + 1, expanded, rows);
            }
        }
    }
    let mut rows = Vec::new();
    visit(nodes, 1, expanded, &mut rows);
    rows
}

/// The ids of every folder in `nodes`.
pub fn folders(nodes: &[Node]) -> Vec<SharedString> {
    nodes.iter().filter_map(|node| Some((node, node.children.as_ref()?))).flat_map(|(node, children)| std::iter::once(node.id.clone()).chain(folders(children))).collect()
}

/// What a click with shift selects.
pub fn range(order: &[SharedString], anchor: Option<&str>, id: &str) -> Vec<String> {
    let place = |id: &str| order.iter().position(|row| row == id);
    let Some(to) = place(id) else { return Vec::new() };
    let Some(from) = anchor.and_then(place) else { return vec![id.into()] };
    order[from.min(to)..=from.max(to)].iter().map(ToString::to_string).collect()
}

/// The order of `Intl.Collator("en-US", { numeric: true, sensitivity: "base" })` for the names files have: punctuation,
/// numbers by their value, then letters without their case and accents.
pub fn natural(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        let (Some(&left), Some(&right)) = (a.peek(), b.peek()) else { return a.peek().is_some().cmp(&b.peek().is_some()) };
        let order = if left.is_ascii_digit() && right.is_ascii_digit() {
            let (left, right) = (number(&mut a), number(&mut b));
            left.len().cmp(&right.len()).then_with(|| left.cmp(&right))
        } else {
            a.next();
            b.next();
            weight(left).cmp(&weight(right))
        };
        if order != Ordering::Equal {
            return order;
        }
    }
}

fn number(chars: &mut std::iter::Peekable<std::str::Chars>) -> String {
    let mut digits = String::new();
    while let Some(digit) = chars.next_if(char::is_ascii_digit) {
        digits.push(digit);
    }
    digits.trim_start_matches('0').to_string()
}

fn weight(char: char) -> (u8, u32) {
    const PUNCTUATION: &str = " _-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";
    if let Some(at) = PUNCTUATION.find(char) {
        return (0, at as u32);
    }
    if char.is_ascii_digit() {
        return (1, char as u32);
    }
    let lower = char.to_lowercase().next().unwrap_or(char);
    let base = match lower {
        'à'..='å' | 'ā' | 'ă' | 'ą' => 'a',
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => 'c',
        'ď' => 'd',
        'è'..='ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => 'e',
        'ĝ' | 'ğ' | 'ġ' | 'ģ' => 'g',
        'ì'..='ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' => 'i',
        'ñ' | 'ń' | 'ņ' | 'ň' => 'n',
        'ò'..='ö' | 'ō' | 'ŏ' | 'ő' => 'o',
        'ŕ' | 'ŗ' | 'ř' => 'r',
        'ś' | 'ŝ' | 'ş' | 'š' => 's',
        'ţ' | 'ť' => 't',
        'ù'..='ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => 'u',
        'ý' | 'ÿ' => 'y',
        'ź' | 'ż' | 'ž' => 'z',
        other => other,
    };
    // `ł` is a letter of its own after `l`; doubled, the others leave it room.
    if base == 'ł' { (2, 'l' as u32 * 2 + 1) } else { (2, base as u32 * 2) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(paths: &[&str]) -> Vec<String> {
        paths.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn a_dragged_row_mentions_its_path_without_a_trailing_slash() {
        assert_eq!(mention("src/a.rs").as_deref(), Some("@src/a.rs"));
        assert_eq!(mention("src/lib/").as_deref(), Some("@src/lib"));
        assert_eq!((mention("/"), mention("")), (None, None));
    }

    #[test]
    fn dragging_a_selected_row_takes_the_whole_selection_another_row_only_itself() {
        let selection = paths(&["a.rs", "b.rs"]);
        assert_eq!(dragged("b.rs", &selection), "@a.rs @b.rs");
        assert_eq!(dragged("c.rs", &selection), "@c.rs");
    }

    #[test]
    fn ranges_include_only_visible_rows_in_their_order_also_backwards() {
        let nodes = tree(&paths(&["docs/a.md", "src/a.rs", "z", "a"]));
        let order: Vec<SharedString> = rows(&nodes, &HashSet::from(["docs/".into()])).iter().map(|row| row.node.id.clone()).collect();
        assert_eq!(order, ["docs/", "docs/a.md", "src/", "a", "z"]);
        assert_eq!(range(&order, Some("a"), "docs/a.md"), ["docs/a.md", "src/", "a"]);
        assert_eq!(range(&order, Some("src/a.rs"), "a"), ["a"]);
        assert!(range(&order, Some("a"), "src/a.rs").is_empty());
    }

    #[test]
    fn a_drop_keeps_the_message_and_adds_one_separated_mention_for_every_path() {
        assert_eq!(mention_suffix("", "@docs/a file.md").as_deref(), Some("@docs/a file.md "));
        assert_eq!(mention_suffix("Read", "@docs/a.md @docs/b.md").as_deref(), Some(" @docs/a.md @docs/b.md "));
        assert_eq!(mention_suffix("Read\n", "@src").as_deref(), Some("@src "));
        for bad in ["", "plain text", "@", "@../notes", "@a @/tmp/outside", "@a\n/check", "@a\0b"] {
            assert_eq!(mention_suffix("Read", bad), None, "{bad:?}");
        }
    }

    #[test]
    fn breadcrumbs_lead_from_the_folder_to_the_file() {
        let crumbs = |path| breadcrumbs("repo", path).into_iter().map(|crumb| (crumb.label, crumb.path)).collect::<Vec<_>>();
        let expected = [("repo", ""), ("src", "src/"), ("lib", "src/lib/"), ("a.rs", "src/lib/a.rs")];
        assert_eq!(crumbs("src/lib/a.rs"), expected.map(|(label, path)| (label.to_string(), path.to_string())));
        assert_eq!(crumbs(""), [("repo".to_string(), String::new())]);
    }

    #[test]
    fn a_folder_shows_the_strongest_change_of_anything_under_it() {
        let changes = [("src/a.rs", "M"), ("src/new.rs", "U"), ("docs/x.md", "!"), ("b.txt", "D")];
        let found = folder_statuses(&changes.iter().map(|(path, status)| (path.to_string(), status.to_string())).collect());
        assert_eq!((found["src/"].as_str(), found["docs/"].as_str(), found.get("empty/")), ("M", "!", None));
    }

    #[test]
    fn names_sort_as_people_count() {
        let mut names = vec!["b10", "B2", "ąb", "a", "_x", ".git", "10", "9", "Zoe", "łan", "lz", "ma"];
        names.sort_by(|a, b| natural(a, b));
        assert_eq!(names, ["_x", ".git", "9", "10", "a", "ąb", "B2", "b10", "lz", "łan", "ma", "Zoe"]);
    }
}
