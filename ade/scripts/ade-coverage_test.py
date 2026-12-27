#!/usr/bin/env python3
"""Unit and mutation tests for ade/scripts/ade-coverage.py.

Verifies:
1. Current repo + the main table plans/ade-t3-parity.md (the default) covers every registry in --strict mode.
2. Every row of the frozen register plans/ade-t3-evidence/ade-actions.md is compatible with parity.py's
   key rules, and rows can be merged into any combined table passed via --actions. The register names the
   tree of its day, so its paths and keys are not looked up here.
3. Adding ONE new unmapped entry to ANY of the 16 registries causes ade-coverage.py to fail (exit 1)
   and explicitly report that new entry as missing (no rubber-stamping).
4. Prose spoofing, stale keys, nonexistent repo paths, malformed rows, duplicate/non-sequential IDs,
   and forbidden `zweryfikowane` states are all rejected.
"""

from __future__ import annotations

import importlib.util
import io
import json
import re
import shutil
import tempfile
import unittest
from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
COVERAGE_SCRIPT = ROOT / "ade/scripts/ade-coverage.py"
ACTIONS_FILE = ROOT / "plans/ade-t3-evidence/ade-actions.md"
MAIN_TABLE = ROOT / "plans/ade-t3-parity.md"


def _load_module(name: str, path: Path):
    spec = importlib.util.spec_from_file_location(name, path)
    assert spec and spec.loader
    mod = importlib.util.module_from_spec(spec)
    import sys

    sys.modules[name] = mod
    spec.loader.exec_module(mod)
    return mod


cov = _load_module("ade_coverage", COVERAGE_SCRIPT)


def run_cli(*args: str) -> tuple[int, str, str]:
    out = io.StringIO()
    err = io.StringIO()
    with redirect_stdout(out), redirect_stderr(err):
        rc = cov.main(list(args))
    return rc, out.getvalue(), err.getvalue()


def copy_minimal_repo(dst: Path) -> None:
    """Copy only the files needed by ade-coverage.py into a temporary repo root."""
    copy_dirs = [
        "ade/core/src",
        "ade/host/src",
        "ade/src",
        "ade/web/e2e",
        "ade/tests/fixtures",
    ]
    copy_files = [
        "plans/ade-tauri-window-tests.md",
        "plans/ade-t3-evidence/ade-actions.md",
        "docs/adr/0007-ade-on-windows-trusts-its-update-by-its-own-ed25519-key.md",
        "ade/scripts/bench.sh",
    ]
    for rel_dir in copy_dirs:
        src_dir = ROOT / rel_dir
        if src_dir.is_dir():
            shutil.copytree(src_dir, dst / rel_dir, dirs_exist_ok=True, ignore=shutil.ignore_patterns("old"))
    copy_files += re.findall(r"\]\(\.\./([^)#]+)", (ROOT / "plans/ade-tauri-window-tests.md").read_text(encoding="utf-8"))
    # The main table is the default table: copy it with every repository path its non-T3 segments name.
    copy_files.append("plans/ade-t3-parity.md")
    for line in MAIN_TABLE.read_text(encoding="utf-8").splitlines():
        cells = cov.split_md_cells(line) if line.startswith("|") else []
        if len(cells) == 6:
            for tok in re.findall(r"`([^`]+)`", cov.agent_segments(cells[1])):
                for sub in cov.expand_braces(tok):
                    if cov.REPO_PATH_RE.match(sub):
                        copy_files.append(re.sub(r"(?::\d+(?:-\d+)?)$", "", sub).split("#", 1)[0])
    for rel_file in dict.fromkeys(copy_files):
        for src_file in sorted(ROOT.glob(rel_file)) if any(ch in rel_file for ch in "*?[") else [ROOT / rel_file]:
            target = dst / src_file.relative_to(ROOT)
            if src_file.is_dir():
                shutil.copytree(src_file, target, dirs_exist_ok=True, ignore=shutil.ignore_patterns("target", "node_modules"))
            elif src_file.is_file():
                target.parent.mkdir(parents=True, exist_ok=True)
                shutil.copy2(src_file, target)


class AdeCoverageTests(unittest.TestCase):
    def test_checked_window_tests_keep_their_ids_when_linked_to_evidence(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "plans").mkdir()
            (root / "plans/ade-tauri-window-tests.md").write_text(
                "- [x] [`checked`](https://example.org/test)\n- [ ] `pending`\n", encoding="utf-8"
            )
            self.assertEqual([item.key for item in cov.extract_window_tests(root)], ["WinTest.checked", "WinTest.pending"])

    def test_real_repo_passes_strict(self) -> None:
        rc, out, err = run_cli("--strict", "--json")
        self.assertEqual(rc, 0, f"stderr={err}\nstdout={out}")
        data = json.loads(out)
        self.assertEqual(data["validation_errors"], [])
        self.assertEqual(data["total_missing"], 0)
        self.assertGreater(data["total_registry_items"], 600)
        rows = MAIN_TABLE.read_text(encoding="utf-8").splitlines()
        verified = sum(" | zweryfikowane | " in line for line in rows if re.match(r"^\| [A-Z]+-\d+ \|", line))
        self.assertEqual(data["state_counts"].get("zweryfikowane", 0), verified)
        self.assertEqual(len(data["registries"]), 16)

    def test_merged_combined_table_via_actions_flag(self) -> None:
        main_text = MAIN_TABLE.read_text(encoding="utf-8")
        # Take the main table's rows that name ADE keys and merge them with synthetic CLI + T3 rows
        ade_rows = [line for line in main_text.splitlines() if line.startswith("| ") and "ADE: `" in line and not line.startswith(("| SES-01 ", "| GIT-01 "))]
        combined = "\n".join(
            [
                "# Combined parity table",
                "",
                "| ID | Źródło | Czynność i oczekiwany wynik | Miejsce w Agencie | Stan | Dowód |",
                "|---|---|---|---|---|---|",
                "| SES-01 | CLI, ADR 0006 | Odpowiedź na pytanie zamyka formularz raz | Sesja | do sprawdzenia | do uzupełnienia |",
                "| GIT-01 | T3 Code, worktrees | Błąd skryptu zachowuje szkic | Nowa sesja | do sprawdzenia | do uzupełnienia |",
                "| T3-001 | `apps/desktop/src/window/DesktopApplicationMenu.ts` | Menu aplikacji | Okno | do sprawdzenia | do uzupełnienia |",
                # Audit-only input models the state before any evidence is attached.
                *(row.replace(" | zweryfikowane | ", " | do sprawdzenia | ") for row in ade_rows),
            ]
        )
        with tempfile.TemporaryDirectory() as tmp:
            combined_path = Path(tmp) / "combined-parity.md"
            combined_path.write_text(combined, encoding="utf-8")
            rc, out, err = run_cli("--actions", str(combined_path), "--strict", "--json")
            self.assertEqual(rc, 0, f"stderr={err}\nstdout={out}")
            data = json.loads(out)
            self.assertEqual(data["total_missing"], 0)
            self.assertEqual(data["validation_errors"], [])
            self.assertEqual(data["total_rows"], len(ade_rows) + 3)

    def test_incomplete_combined_table_fails(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            partial = Path(tmp) / "partial-parity.md"
            partial.write_text(
                "| ID | Źródło | Czynność i oczekiwany wynik | Miejsce w Agencie | Stan | Dowód |\n"
                "|---|---|---|---|---|---|\n"
                "| SES-01 | CLI, ADR 0006 | Tylko wiersz CLI | Sesja | do sprawdzenia | do uzupełnienia |\n",
                encoding="utf-8",
            )
            rc, out, _ = run_cli("--actions", str(partial), "--json")
            self.assertEqual(rc, 1)
            data = json.loads(out)
            self.assertGreater(data["total_missing"], 600)

    def test_ade_actions_rows_are_compatible_with_parity_py_source_rules(self) -> None:
        """Ensure every backticked token in `Źródło` of ade-actions.md will not trip parity.py."""
        rows, parse_errors = cov.parse_markdown_tables(ACTIONS_FILE)
        self.assertEqual(parse_errors, [])
        for row in rows:
            for token in re.findall(r"`([^`]+)`", row.source):
                kind = token.split(":", 1)[0]
                if ":" in token and "://" not in token and re.fullmatch(r"[a-z][a-z-]*", kind):
                    self.fail(
                        f"Row {row.row_id} has backticked token `{token}` that parity.py would reject as unknown key kind '{kind}'"
                    )

    def test_every_registry_catches_new_unmapped_entry(self) -> None:
        """Mutation test: adding 1 unmapped entry to EACH of the 16 registries MUST fail coverage."""
        mutations: list[tuple[str, str, callable, str]] = [
            (
                "window_commands",
                "ade/src/ui/keys/commands.rs",
                lambda s: s.replace(
                    'spec("desktop::Reload"',
                    'spec("ade::SyntheticAction", "Synthetic", "", ""),\n        spec("desktop::Reload"',
                    1,
                ),
                "ade/src/ui/keys/commands.rs#ade::SyntheticAction",
            ),
            (
                # A function of the host counts once the window calls it.
                "host_functions",
                "ade/src/ui/desktop/arrivals.rs",
                lambda s: s + "\nfn _synthetic() { ade_host::os::synthetic_unmapped_fn() }\n",
                "HostFn.synthetic_unmapped_fn",
            ),
            (
                "host_events",
                "ade/host/src/window.rs",
                lambda s: s + '\nfn _synthetic(app: &AppHandle) { let _ = app.emit("synthetic-event", ()); }\n',
                "HostEvent.synthetic-event",
            ),
            (
                "host_actions",
                "ade/host/src/ipc.rs",
                lambda s: s.replace("pub enum SessionAction {", "pub enum SessionAction {\n    SyntheticAction,", 1),
                "SessionAction.SyntheticAction",
            ),
            (
                "core_settings",
                "ade/core/src/store.rs",
                lambda s: s.replace("pub struct Settings {", "pub struct Settings {\n    pub synthetic_toggle: bool,", 1),
                "Settings.synthetic_toggle",
            ),
            (
                "core_events",
                "ade/core/src/event.rs",
                lambda s: s.replace("pub enum Event {", "pub enum Event {\n    SyntheticEvent,", 1),
                "Event.SyntheticEvent",
            ),
            (
                "core_agents",
                "ade/core/src/agents/mod.rs",
                lambda s: re.sub(
                    r"pub const KNOWN: \[Known; (\d+)\] = \[",
                    lambda m: f"pub const KNOWN: [Known; {int(m[1]) + 1}] = [\n"
                    '    Known { name: "SyntheticAgent", command: &["synthetic"], install: "", login: &[], home: "" },',
                    s,
                    count=1,
                ),
                "KnownAgent.SyntheticAgent",
            ),
            (
                "core_layout_tabs",
                "ade/core/src/layout.rs",
                lambda s: s.replace("pub enum Tab {", "pub enum Tab {\n    SyntheticTab,", 1),
                "Tab.SyntheticTab",
            ),
            (
                "core_sidebar_activity",
                "ade/core/src/sidebar.rs",
                lambda s: s.replace("pub enum Status {", "pub enum Status {\n    SyntheticStatus,", 1),
                "Status.SyntheticStatus",
            ),
            (
                "core_wake",
                "ade/core/src/wake.rs",
                lambda s: s.replace("pub enum Kind {", "pub enum Kind {\n    SyntheticWake,", 1),
                "WakeKind.SyntheticWake",
            ),
            (
                "core_review",
                "ade/core/src/review_git.rs",
                lambda s: s.replace("pub enum DiffScope {", "pub enum DiffScope {\n    SyntheticScope,", 1),
                "DiffScope.SyntheticScope",
            ),
            (
                "core_worktree",
                "ade/core/src/workspace/job.rs",
                lambda s: s.replace("pub enum Stage {", "pub enum Stage {\n    SyntheticStage,", 1),
                "WorktreeStage.SyntheticStage",
            ),
            (
                "core_policy",
                "ade/core/src/policy.rs",
                lambda s: s.replace("pub struct Policy {", "pub struct Policy {\n    pub synthetic_rule: bool,", 1),
                "Policy.synthetic_rule",
            ),
            (
                "app_flags",
                "ade/host/src/lib.rs",
                lambda s: s.replace('arg == "--fake-agent"', 'arg == "--synthetic-flag" || arg == "--fake-agent"', 1),
                "Flag.--synthetic-flag",
            ),
            (
                "window_places_and_e2e",
                "ade/src/ui/nav.rs",
                lambda s: s.replace("pub enum Page {", "pub enum Page {\n    SyntheticPage,", 1),
                "Page.SyntheticPage",
            ),
            (
                "window_tests",
                "plans/ade-tauri-window-tests.md",
                lambda s: s + "\n- [ ] `synthetic_unmapped_window_test`\n",
                "WinTest.synthetic_unmapped_window_test",
            ),
        ]

        self.assertEqual(len(mutations), 16)

        with tempfile.TemporaryDirectory() as base_tmp:
            base = Path(base_tmp) / "repo"
            copy_minimal_repo(base)
            os_rs = base / "ade/host/src/os.rs"
            os_rs.write_text(os_rs.read_text(encoding="utf-8") + "\npub fn synthetic_unmapped_fn() {}\n", encoding="utf-8")

            for reg_name, rel_file, mutate_fn, expected_missing in mutations:
                with self.subTest(registry=reg_name, expected=expected_missing):
                    target = base / rel_file
                    original = target.read_text(encoding="utf-8")
                    mutated = mutate_fn(original)
                    self.assertNotEqual(mutated, original, f"Mutation did not alter {rel_file}")
                    try:
                        target.write_text(mutated, encoding="utf-8")
                        rc, out, err = run_cli("--repo-root", str(base), "--strict", "--json")
                        self.assertEqual(rc, 1, f"{reg_name}: expected exit 1 on unmapped {expected_missing}\n{out}\n{err}")
                        data = json.loads(out)
                        by_reg = {r["name"]: r for r in data["registries"]}
                        self.assertIn(
                            expected_missing,
                            by_reg[reg_name]["missing"],
                            f"{reg_name}: expected {expected_missing} in missing={by_reg[reg_name]['missing']}",
                        )
                    finally:
                        target.write_text(original, encoding="utf-8")

    def test_new_e2e_file_is_caught_as_unmapped(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp) / "repo"
            copy_minimal_repo(base)
            extra = base / "ade/web/e2e/synthetic.e2e.ts"
            extra.write_text('test("synthetic", () => {});\n', encoding="utf-8")
            rc, out, _ = run_cli("--repo-root", str(base), "--json")
            self.assertEqual(rc, 1)
            data = json.loads(out)
            by_reg = {r["name"]: r for r in data["registries"]}
            self.assertIn("ade/web/e2e/synthetic.e2e.ts", by_reg["window_places_and_e2e"]["missing"])

    def test_prose_outside_source_column_cannot_spoof_coverage(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp) / "repo"
            copy_minimal_repo(base)
            commands = base / "ade/src/ui/keys/commands.rs"
            spoofed = "ade/src/ui/keys/commands.rs#ade::Spoofed"
            commands.write_text(
                commands.read_text(encoding="utf-8").replace('spec("desktop::Reload"', 'spec("ade::Spoofed", "", "", ""),\n        spec("desktop::Reload"', 1),
                encoding="utf-8",
            )
            actions = base / "plans/ade-t3-parity.md"
            # Mention the command in intro prose and in the Action column, NOT in `Źródło`
            text = actions.read_text(encoding="utf-8")
            prose = text.replace("## Zasady tabeli", f"Prose mentioning `{spoofed}`.\n\n## Zasady tabeli", 1)
            text = prose.replace("Natywne menu aplikacji", f"Natywne menu aplikacji (`{spoofed}`)", 1)
            self.assertEqual(text.count(spoofed), 2)
            actions.write_text(text, encoding="utf-8")
            rc, out, _ = run_cli("--repo-root", str(base), "--actions", str(actions), "--json")
            self.assertEqual(rc, 1)
            data = json.loads(out)
            by_reg = {r["name"]: r for r in data["registries"]}
            self.assertIn(spoofed, by_reg["window_commands"]["missing"])

    def test_validation_rejects_stale_key_and_verified_in_audit_only(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp) / "repo"
            copy_minimal_repo(base)
            actions = base / "plans/ade-t3-parity.md"
            orig = actions.read_text(encoding="utf-8")

            def edited(old: str, new: str) -> str:
                self.assertIn(old, orig)
                return orig.replace(old, new, 1)

            # 1. Stale registry keys, of today's registries and of those before gpui
            for ghost in ("HostFn.ghost_fn", "TauriCmd.quit", "WebRoute./about", "ade/web/src/keys.ts#ade::Quit"):
                actions.write_text(edited("`HostFn.next_pop_out`", f"`HostFn.next_pop_out`, `{ghost}`"), encoding="utf-8")
                rc, out, _ = run_cli("--repo-root", str(base), "--actions", str(actions), "--json")
                self.assertEqual(rc, 1)
                self.assertTrue(any(ghost in e for e in json.loads(out)["validation_errors"]), ghost)

            # 2. Forbidden `zweryfikowane` in --audit-only mode
            actions.write_text(orig, encoding="utf-8")
            rc, out, _ = run_cli("--repo-root", str(base), "--actions", str(actions), "--audit-only", "--json")
            self.assertEqual(rc, 1)
            self.assertTrue(any("zweryfikowane" in e for e in json.loads(out)["validation_errors"]))

            # 3. `zweryfikowane` without concrete evidence fails even without --audit-only
            actions.write_text(orig.replace("| do sprawdzenia | do uzupełnienia |", "| zweryfikowane | do uzupełnienia |", 1), encoding="utf-8")
            rc, out, _ = run_cli("--repo-root", str(base), "--actions", str(actions), "--json")
            self.assertEqual(rc, 1)
            self.assertTrue(any("concrete evidence" in e for e in json.loads(out)["validation_errors"]))

    def test_window_test_list_may_not_link_to_a_file_that_is_gone(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "plans").mkdir()
            (root / "plans/ade-tauri-window-tests.md").write_text("- [x] `moved` — [test](../ade/host/src/gone.rs#L3).\n", encoding="utf-8")
            with self.assertRaisesRegex(RuntimeError, "ade/host/src/gone.rs"):
                cov.extract_window_tests(root)

    def test_cfg_test_items_do_not_pollute_registries(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp) / "repo"
            copy_minimal_repo(base)
            for rel, extra in (
                ("ade/host/src/os.rs", "\n#[cfg(test)]\nmod synthetic_tests {\n    fn emits(app: &AppHandle) { let _ = app.emit(\"test-only\", ()); }\n}\n"),
                ("ade/src/ui/keys/commands.rs", "\n#[cfg(test)]\nmod synthetic_tests {\n    fn made() -> Spec { spec(\"ade::TestOnly\", \"\", \"\", \"\") }\n}\n"),
            ):
                path = base / rel
                path.write_text(path.read_text(encoding="utf-8") + extra, encoding="utf-8")
            rc, out, err = run_cli("--repo-root", str(base), "--strict", "--json")
            self.assertEqual(rc, 0, f"stderr={err}\nstdout={out}")


class SegmentTests(unittest.TestCase):
    def test_t3_and_alias_segments_claim_nothing(self) -> None:
        source = "T3 Code: `docs/user/nope.md`, `HostFn.ghost`; ADE: `HostFn.version`; alias: `T3-001`, `ADE-002`"
        self.assertEqual(re.findall(r"`([^`]+)`", cov.agent_segments(source)), ["HostFn.version"])

    def test_semicolon_inside_backticks_does_not_split(self) -> None:
        self.assertEqual(cov.agent_segments("ADE: `a;b`; T3 Code: `x`"), "ADE: `a;b`")


if __name__ == "__main__":
    unittest.main()
