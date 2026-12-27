#!/usr/bin/env python3
"""Verify that plans/ade-t3-parity.md covers every registry of the desktop app (core, host, native window, tests).

Dynamically extracts canonical registries directly from the current repository tree:
  1.  window_commands       - ade/src/ui/keys/commands.rs (every spec(...) of the keymap)
  2.  host_functions        - every public function of ade/host/src that the window (ade/src) calls or passes on
  3.  host_events           - every event name ade/host/src and ade/src give to .emit / .emit_to
  4.  host_actions          - enums SessionAction, ForgeKind, ForgeAction, Opened (ade/host/src) and Bench (ade/src/bench.rs)
  5.  core_settings         - ade/core/src/store.rs & wake.rs (Settings, nested structs, enums)
  6.  core_events           - ade/core/src/event.rs (Event enum variants)
  7.  core_agents           - ade/core/src/agents/mod.rs (Agent adapters + KNOWN agents)
  8.  core_layout_tabs      - ade/core/src/layout.rs (Tab enum variants)
  9.  core_sidebar_activity - ade/core/src/{sidebar,store,activity}.rs (Status, Section, Activity::Kind)
  10. core_wake             - ade/core/src/wake.rs (Kind, Reaction)
  11. core_review           - ade/core/src/review_git.rs (ReviewMode, DiffScope, CommitMode, CommitErrorKind)
  12. core_worktree         - ade/core/src/workspace/{plan,job,recover}.rs (Mode, Stage, Event, RecoverKind, Keep)
  13. core_policy           - ade/core/src/policy.rs (Policy fields)
  14. app_flags             - flags of ade/src/bench.rs (asked) and ade/host/src/lib.rs (command, HARNESS)
  15. window_places_and_e2e - ade/src/ui/nav.rs (Page, BotPlace, Go) + ade/web/e2e/*.e2e.ts suites
  16. window_tests          - plans/ade-tauri-window-tests.md (every window test of 0.1.138)

Until the window was rewritten in gpui, registries 1 to 4, 14 and 15 read ade/web/src and ade/tauri. None was dropped;
these entries went with their subject, and nothing replaces them:
  - the web page's own marks first_paint, mark and finish_bench: ade/src/bench.rs measures without a page;
  - pop_out, reveal_pop_out, request_pop_in and return_pop_out with the events return_pop_out and popped_in: a popped
    out tab is a second window of the same process (ade/src/ui/workspace/popout.rs), so the host has no part in it;
  - --remote-debugging-port, which was Chromium's: --harness starts the app for the end to end tests;
  - the router's paths: Page, BotPlace and Go name what the window can show.
A host function that no window code calls is no entry: a row that still names one fails as stale.

Coverage matching is strictly exact on backticked tokens in the `Źródło` column of valid 6-column
Markdown tables (with `{a,b}` brace expansion). Prose outside tables or outside backticks never
counts toward coverage, so adding a new entry to any registry fails the check until explicitly mapped.

Works with any `--actions` table of the same columns. The frozen audit register plans/ade-t3-evidence/ade-actions.md
names the entries of the old app, so it can no longer pass; the parity table keeps its IDs as aliases.
"""

from __future__ import annotations

import argparse
import functools
import glob
import json
import os
import re
import sys
from dataclasses import dataclass, field
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
# The main parity table is canonical; plans/ade-t3-evidence/ade-actions.md is the frozen audit register it absorbed.
DEFAULT_ACTIONS = Path("plans/ade-t3-parity.md")

EXPECTED_HEADERS = [
    "ID",
    "Źródło",
    "Czynność i oczekiwany wynik",
    "Miejsce w Agencie",
    "Stan",
    "Dowód",
]

VALID_STATES = {
    "do sprawdzenia",
    "zweryfikowane",
    "wyłączone ze względu na T3 Connect",
    "wyłączone decyzją właściciela",
    "zablokowane",
}

PLACEHOLDERS = {"", "-", "—", "do uzupełnienia", "todo", "tbd", "brak"}
REPO_PATH_RE = re.compile(r"^(?:cli|ade|docs|plugins|plans|site|\.github)/[^\s`#]*")

# Prefixes owned by ade-coverage.py so stale/deleted keys in `Źródło` are also caught.
KNOWN_KEY_PREFIXES = (
    "ade/src/ui/keys/commands.rs#",
    "HostFn.",
    "HostEvent.",
    "SessionAction.",
    "ForgeKind.",
    "ForgeAction.",
    "Opened.",
    "Bench.",
    "Settings.",
    "Notifications.",
    "Scripts.",
    "WorktreeDefaults.",
    "AgentSettings.",
    "WakeReactions.",
    "ToolCalls.",
    "Appearance.",
    "Language.",
    "CardStyle.",
    "Submodules.",
    "Event.",
    "Agent.",
    "KnownAgent.",
    "Tab.",
    "Status.",
    "Section.",
    "Activity.",
    "WakeKind.",
    "WakeReaction.",
    "ReviewMode.",
    "DiffScope.",
    "CommitMode.",
    "CommitErrorKind.",
    "WorktreeMode.",
    "WorktreeStage.",
    "WorktreeJobEvent.",
    "RecoverKind.",
    "RecoverKeep.",
    "Policy.",
    "Flag.",
    "Page.",
    "BotPlace.",
    "Go.",
    # The registries of the app before gpui: a row that still names one is stale.
    "ade/web/src/keys.ts#",
    "TauriCmd.",
    "TauriEvent.",
    "TauriBench.",
    "TauriFlag.",
    "WebRoute.",
    "WinTest.",
)


@dataclass
class TableRow:
    line_no: int
    row_id: str
    source: str
    action: str
    place: str
    state: str
    evidence: str
    raw: str


@dataclass
class RegistryItem:
    key: str
    registry: str
    location: str


@dataclass
class RegistryReport:
    name: str
    total: int
    covered: list[str] = field(default_factory=list)
    missing: list[str] = field(default_factory=list)


# ------------------------------------------------------------------------------------------------
# Brace-aware Rust comment/test stripping


def read_text(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def _blank_span(chars: list[str], start: int, end: int) -> None:
    for i in range(start, end):
        if chars[i] != "\n":
            chars[i] = " "


def _scan_rust_string(text: str, i: int) -> int:
    """Given index at start of string/raw-string/char literal, return index past its end."""
    n = len(text)
    if text[i] == '"':
        i += 1
        while i < n:
            if text[i] == "\\":
                i += 2
                continue
            if text[i] == '"':
                return i + 1
            i += 1
        return n
    # Raw string r#"..."# or br#"..."#
    m = re.match(r'b?r(#*)"', text[i:])
    if m:
        hashes = m.group(1)
        end_delim = '"' + hashes
        pos = text.find(end_delim, i + m.end())
        return n if pos == -1 else pos + len(end_delim)
    return i + 1


def strip_rust_comments(text: str) -> str:
    """Blank out // and /* */ comments in Rust while preserving string literals and newlines."""
    chars = list(text)
    n = len(text)
    i = 0
    while i < n:
        ch = text[i]
        if ch == '"':
            i = _scan_rust_string(text, i)
            continue
        if ch in ("r", "b") and re.match(r'b?r#*"', text[i : i + 12]):
            i = _scan_rust_string(text, i)
            continue
        if ch == "'" and i + 2 < n:
            # Character literal vs lifetime: skip escaped char or single char followed by '
            if text[i + 1] == "\\":
                end = text.find("'", i + 2)
                if end != -1 and end - i <= 10:
                    i = end + 1
                    continue
            elif text[i + 2] == "'":
                i += 3
                continue
        if ch == "/" and i + 1 < n and text[i + 1] == "/":
            start = i
            end = text.find("\n", i)
            if end == -1:
                end = n
            _blank_span(chars, start, end)
            i = end
            continue
        if ch == "/" and i + 1 < n and text[i + 1] == "*":
            start = i
            depth = 1
            i += 2
            while i < n and depth > 0:
                if text[i : i + 2] == "/*":
                    depth += 1
                    i += 2
                elif text[i : i + 2] == "*/":
                    depth -= 1
                    i += 2
                else:
                    i += 1
            _blank_span(chars, start, i)
            continue
        i += 1
    return "".join(chars)


def _find_matching_brace(text: str, open_idx: int) -> int:
    """Return index of matching '}' for '{' at open_idx, respecting strings."""
    n = len(text)
    depth = 0
    i = open_idx
    while i < n:
        ch = text[i]
        if ch == '"':
            i = _scan_rust_string(text, i)
            continue
        if ch in ("r", "b") and re.match(r'b?r#*"', text[i : i + 12]):
            i = _scan_rust_string(text, i)
            continue
        if ch == "{":
            depth += 1
        elif ch == "}":
            depth -= 1
            if depth == 0:
                return i
        i += 1
    return n - 1


@functools.lru_cache(maxsize=None)
def strip_rust_comments_and_tests(text: str) -> str:
    """Remove comments and `#[cfg(test)]` items/modules without truncating code after them."""
    clean = strip_rust_comments(text)
    chars = list(clean)
    n = len(clean)
    for m in re.finditer(r"#\[\s*cfg\s*\(\s*test\s*\)\s*\]", clean):
        start = m.start()
        i = m.end()
        # Skip whitespace and additional attributes #[...]
        while i < n:
            while i < n and clean[i].isspace():
                i += 1
            if i < n and clean[i : i + 2] == "#[":
                depth = 0
                while i < n:
                    if clean[i] == "[":
                        depth += 1
                    elif clean[i] == "]":
                        depth -= 1
                        if depth == 0:
                            i += 1
                            break
                    i += 1
                continue
            break
        # Scan until either ';' (use/const/mod foo;) or matching '{ ... }'
        while i < n:
            ch = clean[i]
            if ch == '"':
                i = _scan_rust_string(clean, i)
                continue
            if ch == ";":
                _blank_span(chars, start, i + 1)
                break
            if ch == "{":
                end = _find_matching_brace(clean, i)
                _blank_span(chars, start, end + 1)
                break
            i += 1
    return "".join(chars)


def extract_rust_block(clean: str, pattern: str) -> str:
    m = re.search(pattern, clean, re.S)
    if not m:
        raise RuntimeError(f"Could not locate pattern: {pattern}")
    brace = clean.find("{", m.end() - 1)
    if brace == -1:
        raise RuntimeError(f"Could not find opening brace for: {pattern}")
    end = _find_matching_brace(clean, brace)
    return clean[brace + 1 : end]


def _strip_rust_attrs(body: str) -> str:
    """Remove Rust `#[...]` attributes (handling nested brackets and strings) from a block."""
    out: list[str] = []
    n = len(body)
    i = 0
    while i < n:
        if body[i] == '"':
            end = _scan_rust_string(body, i)
            out.append(body[i:end])
            i = end
            continue
        if body[i : i + 2] == "#[":
            depth = 0
            while i < n:
                if body[i] == '"':
                    i = _scan_rust_string(body, i)
                    continue
                if body[i] == "[":
                    depth += 1
                elif body[i] == "]":
                    depth -= 1
                    if depth == 0:
                        i += 1
                        break
                i += 1
            out.append(" ")
            continue
        out.append(body[i])
        i += 1
    return "".join(out)


def extract_rust_enum_variants(path: Path, enum_name: str, prefix: str, registry: str, root: Path) -> list[RegistryItem]:
    clean = strip_rust_comments_and_tests(read_text(path))
    body = _strip_rust_attrs(extract_rust_block(clean, rf"\bpub(?:\([^)]*\))?\s+enum\s+{re.escape(enum_name)}\b[^{{]*\{{"))
    # Walk top-level items inside enum body (depth 0)
    variants: list[str] = []
    depth = 0
    token_buf: list[str] = []
    i = 0
    while i < len(body):
        ch = body[i]
        if ch == '"':
            i = _scan_rust_string(body, i)
            continue
        if ch in "{([":
            depth += 1
        elif ch in "})]":
            depth = max(0, depth - 1)
        elif depth == 0 and ch == ",":
            seg = "".join(token_buf).strip()
            vm = re.match(r"^([A-Z][A-Za-z0-9_]*)", seg)
            if vm:
                variants.append(vm.group(1))
            token_buf = []
            i += 1
            continue
        if depth == 0:
            token_buf.append(ch)
        i += 1
    if token_buf:
        seg = "".join(token_buf).strip()
        vm = re.match(r"^([A-Z][A-Za-z0-9_]*)", seg)
        if vm:
            variants.append(vm.group(1))
    rel = path.relative_to(root).as_posix()
    return [RegistryItem(f"{prefix}.{v}", registry, f"{rel} ({enum_name})") for v in variants]


def extract_rust_struct_fields(path: Path, struct_name: str, prefix: str, registry: str, root: Path) -> list[RegistryItem]:
    clean = strip_rust_comments_and_tests(read_text(path))
    body = extract_rust_block(clean, rf"\bpub(?:\([^)]*\))?\s+struct\s+{re.escape(struct_name)}\b[^{{]*\{{")
    fields = re.findall(r"^\s*pub(?:\([^)]*\))?\s+([a-z_][a-z0-9_]*)\s*:", body, re.M)
    rel = path.relative_to(root).as_posix()
    return [RegistryItem(f"{prefix}.{f}", registry, f"{rel} ({struct_name})") for f in fields]


# ------------------------------------------------------------------------------------------------
# Dynamic registry extractors (window, host, core, tests)


def window_files(root: Path) -> list[tuple[str, str]]:
    """The window's own source without comments and tests: not the gpui app of 0.1.138 (ade/src/old), the end to end
    driver or the pieces drawn beside the web page for comparison."""
    base = root / "ade/src"
    out = []
    for p in sorted(base.rglob("*.rs")):
        rel = p.relative_to(base)
        if rel.parts[0] in {"old", "e2e", "e2e.rs"} or "pieces" in rel.parts or "tests" in rel.parts or rel.name.endswith("tests.rs"):
            continue
        out.append((p.relative_to(root).as_posix(), strip_rust_comments_and_tests(read_text(p))))
    return out


def host_files(root: Path) -> list[tuple[str, str]]:
    base = root / "ade/host/src"
    return [
        (p.relative_to(root).as_posix(), strip_rust_comments_and_tests(read_text(p)))
        for p in sorted(base.rglob("*.rs"))
        if "tests" not in p.relative_to(base).with_suffix("").parts and not p.name.endswith("_tests.rs")
    ]


def extract_window_commands(root: Path) -> list[RegistryItem]:
    rel = "ade/src/ui/keys/commands.rs"
    clean = strip_rust_comments_and_tests(read_text(root / rel))
    body = extract_rust_block(clean, r"\bfn\s+commands\s*\([^)]*\)\s*->\s*Vec<Spec>\s*\{")
    ids = re.findall(r'\bspec\(\s*"([^"]+)"', body)
    ranges = re.findall(r'\((\d+)\.\.=(\d+)\)\.map\(\|(\w+)\|\s*spec\(\s*&format!\(\s*"([^"{]+)\{(\w+)\}"\s*\)', body)
    for first, last, _, prefix, _ in ranges:
        ids.extend(f"{prefix}{n}" for n in range(int(first), int(last) + 1))
    if not ids or len(re.findall(r"\bspec\(", body)) != len(re.findall(r'\bspec\(\s*"', body)) + len(ranges):
        raise RuntimeError(f"Unrecognized command id in {rel}")
    return [RegistryItem(f"{rel}#{cid}", "window_commands", rel) for cid in dict.fromkeys(ids)]


def _use_paths(text: str, crate: str) -> dict[str, list[str]]:
    """Every name that a `use` of `crate` brings in, with its path inside the crate."""
    names: dict[str, list[str]] = {}

    def walk(tree: str, prefix: list[str]) -> None:
        tree = tree.strip()
        brace = tree.find("{")
        if brace >= 0:
            inner = prefix + [seg.strip() for seg in tree[:brace].split("::") if seg.strip()]
            depth, part = 0, ""
            for ch in tree[brace + 1 : tree.rindex("}")] + ",":
                depth += {"{": 1, "}": -1}.get(ch, 0)
                if ch == "," and depth == 0:
                    if part.strip():
                        walk(part, inner)
                    part = ""
                else:
                    part += ch
            return
        m = re.fullmatch(r"(\w+(?:::\w+)*)(?:\s+as\s+(\w+))?", tree)
        if not m:
            return
        path = prefix + m.group(1).split("::")
        if path[-1] == "self":
            path.pop()
        names[m.group(2) or path[-1]] = path

    for m in re.finditer(r"\buse\s+([^;]+);", text):
        walk(m.group(1), [])
    return {name: path[1:] for name, path in names.items() if path[0] == crate}


def extract_host_functions(root: Path) -> list[RegistryItem]:
    """Two functions of one name are told apart by their modules, `HostFn.bots::view`; any other has its name alone."""
    defined: dict[str, list[str]] = {}
    where: dict[tuple[str, str], str] = {}
    passed_on: dict[str, str] = {}
    files = host_files(root)

    def module_of(rel: str) -> str:
        return "::".join(seg for seg in Path(rel).with_suffix("").parts[3:] if seg not in {"lib", "mod"})

    placed = {}
    for rel, text in files:
        for file, name in re.findall(r'#\[path = "([^"]+)"\]\s*(?:pub(?:\([^)]*\))? )?mod (\w+);', text):
            placed[(Path(rel).parent / file).as_posix()] = f"{module_of(rel)}::{name}"
    for rel, text in files:
        module = placed.get(rel) or module_of(rel)
        # The code is formatted, so what starts a line is no method.
        for name in re.findall(r"^pub (?:async )?(?:unsafe )?fn ([a-z_]\w*)", text, re.M):
            defined.setdefault(name, []).append(module)
            where[name, module] = rel
        passed_on[module] = " ".join(re.findall(r"^pub use ([^;]+);", text, re.M))
    called: dict[str, set[str]] = {}
    for _, text in window_files(root):
        imported = _use_paths(text, "ade_host")
        body = re.sub(r"\buse\s+[^;]+;", "", text)
        for m in re.finditer(r"(?<![\w.:])((?:[a-z_]\w*::)*)([a-z_]\w*)\b(?!::|!)", body):
            path = m.group(1).split("::")[:-1] + [m.group(2)]
            if path[0] == "ade_host":
                path = path[1:]
            elif path[0] in imported:
                path = imported[path[0]] + path[1:]
            else:
                continue
            if not path or path[-1] not in defined:
                continue
            modules, asked = defined[path[-1]], "::".join(path[:-1])
            given = re.findall(r"[\w*]+", passed_on.get(asked, ""))
            # A module may only pass the function on, by its name or with all of its module.
            found = [mod for mod in modules if mod == asked] or [
                mod for mod in modules if path[-1] in given or ("*" in given and mod.rsplit("::", 1)[-1] in given)
            ]
            if found:
                called.setdefault(path[-1], set()).add(found[0])
    return [
        RegistryItem(f"HostFn.{name}" if len(mods) == 1 else f"HostFn.{mod}::{name}", "host_functions", where[name, mod])
        for name, mods in sorted(called.items())
        for mod in sorted(mods)
    ]


# Calls of .emit whose event name is a variable, by file: the text that gives the name. The names a relay passes on are
# read where it is called.
EMIT_RELAYS = {
    "ade/host/src/shell.rs": None,
    "ade/host/src/linked_hosts.rs": None,
    "ade/host/src/linked_hosts/hosts.rs": None,
    # What the paired devices hear, over HTTP.
    "ade/host/src/client_access.rs": None,
    "ade/host/src/desktop/trackpad.rs": r'Some\(\(\s*"([^"]+)"',
}


def extract_host_events(root: Path) -> list[RegistryItem]:
    files = dict(host_files(root))
    window = window_files(root)
    found: dict[str, str] = {}

    def constant(rel: str, path: str) -> str | None:
        """The string that a constant holds, by its path from this file."""
        *mods, name = path.split("::")
        here = Path(rel).with_suffix("")
        for mod in mods:
            here = here.parent if mod == "super" else here / mod
        # A bare name may be imported from a parent.
        for module in [here] if mods else [here, *here.parents]:
            m = re.search(rf'\bconst {name}: &str = "([^"]+)";', files.get(f"{module.as_posix()}.rs", ""))
            if m:
                return m.group(1)
        return None

    relays = set()
    for rel, text in [*files.items(), *window]:
        for first, second in re.findall(r"\.emit(?:_to\(\s*[^,]+,|\()\s*(?:\"([^\"]+)\"|([\w:]+)\s*,)", text):
            if first:
                found.setdefault(first, rel)
            elif re.search(r"[A-Z]", second):
                name = constant(rel, second)
                if name is None:
                    raise RuntimeError(f"Unresolved event name in {rel}: {second}")
                found.setdefault(name, rel)
            else:
                if rel not in EMIT_RELAYS:
                    raise RuntimeError(f"Event name in a variable in {rel}: {second}; see EMIT_RELAYS")
                relays.add(rel)
                for name in re.findall(EMIT_RELAYS[rel], text) if EMIT_RELAYS[rel] else []:
                    found.setdefault(name, rel)
    if set(EMIT_RELAYS) - relays:
        raise RuntimeError(f"EMIT_RELAYS names files that relay no event: {sorted(set(EMIT_RELAYS) - relays)}")
    for rel, text in window:
        for name in re.findall(r"\b(?:host::on(?:_in)?|refresh_on)(?:::<[^(]*>)?\(\s*\"([^\"]+)\"", text):
            if name not in found:
                raise RuntimeError(f"{rel} waits for the event {name}, which nothing emits")
    return [RegistryItem(f"HostEvent.{name}", "host_events", rel) for name, rel in sorted(found.items())]


def extract_host_actions(root: Path) -> list[RegistryItem]:
    host = root / "ade/host/src"
    return [
        *extract_rust_enum_variants(host / "ipc.rs", "SessionAction", "SessionAction", "host_actions", root),
        *extract_rust_enum_variants(host / "forge.rs", "ForgeKind", "ForgeKind", "host_actions", root),
        *extract_rust_enum_variants(host / "forge.rs", "ForgeAction", "ForgeAction", "host_actions", root),
        *extract_rust_enum_variants(host / "os.rs", "Opened", "Opened", "host_actions", root),
        *extract_rust_enum_variants(root / "ade/src/bench.rs", "Bench", "Bench", "host_actions", root),
    ]


def extract_core_settings(root: Path) -> list[RegistryItem]:
    store = root / "ade/core/src/store.rs"
    wake = root / "ade/core/src/wake.rs"
    items: list[RegistryItem] = []
    items.extend(extract_rust_struct_fields(store, "Settings", "Settings", "core_settings", root))
    items.extend(extract_rust_struct_fields(store, "Notifications", "Notifications", "core_settings", root))
    items.extend(extract_rust_struct_fields(store, "Scripts", "Scripts", "core_settings", root))
    items.extend(extract_rust_struct_fields(store, "WorktreeDefaults", "WorktreeDefaults", "core_settings", root))
    items.extend(extract_rust_struct_fields(store, "AgentSettings", "AgentSettings", "core_settings", root))
    items.extend(extract_rust_struct_fields(wake, "Reactions", "WakeReactions", "core_settings", root))
    items.extend(extract_rust_enum_variants(store, "ToolCalls", "ToolCalls", "core_settings", root))
    items.extend(extract_rust_enum_variants(store, "Appearance", "Appearance", "core_settings", root))
    items.extend(extract_rust_enum_variants(store, "Language", "Language", "core_settings", root))
    items.extend(extract_rust_enum_variants(store, "CardStyle", "CardStyle", "core_settings", root))
    items.extend(extract_rust_enum_variants(store, "Submodules", "Submodules", "core_settings", root))
    return items


def extract_core_events(root: Path) -> list[RegistryItem]:
    return extract_rust_enum_variants(root / "ade/core/src/event.rs", "Event", "Event", "core_events", root)


def extract_core_agents(root: Path) -> list[RegistryItem]:
    path = root / "ade/core/src/agents/mod.rs"
    items = extract_rust_enum_variants(path, "Agent", "Agent", "core_agents", root)
    clean = strip_rust_comments_and_tests(read_text(path))
    m = re.search(r"pub const KNOWN\s*:[^=]+=\s*\[(.*?)\];", clean, re.S)
    if not m:
        raise RuntimeError("Could not locate KNOWN in ade/core/src/agents/mod.rs")
    for name in re.findall(r'name:\s*"([^"]+)"', m.group(1)):
        items.append(RegistryItem(f"KnownAgent.{name}", "core_agents", "ade/core/src/agents/mod.rs (KNOWN)"))
    return items


def extract_core_layout_tabs(root: Path) -> list[RegistryItem]:
    return extract_rust_enum_variants(root / "ade/core/src/layout.rs", "Tab", "Tab", "core_layout_tabs", root)


def extract_core_sidebar_activity(root: Path) -> list[RegistryItem]:
    items: list[RegistryItem] = []
    items.extend(extract_rust_enum_variants(root / "ade/core/src/sidebar.rs", "Status", "Status", "core_sidebar_activity", root))
    items.extend(extract_rust_enum_variants(root / "ade/core/src/store.rs", "Section", "Section", "core_sidebar_activity", root))
    items.extend(extract_rust_enum_variants(root / "ade/core/src/activity.rs", "Kind", "Activity", "core_sidebar_activity", root))
    return items


def extract_core_wake(root: Path) -> list[RegistryItem]:
    wake = root / "ade/core/src/wake.rs"
    return (
        extract_rust_enum_variants(wake, "Kind", "WakeKind", "core_wake", root)
        + extract_rust_enum_variants(wake, "Reaction", "WakeReaction", "core_wake", root)
    )


def extract_core_review(root: Path) -> list[RegistryItem]:
    rg = root / "ade/core/src/review_git.rs"
    return (
        extract_rust_enum_variants(rg, "ReviewMode", "ReviewMode", "core_review", root)
        + extract_rust_enum_variants(rg, "DiffScope", "DiffScope", "core_review", root)
        + extract_rust_enum_variants(rg, "CommitMode", "CommitMode", "core_review", root)
        + extract_rust_enum_variants(rg, "CommitErrorKind", "CommitErrorKind", "core_review", root)
    )


def extract_core_worktree(root: Path) -> list[RegistryItem]:
    return (
        extract_rust_enum_variants(root / "ade/core/src/workspace/plan.rs", "Mode", "WorktreeMode", "core_worktree", root)
        + extract_rust_enum_variants(root / "ade/core/src/workspace/job.rs", "Stage", "WorktreeStage", "core_worktree", root)
        + extract_rust_enum_variants(root / "ade/core/src/workspace/job.rs", "Event", "WorktreeJobEvent", "core_worktree", root)
        + extract_rust_enum_variants(root / "ade/core/src/workspace/recover.rs", "Kind", "RecoverKind", "core_worktree", root)
        + extract_rust_enum_variants(root / "ade/core/src/workspace/recover.rs", "Keep", "RecoverKeep", "core_worktree", root)
    )


def extract_core_policy(root: Path) -> list[RegistryItem]:
    return extract_rust_struct_fields(root / "ade/core/src/policy.rs", "Policy", "Policy", "core_policy", root)


def extract_app_flags(root: Path) -> list[RegistryItem]:
    bench, lib = "ade/src/bench.rs", "ade/host/src/lib.rs"
    asked = extract_rust_block(strip_rust_comments_and_tests(read_text(root / bench)), r"\bfn\s+asked\s*\([^)]*\)[^{]*\{")
    host = strip_rust_comments_and_tests(read_text(root / lib))
    command = extract_rust_block(host, r"\bfn\s+command\s*\([^)]*\)[^{]*\{")
    flags = {flag: bench for flag in re.findall(r'"(--[a-z0-9-]+)"', asked)}
    flags |= {flag: lib for flag in re.findall(r'"(--[a-z0-9-]+)"', command) + re.findall(r'const HARNESS: &str = "(--[a-z0-9-]+)"', host)}
    for path in re.findall(r"\b((?:\w+::)+)FLAG\b", command):
        rel = f"ade/host/src/{path.removesuffix('::').replace('::', '/')}.rs"
        m = re.search(r'\bconst FLAG: &str = "(--[a-z0-9-]+)"', read_text(root / rel))
        if not m:
            raise RuntimeError(f"Could not locate FLAG in {rel}")
        flags[m.group(1)] = rel
    return [RegistryItem(f"Flag.{flag}", "app_flags", rel) for flag, rel in sorted(flags.items())]


def extract_window_places_and_e2e(root: Path) -> list[RegistryItem]:
    nav = root / "ade/src/ui/nav.rs"
    items = [
        item
        for enum in ("Page", "BotPlace", "Go")
        for item in extract_rust_enum_variants(nav, enum, enum, "window_places_and_e2e", root)
    ]
    for p in sorted((root / "ade/web/e2e").glob("*.e2e.ts")):
        rel = p.relative_to(root).as_posix()
        items.append(RegistryItem(rel, "window_places_and_e2e", rel))
    return items


def extract_window_tests(root: Path) -> list[RegistryItem]:
    wt_path = root / "plans/ade-tauri-window-tests.md"
    text = read_text(wt_path)
    items: list[RegistryItem] = []
    seen: set[str] = set()
    for name in re.findall(r"^- \[[ xX]\] \[?`([^`]+)`", text, re.M):
        key = f"WinTest.{name}"
        if key not in seen:
            seen.add(key)
            items.append(RegistryItem(key, "window_tests", "plans/ade-tauri-window-tests.md"))
    # The list says where each behaviour is tested today, so the files it links to in this tree must be there.
    gone = sorted({link for link in re.findall(r"\]\(\.\./([^)#]+)", text) if not (root / link).exists()})
    if gone:
        raise RuntimeError(f"plans/ade-tauri-window-tests.md links to files that are gone: {', '.join(gone)}")
    return items


ALL_EXTRACTORS = [
    ("window_commands", extract_window_commands),
    ("host_functions", extract_host_functions),
    ("host_events", extract_host_events),
    ("host_actions", extract_host_actions),
    ("core_settings", extract_core_settings),
    ("core_events", extract_core_events),
    ("core_agents", extract_core_agents),
    ("core_layout_tabs", extract_core_layout_tabs),
    ("core_sidebar_activity", extract_core_sidebar_activity),
    ("core_wake", extract_core_wake),
    ("core_review", extract_core_review),
    ("core_worktree", extract_core_worktree),
    ("core_policy", extract_core_policy),
    ("app_flags", extract_app_flags),
    ("window_places_and_e2e", extract_window_places_and_e2e),
    ("window_tests", extract_window_tests),
]


def extract_all_registries(root: Path) -> list[tuple[str, list[RegistryItem]]]:
    return [(name, fn(root)) for name, fn in ALL_EXTRACTORS]


# ------------------------------------------------------------------------------------------------
# Markdown table parsing & brace-expanded key extraction


def split_md_cells(line: str) -> list[str]:
    """Split a Markdown table row on unescaped `|` characters."""
    s = line.strip()
    if s.startswith("|"):
        s = s[1:]
    if s.endswith("|"):
        s = s[:-1]
    cells: list[str] = []
    buf: list[str] = []
    i = 0
    while i < len(s):
        if s[i] == "\\" and i + 1 < len(s) and s[i + 1] == "|":
            buf.append("|")
            i += 2
            continue
        if s[i] == "|":
            cells.append("".join(buf).strip())
            buf = []
            i += 1
            continue
        buf.append(s[i])
        i += 1
    cells.append("".join(buf).strip())
    return cells


def parse_markdown_tables(md_path: Path) -> tuple[list[TableRow], list[str]]:
    lines = read_text(md_path).splitlines()
    rows: list[TableRow] = []
    errors: list[str] = []
    in_table = False
    found_table = False
    for idx, line in enumerate(lines, start=1):
        stripped = line.strip()
        if not stripped.startswith("|"):
            in_table = False
            continue
        cells = split_md_cells(stripped)
        if cells == EXPECTED_HEADERS:
            in_table = True
            found_table = True
            continue
        if in_table and all(re.fullmatch(r":?-+:?", c) for c in cells):
            continue
        if in_table:
            if len(cells) != 6:
                errors.append(f"Line {idx}: expected 6 columns, got {len(cells)}: {stripped[:100]}")
                continue
            rows.append(
                TableRow(
                    line_no=idx,
                    row_id=cells[0],
                    source=cells[1],
                    action=cells[2],
                    place=cells[3],
                    state=cells[4],
                    evidence=cells[5],
                    raw=stripped,
                )
            )
    if not found_table:
        errors.append(f"No 6-column Markdown table found with header: {' | '.join(EXPECTED_HEADERS)}")
    return rows, errors


def expand_braces(token: str) -> list[str]:
    """Expand a single `{a,b,c}` brace group inside a backticked token."""
    m = re.search(r"\{([^{}]+)\}", token)
    if not m:
        return [token]
    prefix = token[: m.start()]
    suffix = token[m.end() :]
    out: list[str] = []
    for part in m.group(1).split(","):
        for sub in expand_braces(prefix + part.strip() + suffix):
            out.append(sub)
    return out


def agent_segments(source: str) -> str:
    """The `Źródło` cell without its `T3 Code ...` and `alias: ...` segments (split on `;` outside backticks, as
    parity.py does): those name T3 Code's files and register IDs, not this repository."""
    parts, cur, tick = [], [], False
    for ch in source:
        if ch == "`":
            tick = not tick
        if ch == ";" and not tick:
            parts.append("".join(cur))
            cur = []
            continue
        cur.append(ch)
    parts.append("".join(cur))
    return "; ".join(p for p in (s.strip() for s in parts) if p and not p.startswith(("T3 Code", "alias:")))


def extract_claimed_tokens(rows: list[TableRow]) -> tuple[set[str], list[tuple[TableRow, str]]]:
    """Extract ONLY explicit backticked tokens from the `Źródło` column of parsed table rows."""
    claimed: set[str] = set()
    by_row: list[tuple[TableRow, str]] = []
    for row in rows:
        for raw_tok in re.findall(r"`([^`]+)`", agent_segments(row.source)):
            for tok in expand_braces(raw_tok):
                claimed.add(tok)
                by_row.append((row, tok))
    return claimed, by_row


def is_ade_registry_key(token: str) -> bool:
    if token.startswith(KNOWN_KEY_PREFIXES):
        return True
    if re.fullmatch(r"ade/web/e2e/[^/\s]+\.e2e\.ts", token):
        return True
    return False


def validate_rows(
    rows: list[TableRow],
    claimed_by_row: list[tuple[TableRow, str]],
    all_valid_keys: set[str],
    root: Path,
    *,
    audit_only: bool,
    id_prefix: str | None,
    require_edge_cases: bool,
) -> list[str]:
    errors: list[str] = []
    seen_ids: set[str] = set()
    seq_numbers: list[int] = []

    for row in rows:
        if row.row_id in seen_ids:
            errors.append(f"Line {row.line_no}: duplicate ID '{row.row_id}'")
        seen_ids.add(row.row_id)

        if id_prefix is not None:
            m = re.fullmatch(rf"{re.escape(id_prefix)}-(\d{{3,4}})", row.row_id)
            if not m:
                errors.append(f"Line {row.line_no}: ID '{row.row_id}' does not match '{id_prefix}-NNN'")
            else:
                seq_numbers.append(int(m.group(1)))

        if row.state not in VALID_STATES:
            errors.append(f"Line {row.line_no} ({row.row_id}): invalid state '{row.state}'")

        if audit_only and row.state == "zweryfikowane":
            errors.append(f"Line {row.line_no} ({row.row_id}): state 'zweryfikowane' forbidden in audit-only mode")

        if row.state == "zweryfikowane" and row.evidence.strip().lower() in PLACEHOLDERS:
            errors.append(f"Line {row.line_no} ({row.row_id}): state 'zweryfikowane' requires concrete evidence")

        if row.state in {"wyłączone ze względu na T3 Connect", "wyłączone decyzją właściciela", "zablokowane"}:
            if row.evidence.strip().lower() in PLACEHOLDERS:
                errors.append(f"Line {row.line_no} ({row.row_id}): state '{row.state}' requires justification in Dowód")

        if require_edge_cases and row.state == "do sprawdzenia":
            lower = row.action.lower()
            if "przypadek brzegowy:" not in lower and "brzegowe:" not in lower:
                errors.append(f"Line {row.line_no} ({row.row_id}): missing edge-case note ('Przypadek brzegowy:')")

        for col_name, col_val in (("Źródło", row.source), ("Czynność", row.action), ("Miejsce", row.place)):
            if col_val.strip().lower() in PLACEHOLDERS:
                errors.append(f"Line {row.line_no} ({row.row_id}): empty required column '{col_name}'")

    if id_prefix is not None and seq_numbers:
        expected = list(range(1, len(seq_numbers) + 1))
        if seq_numbers != expected:
            errors.append(
                f"Non-sequential {id_prefix} IDs: expected 1..{len(seq_numbers)}, "
                f"found {seq_numbers[:5]}..{seq_numbers[-5:]}"
            )

    # Check stale ADE registry keys and nonexistent repo file paths in `Źródło`
    for row, tok in claimed_by_row:
        if is_ade_registry_key(tok) and tok not in all_valid_keys:
            errors.append(f"Line {row.line_no} ({row.row_id}): stale or unknown ADE registry key `{tok}`")
            continue
        if REPO_PATH_RE.match(tok):
            path_part = re.sub(r"(?::\d+(?:-\d+)?)$", "", tok).split("#", 1)[0]
            if not (root / path_part).exists() and not glob.glob(str(root / path_part)):
                errors.append(f"Line {row.line_no} ({row.row_id}): nonexistent repo path `{tok}`")

    return errors


def check_registries(
    registries: list[tuple[str, list[RegistryItem]]],
    claimed: set[str],
) -> list[RegistryReport]:
    reports: list[RegistryReport] = []
    for name, items in registries:
        rep = RegistryReport(name=name, total=len(items))
        for item in items:
            if item.key in claimed:
                rep.covered.append(item.key)
            else:
                rep.missing.append(item.key)
        reports.append(rep)
    return reports


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Verify ADE registry coverage (window, host, core, tests) against an actions/parity table."
    )
    parser.add_argument(
        "--repo-root",
        type=Path,
        default=ROOT,
        help="Path to repository root (defaults to the repo containing this script).",
    )
    parser.add_argument(
        "--actions",
        type=Path,
        default=None,
        help="Path to the Markdown actions/parity table (default: <repo-root>/plans/ade-t3-parity.md; the frozen register is plans/ade-t3-evidence/ade-actions.md).",
    )
    parser.add_argument(
        "--id-prefix",
        default="auto",
        help="Expected sequential ID prefix ('auto' -> 'ADE' for ade-actions.md, disabled for combined tables; pass '' to disable).",
    )
    parser.add_argument(
        "--audit-only",
        action="store_true",
        help="Fail if any row is marked 'zweryfikowane'.",
    )
    parser.add_argument(
        "--strict",
        action="store_true",
        help="Exit non-zero on any missing registry entry or validation error (already enabled by default).",
    )
    parser.add_argument(
        "--no-fail",
        action="store_true",
        help="Always exit 0 after printing the report (useful for inspecting partial coverage).",
    )
    parser.add_argument(
        "--json",
        action="store_true",
        dest="as_json",
        help="Emit machine-readable JSON report.",
    )
    parser.add_argument(
        "--list",
        nargs="?",
        const="*",
        default=None,
        metavar="REGISTRY",
        help="List all dynamically extracted registry keys (optionally filtered to one registry) and exit.",
    )
    parser.add_argument(
        "--unassigned",
        action="store_true",
        help="Print only unassigned registry keys grouped by registry.",
    )
    args = parser.parse_args(argv)

    repo_root = args.repo_root.resolve()
    registries = extract_all_registries(repo_root)
    all_valid_keys = {item.key for _, items in registries for item in items}

    if args.list is not None:
        for reg_name, items in registries:
            if args.list != "*" and args.list != reg_name:
                continue
            print(f"# {reg_name} ({len(items)})")
            for item in items:
                print(f"{item.key}\t{item.location}")
        return 0

    actions_path = args.actions if args.actions is not None else (repo_root / DEFAULT_ACTIONS)
    if not actions_path.is_absolute():
        candidate = Path.cwd() / actions_path
        actions_path = candidate if candidate.exists() else (repo_root / actions_path)
    if not actions_path.is_file():
        print(f"ERROR: actions file not found: {actions_path}", file=sys.stderr)
        return 2

    if args.id_prefix == "auto":
        id_prefix: str | None = "ADE" if actions_path.name == "ade-actions.md" else None
    else:
        id_prefix = args.id_prefix or None

    require_edge_cases = actions_path.name == "ade-actions.md"

    rows, parse_errors = parse_markdown_tables(actions_path)
    claimed, claimed_by_row = extract_claimed_tokens(rows)
    validation_errors = parse_errors + validate_rows(
        rows,
        claimed_by_row,
        all_valid_keys,
        repo_root,
        audit_only=args.audit_only,
        id_prefix=id_prefix,
        require_edge_cases=require_edge_cases,
    )
    reports = check_registries(registries, claimed)

    state_counts: dict[str, int] = {}
    for row in rows:
        state_counts[row.state] = state_counts.get(row.state, 0) + 1

    total_items = sum(r.total for r in reports)
    total_covered = sum(len(r.covered) for r in reports)
    total_missing = sum(len(r.missing) for r in reports)

    if args.unassigned:
        for r in reports:
            if r.missing:
                print(f"[{r.name}] ({len(r.missing)} missing)")
                for m in r.missing:
                    print(f"  {m}")
        return 0 if (args.no_fail or total_missing == 0) else 1

    if args.as_json:
        payload = {
            "actions_file": str(actions_path),
            "repo_root": str(repo_root),
            "total_rows": len(rows),
            "state_counts": state_counts,
            "total_registry_items": total_items,
            "total_covered": total_covered,
            "total_missing": total_missing,
            "validation_errors": validation_errors,
            "registries": [
                {
                    "name": r.name,
                    "covered": len(r.covered),
                    "total": r.total,
                    "missing": r.missing,
                }
                for r in reports
            ],
        }
        print(json.dumps(payload, ensure_ascii=False, indent=2))
    else:
        print(f"Actions file: {actions_path}")
        print(f"Total rows:   {len(rows)}")
        for state, count in sorted(state_counts.items()):
            print(f"  - {state}: {count}")
        if validation_errors:
            print(f"\nValidation errors ({len(validation_errors)}):")
            for err in validation_errors[:40]:
                print(f"  ! {err}")
            if len(validation_errors) > 40:
                print(f"  ... and {len(validation_errors) - 40} more")
        print(f"\nADE Registry coverage ({total_covered}/{total_items}):")
        for r in reports:
            status = "OK" if not r.missing else f"MISSING {len(r.missing)}"
            print(f"  [{status:12s}] {r.name:24s} {len(r.covered):3d}/{r.total:<3d}")
            if r.missing:
                preview = ", ".join(r.missing[:8])
                suffix = f" ... (+{len(r.missing) - 8})" if len(r.missing) > 8 else ""
                print(f"                 missing: {preview}{suffix}")

    if args.no_fail:
        return 0
    if validation_errors or total_missing > 0:
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
