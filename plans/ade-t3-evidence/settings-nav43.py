"""Run with python3 settings-nav43.py /absolute/path/to/agent in a scratch directory."""
import json
import re
import subprocess
import sys
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path


def scenario(root):
    path = root / "notes.txt"
    original = "blue\nblue\ngreen\n"
    yield "Write", dict(file_path=path.name, content=original)
    assert path.read_text() == original
    for changes in [
        dict(old_string="blue", new_string="red"),
        dict(edits=[dict(old_string="green", new_string="red"), dict(old_string="missing", new_string="gray")]),
    ]:
        result = yield "Edit", dict(file_path=path.name, **changes)
        assert ("[E_NO_MATCH]" if "edits" in changes else "[E_AMBIGUOUS]") in result
        assert path.read_text() == original
    yield "Edit", dict(file_path=path.name, old_string="green", new_string="lime")
    assert path.read_text() == original.replace("green", "lime")
    result = yield "Read", dict(file_path=path.name)
    anchor = re.search(r"([a-zA-Z]{4})│lime", result)[1]
    path.write_text("changed outside\n")
    for action, args in [
        ("InsertLines", dict(anchor=anchor, direction="after", text="bad")),
        ("ReplaceLines", dict(remove_from=anchor, remove_to=anchor, text="bad")),
    ]:
        result = yield action, args
        assert "[E_STALE_ANCHOR]" in result
        assert path.read_text() == "changed outside\n"
    result = yield "Read", dict(file_path=path.name)
    anchor = re.search(r"([a-zA-Z]{4})│changed outside", result)[1]
    yield "InsertLines", dict(anchor=anchor, direction="before", text="first")
    assert path.read_text().splitlines() == ["first", "changed outside"]
    result = yield "Read", dict(file_path=path.name)
    first = re.search(r"([a-zA-Z]{4})│first", result)[1]
    yield "ReplaceLines", dict(remove_from=first, remove_to=first, text="")
    assert path.read_text().splitlines() == ["changed outside"]
    result = yield "Read", dict(file_path=path.name)
    anchor = re.search(r"([a-zA-Z]{4})│changed outside", result)[1]
    yield "InsertLines", dict(anchor=anchor, direction="after", text="last")
    assert path.read_text().splitlines() == ["changed outside", "last"]
    result = yield "Read", dict(file_path=path.name)
    start, end = re.findall(r"([a-zA-Z]{4})│", result)
    yield "ReplaceLines", dict(remove_from=start, remove_to=end, text="merged")
    assert path.read_text().splitlines() == ["merged"]
    (root / ".env.test").write_text("private-marker")
    result = yield "Read", dict(file_path=".env.test")
    assert "private-marker" not in result and "Denied by the permission rule" in result
    result = yield "Bash", dict(command="touch blocked", description="Check hook")
    assert "hook-refused" in result and not (root / "blocked").exists()
    call = json.loads((root / "call.json").read_text())
    assert call["tool"] == "Bash" and call["input"]["command"] == "touch blocked"
    assert Path(call["cwd"]).resolve() == root
    (root / "hook-mode").write_text("allow")
    yield "Bash", dict(command="touch allowed", description="Allow hook")
    assert (root / "allowed").is_file()
    (root / "hook-mode").write_text("wait")
    started = time.monotonic()
    result = yield "Bash", dict(command="touch late", description="Expire hook")
    elapsed = time.monotonic() - started
    print("Hook elapsed", elapsed, flush=True)
    assert 9.9 <= elapsed < 19 and "Blocked by the before_tool hook" in result
    assert not (root / "late").exists()
    assert not list((root.parent / ".agents").glob("before-tool-*.json"))
    result = yield "Read", dict(file_path=path.name)
    anchor = re.search(r"([a-zA-Z]{4})│merged", result)[1]
    yield "Edit", dict(replace_from=anchor, replace_to=anchor, old_string="merged", new_string="apple pear")
    assert path.read_text().splitlines() == ["apple pear"]
    yield "Edit", dict(file_path=path.name, edits=[
        dict(old_string="apple", new_string="first"), dict(old_string="pear", new_string="second"),
    ])
    assert path.read_text().splitlines() == ["first second"]


def hook_mode(root):
    (root / "guarded.txt").write_text("protected orchard")
    result = yield "Read", dict(file_path="guarded.txt")
    assert "Blocked by the before_tool hook" in result and "protected orchard" not in result
    assert "guard-result-37" in result
    call = json.loads((root / "guard.json").read_text())
    assert call["input"]["file_path"] == "guarded.txt"
    (root / "guard.json").unlink()
    result = yield "Read", dict(file_path="notes.txt")
    assert "first second" in result and not (root / "guard.json").exists()


class Provider(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        assert body["model"] == "first"
        block = dict(type="text", text="done")
        if body.get("tools"):
            result = None
            if self.server.count:
                part = next(p for p in body["messages"][-1]["content"] if p["type"] == "tool_result")
                assert part["tool_use_id"] == str(self.server.count)
                result = json.dumps(part["content"], ensure_ascii=False)
                print(self.server.count, result[:160], flush=True)
            try:
                name, args = self.server.steps.send(result)
                self.server.count += 1
                block = dict(type="tool_use", id=str(self.server.count), name=name, input=args)
            except StopIteration:
                self.server.complete = True
        events = [
            dict(type="message_start", message=dict(id="local", usage=dict(input_tokens=100))),
            dict(type="content_block_start", index=0, content_block=block),
            dict(type="content_block_stop", index=0),
            dict(type="message_delta", delta=dict(stop_reason="tool_use" if "name" in block else "end_turn"),
                 usage=dict(output_tokens=10)),
            dict(type="message_stop"),
        ]
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        for event in events:
            self.wfile.write(f"data: {json.dumps(event)}\n\n".encode())


if not __debug__:
    raise SystemExit("Assertions required")

with tempfile.TemporaryDirectory(dir=".") as home, HTTPServer(("127.0.0.1", 0), Provider) as server:
    base = Path(home).resolve()
    root = base / "repo"
    root.mkdir()
    (base / ".agents").mkdir()
    settings = dict(
        model="fixture/first", small_model="fixture/first", shell_snapshot=False, update_channel="off",
        permissions=dict(deny=["Read(.env*)"]),
        before_tool=[dict(match="Bash", command=(
            'cat {call} > call.json; case "$(cat hook-mode 2>/dev/null)" in '
            'allow) exit 0 ;; wait) exec sleep 20 ;; *) echo hook-refused; exit 1 ;; esac'
        ))],
        custom_providers=[dict(name="fixture", api="anthropic", base_url=f"http://127.0.0.1:{server.server_port}",
                               models=[dict(id="first", context_window=200000, max_tokens=8192)])],
    )
    (base / ".agents/settings.json").write_text(json.dumps(settings))
    def run(mode, steps):
        server.steps = steps
        server.complete = False
        server.count = 0
        subprocess.run([Path(sys.argv[1]).resolve(), "--no-session", mode, "-p", "Local edit test"],
                       env=dict(HOME=str(base), PATH="/usr/bin:/bin", SHELL="/bin/sh"), cwd=root, check=True, timeout=40)
        assert server.complete
        print("PASS", mode, server.count)

    threading.Thread(target=server.serve_forever, daemon=True).start()
    try:
        run("--full-access", scenario(root))
        settings["before_tool"] = [dict(match="Read(guarded.txt)", command=(
            'cat {call} > guard.json; echo guard-result-$((36+1)); exit 1'
        ))]
        (base / ".agents/settings.json").write_text(json.dumps(settings))
        for mode in ("--ask", "--accept-edits", "--auto", "--full-access"):
            run(mode, hook_mode(root))
    finally:
        server.shutdown()
