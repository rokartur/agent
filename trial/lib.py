import json, os, subprocess, time, urllib.request
import gi
gi.require_version("Gio", "2.0")
from gi.repository import Gio, GLib

OUT = "/home/tester/out"
ADE = "/home/tester/apps/ADE/ade-tauri"
SESSION = os.environ["SESSION"]
bus = Gio.bus_get_sync(Gio.BusType.SESSION)

def call(dest, path, iface, method, sig=None, args=(), timeout=20000):
    result = bus.call_sync(dest, path, iface, method, GLib.Variant(sig, args) if sig else None, None, 0, timeout, None)
    return result.unpack() if result else None

def js(code):
    ok, text = call("org.gnome.Shell", "/org/gnome/Shell", "org.gnome.Shell", "Eval", "(s)", (code,))
    if not ok:
        return "ERR " + text
    return json.loads(text) if text else None

def shot(name):
    try:
        call("org.gnome.Shell.Screenshot", "/org/gnome/Shell/Screenshot", "org.gnome.Shell.Screenshot", "Screenshot", "(bbs)", (True, False, f"{OUT}/{name}.png"))
        print("shot", name, flush=True)
    except Exception as error:
        print("shot failed", name, error, flush=True)

def windows():
    return js("""global.get_window_actors().map(a => { const w = a.meta_window, r = w.get_frame_rect(), b = w.get_buffer_rect(); return {
      title: w.title, cls: w.wm_class, type: w.get_client_type() === 0 ? 'wayland' : 'x11', wtype: w.window_type, frame: [r.x, r.y, r.width, r.height], buffer: [b.x, b.y, b.width, b.height],
      max: w.get_maximized(), full: w.is_fullscreen(), min: w.minimized, focus: w.has_focus(), pid: w.get_pid(), deco: w.decorated, app: imports.gi.Shell.WindowTracker.get_default().get_window_app(w)?.get_id() ?? null }})""")

def session_env():
    env = dict(line.split("=", 1) for line in subprocess.run(["systemctl", "--user", "show-environment"], capture_output=True, text=True).stdout.splitlines() if "=" in line)
    env["HOME"] = "/home/tester"
    env["PATH"] = "/usr/local/bin:/usr/bin:/bin"
    return env

def wait(check, seconds=30, step=0.25):
    end = time.time() + seconds
    while time.time() < end:
        value = check()
        if value:
            return value
        time.sleep(step)
    return None

def say(*parts):
    print("##", *parts, flush=True)

US = {}
for start, row in ((2, "1234567890-="), (16, "qwertyuiop[]"), (30, "asdfghjkl;'`"), (43, "\\"), (44, "zxcvbnm,./"), (57, " ")):
    for i, c in enumerate(row): US[c] = (start + i, False)
for c, d in zip('!@#$%^&*()_+QWERTYUIOP{}ASDFGHJKL:"~|ZXCVBNM<>?', "1234567890-=qwertyuiop[]asdfghjkl;'`\\zxcvbnm,./"): US[c] = (US[d][0], True)
K = dict(esc=1, back=14, tab=15, enter=28, ctrl=29, shift=42, alt=56, ralt=100, up=103, left=105, right=106, down=108, delete=111, super=125, f11=87, f4=62, menu=127, home=102, end=107)

class Wayland:
    def __init__(self):
        dest, base = "org.gnome.Mutter.RemoteDesktop", "/org/gnome/Mutter/RemoteDesktop"
        self.path = call(dest, base, dest, "CreateSession")[0]
        self._("Start")
    def _(self, method, sig=None, args=()):
        call("org.gnome.Mutter.RemoteDesktop", self.path, "org.gnome.Mutter.RemoteDesktop.Session", method, sig, args)
    def code(self, code, down): self._("NotifyKeyboardKeycode", "(ub)", (code, down))
    def move(self, x, y):
        for _ in range(4):
            px, py, _m = js("global.get_pointer()")
            if abs(px - x) < 1 and abs(py - y) < 1: return
            self._("NotifyPointerMotionRelative", "(dd)", (float(x - px), float(y - py)))
            time.sleep(0.05)
    def button(self, down, n=0x110): self._("NotifyPointerButton", "(ib)", (n, down))

class X11:
    def _(self, *args): subprocess.run(["xdotool", *map(str, args)], env=session_env(), check=True)
    def code(self, code, down): self._("keydown" if down else "keyup", "Escape" if code == 1 else code + 8)
    def move(self, x, y): self._("mousemove", int(x), int(y))
    def button(self, down, n=0x110): self._("mousedown" if down else "mouseup", {0x110: 1, 0x112: 2, 0x111: 3}[n])

hand = Wayland() if SESSION == "wayland" else X11()

def key(*names):
    codes = [K[n] if n in K else US[n][0] for n in names]
    for c in codes: hand.code(c, True); time.sleep(0.03)
    for c in reversed(codes): hand.code(c, False); time.sleep(0.03)
    time.sleep(0.15)
def typed(text):
    for c in text:
        code, shift = US[c]
        if shift: hand.code(42, True)
        hand.code(code, True); time.sleep(0.01); hand.code(code, False)
        if shift: hand.code(42, False)
        time.sleep(0.03)
    time.sleep(0.3)
def click(x, y, n=0x110, times=1):
    hand.move(x, y); time.sleep(0.15)
    for _ in range(times): hand.button(True, n); time.sleep(0.04); hand.button(False, n); time.sleep(0.08)
    time.sleep(0.4)
def drag(a, b, steps=25, hold=0.3):
    hand.move(*a); time.sleep(0.2); hand.button(True); time.sleep(hold)
    for i in range(1, steps + 1):
        hand.move(a[0] + (b[0] - a[0]) * i / steps, a[1] + (b[1] - a[1]) * i / steps); time.sleep(0.03)
    time.sleep(0.6); hand.button(False); time.sleep(0.8)

class Page:
    """Reads the page over CDP. Input never goes this way."""
    def __init__(self, port):
        import websocket
        def found():
            try: return [t for t in json.load(urllib.request.urlopen(f"http://127.0.0.1:{port}/json", timeout=2)) if t["type"] == "page" and "tauri.localhost" in t["url"]]
            except Exception: return None
        targets = wait(found, 40)
        self.port, self.ws, self.n = port, websocket.create_connection(targets[0]["webSocketDebuggerUrl"], suppress_origin=True, timeout=30), 0
    def targets(self): return [(t["type"], t["url"][:120], t["title"]) for t in json.load(urllib.request.urlopen(f"http://127.0.0.1:{self.port}/json", timeout=5))]
    def js(self, code):
        self.n += 1
        self.ws.send(json.dumps({"id": self.n, "method": "Runtime.evaluate", "params": {"expression": code, "awaitPromise": True, "returnByValue": True}}))
        while True:
            answer = json.loads(self.ws.recv())
            if answer.get("id") == self.n:
                result = answer["result"]
                return "ERR " + result["exceptionDetails"].get("exception", {}).get("description", "")[:300] if "exceptionDetails" in result else result["result"].get("value")
    def box(self, find):
        return self.js("(() => { const e = %s; if (!e) return null; const r = e.getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2, r.width, r.height] })()" % find)
    def origin(self):
        w, (iw, ih, _d) = main(), self.js("[innerWidth, innerHeight, devicePixelRatio]")
        x, y, fw, fh = w["frame"]
        self.k = fw / iw
        return x, y + fh - ih * self.k
    def click(self, find, **more):
        box = wait(lambda: self.box(find), 8)
        if not box: raise Exception(f"not on the page: {find}")
        x, y = self.origin()
        click(x + box[0] * self.k, y + box[1] * self.k, **more)

def ours():
    return {int(p) for p in subprocess.run(["pgrep", "-f", "^" + ADE], capture_output=True, text=True).stdout.split()}
def main():
    pids = ours()
    found = [w for w in windows() if w["pid"] in pids and w["wtype"] == 0]
    return found[0] if found else None
def label(text, tag=""): return f"""document.querySelector('{tag}[aria-label="{text}"]')"""
def text(words, tag="button"): return f"""[...document.querySelectorAll('{tag}')].filter(e => e.getClientRects().length && e.textContent.includes({json.dumps(words)})).at(-1)"""
MESSAGE = """document.querySelector('[data-testid=chat] textarea[aria-label="Message"], [data-testid=chat] [role=textbox]')"""
VALUE = f"(e => e && (e.value ?? e.innerText))({MESSAGE})"

def step(name, run):
    try: say(name, "=>", run())
    except Exception as error:
        import traceback
        say(name, "FAILED", repr(error)); traceback.print_exc()
    shot(name.split()[0])
def launch(*args, name="app", **extra):
    log = open(f"{OUT}/{name}.log", "ab")
    return subprocess.Popen([ADE, *args], env={**session_env(), **extra}, stdout=log, stderr=log, cwd="/home/tester/work")
def cpu(pid, seconds=60):
    def total():
        import glob
        stats = {}
        for f in glob.glob("/proc/[0-9]*/stat"):
            try: s = open(f).read()
            except OSError: continue
            rest = s.rsplit(")", 1)[1].split(); stats[int(f.split("/")[2])] = (int(rest[1]), int(rest[11]) + int(rest[12]))
        tree, more = {pid}, True
        while more:
            new = {p for p, (parent, _) in stats.items() if parent in tree} - tree; tree |= new; more = bool(new)
        return sum(stats[p][1] for p in tree if p in stats) / os.sysconf("SC_CLK_TCK")
    a = total(); time.sleep(seconds); return round(total() - a, 2)
