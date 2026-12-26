from lib import *
say("session", SESSION, "scale", js("global.display.get_monitor_scale(0)"), "windows", windows())
js("Main.overview.hide()")
time.sleep(2)
shot("00-desktop")
env = session_env()
print({k: v for k, v in env.items() if k in ("DISPLAY", "WAYLAND_DISPLAY", "XAUTHORITY", "GDK_BACKEND", "XDG_SESSION_TYPE", "XDG_CURRENT_DESKTOP")})
def start(name, args=(), extra=None, seconds=25):
    log = open(f"{OUT}/{name}.log", "wb")
    app = subprocess.Popen([ADE, *args], env={**env, **(extra or {})}, stdout=log, stderr=log, cwd="/home/tester/work")
    found = wait(lambda: app.poll() is not None or [w for w in windows() if w["pid"] == app.pid], seconds)
    time.sleep(6)
    say(name, "exit", app.poll(), "windows", windows())
    shot(name)
    print(open(f"{OUT}/{name}.log").read()[-5000:])
    return app
# As a double click in the file manager: the dialog, and its button that opens the instructions.
app = start("01-as-unpacked")
print("log", open("/home/tester/.agents/app/ade.log").read()[-600:])
key("enter"); wait(lambda: app.poll() is not None, 5); time.sleep(8)
say("after Show how", app.poll(), [(w["title"], w["cls"]) for w in windows()], subprocess.run("pgrep -af 'chrome.*desktop.md' | head -1", shell=True, capture_output=True, text=True).stdout[:300]); shot("02-show-how")
subprocess.run(["pkill", "chrome"]); time.sleep(1)
# No XWayland: the app draws only through X11.
if SESSION == "wayland":
    app = subprocess.run(["timeout", "10", ADE], env={k: v for k, v in env.items() if k not in ("DISPLAY", "XAUTHORITY")}, capture_output=True, text=True, cwd="/home/tester/work"); say("without DISPLAY", app.returncode, app.stderr[-600:])
