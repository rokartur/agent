// Prototype of the focus keeper the Linux window module (ade/tauri/src/linux_window) runs in the app, as a separate X client
// for the container experiments: it lets the window tests try the policy against the packaged app without a rebuild, and is the
// reference the Rust module is checked against (same events in, same X requests out).
//
// The problem it answers (tauri-apps/tauri#16251, #16351): under a window manager GTK answers WM_TAKE_FOCUS by moving the X input
// focus to its own 1x1 focus window, a sibling of the X11 host that holds Chromium's windows, so a key goes to GTK and is lost.
// Without a window manager the focus is PointerRoot and the key follows the pointer into Chromium's window, which is why nothing
// shows there. The keeper puts the focus on Chromium's window whenever GTK has just taken it for a window of this application.
//
// What it touches: it selects FocusChange (XInput2 focus events, which carry the server time) and SubstructureNotify on the one
// toplevel it is given and the windows below it. It grabs no key, reads no key, and asks for the focus only when a window of
// this application's own tree has just got it, with the time of that very event, so the server drops the request if anything
// else took the focus since.
//
// Usage: xfocus-keeper <toplevel xid, decimal or 0x..> [seconds]
#include <X11/Xlib.h>
#include <X11/extensions/XInput2.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <sys/select.h>

#define MAX_B 16
static Display *dpy;
static Window toplevel;
static int xi_opcode;
static struct timespec t0;

static Window focus_win;           /* F: GTK's 1x1 focus window(s) */
static Window focus_wins[4];
static int n_focus;
static Window hosts[4];
static int n_hosts;
static Window browsers[MAX_B];
static int n_browsers;
static Window last_browser;        /* the browser window that last had the focus */

static double now(void) {
  struct timespec t;
  clock_gettime(CLOCK_MONOTONIC, &t);
  return (t.tv_sec - t0.tv_sec) + (t.tv_nsec - t0.tv_nsec) / 1e9;
}

static int ignore_errors(Display *d, XErrorEvent *e) { (void)d; (void)e; return 0; }

static void select_focus(Window w) {
  unsigned char bits[XIMaskLen(XI_LASTEVENT)] = {0};
  XISetMask(bits, XI_FocusIn);
  XISetMask(bits, XI_FocusOut);
  XIEventMask m = {.deviceid = XIAllMasterDevices, .mask_len = sizeof bits, .mask = bits};
  XISelectEvents(dpy, w, &m, 1);
}

static int in_list(Window w, Window *list, int n) {
  for (int i = 0; i < n; i++) if (list[i] == w) return 1;
  return 0;
}

/* Reads the tree under the toplevel: tiny children are GTK's focus windows, the others are hosts, and a host's children are the
 * browsers' windows. Selects the events it needs on each. */
static void scan(void) {
  Window r, p, *kids = NULL;
  unsigned n = 0;
  n_focus = n_hosts = n_browsers = 0;
  XSelectInput(dpy, toplevel, SubstructureNotifyMask);
  select_focus(toplevel);
  if (!XQueryTree(dpy, toplevel, &r, &p, &kids, &n)) return;
  for (unsigned i = 0; i < n; i++) {
    XWindowAttributes a;
    if (!XGetWindowAttributes(dpy, kids[i], &a)) continue;
    select_focus(kids[i]);
    if (a.width <= 2 && a.height <= 2) {
      if (n_focus < 4) focus_wins[n_focus++] = kids[i];
      continue;
    }
    if (n_hosts < 4) hosts[n_hosts++] = kids[i];
    XSelectInput(dpy, kids[i], SubstructureNotifyMask);
    Window *bk = NULL;
    unsigned nb = 0;
    if (XQueryTree(dpy, kids[i], &r, &p, &bk, &nb)) {
      for (unsigned j = 0; j < nb && n_browsers < MAX_B; j++) {
        XWindowAttributes b;
        if (!XGetWindowAttributes(dpy, bk[j], &b)) continue;
        select_focus(bk[j]);
        browsers[n_browsers++] = bk[j];
      }
      if (bk) XFree(bk);
    }
  }
  if (kids) XFree(kids);
  (void)focus_win;
}

static Window target(void) {
  XWindowAttributes a;
  if (last_browser && in_list(last_browser, browsers, n_browsers) && XGetWindowAttributes(dpy, last_browser, &a) && a.map_state == IsViewable) return last_browser;
  for (int i = 0; i < n_browsers; i++)
    if (XGetWindowAttributes(dpy, browsers[i], &a) && a.map_state == IsViewable) return browsers[i];
  return None;
}

/* At most 6 corrections in a second: a window manager that takes the focus back every time must not start a fight. */
static double stamps[6];
static int stamp_at;
static double quiet_until;
static int allowed(void) {
  double t = now();
  if (t < quiet_until) return 0;
  double oldest = stamps[stamp_at];
  if (oldest != 0 && t - oldest < 1.0) {
    quiet_until = t + 3.0;
    printf("[%8.3f] keeper: 6 corrections within a second, standing down for 3 s\n", t);
    return 0;
  }
  stamps[stamp_at] = t;
  stamp_at = (stamp_at + 1) % 6;
  return 1;
}

static const char *detail_name(int d) {
  static const char *names[] = {"Ancestor", "Virtual", "Inferior", "Nonlinear", "NonlinearVirtual", "Pointer", "PointerRoot", "DetailNone"};
  return d >= 0 && d < 8 ? names[d] : "?";
}
static const char *mode_name(int m) {
  static const char *names[] = {"Normal", "Grab", "Ungrab", "WhileGrabbed", "PassiveGrab", "PassiveUngrab"};
  return m >= 0 && m < 6 ? names[m] : "?";
}

static void correct(int deviceid, Time time, const char *why) {
  Window t = target();
  if (t == None) { printf("[%8.3f] keeper: %s, but no browser window yet\n", now(), why); return; }
  if (!allowed()) return;
  XISetFocus(dpy, deviceid, t, time);
  XFlush(dpy);
  printf("[%8.3f] keeper: %s -> focus to 0x%lx (time %lu)\n", now(), why, t, (unsigned long)time);
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: xfocus-keeper <toplevel xid> [seconds]\n"); return 2; }
  toplevel = strtoul(argv[1], NULL, 0);
  double seconds = argc > 2 ? atof(argv[2]) : 60;
  setvbuf(stdout, NULL, _IOLBF, 0);
  clock_gettime(CLOCK_MONOTONIC, &t0);
  dpy = XOpenDisplay(NULL);
  if (!dpy) { fprintf(stderr, "no display\n"); return 1; }
  XSetErrorHandler(ignore_errors);
  int ev, err;
  if (!XQueryExtension(dpy, "XInputExtension", &xi_opcode, &ev, &err)) { fprintf(stderr, "no XInput\n"); return 1; }
  int major = 2, minor = 0;
  if (XIQueryVersion(dpy, &major, &minor) != Success) { fprintf(stderr, "no XInput 2\n"); return 1; }
  scan();
  XFlush(dpy);
  printf("[%8.3f] keeper on toplevel 0x%lx: %d focus window(s), %d host(s), %d browser(s)\n", now(), toplevel, n_focus, n_hosts, n_browsers);
  int fd = ConnectionNumber(dpy);
  /* A focus on the toplevel itself is judged after a moment: GTK's own move to its focus window follows within milliseconds. */
  double judge_at = 0;
  int judge_device = 0;
  Time judge_time = 0;
  while (now() < seconds) {
    while (XPending(dpy)) {
      XEvent e;
      XNextEvent(dpy, &e);
      if (e.type == GenericEvent && e.xcookie.extension == xi_opcode && XGetEventData(dpy, &e.xcookie)) {
        XIFocusInEvent *f = e.xcookie.data;
        if (f->evtype == XI_FocusIn || f->evtype == XI_FocusOut) {
          int in = f->evtype == XI_FocusIn;
          int real = f->detail == NotifyAncestor || f->detail == NotifyNonlinear;   /* this window is the one that got / lost the focus */
          int grab = f->mode == NotifyGrab || f->mode == NotifyWhileGrabbed || f->mode == XINotifyPassiveGrab;
          printf("[%8.3f] %-8s win=0x%lx %s mode=%s detail=%s time=%lu dev=%d\n", now(), in ? "FocusIn" : "FocusOut", f->event,
                 f->event == toplevel ? "T" : in_list(f->event, focus_wins, n_focus) ? "F" : in_list(f->event, hosts, n_hosts) ? "H" : in_list(f->event, browsers, n_browsers) ? "B" : "?",
                 mode_name(f->mode), detail_name(f->detail), (unsigned long)f->time, f->deviceid);
          if (in && !grab) {
            if (real && in_list(f->event, browsers, n_browsers)) last_browser = f->event;
            else if (real && in_list(f->event, focus_wins, n_focus)) correct(f->deviceid, f->time, "GTK took the focus");
            else if (f->event == toplevel && f->detail != NotifyInferior && f->detail != NotifyPointer) { judge_at = now() + 0.06; judge_device = f->deviceid; judge_time = f->time; }
          }
        }
        XFreeEventData(dpy, &e.xcookie);
        continue;
      }
      switch (e.type) {
      case CreateNotify:
      case DestroyNotify:
      case ReparentNotify:
      case MapNotify:
      case UnmapNotify:
        scan();
        XFlush(dpy);
        if (e.type == MapNotify && n_browsers) {
          /* A browser window appeared: if GTK's window holds the focus, the new window takes it. */
          Window f; int revert;
          XGetInputFocus(dpy, &f, &revert);
          if (in_list(f, focus_wins, n_focus) || f == toplevel) correct(3, CurrentTime, "a browser window appeared");
        }
        break;
      default: break;
      }
    }
    if (judge_at && now() >= judge_at) {
      judge_at = 0;
      Window f; int revert;
      XGetInputFocus(dpy, &f, &revert);
      if (f == toplevel || in_list(f, focus_wins, n_focus)) correct(judge_device, judge_time, "the toplevel kept the focus");
    }
    struct timeval tv = {0, judge_at ? 10000 : 200000};
    fd_set set;
    FD_ZERO(&set);
    FD_SET(fd, &set);
    select(fd + 1, &set, NULL, NULL, &tv);
  }
  return 0;
}
