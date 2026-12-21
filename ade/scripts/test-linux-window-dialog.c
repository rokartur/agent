// A modal-like dialog for the Linux window tests: a small window that is transient for the toplevel it is given, as a GTK
// dialog or a file chooser of the app is. It takes the keyboard when the window manager focuses it and prints each key it
// receives ("key <name>"), so a test can tell that a key went to the dialog and not to the page behind it.
//
// Usage: test-linux-window-dialog <transient-for xid> [seconds]
#include <X11/Xlib.h>
#include <X11/Xutil.h>
#include <X11/Xatom.h>
#include <X11/keysym.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

static volatile sig_atomic_t stop;
static void on_term(int sig) { (void)sig; stop = 1; }

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: test-linux-window-dialog <transient-for xid> [seconds]\n"); return 2; }
  Window parent = strtoul(argv[1], NULL, 0);
  int seconds = argc > 2 ? atoi(argv[2]) : 20;
  signal(SIGTERM, on_term);
  signal(SIGINT, on_term);
  Display *dpy = XOpenDisplay(NULL);
  if (!dpy) { fprintf(stderr, "no display\n"); return 1; }
  int screen = DefaultScreen(dpy);
  Window w = XCreateSimpleWindow(dpy, RootWindow(dpy, screen), 420, 320, 360, 120, 1, BlackPixel(dpy, screen), WhitePixel(dpy, screen));
  XStoreName(dpy, w, "lw-dialog");
  XSetTransientForHint(dpy, w, parent);
  XWMHints hints = { .flags = InputHint, .input = True };
  XSetWMHints(dpy, w, &hints);
  Atom type = XInternAtom(dpy, "_NET_WM_WINDOW_TYPE", False), dialog = XInternAtom(dpy, "_NET_WM_WINDOW_TYPE_DIALOG", False);
  XChangeProperty(dpy, w, type, XA_ATOM, 32, PropModeReplace, (unsigned char *)&dialog, 1);
  Atom state = XInternAtom(dpy, "_NET_WM_STATE", False), modal = XInternAtom(dpy, "_NET_WM_STATE_MODAL", False);
  XChangeProperty(dpy, w, state, XA_ATOM, 32, PropModeReplace, (unsigned char *)&modal, 1);
  Atom del = XInternAtom(dpy, "WM_DELETE_WINDOW", False);
  XSetWMProtocols(dpy, w, &del, 1);
  XSelectInput(dpy, w, KeyPressMask | FocusChangeMask | StructureNotifyMask);
  XMapRaised(dpy, w);
  XFlush(dpy);
  printf("dialog 0x%lx transient for 0x%lx\n", w, parent);
  fflush(stdout);
  time_t end = time(NULL) + seconds;
  while (!stop && time(NULL) < end) {
    while (XPending(dpy)) {
      XEvent ev;
      XNextEvent(dpy, &ev);
      if (ev.type == KeyPress) {
        KeySym sym = XLookupKeysym(&ev.xkey, 0);
        printf("key %s\n", XKeysymToString(sym));
        fflush(stdout);
      } else if (ev.type == FocusIn) {
        printf("focus in\n");
        fflush(stdout);
      } else if (ev.type == ClientMessage && (Atom)ev.xclient.data.l[0] == del) {
        stop = 1;
      }
    }
    struct timespec ts = { 0, 50 * 1000 * 1000 };
    nanosleep(&ts, NULL);
  }
  XDestroyWindow(dpy, w);
  XCloseDisplay(dpy);
  return 0;
}
