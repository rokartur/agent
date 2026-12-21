"""Exercise the built Agent on a macOS PTY, a private HOME and a loopback model.

Run on Studio with /opt/homebrew/bin/python3 -B cli-pty.py /absolute/path/to/agent.
No tmux server, user's terminal, login, clipboard or browser is needed.
"""

import contextlib
import errno
import hashlib
import http.server
import json
import os
from pathlib import Path
import pty
import queue
import re
import select
import socket
import subprocess
import sys
import tempfile
import termios
import threading
import time


WAIT = 20
REQUESTS = queue.Queue()
POOL_REQUESTS = queue.Queue()


class Model(http.server.BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def reply(self, body):
        data = body.encode()
        self.send_response(200)
        self.send_header("Content-Length", str(len(data)))
        if self.path.startswith("/v1/messages"):
            self.send_header("anthropic-ratelimit-unified-5h-utilization", "0.26")
            self.send_header("anthropic-ratelimit-unified-7d-utilization", "0.91")
            self.send_header("anthropic-ratelimit-unified-7d-reset", str(int(time.time()) + 3600))
        self.end_headers()
        with contextlib.suppress(BrokenPipeError, ConnectionResetError):
            self.wfile.write(data)

    def do_GET(self):
        self.reply(json.dumps({"data": [{"id": "claude-sonnet-9", "owned_by": "claude", "max_input_tokens": 200000, "max_tokens": 8192}]}))

    def do_POST(self):
        request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        if request.get("tools"):
            if self.path == "/api/v1/pool/v1/messages":
                POOL_REQUESTS.put((self.headers.get("x-api-key") == "uf_orchard_fixture_local", request))
            else:
                REQUESTS.put(request)
            answer = "Studio fixture reply."
        else:
            answer = "Terminal test"
        events = [
            {"type": "message_start", "message": {"id": "msg", "usage": {"input_tokens": 123}}},
            {"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}},
            {"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": answer}},
            {"type": "content_block_stop", "index": 0},
            {"type": "message_delta", "delta": {"stop_reason": "end_turn"}, "usage": {"output_tokens": 7}},
            {"type": "message_stop"},
        ]
        self.reply("".join(f"data: {json.dumps(item)}\n\n" for item in events))


class Mcp(Model):
    """Local discovery and registration. The synthetic user declines before any token exchange."""
    def do_GET(self):
        issuer = f"http://127.0.0.1:{self.server.server_port}"
        if self.path.startswith("/.well-known/oauth-protected-resource"):
            self.reply(json.dumps({"authorization_servers": [issuer]}))
        elif self.path == "/.well-known/oauth-authorization-server":
            self.reply(json.dumps({
                "issuer": issuer, "authorization_endpoint": issuer + "/authorize",
                "registration_endpoint": issuer + "/register", "token_endpoint": issuer + "/token",
            }))
        else:
            self.send_error(404)

    def do_POST(self):
        self.rfile.read(int(self.headers.get("Content-Length", 0)))
        if self.path == "/register":
            self.reply(json.dumps({"client_id": "test-client"}))
        elif self.path == "/mcp":
            self.send_response(401)
            self.send_header("WWW-Authenticate", f'Bearer resource_metadata="http://127.0.0.1:{self.server.server_port}/.well-known/oauth-protected-resource"')
            self.send_header("Content-Length", "0")
            self.end_headers()
        else:
            self.server.unexpected.set()
            self.send_error(400)


class Terminal:
    def __init__(self, binary, env, cwd, *args, control_tty=False):
        self.master, slave = pty.openpty()
        try:
            termios.tcsetwinsize(slave, (50, 160))
            command = [binary, *args]
            if control_tty:
                # OSC 10/11 uses /dev/tty. Acquire the slave inside the child session, never
                # change the SSH caller's terminal or fork Python code from a threaded parent.
                setup = "import fcntl,termios,os,sys; fcntl.ioctl(0,termios.TIOCSCTTY,0); os.execv(sys.argv[1],sys.argv[1:])"
                command = [sys.executable, "-B", "-S", "-c", setup, *command]
            self.p = subprocess.Popen(command, env=env, cwd=cwd, stdin=slave, stdout=slave, stderr=slave, start_new_session=True)
        finally:
            os.close(slave)
        self.output = ""

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        os.close(self.master)
        if self.p.poll() is None:
            self.p.kill()
        self.p.wait(timeout=WAIT)

    def until(self, text, *, offset=0):
        deadline = time.monotonic() + WAIT
        while time.monotonic() < deadline:
            plain = re.sub(r"\x1b\[[\d;?<>:]*[a-zA-Z]", "", self.output[offset:])
            if text is not None and text in plain:
                return plain
            if select.select([self.master], [], [], 0.1)[0]:
                try:
                    data = os.read(self.master, 65536)
                except OSError as error:
                    if error.errno == errno.EIO:
                        break
                    raise
                if not data:
                    break
                self.output += data.decode(errors="replace")
        if text is None:
            self.p.wait(timeout=1)
            return plain
        raise AssertionError(f"Missing {text!r} in {plain[-1500:]!r}")

    def send(self, keys):
        if keys.startswith("/") and keys.endswith("\r"):
            os.write(self.master, f"\x1b[200~{keys[:-1]}\x1b[201~".encode())
            time.sleep(0.1)
            keys = "\r"
        os.write(self.master, keys.encode())

    def exit(self, status=0):
        if self.p.poll() is None:
            self.until(None)
        assert self.p.wait(timeout=WAIT) == status


def send(peer, **body):
    peer.sendall((json.dumps(body) + "\n").encode())


def command(path, text):
    with socket.socket(socket.AF_UNIX) as peer:
        peer.settimeout(WAIT)
        peer.connect(str(path))
        send(peer, protocol=5, size=[120, 48], version="fixture")
        with peer.makefile() as reader:
            assert json.loads(reader.readline())["server"] == int(path.stem)
            send(peer, input={"type": "key", "code": "Esc", "kind": "press", "mods": 0, "state": 0})
            send(peer, input={"type": "paste", "text": text})
            send(peer, input={"type": "key", "code": "Enter", "kind": "press", "mods": 0, "state": 0})
            deadline = time.monotonic() + WAIT
            for line in reader:
                assert time.monotonic() < deadline
                event = json.loads(line)
                if "exit" in event:
                    return event["exit"]
    raise AssertionError(f"{path.name} did not acknowledge {text}")


def shim(home, program, body):
    target = home / program
    target.write_text("#!/bin/sh\n" + body + "\n")
    target.chmod(0o700)
    return str(target)


def mcp_contract(home, project, serve):
    root = home / ".agents"
    with http.server.ThreadingHTTPServer(("127.0.0.1", 0), Mcp) as server:
        server.unexpected = threading.Event()
        threading.Thread(target=server.serve_forever, daemon=True).start()
        host = f"http://127.0.0.1:{server.server_port}"
        (root / "mcp.json").write_text(json.dumps({"mcpServers": {"fixture": {"url": host + "/mcp"}}}))
        (project / ".mcp.json").write_text(json.dumps({"mcpServers": {"pending": {"url": host + "/unapproved?token=never-show"}}}))
        # Replace open on the test process's private PATH. Only the result may leave this process.
        shim(home, "open", r"""
exec /opt/homebrew/bin/python3 -B - "$1" <<'PY'
import contextlib, http.client, os, re, sys, time, urllib.parse
from pathlib import Path
uri = urllib.parse.urlsplit(sys.argv[1])
assert uri.scheme == 'http' and uri.hostname == '127.0.0.1' and uri.path == '/authorize'
params = urllib.parse.parse_qs(uri.query)
assert params["client_id"] == ["test-client"] and params["code_challenge_method"] == ["S256"]
target = re.fullmatch(r'http://127\.0\.0\.1:(\d+)/callback', params['redirect_uri'][0])
assert target
home = Path(os.environ["HOME"])
with (home / "browser-count").open("a") as out:
    out.write("opened\n")
deadline = time.monotonic() + 15
while not (home / 'decline').exists():
    assert time.monotonic() < deadline
    time.sleep(0.05)
with contextlib.closing(http.client.HTTPConnection('127.0.0.1', int(target[1]), timeout=3)) as client:
    client.request('GET', '/callback?' + urllib.parse.urlencode({'error':'access_denied','state':params['state'][0]}))
    assert client.getresponse().status == 200
(home / 'declined').touch()
PY""")
        try:
            child, _ = serve(0)
            path = root / "serve" / f"{child.pid}.sock"
            deadline = time.monotonic() + WAIT
            with socket.socket(socket.AF_UNIX) as peer:
                peer.settimeout(WAIT)
                peer.connect(str(path))
                send(peer, protocol=5, version="fixture", capabilities=["events", "session_controls"])
                with peer.makefile() as reader:
                    def until(matches):
                        for line in reader:
                            assert time.monotonic() < deadline
                            assert all(s not in line for s in ["never-show", "test-client", "code_challenge", "redirect_uri", "state="])
                            event = json.loads(line)
                            if matches(event):
                                return event
                        raise AssertionError("MCP connection closed")

                    def request(text):
                        send(peer, control={"id": 9, "method": "command", "text": text})
                        return until(lambda frame: "control" in frame)["control"]

                    until(lambda frame: frame.get("update", {}).get("sessionUpdate") == "config_option_update")
                    panel = request("/mcp")["result"]
                    choices = [item["command"] for item in panel["choices"]]
                    assert "/mcp login fixture" in choices and "/mcp login pending" not in choices
                    assert "error" in request("/mcp login pending")
                    assert "logging in" in request("/mcp login fixture")["result"]["text"]
                    assert "logging in" in request("/mcp login fixture")["result"]["text"]
                    opened = home / "browser-count"
                    while not opened.is_file():
                        assert time.monotonic() < deadline
                        time.sleep(0.05)
                    (home / "decline").touch()
                    while not (home / "declined").exists() or "fixture · failed" not in request("/mcp")["result"]["text"]:
                        assert time.monotonic() < deadline
                        time.sleep(0.05)
                    assert opened.read_text() == "opened\n"
                    assert not server.unexpected.is_set() and not (root / "mcp-auth.json").exists()
            command(path, "/quit")
            assert child.wait(timeout=WAIT) == 0
        finally:
            server.shutdown()
        print("PASS private MCP login, withheld approval, single local browser and callback refusal")


def client_contract(binary, home, env):
    root = home / ".agents"
    servers, peers = root / "serve", root / "peers"
    servers.mkdir(exist_ok=True)
    peers.mkdir(exist_ok=True)
    pid = os.getpid()
    path = servers / f"{pid}.sock"
    card = peers / f"{pid}.json"
    card.write_text(json.dumps({"session": "local-transport", "cwd": str(home), "pid": pid}))
    names = "KITTY_WINDOW_ID TERM GHOSTTY_RESOURCES_DIR WEZTERM_EXECUTABLE VTE_VERSION TERM_PROGRAM LC_TERMINAL LC_TERMINAL_VERSION TERM_PROGRAM_VERSION WT_SESSION ConEmuANSI TMUX COLORTERM NO_COLOR"
    variables = dict.fromkeys(names.split(), "fixture")
    variables.update(TERM="xterm-256color", TERM_PROGRAM="rex")
    with socket.socket(socket.AF_UNIX) as local:
        local.bind(str(path))
        local.listen(2)
        local.settimeout(WAIT)
        for ssh in ["SSH_CONNECTION", "SSH_TTY", None]:
            environment = dict(env, **variables, COLORFGBG="0;15")
            if ssh:
                environment[ssh] = "test"
            with Terminal(binary, environment, home, "attach", "local-tr", control_tty=not ssh) as term:
                peer, _ = local.accept()
                with peer, peer.makefile() as incoming:
                    peer.settimeout(WAIT)
                    if not ssh:
                        term.until("\x1b]11;?")
                        term.send("\x1b]10;rgb:ffff/ffff/ffff\a\x1b]11;rgb:0000/0000/0000\a\x1b[?1;2c")
                    hello = json.loads(incoming.readline())
                    assert hello["protocol"] == 5 and hello["version"] == env["FIXTURE_VERSION"]
                    assert hello["size"] == [160, 50] and hello["env"] == variables
                    assert hello["environment"] == "local" and hello["environments"] == ["local"] and hello["saved"] == []
                    assert hello["light"] is bool(ssh), hello
                    send(peer, server=pid)
                    send(peer, output="Fixture frame")
                    term.until("Fixture frame")
                    send(peer, open="https://example.invalid/fixture")
                    if ssh:
                        reason = json.loads(incoming.readline())["failed"]
                        assert reason == "Over ssh, Cmd+click or Ctrl+click the link to open it: https://example.invalid/fixture"
                        assert not (home / "browser").exists()
                    send(peer, open="file:///not-a-web-link")
                    assert json.loads(incoming.readline())["failed"].startswith("Not a web link:")
                    if ssh:
                        send(peer, exit="Fixture complete")
                        term.until("Fixture complete")
                        term.exit()
                    else:
                        assert (home / "browser").read_text().strip() == "https://example.invalid/fixture"
                        send(peer, goto={"environment": "local"})
                        term.until("The session sent a goto without a target.")
                        term.exit(1)
    path.unlink()
    card.unlink()
    print("PASS terminal hello, environment, background, output, exit, malformed goto, SSH links and local opener")


def environment_contract(binary, inherited):
    """Run the real terminal client against a loopback host and a local session."""
    with tempfile.TemporaryDirectory(prefix="ade-t3-6517-env-", dir="/tmp") as work:
        home = Path(work)
        root, project = home / ".agents", home / "project"
        root.mkdir()
        project.mkdir()
        env = dict(inherited, HOME=str(home), PATH=f"{home}:/usr/bin:/bin", NO_COLOR="1", TZ=":Europe/Warsaw")
        account = {"name": "local", "type": "oauth", "expires": 2**63, "access": "fixture-local", "refresh": "unused"}
        (root / "accounts.json").write_text(json.dumps({"anthropic": [account]}))
        shim(home, "tailscale", """case "$1" in
            status) echo '{"BackendState":"Running","Self":{"UserID":42},"Peer":{}}' ;;
            whois) echo '{"UserProfile":{"ID":42},"Node":{"Name":"fixture.tail"}}' ;;
            *) exit 1 ;;
        esac""")
        address = "127.0.0.1"
        with socket.socket() as host:
            host.bind((address, 0))
            host.listen(3)
            host.settimeout(WAIT)
            settings = {
                "trusted_projects": [str(project.resolve())],
                "default_environment": address,
                "environments": [address],
                "tailnet_port": host.getsockname()[1],
            }
            (root / "settings.json").write_text(json.dumps(settings))

            @contextlib.contextmanager
            def incoming():
                peer, _ = host.accept()
                with peer, peer.makefile() as reader:
                    peer.settimeout(WAIT)
                    request = json.loads(reader.readline())
                    assert request.pop("protocol") == 5 and request.pop("version") == env["FIXTURE_VERSION"]
                    yield peer, reader, request

            try:
                # The profile selects the loopback host without --on. It
                # receives only the requested directory and the CLI arguments.
                with Terminal(binary, env, project, "--ask") as pane:
                    with incoming() as (peer, _, request):
                        assert request == {"list": True, "cwd": str(project.resolve())}, request
                        send(peer, protocol=5, has_cwd=True)
                    with incoming() as (peer, reader, request):
                        assert request == {"start": {"cwd": str(project.resolve()), "args": ["--ask"]}}, request
                        send(peer, protocol=5, ok=True)
                        hello = json.loads(reader.readline())
                        assert hello["environment"] == address and hello["saved"] == [address]
                        send(peer, server=os.getpid())
                        send(peer, output="Remote session fixture")
                        pane.until("Remote session fixture")
                        send(peer, exit="Remote finished")
                        pane.until("Remote finished")
                        pane.exit()
                # `auto` overrides the profile. A lower load with the wrong
                # working directory must never cause a remote start.
                with Terminal(binary, env, project, "--on", "auto", "--model", "claude-sonnet-9", "Fixture quotas.") as pane:
                    with incoming() as (peer, _, request):
                        assert request == {"list": True, "cwd": str(project.resolve())}, request
                        send(peer, protocol=5, has_cwd=False, load=0)
                    pane.until("Studio fixture reply.")
                    assert "Fixture quotas." in json.dumps(REQUESTS.get(timeout=WAIT)["messages"])
                    assert "Auto placement started this session on local" in pane.until("Auto placement")
                    at = len(pane.output)
                    pane.send("/effort\r")
                    pane.until("Faster")
                    pane.until("Smarter")
                    # Restrict the check to SGR codes. Cursor moves such as
                    # CSI 32;1H also contain numbers in the colour range.
                    styles = re.findall(r"\x1b\[([0-9;]*)m", pane.output[at:])
                    assert not any(re.search(r"(?:^|;)(?:[34][0-7]|9[0-7]|10[0-7]|[34]8;[25])(?:;|$)", style) for style in styles), set(styles)
                    pane.send("\x1b")
                    time.sleep(0.15)
                    pane.send("/usage\r")
                    pane.until("Europe/Warsaw")
                    pane.send("\x1b")
                    time.sleep(0.15)
                    pane.send("/quit\r")
                    pane.exit()
                # Explicit local never sends a list or start to the configured default.
                with Terminal(binary, env, project, "--on", "local", "--model", "claude-sonnet-9", "Explicit local.") as pane:
                    pane.until("Studio fixture reply.")
                    assert "Explicit local." in json.dumps(REQUESTS.get(timeout=WAIT)["messages"])
                    assert not select.select([host], [], [], 0.1)[0]
                    pane.send("/quit\r")
                    pane.exit()
            finally:
                for sock in (root / "serve").glob("*.sock"):
                    with contextlib.suppress(OSError):
                        command(sock, "/quit")
    print("PASS default_environment, --on auto and local, NO_COLOR effort panel and TZ in usage reset times")


def host_contract(binary, inherited):
    """Two private profiles. Only an isolated loopback socket stands in for transport."""
    with tempfile.TemporaryDirectory(prefix="ade-t3-6517-host-", dir="/tmp") as work:
        base = Path(work)
        host, client, project = base / "h", base / "c", base / "project"
        project.mkdir()
        for profile in (host, client):
            (profile / ".agents").mkdir(parents=True)
            shim(profile, "tailscale", """case "$1" in
                status) echo '{"BackendState":"Running","Self":{"UserID":42,"TailscaleIPs":["127.0.0.1"]},"Peer":{}}' ;;
                whois) echo '{"UserProfile":{"ID":42},"Node":{"Name":"fixture.tail"}}' ;;
                *) exit 1 ;;
            esac""")
        account = {"type": "api_key", "key": "sk-fixture", "name": "fixture"}
        (host / ".agents/accounts.json").write_text(json.dumps({"anthropic": [account]}))
        host_env = dict(inherited, HOME=str(host), PATH=f"{host}:/usr/bin:/bin")
        client_env = dict(inherited, HOME=str(client), PATH=f"{client}:/usr/bin:/bin")
        address = "127.0.0.1"
        with socket.socket() as chosen:
            chosen.bind((address, 0))
            port = chosen.getsockname()[1]
        host_settings = host / ".agents/settings.json"
        client_settings = client / ".agents/settings.json"
        trusted = {"trusted_projects": [str(project.resolve())]}
        host_settings.write_text(json.dumps({**trusted, "serve_tailnet": True, "tailnet_port": port}))
        listener = subprocess.Popen([binary, "serve", "--tailnet"], cwd=project, env=host_env, stdin=subprocess.DEVNULL, stderr=subprocess.PIPE)
        try:
            assert select.select([listener.stderr], [], [], WAIT)[0]
            line = listener.stderr.readline().decode()
            assert f"on port {port} of {address}." in line, line
            # This route must stay closed even to a terminal with the same
            # owner record. Local clients use the private session socket.
            with socket.create_connection((address, port), timeout=WAIT) as peer, peer.makefile() as incoming:
                assert json.loads(incoming.readline())["error"] == "This computer takes its own sessions over local sockets, not the tailnet."
        finally:
            listener.terminate()
            listener.wait(timeout=WAIT)
            listener.stderr.close()

        # Independently test the terminal and the session process across the
        # wire. This fixture has no access to the listener or to real devices.
        host_settings.write_text(json.dumps(trusted))
        with socket.socket() as transport:
            transport.bind((address, 0))
            transport.listen(2)
            transport.settimeout(WAIT)
            client_settings.write_text(json.dumps({"default_environment": "local", "environments": [address], "tailnet_port": transport.getsockname()[1]}))
            args = ["--on", address, "--ask", "--model", "claude-sonnet-9", "Remote orchard."]
            with Terminal(binary, client_env, project, *args) as pane:
                peer, _ = transport.accept()
                with peer, peer.makefile() as incoming:
                    peer.settimeout(WAIT)
                    request = json.loads(incoming.readline())
                    assert request["list"] and request["cwd"] == str(project.resolve())
                    send(peer, protocol=5, has_cwd=True)
                peer, _ = transport.accept()
                with peer, peer.makefile() as incoming:
                    peer.settimeout(WAIT)
                    request = json.loads(incoming.readline())
                    assert request["start"] == {"cwd": str(project.resolve()), "args": args}, request
                    child = subprocess.Popen([binary, "serve", *args], env=host_env, cwd=project, stdin=subprocess.DEVNULL)
                    try:
                        path = host / ".agents/serve" / f"{child.pid}.sock"
                        deadline = time.monotonic() + WAIT
                        with socket.socket(socket.AF_UNIX) as session:
                            session.settimeout(WAIT)
                            while True:
                                try:
                                    session.connect(str(path))
                                    break
                                except (FileNotFoundError, ConnectionRefusedError):
                                    assert child.poll() is None and time.monotonic() < deadline
                                    time.sleep(0.05)
                            send(peer, protocol=5, ok=True)
                            hello = json.loads(incoming.readline())
                            assert hello["environment"] == address and hello["protocol"] == 5
                            send(session, **hello)

                            def relay():
                                deadline = time.monotonic() + 2 * WAIT
                                with contextlib.suppress(OSError):
                                    while time.monotonic() < deadline:
                                        for source in select.select([peer, session], [], [], 0.1)[0]:
                                            data = source.recv(65536)
                                            if not data:
                                                return
                                            (peer if source is session else session).sendall(data)

                            worker = threading.Thread(target=relay, daemon=True)
                            worker.start()
                            pane.until("Studio fixture reply.")
                            assert "Remote orchard." in json.dumps(REQUESTS.get(timeout=WAIT)["messages"])
                            assert not list((client / ".agents/sessions").glob("*.jsonl"))
                            log = next((host / ".agents/sessions").glob("*.jsonl"))
                            assert "Remote orchard." in log.read_text()
                            pane.send("/quit\r")
                            pane.exit()
                            worker.join(WAIT)
                            assert not worker.is_alive()
                        assert child.wait(timeout=WAIT) == 0
                    finally:
                        if child.poll() is None:
                            child.terminate()
                        child.wait(timeout=WAIT)
    print("PASS same-address listener refusal and --on host between a terminal and a second HOME")


def plugin_contract(binary, inherited):
    """Use a real plugin process. All its accounts and responses stay on loopback."""
    with tempfile.TemporaryDirectory(prefix="ade-t3-6517-plugin-", dir="/tmp") as work:
        home = Path(work)
        root, project = home / ".agents", home / "project"
        plugin = root / "plugins/orchard"
        plugin.mkdir(parents=True)
        project.mkdir()
        env = dict(inherited, HOME=str(home), PATH=f"{home}:/usr/bin:/bin", COLORTERM="truecolor", COLORFGBG="15;0")
        api = env["ANTHROPIC_BASE_URL"]
        shim(home, "tailscale", "exit 1")
        shim(home, "open", 'echo opened > "$HOME/browser"')
        settings = root / "settings.json"
        settings.write_text(json.dumps({"trusted_projects": [str(project.resolve())]}))
        accounts = root / "accounts.json"
        account = {"name": "local", "type": "oauth", "expires": 2**63, "access": "fixture-local", "refresh": "unused", "accountId": "fixture-id"}
        accounts.write_text(json.dumps({"anthropic": [account]}))
        manifest = {
            "version": "1.0.0",
            "command": [sys.executable, "-B", "fixture.py"],
            "commands": [{"name": "orchard"}],
            "providers": [{"name": "Orchard Proxy", "type": "usagefleet", "url": api}],
            "settings": [{"key": "online", "default": False}, {"key": "fruit", "default": ""}],
        }
        (plugin / "plugin.json").write_text(json.dumps(manifest))
        (plugin / "fixture.py").write_text(r'''
import json, sys, time
from pathlib import Path

def send(**fields):
    print(json.dumps({"jsonrpc": "2.0", **fields}), flush=True)

send(method="ui.setAccountLabels", params={"labels":{"fixture-id":"PearLabel"}})
send(method="ui.setStatus", params={"text":[
    {"text":"LeafOK","tone":"ok"}, {"text":"LeafWarn","tone":"warn"}, {"text":"LeafErr","tone":"error"}
]})
send(method="not.supported", id="probe-7")
rows = [{"id":1, "left":"first pear"}, {"id":2, "left":"second pear"}]
for line in sys.stdin:
    msg = json.loads(line)
    params = msg.get("params", {})
    if msg.get("id") == "probe-7":
        Path("rpc.json").write_text(json.dumps(msg))
        deadline = time.monotonic() + 15
        while not Path("attempt").exists():
            assert time.monotonic() < deadline
            time.sleep(0.02)
        send(method="ui.showPanel", params={"title":"Conflicting Panel", "rows":rows})
        Path("posted").write_text("yes")
    elif msg.get("method") == "command":
        if params["args"] == "fail":
            print("Earlier fixture line", file=sys.stderr)
            print("Last fixture line", file=sys.stderr)
            sys.exit(7)
        Path("settings.json").write_text(json.dumps(params["context"]["settings"]))
        send(method="ui.showPanel", params={"title":"Pear Orchard", "rows":rows})
        send(id=msg["id"], result={"text":"Orchard opened."})
    elif params.get("type") == "panel_select":
        with open("selected.jsonl","a") as out:
            print(json.dumps([params["panel"], params["id"]]), file=out)
        if params["panel"] == "Pear Orchard":
            send(method="ui.showPanel", params={"title":"Picked Orchard", "rows":rows})
        else:
            send(method="ui.showPanel", params=None)
            send(method="ui.setAccountLabels", params={"labels":{}})
            send(method="ui.setStatus", params={"text":None})
''')

        def escape():
            pane.send("\x1b")
            time.sleep(0.15)

        def wait_file(name):
            path = plugin / name
            deadline = time.monotonic() + WAIT
            while not path.exists() or path.stat().st_size == 0:
                assert time.monotonic() < deadline, name
                time.sleep(0.03)
            return path.read_text()

        try:
            with Terminal(binary, env, project, "--model", "claude-sonnet-9") as pane:
                pane.until("LeafErr")
                assert json.loads(wait_file("rpc.json")) == {
                    "jsonrpc": "2.0", "id": "probe-7", "error": {"code": -32601, "message": "Method not found"},
                }
                for name, rgb in [("LeafOK", "63;220;106"), ("LeafWarn", "255;179;64"), ("LeafErr", "255;92;87")]:
                    assert re.search(fr"38;2;{rgb}m{name}", pane.output), pane.output[-600:]
                pane.send("/account\r")
                pane.until("PearLabel")
                escape()
                pane.send("/plugins\r")
                pane.until("enter settings")
                (plugin / "attempt").touch()
                assert wait_file("posted") == "yes"
                time.sleep(0.15)
                pane.send("\r")
                pane.until("orchard settings")
                assert "Conflicting Panel" not in pane.output
                pane.send("\r\x1b[B\r")
                pane.until("enter save")
                pane.send("Bartlett\r")
                pane.until("Bartlett")
                escape()
                escape()
                pane.send("/orchard\r")
                pane.until("Pear Orchard")
                expected = {"online": True, "fruit": "Bartlett"}
                assert json.loads(wait_file("settings.json")) == expected
                assert json.loads(settings.read_text())["plugin_settings"]["orchard"] == expected
                pane.send("\x1b[B\r")
                pane.until("Picked Orchard")
                pane.send("\r")
                # null must close the plugin panel without an extra Escape.
                time.sleep(0.2)
                pane.send("/login\r")
                pane.until("Account (subscription)")
                assert [json.loads(line) for line in wait_file("selected.jsonl").splitlines()] == [["Pear Orchard", 2], ["Picked Orchard", 2]]
                pane.send("\r")
                pane.until("Orchard Proxy")
                pane.send("orchard\r")
                pane.until(api)
                pane.send("\r")
                pane.until("UsageFleet device token")
                token = "uf_orchard_fixture_local"
                pane.send(f"\x1b[200~{token}\x1b[201~")
                pane.until("••••")
                pane.send("\r")
                pane.until("Account name")
                pane.send("\r")
                pane.until("Saved usagefleet.")
                assert token not in pane.output
                assert json.loads(accounts.read_text())["usagefleet"] == [{"name": "usagefleet", "type": "usagefleet", "url": api, "token": token}]
                assert not (home / "browser").exists()
                pane.send("/orchard fail\r")
                time.sleep(0.2)
                pane.send("/plugins\r")
                pane.until("Exited (exit status: 7): Last fixture line")
                assert "Earlier fixture line" not in pane.output
                escape()
                at = len(pane.output)
                pane.send("/account\r")
                assert re.search(r"usagefleet\s+usagefleet", pane.until("tab check all", offset=at))
                assert "PearLabel" not in pane.output[at:] and "LeafOK" not in pane.output[at:]
                escape()
                pane.send("/quit\r")
                pane.exit()
            # The saved pool must remain usable with no plugin on disk.
            plugin.rename(home / "retired-orchard")
            with Terminal(binary, env, project, "--model", "usagefleet/claude/claude-sonnet-9", "After extension exit.") as second:
                second.until("Studio fixture reply.")
                matched, request = POOL_REQUESTS.get(timeout=WAIT)
                assert matched and request["model"] == "claude-sonnet-9" and "After extension exit." in json.dumps(request["messages"])
                second.send("/quit\r")
                second.exit()
        finally:
            for path in (root / "serve").glob("*.sock"):
                with contextlib.suppress(OSError):
                    command(path, "/quit")
    print("PASS plugin settings, status tones, account label, subscription login, panel update and close, JSON-RPC error and last stderr line")


def exercise(binary, home, base):
    root, project = home / ".agents", home / "project"
    root.mkdir()
    project.mkdir()
    (root / "accounts.json").write_text(json.dumps({"anthropic": [{"type": "api_key", "key": "sk-fixture", "name": "fixture"}]}))
    settings = root / "settings.json"
    defaults = {"trusted_projects": [str(project.resolve())], "permission_mode": "ask"}
    settings.write_text(json.dumps({**defaults, "unload_idle_sessions_after_minutes": 0}))
    shim(home, "tailscale", "exit 1")
    shim(home, "open", 'echo "$1" > "$HOME/browser"')
    env = dict(HOME=str(home), TERM="xterm-256color", PATH=f"{home}:/usr/bin:/bin", SHELL="/bin/sh",
               LANG="en_US.UTF-8", OLLAMA_BASE_URL="http://127.0.0.1:1/v1", ANTHROPIC_BASE_URL=base)
    version = subprocess.check_output([binary, "--version"], env=env, timeout=WAIT, text=True).strip()
    env["FIXTURE_VERSION"] = version.split()[1]
    digest = hashlib.sha256(binary.read_bytes()).hexdigest()
    print(version, digest)
    client_contract(binary, home, env)
    environment_contract(binary, env)
    host_contract(binary, env)
    plugin_contract(binary, env)

    def terminal(*args):
        return Terminal(binary, env, project, *args)

    def peer_path(pid):
        return root / "peers" / f"{pid}.json"

    def stop_sessions():
        for sock in (root / "serve").glob("*.sock"):
            with contextlib.suppress(OSError):
                command(sock, "/quit")

    children = []

    def serve(minutes, *args, environment=env):
        settings.write_text(json.dumps({**defaults, "unload_idle_sessions_after_minutes": minutes}))
        child = subprocess.Popen([binary, "serve", *args], env=environment, cwd=project, stdin=subprocess.DEVNULL)
        children.append(child)
        deadline = time.monotonic() + WAIT
        while True:
            assert child.poll() is None and time.monotonic() < deadline
            # The card precedes bind, and an update can be in flight when we first read it.
            with contextlib.suppress(FileNotFoundError, ConnectionRefusedError, json.JSONDecodeError):
                with socket.socket(socket.AF_UNIX) as probe:
                    probe.settimeout(WAIT)
                    probe.connect(str(root / "serve" / f"{child.pid}.sock"))
                card = json.loads(peer_path(child.pid).read_text())
                return child, card["session"]
            time.sleep(0.05)

    try:
        mcp_contract(home, project, serve)
        (root / "mcp.json").unlink()
        (project / ".mcp.json").unlink()
        with terminal("attach", "one", "two") as pane:
            pane.until("Usage: agent attach [session id].")
            pane.exit(1)
        with terminal("--on", "local", "--model", "claude-sonnet-9", "--", "--help", "as text") as pane:
            pane.until("Studio fixture reply.")
            request = REQUESTS.get(timeout=WAIT)
            assert "--help as text" in json.dumps(request["messages"])
            card = json.loads(next((root / "peers").glob("*.json")).read_text())
            assert card["cwd"] == str(project.resolve())
            first = card["session"]
            pane.send("/detach\r")
            pane.until("Detached")
            pane.exit()
        with terminal("attach", first[:-1]) as pane:
            pane.until("Studio fixture reply.")
            pane.send("/quit\r")
            pane.until(f"agent --resume {first}")
            pane.exit()
        with terminal("attach", first[:-1]) as pane:
            pane.until("Studio fixture reply.")
            pane.send("/quit\r")
            pane.exit()
        with terminal("-r") as pane:
            pane.until("Current workspace")
            pane.until("enter resume")
            pane.send("\r")
            pane.until("Studio fixture reply.")
            pane.send("/quit\r")
            pane.exit()
        with terminal("acp", "--login") as pane:
            pane.until("Account (subscription)")
            pane.send("\x1b")
            time.sleep(0.2)
            pane.send("/quit\r")
            pane.exit()
        print("PASS tty prompt after --, active and disk prefix, detach, session picker, acp login")
        forever, other = serve(0, "--placed", "Placement fixture", "--missing-cwd", "/fixture/missing", "--title", "Test starter", "--started-by", first)
        starter = json.loads(peer_path(forever.pid).read_text())
        assert starter["started_by"] == first and starter["title"] == "Test starter", starter
        with terminal("attach", other) as pane:
            pane.until("Placement fixture")
            pane.until("is not on this computer")
            pane.send("/detach\r")
            pane.exit()
        expiry, saved = serve(1, "Save this turn.")
        REQUESTS.get(timeout=WAIT)
        with terminal("attach") as pane:
            listing = pane.until("Attach to [1-2]")
            assert other in listing and saved in listing
            forever.terminate()
            forever.wait(timeout=WAIT)
            pane.send("1\n" if listing.index(other) < listing.index(saved) else "2\n")
            pane.until(f"Session {other} has just ended.")
            pane.exit(1)
        forever, _ = serve(0)
        started = time.monotonic()
        # A window with no prompts or model updates leaves the writer idle for a real ping interval.
        with socket.socket(socket.AF_UNIX) as watcher:
            watcher.settimeout(WAIT)
            watcher.connect(str(root / "serve" / f"{forever.pid}.sock"))
            send(watcher, protocol=5, version="fixture", capabilities=["events"])
            with watcher.makefile() as incoming:
                previous = time.monotonic()
                for line in incoming:
                    now = time.monotonic()
                    assert now - started < WAIT
                    if json.loads(line).get("ping"):
                        assert 4.7 < now - previous < 10, now - previous
                        break
                    previous = now
                else:
                    raise AssertionError("Server closed the idle connection")
        print(f"PASS idle ping after {now - previous:.1f} s")
        cmux = shim(home, "bundled-cmux", 'echo "$*" >> "$HOME/cmux.log"\nif [ "$1" = clear-status ]; then exec sleep 45; fi')
        multiplexed = dict(env, CMUX_BUNDLED_CLI_PATH=cmux, CMUX_SURFACE_ID="fixture", REX_SESSION="session:1", REX_BLOCK="block:2")
        reporting, _ = serve(0, "Rex and cmux.", environment=multiplexed)
        system = json.dumps(REQUESTS.get(timeout=WAIT)["system"])
        assert "<terminal>" in system and "REX_SESSION=session:1" in system and "REX_BLOCK=block:2" in system
        deadline = time.monotonic() + WAIT
        while True:
            log = home / "cmux.log"
            statuses = log.read_text() if log.exists() else ""
            if re.search("set-status agent Running.*set-status agent Idle", statuses, re.S):
                break
            assert time.monotonic() < deadline, statuses
            time.sleep(0.1)
        sent = time.monotonic()
        command(root / "serve" / f"{reporting.pid}.sock", "/quit")
        assert reporting.wait(timeout=WAIT) == 0
        duration = time.monotonic() - sent
        assert 2.8 < duration < 12 and "clear-status agent" in log.read_text(), duration
        print(f"PASS Rex prompt, cmux status and exit while cmux hung ({duration:.1f} s)")
        expiry.wait(timeout=85)
        elapsed = time.monotonic() - started
        assert elapsed > 40 and expiry.returncode == 0 and forever.poll() is None
        with terminal("attach", saved) as pane:
            pane.until("Studio fixture reply.")
            pane.send("/quit\r")
            pane.exit()
        assert hashlib.sha256(binary.read_bytes()).hexdigest() == digest, "The tested CLI changed during the run"
        print(f"PASS two-server list, ended selection, flags, idle one minute / disabled, saved reattach ({elapsed:.1f} s waiting)")
    finally:
        try:
            stop_sessions()
        finally:
            for child in children:
                if child.poll() is None:
                    child.terminate()
                child.wait(timeout=WAIT)


if __name__ == "__main__":
    if sys.platform != "darwin" or len(sys.argv) != 2 or not __debug__:
        raise SystemExit("Run on Studio with Python -B and the path to the debug binary.")
    with tempfile.TemporaryDirectory(prefix="ade-t3-6517-pty-", dir="/tmp") as work, http.server.ThreadingHTTPServer(("127.0.0.1", 0), Model) as api:
        threading.Thread(target=api.serve_forever, daemon=True).start()
        try:
            exercise(Path(sys.argv[1]).resolve(strict=True), Path(work), f"http://127.0.0.1:{api.server_port}")
        finally:
            api.shutdown()
