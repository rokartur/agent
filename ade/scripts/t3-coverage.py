#!/usr/bin/env python3
"""Check T3 Code registry coverage against plans/ade-t3-evidence/t3-actions.md or plans/ade-t3-parity.md.

Reads a public T3 Code checkout read-only (for example commit 3f4e5a218213c8885d9fe10f2c4478829385e5fc)
and verifies that every item from T3 Code's canonical registries (keybindings, settings, Labs,
feature flags, thread/tab menus, providers, source control hosts, issue trackers, secret providers,
external editors, locales, MCP tools, CLI commands, RPC domains, IPC domains, web routes, and
docs/user guides) is referenced in the parity/actions Markdown table.

Also validates Markdown table hygiene: 6-column structure, sequential unique IDs, allowed states,
edge-case descriptions, and code-backed justifications for T3 Connect exclusions.
"""

from __future__ import annotations

import argparse
import glob
import json
import os
import re
import sys
from dataclasses import dataclass, field
from pathlib import Path

VALID_STATES = {
    "do sprawdzenia",
    "wyłączone ze względu na T3 Connect",
    "wyłączone decyzją właściciela",
    "zweryfikowane",
    "zablokowane",
}

EXPECTED_HEADERS = [
    "ID",
    "Źródło",
    "Czynność i oczekiwany wynik",
    "Miejsce w Agencie",
    "Stan",
    "Dowód",
]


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
class RegistryReport:
    name: str
    total: int
    covered: list[str] = field(default_factory=list)
    missing: list[str] = field(default_factory=list)


def read_text(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def extract_keybinding_commands(t3_root: Path) -> list[str]:
    text = read_text(t3_root / "packages/contracts/src/keybindings.ts")
    head = text.split("export const SCRIPT_RUN_COMMAND_PATTERN")[0]
    cmds = sorted(set(re.findall(r'"([a-zA-Z0-9]+(?:\.[a-zA-Z0-9]+)+)"', head)))
    cmds.append("script.<id>.run")
    return cmds


def extract_settings_search_items(t3_root: Path) -> list[str]:
    text = read_text(t3_root / "apps/web/src/components/settings/settingsSearch.ts")
    match = re.search(
        r"const SETTINGS_SEARCH_ITEMS = \[(.*?)\] as const satisfies", text, re.S
    )
    if not match:
        raise RuntimeError("Could not locate SETTINGS_SEARCH_ITEMS")
    return re.findall(r'^\s*id:\s*"([^"]+)"', match.group(1), re.M)


def extract_settings_sections(t3_root: Path) -> list[str]:
    text = read_text(t3_root / "apps/web/src/components/settings/settingsSearch.ts")
    match = re.search(
        r"export const SETTINGS_SECTION_LABELS:.*?=\s*\{(.*?)\n\};", text, re.S
    )
    if not match:
        raise RuntimeError("Could not locate SETTINGS_SECTION_LABELS")
    return sorted(re.findall(r'"(/settings/[^"]+)":', match.group(1)))


def extract_struct_keys(text: str, marker: str) -> list[str]:
    match = re.search(rf"export const {re.escape(marker)} = Schema\.Struct\(\{{(.*?)\n\}}\);", text, re.S)
    if not match:
        raise RuntimeError(f"Could not locate {marker}")
    return re.findall(r"^  ([a-zA-Z0-9_]+):", match.group(1), re.M)


def extract_labs_and_flags(t3_root: Path) -> list[str]:
    labs_text = read_text(t3_root / "apps/web/src/components/settings/LabsSettingsPanel.tsx")
    labs = sorted(set(re.findall(r'searchableSetting\("([^"]+)"\)', labs_text)))
    flags_text = read_text(t3_root / "packages/shared/src/FeatureFlags.ts")
    flags = sorted(
        set(
            re.findall(r'Config\.(?:Boolean|String)\("([a-z0-9_]+)"\)', flags_text)
        )
    )
    return labs + flags


def extract_thread_and_panel_menus(t3_root: Path) -> list[str]:
    menu_text = read_text(t3_root / "apps/web/src/components/threadActionMenu.logic.ts")
    t_match = re.search(r"export type ThreadActionMenuId =(.*?);", menu_text, re.S)
    d_match = re.search(r"export type DraftActionMenuId =(.*?);", menu_text, re.S)
    items: list[str] = []
    if t_match:
        items.extend(re.findall(r'"([a-z0-9:_-]+)"', t_match.group(1)))
    if d_match:
        items.extend(f"draft:{x}" for x in re.findall(r'"([a-z0-9:_-]+)"', d_match.group(1)))
    tabs_text = read_text(t3_root / "apps/web/src/components/RightPanelTabs.tsx")
    tab_ids = sorted(set(re.findall(r'id:\s*"([a-z0-9_-]+)"', tabs_text)))
    items.extend(f"rightPanel:{x}" for x in tab_ids)
    return sorted(set(items))


def extract_providers(t3_root: Path) -> list[str]:
    text = read_text(t3_root / "packages/client-runtime/src/providerClients.ts")
    inline = re.findall(r'ProviderDriverKind\.make\("([^"]+)"\)', text)
    pkg_imports = re.findall(r'"@t3tools/provider-([a-z0-9-]+)/client"', text)
    pkg_map = {
        "acp-registry": "acpRegistry",
        "opencode": "opencode",
        "cursor": "cursor",
        "fx": "fx",
        "kiro": "kiro",
        "muse": "muse",
        "pi": "pi",
    }
    drivers = set(inline)
    for pkg in pkg_imports:
        if pkg == "core":
            continue
        drivers.add(pkg_map.get(pkg, pkg))
    return sorted(drivers)


def extract_source_control_hosts(t3_root: Path) -> list[str]:
    hosts = []
    for path in sorted((t3_root / "packages").glob("source-control-*")):
        if not path.is_dir():
            continue
        slug = path.name.removeprefix("source-control-")
        if slug in {"core", "definitions", "testing"}:
            continue
        hosts.append(slug)
    return hosts


def extract_issue_trackers(t3_root: Path) -> list[str]:
    trackers = []
    for path in sorted((t3_root / "packages").glob("issue-tracker-*")):
        if path.is_dir():
            trackers.append(path.name.removeprefix("issue-tracker-"))
    return trackers


def extract_secret_providers(t3_root: Path) -> list[str]:
    providers = []
    for path in sorted((t3_root / "packages").glob("secret-provider-*")):
        if not path.is_dir():
            continue
        slug = path.name.removeprefix("secret-provider-")
        if slug in {"core", "definitions"}:
            continue
        providers.append(slug)
    return providers


def extract_editors(t3_root: Path) -> list[str]:
    text = read_text(t3_root / "packages/contracts/src/editor.ts")
    match = re.search(r"export const EDITORS = \[(.*?)\] as const", text, re.S)
    if not match:
        raise RuntimeError("Could not locate EDITORS")
    return re.findall(r'id:\s*"([^"]+)"', match.group(1))


def extract_locales(t3_root: Path) -> list[str]:
    return sorted(
        p.stem for p in (t3_root / "apps/web/src/i18n/translations").glob("*.json")
    )


def extract_mcp_tools(t3_root: Path) -> list[str]:
    const_map = {
        "SEND_TO_USER_TOOL_NAME": "send_to_user",
        "HTML_RENDER_TOOL_NAME": "html_render",
        "McpToolExposure.TOOL_SEARCH": "tool_search",
        "McpToolExposure.TOOL_CALL": "tool_call",
    }
    tools: set[str] = set()
    for path in sorted((t3_root / "apps/server/src/mcp/toolkits").glob("**/tools.ts")):
        text = read_text(path)
        for name in re.findall(r'Tool\.make\(\s*"([^"]+)"', text):
            tools.add(name)
        for const_expr, resolved in const_map.items():
            if f"Tool.make({const_expr}" in text or f"Tool.make(\n  {const_expr}" in text:
                tools.add(resolved)
    exposure_path = t3_root / "apps/server/src/mcp/McpToolExposure.ts"
    if exposure_path.is_file() and 'TOOL_CALL = "tool_call"' in read_text(exposure_path):
        tools.add("tool_call")
    return sorted(tools)


def extract_cli_commands(t3_root: Path) -> list[str]:
    cmds: set[str] = set()
    cli_dir = t3_root / "apps/server/src/cli"
    for path in sorted(cli_dir.glob("*.ts")):
        if ".test." in path.name:
            continue
        text = read_text(path)
        for name in re.findall(r'Command\.make\(\s*"([^"]+)"', text):
            if name.startswith("__"):
                continue
            cmds.add(name)
    # Map file-level top commands cleanly as well
    top_level = {
        "app",
        "auth",
        "browser",
        "connect",
        "doctor",
        "environment",
        "feedback",
        "install",
        "mcp",
        "pair",
        "policy",
        "project",
        "serve",
        "service",
        "start",
        "status",
        "theme",
        "thread",
        "trace",
        "triage",
        "uninstall",
        "up",
        "update",
        "usage",
        "workflow",
    }
    return sorted(top_level & cmds)


def extract_ws_rpc_namespaces(t3_root: Path) -> tuple[list[str], int]:
    rpc_text = read_text(t3_root / "packages/contracts/src/rpc.ts")
    ws_m = re.search(r"export const WS_METHODS = \{(.*?)\} as const;", rpc_text, re.S)
    ws_vals = re.findall(r':\s*"([^"]+)"', ws_m.group(1)) if ws_m else []

    ov2_text = read_text(t3_root / "packages/contracts/src/orchestrationV2.ts")
    ov2_m = re.search(
        r"export const ORCHESTRATION_V2_WS_METHODS = \{(.*?)\} as const;", ov2_text, re.S
    )
    ov2_vals = re.findall(r':\s*"([^"]+)"', ov2_m.group(1)) if ov2_m else []

    all_methods = ws_vals + ov2_vals
    namespaces = sorted(
        {m.split(".")[0] if "." in m else m for m in all_methods}
    )
    return namespaces, len(all_methods)


def extract_desktop_ipc_modules(t3_root: Path) -> list[str]:
    methods_dir = t3_root / "apps/desktop/src/ipc/methods"
    return sorted(
        p.stem for p in methods_dir.glob("*.ts") if ".test." not in p.name
    )


def extract_web_routes(t3_root: Path) -> list[str]:
    routes_dir = t3_root / "apps/web/src/routes"
    return sorted(
        p.relative_to(routes_dir).as_posix()
        for p in routes_dir.rglob("*.tsx")
        if ".test." not in p.name
    )


def extract_user_docs(t3_root: Path) -> list[str]:
    return sorted(p.name for p in (t3_root / "docs/user").glob("*.md"))


def split_md_cells(line: str) -> list[str]:
    """Dzieli wiersz tabeli na komórki; `\\|` to dosłowna kreska w komórce."""
    body = line.strip()
    if body.startswith("|"):
        body = body[1:]
    if body.endswith("|") and not body.endswith("\\|"):
        body = body[:-1]
    cells, current, i = [], [], 0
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


def parse_markdown_tables(md_path: Path) -> tuple[list[TableRow], list[str]]:
    lines = read_text(md_path).splitlines()
    rows: list[TableRow] = []
    errors: list[str] = []
    in_table = False
    for idx, line in enumerate(lines, start=1):
        stripped = line.strip()
        if not stripped.startswith("|"):
            in_table = False
            continue
        cells = split_md_cells(stripped)
        if cells == EXPECTED_HEADERS:
            in_table = True
            continue
        if in_table and all(re.fullmatch(r":?-+:?", c) for c in cells):
            continue
        if in_table:
            if len(cells) != 6:
                errors.append(
                    f"Line {idx}: expected 6 columns, got {len(cells)}: {stripped[:100]}"
                )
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
    return rows, errors


def build_searchable_corpus(md_text: str) -> str:
    """Expand compact range notations like `thread.jump.1`–`thread.jump.9` for matching."""
    extra_tokens: list[str] = []
    for prefix, start_s, end_s in re.findall(
        r"`([a-zA-Z0-9_.-]+\.)(\d+)`\s*[–-]\s*`(?:\1)?(\d+)`", md_text
    ):
        start, end = int(start_s), int(end_s)
        if 0 <= start <= end <= 20:
            for n in range(start, end + 1):
                extra_tokens.append(f"{prefix}{n}")
    return md_text + "\n" + "\n".join(extra_tokens)


def token_present(corpus: str, token: str) -> bool:
    if not token:
        return False
    # Exact token match with identifier-safe boundaries
    escaped = re.escape(token)
    if re.search(rf"(?<![A-Za-z0-9_.-]){escaped}(?![A-Za-z0-9_.-])", corpus):
        return True
    # Match WS namespace prefixes such as `shell.openInEditor` or IPC modules `appActivation.ts`
    if re.search(rf"(?<![A-Za-z0-9_.-]){escaped}\.(?:[A-Za-z0-9_]+|ts)(?![A-Za-z0-9_.-])", corpus):
        return True
    # Also allow backticked or path-embedded matches for filenames/routes/prefixes
    if token.endswith(".md") or token.endswith(".tsx") or token.startswith("/settings/"):
        return token in corpus
    return False


def check_registry(
    name: str, items: list[str], corpus: str, alias_map: dict[str, list[str]] | None = None
) -> RegistryReport:
    report = RegistryReport(name=name, total=len(items))
    aliases = alias_map or {}
    for item in items:
        candidates = [item] + aliases.get(item, [])
        if any(token_present(corpus, c) for c in candidates):
            report.covered.append(item)
        else:
            report.missing.append(item)
    return report


def validate_rows(
    rows: list[TableRow], *, audit_only: bool, id_prefix: str | None, require_edge_cases: bool = True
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
                errors.append(
                    f"Line {row.line_no}: ID '{row.row_id}' does not match '{id_prefix}-NNN'"
                )
            else:
                seq_numbers.append(int(m.group(1)))

        if row.state not in VALID_STATES:
            errors.append(f"Line {row.line_no} ({row.row_id}): invalid state '{row.state}'")

        if audit_only and row.state == "zweryfikowane":
            errors.append(
                f"Line {row.line_no} ({row.row_id}): state 'zweryfikowane' forbidden in audit-only mode"
            )

        if row.state == "wyłączone ze względu na T3 Connect":
            if not row.evidence or row.evidence.lower() == "do uzupełnienia":
                errors.append(
                    f"Line {row.line_no} ({row.row_id}): T3 Connect exclusion requires justification in Dowód"
                )

        if require_edge_cases and row.state == "do sprawdzenia":
            if "przypadek brzegowy:" not in row.action.lower() and "brzegowe:" not in row.action.lower():
                errors.append(
                    f"Line {row.line_no} ({row.row_id}): missing 'Przypadek brzegowy:' in action column"
                )

        if not row.source or not row.action or not row.place:
            errors.append(f"Line {row.line_no} ({row.row_id}): empty required column")

    if id_prefix is not None and seq_numbers:
        expected = list(range(1, len(seq_numbers) + 1))
        if seq_numbers != expected:
            errors.append(
                f"Non-sequential {id_prefix} IDs: expected 1..{len(seq_numbers)}, "
                f"found {seq_numbers[:5]}..{seq_numbers[-5:]}"
            )

    return errors


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Verify T3 Code registry coverage against an actions/parity Markdown file."
    )
    parser.add_argument(
        "--t3-root",
        type=Path,
        default=Path(os.environ.get("T3_SOURCE_DIR", "")),
        help="Path to read-only T3 Code source checkout (or set T3_SOURCE_DIR).",
    )
    parser.add_argument(
        "--actions",
        type=Path,
        default=Path("plans/ade-t3-parity.md"),
        help="Path to the Markdown actions/parity table (default: the main parity table; the frozen register is plans/ade-t3-evidence/t3-actions.md).",
    )
    parser.add_argument(
        "--id-prefix",
        default="auto",
        help="Expected sequential ID prefix ('auto': T3 for t3-actions.md, none otherwise; pass '' to disable).",
    )
    parser.add_argument(
        "--audit-only",
        action="store_true",
        help="Fail if any row is marked 'zweryfikowane'.",
    )
    parser.add_argument(
        "--strict",
        action="store_true",
        help="Exit non-zero if any registry item is uncovered or any validation error occurs.",
    )
    parser.add_argument(
        "--json",
        action="store_true",
        dest="as_json",
        help="Emit machine-readable JSON report.",
    )
    args = parser.parse_args(argv)

    if not args.actions.is_file():
        print(f"ERROR: actions file not found: {args.actions}", file=sys.stderr)
        return 2
    has_root = bool(str(args.t3_root)) and str(args.t3_root) != "." and args.t3_root.is_dir()
    if args.strict and not has_root:
        print("ERROR: --strict needs --t3-root (or T3_SOURCE_DIR): without the checkout no registry is checked", file=sys.stderr)
        return 2
    register = args.actions.name == "t3-actions.md"
    id_prefix = ("T3" if register else None) if args.id_prefix == "auto" else (args.id_prefix or None)

    rows, parse_errors = parse_markdown_tables(args.actions)
    validation_errors = parse_errors + validate_rows(
        rows,
        audit_only=args.audit_only,
        id_prefix=id_prefix,
        require_edge_cases=register,
    )

    state_counts: dict[str, int] = {}
    for row in rows:
        state_counts[row.state] = state_counts.get(row.state, 0) + 1

    corpus = build_searchable_corpus(read_text(args.actions))
    reports: list[RegistryReport] = []
    meta: dict[str, object] = {
        "actions_file": str(args.actions),
        "total_rows": len(rows),
        "state_counts": state_counts,
        "validation_errors": validation_errors,
    }

    if has_root:
        settings_ts = read_text(args.t3_root / "packages/contracts/src/settings.ts")
        ws_ns, ws_count = extract_ws_rpc_namespaces(args.t3_root)
        ipc_channels = sorted(
            set(
                re.findall(
                    r'=\s*"(desktop:[^"]+)"',
                    read_text(args.t3_root / "apps/desktop/src/ipc/channels.ts"),
                )
            )
        )
        ipc_modules = extract_desktop_ipc_modules(args.t3_root)
        meta["t3_root"] = str(args.t3_root)
        meta["ws_rpc_method_count"] = ws_count
        meta["desktop_ipc_channel_count"] = len(ipc_channels)

        # Strip namespace prefix for menu ids during token check where unambiguous
        menu_items = extract_thread_and_panel_menus(args.t3_root)
        menu_aliases = {
            item: [item.split(":", 1)[1]] for item in menu_items if ":" in item
        }

        registries: list[tuple[str, list[str], dict[str, list[str]] | None]] = [
            ("keybinding_commands", extract_keybinding_commands(args.t3_root), None),
            ("settings_search_items", extract_settings_search_items(args.t3_root), None),
            ("settings_sections", extract_settings_sections(args.t3_root), None),
            ("client_settings", extract_struct_keys(settings_ts, "ClientSettingsSchema"), None),
            ("server_settings", extract_struct_keys(settings_ts, "ServerSettings"), None),
            ("labs_and_feature_flags", extract_labs_and_flags(args.t3_root), None),
            ("thread_and_panel_menus", menu_items, menu_aliases),
            ("providers", extract_providers(args.t3_root), None),
            ("source_control_hosts", extract_source_control_hosts(args.t3_root), None),
            ("issue_trackers", extract_issue_trackers(args.t3_root), None),
            ("secret_providers", extract_secret_providers(args.t3_root), None),
            ("editors", extract_editors(args.t3_root), None),
            ("locales", extract_locales(args.t3_root), None),
            ("mcp_tools", extract_mcp_tools(args.t3_root), None),
            ("cli_commands", extract_cli_commands(args.t3_root), None),
            ("ws_rpc_namespaces", ws_ns, None),
            ("desktop_ipc_modules", ipc_modules, None),
            ("web_routes", extract_web_routes(args.t3_root), None),
            ("user_docs", extract_user_docs(args.t3_root), None),
        ]
        for reg_name, items, aliases in registries:
            reports.append(check_registry(reg_name, items, corpus, aliases))

    if args.as_json:
        payload = {
            **meta,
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
        print(f"Actions file: {args.actions}")
        print(f"Total rows:   {len(rows)}")
        for state, count in sorted(state_counts.items()):
            print(f"  - {state}: {count}")
        if validation_errors:
            print(f"\nValidation errors ({len(validation_errors)}):")
            for err in validation_errors[:30]:
                print(f"  ! {err}")
            if len(validation_errors) > 30:
                print(f"  ... and {len(validation_errors) - 30} more")
        if reports:
            print("\nT3 Registry coverage:")
            for r in reports:
                status = "OK" if not r.missing else f"MISSING {len(r.missing)}"
                print(f"  [{status:12s}] {r.name:26s} {len(r.covered):3d}/{r.total:<3d}")
                if r.missing:
                    preview = ", ".join(r.missing[:12])
                    suffix = f" ... (+{len(r.missing) - 12})" if len(r.missing) > 12 else ""
                    print(f"                 missing: {preview}{suffix}")

    has_missing = any(r.missing for r in reports)
    if args.strict and (validation_errors or has_missing):
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
