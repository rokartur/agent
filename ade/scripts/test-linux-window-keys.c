// Sends keys through XTEST at a fixed interval and prints when each was sent, in milliseconds of the realtime clock, so a test can
// set the time a page saw a key against the time it was sent. Used by test-linux-window-latency.mjs.
//
//   keys <count> <interval_ms> [keysym]        stdout: "<index> <send time ms>" for each key
//
// Build: gcc -O1 -o keys test-linux-window-keys.c -lX11 -l:libXtst.so.6   (the test image has the library but not its header)
#include <X11/Xlib.h>
#include <stdio.h>
#include <stdlib.h>
#include <time.h>
#include <unistd.h>

extern int XTestFakeKeyEvent(Display *display, unsigned int keycode, int is_press, unsigned long delay);

static double now_ms(void) {
  struct timespec t;
  clock_gettime(CLOCK_REALTIME, &t);
  return t.tv_sec * 1000.0 + t.tv_nsec / 1e6;
}

int main(int argc, char **argv) {
  int count = argc > 1 ? atoi(argv[1]) : 100;
  double interval = argc > 2 ? atof(argv[2]) : 5;
  const char *name = argc > 3 ? argv[3] : "x";
  Display *display = XOpenDisplay(NULL);
  if (!display) return 2;
  KeyCode code = XKeysymToKeycode(display, XStringToKeysym(name));
  if (!code) return 3;
  for (int i = 0; i < count; i++) {
    double at = now_ms();
    XTestFakeKeyEvent(display, code, 1, 0);
    XTestFakeKeyEvent(display, code, 0, 0);
    XFlush(display);
    printf("%d %.3f\n", i, at);
    fflush(stdout);
    usleep((useconds_t)(interval * 1000));
  }
  XCloseDisplay(display);
  return 0;
}
