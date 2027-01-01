// A session's terminals on the paired device (MOB-05): the computer's login shell in the session's folder, shown by
// xterm and driven through the client access calls `terminal_*` and the output stream of mobile-terminal-host.ts.
// The screen follows T3 Code's phone terminal (apps/mobile/src/features/terminal in nightly 6517): the bar of keys a
// touch keyboard lacks with sticky Ctrl and Alt, Paste and Select Text on a long press, text size, the list of this
// device's terminals with Open new terminal, Attach output, and a question before a terminal closes.
//
// Nothing is asked of the computer for a private session, for a pairing without the permission "Use terminals", or
// of a computer that does not list the calls. What the terminal shows stays in this page's memory only.
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { Textarea } from "@rokartur/ui/textarea";
import { useToastStack } from "@rokartur/ui/toast-stack";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import type { FitAddon } from "@xterm/addon-fit";
import type { Terminal } from "@xterm/xterm";
import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type PointerEvent as ReactPointerEvent,
  type RefObject,
} from "react";
import { Icon } from "./icon";
import { saveDraft, sessionRecords } from "./ipc";
import { back, useScreen } from "./mobile-routes";
import { requestPairing, useIsPrivate, useKnown, useRuntime } from "./mobile-runtime";
import {
  clearTerminal,
  closeTerminal,
  createTyping,
  followOutput,
  gridOf,
  listTerminals,
  openTerminal,
  problemOf,
  resizeTerminal,
  writeTerminal,
  type Following,
  type Problem,
  type TerminalList,
} from "./mobile-terminal-host";
import { PLAIN, arrow, modified, pasteData, toggled, type BarKey, type Modifiers } from "./mobile-terminal-input";
import { attachment, fallbackTerminal, linesOf, readFontSize, statusOf, writeFontSize } from "./mobile-terminal-text";
import {
  AttachBody,
  Banner,
  CloseBody,
  KeyBar,
  Notice,
  OptionsBody,
  standingOf,
  type BannerState,
} from "./mobile-terminal-views";
import { OPERATE, TransportError, isNetworkError } from "./mobile-transport";
import { ScreenTitle, copyText } from "./mobile-ui";
import { terminalAppearance } from "./terminal-appearance";
import { onThemePainted } from "./theme";
import "./mobile-terminal.css";

/** How long Paste waits for the clipboard before it offers a field to paste into. */
const CLIPBOARD_WAIT = 1500;
/** A finger held this long opens Paste and Select Text. */
const LONG_PRESS = 550;
/** A resize waits this long for the next one: an on-screen keyboard resizes the page many times as it opens. */
const RESIZE_WAIT = 120;

const safeStorage = () => {
  try {
    return localStorage;
  } catch {
    return null;
  }
};

export function TerminalScreen({ id }: { id: string }) {
  const known = useKnown();
  const secret = useIsPrivate(id);
  const standing = standingOf(known, secret);
  if (standing) {
    return (
      <section className="m-screen" aria-labelledby="terminal-title">
        <ScreenTitle backable>
          <span id="terminal-title">Terminal</span>
        </ScreenTitle>
        <Notice problem={standing} onPair={requestPairing} onRetry={() => {}} />
      </section>
    );
  }
  return (
    <Terminals
      id={id}
      host={known?.host.name ?? "The computer"}
      canAttach={known?.client.scopes.includes(OPERATE) ?? false}
    />
  );
}

type Surface = { term: Terminal; fit: FitAddon };

/**
 * xterm in `host`, loaded with the first terminal shown and sized to its box. `grid` is the size it measured, which a
 * new terminal is opened with.
 */
function useSurface(host: RefObject<HTMLDivElement | null>, fontSize: number) {
  const [surface, setSurface] = useState<Surface | null>(null);
  const [failed, setFailed] = useState<string | null>(null);
  const [grid, setGrid] = useState<{ cols: number; rows: number } | null>(null);
  const size = useRef(fontSize);
  size.current = fontSize;

  useEffect(() => {
    let active = true;
    let made: Surface | null = null;
    let observer: ResizeObserver | null = null;
    let stopPaint = () => {};
    void (async () => {
      const xterm = await import("./terminal-xterm");
      const appearance = terminalAppearance();
      // The measured cell must be the font's own: a fallback font measured first would size the PTY wrongly.
      await document.fonts.load(`${size.current}px ${appearance.fontFamily}`).catch(() => {});
      const element = host.current;
      if (!active || !element) return;
      const term = new xterm.Terminal({
        fontFamily: appearance.fontFamily,
        fontSize: size.current,
        theme: appearance.theme,
        scrollback: 5_000,
        // An image of the screen is what a reader hears; the lines are read through Select text.
        screenReaderMode: false,
      });
      const fit = new xterm.FitAddon();
      term.loadAddon(fit);
      term.open(element);
      try {
        term.loadAddon(new xterm.WebglAddon());
      } catch {
        // No WebGL on this device: xterm keeps its DOM renderer.
      }
      const measure = () => {
        if (!element.clientWidth || !element.clientHeight) return;
        fit.fit();
        setGrid((old) =>
          old?.cols === term.cols && old.rows === term.rows ? old : { cols: term.cols, rows: term.rows },
        );
      };
      measure();
      observer = new ResizeObserver(measure);
      observer.observe(element);
      stopPaint = onThemePainted(() => {
        term.options.theme = terminalAppearance().theme;
      });
      made = { term, fit };
      setSurface(made);
    })().catch((error: unknown) => {
      if (active) setFailed(String(error));
    });
    return () => {
      active = false;
      observer?.disconnect();
      stopPaint();
      made?.term.dispose();
    };
  }, [host]);

  useEffect(() => {
    if (!surface || surface.term.options.fontSize === fontSize) return;
    surface.term.options.fontSize = fontSize;
    const measure = () => {
      surface.fit.fit();
      setGrid({ cols: surface.term.cols, rows: surface.term.rows });
    };
    measure();
    // Once more when the new cells are drawn: the renderer measures them with its next frame.
    const frame = requestAnimationFrame(measure);
    return () => cancelAnimationFrame(frame);
  }, [surface, fontSize]);

  return { surface, failed, grid };
}

/** How much of the page an on-screen keyboard covers where the browser does not resize the page for it (iOS). */
function useKeyboardInset(element: RefObject<HTMLElement | null>) {
  useEffect(() => {
    const viewport = window.visualViewport;
    if (!viewport) return;
    const measure = () => {
      const covered = Math.max(0, Math.round(window.innerHeight - viewport.height - viewport.offsetTop));
      element.current?.style.setProperty("--mt-keyboard", `${covered}px`);
    };
    measure();
    viewport.addEventListener("resize", measure);
    viewport.addEventListener("scroll", measure);
    return () => {
      viewport.removeEventListener("resize", measure);
      viewport.removeEventListener("scroll", measure);
    };
  }, [element]);
}

function Terminals({ id, host, canAttach }: { id: string; host: string; canAttach: boolean }) {
  const { transport } = useRuntime();
  const client = useQueryClient();
  const screen = useScreen();
  const { toast } = useToastStack();
  const say = useRef(toast);
  say.current = toast;
  const key = ["terminals", id] as const;

  const section = useRef<HTMLElement>(null);
  const box = useRef<HTMLDivElement>(null);
  const [fontSize, setFontSize] = useState(() => readFontSize(safeStorage()));
  const { surface, failed, grid } = useSurface(box, fontSize);
  useKeyboardInset(section);

  const [current, setCurrent] = useState<string | null>(null);
  const [following, setFollowing] = useState<Following>({ state: "connecting" });
  /** How the shown terminal's shell ended, once it has. */
  const [ended, setEnded] = useState<string | null>(null);
  const [title, setTitle] = useState("");
  const [modifiers, setModifiers] = useState<Modifiers>(PLAIN);
  const held = useRef(modifiers);
  held.current = modifiers;
  const [focused, setFocused] = useState(false);
  const [menu, setMenu] = useState<{ x: number; y: number } | null>(null);
  const [sheet, setSheet] = useState<"options" | "paste" | "select" | "close" | null>(null);
  const [attaching, setAttaching] = useState<{
    lines: string[];
    range: { from: number; to: number };
    anchor: number | null;
  } | null>(null);
  const [attachError, setAttachError] = useState("");
  const [closeError, setCloseError] = useState("");
  const [selected, setSelected] = useState("");
  const typing = useRef<ReturnType<typeof createTyping> | null>(null);
  /** How many clears this screen asked for that the stream has not told of yet. */
  const clearing = useRef(0);
  const stream = useRef<ReturnType<typeof followOutput> | null>(null);
  const press = useRef<{ timer: ReturnType<typeof setTimeout>; x: number; y: number; opened: boolean } | null>(null);
  /** Whether a notice or "Opening terminal…" stands over the terminal. */
  const covered = useRef(true);
  /** Where and until when a click is the finger that opened the menu lifting off, not a tap on the menu. */
  const swallow = useRef({ until: 0, x: 0, y: 0 });

  const list = useQuery({
    queryKey: key,
    queryFn: () => listTerminals(transport, id),
    // A refusal is the computer's answer, which asking again does not change.
    retry: (count, error) => isNetworkError(error) && count < 2,
  });
  const terminals = list.data?.terminals ?? [];
  const shown = terminals.find((each) => each.terminal === current) ?? null;

  const open = useMutation({
    mutationFn: (size: { cols: number; rows: number }) => openTerminal(transport, id, size.cols, size.rows),
    onSuccess: (summary) => {
      client.setQueryData<TerminalList>(key, (old) =>
        old
          ? { ...old, terminals: [...old.terminals.filter((each) => each.terminal !== summary.terminal), summary] }
          : old,
      );
      setCurrent(summary.terminal);
      void client.invalidateQueries({ queryKey: key });
    },
  });
  const { mutate: start } = open;
  const openNew = () => {
    if (open.isPending) return;
    start(gridOf(surface?.term.cols ?? grid?.cols, surface?.term.rows ?? grid?.rows), {
      // With a terminal on the screen the refusal has no place of its own to show in.
      onError: (error) =>
        current && say.current({ type: "error", title: "Could not open a new terminal", description: String(error) }),
    });
  };

  // Entering the screen shows the newest terminal whose shell runs, or starts one, as T3 Code does. Once.
  const chosen = useRef(false);
  useEffect(() => {
    if (chosen.current || !list.data) return;
    const running = list.data.terminals.filter((each) => each.status === "running").at(-1);
    if (running) {
      chosen.current = true;
      setCurrent(running.terminal);
    } else if (grid) {
      chosen.current = true;
      start(grid);
    }
  }, [list.data, grid, start]);

  // The shown terminal: its output into xterm, what is typed out of it, and its size kept as this screen's.
  useEffect(() => {
    const term = surface?.term;
    if (!term || !current) return;
    let resizeTimer: ReturnType<typeof setTimeout> | undefined;
    const resize = (cols: number, rows: number) => {
      clearTimeout(resizeTimer);
      resizeTimer = setTimeout(() => void resizeTerminal(transport, current, cols, rows).catch(() => {}), RESIZE_WAIT);
    };
    term.reset();
    clearing.current = 0;
    setEnded(null);
    setTitle("");
    setFollowing({ state: "connecting" });
    const keys = createTyping({
      send: (data) => writeTerminal(transport, current, data),
      failed: (error) =>
        say.current({ type: "error", title: "Could not type in the terminal", description: String(error) }),
    });
    typing.current = keys;
    const output = followOutput({
      terminal: current,
      // The pairing ended: the app's own connection asks the computer and shows the pairing screen.
      unauthorized: () => void transport.me().catch(() => {}),
      handlers: {
        hello(hello) {
          if (hello.reset) term.reset();
          setEnded(hello.status === "exited" ? (hello.how ?? "The shell ended.") : null);
          if (hello.status === "running" && (hello.cols !== term.cols || hello.rows !== term.rows)) {
            resize(term.cols, term.rows);
          }
        },
        output: (bytes) => term.write(bytes),
        cleared() {
          // A clear this screen asked for keeps the line the cursor is on, as a terminal's own Clear does. Any other
          // one means what follows does not continue what is shown: the screen starts over.
          if (clearing.current > 0) {
            clearing.current--;
            term.clear();
          } else term.reset();
        },
        exited: (how) => setEnded(how || "The shell ended."),
        following(next) {
          setFollowing(next);
          if (next.state === "closed") void client.invalidateQueries({ queryKey: ["terminals", id] });
        },
      },
    });
    stream.current = output;
    const typed = term.onData((data) => {
      const modifiersHeld = held.current;
      if (modifiersHeld.ctrl || modifiersHeld.alt) setModifiers(PLAIN);
      keys.type(modified(data, modifiersHeld));
    });
    const resized = term.onResize(({ cols, rows }) => resize(cols, rows));
    const named = term.onTitleChange(setTitle);
    const wake = () => {
      if (document.visibilityState === "visible") output.wake();
    };
    document.addEventListener("visibilitychange", wake);
    window.addEventListener("online", wake);
    return () => {
      clearTimeout(resizeTimer);
      typed.dispose();
      resized.dispose();
      named.dispose();
      document.removeEventListener("visibilitychange", wake);
      window.removeEventListener("online", wake);
      output.stop();
      keys.stop();
      typing.current = null;
      stream.current = null;
    };
  }, [surface, current, transport, client, id]);

  // Whether the terminal has the focus, which on a touch screen is whether its keyboard shows.
  useEffect(() => {
    const field = surface?.term.textarea;
    if (!field) return;
    const on = () => setFocused(true);
    const off = () => setFocused(false);
    field.addEventListener("focus", on);
    field.addEventListener("blur", off);
    setFocused(document.activeElement === field);
    return () => {
      field.removeEventListener("focus", on);
      field.removeEventListener("blur", off);
    };
  }, [surface]);

  const live = current !== null && ended === null && (following.state === "live" || following.state === "waiting");
  useEffect(() => {
    if (surface) surface.term.options.disableStdin = !live;
  }, [surface, live]);
  // A hardware keyboard types at once. A touch keyboard opens when the terminal is tapped.
  useEffect(() => {
    if (surface && current && following.state === "live") surface.term.focus();
  }, [surface, current, following.state]);

  const write = (data: string) => {
    if (!live || !typing.current) {
      toast({
        type: "warning",
        title: ended ? "The shell of this terminal has ended" : "The terminal is not open yet",
      });
      return;
    }
    typing.current.type(data);
  };

  const paste = async () => {
    setMenu(null);
    // A browser that keeps the clipboard to itself refuses, answers nothing, or waits on a prompt that never shows:
    // then the text is pasted into a field instead. Plain HTTP has no clipboard API at all.
    const read = navigator.clipboard?.readText ? navigator.clipboard.readText().catch(() => "") : Promise.resolve("");
    const text = await Promise.race([
      read,
      new Promise<string>((resolve) => setTimeout(() => resolve(""), CLIPBOARD_WAIT)),
    ]);
    if (text) pasteText(text);
    else setSheet("paste");
  };
  const pasteText = (text: string) => {
    const data = pasteData(text, surface?.term.modes.bracketedPasteMode ?? false);
    if (data) write(data);
  };

  const select = () => {
    setMenu(null);
    setSelected(surface ? linesOf(surface.term.buffer.active).join("\n") : "");
    setSheet("select");
  };

  const startAttach = () => {
    const term = surface?.term;
    if (!term) return;
    const top = term.buffer.active.viewportY;
    const lines = linesOf(term.buffer.active, top, top + term.rows);
    setAttachError("");
    setAttaching({ lines, range: { from: 0, to: Math.max(0, lines.length - 1) }, anchor: null });
    setSheet(null);
  };
  const attach = useMutation({
    mutationFn: async (text: string) => {
      // The message as the computer has it now, with the output under it: the way a shared text is added.
      const transcript = await sessionRecords(id);
      const draft = transcript.draft ? `${transcript.draft}\n\n${text}` : text;
      await saveDraft(id, draft, transcript.draft_attachments, transcript.draft, transcript.draft_attachments);
    },
    onSuccess: () => {
      setAttaching(null);
      toast({ type: "success", title: "Output added to the session's message" });
    },
    onError: (error) => setAttachError(String(error)),
  });

  const close = useMutation({
    mutationFn: async (terminal: string) => {
      try {
        await closeTerminal(transport, terminal);
      } catch (error) {
        // Already gone on the computer is closed all the same.
        if (!(error instanceof TransportError) || error.code !== "not_found") throw error;
      }
      return terminal;
    },
    onSuccess: (terminal) => {
      setSheet(null);
      const next = fallbackTerminal(terminals, terminal);
      client.setQueryData<TerminalList>(key, (old) =>
        old ? { ...old, terminals: old.terminals.filter((each) => each.terminal !== terminal) } : old,
      );
      void client.invalidateQueries({ queryKey: key });
      if (next) setCurrent(next);
      else back(screen);
    },
    onError: () => setCloseError("Couldn't close terminal. Check the connection and try again."),
  });

  const clear = () => {
    if (!current) return;
    clearing.current++;
    void clearTerminal(transport, current).catch((error: unknown) => {
      clearing.current = Math.max(0, clearing.current - 1);
      toast({ type: "error", title: "Could not clear the terminal", description: String(error) });
    });
  };

  const onKey = (pressed: BarKey) => {
    const term = surface?.term;
    switch (pressed.kind) {
      case "modifier":
        return setModifiers(toggled(modifiers, pressed.id));
      case "arrow":
        write(arrow(pressed.id, modifiers, term?.modes.applicationCursorKeysMode ?? false));
        return setModifiers(PLAIN);
      case "text":
        // Ctrl+C is itself whatever is held.
        write(pressed.id === "interrupt" ? pressed.data : modified(pressed.data, modifiers));
        return setModifiers(PLAIN);
      case "action":
        if (pressed.id === "clear") return clear();
        if (pressed.id === "paste") return void paste();
        if (focused) term?.blur();
        else term?.focus();
    }
  };

  const changeFont = (size: number) => {
    setFontSize(size);
    writeFontSize(safeStorage(), size);
  };

  const startPress = (event: ReactPointerEvent) => {
    if (event.pointerType === "mouse" || covered.current) return;
    const { clientX: x, clientY: y } = event;
    const now = {
      x,
      y,
      opened: false,
      timer: setTimeout(() => {
        now.opened = true;
        setMenu({ x, y });
      }, LONG_PRESS),
    };
    press.current = now;
  };
  const movePress = (event: ReactPointerEvent) => {
    const now = press.current;
    if (now && Math.hypot(event.clientX - now.x, event.clientY - now.y) > 10) endPress();
  };
  const endPress = useCallback(() => {
    const now = press.current;
    if (now) {
      clearTimeout(now.timer);
      if (now.opened) swallow.current = { until: performance.now() + 400, x: now.x, y: now.y };
    }
    press.current = null;
  }, []);
  useEffect(() => endPress, [endPress]);

  const refused: unknown = following.state === "refused" ? following.error : (open.error ?? list.error ?? null);
  const problem: Problem | null = failed
    ? { title: "Terminal unavailable", detail: `The terminal could not load: ${failed}`, action: "retry" }
    : current && following.state !== "refused"
      ? null
      : refused
        ? problemOf(refused, host)
        : null;
  const retry = () => {
    if (failed) return location.reload();
    if (following.state === "refused" && current) return stream.current?.retry();
    if (list.isError) return void list.refetch();
    open.reset();
    start(gridOf(surface?.term.cols ?? grid?.cols, surface?.term.rows ?? grid?.rows));
  };
  const waiting = !problem && (!surface || !current || following.state === "connecting");
  covered.current = problem !== null || waiting;
  const banner: BannerState | null =
    problem || !current
      ? null
      : following.state === "closed"
        ? { kind: "gone", message: following.message }
        : ended !== null
          ? { kind: "ended", how: ended }
          : following.state === "waiting"
            ? { kind: "waiting", problem: following.problem }
            : null;
  const status = !current
    ? "Opening terminal…"
    : [
        shown?.label ?? "Terminal",
        following.state === "closed"
          ? "Closed"
          : ended !== null
            ? "Exited"
            : following.state === "waiting"
              ? "Reconnecting"
              : following.state === "connecting"
                ? "Starting"
                : statusOf({ status: "running" }),
        shown?.folder,
      ]
        .filter(Boolean)
        .join(" · ");

  return (
    <section ref={section} className="m-screen m-terminal mt-screen" aria-labelledby="terminal-title">
      <ScreenTitle
        backable
        actions={
          <>
            <Button variant="ghost" size="icon-sm" aria-label="Select text" disabled={!surface} onClick={select}>
              <Icon name="file-text" />
            </Button>
            <Button variant="ghost" size="icon-sm" aria-label="Terminal options" onClick={() => setSheet("options")}>
              <Icon name="ellipsis" />
            </Button>
          </>
        }
      >
        <span id="terminal-title">{title || "Terminal"}</span>
      </ScreenTitle>
      <p className="mt-status" role="status" data-testid="terminal-status">
        {problem ? "" : status}
      </p>
      {/* Capture: xterm stops the pointer events it handles, so a bubbling listener never hears a press. */}
      <div
        className="m-terminal-view mt-view"
        data-terminal={current ?? undefined}
        data-state={problem ? "problem" : waiting ? "opening" : following.state}
        onPointerDownCapture={startPress}
        onPointerMoveCapture={movePress}
        onPointerUpCapture={endPress}
        onPointerCancelCapture={endPress}
        onContextMenuCapture={(event) => {
          if (covered.current) return;
          event.preventDefault();
          setMenu({ x: event.clientX, y: event.clientY });
        }}
      >
        {/* Under a cover the terminal takes neither the focus nor a reader's attention. */}
        <div ref={box} className="mt-surface" inert={problem !== null || waiting} />
        {problem ? (
          <div className="mt-cover">
            <Notice
              problem={problem}
              busy={list.isFetching || open.isPending}
              onPair={requestPairing}
              onRetry={retry}
            />
          </div>
        ) : (
          waiting && (
            <div className="mt-cover">
              <p role="status" className="m-loading">
                Opening terminal…
              </p>
            </div>
          )
        )}
      </div>
      {banner && (
        <Banner
          state={banner}
          busy={open.isPending || close.isPending}
          onRetry={() => stream.current?.wake()}
          onOpen={openNew}
          onClose={() => current && close.mutate(current)}
        />
      )}
      <KeyBar modifiers={modifiers} keyboard={focused} typing={live && !problem} onKey={onKey} />
      {menu && (
        <div
          className="m-popover-backdrop"
          // The browser may click where the finger that opened the menu lifts: on the backdrop or on Paste.
          onClickCapture={(event) => {
            const lift = swallow.current;
            if (performance.now() >= lift.until || Math.hypot(event.clientX - lift.x, event.clientY - lift.y) > 16)
              return;
            event.preventDefault();
            event.stopPropagation();
          }}
          onClick={() => setMenu(null)}
        >
          <div
            className="m-popover"
            role="menu"
            aria-label="Terminal"
            style={{ left: Math.min(menu.x, innerWidth - 180), top: Math.min(menu.y, innerHeight - 120) }}
            onClick={(event) => event.stopPropagation()}
            onKeyDown={(event) => event.key === "Escape" && setMenu(null)}
          >
            <button type="button" role="menuitem" autoFocus onClick={() => void paste()}>
              <Icon name="clipboard-paste" />
              Paste
            </button>
            <button type="button" role="menuitem" onClick={select}>
              <Icon name="file-text" />
              Select Text
            </button>
          </div>
        </div>
      )}
      <Dialog open={sheet === "options"} onOpenChange={(open) => !open && setSheet(null)}>
        <DialogPopup className="m-sheet">
          <DialogHeader title="Terminal options" description={status} />
          <DialogBody>
            <OptionsBody
              terminals={terminals}
              limits={list.data?.limits ?? null}
              current={current}
              fontSize={fontSize}
              folder={shown?.folder ?? terminals.at(-1)?.folder ?? ""}
              busy={open.isPending || close.isPending}
              canAttach={canAttach}
              onFont={changeFont}
              onPick={(terminal) => {
                setCurrent(terminal);
                setSheet(null);
              }}
              onOpen={() => {
                setSheet(null);
                openNew();
              }}
              onAttach={startAttach}
              onClose={() => {
                setCloseError("");
                setSheet("close");
              }}
            />
          </DialogBody>
        </DialogPopup>
      </Dialog>
      {sheet === "close" && current && (
        <Dialog open onOpenChange={(shown) => !shown && !close.isPending && setSheet(null)}>
          <DialogPopup className="m-sheet">
            <DialogHeader title={`Close terminal "${shown?.label ?? "Terminal"}"?`} />
            <DialogBody>
              <CloseBody
                label={shown?.label ?? "Terminal"}
                busy={close.isPending}
                error={closeError}
                onConfirm={() => {
                  setCloseError("");
                  close.mutate(current);
                }}
                onCancel={() => setSheet(null)}
              />
            </DialogBody>
          </DialogPopup>
        </Dialog>
      )}
      {attaching && (
        <Dialog open onOpenChange={(shown) => !shown && !attach.isPending && setAttaching(null)}>
          <DialogPopup className="m-sheet m-sheet-tall">
            <DialogHeader title="Terminal output" description={shown?.label} />
            <DialogBody>
              <AttachBody
                lines={attaching.lines}
                range={attaching.range}
                busy={attach.isPending}
                error={attachError}
                onLine={(index) =>
                  // The first tap starts a range at its line, the second ends it there, as in T3 Code.
                  setAttaching(
                    attaching.anchor === null
                      ? { ...attaching, anchor: index, range: { from: index, to: index } }
                      : {
                          ...attaching,
                          anchor: null,
                          range: { from: Math.min(attaching.anchor, index), to: Math.max(attaching.anchor, index) },
                        },
                  )
                }
                onAttach={() => {
                  setAttachError("");
                  attach.mutate(
                    attachment(shown?.label ?? "Terminal", attaching.lines, attaching.range.from, attaching.range.to),
                  );
                }}
              />
            </DialogBody>
          </DialogPopup>
        </Dialog>
      )}
      {sheet === "paste" && <PasteSheet close={() => setSheet(null)} send={pasteText} />}
      {sheet === "select" && <SelectSheet text={selected} close={() => setSheet(null)} />}
    </section>
  );
}

function PasteSheet({ close, send }: { close: () => void; send: (text: string) => void }) {
  const [text, setText] = useState("");
  return (
    <Dialog open onOpenChange={(open) => !open && close()}>
      <DialogPopup className="m-sheet">
        <DialogHeader title="Paste into the terminal" description="Paste here with a long press, then send it." />
        <DialogBody className="m-form">
          <Textarea
            label="Text"
            hideLabel
            rows={5}
            value={text}
            onChange={(event) => setText(event.target.value)}
            autoFocus
          />
          <div className="m-form-actions">
            <Button variant="ghost" onClick={close}>
              Cancel
            </Button>
            <Button
              variant="primary"
              disabled={!text}
              onClick={() => {
                send(text);
                close();
              }}
            >
              Send
            </Button>
          </div>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

/** What the terminal shows as plain text: xterm draws with WebGL, so its own text cannot be selected by touch. */
function SelectSheet({ text, close }: { text: string; close: () => void }) {
  const { toast } = useToastStack();
  const end = useRef<HTMLPreElement>(null);
  useEffect(() => end.current?.scrollTo({ top: end.current.scrollHeight }), []);
  return (
    <Dialog open onOpenChange={(open) => !open && close()}>
      <DialogPopup className="m-sheet m-sheet-tall">
        <DialogHeader title="Select text" description="Select with a long press, or copy all of it." />
        <DialogBody className="m-form">
          <pre ref={end} className="m-pre m-terminal-text" tabIndex={0} aria-label="Terminal output">
            {text || "Nothing shown yet."}
          </pre>
          <div className="m-form-actions">
            <Button variant="ghost" onClick={close}>
              Close
            </Button>
            <Button
              variant="secondary"
              disabled={!text}
              onClick={() =>
                void copyText(text).then((copied) =>
                  toast({
                    type: copied ? "success" : "warning",
                    title: copied ? "Copied" : "Copying is not allowed here",
                  }),
                )
              }
            >
              Copy all
            </Button>
          </div>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}
