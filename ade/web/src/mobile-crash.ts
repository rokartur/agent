// Startup crashes of the last 7 days, for Settings → Diagnostics (MOB-06), as T3's crash-log-model: a start that
// failed before the first screen, with the error's kind and where it was thrown. Free-form errors can contain prompts.
// Keep only standard error types and source locations, including when reading older entries.

export type Crash = {
  at: number;
  /** `error`, `rejection` or `unfinished` for a start that never reached its first screen nor was left. */
  kind: "error" | "rejection" | "unfinished";
  name: string;
  message: string;
  stack: string[];
  version: string;
  build: string;
};

const KEY = "agent-mobile:crashes";
const BOOT_KEY = "agent-mobile:boot";
export const CRASH_DAYS = 7;
const KEPT = 20;
const DAY_MS = 86_400_000;

type Storage = Pick<globalThis.Storage, "getItem" | "setItem" | "removeItem">;

/** One line of an error with what could be a person's words or secrets taken out. */
export function sanitize(text: string, limit = 160) {
  const line = text.split("\n")[0] ?? "";
  return line
    .replace(/(["'`“‘«])(?:(?!\1).)*\1?/g, "$1…$1")
    .replace(/\b[a-z][a-z0-9+.-]*:\/\/\S+/gi, "[link]")
    .replace(/[\w.+-]+@[\w-]+\.[\w.-]+/g, "[address]")
    .replace(/(?:\/Users|\/home|[A-Z]:\\Users)[\\/][^\\/\s]+/g, "~")
    .replace(/[A-Za-z0-9+/_=-]{20,}/g, "[…]")
    .replace(/\d{4,}/g, "#")
    .replace(/\s+/g, " ")
    .trim()
    .slice(0, limit);
}

/** A stack frame reduced to the function and the file of the app it ran in, without the address or query. */
export function frame(line: string) {
  const text = line.trim().replace(/^at\s+/, "");
  if (!text) return null;
  // Chrome writes `name (place)` or the place alone; Safari and Firefox write `name@place`.
  let name = "";
  let place = text;
  const parens = /^(.*?)\s*\((.*)\)$/.exec(text);
  if (parens) [, name = "", place = ""] = parens;
  else if (/^[^\s/]*@/.test(text)) {
    const at = text.indexOf("@");
    name = text.slice(0, at);
    place = text.slice(at + 1);
  }
  const where = /(?:^|\/)([^/\s?#:()]+)(?:[?#][^:\s]*)?(?::(\d+))?(?::(\d+))?$/.exec(place);
  const fn = sanitize(name, 60) || "<anonymous>";
  if (!where) return fn === "<anonymous>" ? null : fn;
  const [, file, row, column] = where;
  return `${fn} (${file}${row ? `:${row}` : ""}${column ? `:${column}` : ""})`;
}

export function stackOf(error: unknown) {
  const stack = error instanceof Error && typeof error.stack === "string" ? error.stack : "";
  return stack
    .split("\n")
    .slice(0, 12)
    .map(frame)
    .filter((line): line is string => !!line && !/^\w*Error\b/.test(line))
    .slice(0, 8);
}

// A stack can begin with the complete error message, including multiple unquoted lines.
const sourceFrame = /^(?:[\w.$]+|<anonymous>) \([\w.-]+\.(?:js|mjs|tsx?):\d+(?::\d+)?\)$/;
function diagnostic(crash: Crash): Crash {
  const name = /^(?:Type|Range|Syntax|Reference|URI|Eval|Aggregate)?Error$/.test(crash.name) ? crash.name : "Error";
  return {
    ...crash,
    name: crash.kind === "unfinished" ? "Start" : name,
    message:
      crash.kind === "unfinished"
        ? "The app stopped before its first screen."
        : crash.kind === "rejection"
          ? "A startup operation was rejected."
          : "The app could not start.",
    stack: Array.isArray(crash.stack)
      ? crash.stack.filter((line) => typeof line === "string" && sourceFrame.test(line))
      : [],
  };
}

export type CrashLog = ReturnType<typeof createCrashLog>;

/**
 * `begin` marks a start; `ready` marks its first screen; `left` marks a page closed or reloaded before that, which
 * is not a crash. A start that finds the last one neither ready nor left records it as `unfinished`.
 */
export function createCrashLog(
  storage: Storage | null,
  options: { now?: () => number; version: string; build: string },
) {
  const now = options.now ?? Date.now;
  let booting = false;
  let state: "booting" | "ready" | "left" | null = null;

  function read(): Crash[] {
    try {
      const value = JSON.parse(storage?.getItem(KEY) ?? "[]") as Crash[];
      return Array.isArray(value) ? value.filter((entry) => entry && Number.isFinite(entry.at)).map(diagnostic) : [];
    } catch {
      return [];
    }
  }
  function write(crashes: Crash[]) {
    try {
      storage?.setItem(KEY, JSON.stringify(crashes));
    } catch {
      // Nothing to keep it in: the log is lost with the page.
    }
  }
  function recent(crashes: Crash[]) {
    const since = now() - CRASH_DAYS * DAY_MS;
    return crashes.filter((crash) => crash.at >= since).slice(-KEPT);
  }
  function add(kind: Crash["kind"], error: unknown) {
    const name = error instanceof Error ? error.name : "Error";
    const crash: Crash = {
      at: now(),
      kind,
      name,
      message: "",
      stack: stackOf(error),
      version: options.version,
      build: options.build,
    };
    write(recent([...read(), diagnostic(crash)]));
  }
  function mark(value: "booting" | "ready" | "left") {
    state = value;
    try {
      storage?.setItem(BOOT_KEY, JSON.stringify({ state: value, at: now() }));
    } catch {
      // As above.
    }
  }

  return {
    /** Records the last start if it ended without its first screen, then marks this one. */
    begin() {
      write(recent(read()));
      try {
        const last = JSON.parse(storage?.getItem(BOOT_KEY) ?? "null") as { state: string; at: number } | null;
        if (last?.state === "booting") {
          const crash: Crash = {
            at: last.at,
            kind: "unfinished",
            name: "Start",
            message: "The app stopped before its first screen.",
            stack: [],
            version: options.version,
            build: options.build,
          };
          write(recent([...read(), diagnostic(crash)]));
        }
      } catch {
        // A damaged mark says nothing about the last start.
      }
      booting = true;
      mark("booting");
    },
    /** An error during the start. After the first screen errors are not startup crashes. */
    error(kind: "error" | "rejection", error: unknown) {
      if (!booting || state !== "booting") return;
      add(kind, error);
      // This start is recorded already; its end must not count twice.
      mark("left");
    },
    ready() {
      booting = false;
      if (state === "booting") mark("ready");
    },
    left() {
      if (state === "booting") mark("left");
    },
    list(): Crash[] {
      const crashes = recent(read());
      write(crashes);
      return crashes;
    },
    clear() {
      try {
        storage?.removeItem(KEY);
      } catch {
        // As above.
      }
    },
  };
}

/** The report to copy or share, as T3's: a heading, then one block per crash. */
export function crashReport(crashes: Crash[], app: { version: string; build: string; host: string; device: string }) {
  const head = [
    `Agent mobile ${app.version || "unknown"} (${app.build || "dev"})`,
    `Computer: Agent ${app.host || "unknown"}`,
    `Device: ${app.device}`,
  ];
  if (!crashes.length) return [...head, "", "No startup crashes in the last 7 days."].join("\n");
  const blocks = crashes
    .toSorted((a, b) => b.at - a.at)
    .map((crash) =>
      [
        `--- ${new Date(crash.at).toISOString()} ---`,
        `${crash.kind}: ${crash.name}${crash.message ? `: ${crash.message}` : ""}`,
        `Agent ${crash.version || "unknown"} (${crash.build || "dev"})`,
        ...crash.stack.map((line) => `  at ${line}`),
      ].join("\n"),
    );
  return [...head, "", ...blocks].join("\n");
}

/** The build's name: the hashed file name of the bundle that runs, which differs between any two builds. */
export function buildOf(url: string) {
  const file = url.split(/[?#]/)[0]!.split("/").pop() ?? "";
  // Vite names a chunk `<name>-<hash>.js`; the hash may itself hold `-` or `_`.
  const hashed = /^(.+-[A-Za-z0-9_-]{6,})\.js$/.exec(file);
  return hashed ? hashed[1]! : "dev";
}

export function deviceStorage(): Storage | null {
  try {
    return typeof localStorage === "undefined" ? null : localStorage;
  } catch {
    return null;
  }
}
