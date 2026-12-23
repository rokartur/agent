"""Tests for ade/scripts/parity.py.

    python3 ade/scripts/parity_test.py            # all tests
    python3 ade/scripts/parity_test.py -k Env     # one group

The mutation tests copy the parts of the repository the checker reads into a temporary directory, change one place
there (a new command, flag, setting, event, protocol field…), run the check and expect an error that names the new
key. They compare with the errors of the unchanged copy, so drift in the live tree does not hide what one edit adds.
`LiveTree` is the only test that fails on drift: it is the check itself, run on the working tree.
"""

from __future__ import annotations

import contextlib
import json
import re
import shutil
import sys
import tempfile
import textwrap
import unittest
from pathlib import Path

sys.dont_write_bytecode = True  # no __pycache__ next to the scripts
sys.path.insert(0, str(Path(__file__).resolve().parent))
import parity  # noqa: E402

ROOT = Path(__file__).resolve().parents[2]
COPY = [
    "cli/src",
    "cli/docs",
    "cli/Cargo.toml",
    "docs",
    "plugins",
    "README.md",
    parity.TABLE,
    parity.EVIDENCE,
]


def copy_repo(target: Path) -> None:
    paths = list(COPY)
    # Every repository path a row names must exist in the copy too.
    for line in (ROOT / parity.TABLE).read_text(encoding="utf-8").splitlines():
        for token in parity.backticked(line):
            if parity.REPO_PATH_RE.match(token):
                paths.append(re.sub(r"(?::\d+(?:-\d+)?)$", "", token).split("#")[0])
    for rel in dict.fromkeys(paths):
        for source in sorted(ROOT.glob(rel)) if any(ch in rel for ch in "*?[") else [ROOT / rel]:
            if not source.exists():
                continue
            dest = target / source.relative_to(ROOT)
            if source.is_dir():
                shutil.copytree(source, dest, dirs_exist_ok=True, ignore=shutil.ignore_patterns("target", "node_modules"))
            else:
                dest.parent.mkdir(parents=True, exist_ok=True)
                shutil.copy2(source, dest)


class Repo(unittest.TestCase):
    """A copy of the repository with one baseline check run, and edits that are undone after each test."""

    root: Path
    baseline: set[str]

    @classmethod
    def setUpClass(cls) -> None:
        cls._tmp = tempfile.TemporaryDirectory(prefix="parity-test-")
        cls.root = Path(cls._tmp.name)
        copy_repo(cls.root)
        cls.baseline = set(parity.check(cls.root)[0])

    @classmethod
    def tearDownClass(cls) -> None:
        cls._tmp.cleanup()

    @contextlib.contextmanager
    def edited(self, *edits: tuple):
        """Each edit is (path, anchor, replacement): the first `anchor` becomes `replacement`; anchor None appends,
        replacement None deletes the file, a missing file is created."""
        saved: dict[Path, str | None] = {}
        try:
            for rel, anchor, replacement in edits:
                path = self.root / rel
                if path not in saved:
                    saved[path] = path.read_text(encoding="utf-8") if path.exists() else None
                if replacement is None:
                    path.unlink()
                    continue
                text = path.read_text(encoding="utf-8") if path.exists() else ""
                if anchor is None:
                    text += replacement
                else:
                    self.assertIn(anchor, text, f"{rel}: the anchor of this test is gone; pick another")
                    text = text.replace(anchor, replacement, 1)
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(text, encoding="utf-8")
            yield
        finally:
            for path, text in saved.items():
                if text is None:
                    path.unlink(missing_ok=True)
                else:
                    path.write_text(text, encoding="utf-8")

    def new_errors(self, *edits: tuple, live: bool = True) -> list[str]:
        with self.edited(*edits):
            errors = parity.check(self.root, live=live)[0]
        return [error for error in errors if error not in self.baseline]

    def assertFlags(self, errors: list[str], *needles: str) -> None:
        for needle in needles:
            self.assertTrue(any(needle in error for error in errors), f"no error mentions {needle!r}; new errors:\n" + "\n".join(errors))

    def assertUnassigned(self, edits: list[tuple], *keys: str) -> None:
        errors = self.new_errors(*edits)
        for key in keys:
            self.assertTrue(any(f"`{key}` nie ma wiersza" in error for error in errors), f"`{key}` is not reported as unassigned; new errors:\n" + "\n".join(errors))


class Baseline(Repo):
    def test_copy_checks_like_the_tree(self):
        # The copy is complete: copying loses nothing the check reads.
        self.assertEqual(sorted(self.baseline), sorted(parity.check(ROOT)[0]))


class Commands(Repo):
    def test_builtin_command(self):
        self.assertUnassigned([("cli/src/tui/commands.rs", '    ("help", MidTurn::Runs,', '    ("frobnicate", MidTurn::Runs, "Test"),\n    ("help", MidTurn::Runs,')], "cmd:frobnicate")

    def test_command_that_waits(self):
        self.assertUnassigned([("cli/src/tui/commands.rs", '    ("help", MidTurn::Runs,', '    ("frobwait", MidTurn::Waits, "Test"),\n    ("help", MidTurn::Runs,')], "cmd:frobwait", "cmd-waits:frobwait")

    def test_alias(self):
        self.assertUnassigned([("cli/src/tui/commands.rs", '"quit" | "exit" =>', '"quit" | "exit" | "bye" =>')], "alias:bye")

    def test_command_normalization_and_dispatch(self):
        anchor = '        match name {'
        normalize = '        let name = match name { "frob" => "help", name => name };\n'
        self.assertUnassigned([("cli/src/tui/commands.rs", anchor, normalize + anchor)], "alias:frob")

    def test_stop_phrases_require_both_dispatch_and_detection(self):
        for call in ("self.stop_requested_modes(trimmed);", "modes::stopped_by(text.trim())"):
            with self.subTest(call=call):
                self.assertFlags(self.new_errors(("cli/src/tui/commands.rs", call, "()")), "dyncmd:<stop phrase>")

    def test_dynamic_command_family(self):
        anchor = "            name if is_command_name(name) =>"
        arm = '            name if let Some(frob) = name.strip_prefix("frob:") => self.toggle_profile(frob),\n'
        self.assertUnassigned([("cli/src/tui/commands.rs", anchor, arm + anchor)], "dyncmd:frob:<name>")

    def test_command_argument(self):
        old = '"voice" => vec![("settings", "Pick the model and language")],'
        new = '"voice" => vec![("settings", "Pick the model and language"), ("frob", "Test")],'
        self.assertUnassigned([("cli/src/tui/complete.rs", old, new)], "cmdarg:voice frob")

    def test_claimed_command_passes_once_captured_again(self):
        command = ("cli/src/tui/commands.rs", '    ("help", MidTurn::Runs,', '    ("frobnicate", MidTurn::Runs, "Test"),\n    ("help", MidTurn::Runs,')
        header = " | ".join(parity.HEADER)
        row = (parity.TABLE, None, f"\n\n| {header} |\n|---|---|---|---|---|---|\n| CMD-99 | CLI: `cmd:frobnicate` | `/frobnicate` robi coś testowego | Paleta komend | do sprawdzenia | do uzupełnienia |\n")
        errors = self.new_errors(command, row)
        # Zostają tylko liczności, podsumowanie stanów i przechwycone /help; każdy błąd mówi, co uruchomić.
        self.assertFlags(errors, "liczności rejestrów są nieaktualne", parity.SUMMARY_STALE, "przechwycone /help nie zgadza się")
        self.assertEqual(len(errors), 3, "\n".join(errors))

    def test_removed_command_leaves_a_stale_row(self):
        errors = self.new_errors(("cli/src/tui/commands.rs", '    ("btw", MidTurn::Runs,', '    ("btw-gone", MidTurn::Runs,'))
        self.assertFlags(errors, "`cmd:btw`, którego nie ma w kodzie", "`cmd:btw-gone` nie ma wiersza")

    def test_help_capture_goes_stale(self):
        # A new command changes /help; the captured /help no longer matches.
        errors = self.new_errors(("cli/src/tui/commands.rs", '    ("help", MidTurn::Runs,', '    ("frobnicate", MidTurn::Runs, "Test"),\n    ("help", MidTurn::Runs,'))
        self.assertFlags(errors, "przechwycone /help nie zgadza się")

    def test_shared_help_groups(self):
        names = parity.help_names(self.root)
        self.assertEqual(names[-3:], ["skill:<name>", "prompt:<name>", "profile:<name>"])
        errors = self.new_errors(("cli/src/tui/commands.rs", '"profile:<name>"', '"fresh:<name>"'))
        self.assertFlags(errors, "przechwycone /help nie zgadza się")

    def test_an_unused_helper_is_not_a_help_entry(self):
        path = "cli/src/tui/commands.rs"
        source = (self.root / path).read_text(encoding="utf-8")
        start = source.index('            "help" =>')
        end = source.index('            "resume" =>', start)
        unused = 'fn command_help() { let _ = ("skill:<name>", "prompt:<name>", "profile:<name>"); }'
        errors = self.new_errors((path, source[start:end], '            "help" => self.system("help", "Nothing".into()),\n'),
                                 (path, None, unused))
        self.assertFlags(errors, "przechwycone /help nie zgadza się")


class CommandLine(Repo):
    def test_subcommand(self):
        anchor = '        Some("doctor") => Some(doctor_command(&args[1..])),'
        self.assertUnassigned([("cli/src/main.rs", anchor, '        Some("frob") => Some(frob_command(&args[1..])),\n' + anchor)], "cli:frob")

    def test_subcommand_argument(self):
        anchor = "fn update_command(args: &[String]) -> Result<(), String> {"
        self.assertUnassigned([("cli/src/main.rs", anchor, anchor + '\n    if args.first().is_some_and(|a| a == "--frob") {\n        return Ok(());\n    }')], "cli:update --frob")

    def test_subcommand_guarded_flag_in_child_module(self):
        anchor = '            "--undo" if !flags.undo => flags.undo = true,'
        extra = '            "--frob" if !flags.undo => flags.undo = true,\n'
        self.assertUnassigned([("cli/src/service/protect.rs", anchor, extra + anchor)], "cli:service --frob")

    def test_flag(self):
        anchor = '            "--no-session" => options.save = false,'
        self.assertUnassigned([("cli/src/main.rs", anchor, '            "--frob" => options.save = false,\n' + anchor)], "flag:--frob")

    def test_usage_line_without_a_flag(self):
        errors = self.new_errors(("cli/src/main.rs", "  --no-session", "  --frob-only-in-help   Test\n  --no-session"))
        self.assertFlags(errors, "--frob-only-in-help", "przechwycone `agent --help` różni się")

    def test_hook_event(self):
        anchor = '"stop" | "notification"'
        self.assertUnassigned([("cli/src/hook.rs", anchor, '"frobevent" | ' + anchor)], "cli:hook frobevent")


class Settings(Repo):
    def schema_edit(self, change) -> tuple:
        path = self.root / "cli/src/settings.schema.json"
        schema = json.loads(path.read_text(encoding="utf-8"))
        change(schema["properties"])
        return ("cli/src/settings.schema.json", path.read_text(encoding="utf-8"), json.dumps(schema, indent="\t") + "\n")

    def test_top_level_setting(self):
        edit = self.schema_edit(lambda props: props.setdefault("frob_setting", {"type": "boolean"}))
        rust = ("cli/src/settings.rs", 'copy_on_select: own["copy_on_select"]', 'frob_setting: own["frob_setting"].as_bool(), copy_on_select: own["copy_on_select"]')
        self.assertUnassigned([edit, rust], "setting:frob_setting")

    def test_schema_only_setting_is_an_error(self):
        errors = self.new_errors(self.schema_edit(lambda props: props.setdefault("frob_unread", {"type": "boolean"})))
        self.assertFlags(errors, "ustawienie frob_unread jest w settings.schema.json, ale settings.rs go nie wymienia")

    def test_nested_setting(self):
        def change(props):
            props["accounts"].setdefault("properties", {})["frob_nested"] = {"type": "boolean"}

        self.assertUnassigned([self.schema_edit(change)], "setting:accounts.frob_nested")

    def test_enum_value(self):
        def change(props):
            props["speed"]["enum"].append("frobspeed")

        self.assertUnassigned([self.schema_edit(change)], "setting:speed=frobspeed")

    def test_settings_row(self):
        self.assertUnassigned([("cli/src/tui/settings_panels.rs", "enum Setting {", "enum Setting {\n    FrobRow,")], "settings-row:FrobRow")

    def test_project_key(self):
        anchor = "const PROJECT_KEYS: &[&str] = &["
        errors = self.new_errors(("cli/src/settings.rs", anchor, anchor + '\n    "frob_project",'))
        self.assertFlags(errors, "PROJECT_KEYS wymienia frob_project")

    def test_project_key_from_schema(self):
        edit = Settings.schema_edit(self, lambda props: props.setdefault("frob_shared", {"type": "boolean"}))
        rust = ("cli/src/settings.rs", 'copy_on_select: own["copy_on_select"]', 'frob_shared: own["frob_shared"].as_bool(), copy_on_select: own["copy_on_select"]')
        keys = ("cli/src/settings.rs", "const PROJECT_KEYS: &[&str] = &[", 'const PROJECT_KEYS: &[&str] = &[\n    "frob_shared",')
        self.assertUnassigned([edit, rust, keys], "setting:frob_shared", "setting-project:frob_shared")


class Tools(Repo):
    def tools_edit(self, change) -> tuple:
        path = self.root / "cli/src/tools/tools.json"
        tools = json.loads(path.read_text(encoding="utf-8"))
        change(tools)
        return ("cli/src/tools/tools.json", path.read_text(encoding="utf-8"), json.dumps(tools, indent=2, ensure_ascii=False) + "\n")

    def test_tool(self):
        edit = self.tools_edit(lambda tools: tools.append({"name": "Frob", "description": "x", "input_schema": {"type": "object", "properties": {"q": {"type": "string"}}}}))
        facts = ("cli/src/tools/mod.rs", '    Facts { name: "Read",', '    Facts { name: "Frob", asks: false, plan_blocked: false, changes_files: false, root_only: false, needs_ui: false },\n    Facts { name: "Read",')
        self.assertUnassigned([edit, facts], "tool:Frob", "toolparam:Frob.q")

    def test_tool_without_facts_is_an_error(self):
        errors = self.new_errors(self.tools_edit(lambda tools: tools.append({"name": "Frob", "description": "x", "input_schema": {"type": "object"}})))
        self.assertFlags(errors, "narzędzie Frob ma schemat, ale nie ma wpisu w FACTS")

    def test_tool_parameter_and_enum(self):
        def change(tools):
            read = next(tool for tool in tools if tool["name"] == "Read")
            read["input_schema"]["properties"]["frob"] = {"type": "string", "enum": ["a", "b"]}

        self.assertUnassigned([self.tools_edit(change)], "toolparam:Read.frob", "toolparam:Read.frob=a", "toolparam:Read.frob=b")


class Keys(Repo):
    def test_platform_hotkeys(self):
        anchor = '            ("!", "shell mode (run a bash command)"),'
        entries = """
            (if cfg!(windows) { "WinA" } else { "OtherA" }, "first"),
            (if cfg!(target_os = "macos") { "MacB" } else if cfg!(windows) { "WinB" } else { "OtherB" }, "second"),
"""
        self.assertUnassigned([("cli/src/tui/mod.rs", anchor, anchor + entries)],
                              "hotkey:OtherA ~ OtherA ~ Windows: WinA", "hotkey:MacB ~ OtherB ~ Windows: WinB")

    def test_hotkey(self):
        anchor = '            ("!", "shell mode (run a bash command)"),'
        errors = self.new_errors(("cli/src/tui/mod.rs", anchor, anchor + '\n            ("Ctrl+F9", "frob"),'))
        self.assertFlags(errors, "`hotkey:Ctrl+F9` nie ma wiersza", "przechwycone /hotkeys nie zgadza się")

    def test_key_binding(self):
        anchor = "            KeyCode::Char('l') if ctrl =>"
        self.assertUnassigned([("cli/src/tui/input.rs", anchor, "            KeyCode::Char('t') if ctrl => self.invalidate_screens(),\n" + anchor)], "key:Ctrl+T")


class PanelKeys(Repo):
    def test_new_key_in_a_panel(self):
        anchor = "            KeyCode::Char('p') => _ = run.paused.fetch_xor(true, std::sync::atomic::Ordering::Relaxed),"
        self.assertUnassigned([("cli/src/tui/workflow_panels.rs", anchor, anchor + "\n            KeyCode::Char('z') => {}")], "panelkey:workflow_panels.workflow_key Z")

    def test_key_compared_outside_an_arm(self):
        anchor = "    pub(super) fn info_key(&mut self, key: KeyEvent) {"
        line = "\n        if key.code == KeyCode::Char('q') && key.modifiers.contains(KeyModifiers::ALT) {\n            return;\n        }"
        self.assertUnassigned([("cli/src/tui/settings_info.rs", anchor, anchor + line)], "panelkey:settings_info.info_key Alt+Q")

    def test_new_panel_handler(self):
        handler = "\nimpl App {\n    fn frob_key(&mut self, code: KeyCode) {\n        match code {\n            KeyCode::Char('f') => {}\n            _ => {}\n        }\n    }\n}\n"
        self.assertUnassigned([("cli/src/tui/screens.rs", None, handler)], "panelkey:screens.frob_key F")

    def test_same_key_in_another_handler_of_the_file(self):
        # A key one handler has is still new in another: keys are per handler, not per file.
        anchor = "            KeyCode::Char('x') => runs[*index].stop(),"
        self.assertTrue((ROOT / "cli/src/tui/workflow_panels.rs").read_text(encoding="utf-8").count(anchor) == 1)
        # Drzewo CLI się zmienia: kotwicą jest blok od sygnatury `todos_key` do jej `match code {`, nie konkretne ramię.
        text = (ROOT / "cli/src/tui/session_panels.rs").read_text(encoding="utf-8")
        start = text.index("    pub(super) fn todos_key(")
        end = text.index("        match code {\n", start) + len("        match code {")
        self.assertNotIn("KeyCode::Char('x')", text[start : text.index("\n    }\n", start)])
        anchor = text[start:end]
        self.assertEqual(text.count(anchor), 1)
        self.assertUnassigned([("cli/src/tui/session_panels.rs", anchor, anchor + "\n            KeyCode::Char('x') => {}")], "panelkey:session_panels.todos_key X")

    def test_mouse_event(self):
        anchor = "            MouseEventKind::ScrollUp => self.git_sidebar.index = self.git_sidebar.index.saturating_sub(1),"
        self.assertUnassigned([("cli/src/tui/git_sidebar.rs", anchor, anchor + "\n            MouseEventKind::Down(MouseButton::Right) => {}")], "mouse:git_sidebar.git_sidebar_mouse Down(Right)")

    def test_ranges_and_alternatives(self):
        self.assertEqual(parity.key_names("Char('j' | 'l')"), ["J", "L"])
        self.assertEqual(parity.key_names("Char(c @ '1'..='9')"), ["1..9"])
        self.assertEqual(parity.key_names("Char(' ')"), ["Space"])
        self.assertEqual(parity.key_names("BackTab"), ["Shift+Tab"])


class Events(Repo):
    def test_agent_event(self):
        self.assertUnassigned([("cli/src/agent/mod.rs", "pub enum Event {", "pub enum Event {\n    FrobEvent,")], "event:FrobEvent")

    def test_transcript_item(self):
        self.assertUnassigned([("cli/src/tui/mod.rs", "enum Item {", "enum Item {\n    FrobItem,")], "item:FrobItem")

    def test_panel(self):
        self.assertUnassigned([("cli/src/tui/panels.rs", "pub(super) enum Panel {", "pub(super) enum Panel {\n    FrobPanel,")], "panel:FrobPanel")

    def test_journal_entry(self):
        anchor = 'session.append(&json!({"type": "checkpoints_reset"}))?;'
        self.assertUnassigned([("cli/src/agent/session.rs", anchor, 'session.append(&json!({"type": "frob_entry"}))?;\n        ' + anchor)], "journal:frob_entry")

    def test_headless_event(self):
        anchor = "fn headless_mode(agent: &mut Agent, prompt: &str, script: bool) -> Result<(), String> {"
        line = '\n    println!("{}", serde_json::json!({"type": "frob_line", "detail": 1}));'
        self.assertUnassigned([("cli/src/main.rs", anchor, anchor + line)], "headless:frob_line", "headless:frob_line.detail")


class Protocols(Repo):
    def test_terminal_wire_field(self):
        anchor = "fn from_terminal(id: u64, message: &Value) -> Option<Msg> {"
        self.assertUnassigned([("cli/src/tui/server.rs", anchor, anchor + '\n    let _ = message["frob"].as_str();')], "wire:frob")

    def test_window_control_method(self):
        anchor = 'match control["method"].as_str() {'
        self.assertUnassigned([("cli/src/tui/controls.rs", anchor, anchor + '\n            Some("frob") => self.window_command(client, text),')], "window:control.method=frob")

    def test_control_snapshot_fields_and_agent_extensions(self):
        source = "cli/src/tui/controls.rs"
        self.assertUnassigned(
            [
                (source, '"waitCommands":waiting', '"waitCommands":waiting,"frob":{"after":true}'),
                (source, '"configOptions": self.window_options()', '"configOptions": self.window_options(), "changed":true'),
            ],
            "window:update._meta.agent.frob", "window:update._meta.agent.frob.after", "window:update.changed",
        )

    def test_attachment_fields_and_question_offer(self):
        self.assertUnassigned(
            [
                ("cli/src/tui/ask/uploads.rs", 'control["size"]', 'control["frobFile"]'),
                ("cli/src/tui/stream.rs", '"maxTotalBytes":target.limit()', '"maxTotalBytes":target.limit(),"frobQuota":true'),
            ],
            "window:control.frobFile", "window:request.params.requestedSchema._meta.agent.questionAttachments.frobQuota",
        )

    def test_window_record_field(self):
        anchor = 'start["attachments"] = json!(attachments);'
        self.assertUnassigned([("cli/src/tui/stream.rs", anchor, anchor + ' start["frob"] = json!({"depth": 1});')], "window:turn=start.frob", "window:turn=start.frob.depth")

    def test_plugin_status_snapshot_fields(self):
        source = "cli/src/tui/controls/status.rs"
        self.assertUnassigned(
            [
                (source, '"plugin":plugin', '"plugin":plugin,"frob":true'),
                (source, '"tone":tone', '"tone":tone,"frobTone":true'),
                (source, '"label":label', '"label":label,"frobLabel":{"value":true}'),
            ],
            "window:plugin_status.frob", "window:plugin_status.parts.frobTone",
            "window:plugin_status.labels.frobLabel", "window:plugin_status.labels.frobLabel.value",
        )

    def test_tailnet_request(self):
        anchor = "fn answer(home: &Path, device: &str, request: &Value) -> Result<Answer, String> {"
        self.assertUnassigned([("cli/src/tailnet.rs", anchor, anchor + '\n    if request["frob"] == true {\n        return Err(String::new());\n    }')], "tailnet:frob")

    def test_acp_method(self):
        self.assertUnassigned([("cli/src/acp.rs", None, '\nconst FROB_METHOD: &str = "session/frob";\n')], "acp:session/frob")

    def test_acp_update_kind_and_field(self):
        anchor = '"sessionUpdate": "usage_update", "used": used,'
        self.assertUnassigned([("cli/src/acp.rs", anchor, anchor + ' "frob": 1,')], "acp-update:usage_update.frob", "window:update.frob")

    def test_acp_update_field_set_later(self):
        anchor = 'update["cost"] = json!({"amount": cost, "currency": "USD"});'
        self.assertUnassigned([("cli/src/acp.rs", anchor, anchor + ' update["frob"] = json!({"depth": 1});')], "acp-update:usage_update.frob", "acp-update:usage_update.frob.depth", "window:update.frob", "window:update.frob.depth")


class Plugins(Repo):
    def test_plugin_event(self):
        anchor = 'self.plugins.event(json!({"type": "session_start", "context": self.plugin_context()}));'
        event = 'self.plugins.event(json!({"type": "frob_event", "context": self.plugin_context(), "extra": 1}));\n        '
        self.assertUnassigned([("cli/src/agent/session.rs", anchor, event + anchor)], "plugin-event:frob_event", "plugin-event:frob_event.extra")

    def test_manifest_field(self):
        anchor = 'let command: Vec<String> = json["command"]'
        self.assertUnassigned([("cli/src/plugins.rs", anchor, 'let _frob = json["frobField"].as_str();\n    ' + anchor)], "plugin-manifest:frobField")

    def test_bundled_plugin_command(self):
        path = self.root / "plugins/usagefleet/plugin.json"
        manifest = json.loads(path.read_text(encoding="utf-8"))
        manifest.setdefault("commands", []).append({"name": "frobcmd", "description": "x"})
        edit = ("plugins/usagefleet/plugin.json", path.read_text(encoding="utf-8"), json.dumps(manifest, indent="\t") + "\n")
        self.assertUnassigned([edit], "plugin-bundled:usagefleet/frobcmd")


class Providers(Repo):
    def test_provider(self):
        self.assertUnassigned([("cli/src/api/models.rs", '["anthropic", "openai-codex",', '["anthropic", "frobai", "openai-codex",')], "provider:frobai")

    def test_preset_and_its_key(self):
        anchor = '    Preset { name: "lmstudio",'
        preset = '    Preset { name: "frobai", base_url: "https://frob.example/v1", api_key_env: "FROBAI_API_KEY" },\n'
        self.assertUnassigned([("cli/src/api/models.rs", anchor, preset + anchor)], "preset:frobai", "env:FROBAI_API_KEY")

    def test_login_method(self):
        anchor = '            Method::Grok => "Grok (SuperGrok or X Premium+)",'
        self.assertUnassigned([("cli/src/tui/login.rs", anchor, anchor + '\n            Method::Frob => "Frob",')], "login:Frob")

    def test_ui_block_node(self):
        anchor = '    if let Some(values) = node.get("spark") {'
        self.assertUnassigned([("cli/src/tui/ui_block.rs", anchor, '    if let Some(_) = node.get("frobnode") {\n        return Ok(Vec::new());\n    }\n' + anchor)], "uiblock:frobnode")


class Env(Repo):
    def test_literal(self):
        self.assertUnassigned([("cli/src/main.rs", "fn main() {", 'fn main() {\n    let _ = std::env::var("FROB_URL");')], "env:FROB_URL")

    def test_const(self):
        edits = [("cli/src/main.rs", "fn main() {", 'const FROB_ENV: &str = "FROB_CONST";\nfn main() {\n    let _ = std::env::var_os(FROB_ENV);')]
        self.assertUnassigned(edits, "env:FROB_CONST")

    def test_reader_closure(self):
        anchor = 'anthropic_base: base("ANTHROPIC_BASE_URL", ANTHROPIC_API),'
        self.assertUnassigned([("cli/src/api/mod.rs", anchor, anchor + '\n            frob_base: base("FROB_BASE_URL", "x"),')], "env:FROB_BASE_URL")

    def test_fn_parameter(self):
        anchor = 'let (Some(session), Some(block)) = (env("REX_SESSION"), env("REX_BLOCK"))'
        self.assertUnassigned([("cli/src/agent/prompt.rs", anchor, 'let _ = env("REX_FROB");\n    ' + anchor)], "env:REX_FROB")

    def test_array(self):
        self.assertUnassigned([("cli/src/update.rs", '["GH_TOKEN", "GITHUB_TOKEN"]', '["GH_TOKEN", "GITHUB_TOKEN", "FROB_TOKEN"]')], "env:FROB_TOKEN")

    def test_env_readers(self):
        code = """
fn quota(key: &str, default: usize) { std::env::var(key); }
fn terminal(get: impl Fn(&str) -> Option<String>) { get("FROB_TERM"); }
fn probe() {
    quota("FROB_QUOTA", 1);
    for var in ["FROB_EDITOR", "FROB_VISUAL"] {
        std::env::var(var);
    }
    let read = |name: &str| std::env::var(name).ok();
    terminal(read);
}
"""
        self.assertUnassigned([("cli/src/main.rs", None, code)], "env:FROB_QUOTA", "env:FROB_TERM", "env:FROB_EDITOR", "env:FROB_VISUAL")

    def test_terminal_var(self):
        text = (ROOT / "cli/src/tui/notify.rs").read_text(encoding="utf-8")
        m = re.search(r'TERMINAL_VARS[^=]*=\s*\[\s*"(\w+)"', text)
        self.assertIsNotNone(m)
        self.assertUnassigned([("cli/src/tui/notify.rs", f'"{m.group(1)}"', f'"FROB_TERM", "{m.group(1)}"')], "env:FROB_TERM")

    def test_unresolved_read_is_an_error(self):
        errors = self.new_errors(("cli/src/main.rs", "fn main() {", "fn main() {\n    let frob_name = String::new();\n    let _ = std::env::var(&frob_name);"))
        self.assertFlags(errors, "nie wiem, jakie zmienne czyta env::var(frob_name)")

    def test_unknown_const_is_an_error(self):
        errors = self.new_errors(("cli/src/main.rs", "fn main() {", "fn main() {\n    let _ = std::env::var(NOT_A_CONST);"))
        self.assertFlags(errors, "nie znam wartości stałej NOT_A_CONST")

    def test_stale_dynamic_entry(self):
        errors = self.new_errors(("cli/src/mcp/config.rs", "&|key| std::env::var(key).ok()", "&|key| crate::frob(key)"))
        self.assertFlags(errors, "ENV_DYNAMIC w ade/scripts/parity.py wymienia cli/src/mcp/config.rs")

    def test_test_code_is_ignored(self):
        edit = ("cli/src/main.rs", None, '\n#[cfg(test)]\nmod frob_tests {\n    fn f() {\n        let _ = std::env::var("FROB_ONLY_IN_TESTS");\n    }\n}\n')
        self.assertEqual(self.new_errors(edit), [])


class Docs(Repo):
    def test_heading(self):
        self.assertUnassigned([("docs/features.md", None, "\n## Frob section\n\nText.\n")], "doc:docs/features.md#frob-section")

    def test_bold_bullet(self):
        self.assertUnassigned([("docs/features.md", None, "\n- **Frob bullet**: text.\n")], "doc:docs/features.md@frob-bullet")

    def test_heading_in_a_code_fence_is_not_a_section(self):
        self.assertEqual(self.new_errors(("docs/features.md", None, "\n```md\n## Not a section\n```\n")), [])

    def test_removed_skip_entry(self):
        errors = self.new_errors(("README.md", "## License", "## Licence"))
        self.assertFlags(errors, "DOC_SKIP w ade/scripts/parity.py wymienia doc:README.md#license", "`doc:README.md#licence` nie ma wiersza")


class Table(Repo):
    ROW = "| ZZZ-01 | T3 Code, test | Czynność testowa daje wynik testowy. Brzegowe: pusty wynik. | Nowa sesja | do sprawdzenia | do uzupełnienia |"

    def table_errors(self, *edits: tuple) -> list[str]:
        # Appended rows change the per-section summary; its own test covers that.
        return [e for e in self.new_errors(*edits, live=False) if parity.SUMMARY_STALE not in e]

    def append_rows(self, *rows: str) -> tuple:
        header = " | ".join(parity.HEADER)
        return (parity.TABLE, None, "\n\n| " + header + " |\n|---|---|---|---|---|---|\n" + "\n".join(rows) + "\n")

    def test_manual_row_without_keys_is_fine(self):
        self.assertEqual(self.table_errors(self.append_rows(self.ROW)), [])

    def test_duplicate_id(self):
        self.assertFlags(self.table_errors(self.append_rows(self.ROW, self.ROW)), "ID ZZZ-01 powtarza wiersz")

    def test_bad_id(self):
        self.assertFlags(self.table_errors(self.append_rows(self.ROW.replace("ZZZ-01", "zzz-1"))), "nie ma postaci OBSZAR-NN")

    def test_bad_state(self):
        self.assertFlags(self.table_errors(self.append_rows(self.ROW.replace("do sprawdzenia", "gotowe"))), "ma stan 'gotowe'")

    def test_empty_column(self):
        self.assertFlags(self.table_errors(self.append_rows(self.ROW.replace("Nowa sesja", "—"))), "pustą kolumnę Miejsce w Agencie")

    def test_wrong_column_count(self):
        self.assertFlags(self.table_errors(self.append_rows(self.ROW + " extra |")), "7 kolumn zamiast 6")

    def test_escaped_pipe_is_one_cell(self):
        self.assertEqual(self.table_errors(self.append_rows(self.ROW.replace("wynik testowy", r"wynik a \| b"))), [])

    def test_wrong_header(self):
        header = "| ID | Zrodlo | Czynność i oczekiwany wynik | Miejsce w Agencie | Stan | Dowód |\n|---|---|---|---|---|---|\n"
        self.assertFlags(self.table_errors((parity.TABLE, None, "\n\n" + header + self.ROW + "\n")), "nagłówek tabeli inny niż")

    def test_row_under_another_header(self):
        header = "| Id | Źródło | Czynność i oczekiwany wynik | Miejsce w Agencie | Stan | Dowód |\n|---|---|---|---|---|---|\n"
        self.assertFlags(self.table_errors((parity.TABLE, None, "\n\n" + header + self.ROW + "\n")), "wiersz ZZZ-01 poza tabelą")

    def test_unknown_kind(self):
        self.assertFlags(self.table_errors(self.append_rows(self.ROW.replace("T3 Code, test", "CLI: `frobkind:x`"))), "klucz nieznanego rodzaju `frobkind:x`")

    def test_key_not_in_code(self):
        self.assertFlags(self.table_errors(self.append_rows(self.ROW.replace("T3 Code, test", "CLI: `cmd:{btw,frobgone}`"))), "`cmd:frobgone`, którego nie ma w kodzie")

    def test_missing_repo_path(self):
        self.assertFlags(self.table_errors(self.append_rows(self.ROW.replace("T3 Code, test", "CLI: `cli/src/frob.rs`"))), "nieistniejący plik `cli/src/frob.rs`")

    def test_skipped_doc_claimed(self):
        self.assertFlags(self.table_errors(self.append_rows(self.ROW.replace("T3 Code, test", "CLI: `doc:README.md#license`"))), "jest w DOC_SKIP i jednocześnie w wierszu")

    def test_required_rows(self):
        text = (self.root / parity.TABLE).read_text(encoding="utf-8")
        line = next(line for line in text.splitlines() if line.startswith("| GIT-01 |"))
        self.assertFlags(self.table_errors((parity.TABLE, line, line.replace("GIT-01", "GIT-99"))), "brak wymaganego wiersza GIT-01")

    def test_edge_case_is_required_outside_cli_rows(self):
        self.assertFlags(self.table_errors(self.append_rows(self.ROW.replace(" Brzegowe: pusty wynik.", ""))), "nie opisuje przypadku brzegowego")
        cli = self.ROW.replace("T3 Code, test", "CLI, test").replace(" Brzegowe: pusty wynik.", "")
        self.assertEqual(self.table_errors(self.append_rows(cli)), [])

    def test_t3_segment_is_not_this_repository(self):
        # T3 Code's docs/ and kind-like identifiers belong to T3 Code: no repository path or CLI key errors.
        row = self.ROW.replace("T3 Code, test", "T3 Code: `docs/user/frob.md`, `action:frob`; alias: `T3-001`")
        self.assertEqual(self.table_errors(self.append_rows(row)), [])
        row = self.ROW.replace("T3 Code, test", "CLI: `docs/user/frob.md`")
        self.assertFlags(self.table_errors(self.append_rows(row)), "nieistniejący plik `docs/user/frob.md`")

    def test_bad_alias(self):
        row = self.ROW.replace("T3 Code, test", "T3 Code: `x.ts`; alias: `T3-999`, `frob`, `sessions.md:SES-98`")
        self.assertFlags(self.table_errors(self.append_rows(row)), "alias `T3-999`, którego nie ma", "alias `frob`, który nie jest ID", "nie definiuje SES-98")

    def test_register_row_needs_a_main_row(self):
        text = (self.root / parity.TABLE).read_text(encoding="utf-8")
        line = next(line for line in text.splitlines() if "`ADE-083`" in line)
        self.assertFlags(self.table_errors((parity.TABLE, line, line.replace("`ADE-083`", "`ADE-082`"))), "ADE-083 nie ma wiersza")

    def test_id_of_another_evidence_file_needs_a_row(self):
        edit = (f"{parity.EVIDENCE}/sessions.md", None, "\n- SES-98. Nowy warunek okna.\n")
        self.assertFlags(self.table_errors(edit), "SES-98 nie ma wiersza")
        row = self.ROW.replace("T3 Code, test", "`plans/ade-t3-evidence/sessions.md`; alias: `sessions.md:SES-98`")
        self.assertEqual(self.table_errors(edit, self.append_rows(row)), [])

    def test_reserved_row_cites_its_file(self):
        text = (self.root / parity.TABLE).read_text(encoding="utf-8")
        line = next(line for line in text.splitlines() if line.startswith("| WIN-106 |"))
        self.assertFlags(self.table_errors((parity.TABLE, line, line.replace("window-ui.md", "window-controls.md"))), "zarezerwowany wiersz WIN-106 nie cytuje")

    def test_summary_goes_stale(self):
        self.assertFlags(self.new_errors(self.append_rows(self.ROW), live=False), parity.SUMMARY_STALE)

    def test_release_gate(self):
        rows = parity.check(self.root, live=False)[2]
        gate = parity.release_errors(rows)
        self.assertTrue(gate and all("wydanie wymaga" in e for e in gate))
        done = [parity.Row(1, "ZZZ-01", "CLI", "a", "b", parity.VERIFIED, "x"), parity.Row(2, "ZZZ-02", "T3 Code", "a", "b", parity.EXCLUDED, "x"),
                parity.Row(3, "ZZZ-03", "T3 Code", "a", "b", parity.DECLINED, "x")]
        self.assertEqual(parity.release_errors(done), [])

    def test_counts_go_stale(self):
        text = (self.root / parity.TABLE).read_text(encoding="utf-8")
        line = re.search(r"^\| razem \| wszystkie klucze \| (\d+) \|$", text, re.M)
        self.assertIsNotNone(line)
        errors = self.table_errors((parity.TABLE, line.group(0), line.group(0).replace(line.group(1), str(int(line.group(1)) + 1))))
        self.assertFlags(errors, "liczności rejestrów są nieaktualne")


class Verified(Repo):
    GOOD = "- Wiersze: ZZY-01, ZZZ-01\n- Data: 2026-12-20\n- Rewizja: abc\n- Test: ade/web/e2e/app.e2e.ts\n- Wynik: przeszedł\n"

    def verified(self, evidence: str) -> str:
        return f"| ZZZ-01 | T3 Code, test | Czynność testowa daje wynik testowy. Brzegowe: brak. | Nowa sesja | zweryfikowane | {evidence} |"

    def errors_with(self, row: str, *files: tuple) -> list[str]:
        header = " | ".join(parity.HEADER)
        table = (parity.TABLE, None, "\n\n| " + header + " |\n|---|---|---|---|---|---|\n" + row + "\n")
        return [e for e in self.new_errors(table, *files, live=False) if parity.SUMMARY_STALE not in e]

    def evidence_file(self, text: str) -> tuple:
        return (f"{parity.EVIDENCE}/test-ZZZ-01.md", None, text)

    def test_placeholder(self):
        self.assertFlags(self.errors_with(self.verified("do uzupełnienia")), "zweryfikowany bez dowodu")

    def test_missing_file(self):
        self.assertFlags(self.errors_with(self.verified("`plans/ade-t3-evidence/nope-ZZZ-01.md`")), "nie istnieje")

    def test_source_file_is_no_evidence(self):
        self.assertFlags(self.errors_with(self.verified("`cli/src/main.rs`")), "zweryfikowany bez dowodu w")

    def test_url_alone_is_no_evidence(self):
        self.assertFlags(self.errors_with(self.verified("https://example.com/run/1")), "zweryfikowany bez dowodu w")

    def test_file_without_the_row(self):
        evidence = self.evidence_file("# Dowód\n\n- Data: 2026-12-20\n- Rewizja: abc\n")
        self.assertFlags(self.errors_with(self.verified("`plans/ade-t3-evidence/test-ZZZ-01.md`"), evidence), "nie zawiera linii `Wiersz: ZZZ-01`")

    def test_id_mentioned_but_not_declared(self):
        # Another evidence file may use the same ID for its own check; only a `Wiersz:` line ties it to this table.
        evidence = self.evidence_file("# Dowód\n\nZZZ-01 oznacza tu inny przypadek.\n- Data: 2026-12-20\n- Rewizja: abc\n")
        self.assertFlags(self.errors_with(self.verified("`plans/ade-t3-evidence/test-ZZZ-01.md`"), evidence), "nie zawiera linii `Wiersz: ZZZ-01`")

    def test_id_prefix_does_not_count(self):
        evidence = self.evidence_file("- Wiersz: ZZZ-010\n- Data: 2026-12-20\n- Rewizja: abc\n")
        self.assertFlags(self.errors_with(self.verified("`plans/ade-t3-evidence/test-ZZZ-01.md`"), evidence), "nie zawiera linii `Wiersz: ZZZ-01`")

    def test_file_without_date_and_revision(self):
        evidence = self.evidence_file("- Wiersz: ZZZ-01\n")
        self.assertFlags(self.errors_with(self.verified("`plans/ade-t3-evidence/test-ZZZ-01.md`"), evidence), "linii `Data:`, `Rewizja:`, `Wynik:`, `Test:` albo `Porównanie:`")

    def test_result_and_test_are_required(self):
        evidence = self.evidence_file("- Wiersz: ZZZ-01\n- Data: 2026-12-20\n- Rewizja: abc\n")
        self.assertFlags(self.errors_with(self.verified("`plans/ade-t3-evidence/test-ZZZ-01.md`"), evidence), "`Wynik:`, `Test:` albo `Porównanie:`")

    def test_section_of_a_shared_file(self):
        shared = (f"{parity.EVIDENCE}/test-shared.md", None, "# Dowody\n\n## Okno ZZZ\n\n" + self.GOOD + "\n## Inny\n\n- Wiersz: ZZX-01\n")
        self.assertEqual(self.errors_with(self.verified("`plans/ade-t3-evidence/test-shared.md#okno-zzz`"), shared), [])
        self.assertFlags(self.errors_with(self.verified("`plans/ade-t3-evidence/test-shared.md#inny`"), shared), "nie zawiera linii `Wiersz: ZZZ-01`")
        self.assertFlags(self.errors_with(self.verified("`plans/ade-t3-evidence/test-shared.md#brak`"), shared), "nie ma sekcji #brak")

    def test_good_evidence(self):
        evidence = self.evidence_file("# Dowód\n\n" + self.GOOD)
        row = self.verified("[zrzut](ade-t3-evidence/test-ZZZ-01.md), `plans/ade-t3-evidence/test-ZZZ-01.md`")
        self.assertEqual(self.errors_with(row, evidence), [])

    def test_excluded_needs_connect(self):
        row = "| ZZZ-01 | T3 Code, test | Czynność testowa | Nowa sesja | wyłączone ze względu na T3 Connect | zależy od chmury |"
        self.assertFlags(self.errors_with(row), "wyłączony bez wskazania zależności od T3 Connect")
        row = "| ZZZ-01 | T3 Code, test | Czynność testowa | Nowa sesja | wyłączone ze względu na T3 Connect | wymaga konta T3 Connect |"
        self.assertFlags(self.errors_with(row), "bez wskazania kodu T3 Connect")
        row = "| ZZZ-01 | T3 Code, test | Czynność testowa | Nowa sesja | wyłączone ze względu na T3 Connect | wymaga konta T3 Connect (`apps/server/src/cloud/CloudLink.ts`) |"
        self.assertEqual(self.errors_with(row), [])

    def test_declined_needs_the_date_of_the_decision(self):
        row = "| ZZZ-01 | T3 Code, test | Czynność testowa. Brzegowe: brak. | Nowa sesja | wyłączone decyzją właściciela | {} |"
        self.assertFlags(self.errors_with(row.format("nie robimy")), "wyłączony bez daty decyzji")
        self.assertEqual(self.errors_with(row.format("Decyzja właściciela z 2026-12-22: tylko macOS.")), [])

    def test_in_scope_feature_cannot_be_excluded(self):
        ev = "wymaga T3 Connect (`apps/server/src/cloud/CloudLink.ts`)"
        row = f"| ZZZ-01 | CLI: `cli:connect` | Połączenie z hostem | Sesja | wyłączone ze względu na T3 Connect | {ev} |"
        self.assertFlags(self.errors_with(row), "wyklucza funkcję w zakresie planu", "`cli:connect`")
        row = f"| ZZZ-01 | T3 Code, test | Parowanie przez Tailscale. Brzegowe: brak. | Sesja | wyłączone ze względu na T3 Connect | {ev} |"
        self.assertFlags(self.errors_with(row), "wyklucza funkcję w zakresie planu")

    def test_blocked_needs_a_reason(self):
        row = "| ZZZ-01 | T3 Code, test | Czynność testowa | Nowa sesja | zablokowane | do uzupełnienia |"
        self.assertFlags(self.errors_with(row), "wymaga uzasadnienia")


class T3Sources(unittest.TestCase):
    def test_paths_and_identifiers(self):
        with tempfile.TemporaryDirectory(prefix="parity-t3-") as tmp:
            root = Path(tmp)
            (root / "apps/web/src").mkdir(parents=True)
            (root / "apps/web/src/composer.tsx").write_text("export const sendShortcut = composerStash;\n", encoding="utf-8")
            (root / "docs/user").mkdir(parents=True)
            (root / "docs/user/composer.md").write_text("# Composer\n", encoding="utf-8")
            (root / "node_modules/x").mkdir(parents=True)
            (root / "node_modules/x/hidden.ts").write_text("export const hiddenOnly = 1;\n", encoding="utf-8")
            tree = parity.T3Tree(root)
            for path in ("composer.tsx", "src/composer.tsx", "apps/web/src/composer.tsx", "docs/user/composer.md", "apps/web", "apps/web/*", "docs/user/*.md", "composer.tsx:12"):
                self.assertTrue(tree.has_path(path), path)
            for path in ("frob.tsx", "web/src/frob.ts", "hidden.ts"):
                self.assertFalse(tree.has_path(path), path)
            self.assertTrue(tree.has_ident("sendShortcut"))
            self.assertTrue(tree.has_ident("composerStash.sendShortcut"))
            self.assertFalse(tree.has_ident("hiddenOnly"))
            rows = [parity.Row(7, "ZZZ-01", "T3 Code: `composer.tsx` (`sendShortcut`), `frob.tsx`, `noSuchIdent`, `mod+shift+k`", "a", "b", "do sprawdzenia", "-")]
            rows[0].t3 = parity.backticked(rows[0].source)
            errors: list[str] = []
            parity.check_t3(rows, tree, errors)
            self.assertEqual(len(errors), 2, errors)
            self.assertTrue(any("`frob.tsx`" in e for e in errors) and any("`noSuchIdent`" in e for e in errors))

    def test_segments(self):
        self.assertEqual(
            parity.segments("CLI: `cmd:help`; T3 Code: `a.ts` (`x;y`); alias: `T3-001`"),
            [("agent", "CLI: `cmd:help`"), ("t3", "T3 Code: `a.ts` (`x;y`)"), ("alias", "alias: `T3-001`")],
        )


class LiveCaptures(Repo):
    def test_slash_help_count_edited(self):
        path = f"{parity.EVIDENCE}/cli-tui.md"
        count = len(parity.help_names(self.root))
        errors = self.new_errors((path, f"ℹ help: {count} commands", "ℹ help: 1 commands"))
        self.assertFlags(errors, "przechwycone /help nie zgadza się")

    def test_help_capture_edited(self):
        path = f"{parity.EVIDENCE}/cli-help.md"
        errors = self.new_errors((path, "  --no-session", "  --no-sessions"))
        self.assertFlags(errors, "przechwycone `agent --help` różni się")

    def test_hotkeys_capture_edited(self):
        path = f"{parity.EVIDENCE}/cli-tui.md"
        errors = self.new_errors((path, "    Ctrl+L ", "    Ctrl+Shift+L "))
        self.assertFlags(errors, "przechwycone /hotkeys nie zgadza się")

    def test_missing_capture(self):
        errors = self.new_errors((f"{parity.EVIDENCE}/cli-tui.md", "", None))
        self.assertFlags(errors, "brak dowodu; uruchom")


class Units(unittest.TestCase):
    def test_expand(self):
        self.assertEqual(parity.expand("a:{x,y}.{p,q}"), ["a:x.p", "a:x.q", "a:y.p", "a:y.q"])
        self.assertEqual(parity.expand("cmd:btw"), ["cmd:btw"])

    def test_split_cells(self):
        self.assertEqual(parity.split_cells(r"| a | b \| c | d |"), ["a", "b | c", "d"])

    def test_slug(self):
        self.assertEqual(parity.slug("`.agents/edit-hooks.json`"), "agentsedit-hooksjson")
        self.assertEqual(parity.slug("Anthropic: `GET https://x.y/v1`"), "anthropic-get-httpsxyv1")

    def test_usage_name(self):
        self.assertEqual(parity.usage_name("  -p, --print [prompt]       Print the answer"), "-p, --print [prompt]")
        self.assertEqual(parity.usage_name("  service install [--on host] Run the listener"), "service install [--on host]")

    def test_parse_help_and_hotkeys(self):
        help_text = "ℹ help: 2 commands\n  /help           Show\n  /skill:<name>   run a skill\n                  ~/.agents/x continues\n"
        self.assertEqual(parity.parse_slash_help(help_text), ["help", "skill:<name>"])
        hotkeys = "ℹ hotkeys\n  Stop\n    Esc                          close\n    Ctrl+C Ctrl+C                quit\n"
        self.assertEqual(parity.parse_hotkeys(hotkeys), ["Esc", "Ctrl+C Ctrl+C"])

    def test_lexer(self):
        source = textwrap.dedent(
            r'''
            // "commented out"
            /* outer /* "nested" */ still comment */
            fn f<'a>(x: &'a str) -> char {
                let a = "one \" two";
                let b = r#"raw "quoted" text"#;
                let c = '"';
                '{'
            }
            #[cfg(test)]
            mod tests {
                fn g() { let _ = "test only"; }
            }
            '''
        )
        rf = parity.RustFile("x.rs", source)
        self.assertEqual([s[2] for s in rf.strings], ['one " two', 'raw "quoted" text'])
        self.assertNotIn("commented out", rf.code)
        self.assertNotIn("test only", rf.code)
        body = rf.fn_body("f")
        self.assertEqual(rf.text[body[1]], "}")
        self.assertIn("let c", rf.text[body[0] : body[1]])

    def test_evidence_scope(self):
        text = "# A\n\n## Okno: pasek `x`\n\nWiersz: Q-01\n### Szczegóły\nData: 1\n## B\nWiersz: Q-02\n"
        self.assertEqual(parity.evidence_scope(text, "okno-pasek-x"), "\nWiersz: Q-01\n### Szczegóły\nData: 1")
        self.assertIsNone(parity.evidence_scope(text, "c"))
        self.assertEqual(parity.evidence_scope(text, ""), text)

    def test_counts_block_round_trip(self):
        surfaces, _ = parity.extract(ROOT)
        block = "<!-- parity:counts -->\n" + parity.counts_table(surfaces, ROOT) + "\n<!-- /parity:counts -->"
        errors: list[str] = []
        parity.check_counts(block, surfaces, ROOT, errors)
        self.assertEqual(errors, [])


class LiveTree(unittest.TestCase):
    def test_working_tree(self):
        errors = parity.check(ROOT)[0]
        self.assertEqual(errors, [], "python3 ade/scripts/parity.py reports:\n" + "\n".join(errors))


if __name__ == "__main__":
    unittest.main()
