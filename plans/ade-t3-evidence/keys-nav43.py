"""Run with python3 -B keys-nav43.py /absolute/path/to/agent on Studio."""
import contextlib
import hashlib
import http.server
import json
from pathlib import Path
import runpy
import sys
import tempfile
import threading
import time

fixture = runpy.run_path(str(Path(__file__).with_name("cli-pty.py")))


def exercise(binary, home, api):
    root, project = home / ".agents", home / "project"
    root.mkdir()
    project.mkdir()
    (root / "accounts.json").write_text(json.dumps({"anthropic": [{"type": "api_key", "key": "sk-fixture", "name": "fixture"}]}))
    (root / "settings.json").write_text(json.dumps({"trusted_projects": [str(project.resolve())]}))
    env = dict(HOME=str(home), TERM="xterm-256color", PATH="/usr/bin:/bin", SHELL="/bin/sh",
               LANG="en_US.UTF-8", OLLAMA_BASE_URL="http://127.0.0.1:1/v1",
               ANTHROPIC_BASE_URL=f"http://127.0.0.1:{api.server_port}")

    def terminal():
        return fixture["Terminal"](binary, env, project, "--on", "local", "--model", "claude-sonnet-9", "Open orchard")

    def check(pane, expected):
        request = fixture["REQUESTS"].get(timeout=15)
        content = request["messages"][-1]["content"]
        if isinstance(content, list):
            content = content[-1]["text"]
        assert content == expected, (content, expected)
        pane.until("Studio fixture reply.", offset=offset)
        time.sleep(0.15)

    try:
        with terminal() as pane:
            offset = 0
            check(pane, "Open orchard")
            offset = len(pane.output)
            pane.send("\x0c")
            pane.until("Open orchard", offset=offset)
            print("PASS KEY-22 transcript after Ctrl+L")
            pane.send("?")
            pane.until("toggle shortcuts", offset=len(pane.output))
            pane.send("?")
            pane.until("? for shortcuts", offset=len(pane.output))
            for name, keys, expected in [
                ("KEY-19 KEY-20", ["Pear", "\x04", "?"], "Pear?"),
                ("KEY-10", ["pear", "\x01", "red ", "\x05", " tree"], "red pear tree"),
                ("KEY-11", ["one two", "\x1bb", "new ", "\x1bf", "."], "one new two."),
                ("KEY-12", ["keep first second", "\x17", "\x08", "last"], "keep last"),
                ("KEY-13", ["old end", "\x1bb", "\x15", "new " , "\x01", "start "], "start new end"),
                ("KEY-14", ["keep discard", "\x1bb", "\x0b", "end"], "keep end"),
                ("KEY-15", ["ż🍐ab", "\x1b[D", "\x1b[D", "\x7f", "\x1b[3~", "\x1b[C", "!"], "żb!"),
                ("KEY-09", ["keep remove", "\x17", "\x1a"], "keep remove"),
            ]:
                offset = len(pane.output)
                for key in keys:
                    pane.send(key)
                    time.sleep(0.09)
                pane.send("\r")
                check(pane, expected)
                print("PASS", name, expected)
            pane.send("\x04")
            pane.exit()
            print("PASS KEY-19 empty")
        with terminal() as pane:
            offset = 0
            check(pane, "Open orchard")
            pane.send("\x03")
            pane.until("Press Ctrl+C again to exit")
            pane.send("\x03")
            pane.exit()
            print("PASS KEY-18")
    finally:
        for path in (root / "serve").glob("*.sock"):
            with contextlib.suppress(OSError):
                fixture["command"](path, "/quit")


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Assertions required")
    binary = Path(sys.argv[1]).resolve(strict=True)
    print(hashlib.sha256(binary.read_bytes()).hexdigest())
    with tempfile.TemporaryDirectory(prefix="ade-t3-6517-keys43-", dir="/tmp") as work, \
            http.server.ThreadingHTTPServer(("127.0.0.1", 0), fixture["Model"]) as api:
        threading.Thread(target=api.serve_forever, daemon=True).start()
        try:
            exercise(binary, Path(work), api)
        finally:
            api.shutdown()
