// The parts of the paired device's terminal screen, rendered to a string: what each state tells the person holding
// the device and which controls it offers or withholds (MOB-05). The screen that talks to the computer is exercised
// by e2e/mobile-terminal.e2e.ts.
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import type { TerminalLimits, TerminalSummary } from "./mobile-terminal-host";
import { PLAIN } from "./mobile-terminal-input";
import { AttachBody, Banner, CloseBody, KeyBar, Notice, OptionsBody, standingOf } from "./mobile-terminal-views";
import type { Me } from "./mobile-transport";

const noop = () => {};
const html = (node: Parameters<typeof renderToStaticMarkup>[0]) => renderToStaticMarkup(node);
const decode = (markup: string) =>
  markup
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/&quot;/g, '"')
    .replace(/&#x27;/g, "'")
    .replace(/&amp;/g, "&");
/** What the person reads: the markup without tags, its whitespace folded. */
const text = (markup: string) =>
  decode(markup.replace(/<[^>]+>/g, " "))
    .replace(/\s+/g, " ")
    .trim();
/** Every button of the markup: its accessible name and whether it can be pressed. */
function buttons(markup: string) {
  return [...markup.matchAll(/<button\b([^>]*)>(.*?)<\/button>/gs)].map(([, attributes = "", inner = ""]) => ({
    name: decode(/aria-label="([^"]*)"/.exec(attributes)?.[1] ?? text(inner)),
    disabled: /\sdisabled=""/.test(attributes),
    pressed: /aria-pressed="([^"]*)"/.exec(attributes)?.[1],
    current: /aria-current="([^"]*)"/.exec(attributes)?.[1],
  }));
}
const named = (markup: string, name: string) => buttons(markup).find((button) => button.name === name);

const LIMITS: TerminalLimits = {
  terminals: 4,
  write_bytes: 65_536,
  cols: 1000,
  rows: 500,
  kept_bytes: 2_097_152,
  stream_ms: 30_000,
  idle_ms: 7_200_000,
};
const terminal = (number: number, change: Partial<TerminalSummary> = {}): TerminalSummary => ({
  terminal: String(number).repeat(32),
  session: "session-1",
  label: `Terminal ${number}`,
  folder: "demo",
  status: "running",
  how: null,
  cols: 80,
  rows: 24,
  created: number,
  seq: 0,
  ...change,
});

const me = (scopes: string[], methods?: string[]): Me => ({
  client: { id: "client-1", label: "Phone", scopes, created: 0, last_seen: 0, expires: 0 },
  host: { id: "host-1", name: "Studio", version: "1.0.0" },
  methods,
});
const ALL = ["orchestration:read", "orchestration:operate", "terminal:operate"];
const TERMINAL_METHODS = ["sessions", "terminal_list", "terminal_open", "terminal_write"];

describe("whether this device may ask for a terminal at all", () => {
  test("it may when the pairing holds the permission and the computer lists the calls", () => {
    expect(standingOf(me(ALL, TERMINAL_METHODS), false)).toBeNull();
    // A computer that does not list its methods is asked, and answers for itself.
    expect(standingOf(me(ALL), false)).toBeNull();
  });

  test("a private session has no terminal on a device, whatever the pairing allows", () => {
    expect(standingOf(me(ALL, TERMINAL_METHODS), true)).toEqual({
      title: "No terminal for a private session",
      detail:
        "A private session keeps nothing outside the computer, so a paired device gets no terminal in it. Open the terminal in Agent on Studio.",
      action: "none",
    });
  });

  test("a pairing without the permission is told to pair again, where the owner confirms terminals", () => {
    expect(standingOf(me(["orchestration:read"], ["sessions"]), false)).toEqual({
      title: "Terminal access unavailable",
      detail:
        'This device was paired without the permission "Use terminals". Pair it again from Agent on Studio and allow terminals there: its owner confirms them at the computer.',
      action: "pair",
    });
    // The permission is asked about before what the computer offers: a pairing without it is never offered them.
    expect(standingOf(me(["orchestration:read"], TERMINAL_METHODS), false)?.action).toBe("pair");
  });

  test("a computer that leaves terminals out says so, and nothing is asked of it", () => {
    expect(standingOf(me(ALL, ["sessions"]), false)).toEqual({
      title: "Terminal access unavailable",
      detail:
        "Studio does not offer terminals to a paired device. Its Agent may be older than this page, or terminals for paired devices are turned off there. Open the terminal in Agent on the computer.",
      action: "none",
    });
  });

  test("a device that is not paired is told so", () => {
    expect(standingOf(null, false)?.title).toBe("Terminal access unavailable");
    expect(standingOf(null, false)?.action).toBe("pair");
  });
});

describe("a notice in place of the terminal", () => {
  test("says what is wrong as an alert, with the one thing to do about it", () => {
    const markup = html(
      <Notice
        problem={{ title: "Terminal access unavailable", detail: "Pair it again.", action: "pair" }}
        onPair={noop}
        onRetry={noop}
      />,
    );
    expect(markup).toContain('role="alert"');
    expect(text(markup)).toBe("Terminal access unavailable Pair it again. Pair again");
    expect(buttons(markup).map((button) => button.name)).toEqual(["Pair again"]);
  });

  test("offers to try again where trying again can help, and nothing where it cannot", () => {
    const retry = html(
      <Notice
        problem={{ title: "Terminal unavailable", detail: "No pty.", action: "retry" }}
        onPair={noop}
        onRetry={noop}
      />,
    );
    expect(buttons(retry).map((button) => button.name)).toEqual(["Try again"]);
    const none = html(
      <Notice
        problem={{ title: "Terminals are turned off", detail: "Policy.", action: "none" }}
        onPair={noop}
        onRetry={noop}
      />,
    );
    expect(buttons(none)).toEqual([]);
  });

  test("shows a retry that is running as busy", () => {
    const markup = html(
      <Notice
        problem={{ title: "Terminal unavailable", detail: "No pty.", action: "retry" }}
        busy
        onPair={noop}
        onRetry={noop}
      />,
    );
    expect(named(markup, "Trying…")?.disabled).toBe(true);
  });
});

describe("the bar of keys", () => {
  const bar = (change: Partial<Parameters<typeof KeyBar>[0]> = {}) =>
    html(<KeyBar modifiers={PLAIN} keyboard={false} typing onKey={noop} {...change} />);

  test("is a toolbar of named keys, in T3 Code's order", () => {
    const markup = bar();
    expect(markup).toContain('role="toolbar"');
    expect(markup).toContain('aria-label="Terminal keys"');
    expect(buttons(markup).map((button) => button.name)).toEqual([
      "Up",
      "Down",
      "Left",
      "Right",
      "Escape",
      "Control",
      "Alt",
      "Tab",
      "Control C, interrupt",
      "Clear terminal",
      "Tilde",
      "Pipe",
      "Slash",
      "Dash",
      "Paste",
      "Show keyboard",
    ]);
    expect(buttons(markup).every((button) => !button.disabled)).toBe(true);
  });

  test("shows a held modifier as pressed, and only a modifier has that state", () => {
    const markup = bar({ modifiers: { ctrl: true, alt: false } });
    expect(named(markup, "Control")?.pressed).toBe("true");
    expect(named(markup, "Alt")?.pressed).toBe("false");
    expect(named(markup, "Tab")?.pressed).toBeUndefined();
  });

  test("names the keyboard key by what it does next", () => {
    expect(named(bar({ keyboard: true }), "Dismiss keyboard")).toBeDefined();
    expect(named(bar({ keyboard: true }), "Show keyboard")).toBeUndefined();
  });

  test("withholds every key that types while nothing can be typed, and keeps the keyboard key", () => {
    const markup = bar({ typing: false });
    const pressable = buttons(markup)
      .filter((button) => !button.disabled)
      .map((button) => button.name);
    expect(pressable).toEqual(["Show keyboard"]);
  });
});

describe("the options of a terminal", () => {
  const options = (change: Partial<Parameters<typeof OptionsBody>[0]> = {}) =>
    html(
      <OptionsBody
        terminals={[terminal(1), terminal(2)]}
        limits={LIMITS}
        current={terminal(2).terminal}
        fontSize={10.5}
        folder="demo"
        busy={false}
        canAttach
        onFont={noop}
        onPick={noop}
        onOpen={noop}
        onAttach={noop}
        onClose={noop}
        {...change}
      />,
    );

  test("list this device's terminals of the session, with the shown one marked", () => {
    const markup = options();
    expect(text(markup)).toContain("Terminal 1 Ready · demo");
    expect(text(markup)).toContain("Terminal 2 Ready · demo");
    expect(named(markup, "Terminal 1 Ready · demo")?.current).toBeUndefined();
    expect(named(markup, "Terminal 2 Ready · demo")?.current).toBe("true");
  });

  test("say how an ended shell ended", () => {
    const markup = options({ terminals: [terminal(1, { status: "exited", how: "Exited with code 2." })] });
    expect(text(markup)).toContain("Terminal 1 Exited with code 2. · demo");
  });

  test("change the text size within T3 Code's range", () => {
    const middle = options();
    expect(text(middle)).toContain("Text size 10.5");
    expect(named(middle, "Smaller text, 10")?.disabled).toBe(false);
    expect(named(middle, "Larger text, 11")?.disabled).toBe(false);
    expect(named(options({ fontSize: 6 }), "Smaller text, 6")?.disabled).toBe(true);
    expect(named(options({ fontSize: 14 }), "Larger text, 14")?.disabled).toBe(true);
  });

  test("offer another shell in the session's folder, until the device has as many as it may", () => {
    const markup = options();
    expect(text(markup)).toContain("Open new terminal Start another shell in demo");
    expect(named(markup, "Open new terminal")?.disabled).toBe(false);
    const full = options({ terminals: [terminal(1), terminal(2), terminal(3), terminal(4)] });
    expect(named(full, "Open new terminal")?.disabled).toBe(true);
    expect(text(full)).toContain(
      "This device has 4 terminals running, the most it may have. Close one to open another.",
    );
    // An ended shell takes no place.
    const ended = options({
      terminals: [terminal(1), terminal(2), terminal(3), terminal(4, { status: "exited", how: "Exited with code 0." })],
    });
    expect(named(ended, "Open new terminal")?.disabled).toBe(false);
    expect(text(options({ folder: "" }))).toContain("Start another shell in this session's folder");
  });

  test("attach output and close the shown terminal", () => {
    const markup = options();
    expect(named(markup, "Attach output")?.disabled).toBe(false);
    expect(named(markup, "Close terminal")?.disabled).toBe(false);
  });

  test("withhold what needs a terminal while none is shown, and attaching where messages are not allowed", () => {
    const none = options({ current: null });
    expect(named(none, "Attach output")?.disabled).toBe(true);
    expect(named(none, "Close terminal")?.disabled).toBe(true);
    const reader = options({ canAttach: false });
    expect(named(reader, "Attach output")?.disabled).toBe(true);
    expect(text(reader)).toContain('Attaching output needs the permission "Operate tasks".');
  });

  test("withhold everything that asks the computer while it is asked", () => {
    const markup = options({ busy: true });
    expect(named(markup, "Open new terminal")?.disabled).toBe(true);
    expect(named(markup, "Close terminal")?.disabled).toBe(true);
    expect(named(markup, "Terminal 1 Ready · demo")?.disabled).toBe(true);
  });
});

describe("attaching output", () => {
  const body = (change: Partial<Parameters<typeof AttachBody>[0]> = {}) =>
    html(
      <AttachBody
        lines={["$ make", "ok", ""]}
        range={{ from: 0, to: 1 }}
        busy={false}
        error=""
        onLine={noop}
        onAttach={noop}
        {...change}
      />,
    );

  test("shows each line of the screen under its number, as a button that says whether it is chosen", () => {
    const markup = body();
    expect(text(markup)).toContain("Tap the first and last line to select a range.");
    expect(buttons(markup).map((button) => [button.name, button.pressed])).toEqual([
      ["Line 1: $ make", "true"],
      ["Line 2: ok", "true"],
      ["Line 3: empty", "false"],
      ["Attach selected output", undefined],
    ]);
  });

  test("attaches only lines that say something", () => {
    expect(named(body(), "Attach selected output")?.disabled).toBe(false);
    expect(named(body({ range: { from: 2, to: 2 } }), "Attach selected output")?.disabled).toBe(true);
    expect(named(body({ lines: [] }), "Attach selected output")?.disabled).toBe(true);
    expect(text(body({ lines: [] }))).toContain("There is no visible output to attach.");
  });

  test("refuses more than T3 Code's limit and says how to get under it", () => {
    const markup = body({ lines: ["x".repeat(40_000), "y".repeat(40_000)], range: { from: 0, to: 1 } });
    expect(named(markup, "Attach selected output")?.disabled).toBe(true);
    expect(text(markup)).toContain("Select fewer lines to fit the context limit.");
  });

  test("shows why attaching failed, and waits while it is sent", () => {
    expect(body({ error: "No connection to Studio." })).toContain('role="alert"');
    expect(named(body({ busy: true }), "Attaching…")?.disabled).toBe(true);
  });
});

describe("closing a terminal", () => {
  test("asks first, in T3 Code's words, and names the terminal", () => {
    const markup = html(<CloseBody label="Terminal 2" busy={false} error="" onConfirm={noop} onCancel={noop} />);
    expect(text(markup)).toContain("This stops the running process and clears its history.");
    expect(buttons(markup).map((button) => button.name)).toEqual(["Cancel", "Close terminal"]);
  });

  test("says when closing did not work, and can be asked again", () => {
    const markup = html(
      <CloseBody
        label="Terminal 2"
        busy={false}
        error="Couldn't close terminal. Check the connection and try again."
        onConfirm={noop}
        onCancel={noop}
      />,
    );
    expect(markup).toContain('role="alert"');
    expect(named(markup, "Close terminal")?.disabled).toBe(false);
  });

  test("cannot be pressed twice while the computer is asked", () => {
    const markup = html(<CloseBody label="Terminal 2" busy error="" onConfirm={noop} onCancel={noop} />);
    expect(named(markup, "Closing…")?.disabled).toBe(true);
    expect(named(markup, "Cancel")?.disabled).toBe(true);
  });
});

describe("the line under the terminal", () => {
  test("says a lost connection is being tried again, and lets the person try now", () => {
    const markup = html(
      <Banner
        state={{ kind: "waiting", problem: "The connection to the terminal was lost. Trying again…" }}
        busy={false}
        onRetry={noop}
        onOpen={noop}
        onClose={noop}
      />,
    );
    expect(markup).toContain('role="status"');
    expect(text(markup)).toContain("The connection to the terminal was lost. Trying again…");
    expect(buttons(markup).map((button) => button.name)).toEqual(["Try now"]);
  });

  test("says how the shell ended and offers a new terminal or to close this one", () => {
    const markup = html(
      <Banner
        state={{ kind: "ended", how: "Exited with code 0." }}
        busy={false}
        onRetry={noop}
        onOpen={noop}
        onClose={noop}
      />,
    );
    expect(text(markup)).toContain("Exited with code 0.");
    expect(buttons(markup).map((button) => button.name)).toEqual(["Close", "Open new terminal"]);
  });

  test("says why the computer took the terminal away, and offers a new one", () => {
    const markup = html(
      <Banner
        state={{ kind: "gone", message: "This terminal was ended on the computer." }}
        busy={false}
        onRetry={noop}
        onOpen={noop}
        onClose={noop}
      />,
    );
    expect(markup).toContain('role="alert"');
    expect(text(markup)).toContain("This terminal was ended on the computer.");
    expect(buttons(markup).map((button) => button.name)).toEqual(["Open new terminal"]);
  });

  test("withholds its buttons while the computer is asked", () => {
    const markup = html(
      <Banner state={{ kind: "ended", how: "Exited with code 0." }} busy onRetry={noop} onOpen={noop} onClose={noop} />,
    );
    expect(buttons(markup).every((button) => button.disabled)).toBe(true);
  });
});
