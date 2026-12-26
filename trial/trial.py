import shutil, zlib, struct, http.server, threading, sys
from lib import *

WORK = "/home/tester/work/demo"
env0 = session_env()
def sh(*args, **more): return subprocess.run(args, env=env0, capture_output=True, text=True, timeout=30, **more)
def settle(n=1.5): time.sleep(n)
def stop():
    for p in ours():
        try: os.kill(p, 9)
        except OSError: pass
    settle(2)

js("Main.overview.hide()"); js("Main.messageTray.getSources().forEach(s => s.destroy())")
os.makedirs(WORK, exist_ok=True)
open(f"{WORK}/README.md", "w").write("# Demo\n\nProject for the trial.\n")
os.makedirs("/home/tester/drop", exist_ok=True)
open("/home/tester/drop/dropped.txt", "w").write("dropped from the file manager\n")
subprocess.run("git init -q . && git -c user.name=t -c user.email=t@t add . && git -c user.name=t -c user.email=t@t commit -qm first", shell=True, cwd=WORK)
sh("python3", "-c", "from PIL import Image, ImageDraw; i=Image.new('RGB',(320,200),'orange'); ImageDraw.Draw(i).rectangle((40,40,200,150),fill='blue'); i.save('/home/tester/drop/picture.png')")

# ---- A: as a user starts it, no port, first run
app = launch(name="A")
def a1():
    began = time.time(); w = wait(main, 40); took = round(time.time() - began, 1)
    if not w: raise Exception(f"no window, exit {app.poll()}, {open(f'{OUT}/A.log').read()[-3000:]}")
    settle(8); return took, main()
step("a1-first-start", a1)
def a2():
    second = launch(name="A-second"); code = second.wait(30); return "exit", code, len([w for w in windows() if w["pid"] in ours()]), "windows, focus", main()["focus"]
step("a2-second-start", a2)
def a3():
    key("super", "h"); settle(); hidden = main()["min"]; code = launch(name="A-second").wait(30); settle(2); return "minimized", hidden, "exit", code, "after", main()["min"], main()["focus"]
step("a3-second-start-raises", a3)
def a4():
    handler = sh("xdg-mime", "query", "default", "x-scheme-handler/agent").stdout.strip()
    opened = sh("xdg-open", "agent://new?prompt=Hello%20from%20a%20link"); settle(4)
    return handler, opened.returncode, opened.stderr[-300:], main()["focus"]
step("a4-deep-link", a4)
def a5():
    # The close button at the right end of the title bar.
    w = main(); x, y, fw, _ = w["frame"]; click(x + fw - 20, y + 18); settle(5); return "exit", app.poll(), "window", bool(main())
step("a5-close-button", a5)
if app.poll() is None: app.kill(); app.wait()
print(open(f"{OUT}/A.log").read()[-3000:])
print("ade.log", open("/home/tester/.agents/app/ade.log").read()[-3000:] if os.path.exists("/home/tester/.agents/app/ade.log") else None)
def a6():
    subprocess.Popen(["xdg-open", "agent://new?prompt=Cold%20link"], env=env0, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL); wait(main, 30); settle(6); shot("a6-cold-link-window")
    w = main(); key("ctrl", "q"); key("ctrl", "q"); settle(5); return "window", w, "after ctrl+q", main(), "processes", len(ours())
step("a6-cold-deep-link", a6)
stop()

# ---- B: driven, with a fake agent
shutil.rmtree("/home/tester/.agents", ignore_errors=True); os.makedirs("/home/tester/.agents/app")
records = [dict(id=i, title=t, cwd=WORK, updated=n, command=[ADE, "--fake-agent"]) for n, (i, t) in enumerate((("a", "Alpha"), ("b", "Beta")))]
with open("/home/tester/.agents/app/index.log", "wb") as f:
    for r in records:
        p = json.dumps(r).encode(); f.write(struct.pack("<II", len(p), zlib.crc32(p)) + p)
app = launch("--remote-debugging-port=28500", name="B", ADE_ONBOARDING="off", ADE_ALL_PROVIDERS="on", ADE_FAKE_CHUNKS="3", ADE_FAKE_RATE="1000", ADE_FAKE_REPLY="See https://example.com/docs for more.")
wait(main, 40); page = Page(28500); wait(lambda: page.js(f"!!{MESSAGE}"), 30); settle(3)
value = lambda: page.js(VALUE)
def clear(): page.click(MESSAGE); key("ctrl", "a"); key("back")
step("b01-window", lambda: (main(), page.js("[innerWidth, innerHeight, devicePixelRatio, navigator.userAgent]")))
def b02():
    x, y, w, h = main()["frame"]; a = main()["frame"]; drag((x + w / 2, y + 16), (x + w / 2 + 120, y + 16 + 60)); return a, main()["frame"]
step("b02-move", b02)
def b03():
    x, y, w, h = main()["frame"]; drag((x + w + 4, y + h + 4), (x + w - 196, y + h - 116)); r = main()["frame"]; settle(); return (w, h), r, page.js("[innerWidth, innerHeight]")
step("b03-resize-corner", b03)
def b04():
    out = []
    x, y, w, h = main()["frame"]; click(x + w / 2, y + 16, times=2); settle(2); out.append((main()["max"], main()["frame"], page.js("[innerWidth, innerHeight]"))); shot("b04-maximized")
    x, y, w, h = main()["frame"]; click(x + w / 2, y + 16, times=2); settle(2); out.append((main()["max"], main()["frame"], page.js("[innerWidth, innerHeight]")))
    return out
step("b04-maximize-titlebar", b04)
def b05():
    page.click(MESSAGE); key("f11"); settle(2); a = (main()["full"], main()["frame"], page.js("[innerWidth, innerHeight]")); shot("b05-full"); key("f11"); settle(2); return a, (main()["full"], main()["frame"], page.js("[innerWidth, innerHeight]"))
step("b05-fullscreen", b05)
def b06():
    clear(); typed("Hello, World! 123"); return value()
key("ctrl", "alt", "b"); settle()
step("b06-typing", b06)
def source(n): return print("source", n, js(f"Object.values(Main.panel.statusArea.keyboard._inputSourceManager.inputSources)[{n}].activate(false)"))
sh("gsettings", "set", "org.gnome.desktop.input-sources", "sources", "[('xkb','us'),('xkb','us+intl'),('xkb','pl'),('ibus','libpinyin')]")
sh("gsettings", "set", "org.gnome.desktop.input-sources", "xkb-options", "['compose:menu']")
settle(3)
def b07():
    clear(); source(1); settle(); typed("'e\"a~n `o"); a = value(); clear(); source(2); settle()
    for c in "acelnosxz": key("ralt", c)
    b = value(); clear(); source(0); settle()
    for c in ("menu", "o", "c"): key(c)
    c = value(); return dict(intl=a, polish=b, compose=c)
step("b07-dead-keys", b07)
def b08():
    clear(); source(3); settle(3); typed("nihao"); settle(2); shot("b08-ime-preedit"); mid = value(); key(" "); settle(); a = value(); source(0); settle(); return dict(preedit=mid, committed=a, sources=js("Object.values(Main.panel.statusArea.keyboard._inputSourceManager?.inputSources ?? {}).map(s => s.id)"), bus=sh("ibus", "engine").stdout)
step("b08-ime", b08)
def b09():
    clear(); key("ctrl", "k"); settle(); a = page.js("document.activeElement?.closest('[role=dialog]') != null || !!document.querySelector('[role=dialog]')"); shot("b09-palette"); key("esc"); settle()
    before = page.js("document.querySelector('.workspace')?.className + '|' + document.querySelector('.workspace')?.outerHTML.slice(0, 300)"); key("ctrl", "b"); settle(); after = page.js("document.querySelector('.workspace')?.className + '|' + document.querySelector('.workspace')?.outerHTML.slice(0, 300)"); shot("b09-sidebar"); key("ctrl", "b"); return dict(palette=a, sidebar=before != after)
step("b09-shortcuts", b09)
def b10a(): clear(); typed("one "); return value()
step("b10a-before", b10a)
editor = subprocess.Popen(["gnome-text-editor", "--standalone", f"{WORK}/README.md"], env=env0, stderr=subprocess.DEVNULL)
ed = lambda: next((w for w in windows() if "editor" in (w["cls"] or "").lower()), None)
def b10():
    wait(ed, 20); settle(2); e = ed()["focus"]
    for _ in range(3):
        key("alt", "tab"); settle(); typed("x"); 
        if not main()["focus"]: return "alt+tab did not give the app", windows()
        got = value(); key("alt", "tab"); settle()
    return dict(editor_focused=e, value=value(), app_focus_now=main()["focus"], last=got)
step("b10-focus-back", b10)
def act(find):
    test = f"[{','.join(map(str, ours()))}].includes(w.get_pid()) && w.window_type === 0" if find is None else f"(w.wm_class ?? '').toLowerCase().includes('{find}')"
    js(f"global.get_window_actors().map(a => a.meta_window).find(w => {test}).activate(global.get_current_time())"); settle()
def b11():
    act("editor"); key("ctrl", "a"); key("ctrl", "c"); settle(); act(None); clear(); key("ctrl", "v"); settle(); into = value()
    clear(); typed("copied out of the app"); key("ctrl", "a"); key("ctrl", "c"); settle()
    native = sh("wl-paste", "-n").stdout if SESSION == "wayland" else sh("xclip", "-selection", "clipboard", "-o").stdout
    act("editor"); key("ctrl", "a"); key("ctrl", "v"); settle(); key("ctrl", "s"); settle(); saved = open(f"{WORK}/README.md").read()
    return dict(into=into, native=native, editor=saved)
step("b11-clipboard-text", b11)
if editor.poll() is None: editor.kill()
def b12():
    act(None); clear(); picture = open("/home/tester/drop/picture.png", "rb")
    if SESSION == "wayland": keep = subprocess.Popen(["wl-copy", "-t", "image/png"], stdin=picture, env=env0)
    else: keep = subprocess.Popen(["xclip", "-selection", "clipboard", "-t", "image/png"], stdin=picture, env=env0)
    settle(); act(None); page.click(MESSAGE); key("ctrl", "v"); settle(2)
    return page.js("[...document.querySelectorAll('[data-testid=chat] img, [data-testid=chat] [class*=attach]')].map(e => e.tagName + ' ' + (e.alt || e.className) + ' ' + (e.naturalWidth ?? '')).slice(0, 6)"), value()
step("b12-clipboard-image", b12)
def b13():
    js(f"(() => {{ const w = global.get_window_actors().map(a => a.meta_window).find(w => [{','.join(map(str, ours()))}].includes(w.get_pid()) && w.window_type === 0); w.unmaximize(3); w.move_resize_frame(true, 640, 60, 940, 800) }})()"); settle(2)
    files = subprocess.Popen(["nautilus", "--new-window", "/home/tester/drop"], env=env0, stderr=subprocess.DEVNULL)
    find = lambda: next((w for w in windows() if "nautilus" in (w["cls"] or "").lower()), None); wait(find, 20); settle(2)
    js("(() => { const w = global.get_window_actors().map(a => a.meta_window).find(w => (w.wm_class ?? '').toLowerCase().includes('nautilus')); w.unmaximize(3); w.move_resize_frame(true, 75, 60, 540, 500) })()"); settle(2); shot("b13-before-drop")
    x, y, w, h = find()["frame"]; ox, oy = page.origin(); mx, my, _w, _h = page.box(MESSAGE)
    # The first icon of the grid, right of the places sidebar.
    a, b = (x + 70, y + 95), (ox + mx, oy + my)
    hand.move(*a); time.sleep(0.3); hand.button(True); time.sleep(0.3)
    for i in range(1, 41): hand.move(a[0] + (b[0] - a[0]) * i / 40, a[1] + (b[1] - a[1]) * i / 40); time.sleep(0.04)
    time.sleep(0.8); shot("b13-dragging"); hand.button(False); settle(2.5)
    got = page.js("document.querySelector('[data-testid=chat]').innerText.slice(-600)")
    return find()["frame"], dict(named="dropped.txt" in got or "picture" in got, tail=got[-300:], value=value())
step("b13-drop-file", b13)
sh("nautilus", "-q"); sh("pkill", "nautilus"); settle()
def b14():
    act(None); page.click(MESSAGE); key("ctrl", "a"); key("back"); typed("go"); key("enter"); settle(5)
    return page.js("document.querySelector('[data-testid=chat]').innerText.slice(-500)")
step("b14-fake-turn", b14)
def b15():
    before = {w["cls"] for w in windows()}; print(sh("xdg-settings", "get", "default-web-browser"))
    page.click("[...document.querySelectorAll('[data-testid=chat] a')].filter(e => e.textContent.includes('example.com')).at(-1)"); settle(10)
    return page.targets(), [(w["cls"], w["title"], w["type"]) for w in windows()], sh("sh", "-c", "pgrep -af example.com | cut -c1-200 | head -2").stdout
step("b15-link", b15)
def b16():
    act(None); key("ctrl", "shift", "j"); settle(3); sh("pkill", "chrome")
    page.click("document.querySelector('input[placeholder^=\"Search, or type\"]')"); typed("example.com"); key("enter"); settle(8); shot("b16-page"); out = page.targets()
    # A page typed into with real keys, then back to the composer.
    page.click(MESSAGE); typed("back"); return out, value()
step("b16-browser-tab", b16)
def b17():
    key("ctrl", "alt", "b"); settle(); clear(); key("ctrl", "j"); settle(3); typed("echo real-$((40+2)) > /tmp/ade-term; tty; echo $XDG_SESSION_TYPE $GDK_BACKEND $DISPLAY"); key("enter"); settle(2)
    return open("/tmp/ade-term").read() if os.path.exists("/tmp/ade-term") else None
step("b17-terminal", b17)
def b17b():
    # The sandbox of a page: its own user namespace and a seccomp filter, and no --no-sandbox anywhere.
    own = os.readlink("/proc/self/ns/user"); out = []
    for p in ours():
        try: line = open(f"/proc/{p}/cmdline").read(); status = open(f"/proc/{p}/status").read()
        except OSError: continue
        kind = line.split("--type=")[1].split("\0")[0].split(" ")[0] if "--type=" in line else "browser"
        try: ns = os.readlink(f"/proc/{p}/ns/user") != own
        except OSError: ns = "unreadable"
        out.append((kind, "ns " + str(ns), "seccomp " + status.split("Seccomp:")[1].split()[0], "no-sandbox" in line))
    return out
step("b17b-sandbox", b17b)
def b17c():
    # The folder chooser of Add project, through the portal or GTK's own.
    act(None); page.click(MESSAGE); key("ctrl", "k"); settle(); typed("Add project"); key("enter"); settle()
    page.click(text("Local folder", "[role=option]")); settle(); shot("b17c-local-folder"); page.click("[...document.querySelectorAll('button')].find(e => /^Open in (Finder|Explorer|Files)/.test(e.getAttribute('aria-label') ?? e.textContent))"); settle(4)
    dialogs = [(w["title"], w["cls"], w["type"], w["wtype"], w["focus"], w["frame"]) for w in windows()]; shot("b17c-chooser")
    key("esc"); settle(2); after = [(w["title"], w["cls"]) for w in windows()]; key("esc"); key("esc"); key("esc"); settle()
    return dialogs, "after escape", after
step("b17c-folder-dialog", b17c)
def b17d():
    # A desktop notification of a turn that ends while another window has the focus, and a click on it.
    print(page.js("""(async () => { const i = window.__TAURI_INTERNALS__.invoke; for (const [n, v] of [["inAppNotificationsEnabled", false], ["notificationMode", "notifications"]]) await i("set_setting", {project: null, path: ["notifications", n], value: v}); })()"""))
    js("global.get_window_actors().map(a => a.meta_window).filter(w => [%s].includes(w.get_pid())).forEach(w => w.minimize())" % ",".join(map(str, ours()))); settle()
    monitor = subprocess.Popen("exec dbus-monitor --session \"interface='org.freedesktop.Notifications'\" > /home/tester/out/notify.txt", shell=True, env=env0); settle()
    print(page.js("window.__TAURI_INTERNALS__.invoke('send_prompt', {id: 'a', text: 'Check this', attachments: []}).then(() => 'sent')")); settle(4)
    notes = js("Main.messageTray.getSources().flatMap(s => s.notifications.map(n => [s.title, n.title, n.body ?? n.bannerBodyText]))"); shot("b17d-notification"); monitor.kill(); print(open("/home/tester/out/notify.txt").read()[-1500:])
    js("Main.messageTray.getSources().flatMap(s => s.notifications).filter(n => /Alpha/.test(n.title)).forEach(n => n.activate())"); settle(3)
    return dict(notes=notes, minimized=main()["min"], focus=main()["focus"], thread=page.js("document.querySelector('[data-testid=chat]').dataset.thread"))
step("b17d-notification", b17d)
def b17e():
    page.js("window.__TAURI_INTERNALS__.invoke('send_prompt', {id: 'a', text: 'hold', attachments: []})"); settle(3)
    held = sh("gnome-session-inhibit", "--list").stdout; page.js("window.__TAURI_INTERNALS__.invoke('cancel_turn', {id: 'a'})"); return held
step("b17e-keep-awake", b17e)
step("b18-idle-cpu", lambda: ("seconds of CPU in 60 s", cpu(app.pid)))
def b18b():
    page.js("""window.__TAURI_INTERNALS__.invoke("set_setting", {project: null, path: ["run_in_background"], value: true})"""); settle()
    act(None); key("alt", "f4"); settle(3); closed = main(); running = app.poll() is None; shot("b18b-closed"); code = launch("--remote-debugging-port=28500", name="A-second").wait(30); settle(3)
    return "window after close", closed, "still runs", running, "second start", code, "window back", bool(main()), "focus", main() and main()["focus"]
step("b18b-background", b18b)
def b19():
    key("ctrl", "q"); key("ctrl", "q"); settle(6); return "exit", app.poll(), "window", bool(main())
step("b19-quit", b19)
print(open(f"{OUT}/B.log").read()[-4000:])

# ---- C: scale 2
stop()
def c1():
    if True:
        dest, path = "org.gnome.Mutter.DisplayConfig", "/org/gnome/Mutter/DisplayConfig"
        serial, monitors, logical, _p = call(dest, path, dest, "GetCurrentState")
        (connector, *_x), modes, _q = monitors[0]
        mode = next(m for m in modes if m[6].get("is-current", True)); print("scales", mode[5])
        call(dest, path, dest, "ApplyMonitorsConfig", "(uua(iiduba(ssa{sv}))a{sv})", (serial, 1, [(0, 0, 2.0, 0, True, [(connector, mode[0], {})])], {}))
    settle(4); global app, page
    app = launch("--remote-debugging-port=28500", name="C", ADE_ONBOARDING="off", ADE_ALL_PROVIDERS="on"); wait(main, 40); page = Page(28500); wait(lambda: page.js(f"!!{MESSAGE}"), 30); settle(5)
    clear(); typed("At scale two"); shot("c1-scale-2")
    return main(), page.js("[innerWidth, innerHeight, devicePixelRatio]"), value(), "monitor scale", js("global.display.get_monitor_scale(0)")
step("c1-scale", c1)
stop()
# ---- D: Ubuntu's fractional scaling, Wayland only
def d1():
    sh("gsettings", "set", "org.gnome.mutter", "experimental-features", "['scale-monitor-framebuffer']"); settle(3)
    dest, path = "org.gnome.Mutter.DisplayConfig", "/org/gnome/Mutter/DisplayConfig"
    serial, monitors, logical, _p = call(dest, path, dest, "GetCurrentState")
    (connector, *_x), modes, _q = monitors[0]; print("scales", modes[0][5])
    scale = min(modes[0][5], key=lambda s: abs(s - 1.5))
    call(dest, path, dest, "ApplyMonitorsConfig", "(uua(iiduba(ssa{sv}))a{sv})", (serial, 1, [(0, 0, scale, 0, True, [(connector, modes[0][0], {})])], {})); settle(4)
    global app, page
    app = launch("--remote-debugging-port=28500", name="D", ADE_ONBOARDING="off", ADE_ALL_PROVIDERS="on"); wait(main, 40); page = Page(28500); wait(lambda: page.js(f"!!{MESSAGE}"), 30); settle(5); shot("d1-fractional")
    return scale, main(), page.js("[innerWidth, innerHeight, devicePixelRatio]")
if SESSION == "wayland": step("d1-scale", d1)
stop()
