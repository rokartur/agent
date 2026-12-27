// X11 focus spy for the ADE window experiments (Linux, Xvfb + a window manager, inside the test container only).
//
// It watches one application window and everything below it, and prints each FocusIn / FocusOut with the role of the window
// (T = the toplevel, F = GTK's 1x1 focus window, H = the X11 host that holds the browsers, B = a browser's window, ? = other),
// the event detail and mode, and the window that holds the X input focus right after. Nothing here grabs a key, changes a
// window or reads another client's keys: it selects FocusChange and SubstructureNotify on the application's own windows,
// and PropertyChange on the root window for _NET_ACTIVE_WINDOW only.
//
// Usage: xfocus-spy <toplevel xid, decimal or 0x..> [seconds]
#include <X11/Xlib.h>
#include <X11/Xatom.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <sys/select.h>

static Display *dpy;
static Window toplevel, root;
static struct timespec t0;

static double now(void) {
  struct timespec t;
  clock_gettime(CLOCK_MONOTONIC, &t);
  return (t.tv_sec - t0.tv_sec) + (t.tv_nsec - t0.tv_nsec) / 1e9;
}

static int ignore_errors(Display *d, XErrorEvent *e) { (void)d; (void)e; return 0; }

static Window parent_of(Window w) {
  Window r, p = 0, *kids = NULL;
  unsigned n = 0;
  if (!XQueryTree(dpy, w, &r, &p, &kids, &n)) return 0;
  if (kids) XFree(kids);
  return p;
}

static const char *role(Window w, char *buf, size_t len) {
  if (w == toplevel) return "T";
  if (w == root) return "root";
  if (w == None) return "None";
  if (w == PointerRoot) return "PointerRoot";
  XWindowAttributes a;
  if (!XGetWindowAttributes(dpy, w, &a)) return "gone";
  Window p = parent_of(w);
  if (p == toplevel) {
    if (a.width <= 2 && a.height <= 2) return "F";
    snprintf(buf, len, "H %dx%d", a.width, a.height);
    return buf;
  }
  if (parent_of(p) == toplevel) {
    snprintf(buf, len, "B %dx%d", a.width, a.height);
    return buf;
  }
  snprintf(buf, len, "? parent=0x%lx %dx%d", p, a.width, a.height);
  return buf;
}

static void select_tree(Window w, int depth) {
  Window r, p, *kids = NULL;
  unsigned n = 0;
  XSelectInput(dpy, w, FocusChangeMask | SubstructureNotifyMask);
  if (depth > 4 || !XQueryTree(dpy, w, &r, &p, &kids, &n)) return;
  for (unsigned i = 0; i < n; i++) select_tree(kids[i], depth + 1);
  if (kids) XFree(kids);
}

static const char *detail_name(int d) {
  static const char *names[] = {"Ancestor", "Virtual", "Inferior", "Nonlinear", "NonlinearVirtual", "Pointer", "PointerRoot", "DetailNone"};
  return d >= 0 && d < 8 ? names[d] : "?";
}
static const char *mode_name(int m) {
  static const char *names[] = {"Normal", "Grab", "Ungrab", "WhileGrabbed"};
  return m >= 0 && m < 4 ? names[m] : "?";
}

static void report_focus(const char *why) {
  Window f;
  int revert;
  char b[96];
  XGetInputFocus(dpy, &f, &revert);
  printf("[%8.3f]    focus owner now 0x%lx (%s) after %s\n", now(), f, role(f, b, sizeof b), why);
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: xfocus-spy <toplevel xid> [seconds]\n"); return 2; }
  toplevel = strtoul(argv[1], NULL, 0);
  double seconds = argc > 2 ? atof(argv[2]) : 60;
  clock_gettime(CLOCK_MONOTONIC, &t0);
  dpy = XOpenDisplay(NULL);
  if (!dpy) { fprintf(stderr, "no display\n"); return 1; }
  XSetErrorHandler(ignore_errors);
  root = DefaultRootWindow(dpy);
  Atom active = XInternAtom(dpy, "_NET_ACTIVE_WINDOW", False);
  XSelectInput(dpy, root, PropertyChangeMask);
  select_tree(toplevel, 0);
  XFlush(dpy);
  printf("[%8.3f] spy on toplevel 0x%lx, %.0f s\n", now(), toplevel, seconds);
  report_focus("start");
  int fd = ConnectionNumber(dpy);
  double next_scan = now() + 0.25;
  while (now() < seconds) {
    while (XPending(dpy)) {
      XEvent ev;
      XNextEvent(dpy, &ev);
      char b[96];
      switch (ev.type) {
      case FocusIn:
      case FocusOut:
        printf("[%8.3f] %-8s win=0x%lx (%s) mode=%s detail=%s\n", now(), ev.type == FocusIn ? "FocusIn" : "FocusOut", ev.xfocus.window,
               role(ev.xfocus.window, b, sizeof b), mode_name(ev.xfocus.mode), detail_name(ev.xfocus.detail));
        report_focus(ev.type == FocusIn ? "FocusIn" : "FocusOut");
        break;
      case PropertyNotify:
        if (ev.xproperty.atom == active) {
          Atom type; int fmt; unsigned long nitems, after; unsigned char *data = NULL;
          if (XGetWindowProperty(dpy, root, active, 0, 1, False, XA_WINDOW, &type, &fmt, &nitems, &after, &data) == Success && data && nitems) {
            Window w = *(Window *)data;
            printf("[%8.3f] _NET_ACTIVE_WINDOW = 0x%lx%s\n", now(), w, w == toplevel ? " (T)" : "");
          }
          if (data) XFree(data);
        }
        break;
      case CreateNotify:
        printf("[%8.3f] CreateNotify 0x%lx under 0x%lx %dx%d\n", now(), ev.xcreatewindow.window, ev.xcreatewindow.parent, ev.xcreatewindow.width, ev.xcreatewindow.height);
        select_tree(ev.xcreatewindow.window, 0);
        break;
      case ReparentNotify:
        printf("[%8.3f] ReparentNotify 0x%lx -> 0x%lx\n", now(), ev.xreparent.window, ev.xreparent.parent);
        select_tree(ev.xreparent.window, 0);
        break;
      case DestroyNotify:
        printf("[%8.3f] DestroyNotify 0x%lx\n", now(), ev.xdestroywindow.window);
        break;
      default: break;
      }
      fflush(stdout);
    }
    struct timeval tv = {0, 100000};
    fd_set set;
    FD_ZERO(&set);
    FD_SET(fd, &set);
    select(fd + 1, &set, NULL, NULL, &tv);
    if (now() > next_scan) { select_tree(toplevel, 0); XFlush(dpy); next_scan = now() + 0.5; }
  }
  return 0;
}
