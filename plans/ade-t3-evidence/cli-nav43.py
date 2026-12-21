"""Run from a private scratch directory alongside src/ on Studio."""
import json
from pathlib import Path
import runpy
import subprocess
import tempfile
import time

src = Path("../src").resolve()
binary = src / "cli/target/debug/agent"
Terminal = runpy.run_path(str(src / "plans/ade-t3-evidence/cli-pty.py"))["Terminal"]

with tempfile.TemporaryDirectory(dir=".") as scratch:
    home = Path(scratch).resolve()
    project = home / "project"
    project.mkdir()
    root = home / ".agents"
    root.mkdir()
    (root / "settings.json").write_text(json.dumps({
        "trusted_projects": [str(project)], "update_channel": "off",
    }))
    env = dict(HOME=str(home), TMPDIR=str(home), PATH="/usr/bin:/bin", TERM="xterm-256color",
               SHELL="/bin/sh", LANG="en_US.UTF-8", OLLAMA_BASE_URL="http://127.0.0.1:1/v1")

    def cli(*args, stdin=""):
        return subprocess.run([binary, *args], cwd=project, env=env, input=stdin,
                              capture_output=True, text=True, timeout=8)

    for arg in ("msg", "-p", "--json", "--headless", "-c", "-r"):
        result = cli("acp", arg)
        assert result.returncode == 2 and not result.stdout and "acp opens" in result.stderr, result
    print("PASS six ACP validation failures")
    for args, message in [((), "No saved account. Use /login."), (("--oops",), "Usage: agent doctor")]:
        result = cli("doctor", *args)
        assert result.returncode == 1 and message in result.stderr, result
    print("PASS doctor without accounts and with invalid flag")
    for terminal in (False, True):
        request = {"jsonrpc": "2.0", "id": 1, "method": "initialize",
                   "params": {"protocolVersion": 1, "clientCapabilities": {"auth": {"terminal": terminal}}}}
        result = cli("acp", stdin=json.dumps(request) + "\n")
        assert result.returncode == 0, result
        reply = json.loads(result.stdout)
        assert reply["id"] == 1
        methods = reply["result"]["authMethods"]
        if terminal:
            assert methods[0]["type"] == "terminal" and methods[0]["args"] == ["--login"]
        else:
            assert not methods
    print("PASS ACP terminal login negotiation")
    with Terminal(binary, env, project, "acp", *methods[0]["args"]) as pane:
        pane.until("Account (subscription)")
        pane.send("\x1b")
        time.sleep(0.2)
        pane.send("/quit\r")
        pane.exit()
    assert not (root / "accounts.json").exists()
    print("PASS ACP login in PTY and quit without account")
