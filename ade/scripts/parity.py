#!/usr/bin/env python3
"""Checks plans/ade-t3-parity.md against the Agent CLI's registries.

Every surface the CLI offers (slash commands, aliases, dynamic commands, flags and subcommands, settings with their
nested fields and enum values, tools and their parameters, hotkeys, the keys and mouse events every panel handles,
panels, events, the session socket, the window event stream, ACP with its update fields, the tailnet listener, plugins,
the session journal, environment variables, provider presets and documentation sections) is
read from the code and the docs as a key such as `cmd:help` or `setting:subagents.max_running`. A row of the parity
table claims a key by naming it in backticks in its Źródło cell; `{a,b}` expands to both. The check fails when a key is
claimed by no row (a new command, field, alias or event nobody mapped), when a row claims a key the code no longer has,
on malformed rows, duplicate or missing IDs, a state the plan does not know, a verified row without its own evidence
file, stale registry counts, and on evidence of `agent --help`, `/help` and `/hotkeys` that no longer matches the code.
An extractor that cannot find the code it reads (a moved registry, an `env::var` it cannot resolve) fails too, so a
refactor cannot silently empty a registry. The only exceptions are DOC_SKIP and ENV_DYNAMIC below, each with a reason.

The Źródło cell is split on `;` into segments. A segment that starts with `T3 Code` names T3 Code's own files and
identifiers (checked against a T3 Code checkout with --t3-root or T3_SOURCE_DIR, never against this repository); a
segment `alias: ...` names the stable IDs of the audit registers (`T3-001` in t3-actions.md, `ADE-001` in
ade-actions.md) and of IDs other evidence files number themselves (`sessions.md:SES-07`); every other segment is this
repository: CLI keys, repository paths and ADE registry keys (ade-coverage.py). Every register ID needs a row that
aliases it, and every ID that sessions.md or window-ui.md defines needs a row with that ID citing the file, or an alias.

A verified row links to an evidence file in plans/ade-t3-evidence/, optionally to a section of it (`file.md#anchor`);
that file or section declares the row (`Wiersz: ID`), the date, the revision, the result and the test or visual
comparison (§10). An excluded row names the T3 Connect code it depends on, and can never be a row of a feature the
plan keeps in scope (SSH, Tailscale/tailnet, LAN, the browser). A row the owner took out of scope carries the date.

    python3 ade/scripts/parity.py --release       # the release gate: also fails while any row is not verified or excluded
    python3 ade/scripts/parity.py --full --t3-root DIR   # plus t3-coverage.py and ade-coverage.py on the main table
    python3 ade/scripts/parity.py --summary       # the per-section state block for the parity file

    python3 ade/scripts/parity.py                 # the check; exit 1 on any error
    python3 ade/scripts/parity.py --list [KIND]   # every key with where it comes from
    python3 ade/scripts/parity.py --unassigned    # keys no row claims, grouped by kind
    python3 ade/scripts/parity.py --counts        # the registry counts table for the parity file
    python3 ade/scripts/parity.py --json          # errors, rows and keys as JSON
    python3 ade/scripts/parity.py --capture --bin cli/target/debug/agent [--scratch DIR]   # rewrite the cli-*.md evidence
    python3 ade/scripts/parity_test.py            # the checker's tests

--capture runs the binary on an empty temporary HOME with PATH=/usr/bin:/bin:/usr/sbin:/sbin and no credentials, the
TUI in a private tmux server, and writes plans/ade-t3-evidence/cli-help.md and cli-tui.md.
"""

from __future__ import annotations

import argparse
import bisect
import collections
import datetime
import fnmatch
import glob
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
from dataclasses import dataclass, field
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
TABLE = "plans/ade-t3-parity.md"
EVIDENCE = "plans/ade-t3-evidence"
HEADER = ["ID", "Źródło", "Czynność i oczekiwany wynik", "Miejsce w Agencie", "Stan", "Dowód"]
STATES = ["do sprawdzenia", "zweryfikowane", "wyłączone ze względu na T3 Connect", "wyłączone decyzją właściciela", "zablokowane"]
REQUIRED_IDS = ["SES-01", "GIT-01"]
PLACEHOLDERS = {"", "-", "—", "do uzupełnienia", "todo", "tbd", "brak"}
ID_RE = re.compile(r"^[A-Z][A-Z0-9]*(?:-[A-Z0-9]+)*-\d{2,}$")
# Paths in backticks that must exist: this repository's own top-level directories.
# ade/src/ and ade/locales/ were the app until 0.1.138: those paths are in tag v0.1.138, not in this tree.
REPO_PATH_RE = re.compile(r"^(?:cli|ade(?!/(?:src|locales)/)|docs|plugins|plans|site|\.github)/[^\s`]*$")
VERIFIED, EXCLUDED, DECLINED, BLOCKED = "zweryfikowane", "wyłączone ze względu na T3 Connect", "wyłączone decyzją właściciela", "zablokowane"
# The states a release accepts.
SETTLED = (VERIFIED, EXCLUDED, DECLINED)
# Audit registers: frozen inputs whose IDs every main-table row keeps as aliases.
REGISTERS = {"T3": f"{EVIDENCE}/t3-actions.md", "ADE": f"{EVIDENCE}/ade-actions.md"}
ALIAS_RE = re.compile(r"^(?:(?P<reg>T3|ADE)-\d{3}|(?P<doc>[\w.-]+\.md):(?P<id>[A-Z][A-Z0-9]*(?:-[A-Z0-9]+)*-\d{2,}))$")
# Evidence files that number their own checks; each of those IDs needs a row (same ID citing the file, or an alias).
OWN_ID_DOCS = ("sessions.md", "window-ui.md")
# IDs reserved for those files: they must exist and cite their file.
RESERVED_IDS = {**{f"SES-{n}": "sessions.md" for n in range(14, 19)}, **{f"WIN-{n}": "window-ui.md" for n in range(101, 107)}}
# Features §2 keeps in scope: an excluded row may not claim them.
IN_SCOPE_KINDS = {"tailnet"}
IN_SCOPE_KEYS = {"cli:connect", "cmd:env", "cmd:move", "cli:serve", "flag:--on"}
IN_SCOPE_WORDS = re.compile(r"\b(?:ssh|tailscale|tailnet|lan|przeglądark\w*|browser)\b", re.I)
EDGE_RE = re.compile(r"(?:przypadek brzegowy|brzegowe):", re.I)
EVIDENCE_LINES = (("`Wiersz: {id}`", None), ("`Data:`", r"(?m)^\W*Data:"), ("`Rewizja:`", r"(?m)^\W*Rewizja:"),
                  ("`Wynik:`", r"(?m)^\W*Wynik:"), ("`Test:` albo `Porównanie:`", r"(?m)^\W*(?:Test|Porównanie):"))
SUMMARY_STALE = "podsumowanie stanów jest nieaktualne"

# Documentation the keys come from: headings (##, ###) and bold list items (`- **Name**`).
DOC_FILES = [
    "cli/docs/*.md",
    "docs/features.md",
    "docs/remote-sessions.md",
    "docs/instructions-and-tools.md",
    "docs/models-endpoints.md",
    "plugins/README.md",
    "README.md",
]

KINDS = {
    "cmd": "komendy wbudowane (BUILTIN_COMMANDS)",
    "cmd-waits": "komendy, które w trakcie tury czekają w kolejce (MidTurn::Waits)",
    "alias": "aliasy komend obsługiwane poza BUILTIN_COMMANDS",
    "dyncmd": "dynamiczne komendy i specjalne wejścia kompozytora",
    "cmdarg": "argumenty komend z podpowiedzi i obsługi",
    "complete": "źródła podpowiedzi w edytorze",
    "cli": "podkomendy `agent <command>` i ich argumenty",
    "flag": "flagi `agent [flags]`",
    "tool": "narzędzia modelu",
    "toolparam": "parametry narzędzi (zagnieżdżone, z wartościami enum)",
    "setting": "ustawienia settings.json (zagnieżdżone, z wartościami enum)",
    "setting-project": "klucze, które może ustawić zaufany projekt (PROJECT_KEYS)",
    "settings-row": "wiersze panelu /settings (enum Setting)",
    "settings-tab": "karty panelu /settings",
    "panel": "panele TUI (enum Panel)",
    "item": "rodzaje wpisów transkryptu (enum Item)",
    "hotkey": "skróty z /hotkeys (HOTKEYS)",
    "key": "klawisze obsługiwane w kodzie edytora i TUI (input.rs, editor.rs)",
    "panelkey": "klawisze obsługiwane w panelach i pozostałych plikach TUI",
    "mouse": "zdarzenia myszy obsługiwane w TUI",
    "event": "zdarzenia agenta (enum Event)",
    "headless": "zdarzenia JSONL `--headless`",
    "json": "pola podsumowania `--json`",
    "journal": "wpisy dziennika sesji (*.jsonl)",
    "wire": "protokół gniazda sesji: terminal ↔ serwer",
    "window": "strumień zdarzeń okna (ADR 0006)",
    "tailnet": "żądania nasłuchu `agent serve --tailnet`",
    "acp": "metody Agent Client Protocol",
    "acp-update": "rodzaje session/update ACP i ich pola",
    "acp-config": "opcje konfiguracji i tryby ACP",
    "acp-cap": "możliwości ogłaszane w initialize ACP",
    "plugin-manifest": "pola plugin.json",
    "plugin-rpc": "metody JSON-RPC wtyczek",
    "plugin-event": "zdarzenia wysyłane wtyczkom",
    "plugin-input": "odpowiedzi wtyczki na `input`",
    "plugin-context": "pola `context` wysyłane wtyczkom",
    "plugin-bundled": "wtyczki dołączone do repozytorium i ich komendy",
    "provider": "dostawcy modeli",
    "preset": "presety custom_providers",
    "login": "metody logowania w /login",
    "lsp": "wbudowane serwery językowe",
    "uiblock": "elementy bloku ```ui",
    "harness": "API skryptów Workflow i Code",
    "env": "zmienne środowiskowe czytane przez CLI (i wszystkie literały AGENT_*)",
    "doc": "sekcje dokumentacji CLI",
}


# ----------------------------------------------------------------------------------------------------------------
# Rust source handling: comments and test code are blanked, string literals are kept as tokens with their offsets.


def _blank(chars: list[str], start: int, end: int) -> None:
    for i in range(start, end):
        if chars[i] != "\n":
            chars[i] = " "


_RAW = re.compile(r'b?r(#*)"')
_ESCAPES = {"n": "\n", "t": "\t", "r": "\r", "0": "\0", "\\": "\\", '"': '"', "'": "'"}


def _decode(body: str) -> str:
    out = []
    i = 0
    while i < len(body):
        c = body[i]
        if c != "\\" or i + 1 >= len(body):
            out.append(c)
            i += 1
            continue
        n = body[i + 1]
        if n in _ESCAPES:
            out.append(_ESCAPES[n])
            i += 2
        elif n == "u" and body[i + 2 : i + 3] == "{":
            end = body.index("}", i)
            out.append(chr(int(body[i + 3 : end], 16)))
            i = end + 1
        elif n == "\n":
            i += 2
            while i < len(body) and body[i] in " \t\n":
                i += 1
        else:
            out.append(n)
            i += 2
    return "".join(out)


class RustFile:
    """A Rust file as three same-length views: the text, `code` (comments and #[cfg(test)] items blanked) and
    `skel` (string and char literal contents blanked too, for brace matching)."""

    def __init__(self, path: str, text: str):
        self.path = path
        self.text = text
        code, skel, strings = self._lex(text)
        self.code = "".join(code)
        self.skel = "".join(skel)
        self.strings = strings
        self._blank_tests()
        self.lines = [m.start() for m in re.finditer("\n", text)]

    @staticmethod
    def _lex(text: str):
        n = len(text)
        code = list(text)
        skel = list(text)
        strings = []
        i = 0
        while i < n:
            c = text[i]
            if c == "/" and text.startswith("//", i):
                j = text.find("\n", i)
                j = n if j < 0 else j
                _blank(code, i, j)
                _blank(skel, i, j)
                i = j
                continue
            if c == "/" and text.startswith("/*", i):
                depth, j = 1, i + 2
                while j < n and depth:
                    if text.startswith("/*", j):
                        depth, j = depth + 1, j + 2
                    elif text.startswith("*/", j):
                        depth, j = depth - 1, j + 2
                    else:
                        j += 1
                _blank(code, i, j)
                _blank(skel, i, j)
                i = j
                continue
            if c in "rb" and (i == 0 or not (text[i - 1].isalnum() or text[i - 1] == "_")):
                m = _RAW.match(text, i)
                if m:
                    end_quote = '"' + m.group(1)
                    j = text.find(end_quote, m.end())
                    j = n if j < 0 else j
                    strings.append((i, j + len(end_quote), text[m.end() : j]))
                    _blank(skel, m.end(), j)
                    i = j + len(end_quote)
                    continue
            if c == '"':
                j = i + 1
                while j < n and text[j] != '"':
                    j += 2 if text[j] == "\\" else 1
                strings.append((i, j + 1, _decode(text[i + 1 : j])))
                _blank(skel, i + 1, j)
                i = j + 1
                continue
            if c == "'":
                if i + 1 < n and text[i + 1] == "\\":
                    j = i + 3 if text[i + 2 : i + 3] in ("'", "\\") else text.find("'", i + 2)
                    _blank(skel, i + 1, j)
                    i = j + 1
                    continue
                if i + 2 < n and text[i + 2] == "'":
                    _blank(skel, i + 1, i + 2)
                    i += 3
                    continue
            i += 1
        return code, skel, strings

    def _blank_tests(self) -> None:
        code, skel = list(self.code), list(self.skel)
        removed = []
        for m in re.finditer(r"#\[cfg\(test\)\]", self.skel):
            j = m.end()
            # Skip further attributes, then the item: up to its matching brace, or to `;`.
            while True:
                k = re.compile(r"\s*#\[[^\]]*\]").match(self.skel, j)
                if not k:
                    break
                j = k.end()
            brace = self.skel.find("{", j)
            semi = self.skel.find(";", j)
            if brace >= 0 and (semi < 0 or brace < semi):
                end = self.match_brace(brace) + 1
            else:
                end = semi + 1 if semi >= 0 else len(self.skel)
            _blank(code, m.start(), end)
            _blank(skel, m.start(), end)
            removed.append((m.start(), end))
        self.code, self.skel = "".join(code), "".join(skel)
        if removed:
            self.strings = [s for s in self.strings if not any(a <= s[0] < b for a, b in removed)]

    def line(self, index: int) -> int:
        return bisect.bisect_left(self.lines, index) + 1

    def where(self, index: int) -> str:
        return f"{self.path}:{self.line(index)}"

    def match_brace(self, open_index: int) -> int:
        pairs = {"{": "}", "(": ")", "[": "]"}
        close = pairs[self.skel[open_index]]
        opener = self.skel[open_index]
        depth = 0
        for i in range(open_index, len(self.skel)):
            ch = self.skel[i]
            if ch == opener:
                depth += 1
            elif ch == close:
                depth -= 1
                if depth == 0:
                    return i
        raise ValueError(f"{self.where(open_index)}: unbalanced {opener}")

    def fn_body(self, name: str, start: int = 0) -> tuple[int, int] | None:
        """(open brace, close brace) of `fn name`."""
        m = re.compile(r"\bfn\s+" + re.escape(name) + r"\b").search(self.skel, start)
        if not m:
            return None
        depth = 0
        for i in range(m.end(), len(self.skel)):
            ch = self.skel[i]
            if ch in "([<":
                depth += 1
            elif ch in ")]>":
                depth -= 1
            elif ch == "{" and depth <= 0:
                return i, self.match_brace(i)
            elif ch == ";" and depth <= 0:
                return None
        return None

    def item_body(self, pattern: str) -> tuple[int, int] | None:
        """The braced or bracketed body that follows the first match of `pattern` in the skeleton."""
        m = re.compile(pattern).search(self.skel)
        if not m:
            return None
        for i in range(m.end(), len(self.skel)):
            if self.skel[i] in "{[(":
                return i, self.match_brace(i)
        return None

    def strings_in(self, start: int, end: int) -> list[tuple[int, int, str]]:
        return [s for s in self.strings if start <= s[0] < end]

    def arms(self, open_index: int) -> list[tuple[int, int, int, int]]:
        """Arms of the match block opening at `open_index`: (pattern start, `=>`, body start, body end)."""
        close = self.match_brace(open_index)
        arms = []
        i = open_index + 1
        pattern_start = None
        depth = 0
        while i < close:
            ch = self.skel[i]
            if pattern_start is None and not ch.isspace() and ch != ",":
                pattern_start = i
            if ch in "([{":
                depth += 1
            elif ch in ")]}":
                depth -= 1
            elif depth == 0 and self.skel.startswith("=>", i) and pattern_start is not None:
                j = i + 2
                while self.skel[j].isspace():
                    j += 1
                if self.skel[j] == "{":
                    end = self.match_brace(j) + 1
                else:
                    end, d = j, 0
                    while end < close:
                        c2 = self.skel[end]
                        if c2 in "([{":
                            d += 1
                        elif c2 in ")]}":
                            d -= 1
                        elif c2 == "," and d == 0:
                            break
                        end += 1
                arms.append((pattern_start, i, j, end))
                pattern_start = None
                i = end
                continue
            i += 1
        return arms

    def const_strings(self, name: str) -> list[str]:
        body = self.item_body(r"\bconst\s+" + re.escape(name) + r"\b[^=]*=")
        if not body:
            return []
        return [s[2] for s in self.strings_in(*body)]


def json_paths(rf: RustFile, open_index: int, prefix: str = "") -> list[tuple[str, int]]:
    """Dotted key paths of a `json!({...})` object literal; values that are Rust expressions are skipped."""
    out = []
    close = rf.match_brace(open_index)
    strings = {s[0]: s for s in rf.strings_in(open_index, close)}
    i = open_index + 1
    expect_key = True
    while i < close:
        ch = rf.skel[i]
        if ch.isspace() or ch == ",":
            if ch == ",":
                expect_key = True
            i += 1
            continue
        if expect_key and i in strings:
            start, end, key = strings[i]
            j = end
            while rf.skel[j].isspace():
                j += 1
            if rf.skel[j] != ":":
                i = end
                continue
            j += 1
            while rf.skel[j].isspace():
                j += 1
            out.append((prefix + key, start))
            if rf.skel[j] == "{":
                out.extend(json_paths(rf, j, prefix + key + "."))
                i = rf.match_brace(j) + 1
            else:
                # A value: skip to the next comma at this depth.
                d = 0
                while j < close:
                    c2 = rf.skel[j]
                    if c2 in "([{":
                        d += 1
                    elif c2 in ")]}":
                        d -= 1
                    elif c2 == "," and d == 0:
                        break
                    j += 1
                i = j
            expect_key = False
            continue
        if ch in "([{":
            i = rf.match_brace(i) + 1
            continue
        i += 1
    return out


# ----------------------------------------------------------------------------------------------------------------
# Surfaces


@dataclass
class Surface:
    key: str
    where: str


class Repo:
    def __init__(self, root: Path):
        self.root = Path(root)
        self._rust: dict[str, RustFile] = {}
        self.errors: list[str] = []

    def exists(self, rel: str) -> bool:
        return (self.root / rel).exists()

    def read(self, rel: str) -> str:
        return (self.root / rel).read_text(encoding="utf-8")

    def rust(self, rel: str) -> RustFile:
        if rel not in self._rust:
            self._rust[rel] = RustFile(rel, self.read(rel))
        return self._rust[rel]

    def rust_sources(self, under: str = "cli/src") -> list[str]:
        out = []
        for path in sorted((self.root / under).rglob("*.rs")):
            rel = path.relative_to(self.root).as_posix()
            if path.name == "tests.rs" or "/tests/" in rel:
                continue
            out.append(rel)
        return out

    def fail(self, message: str) -> None:
        self.errors.append(message)


class Extract:
    def __init__(self, repo: Repo):
        self.repo = repo
        self.surfaces: dict[str, Surface] = {}

    def add(self, key: str, where: str) -> None:
        if key not in self.surfaces:
            self.surfaces[key] = Surface(key, where)

    def need(self, value, what: str):
        if not value:
            self.repo.fail(f"ekstrakcja: nie znaleziono {what}; zaktualizuj ade/scripts/parity.py")
        return value


def extract_commands(x: Extract) -> list[str]:
    rf = x.repo.rust("cli/src/tui/commands.rs")
    body = x.need(rf.item_body(r"\bconst\s+BUILTIN_COMMANDS\b[^=]*="), "BUILTIN_COMMANDS")
    names = []
    if not body:
        return names
    for m in re.finditer(r'\(\s*"([^"]+)",\s*MidTurn::(Runs|Waits)', rf.code[body[0] : body[1]]):
        at = body[0] + m.start(1)
        names.append(m.group(1))
        x.add(f"cmd:{m.group(1)}", rf.where(at))
        if m.group(2) == "Waits":
            x.add(f"cmd-waits:{m.group(1)}", rf.where(at))
    x.need(names, "wpisów BUILTIN_COMMANDS")
    return names


def _submit_match(rf: RustFile):
    body = rf.fn_body("submit")
    if not body:
        return None, None
    m = re.compile(r"(?m)^[ \t]*match\s+name\s*\{").search(rf.skel, body[0], body[1])
    return body, (m.end() - 1 if m else None)


def extract_aliases_and_dynamic(x: Extract, builtin: list[str]) -> None:
    rf = x.repo.rust("cli/src/tui/commands.rs")
    body, open_index = _submit_match(rf)
    if not x.need(open_index, "`match name` w App::submit"):
        return
    handled = {}
    for m in re.finditer(r'command_args\(&text,\s*"/([^"]+)"\)', rf.code[body[0] : body[1]]):
        handled.setdefault(m.group(1), body[0] + m.start(1))
    # Newer CLIs normalize aliases before dispatch. Include the input names
    # but never mistake the normalization match for the actual handlers.
    for m in re.compile(r"\blet\s+name\s*=\s*match\s+name\s*\{").finditer(rf.skel, body[0], open_index):
        for start, arrow, _, _ in rf.arms(m.end() - 1):
            for at, _, alias in rf.strings_in(start, arrow):
                handled.setdefault(alias, at)
    for pattern_start, arrow, _, _ in rf.arms(open_index):
        pattern = rf.code[pattern_start:arrow]
        guard = ""
        if re.match(r"\s*[a-z_]\w*\s+if\b", pattern):
            ident, guard = re.match(r"\s*([a-z_]\w*)\s+if\b(.*)", pattern, re.S).groups()
            prefix = re.search(r'strip_prefix\("([^"]+)"\)', guard)
            if prefix:
                key = prefix.group(1) + "<name>"
            elif "self.plugins" in guard:
                key = "<plugin command>"
            elif "saved_workflows" in guard:
                key = "<saved workflow>"
            elif "is_command_name" in guard:
                key = "<unknown command>"
            else:
                key = "<" + re.sub(r"\W+", "-", guard.strip())[:40] + ">"
            x.add(f"dyncmd:{key}", rf.where(pattern_start))
            continue
        if re.match(r"\s*_\s*$", pattern):
            x.add("dyncmd:<message>", rf.where(pattern_start))
            continue
        for s in rf.strings_in(pattern_start, arrow):
            if s[0] < pattern_start + len(pattern.split(" if ")[0]) + 1:
                handled.setdefault(s[2], s[0])
    for name, at in handled.items():
        if name not in builtin:
            x.add(f"alias:{name}", rf.where(at))
    text = rf.code[body[0] : body[1]]
    if "strip_prefix('!')" in text:
        x.add("dyncmd:!<command>", rf.where(body[0] + text.index("strip_prefix('!')")))
        if "starts_with('!')" in text:
            x.add("dyncmd:!!<command>", rf.where(body[0] + text.index("starts_with('!')")))
    # Follow the helper shared by the terminal and the window only if submit calls it.
    stop = rf.skel.find("modes::stopped_by(", *body)
    if stop < 0 and "self.stop_requested_modes(" in rf.skel[body[0] : body[1]]:
        helper = rf.fn_body("stop_requested_modes")
        if helper:
            stop = rf.skel.find("modes::stopped_by(", *helper)
    if stop >= 0:
        x.add("dyncmd:<stop phrase>", rf.where(stop))
    if "mentions_ultracode" in text:
        x.add("dyncmd:<ultracode>", rf.where(body[0] + text.index("mentions_ultracode")))


def _resolve_list(x: Extract, expr: str) -> list[str]:
    """Values of THINKING_LEVELS, PONYTAIL_LEVELS, CAVEMAN_LEVELS or MODES labels named in a completion arm."""
    consts = {
        "THINKING_LEVELS": "cli/src/settings.rs",
        "PONYTAIL_LEVELS": "cli/src/agent/modes.rs",
        "CAVEMAN_LEVELS": "cli/src/agent/modes.rs",
    }
    for name, path in consts.items():
        if name in expr:
            return x.repo.rust(path).const_strings(name)
    if "MODES" in expr:
        return mode_labels(x.repo)
    return []


def mode_labels(repo: Repo) -> list[str]:
    rf = repo.rust("cli/src/agent/permissions.rs")
    body = rf.fn_body("label")
    return [s[2] for s in rf.strings_in(*body)] if body else []


def extract_command_args(x: Extract) -> None:
    rf = x.repo.rust("cli/src/tui/complete.rs")
    body = x.need(rf.fn_body("matching_args"), "matching_args w complete.rs")
    if body:
        m = re.compile(r"\bmatch\s+name\s*\{").search(rf.skel, body[0], body[1])
        for pattern_start, arrow, arm_start, arm_end in rf.arms(m.end() - 1):
            names = [s[2] for s in rf.strings_in(pattern_start, arrow)]
            if not names:
                continue
            arm = rf.code[arm_start:arm_end]
            values = re.findall(r'\(\s*"([^"]+)",\s*"', arm) or _resolve_list(x, arm)
            if not values:
                x.repo.fail(f"ekstrakcja: {rf.where(arm_start)} argumenty /{names[0]} nieznanego rodzaju")
            for name in names:
                for value in values:
                    x.add(f"cmdarg:{name} {value}", rf.where(arm_start))
    cmd = x.repo.rust("cli/src/tui/commands.rs")
    sub, open_index = _submit_match(cmd)
    if open_index is not None:
        for pattern_start, arrow, arm_start, arm_end in cmd.arms(open_index):
            pattern = cmd.code[pattern_start:arrow]
            names = re.findall(r'"([a-z][a-z0-9:-]*)"', pattern.split(" if ")[0])
            for value in re.findall(r'\bargs\s*==\s*"([^"]+)"', pattern):
                for name in names:
                    x.add(f"cmdarg:{name} {value}", cmd.where(pattern_start))
            inner = re.compile(r"\bmatch\s+args\s*\{").search(cmd.skel, arm_start, arm_end)
            if inner:
                for p2, a2, _, _ in cmd.arms(inner.end() - 1):
                    for s in cmd.strings_in(p2, a2):
                        if s[2]:
                            for name in names:
                                x.add(f"cmdarg:{name} {s[2]}", cmd.where(p2))
    effort = x.repo.rust("cli/src/tui/effort.rs")
    body = x.need(effort.fn_body("effort_command"), "effort_command w effort.rs")
    if body:
        m = re.compile(r"\bmatch\s+args\s*\{").search(effort.skel, body[0], body[1])
        for p2, a2, _, _ in effort.arms(m.end() - 1):
            for s in effort.strings_in(p2, a2):
                if s[2]:
                    for name in ("thinking", "effort"):
                        x.add(f"cmdarg:{name} {s[2]}", effort.where(p2))


def extract_completion(x: Extract) -> None:
    rf = x.repo.rust("cli/src/tui/input.rs")
    for m in re.finditer(r"self\.(\w+)_query\(\)", rf.code):
        x.add(f"complete:{m.group(1)}", rf.where(m.start()))
    if "accept_slash" in rf.code:
        x.add("complete:slash", rf.where(rf.code.index("accept_slash")))


def extract_cli(x: Extract) -> None:
    main = x.repo.rust("cli/src/main.rs")
    body = x.need(main.fn_body("main"), "fn main w main.rs")
    if not body:
        return
    text = main.code[body[0] : body[1]]
    handlers = []
    for m in re.finditer(r'Some\("([a-z-]+)"\)(\s+if\b[^\n]*?)?\s*=>\s*Some\(([\w:]+)\(', text):
        name, guard, handler = m.group(1), m.group(2) or "", m.group(3)
        flag = re.search(r'"(--[a-z-]+)"', guard)
        key = f"{name} {flag.group(1)}" if flag else name
        x.add(f"cli:{key}", main.where(body[0] + m.start(1)))
        handlers.append((name, handler))
    parse = main.fn_body("parse_args")
    if parse:
        for m in re.finditer(r'args\.first\(\)\.is_some_and\(\|command\|\s*command\s*==\s*"([a-z-]+)"\)', main.code[parse[0] : parse[1]]):
            x.add(f"cli:{m.group(1)}", main.where(parse[0] + m.start(1)))
    for name, handler in handlers:
        if "::" in handler:
            module, fn = handler.rsplit("::", 1)
            path = f"cli/src/{module.replace('::', '/')}.rs"
            module_dir = path.removesuffix(".rs")
            if not x.repo.exists(path) and x.repo.exists(f"{module_dir}/mod.rs"):
                path = f"{module_dir}/mod.rs"
                # A directory module may re-export its CLI handler from a child.
                exported = re.search(rf"\buse (\w+)::{re.escape(fn)};", x.repo.rust(path).code)
                if exported:
                    path = f"{module_dir}/{exported.group(1)}.rs"
        else:
            path, fn = "cli/src/main.rs", handler
        if not x.repo.exists(path):
            x.repo.fail(f"ekstrakcja: brak {path} dla `agent {name}`")
            continue
        rf = x.repo.rust(path)
        fn_body = rf.fn_body(fn)
        if not fn_body:
            x.repo.fail(f"ekstrakcja: brak fn {fn} w {path} dla `agent {name}`")
            continue
        spans = [(rf, fn_body)]
        # One level of helpers in the same file that the handler calls.
        for call in sorted(set(re.findall(r"(?<![\w.:])([a-z_]\w*)\(", rf.code[fn_body[0] : fn_body[1]]))):
            signature = re.search(r"\bfn\s+" + call + r"\b\s*(?:<[^>]*>)?\(([^)]*)\)", rf.skel)
            # Only helpers handed the arguments: `fn install(args: &[String])`, not `fn discovered(status: &Value)`.
            if call != fn and signature and re.search(r"\bargs\b|\[String\]|Vec<String>", signature.group(1)):
                helper = rf.fn_body(call)
                if helper:
                    spans.append((rf, helper))
        # A subcommand can give a slice of the arguments to its own parser, e.g.
        # service::command delegates protect --undo and --yes to protect::flags.
        for module, call in re.findall(r'\b([a-z_]\w*)::([a-z_]\w*)\(\s*(?:flags|args)\b', rf.code[fn_body[0] : fn_body[1]]):
            child_path = f"{path.removesuffix('.rs')}/{module}.rs"
            if x.repo.exists(child_path):
                child = x.repo.rust(child_path)
                helper = child.fn_body(call)
                if helper:
                    spans.append((child, helper))
        for source, (start, end) in spans:
            code = source.code[start:end]
            for m in re.finditer(r'(?:==\s*|value\(\s*)"(-{1,2}[a-z][a-z-]*)"|"(-{1,2}[a-z][a-z-]*)"\s*(?:=>|\|(?!\|)|if\b)', code):
                x.add(f"cli:{name} {m.group(1) or m.group(2)}", source.where(start + m.start()))
            for m in re.finditer(r'(?:[!=]=\s*|Some\(\s*)"([a-z][a-z-]*)"|"([a-z][a-z-]*)"\s*(?:=>|\|(?!\|)|if\b)', code):
                word = m.group(1) or m.group(2)
                x.add(f"cli:{name} {word}", source.where(start + m.start()))


def extract_flags(x: Extract) -> None:
    main = x.repo.rust("cli/src/main.rs")
    body = x.need(main.fn_body("parse_args"), "parse_args w main.rs")
    if not body:
        return
    m = re.compile(r"\bmatch\s+arg\.as_str\(\)\s*\{").search(main.skel, body[0], body[1])
    if not x.need(m, "`match arg.as_str()` w parse_args"):
        return
    for pattern_start, arrow, _, _ in main.arms(m.end() - 1):
        guard = re.search(r"\bif\s+(acp|serve)\b", main.code[pattern_start:arrow])
        for s in main.strings_in(pattern_start, arrow):
            if s[2].startswith("-"):
                x.add(f"cli:{guard.group(1)} {s[2]}" if guard else f"flag:{s[2]}", main.where(s[0]))


def usage_text(repo: Repo) -> str:
    main = repo.rust("cli/src/main.rs")
    body = main.item_body(r"\bconst\s+USAGE\b[^=]*=")
    version = re.search(r'^version\s*=\s*"([^"]+)"', repo.read("cli/Cargo.toml"), re.M).group(1)
    parts = []
    for s in main.strings_in(*body):
        parts.append(s[2])
    # concat!("agent v", env!("CARGO_PKG_VERSION"), r#"..."#): the middle string is the env name.
    return parts[0] + version + parts[2]


def usage_name(line: str) -> str:
    """The flag or command column of a USAGE line: up to a gap of two spaces, or up to the first space at or past the
    description column when a long name leaves only one."""
    gap = re.search(r"\S {2,}", line[2:])
    if gap and gap.start() + 3 <= 31:
        return line[2 : gap.start() + 3].strip()
    space = line.find(" ", 29)
    return line[2:space].strip() if space > 0 else line[2:].strip()


def check_usage(x: Extract, keys: set[str]) -> None:
    """Every flag and command `agent --help` names exists in the code."""
    usage = usage_text(x.repo)
    section = None
    for line in usage.splitlines():
        if line in ("Commands:", "Flags:", "Examples:"):
            section = line
            continue
        if not line.startswith("  ") or line[2] == " ":
            continue
        name = usage_name(line)
        if section == "Flags:":
            for flag in re.findall(r"(?<![\w-])(-{1,2}[a-z][a-z-]*)", name):
                if f"flag:{flag}" not in keys:
                    x.repo.fail(f"`agent --help` opisuje flagę {flag}, której parse_args nie obsługuje")
        elif section == "Commands:":
            words = name.split()
            if f"cli:{words[0]}" not in keys and not any(k.startswith(f"cli:{words[0]} ") for k in keys):
                x.repo.fail(f"`agent --help` opisuje komendę {words[0]}, której main nie obsługuje")
            for flag in re.findall(r"(?<![\w-])(-{1,2}[a-z][a-z-]*)", name):
                if not any(k == f"cli:{words[0]} {flag}" for k in keys):
                    x.repo.fail(f"`agent --help` opisuje `{name}`, a `agent {words[0]}` nie obsługuje {flag}")


def extract_tools(x: Extract) -> None:
    rf = x.repo.rust("cli/src/tools/mod.rs")
    body = x.need(rf.item_body(r"\bconst\s+FACTS\b[^=]*="), "FACTS w tools/mod.rs")
    facts = []
    if body:
        for m in re.finditer(r'Facts\s*\{\s*name:\s*"([^"]+)"', rf.code[body[0] : body[1]]):
            facts.append(m.group(1))
            x.add(f"tool:{m.group(1)}", rf.where(body[0] + m.start(1)))
    tools = json.loads(x.repo.read("cli/src/tools/tools.json"))
    schemas = {t["name"]: t for t in tools}
    plan = x.repo.rust("cli/src/tools/plan.rs")
    tool_fn = plan.fn_body("tool")
    if tool_fn:
        m = re.compile(r"json!\(").search(plan.skel, tool_fn[0])
        literal = plan.text[m.end() : plan.match_brace(m.end() - 1)]
        try:
            schema = json.loads(literal)
            schemas[schema["name"]] = schema
        except ValueError as error:
            x.repo.fail(f"ekstrakcja: schemat ExitPlanMode w plan.rs nie jest JSON-em: {error}")
    for name in schemas:
        if name not in facts:
            x.repo.fail(f"narzędzie {name} ma schemat, ale nie ma wpisu w FACTS (cli/src/tools/mod.rs)")
    for name in facts:
        if name not in schemas:
            x.repo.fail(f"narzędzie {name} jest w FACTS, ale nie ma schematu w tools.json ani plan.rs")
    for name, schema in schemas.items():
        where = "cli/src/tools/plan.rs" if name == "ExitPlanMode" else "cli/src/tools/tools.json"
        for path in schema_paths(schema.get("input_schema", {}), ""):
            x.add(f"toolparam:{name}{path}", where)
    runner = x.repo.rust("cli/src/process/runner.rs")
    body = runner.fn_body("tool")
    if x.need(body, "Shell::tool w process/runner.rs"):
        for s in runner.strings_in(*body):
            x.add(f"tool:{s[2]}", runner.where(s[0]))
    if re.search(r'format!\("\{\}__\{\}"', x.repo.rust("cli/src/plugins.rs").code):
        x.add("tool:<plugin>__<tool>", "cli/src/plugins.rs")
    for path in x.repo.rust_sources("cli/src/mcp"):
        code = x.repo.rust(path).code
        if "mcp__" in code:
            x.add("tool:mcp__<server>__<tool>", path)
            break


def schema_paths(schema: dict, prefix: str) -> list[str]:
    """`.field` per property, recursing into objects, `[]` items and maps, plus `=value` per enum or const value."""
    out = []
    for value in schema.get("enum", []):
        if value != "":
            out.append(f"{prefix}={value}")
    if "const" in schema:
        out.append(f"{prefix}={schema['const']}")
    for alternative in schema.get("oneOf", []) + schema.get("anyOf", []):
        out.extend(p for p in schema_paths(alternative, prefix) if p.startswith(prefix + "="))
    for name, sub in schema.get("properties", {}).items():
        out.append(f"{prefix}.{name}")
        out.extend(schema_paths(sub, f"{prefix}.{name}"))
    items = schema.get("items")
    if isinstance(items, dict):
        out.extend(schema_paths(items, f"{prefix}[]"))
    extra = schema.get("additionalProperties")
    if isinstance(extra, dict):
        out.append(f"{prefix}.*")
        out.extend(schema_paths(extra, f"{prefix}.*"))
    return out


def extract_settings(x: Extract) -> None:
    schema = json.loads(x.repo.read("cli/src/settings.schema.json"))
    settings_rs = x.repo.rust("cli/src/settings.rs")
    literals = {s[2] for s in settings_rs.strings}
    for name, sub in schema.get("properties", {}).items():
        if name == "$schema":
            continue
        x.add(f"setting:{name}", "cli/src/settings.schema.json")
        for path in schema_paths(sub, ""):
            x.add(f"setting:{name}{path}", "cli/src/settings.schema.json")
        if name not in literals:
            x.repo.fail(f"ustawienie {name} jest w settings.schema.json, ale settings.rs go nie wymienia")
    body = x.need(settings_rs.item_body(r"\bconst\s+PROJECT_KEYS\b[^=]*="), "PROJECT_KEYS w settings.rs")
    if body:
        for s in settings_rs.strings_in(*body):
            x.add(f"setting-project:{s[2]}", settings_rs.where(s[0]))
            if s[2] not in schema["properties"]:
                x.repo.fail(f"PROJECT_KEYS wymienia {s[2]}, którego nie ma w settings.schema.json")
    panels = x.repo.rust("cli/src/tui/settings_panels.rs")
    for variant, at in enum_variants(panels, "Setting"):
        x.add(f"settings-row:{variant}", panels.where(at))
    for s in [s for s in panels.strings if s[0] >= 0][:0]:
        pass
    body = panels.item_body(r"\bconst\s+SETTINGS_TABS\b[^=]*=")
    if x.need(body, "SETTINGS_TABS w settings_panels.rs"):
        for s in panels.strings_in(*body):
            x.add(f"settings-tab:{s[2]}", panels.where(s[0]))


def enum_variants(rf: RustFile, name: str) -> list[tuple[str, int]]:
    body = rf.item_body(r"\benum\s+" + name + r"\b")
    if not body:
        return []
    out = []
    depth = 0
    i = body[0] + 1
    expecting = True
    while i < body[1]:
        ch = rf.skel[i]
        if ch in "({[":
            depth += 1
        elif ch in ")}]":
            depth -= 1
        elif depth == 0 and ch == ",":
            expecting = True
        elif depth == 0 and expecting and ch.isupper():
            m = re.compile(r"[A-Z]\w*").match(rf.skel, i)
            out.append((m.group(0), i))
            i = m.end()
            expecting = False
            continue
        elif depth == 0 and ch == "#":
            # An attribute: skip it.
            i = rf.match_brace(rf.skel.index("[", i)) + 1
            continue
        i += 1
    return out


def extract_enums(x: Extract) -> None:
    for path, enum, kind in (
        ("cli/src/tui/panels.rs", "Panel", "panel"),
        ("cli/src/tui/mod.rs", "Item", "item"),
        ("cli/src/agent/mod.rs", "Event", "event"),
    ):
        rf = x.repo.rust(path)
        variants = x.need(enum_variants(rf, enum), f"enum {enum} w {path}")
        for variant, at in variants or []:
            x.add(f"{kind}:{variant}", rf.where(at))


def hotkey_entries(repo: Repo) -> list[tuple[str, str, str, str, int]]:
    """(group, macOS label, other label, action, offset) for each HOTKEYS entry."""
    rf = repo.rust("cli/src/tui/mod.rs")
    body = rf.item_body(r"\bconst\s+HOTKEYS\b[^=]*=")
    if not body:
        return []
    out = []
    code = rf.code[body[0] : body[1]]
    groups = [(m.start(), m.group(1)) for m in re.finditer(r'\(\s*"([^"]+)",\s*&\[', code)]
    # Labels can differ on macOS, Windows, or both. Preserve the fallback
    # label for Linux and the separate Windows binding in the registry.
    entry = re.compile(
        r'\(\s*(?:'
        r'(?:if\s+cfg!\(target_os\s*=\s*"macos"\)\s*\{\s*"(?P<mac>[^"]*)"\s*\}\s*else\s*)?'
        r'(?:if\s+cfg!\(windows\)\s*\{\s*"(?P<win>[^"]*)"\s*\}\s*else\s*)?'
        r'\{\s*"(?P<default>[^"]*)"\s*\}|"(?P<all>[^"]*)"),\s*"(?P<action>[^"]*)"\s*,?\s*\)'
    )
    for m in entry.finditer(code):
        group = [g for start, g in groups if start < m.start()]
        other = m["all"] or m["default"]
        mac = m["mac"] or other
        if m["win"] is not None:
            other += " ~ Windows: " + m["win"]
        action = m["action"]
        out.append((group[-1] if group else "", mac, other, action, body[0] + m.start()))
    return out


def hotkey_key(mac: str, other: str) -> str:
    return f"hotkey:{mac}" if mac == other else f"hotkey:{mac} ~ {other}"


def extract_hotkeys(x: Extract) -> None:
    rf = x.repo.rust("cli/src/tui/mod.rs")
    entries = x.need(hotkey_entries(x.repo), "HOTKEYS w tui/mod.rs")
    for _, mac, other, _, at in entries or []:
        x.add(hotkey_key(mac, other), rf.where(at))


KEY_NAMES = {"BackTab": "Shift+Tab"}


def key_bindings(rf: RustFile) -> list[tuple[str, int]]:
    """Each `KeyCode::… if guard =>` arm as a binding such as `Ctrl+C`, `Alt/Ctrl+Left` or `Shift/Alt+Enter`."""
    out = []
    for m in re.finditer(r"(?m)^[ \t]*((?:KeyCode::\w+(?:\([^)]*\))?\s*\|?\s*)+)(\bif\b[^\n]*?)?=>", rf.code):
        guard = m.group(2) or ""
        mods = []
        for word, label in (("cmd", "Cmd"), ("SUPER", "Super"), ("ctrl", "Ctrl"), ("CONTROL", "Ctrl"), ("alt", "Alt"), ("ALT", "Alt"), ("shift", "Shift"), ("SHIFT", "Shift")):
            if re.search(r"\b" + word + r"\b", guard) and label not in mods:
                mods.append(label)
        joined = "/".join(mods) if re.search(r"\|\|", guard) else "+".join(mods)
        for key in re.findall(r"KeyCode::(\w+(?:\([^)]*\))?)", m.group(1)):
            for name in key_names(key):
                out.append(((joined + "+" if joined else "") + name, m.start(1)))
    return out


def key_names(key: str) -> list[str]:
    """`Char('j' | 'l')` → J, L; `Char(c @ '1'..='9')` → 1..9; `Char(' ')` → Space; `BackTab` → Shift+Tab."""
    char = re.fullmatch(r"Char\((.*)\)", key)
    if not char:
        return [KEY_NAMES.get(key, key)]
    chars = [c.upper().replace(" ", "Space") for c in re.findall(r"'(.)'", char.group(1))]
    if "..=" in char.group(1) and len(chars) == 2:
        return [f"{chars[0]}..{chars[1]}"]
    return chars


def extract_keys(x: Extract) -> None:
    for path in ("cli/src/tui/input.rs", "cli/src/tui/editor.rs"):
        rf = x.repo.rust(path)
        bindings = x.need(key_bindings(rf), f"przypisań klawiszy w {path}")
        for binding, at in bindings or []:
            x.add(f"key:{binding}", rf.where(at))


# Files whose keys other kinds cover: the editor and the main key handler (`key:`), and the key encoding of the
# session socket (`wire:input.key`).
PANEL_KEY_SKIP = {"cli/src/tui/input.rs", "cli/src/tui/editor.rs", "cli/src/tui/wire.rs"}


def extract_panel_keys(x: Extract) -> None:
    """Keys every other TUI file handles, as `panelkey:<file>.<fn> <key>` (the handler that reads them): arms through
    key_bindings, and any other `KeyCode::…` (comparisons, `matches!`, tuple patterns) with the modifiers its
    condition names."""
    for path in x.repo.rust_sources("cli/src/tui"):
        if path in PANEL_KEY_SKIP:
            continue
        rf = x.repo.rust(path)
        stem = path.removeprefix("cli/src/tui/").removesuffix(".rs")

        impls = []
        for m in re.finditer(r"\bimpl\b(?:\s*<[^>{]*>)?\s+(?:[\w:<>]+\s+for\s+)?([\w:]+)[^{;]*\{", rf.skel):
            impls.append((m.group(1).split("::")[-1], m.end() - 1, rf.match_brace(m.end() - 1)))

        def handler(at: int) -> str:
            fn = enclosing_fn(rf, at)
            # Panel types with their own `fn key` are named by type; App's handlers have unique names.
            owner = [name for name, a, b in impls if a < at < b and name != "App"]
            return f"{stem}." + ".".join(owner[-1:] + [fn[0] if fn else "-"])

        for binding, at in key_bindings(rf):
            x.add(f"panelkey:{handler(at)} {binding}", rf.where(at))
        spans = [(m.start(1), m.end(1)) for m in re.finditer(r"(?m)^[ \t]*((?:KeyCode::\w+(?:\([^)]*\))?\s*\|?\s*)+)(\bif\b[^\n]*?)?=>", rf.code)]
        for m in re.finditer(r"KeyCode::(\w+(?:\([^)]*\))?)", rf.code):
            if any(a <= m.start() < b for a, b in spans):
                continue
            # The condition around the key, which may span lines: from the last `;`, `{`, `}` or `=>` to the next.
            begin = max(rf.code.rfind(mark, 0, m.start()) for mark in (";", "{", "}", "=>"))
            ends = [i for i in (rf.code.find(mark, m.end()) for mark in (";", "{", "=>")) if i >= 0]
            context = rf.code[begin + 1 : min(ends) if ends else len(rf.code)]
            mods = [label for word, label in (("CONTROL|ctrl", "Ctrl"), ("ALT|alt", "Alt"), ("SHIFT|shift", "Shift")) if re.search(r"\b(?:" + word + r")\b", context)]
            for name in key_names(m.group(1)):
                if name != "Char":
                    x.add(f"panelkey:{handler(m.start())} {'+'.join(mods + [name])}", rf.where(m.start()))


def extract_mouse(x: Extract) -> None:
    """Mouse events the TUI handles, as `mouse:<file>.<fn> <event>` (`Down(Left)`, `ScrollUp`…); wire.rs only encodes
    them for the socket (`wire:input.mouse`)."""
    for path in x.repo.rust_sources("cli/src/tui"):
        if path in PANEL_KEY_SKIP - {"cli/src/tui/input.rs"}:
            continue
        rf = x.repo.rust(path)
        stem = path.removeprefix("cli/src/tui/").removesuffix(".rs")
        for m in re.finditer(r"MouseEventKind::(\w+)(?:\(\s*MouseButton::(\w+)\s*\))?", rf.code):
            fn = enclosing_fn(rf, m.start())
            event = m.group(1) + (f"({m.group(2)})" if m.group(2) else "")
            x.add(f"mouse:{stem}.{fn[0] if fn else '-'} {event}", rf.where(m.start()))


def extract_run_modes(x: Extract) -> None:
    main = x.repo.rust("cli/src/main.rs")
    body = x.need(main.fn_body("headless_mode"), "headless_mode w main.rs")
    if body:
        for at, paths in json_literals(main, *body):
            kind = re.search(r'"type":\s*"(\w+)"', main.code[at : at + 200])
            if not kind:
                continue
            x.add(f"headless:{kind.group(1)}", main.where(at))
            for path, offset in paths:
                if path != "type":
                    x.add(f"headless:{kind.group(1)}.{path}", main.where(offset))
        if "usage::entry" in main.code[body[0] : body[1]]:
            x.add("headless:usage", main.where(body[0] + main.code[body[0] : body[1]].index("usage::entry")))
            usage = x.repo.rust("cli/src/agent/usage.rs")
            entry = x.need(usage.fn_body("entry"), "usage::entry")
            if entry:
                for at, paths in json_literals(usage, *entry):
                    for path, offset in paths:
                        if path != "type":
                            x.add(f"headless:usage.{path}", usage.where(offset))
    agent = x.repo.rust("cli/src/agent/mod.rs")
    body = x.need(agent.fn_body("summary"), "Agent::summary w agent/mod.rs")
    if body:
        m = re.compile(r"json!\(\s*\{").search(agent.skel, body[0])
        for path, at in json_paths(agent, m.end() - 1):
            x.add(f"json:{path}", agent.where(at))
    print_mode = main.fn_body("print_mode")
    if print_mode and '"error"' in main.code[print_mode[0] : print_mode[1]]:
        x.add("json:error", main.where(print_mode[0] + main.code[print_mode[0] : print_mode[1]].index('"error"')))


def extract_journal(x: Extract) -> None:
    session = x.repo.rust("cli/src/agent/session.rs")
    for fn in ("history", "summarize"):
        body = x.need(session.fn_body(fn), f"Session::{fn} w agent/session.rs")
        if body:
            for m in re.finditer(r'Some\(([^)]*)\)\s*(?:if\b[^=]*)?=>', session.code[body[0] : body[1]]):
                for name in re.findall(r'"(\w+)"', m.group(1)):
                    x.add(f"journal:{name}", session.where(body[0] + m.start()))
    agent = x.repo.rust("cli/src/agent/mod.rs")
    impl = agent.item_body(r"\bimpl\s+History\b")
    if x.need(impl, "impl History w agent/mod.rs"):
        body = agent.fn_body("apply", impl[0])
        m = re.compile(r"\bmatch\s+kind\.as_str\(\)\s*\{").search(agent.skel, body[0], body[1])
        for p, a, _, _ in agent.arms(m.end() - 1):
            for s in agent.strings_in(p, a):
                x.add(f"journal:{s[2]}", agent.where(s[0]))
    # Writers: a typed entry handed to `append`/`record`, pushed to the checkpoint `entries`, kept in `let entry`, or
    # built by a function named `entry` (todo, plan, goal, usage, spent).
    for path in x.repo.rust_sources():
        rf = x.repo.rust(path)
        for m in re.finditer(r'json!\(\{\s*"type":\s*"(\w+)"', rf.code):
            before = rf.code[max(0, m.start() - 40) : m.start()]
            enclosing = [f.group(1) for f in re.finditer(r"\bfn\s+(\w+)", rf.skel[: m.start()])]
            if re.search(r"(?:\.append\(&|\.record\(|entries\.push\(|let entry = )(?:serde_json::)?$", before) or (enclosing and enclosing[-1] == "entry"):
                x.add(f"journal:{m.group(1)}", rf.where(m.start(1)))


def index_paths(code: str, var: str) -> list[tuple[str, int]]:
    """`var["a"]["b"]` and `var.get("a")` in `code` as ("a.b", offset)."""
    out = []
    for m in re.finditer(r"(?<![\w.])" + re.escape(var) + r'((?:\["\w+"\])+|\.get\("\w+"\))', code):
        out.append((".".join(re.findall(r'"(\w+)"', m.group(1))), m.start()))
    return out


def json_literals(rf: RustFile, start: int, end: int) -> list[tuple[int, list[tuple[str, int]]]]:
    """Each `json!({...})` object literal between start and end: (offset, its key paths)."""
    out = []
    for m in re.finditer(r"json!\(\s*\{", rf.skel[start:end]):
        brace = start + m.end() - 1
        out.append((start + m.start(), json_paths(rf, brace)))
    return out


def fn_spans(rf: RustFile, names: list[str]) -> list[tuple[int, int]]:
    return [span for span in (rf.fn_body(name) for name in names) if span]


def extract_wire(x: Extract) -> None:
    """The session socket: a terminal (`agent attach`, `agent connect`) and the server exchange JSON lines; a window
    (ADE) negotiates `events` and, newer, `session_controls` on the same socket (ADR 0006)."""
    wire = x.repo.rust("cli/src/tui/wire.rs")
    server = x.repo.rust("cli/src/tui/server.rs")
    client = x.repo.rust("cli/src/tui/client.rs")
    stream = x.repo.rust("cli/src/tui/stream.rs")
    # The hello: what a terminal sends, what the server reads from any client's hello.
    hello = x.need(wire.fn_body("hello"), "wire::hello")
    if hello:
        for at, paths in json_literals(wire, *hello):
            for path, offset in paths:
                x.add(f"wire:hello.{path}", wire.where(offset))
    for span in fn_spans(server, ["serve_client", "accepted"]):
        for path, offset in index_paths(server.code[span[0] : span[1]], "hello"):
            x.add(f"wire:hello.{path}", server.where(span[0] + offset))
        for m in re.finditer(r"offers\(&?hello,\s*wire::(\w+)\)", server.code[span[0] : span[1]]):
            x.add("wire:hello.capabilities", server.where(span[0] + m.start()))
    for m in re.finditer(r'pub const (\w+): &str = "([\w-]+)"', wire.code):
        x.add(f"window:capability.{m.group(2)}", wire.where(m.start(2)))
    # Input events a terminal forwards.
    encode = x.need(wire.fn_body("encode"), "wire::encode")
    if encode:
        for m in re.finditer(r'"type":\s*"(\w+)"', wire.code[encode[0] : encode[1]]):
            x.add(f"wire:input.{m.group(1)}", wire.where(encode[0] + m.start(1)))
    # Lines a terminal sends after the hello, and the server's replies to a terminal.
    from_terminal = x.need(server.fn_body("from_terminal"), "server::from_terminal")
    if from_terminal:
        for path, offset in index_paths(server.code[from_terminal[0] : from_terminal[1]], "message"):
            x.add(f"wire:{path}", server.where(from_terminal[0] + offset))
    serve_client = server.fn_body("serve_client")
    for span in fn_spans(server, ["serve_client", "write_lines"]):
        for at, paths in json_literals(server, *span):
            kind = "window" if any(path == "capabilities" for path, _ in paths) else "wire"
            for path, offset in paths:
                x.add(f"{kind}:{'hello-reply.' if kind == 'window' else ''}{path}", server.where(offset))
    # What the terminal reads from the server: frames, endings and requests, and its answers.
    for span in fn_spans(client, ["show", "serve_request", "attach", "forget_environment", "input_message"]):
        code = client.code[span[0] : span[1]]
        for var, prefix in (("message", ""), ("request", ""), ("goto", "goto.")):
            for path, offset in index_paths(code, var):
                x.add(f"wire:{prefix}{path}", client.where(span[0] + offset))
        for at, paths in json_literals(client, *span):
            for path, offset in paths:
                x.add(f"wire:{path}", client.where(offset))
    # The window side: lines a window sends.
    from_window = x.need(server.fn_body("from_window"), "server::from_window")
    if from_window:
        code = server.code[from_window[0] : from_window[1]]
        for var, prefix in (("message", ""), ("answer", "answer."), ("control", "control.")):
            for path, offset in index_paths(code, var):
                x.add(f"window:{prefix}{path}", server.where(from_window[0] + offset))
    # Session controls (when the window negotiated session_controls).
    # Pending questions own their uploads and controls until the answer wins.
    for path in ["cli/src/tui/controls.rs", *x.repo.rust_sources("cli/src/tui/controls"), *x.repo.rust_sources("cli/src/tui/ask")]:
        if not x.repo.exists(path):
            continue
        rf = x.repo.rust(path)
        for name, offset in index_paths(rf.code, "control"):
            if name != "method":
                x.add(f"window:control.{name}", rf.where(offset))
        if path.startswith("cli/src/tui/ask/"):
            for name, offset in index_paths(rf.code, "attachment"):
                x.add(f"window:control.attachments.{name}", rf.where(offset))
        for m in re.finditer(r'match\s+control\["method"\]\.as_str\(\)\s*\{', rf.code):
            for p, a, _, _ in rf.arms(m.end() - 1):
                for s in rf.strings_in(p, a):
                    x.add(f"window:control.method={s[2]}", rf.where(s[0]))
        for m in re.finditer(r'"sessionUpdate":\s*"(\w+)"', rf.code):
            x.add(f"window:update.{m.group(1)}", rf.where(m.start(1)))
        # A session_controls snapshot can extend ACP, e.g. with the list of commands
        # that must wait for the current turn. Keep tracking nested additions as well.
        for at, fields in json_literals(rf, 0, len(rf.code)):
            if any(field == "sessionUpdate" for field, _ in fields):
                for field, offset in fields:
                    if field != "sessionUpdate":
                        x.add(f"window:update.{field}", rf.where(offset))
            # The live plugin snapshot is assembled from display rows, styled
            # fragments and account labels before Stream adds the envelope.
            if path == "cli/src/tui/controls/status.rs":
                target = re.search(r"(\w+)\s*\.\s*push\(\s*$", rf.skel[max(0, at - 60) : at])
                if target:
                    prefix = "" if target[1] == "rows" else f"{target[1]}."
                    for field, offset in fields:
                        x.add(f"window:plugin_status.{prefix}{field}", rf.where(offset))
        for m in re.finditer(r'select_option\(\s*"(\w+)"', rf.code):
            x.add(f"window:option.{m.group(1)}", rf.where(m.start(1)))
        parse = re.search(r"\bimpl\s+Limit\b", rf.skel)
        if parse:
            body = rf.fn_body("parse", parse.start())
            for s in rf.strings_in(*body):
                x.add(f"window:hello.max_mode={s[2]}", rf.where(s[0]))
    # The event stream to a window. `update` carries ACP session/update payloads and `params` ACP request params,
    # whose fields the ACP rows cover.
    responding = stream.fn_body("respond")
    # Fields set on a record after it is built: `start["attachments"] = …` on the turn start, `update["cost"] = …` on
    # an ACP update the window gets with more than ACP has, `value["seq"] = …` on every record.
    roots = {"start": "turn=start.", "update": "update.", "value": "", "form": ""}
    for m in re.finditer(r'(?<![\w.])(\w+)((?:\["\w+"\])+)\s*=(?!=)', stream.code):
        path = roots.get(m.group(1), f"{m.group(1)}.") + ".".join(re.findall(r'"(\w+)"', m.group(2)))
        x.add(f"window:{path}", stream.where(m.start()))
        rhs = re.match(r"\s*json!\(\s*\{", stream.skel[m.end() :])
        if rhs:
            for inner, offset in json_paths(stream, m.end() + rhs.end() - 1):
                x.add(f"window:{path}.{inner}", stream.where(offset))
    for at, paths in json_literals(stream, 0, len(stream.code)):
        if re.search(r"let\s+params\s*=\s*$|\]\s*=\s*$", stream.code[max(0, at - 40) : at]):
            continue
        inside_respond = responding and responding[0] <= at < responding[1]
        for path, offset in paths:
            if path.startswith("update."):
                continue
            if inside_respond and path != "control":
                path = f"control.{path}"
            x.add(f"window:{path}", stream.where(offset))
    for m in re.finditer(r'"sessionUpdate":\s*"(\w+)"', stream.code):
        x.add(f"window:update.{m.group(1)}", stream.where(m.start(1)))
    for m in re.finditer(r'"method":\s*"([\w/]+)"', stream.code):
        x.add(f"window:request.method={m.group(1)}", stream.where(m.start(1)))
    for m in re.finditer(r'"turn":\s*"(\w+)"', stream.code):
        x.add(f"window:turn={m.group(1)}", stream.where(m.start(1)))


def extract_tailnet(x: Extract) -> None:
    rf = x.repo.rust("cli/src/tailnet.rs")
    body = x.need(rf.fn_body("answer"), "fn answer w tailnet.rs")
    if body:
        kind = None
        for m in re.finditer(r'\bif\s+(?:let\s+Some\(\w+\)\s*=\s*)?request\["(\w+)"\]', rf.code[body[0] : body[1]]):
            at = body[0] + m.start()
            depth = rf.skel[body[0] : at].count("{") - rf.skel[body[0] : at].count("}")
            if m.group(1) in ("protocol", "version"):
                continue
            if depth == 1:
                kind = m.group(1)
                x.add(f"tailnet:{kind}", rf.where(at))
            elif kind:
                x.add(f"tailnet:{kind}.{m.group(1)}", rf.where(at))


def extract_acp(x: Extract) -> None:
    # The window and ACP share the usage payload. Follow the actual helper called
    # by the stream, including optional fields appended after construction.
    stream = x.repo.rust("cli/src/tui/stream.rs")
    streamed_helpers = set(re.findall(r"\bacp::(\w+)\s*\(", stream.skel))
    for path in ("cli/src/acp.rs", "cli/src/acp/router.rs"):
        rf = x.repo.rust(path)
        for s in rf.strings:
            if re.fullmatch(r"(?:\$|[a-z_]+)/[a-z_]+", s[2]) or s[2] in ("initialize", "authenticate"):
                x.add(f"acp:{s[2]}", rf.where(s[0]))
        for m in re.finditer(r'"sessionUpdate":\s*"(\w+)"', rf.code):
            x.add(f"acp-update:{m.group(1)}", rf.where(m.start(1)))
        for m in re.finditer(r'\btext\(\s*"(\w+_chunk)"', rf.code):
            x.add(f"acp-update:{m.group(1)}", rf.where(m.start(1)))
        # The fields of each update: its literal, a closure that builds one per kind (`text("agent_message_chunk", …)`),
        # and fields set on it afterwards (`update["cost"] = json!({…})`).
        for at, paths in json_literals(rf, 0, len(rf.code)):
            if not any(path == "sessionUpdate" for path, _ in paths):
                continue
            end = rf.match_brace(rf.skel.index("{", at))
            kind = re.search(r'"sessionUpdate":\s*"(\w+)"', rf.code[at:end])
            kinds = [kind.group(1)] if kind else []
            closure = re.search(r"\blet\s+(\w+)\s*=\s*\|[^|]*\|\s*$", rf.code[max(0, at - 120) : at])
            if not kinds and closure:
                fn = enclosing_fn(rf, at)
                scope = rf.code[fn[2] : fn[3]] if fn else rf.code
                kinds = re.findall(r"\b" + re.escape(closure.group(1)) + r'\(\s*"(\w+)"', scope)
            if not x.need(kinds, f"rodzaj aktualizacji ACP w {rf.where(at)}"):
                continue
            fields = [(path, offset) for path, offset in paths if path != "sessionUpdate"]
            bound = re.search(r"\blet\s+(?:mut\s+)?(\w+)\s*=\s*$", rf.code[max(0, at - 60) : at])
            if bound:
                fn = enclosing_fn(rf, at)
                stop = fn[3] if fn else len(rf.code)
                rebound = re.compile(r"\blet\s+(?:mut\s+)?" + re.escape(bound.group(1)) + r"\b").search(rf.code, end, stop)
                stop = rebound.start() if rebound else stop
                for m in re.finditer(r"(?<![\w.])" + re.escape(bound.group(1)) + r'\["(\w+)"\]\s*=(?!=)', rf.code[end:stop]):
                    fields.append((m.group(1), end + m.start(1)))
                    rhs = re.match(r"\s*json!\(\s*\{", rf.skel[end + m.end() :])
                    if rhs:
                        fields += [(f"{m.group(1)}.{inner}", offset) for inner, offset in json_paths(rf, end + m.end() + rhs.end() - 1)]
            for kind in kinds:
                for path, offset in fields:
                    x.add(f"acp-update:{kind}.{path}", rf.where(offset))
                    if kind == "usage_update" and kind in streamed_helpers:
                        x.add(f"window:update.{path}", rf.where(offset))
    rf = x.repo.rust("cli/src/acp.rs")
    body = x.need(rf.fn_body("config_options"), "config_options w acp.rs")
    if body:
        for m in re.finditer(r'"id":\s*"(\w+)"', rf.code[body[0] : body[1]]):
            x.add(f"acp-config:{m.group(1)}", rf.where(body[0] + m.start(1)))
    plan = re.search(r'const PLAN_MODE: &str = "(\w+)"', rf.code)
    if x.need(plan, "PLAN_MODE w acp.rs"):
        x.add(f"acp-config:mode={plan.group(1)}", rf.where(plan.start(1)))
    for label in mode_labels(x.repo):
        x.add(f"acp-config:mode={label.replace(' ', '-')}", "cli/src/agent/permissions.rs")
    body = x.need(rf.fn_body("initialize_result"), "initialize_result w acp.rs")
    if body:
        for at, paths in json_literals(rf, *body):
            if any(path == "protocolVersion" for path, _ in paths):
                for path, offset in paths:
                    x.add(f"acp-cap:{path}", rf.where(offset))
            else:
                ident = re.search(r'"id":\s*"(\w+)"', rf.code[at : rf.match_brace(rf.skel.index("{", at))])
                if ident:
                    x.add(f"acp-cap:authMethods={ident.group(1)}", rf.where(at))
        for path, offset in index_paths(rf.code[body[0] : body[1]], "client"):
            x.add(f"acp-cap:client.{path}", rf.where(body[0] + offset))


def extract_plugins(x: Extract) -> None:
    rf = x.repo.rust("cli/src/plugins.rs")
    body = x.need(rf.fn_body("parse_manifest"), "parse_manifest w plugins.rs")
    if body:
        code = rf.code[body[0] : body[1]]
        for m in re.finditer(r'(?:json\[|text\()"(\w+)"', code):
            x.add(f"plugin-manifest:{m.group(1)}", rf.where(body[0] + m.start(1)))
        for loop in re.finditer(r'for\s+entry\s+in\s+json\["(\w+)"\]', code):
            open_index = rf.skel.index("{", body[0] + loop.end())
            for m in re.finditer(r'entry\["(\w+)"\]', rf.code[open_index : rf.match_brace(open_index)]):
                x.add(f"plugin-manifest:{loop.group(1)}[].{m.group(1)}", rf.where(open_index + m.start(1)))
        settings = re.search(r'let settings[^;]*;\s*if\s+settings[^{]*', code)
        if settings:
            for m in re.finditer(r'entry\["(\w+)"\]', settings.group(0)):
                x.add(f"plugin-manifest:settings[].{m.group(1)}", rf.where(body[0] + settings.start()))
    for m in re.finditer(r'\["(minAgent)"\]', rf.code):
        x.add(f"plugin-manifest:{m.group(1)}", rf.where(m.start(1)))
    for m in re.finditer(r'\b(?:request|request_until|message)\(\s*[^,()]+,\s*(?:None,\s*)?"(\w+)"', rf.code):
        x.add(f"plugin-rpc:{m.group(1)}", rf.where(m.start(1)))
    for m in re.finditer(r'"(ui\.\w+)"', rf.code):
        x.add(f"plugin-rpc:{m.group(1)}", rf.where(m.start(1)))
    body = x.need(rf.fn_body("input"), "Plugins::input")
    if body:
        for m in re.finditer(r'Some\("(\w+)"\)|result\["(accountBlockedUntil)"\]', rf.code[body[0] : body[1]]):
            x.add(f"plugin-input:{m.group(1) or m.group(2)}", rf.where(body[0] + m.start()))
    body = x.need(rf.fn_body("status_parts"), "status_parts w plugins.rs")
    if body:
        for m in re.finditer(r'\["(\w+)"\]', rf.code[body[0] : body[1]]):
            x.add(f"plugin-rpc:ui.setStatus.{m.group(1)}", rf.where(body[0] + m.start(1)))
    agent = x.repo.rust("cli/src/agent/mod.rs")
    body = x.need(agent.fn_body("plugin_context"), "Agent::plugin_context")
    if body:
        m = re.compile(r"json!\(\s*\{").search(agent.skel, body[0])
        for path, at in json_paths(agent, m.end() - 1):
            x.add(f"plugin-context:{path}", agent.where(at))
        if '"settings"' in rf.code:
            x.add("plugin-context:settings", rf.where(rf.code.index('"settings"')))
    for path in x.repo.rust_sources():
        r2 = x.repo.rust(path)
        for m in re.finditer(r'json!\(\{\s*"type":\s*"(\w+)"', r2.code):
            before = r2.code[max(0, m.start() - 30) : m.start()]
            after = r2.code[m.start() : m.start() + 400]
            sent = re.search(r"\.event(?:_to)?\((?:&\w+,\s*)?$", before) or (
                re.search(r"let\s+params\s*=\s*$", before) and re.search(r"\.event(?:_to)?\((?:&\w+,\s*)?params\)|PluginEvent\(.*?\bparams\)", after)
            )
            if not sent:
                continue
            x.add(f"plugin-event:{m.group(1)}", r2.where(m.start(1)))
            for key, offset in json_paths(r2, r2.skel.index("{", m.start())):
                if key not in ("type", "context") and "." not in key:
                    x.add(f"plugin-event:{m.group(1)}.{key}", r2.where(offset))
    for manifest in sorted(glob.glob(str(x.repo.root / "plugins" / "*" / "plugin.json"))):
        rel = Path(manifest).relative_to(x.repo.root).as_posix()
        name = Path(manifest).parent.name
        data = json.loads(Path(manifest).read_text(encoding="utf-8"))
        x.add(f"plugin-bundled:{name}", rel)
        for entry in data.get("commands", []):
            x.add(f"plugin-bundled:{name}/{entry['name']}", rel)
        for entry in data.get("tools", []):
            x.add(f"plugin-bundled:{name}__{entry['name']}", rel)
        for entry in data.get("providers", []):
            x.add(f"plugin-bundled:{name}:provider:{entry['type']}", rel)
        for entry in data.get("settings", []):
            x.add(f"plugin-bundled:{name}:setting:{entry['key']}", rel)


def extract_hook_events(x: Extract) -> None:
    rf = x.repo.rust("cli/src/hook.rs")
    body = x.need(rf.fn_body("state"), "fn state w hook.rs")
    if body:
        m = re.compile(r"match\s+name\.as_str\(\)\s*\{").search(rf.skel, body[0], body[1])
        for p, a, _, _ in rf.arms(m.end() - 1):
            for s in rf.strings_in(p, a):
                x.add(f"cli:hook {s[2]}", rf.where(s[0]))


def extract_providers(x: Extract) -> None:
    models = x.repo.rust("cli/src/api/models.rs")
    body = x.need(models.item_body(r"\bconst\s+PROVIDERS\b[^=]*="), "PROVIDERS w api/models.rs")
    if body:
        for s in models.strings_in(*body):
            x.add(f"provider:{s[2]}", models.where(s[0]))
        if "POOL" in models.code[body[0] : body[1]]:
            pool = re.search(r'pub const POOL: &str = "([\w-]+)"', x.repo.rust("cli/src/api/accounts.rs").code)
            if x.need(pool, "accounts::POOL"):
                x.add(f"provider:{pool.group(1)}", "cli/src/api/accounts.rs")
    for path in x.repo.rust_sources("cli/src/api"):
        rf = x.repo.rust(path)
        for m in re.finditer(r'pub const PROVIDER: &str = "([\w-]+)"', rf.code):
            x.add(f"provider:{m.group(1)}", rf.where(m.start(1)))
    body = x.need(models.item_body(r"\bconst\s+PRESETS\b[^=]*="), "PRESETS w api/models.rs")
    if body:
        for m in re.finditer(r'Preset\s*\{\s*name:\s*"([\w.-]+)"', models.code[body[0] : body[1]]):
            x.add(f"preset:{m.group(1)}", models.where(body[0] + m.start(1)))
    login = x.repo.rust("cli/src/tui/login.rs")
    body = x.need(login.fn_body("label"), "Method::label w tui/login.rs")
    if body:
        for m in re.finditer(r"Method::(\w+)\s*=>", login.code[body[0] : body[1]]):
            x.add(f"login:{m.group(1)}", login.where(body[0] + m.start(1)))
    kinds = login.item_body(r"\bconst\s+KINDS\b[^=]*=")
    if x.need(kinds, "KINDS w tui/login.rs"):
        for s in login.strings_in(*kinds):
            x.add(f"login:{s[2]}", login.where(s[0]))
    settings = x.repo.rust("cli/src/settings.rs")
    body = x.need(settings.fn_body("default_lsp_servers"), "default_lsp_servers w settings.rs")
    if body:
        for m in re.finditer(r'\(\s*"([\w+-]+)",\s*"', settings.code[body[0] : body[1]]):
            x.add(f"lsp:{m.group(1)}", settings.where(body[0] + m.start(1)))


def extract_ui_and_harness(x: Extract) -> None:
    rf = x.repo.rust("cli/src/tui/ui_block.rs")
    for m in re.finditer(r'node\.get\("(\w+)"\)', rf.code):
        x.add(f"uiblock:{m.group(1)}", rf.where(m.start(1)))
    m = re.search(r'node\.get\("form"\)[^{]*\{', rf.code)
    if x.need(m, "formy wykresów w ui_block.rs"):
        for p, a, _, _ in rf.arms(m.end() - 1):
            for s in rf.strings_in(p, a):
                x.add(f"uiblock:chart={s[2]}", rf.where(s[0]))
    for path, prefix in (("cli/src/agent/workflow-harness.js", "workflow"), ("cli/src/agent/code-harness.js", "code")):
        text = x.repo.read(path)
        for m in re.finditer(r"globalThis\.([\w$]+)\s*=", text):
            name = m.group(1)
            if not name.startswith("__") and name != "console":
                x.add(f"harness:{prefix}.{name}", f"{path}:{text.count(chr(10), 0, m.start()) + 1}")
        for m in re.finditer(r"for \(const level of \[([^\]]*)\]\) console\[level\]", text):
            for level in re.findall(r'"(\w+)"', m.group(1)):
                x.add(f"harness:{prefix}.console.{level}", f"{path}:{text.count(chr(10), 0, m.start()) + 1}")
        for m in re.finditer(r'__nondeterministic\("([\w.]+)\(\)"\)', text):
            x.add(f"harness:{prefix}.{m.group(1)}=disabled", f"{path}:{text.count(chr(10), 0, m.start()) + 1}")
    workflow = x.repo.rust("cli/src/agent/workflow.rs")
    body = x.need(workflow.fn_body("parse_meta"), "parse_meta w agent/workflow.rs")
    if body:
        for m in re.finditer(r'(?:field\(|meta\[)"(\w+)"', workflow.code[body[0] : body[1]]):
            x.add(f"harness:workflow.meta.{m.group(1)}", workflow.where(body[0] + m.start(1)))


ENV_NAME = r"[A-Z0-9]+(?:_[A-Z0-9]+)+|[A-Z]{2,}"

# `env::var(<identifier>)` sites whose names come from data, not from the code. The check fails on any other site it
# cannot resolve, and on an entry here that no longer matches a site.
ENV_DYNAMIC = {
    ("cli/src/mcp/oauth.rs", "key"): "nazwa MCP_* wskazana przez oauth.clientSecret w konfiguracji użytkownika",
    ("cli/src/tools/shell_snapshot.rs", "key"): "zmienne z migawki powłoki użytkownika, nazwy dowolne",
    ("cli/src/mcp/config.rs", "key"): "`${NAZWA}` i `${NAZWA:-domyślna}` w konfiguracji serwera MCP, nazwy z pliku użytkownika",
    ("cli/src/mcp/gateway.rs", "key"): "te same odwołania `${NAZWA}` w nagłówkach serwera MCP",
}


def enclosing_fn(rf: RustFile, pos: int) -> tuple[str, str, int, int] | None:
    """(name, parameter list, body start, body end) of the innermost `fn` whose body holds `pos`."""
    best = None
    for m in re.finditer(r"\bfn\s+(\w+)\s*(?:<[^>{]*>)?\(", rf.skel):
        if m.start() > pos:
            break
        close = rf.match_brace(m.end() - 1)
        body = rf.fn_body(m.group(1), m.start())
        if body and body[0] < pos < body[1] and (best is None or body[0] > best[2]):
            best = (m.group(1), rf.code[m.end():close], body[0], body[1])
    return best


def _param_names(params: str) -> list[str]:
    out = []
    for part in params.split(","):
        name = part.split(":", 1)[0].replace("&", " ").replace("mut ", " ").strip()
        if name:
            out.append(name)
    return out


def extract_env(x: Extract) -> None:
    """Environment variables the CLI reads (not the ones it sets for its children): `env::var`/`var_os` with a
    literal or a `const` name; names a reader closure (`let base = |var: &str| env::var(var)`) is called with; names a
    `Fn(&str) -> Option<String>` parameter is called with when a closure over `env::var` is passed in; arrays and
    const arrays iterated into `env::var`; `<param>: "X"` fields of a `fn` that reads its `<param>` (provider keys);
    every `AGENT_*` literal; and the terminal variables the client forwards."""
    files = [x.repo.rust(path) for path in x.repo.rust_sources()]
    consts: dict[str, str] = {}
    arrays: dict[str, list[str]] = {}
    for rf in files:
        for m in re.finditer(r'\bconst\s+([A-Z][A-Z0-9_]*)\s*:\s*&(?:\'static\s+)?str\s*=\s*"([^"\\]*)"', rf.code):
            consts[m.group(1)] = m.group(2)
        for m in re.finditer(r"\bconst\s+([A-Z][A-Z0-9_]*)\s*:\s*(?:&\s*)?\[\s*&(?:'static\s+)?str\b", rf.code):
            arrays[m.group(1)] = rf.const_strings(m.group(1))
        for s in rf.strings:
            if re.fullmatch(r"AGENT_[A-Z0-9_]+", s[2]):
                x.add(f"env:{s[2]}", rf.where(s[0]))
    used_dynamic = set()

    def fn_param_calls(name: str) -> list[tuple[RustFile, str, int]]:
        """Literal names the `Fn(&str) -> Option<String>` parameter of `fn name` is called with."""
        out = []
        for rf in files:
            for m in re.finditer(r"\bfn\s+" + re.escape(name) + r"\s*(?:<[^>{]*>)?\(", rf.skel):
                close = rf.match_brace(m.end() - 1)
                body = rf.fn_body(name, m.start())
                if not body:
                    continue
                for p in re.finditer(r"(\w+)\s*:\s*(?:impl|&\s*dyn)\s+Fn\(\s*&str\s*\)\s*->\s*Option<String>", rf.code[m.end():close]):
                    for c in re.finditer(r"\b" + re.escape(p.group(1)) + r'\(\s*"(' + ENV_NAME + r')"\s*\)', rf.code[body[0]:body[1]]):
                        out.append((rf, c.group(1), body[0] + c.start(1)))
        return out

    for rf in files:
        for m in re.finditer(r'env::var(?:_os)?\(\s*"(' + ENV_NAME + r')"\s*\)', rf.code):
            x.add(f"env:{m.group(1)}", rf.where(m.start(1)))
        for m in re.finditer(r"env::var(?:_os)?\(\s*(?:\w+::)*([A-Z][A-Z0-9_]*)\s*\)", rf.code):
            if m.group(1) in consts:
                x.add(f"env:{consts[m.group(1)]}", rf.where(m.start(1)))
            else:
                x.repo.fail(f"ekstrakcja: {rf.where(m.start())}: nie znam wartości stałej {m.group(1)} w env::var")
        for m in re.finditer(r"env::var(?:_os)?\(\s*&?([a-z_][a-z0-9_]*)\s*\)", rf.code):
            ident, pos, found = m.group(1), m.start(), []
            closure = None
            for c in re.finditer(r"\|([^|]*)\|", rf.code[max(0, pos - 600):pos]):
                if ident in _param_names(c.group(1)):
                    closure = max(0, pos - 600) + c.start()
            stmt = max(rf.code.rfind(ch, 0, closure if closure is not None else pos) for ch in ";{}")
            if closure is not None:
                named = re.search(r"\blet\s+(\w+)\s*=\s*$", rf.code[stmt + 1:closure])
                if named:
                    for c in re.finditer(r"\b" + re.escape(named.group(1)) + r'\(\s*"(' + ENV_NAME + r')"', rf.code):
                        found.append((rf, c.group(1), c.start(1)))
                    for c in re.finditer(r"\b(\w+)\(\s*" + re.escape(named.group(1)) + r"\s*\)", rf.skel[closure:]):
                        found.extend(fn_param_calls(c.group(1)))
                else:
                    head = rf.code[stmt + 1:closure]
                    for c in re.finditer(r'"(' + ENV_NAME + r')"', head):
                        found.append((rf, c.group(1), stmt + 1 + c.start(1)))
                    for c in re.finditer(r"\b([A-Z][A-Z0-9_]*)\s*\.\s*(?:iter|into_iter)\(", head):
                        for value in arrays.get(c.group(1), []):
                            found.append((rf, value, stmt + 1 + c.start(1)))
                    callee = re.search(r"(\w+)\s*\([^()]*$", head)
                    if not found and callee:
                        found = fn_param_calls(callee.group(1))
            else:
                # Follow literal lists only inside the loop that binds this variable.
                for loop in re.finditer(r"\bfor\s+" + re.escape(ident) + r"\s+in\s+\[([^\]]*)\]\s*\{", rf.skel[:pos]):
                    if rf.match_brace(loop.end() - 1) > pos:
                        for at, _, value in rf.strings_in(*loop.span(1)):
                            if re.fullmatch(ENV_NAME, value):
                                found.append((rf, value, at))
                fn = enclosing_fn(rf, pos)
                if fn and ident in _param_names(fn[1]):
                    if _param_names(fn[1])[0] == ident:
                        for c in re.finditer(r"\b" + re.escape(fn[0]) + r'\(\s*"(' + ENV_NAME + r')"', rf.code):
                            found.append((rf, c.group(1), c.start(1)))
                    for other in files:
                        for c in re.finditer(r"\b" + re.escape(ident) + r'\s*:\s*"(' + ENV_NAME + r')"', other.code):
                            found.append((other, c.group(1), c.start(1)))
            if found:
                for where_rf, name, offset in found:
                    x.add(f"env:{name}", where_rf.where(offset))
            elif (rf.path, ident) in ENV_DYNAMIC:
                used_dynamic.add((rf.path, ident))
            else:
                x.repo.fail(f"ekstrakcja: {rf.where(pos)}: nie wiem, jakie zmienne czyta env::var({ident}); dopisz regułę w extract_env albo wpis ENV_DYNAMIC z powodem")
    for site in sorted(set(ENV_DYNAMIC) - used_dynamic):
        x.repo.fail(f"ENV_DYNAMIC w ade/scripts/parity.py wymienia {site[0]}: env::var({site[1]}), którego już nie ma")
    notify = x.repo.rust("cli/src/tui/notify.rs")
    body = x.need(notify.item_body(r"\bconst\s+TERMINAL_VARS\b[^=]*="), "TERMINAL_VARS w tui/notify.rs")
    if body:
        for s in notify.strings_in(*body):
            x.add(f"env:{s[2]}", notify.where(s[0]))


def slug(text: str) -> str:
    text = re.sub(r"[`*_]", "", text.strip().lower())
    text = re.sub(r"[^\w\s-]", "", text, flags=re.UNICODE)
    return re.sub(r"\s+", "-", text).strip("-")


def doc_paths(repo: Repo) -> list[str]:
    out = []
    for pattern in DOC_FILES:
        for path in sorted(glob.glob(str(repo.root / pattern))):
            out.append(Path(path).relative_to(repo.root).as_posix())
    return out


# Documentation sections that describe no behaviour of the CLI, with the reason; the check fails when one disappears.
DOC_SKIP = {
    "doc:README.md#contributing": "zasady współpracy przy repozytorium, bez zachowania programu",
    "doc:README.md#license": "licencja, bez zachowania programu",
    "doc:README.md#compared-with-claude-code-jcode-and-pi": "porównanie z innymi agentami, bez zachowania programu",
    "doc:README.md#documentation": "spis odnośników do dokumentacji, bez zachowania programu",
}


def extract_docs(x: Extract) -> None:
    for rel in doc_paths(x.repo):
        fence = False
        for number, line in enumerate(x.repo.read(rel).splitlines(), 1):
            if line.lstrip().startswith("```"):
                fence = not fence
                continue
            if fence:
                continue
            m = re.match(r"^(#{2,3})\s+(.*)$", line)
            if m:
                x.add(f"doc:{rel}#{slug(m.group(2))}", f"{rel}:{number}")
                continue
            m = re.match(r"^\s*-\s+\*\*(.+?)\*\*", line)
            if m:
                x.add(f"doc:{rel}@{slug(m.group(1).rstrip('.:'))}", f"{rel}:{number}")
    for key in DOC_SKIP:
        if key not in x.surfaces:
            x.repo.fail(f"DOC_SKIP w ade/scripts/parity.py wymienia {key}, którego nie ma już w dokumentacji")


def extract(root: Path) -> tuple[dict[str, Surface], list[str]]:
    repo = Repo(root)
    x = Extract(repo)
    builtin = extract_commands(x)
    extract_aliases_and_dynamic(x, builtin)
    extract_command_args(x)
    extract_completion(x)
    extract_flags(x)
    extract_cli(x)
    extract_hook_events(x)
    extract_tools(x)
    extract_settings(x)
    extract_enums(x)
    extract_hotkeys(x)
    extract_keys(x)
    extract_panel_keys(x)
    extract_mouse(x)
    extract_run_modes(x)
    extract_journal(x)
    extract_wire(x)
    extract_tailnet(x)
    extract_acp(x)
    extract_plugins(x)
    extract_providers(x)
    extract_ui_and_harness(x)
    extract_env(x)
    extract_docs(x)
    check_usage(x, set(x.surfaces))
    for key in x.surfaces:
        kind = key.split(":", 1)[0]
        if kind not in KINDS:
            repo.fail(f"ekstrakcja: rodzaj {kind} bez opisu w KINDS")
        if "|" in key or "`" in key:
            repo.fail(f"ekstrakcja: klucz {key} zawiera znak, którego tabela Markdown nie przeniesie")
    return x.surfaces, repo.errors


# ----------------------------------------------------------------------------------------------------------------
# The table


@dataclass
class Row:
    line: int
    id: str
    source: str
    action: str
    place: str
    state: str
    evidence: str
    keys: list[str] = field(default_factory=list)
    section: str = ""
    t3: list[str] = field(default_factory=list)
    aliases: list[str] = field(default_factory=list)


def split_cells(line: str) -> list[str]:
    cells, current, i = [], [], 0
    body = line.strip()
    if body.startswith("|"):
        body = body[1:]
    if body.endswith("|") and not body.endswith("\\|"):
        body = body[:-1]
    while i < len(body):
        if body[i] == "\\" and i + 1 < len(body) and body[i + 1] == "|":
            current.append("|")
            i += 2
            continue
        if body[i] == "|":
            cells.append("".join(current).strip())
            current = []
        else:
            current.append(body[i])
        i += 1
    cells.append("".join(current).strip())
    return cells


def expand(token: str) -> list[str]:
    m = re.search(r"\{([^{}]*)\}", token)
    if not m:
        return [token]
    out = []
    for choice in m.group(1).split(","):
        out.extend(expand(token[: m.start()] + choice + token[m.end() :]))
    return out


def backticked(text: str) -> list[str]:
    return re.findall(r"`([^`]+)`", text)


def segments(source: str) -> list[tuple[str, str]]:
    """The Źródło cell split on `;` outside backticks, each with its namespace: t3, alias or agent."""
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
    out = []
    for part in (p.strip() for p in parts):
        if part:
            ns = "t3" if part.startswith("T3 Code") else "alias" if part.startswith("alias:") else "agent"
            out.append((ns, part))
    return out


def parse_table(text: str, errors: list[str]) -> list[Row]:
    rows = []
    lines = text.splitlines()
    i = 0
    found = False
    section = ""
    while i < len(lines):
        line = lines[i]
        if line.startswith("## "):
            section = line[3:].strip()
        if line.startswith("|") and split_cells(line)[:1] == ["ID"]:
            if split_cells(line) != HEADER:
                errors.append(f"{TABLE}:{i + 1}: nagłówek tabeli inny niż {' | '.join(HEADER)}")
            found = True
            if i + 1 >= len(lines) or not re.match(r"^\|(\s*:?-+:?\s*\|)+\s*$", lines[i + 1]):
                errors.append(f"{TABLE}:{i + 2}: po nagłówku brak wiersza |---|")
            i += 2
            while i < len(lines) and lines[i].startswith("|"):
                cells = split_cells(lines[i])
                if len(cells) != len(HEADER):
                    errors.append(f"{TABLE}:{i + 1}: {len(cells)} kolumn zamiast {len(HEADER)}")
                else:
                    rows.append(Row(i + 1, *cells, section=section))
                i += 1
            continue
        # A row under another header (a typo in it, a missing |---|) would claim nothing and go unchecked.
        first = split_cells(line)[:1] if line.startswith("|") else []
        if first and ID_RE.match(first[0]):
            errors.append(f"{TABLE}:{i + 1}: wiersz {first[0]} poza tabelą z nagłówkiem {' | '.join(HEADER)}")
        i += 1
    if not found:
        errors.append(f"{TABLE}: brak tabeli z nagłówkiem {' | '.join(HEADER)}")
    return rows


def check_rows(rows: list[Row], surfaces: dict[str, Surface], root: Path, errors: list[str]) -> None:
    seen: dict[str, int] = {}
    for row in rows:
        at = f"{TABLE}:{row.line}"
        if not ID_RE.match(row.id):
            errors.append(f"{at}: ID {row.id!r} nie ma postaci OBSZAR-NN")
        if row.id in seen:
            errors.append(f"{at}: ID {row.id} powtarza wiersz z linii {seen[row.id]}")
        seen.setdefault(row.id, row.line)
        for name, value in (("Źródło", row.source), ("Czynność i oczekiwany wynik", row.action), ("Miejsce w Agencie", row.place)):
            if value.strip().lower() in PLACEHOLDERS:
                errors.append(f"{at}: {row.id} ma pustą kolumnę {name}")
        if row.state not in STATES:
            errors.append(f"{at}: {row.id} ma stan {row.state!r}; dozwolone: {', '.join(STATES)}")
        evidence = row.evidence.strip()
        placeholder = evidence.lower() in PLACEHOLDERS
        if row.state == "zweryfikowane":
            if placeholder:
                errors.append(f"{at}: {row.id} jest zweryfikowany bez dowodu")
            else:
                check_evidence(row, root, errors)
        elif row.state in (EXCLUDED, DECLINED, BLOCKED) and placeholder:
            errors.append(f"{at}: {row.id} w stanie {row.state!r} wymaga uzasadnienia w kolumnie Dowód")
        if row.state == DECLINED and not re.search(r"\bdecyzja właściciela z \d{4}-\d{2}-\d{2}\b", evidence, re.I):
            errors.append(f"{at}: {row.id} wyłączony bez daty decyzji w kolumnie Dowód („Decyzja właściciela z RRRR-MM-DD”)")
        if row.state == EXCLUDED and "connect" not in (row.action + row.evidence).lower():
            errors.append(f"{at}: {row.id} wyłączony bez wskazania zależności od T3 Connect")
        if row.state == EXCLUDED and not any("/" in tok or re.search(r"\.\w{1,5}(?::[\d,-]+)?$", tok) for tok in backticked(row.evidence)):
            errors.append(f"{at}: {row.id} wyłączony bez wskazania kodu T3 Connect w kolumnie Dowód (ścieżka w odwrotnych apostrofach)")
        if not row.source.startswith("CLI") and row.state != EXCLUDED and not EDGE_RE.search(row.action):
            errors.append(f"{at}: {row.id} nie opisuje przypadku brzegowego (`Brzegowe:`)")
        agent_tokens = []
        for ns, text in segments(row.source):
            if ns == "t3":
                row.t3.extend(backticked(text))
            elif ns == "alias":
                for token in backticked(text):
                    if ALIAS_RE.match(token):
                        row.aliases.append(token)
                    else:
                        errors.append(f"{at}: {row.id} ma alias `{token}`, który nie jest ID rejestru (`T3-001`, `ADE-001`) ani `plik.md:ID`")
            else:
                agent_tokens.extend(backticked(text))
        if row.state not in (VERIFIED, EXCLUDED):
            for token in backticked(row.evidence):
                if REPO_PATH_RE.match(token):
                    path = re.sub(r"(?::\d+(?:-\d+)?)$", "", token).split("#")[0]
                    if not (root / path).exists():
                        errors.append(f"{at}: {row.id} wskazuje w kolumnie Dowód nieistniejący plik `{token}`")
        for token in agent_tokens:
            kind = token.split(":", 1)[0]
            if ":" in token and "://" not in token and re.fullmatch(r"[a-z][a-z-]*", kind):
                if kind not in KINDS:
                    errors.append(f"{at}: {row.id} ma klucz nieznanego rodzaju `{token}`")
                    continue
                for key in expand(token):
                    row.keys.append(key)
                    if key not in surfaces:
                        errors.append(f"{at}: {row.id} wskazuje `{key}`, którego nie ma w kodzie ani dokumentacji (usunięte lub literówka)")
            elif REPO_PATH_RE.match(token):
                path = re.sub(r"(?::\d+(?:-\d+)?)$", "", token).split("#")[0]
                if not (root / path).exists() and not glob.glob(str(root / path)):
                    errors.append(f"{at}: {row.id} wskazuje nieistniejący plik `{token}`")
    for required in REQUIRED_IDS:
        if required not in seen:
            errors.append(f"{TABLE}: brak wymaganego wiersza {required}")
    for row in rows:
        if row.state == EXCLUDED:
            claims = [k for k in row.keys if k.split(":", 1)[0] in IN_SCOPE_KINDS or k in IN_SCOPE_KEYS]
            main = EDGE_RE.split(row.action)[0]
            if claims or IN_SCOPE_WORDS.search(main):
                what = ", ".join(f"`{k}`" for k in claims) or IN_SCOPE_WORDS.search(main).group(0)
                errors.append(f"{TABLE}:{row.line}: {row.id} wyklucza funkcję w zakresie planu (§2: {what}); wyłączyć można tylko gałąź T3 Connect")


def evidence_scope(text: str, anchor: str) -> str | None:
    """The whole file, or the section whose heading slugs to `anchor` (up to the next heading of its level or
    higher). None when no heading matches."""
    if not anchor:
        return text
    lines = text.splitlines()
    for i, line in enumerate(lines):
        m = re.match(r"^(#+)\s+(.*)$", line)
        if m and slug(m.group(2)) == anchor:
            level, body = len(m.group(1)), []
            for nxt in lines[i + 1 :]:
                h = re.match(r"^(#+)\s", nxt)
                if h and len(h.group(1)) <= level:
                    break
                body.append(nxt)
            return "\n".join(body)
    return None


def check_evidence(row: Row, root: Path, errors: list[str]) -> None:
    """A verified row links to a file in plans/ade-t3-evidence/ (backticked or as a Markdown link), or to one of its
    sections with `#anchor`; the file or section declares the row (`Wiersz: SES-01` or `Wiersze: SES-01, SES-02`)
    and gives `Data:`, `Rewizja:`, `Wynik:` and `Test:` or `Porównanie:` (§10: a test and its result, or a visual
    comparison). An ID that merely occurs in the text is not enough: other evidence files number their own checks
    (`SES-06` in questions.md is not this table's SES-06). Several rows may share one file. Other links (tests,
    screenshots, URLs) may add to it but cannot replace it."""
    at = f"{TABLE}:{row.line}"
    links = re.findall(r"\]\(([^)]+)\)", row.evidence) + backticked(row.evidence)
    own = False
    for link in links:
        if re.match(r"https?://", link):
            continue
        target, _, anchor = link.partition("#")
        if not target:
            continue
        path = (root / "plans" / target) if not target.startswith(("cli/", "ade/", "plans/", "docs/", "plugins/")) else (root / target)
        path = Path(os.path.normpath(path))
        if not path.exists():
            errors.append(f"{at}: {row.id}: dowód {link} nie istnieje")
            continue
        if EVIDENCE in path.as_posix() and path.suffix == ".md":
            scope = evidence_scope(path.read_text(encoding="utf-8"), anchor)
            if scope is None:
                errors.append(f"{at}: {row.id}: dowód {link} nie ma sekcji #{anchor}")
                continue
            declared = r"(?m)^\W*Wiersze?:[^\n]*(?<![\w-])" + re.escape(row.id) + r"(?![\w-])"
            missing = [what.format(id=row.id) for what, pattern in EVIDENCE_LINES if not re.search(pattern or declared, scope)]
            if missing:
                errors.append(f"{at}: {row.id}: dowód {link} nie zawiera linii {', '.join(missing)}")
            else:
                own = True
    if not own:
        errors.append(f"{at}: {row.id} jest zweryfikowany bez dowodu w {EVIDENCE}/ (plik albo sekcja z linią `Wiersz: {row.id}`, datą, rewizją, wynikiem i testem lub porównaniem)")


# ----------------------------------------------------------------------------------------------------------------
# Aliases, IDs of other evidence files, T3 Code sources, the per-section summary


def register_ids(root: Path) -> dict[str, set[str]]:
    out = {}
    for reg, rel in REGISTERS.items():
        path = root / rel
        if path.exists():
            out[reg] = set(re.findall(rf"(?m)^\| ({reg}-\d{{3}}) \|", path.read_text(encoding="utf-8")))
    return out


def doc_ids(path: Path) -> set[str]:
    """IDs an evidence file defines: the first cell of its table rows and list items `- ID.`."""
    text = path.read_text(encoding="utf-8")
    ids = set(re.findall(r"(?m)^\|\s*([A-Z][A-Z0-9]*(?:-[A-Z0-9]+)*-\d{2,})\s*\|", text))
    ids |= set(re.findall(r"(?m)^\s*-\s+([A-Z][A-Z0-9]*(?:-[A-Z0-9]+)*-\d{2,})\.", text))
    return ids


def check_aliases(rows: list[Row], root: Path, errors: list[str]) -> None:
    registers = register_ids(root)
    aliased: dict[str, int] = {}
    docs: dict[str, set[str]] = {}
    for row in rows:
        for alias in row.aliases:
            m = ALIAS_RE.match(alias)
            aliased.setdefault(alias, row.line)
            if m.group("reg"):
                if m.group("reg") in registers and alias not in registers[m.group("reg")]:
                    errors.append(f"{TABLE}:{row.line}: {row.id} ma alias `{alias}`, którego nie ma w {REGISTERS[m.group('reg')]}")
                elif m.group("reg") not in registers:
                    errors.append(f"{TABLE}:{row.line}: {row.id} ma alias `{alias}`, ale brak pliku {REGISTERS[m.group('reg')]}")
            else:
                doc = m.group("doc")
                path = root / EVIDENCE / doc
                if doc not in docs:
                    docs[doc] = doc_ids(path) if path.exists() else set()
                if m.group("id") not in docs[doc]:
                    errors.append(f"{TABLE}:{row.line}: {row.id} ma alias `{alias}`, ale {EVIDENCE}/{doc} nie definiuje {m.group('id')}")
    for reg, ids in registers.items():
        for rid in sorted(ids - set(aliased)):
            errors.append(f"{REGISTERS[reg]}: {rid} nie ma wiersza w {TABLE} (alias `{rid}` w kolumnie Źródło)")
    by_id = {row.id: row for row in rows}
    for doc in OWN_ID_DOCS:
        path = root / EVIDENCE / doc
        if not path.exists():
            continue
        cite = f"{EVIDENCE}/{doc}"
        for rid in sorted(doc_ids(path)):
            row = by_id.get(rid)
            if (row and cite in row.source) or f"{doc}:{rid}" in aliased:
                continue
            errors.append(f"{cite}: {rid} nie ma wiersza w {TABLE} (wiersz {rid} cytujący `{cite}` albo alias `{doc}:{rid}`)")
    for rid, doc in RESERVED_IDS.items():
        row = by_id.get(rid)
        if not row:
            errors.append(f"{TABLE}: brak zarezerwowanego wiersza {rid} ({EVIDENCE}/{doc})")
        elif f"{EVIDENCE}/{doc}" not in row.source:
            errors.append(f"{TABLE}:{row.line}: zarezerwowany wiersz {rid} nie cytuje `{EVIDENCE}/{doc}`")


T3_TEXT = {".ts", ".tsx", ".js", ".mjs", ".cjs", ".json", ".md", ".mdx", ".css", ".swift", ".kt", ".kts", ".rs", ".yml", ".yaml", ".toml", ".sh", ".html", ".plist", ".xml", ".java", ".m"}
T3_SKIP = {"node_modules", ".git", "dist", ".turbo", "build", "target", ".next", "coverage"}
# What in a T3 Code segment is a file of the checkout: a path under its top directories, a bare source file name, or a
# fragment ending in `/*` or a source file. Runtime paths (`~/.t3/...`, `userdata/themes/`, `settings.json`), routes
# (`/settings/beta`) and URLs are not files of the checkout and are not checked.
T3_DIR_RE = re.compile(r"^(?:apps|packages|docs|scripts|infra|\.github)/")
T3_FILE_RE = re.compile(r"^[\w.$@+-]+\.(?:tsx?|jsx?|mjs|cjs|mdx?|swift|kts?|rs|css|java|m)$")
T3_FRAG_RE = re.compile(r"^[\w.$@-]+(?:/[\w.$@-]+)*/(?:\*|[\w.$@-]+\.(?:tsx?|jsx?|mjs|mdx?|swift|kts?|rs|css))$")
T3_IDENT_RE = re.compile(r"^[A-Za-z_$][\w$]{2,}(?:\.[A-Za-z_$][\w$]*)*$")


def t3_path(token: str) -> bool:
    name = re.sub(r":[\d,-]+$", "", token)
    if re.search(r"[\s<>~]|://", name):
        return False
    return bool(T3_DIR_RE.match(name) or T3_FILE_RE.match(name) or T3_FRAG_RE.match(name))


class T3Tree:
    """A T3 Code checkout, read once: every file path (and each suffix of it at a `/`), every directory, and every
    identifier in its text files."""

    def __init__(self, root: Path):
        self.root = root
        self.files: list[str] = []
        self.suffixes: set[str] = set()
        self.idents: set[str] = set()
        for dirpath, dirnames, filenames in os.walk(root):
            dirnames[:] = [d for d in dirnames if d not in T3_SKIP]
            rel_dir = os.path.relpath(dirpath, root).replace(os.sep, "/")
            if rel_dir != ".":
                self._add(rel_dir)
            for name in filenames:
                rel = name if rel_dir == "." else f"{rel_dir}/{name}"
                self.files.append(rel)
                self._add(rel)
                if os.path.splitext(name)[1] in T3_TEXT:
                    try:
                        text = (root / rel).read_text(encoding="utf-8", errors="ignore")
                    except OSError:
                        continue
                    self.idents.update(re.findall(r"[A-Za-z_$][\w$]*", text))

    def _add(self, rel: str) -> None:
        parts = rel.split("/")
        for i in range(len(parts)):
            self.suffixes.add("/".join(parts[i:]))

    def has_path(self, token: str) -> bool:
        token = re.sub(r"(?::[\d,-]+)$", "", token).rstrip("/")
        if token.endswith("/*"):
            token = token[:-2]
        if any(ch in token for ch in "*?["):
            return any(fnmatch.fnmatch(f, token) or fnmatch.fnmatch(f, "*/" + token) for f in self.files)
        return token in self.suffixes

    def has_ident(self, token: str) -> bool:
        return all(part in self.idents for part in token.split("."))


def check_t3(rows: list[Row], tree: T3Tree, errors: list[str]) -> None:
    """The T3 Code files and identifiers a row names exist in the checkout; an excluded row's T3 code too."""
    for row in rows:
        tokens = list(row.t3)
        if row.state == EXCLUDED:
            tokens += [tok for tok in backticked(row.evidence) if t3_path(tok)]
        for token in dict.fromkeys(name for tok in tokens for name in expand(tok)):
            if t3_path(token):
                if not tree.has_path(token):
                    errors.append(f"{TABLE}:{row.line}: {row.id} wskazuje plik T3 Code `{token}`, którego nie ma w {tree.root}")
            elif T3_IDENT_RE.match(token) and not tree.has_ident(token):
                errors.append(f"{TABLE}:{row.line}: {row.id} wskazuje `{token}`, którego nie ma w kodzie T3 Code ({tree.root})")


def summary_table(rows: list[Row]) -> str:
    sections: dict[str, collections.Counter] = {}
    for row in rows:
        sections.setdefault(row.section or "(bez sekcji)", collections.Counter())[row.state] += 1
    lines = ["| Sekcja | Wiersze | " + " | ".join(STATES) + " |", "|---|---" + "|---" * len(STATES) + "|"]
    total = collections.Counter()
    for name, c in sections.items():
        total.update(c)
        lines.append(f"| {name} | {sum(c.values())} | " + " | ".join(str(c[s]) for s in STATES) + " |")
    lines.append(f"| razem | {sum(total.values())} | " + " | ".join(str(total[s]) for s in STATES) + " |")
    return "\n".join(lines)


def check_summary(text: str, rows: list[Row], errors: list[str]) -> None:
    start, end = text.find("<!-- parity:summary -->"), text.find("<!-- /parity:summary -->")
    if start < 0 or end < 0:
        errors.append(f"{TABLE}: brak bloku <!-- parity:summary --> ze stanami wierszy w sekcjach")
    elif text[start + len("<!-- parity:summary -->") : end].strip() != summary_table(rows).strip():
        errors.append(f"{TABLE}: {SUMMARY_STALE}; wklej wynik `python3 ade/scripts/parity.py --summary`")


def release_errors(rows: list[Row]) -> list[str]:
    """§10: the release gate holds while any row is neither verified nor excluded."""
    return [f"{TABLE}:{row.line}: {row.id} ma stan {row.state!r}; wydanie wymaga `{VERIFIED}`, `{EXCLUDED}` albo `{DECLINED}`"
            for row in rows if row.state not in SETTLED]


def run_coverage(script: str, argv: list[str]) -> int:
    """Runs ade/scripts/<script> in this process (its main(argv)) and returns its exit code."""
    import importlib.util

    spec = importlib.util.spec_from_file_location(script.replace("-", "_").removesuffix(".py"), Path(__file__).with_name(script))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module.main(argv)


# ----------------------------------------------------------------------------------------------------------------
# Registry counts and live evidence


def counts(surfaces: dict[str, Surface]) -> collections.Counter:
    return collections.Counter(key.split(":", 1)[0] for key in surfaces)


def top_level_settings(surfaces) -> int:
    return sum(1 for k in surfaces if k.startswith("setting:") and re.fullmatch(r"setting:[\w$]+", k))


def tools_json_count(root: Path) -> int:
    return len(json.loads((root / "cli/src/tools/tools.json").read_text(encoding="utf-8")))


def counts_table(surfaces: dict[str, Surface], root: Path) -> str:
    c = counts(surfaces)
    lines = ["| Rodzaj klucza | Co obejmuje | Liczba |", "|---|---|---|"]
    lines.append(f"| `cmd` (BUILTIN_COMMANDS) | {KINDS['cmd']} | {c['cmd']} |")
    lines.append(f"| tools.json | definicje w `cli/src/tools/tools.json` | {tools_json_count(root)} |")
    lines.append(f"| settings.schema.json | pola najwyższego poziomu poza `$schema` | {top_level_settings(surfaces)} |")
    for kind in KINDS:
        if kind != "cmd":
            lines.append(f"| `{kind}` | {KINDS[kind]} | {c[kind]} |")
    lines.append(f"| razem | wszystkie klucze | {len(surfaces)} |")
    return "\n".join(lines)


def check_counts(text: str, surfaces: dict[str, Surface], root: Path, errors: list[str]) -> None:
    expected = counts_table(surfaces, root)
    start = text.find("<!-- parity:counts -->")
    end = text.find("<!-- /parity:counts -->")
    if start < 0 or end < 0:
        errors.append(f"{TABLE}: brak bloku <!-- parity:counts --> z licznościami rejestrów")
        return
    if text[start + len("<!-- parity:counts -->") : end].strip() != expected.strip():
        errors.append(f"{TABLE}: liczności rejestrów są nieaktualne; wklej wynik `python3 ade/scripts/parity.py --counts`")


def help_names(root: Path) -> list[str]:
    """What /help lists, in order: BUILTIN_COMMANDS, then the skill:, prompt: and profile: lines."""
    repo = Repo(root)
    x = Extract(repo)
    names = extract_commands(x)
    rf = repo.rust("cli/src/tui/commands.rs")
    _, open_index = _submit_match(rf)
    if open_index is None:
        return names
    for p, a, s, e in rf.arms(open_index):
        if '"help"' in rf.code[p:a]:
            # Only follow the helper if this arm still calls it. An unused function with the
            # old groups must not make a stale capture pass after the terminal drops them.
            if re.search(r"\bself\s*\.\s*command_help\s*\(", rf.skel[s:e]):
                body = rf.fn_body("command_help")
                if body is None:
                    return names
                s, e = body
            names += re.findall(r'"(\w+:<name>)"', rf.code[s:e])
    return names


def parse_slash_help(text: str) -> list[str]:
    return re.findall(r"^\s*/([\w:<>-]+)(?:\s|$)", text, re.M)


def parse_hotkeys(text: str) -> list[str]:
    out = []
    for line in text.splitlines():
        m = re.match(r"^ {4}(\S.*?)\s{3,}\S", line)
        if m:
            out.append(m.group(1).strip())
    return out


def fenced(text: str, title: str) -> str | None:
    m = re.search(r"^#+\s+" + re.escape(title) + r"\s*$.*?^```text\n(.*?)^```", text, re.M | re.S)
    return m.group(1) if m else None


def check_live_evidence(root: Path, errors: list[str]) -> None:
    help_file = root / EVIDENCE / "cli-help.md"
    tui_file = root / EVIDENCE / "cli-tui.md"
    capture = "python3 ade/scripts/parity.py --capture --bin <ścieżka do agent>"
    for path in (help_file, tui_file):
        if not path.exists():
            errors.append(f"{path.relative_to(root)}: brak dowodu; uruchom {capture}")
    if help_file.exists():
        text = help_file.read_text(encoding="utf-8")
        captured = fenced(text, "agent --help")
        expected = usage_text(Repo(root))
        if captured is None or captured.rstrip("\n") != expected.rstrip("\n"):
            errors.append(f"{help_file.relative_to(root)}: przechwycone `agent --help` różni się od USAGE w cli/src/main.rs; uruchom {capture}")
    if tui_file.exists():
        text = tui_file.read_text(encoding="utf-8")
        captured = fenced(text, "/help")
        names = help_names(root)
        if captured is None or parse_slash_help(captured) != names or not re.search(rf"(?m)^\s*ℹ help: {len(names)} commands\s*$", captured):
            errors.append(f"{tui_file.relative_to(root)}: przechwycone /help nie zgadza się z BUILTIN_COMMANDS; uruchom {capture}")
        captured = fenced(text, "/hotkeys")
        expected = [mac for _, mac, _, _, _ in hotkey_entries(Repo(root))]
        if captured is None or parse_hotkeys(captured) != expected:
            errors.append(f"{tui_file.relative_to(root)}: przechwycone /hotkeys nie zgadza się z HOTKEYS (macOS); uruchom {capture}")


def check(root: Path, table: str = TABLE, live: bool = True, t3: T3Tree | None = None) -> tuple[list[str], dict[str, Surface], list[Row]]:
    surfaces, errors = extract(root)
    path = root / table
    if not path.exists():
        return errors + [f"{table}: brak pliku"], surfaces, []
    text = path.read_text(encoding="utf-8")
    rows = parse_table(text, errors)
    check_rows(rows, surfaces, root, errors)
    claimed = {key for row in rows for key in row.keys}
    for key in sorted(set(surfaces) - claimed - set(DOC_SKIP)):
        errors.append(f"{surfaces[key].where}: `{key}` nie ma wiersza w {table}")
    for key in sorted(claimed & set(DOC_SKIP)):
        errors.append(f"{table}: `{key}` jest w DOC_SKIP i jednocześnie w wierszu; usuń jedno z nich")
    check_counts(text, surfaces, root, errors)
    check_aliases(rows, root, errors)
    check_summary(text, rows, errors)
    if t3 is not None:
        check_t3(rows, t3, errors)
    if live:
        check_live_evidence(root, errors)
    return errors, surfaces, rows


# ----------------------------------------------------------------------------------------------------------------
# Capture of the live CLI on a throwaway HOME


def run(cmd: list[str], home: Path, cwd: Path, stdin: str | None = None, timeout: int = 30) -> subprocess.CompletedProcess:
    env = {"HOME": str(home), "PATH": "/usr/bin:/bin:/usr/sbin:/sbin", "LANG": "en_US.UTF-8", "TERM": "dumb"}
    # No inherited stdin: the agent reads a piped stdin into the prompt and would wait on the caller's.
    stdin_arg = {"input": stdin} if stdin is not None else {"stdin": subprocess.DEVNULL}
    try:
        return subprocess.run(cmd, cwd=cwd, env=env, capture_output=True, text=True, timeout=timeout, **stdin_arg)
    except subprocess.TimeoutExpired as e:
        out = e.stdout.decode() if isinstance(e.stdout, bytes) else (e.stdout or "")
        err = e.stderr.decode() if isinstance(e.stderr, bytes) else (e.stderr or "")
        return subprocess.CompletedProcess(cmd, f"przerwane po {timeout} s", out, err)


def git(root: Path, *args: str) -> str:
    env = dict(os.environ, GIT_OPTIONAL_LOCKS="0")
    return subprocess.run(["git", "-C", str(root), *args], capture_output=True, text=True, env=env).stdout.strip()


def provenance(root: Path, binary: Path, home: Path) -> list[str]:
    digest = hashlib.sha256(binary.read_bytes()).hexdigest()
    revision = git(root, "rev-parse", "HEAD")
    status = git(root, "status", "--porcelain") if revision else ""
    return [
        f"- Data: {datetime.datetime.now(datetime.timezone.utc).strftime('%Y-%m-%d %H:%M UTC')}",
        f"- Program: `{binary}` (sha256 `{digest[:16]}…`)",
        f"- Rewizja: `{revision}` + {len(status.splitlines())} zmienionych lub nieśledzonych ścieżek w drzewie roboczym"
        if revision else "- Rewizja niedostępna w kopii bez metadanych Git.",
        f"- HOME testowy: `{home}` (pusty na starcie, bez kont i poświadczeń); PATH=/usr/bin:/bin:/usr/sbin:/sbin",
    ]


def capture(root: Path, binary: Path, scratch: Path) -> None:
    binary = binary.resolve()
    out_dir = root / EVIDENCE
    out_dir.mkdir(parents=True, exist_ok=True)
    home = scratch / "home-cli"
    shutil.rmtree(home, ignore_errors=True)
    home.mkdir(parents=True)
    work = scratch / "work"
    shutil.rmtree(work, ignore_errors=True)
    work.mkdir(parents=True)
    lines = ["# Dowód: nieinteraktywne CLI na testowym HOME", ""]
    lines += provenance(root, binary, home)
    lines += ["- Przechwycone przez `python3 ade/scripts/parity.py --capture`; kontrola porównuje sekcję `agent --help` z USAGE w `cli/src/main.rs`.", ""]
    probes = [
        ("agent --help", [str(binary), "--help"], None),
        ("agent --version", [str(binary), "--version"], None),
        ("agent --bogus", [str(binary), "--bogus"], None),
        ("agent --headless --print hi", [str(binary), "--headless", "--print", "hi"], None),
        ("agent --no-session -c", [str(binary), "--no-session", "-c"], None),
        ("agent -r -p", [str(binary), "-r", "-p"], None),
        ("agent --tools Read hi", [str(binary), "--tools", "Read", "hi"], None),
        ("agent --script --headless", [str(binary), "--script", "--headless"], None),
        ("agent --thinking huge", [str(binary), "--thinking", "huge"], None),
        ("agent --account anthropic", [str(binary), "--account", "anthropic", "-p", "hi"], None),
        ("agent --on studio -p hi", [str(binary), "--on", "studio", "-p", "hi"], None),
        ("agent acp -p", [str(binary), "acp", "-p"], None),
        ("agent -p hi", [str(binary), "-p", "hi"], None),
        ("agent --json hi", [str(binary), "--json", "hi"], None),
        ("agent --headless hi", [str(binary), "--headless", "hi"], None),
        ("agent --headless", [str(binary), "--headless"], ""),
        ("agent doctor", [str(binary), "doctor"], None),
        ("agent doctor --provider nope", [str(binary), "doctor", "--provider", "nope"], None),
        ("agent plugin list", [str(binary), "plugin", "list"], None),
        ("agent plugin frob", [str(binary), "plugin", "frob"], None),
        ("agent update", [str(binary), "update"], None),
        ("agent attach", [str(binary), "attach"], None),
        ("agent status", [str(binary), "status"], None),
        ("agent message", [str(binary), "message"], None),
        ("agent crew", [str(binary), "crew"], None),
        ("agent hook claude Stop", [str(binary), "hook", "claude", "Stop"], None),
        ("agent eval-reviewer", [str(binary), "eval-reviewer"], None),
        ("agent connect", [str(binary), "connect"], None),
        ("agent serve --tailnet", [str(binary), "serve", "--tailnet"], None),
        ("agent service frob", [str(binary), "service", "frob"], None),
    ]
    help_text = ""
    for title, cmd, stdin in probes:
        result = run(cmd, home, work, stdin)
        out, err = result.stdout.rstrip("\n"), result.stderr.rstrip("\n")
        if title == "agent --help":
            help_text = out.strip()
        elif help_text:
            # Usage errors print the whole help after the message; once is enough.
            out, err = (part.replace(help_text, "[pełny tekst pomocy, jak w sekcji agent --help]") for part in (out, err))
        lines += [f"## {title}", "", f"Kod wyjścia: {result.returncode}", "", "stdout:", "", "```text", out, "```", ""]
        if err.strip():
            lines += ["stderr:", "", "```text", err, "```", ""]
    files = sorted(p.relative_to(home).as_posix() for p in home.rglob("*"))
    lines += ["## Pliki utworzone w HOME", "", "```text", *files, "```", ""]
    # The check reads the --help block from `## agent --help`, stdout.
    text = "\n".join(lines)
    text = text.replace("## agent --help\n\nKod wyjścia: 0\n\nstdout:\n\n```text", "## agent --help\n\nKod wyjścia: 0\n\n```text", 1)
    (out_dir / "cli-help.md").write_text(text, encoding="utf-8")
    capture_tui(root, binary, scratch, out_dir)


def capture_tui(root: Path, binary: Path, scratch: Path, out_dir: Path) -> None:
    if not shutil.which("tmux"):
        raise SystemExit("--capture potrzebuje tmux do przechwycenia /help i /hotkeys")
    home = scratch / "home-tui"
    shutil.rmtree(home, ignore_errors=True)
    home.mkdir(parents=True)
    work = scratch / "work"
    work.mkdir(parents=True, exist_ok=True)
    socket = f"parity-{os.getpid()}"
    tmux = ["tmux", "-L", socket]
    env_cmd = f"env -i HOME={home} PATH=/usr/bin:/bin:/usr/sbin:/sbin TERM=xterm-256color LANG=en_US.UTF-8 {binary}"
    subprocess.run(tmux + ["new-session", "-d", "-s", "cli", "-x", "200", "-y", "150", "-c", str(work), env_cmd], check=True)

    def screen() -> str:
        return subprocess.run(tmux + ["capture-pane", "-p", "-J", "-t", "cli"], capture_output=True, text=True).stdout

    def wait(text: str, seconds: float = 20) -> str:
        deadline = time.time() + seconds
        while time.time() < deadline:
            shown = screen()
            if text in shown:
                time.sleep(0.5)
                return screen()
            time.sleep(0.2)
        raise SystemExit(f"TUI nie pokazało {text!r} w {seconds} s:\n{screen()}")

    try:
        start = wait("? for shortcuts")
        subprocess.run(tmux + ["send-keys", "-t", "cli", "/help", "Enter"], check=True)
        help_screen = wait("profile:<name>")
        subprocess.run(tmux + ["send-keys", "-t", "cli", "/clear", "Enter"], check=True)
        wait("Started a fresh conversation")
        subprocess.run(tmux + ["send-keys", "-t", "cli", "/hotkeys", "Enter"], check=True)
        hotkeys_screen = wait("quit on an empty editor")
        subprocess.run(tmux + ["send-keys", "-t", "cli", "/quit", "Enter"], check=True)
        time.sleep(2)
    finally:
        subprocess.run(tmux + ["kill-server"], capture_output=True)
    leftover = [line for line in subprocess.run(["ps", "-axo", "pid,command"], capture_output=True, text=True).stdout.splitlines() if str(home) in line]

    def block(screen_text: str, first: str, last: str) -> str:
        lines = [line.rstrip() for line in screen_text.splitlines()]
        begin = next(i for i, line in enumerate(lines) if first in line)
        end = next(i for i, line in enumerate(lines) if last in line and i >= begin)
        return "\n".join(line for line in lines[begin : end + 1] if line.strip())

    help_block = block(help_screen, "help:", "profile:<name>")
    hotkeys_block = block(hotkeys_screen, "ℹ hotkeys", "quit on an empty editor")
    files = sorted(p.relative_to(home).as_posix() for p in home.rglob("*"))
    lines = ["# Dowód: /help i /hotkeys w prawdziwym TUI na testowym HOME", ""]
    lines += provenance(root, binary, home)
    lines += [
        "- Terminal: tmux 200×150, `TERM=xterm-256color`, macOS (etykiety skrótów w wariancie macOS)",
        "- Kroki: start `agent` → `/help` → `/clear` → `/hotkeys` → `/quit`",
        f"- Procesy z tym HOME po `/quit`: {len(leftover)}",
        "",
        "## Ekran startowy",
        "",
        "```text",
        "\n".join(line.rstrip() for line in start.splitlines() if line.strip()),
        "```",
        "",
        "## /help",
        "",
        "```text",
        help_block,
        "```",
        "",
        "## /hotkeys",
        "",
        "```text",
        hotkeys_block,
        "```",
        "",
        "## Pliki w HOME po /quit",
        "",
        "```text",
        *files,
        "```",
        "",
    ]
    (out_dir / "cli-tui.md").write_text("\n".join(lines), encoding="utf-8")


# ----------------------------------------------------------------------------------------------------------------


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--root", type=Path, default=ROOT)
    parser.add_argument("--table", default=TABLE)
    parser.add_argument("--list", nargs="?", const="", metavar="KIND", help="every key, or the keys of one kind")
    parser.add_argument("--unassigned", action="store_true", help="keys no row claims")
    parser.add_argument("--counts", action="store_true", help="the registry counts block for the parity file")
    parser.add_argument("--json", action="store_true", help="the result as JSON")
    parser.add_argument("--no-live", action="store_true", help="skip the check of the captured --help, /help and /hotkeys")
    parser.add_argument("--capture", action="store_true", help="rewrite plans/ade-t3-evidence/cli-*.md from a binary")
    parser.add_argument("--bin", type=Path, help="the agent binary for --capture")
    parser.add_argument("--scratch", type=Path, help="scratch directory for --capture (default: a new temp dir)")
    parser.add_argument("--t3-root", type=Path, default=Path(os.environ["T3_SOURCE_DIR"]) if os.environ.get("T3_SOURCE_DIR") else None,
                        help="T3 Code checkout: check the T3 Code files and identifiers rows name (or T3_SOURCE_DIR)")
    parser.add_argument("--full", action="store_true", help="also run t3-coverage.py (needs --t3-root) and ade-coverage.py on the table")
    parser.add_argument("--release", action="store_true", help="the release gate: fail while any row is not verified or excluded")
    parser.add_argument("--summary", action="store_true", help="the per-section state block for the parity file")
    args = parser.parse_args(argv)
    root = args.root.resolve()
    if args.capture:
        if not args.bin:
            parser.error("--capture needs --bin")
        scratch = args.scratch or Path(tempfile.mkdtemp(prefix="parity-capture-"))
        capture(root, args.bin, scratch)
        print(f"Zapisano {EVIDENCE}/cli-help.md i {EVIDENCE}/cli-tui.md (scratch {scratch})")
        return 0
    if args.counts:
        surfaces, errors = extract(root)
        print("<!-- parity:counts -->\n" + counts_table(surfaces, root) + "\n<!-- /parity:counts -->")
        for error in errors:
            print(error, file=sys.stderr)
        return 1 if errors else 0
    if args.list is not None:
        surfaces, errors = extract(root)
        for key, surface in sorted(surfaces.items()):
            if not args.list or key.split(":", 1)[0] == args.list:
                print(f"{key}\t{surface.where}")
        for error in errors:
            print(error, file=sys.stderr)
        return 1 if errors else 0
    if args.summary:
        errors: list[str] = []
        rows = parse_table((root / args.table).read_text(encoding="utf-8"), errors)
        print("<!-- parity:summary -->\n" + summary_table(rows) + "\n<!-- /parity:summary -->")
        for error in errors:
            print(error, file=sys.stderr)
        return 1 if errors else 0
    if args.full and args.t3_root is None:
        parser.error("--full needs --t3-root (or T3_SOURCE_DIR)")
    if args.t3_root is not None and not args.t3_root.is_dir():
        parser.error(f"--t3-root {args.t3_root} is not a directory")
    tree = T3Tree(args.t3_root.resolve()) if args.t3_root is not None else None
    errors, surfaces, rows = check(root, args.table, live=not args.no_live, t3=tree)
    if args.full:
        table = str(root / args.table)
        print("== t3-coverage.py ==")
        if run_coverage("t3-coverage.py", ["--t3-root", str(args.t3_root), "--actions", table, "--strict"]):
            errors.append(f"{args.table}: t3-coverage.py zgłasza braki rejestrów T3 Code albo błędy tabeli (raport wyżej)")
        print("== ade-coverage.py ==")
        if run_coverage("ade-coverage.py", ["--repo-root", str(root), "--actions", table]):
            errors.append(f"{args.table}: ade-coverage.py zgłasza braki rejestrów ADE albo błędy tabeli (raport wyżej)")
    if args.release:
        errors.extend(release_errors(rows))
    if args.unassigned:
        claimed = {key for row in rows for key in row.keys}
        by_kind = collections.defaultdict(list)
        for key in sorted(set(surfaces) - claimed - set(DOC_SKIP)):
            by_kind[key.split(":", 1)[0]].append(key)
        for kind, keys in by_kind.items():
            print(f"## {kind} ({len(keys)})")
            for key in keys:
                print(f"{key}\t{surfaces[key].where}")
        return 1 if by_kind else 0
    if args.json:
        print(json.dumps({"errors": errors, "rows": len(rows), "keys": len(surfaces)}, ensure_ascii=False, indent=2))
    else:
        for error in errors:
            print(error)
        states = collections.Counter(row.state for row in rows)
        summary = ", ".join(f"{state}: {states[state]}" for state in STATES)
        print(f"{len(rows)} wierszy ({summary}); {len(surfaces)} kluczy; {len(errors)} błędów")
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
