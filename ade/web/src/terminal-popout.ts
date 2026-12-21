/** The PTY and its native channels live in the main window for the life of a terminal. A detached tab is
 * another xterm view. It starts with a snapshot of parsed cells, never with a replay of earlier program output. */
export type TerminalSnapshot = {
  cols: number;
  rows: number;
  screen: string;
  scrollback: number;
  cwd: string | null;
  exited: string | null;
};

type ToView =
  | { kind: "screen"; state: TerminalSnapshot }
  | { kind: "output"; data: Uint8Array }
  | { kind: "status"; exited: string | null };

type ToHost =
  | { kind: "open" | "restart" }
  | { kind: "write"; data: string }
  | { kind: "resize"; cols: number; rows: number }
  | { kind: "scroll"; scrollback: number };

type Host = {
  capture: (ready: (state: TerminalSnapshot) => void) => void;
  write: (data: string) => void;
  resize: (cols: number, rows: number) => void;
  scroll: (offset: number) => void;
  restart: () => void;
};

type View = {
  restore: (state: TerminalSnapshot, ready: () => void) => void;
  output: (data: Uint8Array) => void;
  status: (exited: string | null) => void;
};

/** A private channel per terminal. A terminal never exists in more than one popup. */
const channel = (id: string) => new BroadcastChannel(`ade-terminal:${id}`);

export function publishTerminal(id: string, host: Host) {
  const port = channel(id);
  const post = (message: ToView) => port.postMessage(message);
  let live = false;
  let closed = false;
  port.onmessage = ({ data }: MessageEvent<ToHost>) => {
    if (closed) return;
    if (data.kind === "open") {
      live = false;
      host.capture((state) => {
        if (closed) return;
        post({ kind: "screen", state });
        live = true;
      });
      return;
    }
    if (!live) return;
    if (data.kind === "write") host.write(data.data);
    if (data.kind === "resize") host.resize(data.cols, data.rows);
    if (data.kind === "scroll") host.scroll(data.scrollback);
    if (data.kind === "restart") host.restart();
  };
  return {
    active: () => live,
    output(data: Uint8Array) {
      if (live) post({ kind: "output", data });
    },
    status(exited: string | null) {
      if (live) post({ kind: "status", exited });
    },
    close() {
      closed = true;
      live = false;
      port.close();
    },
  };
}

export function followTerminal(id: string, view: View) {
  const port = channel(id);
  let ready = false;
  let closed = false;
  const post = (message: ToHost) => {
    if (ready) port.postMessage(message);
  };
  port.onmessage = ({ data }: MessageEvent<ToView>) => {
    if (closed) return;
    if (data.kind === "screen") {
      ready = false;
      view.restore(data.state, () => {
        ready = !closed;
      });
    }
    if (data.kind === "output") view.output(data.data);
    if (data.kind === "status") view.status(data.exited);
  };
  port.postMessage({ kind: "open" });
  return {
    write: (data: string) => post({ kind: "write", data }),
    resize: (cols: number, rows: number) => post({ kind: "resize", cols, rows }),
    scroll: (scrollback: number) => post({ kind: "scroll", scrollback }),
    restart: () => post({ kind: "restart" }),
    close() {
      closed = true;
      ready = false;
      port.close();
    },
  };
}
