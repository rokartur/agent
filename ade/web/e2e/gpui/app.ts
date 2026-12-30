// The native app as the tests reach it: `ade/src/e2e.rs` answers one JSON line with another.
import { connect, type Socket } from "node:net";

/** An element or a text of the window, as `tree` of ade/src/e2e.rs lists them. */
export type Raw = {
  parent: number | null;
  box: [number, number, number, number];
  clip: [number, number, number, number];
  id?: string;
  /** Where it is scrolled to, and how far it can be: left, top, most left, most top. */
  scroll?: [number, number, number, number];
  /** What the element was given with `.data(name, value)`. */
  data?: Record<string, string>;
  text?: string;
  role?: string;
  label?: string;
  value?: string;
  description?: string;
  placeholder?: string;
  shortcut?: string;
  focusable?: boolean;
  focused?: boolean;
  disabled?: boolean;
  hidden?: boolean;
  modal?: boolean;
  busy?: boolean;
  readonly?: boolean;
  required?: boolean;
  selected?: boolean;
  expanded?: boolean;
  toggled?: "true" | "false" | "mixed";
  live?: string;
  popup?: string;
  orientation?: string;
  current?: string;
  now?: number;
  min?: number;
  max?: number;
  level?: number;
  place?: number;
  of?: number;
  rows?: number;
};

/** What the page had on its root element: the marks and the variables of the appearance the window is painted with. */
export type Look = { attributes: Record<string, string>; variables: Record<string, string> };

export type Shown = {
  size: [number, number];
  title: string;
  active: boolean;
  scale: number;
  theme?: "light" | "dark";
  look?: Look;
  nodes: Raw[];
};

type Waiting = { resolve: (value: unknown) => void; reject: (error: Error) => void };

export class App {
  private next = 0;
  private readonly waiting = new Map<number, Waiting>();
  private closed = false;

  private constructor(private readonly socket: Socket) {
    let buffer = "";
    socket.setEncoding("utf8");
    socket.on("data", (chunk: string) => {
      buffer += chunk;
      const lines = buffer.split("\n");
      buffer = lines.pop()!;
      for (const line of lines) {
        const { id, value, error } = JSON.parse(line) as { id: number; value?: unknown; error?: unknown };
        const waiting = this.waiting.get(id);
        this.waiting.delete(id);
        // The page's `invoke` rejected with the command's own error, a string.
        if (error !== undefined) waiting?.reject(new Error(String(error)));
        else waiting?.resolve(value);
      }
    });
    const end = () => {
      this.closed = true;
      for (const { reject } of this.waiting.values()) reject(new Error("the app closed"));
      this.waiting.clear();
    };
    socket.on("close", end);
    socket.on("error", end);
  }

  static async connect(port: number, alive: () => boolean, patience = 30_000): Promise<App> {
    const until = Date.now() + patience;
    for (;;) {
      const socket = await new Promise<Socket | null>((resolve) => {
        const trying = connect(port, "127.0.0.1", () => resolve(trying));
        trying.once("error", () => resolve(null));
      });
      if (socket) {
        const app = new App(socket);
        while (!(await app.request<string[]>("windows")).length && alive() && Date.now() < until)
          await new Promise((resolve) => setTimeout(resolve, 20));
        return app;
      }
      if (!alive()) throw new Error("the app ended before its window opened");
      if (Date.now() > until) throw new Error(`the app did not listen on port ${port}`);
      await new Promise((resolve) => setTimeout(resolve, 100));
    }
  }

  get ended() {
    return this.closed;
  }

  /** Whether an answer of the app is still to come. */
  get busy() {
    return this.waiting.size > 0;
  }

  request<T>(op: string, fields: Record<string, unknown> = {}): Promise<T> {
    if (this.closed) return Promise.reject(new Error("the app closed"));
    const id = this.next++;
    return new Promise<T>((resolve, reject) => {
      this.waiting.set(id, { resolve: resolve as (value: unknown) => void, reject });
      this.socket.write(JSON.stringify({ id, op, ...fields }) + "\n");
    });
  }

  close() {
    this.socket.destroy();
  }
}
