// A stand-in for the app's windows, for the experiment test-linux-window-clock.mjs runs: the toplevel T of a GTK window with its
// 1x1 focus window F and the host H and browser window B that Chromium has below it, and a second toplevel O that plays another
// application. The stand-in answers WM_TAKE_FOCUS as GTK does (F gets the focus, with the time the window manager sent), or not at
// all (what GTK does under i3), and it runs the keeper's rule in one of five ways, to see what each does to the window manager's
// next request for the focus:
//   plain        no keeper: the control.
//   event        when T or F has just got the focus, give it to B with the server time of that focus event.
//   tick         the module's rule: event, and an empty append to a property of T, which is an event with the server's time for
//                the window manager to see (the module does it after each time it gives the focus).
//   current      the same as event, with CurrentTime (what the module does when there is no event to answer).
//   currenttick  current, and the append.
// X ignores a SetInputFocus whose time is earlier than the time of the last focus change, so a keeper that moves that time ahead of
// the one the window manager used can make the window manager's next request (for O, with an older time of its own) a no-op.
//
// SIGUSR1 opens a dialog window of the app (transient for T), and closes it when sent again: a window the window manager focuses
// when it is mapped, with no request for it, which is the other way a window manager changes the focus.
//
// Usage: test-linux-window-clock <plain|event|tick|current|currenttick> <gtk|silent>
// Prints "T <id> B <id> F <id> O <id>" (decimal) once the windows are up, "D <id>" for each dialog, and runs until SIGTERM.
#include <X11/Xatom.h>
#include <X11/Xlib.h>
#include <X11/Xutil.h>
#include <X11/extensions/XInput2.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/select.h>
#include <time.h>

static Display *dpy;
static Window T, F, H, B, O, D;
static int xi_opcode, keyboard = 3;
enum { PLAIN, EVENT, TICK, CURRENT, CURRENTTICK } variant;
static int gtk_answers;
static volatile sig_atomic_t stop, toggle;
static void on_term(int sig) { (void)sig; stop = 1; }
static void on_usr1(int sig) { (void)sig; toggle = 1; }
static int ignore_errors(Display *d, XErrorEvent *e) { (void)d; (void)e; return 0; }

static double now_ms(void) {
  struct timespec t;
  clock_gettime(CLOCK_MONOTONIC, &t);
  return t.tv_sec * 1e3 + t.tv_nsec / 1e6;
}

static void select_focus(Window w) {
  unsigned char bits[XIMaskLen(XI_LASTEVENT)] = {0};
  XISetMask(bits, XI_FocusIn);
  XIEventMask mask = {.deviceid = XIAllMasterDevices, .mask_len = sizeof bits, .mask = bits};
  XISelectEvents(dpy, w, &mask, 1);
}

static void toplevel(Window w, const char *name, int take_focus) {
  XStoreName(dpy, w, name);
  XWMHints hints = {.flags = InputHint, .input = True};
  XSetWMHints(dpy, w, &hints);
  Atom protocols[2];
  int n = 0;
  protocols[n++] = XInternAtom(dpy, "WM_DELETE_WINDOW", False);
  if (take_focus) protocols[n++] = XInternAtom(dpy, "WM_TAKE_FOCUS", False);
  XSetWMProtocols(dpy, w, protocols, n);
}

static void give(Time time) {
  if (variant == PLAIN) return;
  XISetFocus(dpy, keyboard, B, variant == CURRENT || variant == CURRENTTICK ? CurrentTime : time);
  if (variant == TICK || variant == CURRENTTICK) XChangeProperty(dpy, T, XInternAtom(dpy, "_ADE_LINUX_WINDOW_CLOCK", False), XA_CARDINAL, 32, PropModeAppend, NULL, 0);
  XFlush(dpy);
}

int main(int argc, char **argv) {
  if (argc < 3) { fprintf(stderr, "usage: test-linux-window-clock <plain|event|tick|current|currenttick> <gtk|silent>\n"); return 2; }
  variant = !strcmp(argv[1], "event") ? EVENT : !strcmp(argv[1], "tick") ? TICK : !strcmp(argv[1], "current") ? CURRENT : !strcmp(argv[1], "currenttick") ? CURRENTTICK : PLAIN;
  gtk_answers = !strcmp(argv[2], "gtk");
  signal(SIGTERM, on_term);
  signal(SIGINT, on_term);
  signal(SIGUSR1, on_usr1);
  XSetErrorHandler(ignore_errors);
  dpy = XOpenDisplay(NULL);
  if (!dpy) { fprintf(stderr, "no display\n"); return 1; }
  int event, error;
  if (!XQueryExtension(dpy, "XInputExtension", &xi_opcode, &event, &error)) { fprintf(stderr, "no XInput\n"); return 1; }
  int major = 2, minor = 0;
  XIQueryVersion(dpy, &major, &minor);
  int ndevices;
  XIDeviceInfo *devices = XIQueryDevice(dpy, XIAllMasterDevices, &ndevices);
  for (int i = 0; i < ndevices; i++) if (devices[i].use == XIMasterKeyboard) { keyboard = devices[i].deviceid; break; }
  XIFreeDeviceInfo(devices);

  Window root = DefaultRootWindow(dpy);
  T = XCreateSimpleWindow(dpy, root, 50, 50, 400, 300, 0, 0, 0);
  F = XCreateSimpleWindow(dpy, T, -1, -1, 1, 1, 0, 0, 0);
  H = XCreateSimpleWindow(dpy, T, 0, 0, 400, 300, 0, 0, 0);
  B = XCreateSimpleWindow(dpy, H, 0, 0, 400, 300, 0, 0, 0);
  O = XCreateSimpleWindow(dpy, root, 500, 50, 300, 200, 0, 0, 0);
  toplevel(T, "lw-clock-app", gtk_answers);
  toplevel(O, "lw-clock-other", 0);
  select_focus(T);
  select_focus(F);
  select_focus(B);
  XSelectInput(dpy, T, StructureNotifyMask);
  XMapSubwindows(dpy, H);
  XMapSubwindows(dpy, T);
  XMapWindow(dpy, T);
  XMapWindow(dpy, O);
  XFlush(dpy);
  printf("T %lu B %lu F %lu O %lu\n", T, B, F, O);
  fflush(stdout);

  Atom protocols = XInternAtom(dpy, "WM_PROTOCOLS", False), take_focus = XInternAtom(dpy, "WM_TAKE_FOCUS", False);
  double judge_at = 0;
  Time judge_time = 0;
  while (!stop) {
    while (XPending(dpy)) {
      XEvent ev;
      XNextEvent(dpy, &ev);
      if (ev.type == ClientMessage && ev.xclient.window == T && ev.xclient.message_type == protocols && (Atom)ev.xclient.data.l[0] == take_focus) {
        // GTK's answer to the window manager: the focus goes to its own window, with the time the window manager sent.
        if (gtk_answers) { XSetInputFocus(dpy, F, RevertToParent, (Time)ev.xclient.data.l[1]); XFlush(dpy); }
      } else if (ev.type == GenericEvent && ev.xcookie.extension == xi_opcode && XGetEventData(dpy, &ev.xcookie)) {
        if (ev.xcookie.evtype == XI_FocusIn) {
          XIFocusInEvent *focus = ev.xcookie.data;
          int new_focus = focus->detail == XINotifyAncestor || focus->detail == XINotifyInferior || focus->detail == XINotifyNonlinear;
          int plain_mode = focus->mode == XINotifyNormal || focus->mode == XINotifyUngrab;
          if (new_focus && plain_mode) {
            if (focus->event == F) give(focus->time);
            else if (focus->event == T) { judge_at = now_ms() + 20; judge_time = focus->time; }  // GTK may still answer
          }
        }
        XFreeEventData(dpy, &ev.xcookie);
      }
    }
    if (toggle) {
      toggle = 0;
      if (!D) {
        D = XCreateSimpleWindow(dpy, DefaultRootWindow(dpy), 200, 150, 200, 100, 0, 0, 0);
        toplevel(D, "lw-clock-dialog", 0);
        XSetTransientForHint(dpy, D, T);
        Atom type = XInternAtom(dpy, "_NET_WM_WINDOW_TYPE", False), dialog = XInternAtom(dpy, "_NET_WM_WINDOW_TYPE_DIALOG", False);
        XChangeProperty(dpy, D, type, XA_ATOM, 32, PropModeReplace, (unsigned char *)&dialog, 1);
        XMapRaised(dpy, D);
        printf("D %lu\n", D);
        fflush(stdout);
      } else {
        XDestroyWindow(dpy, D);
        D = 0;
      }
      XFlush(dpy);
    }
    if (judge_at && now_ms() >= judge_at) {
      judge_at = 0;
      Window holder = None;
      XIGetFocus(dpy, keyboard, &holder);
      if (holder == T || holder == F) give(judge_time);
    }
    fd_set fds;
    FD_ZERO(&fds);
    FD_SET(ConnectionNumber(dpy), &fds);
    struct timeval wait = {0, 5000};
    select(ConnectionNumber(dpy) + 1, &fds, NULL, NULL, judge_at ? &wait : NULL);
  }
  XCloseDisplay(dpy);
  return 0;
}
