// What the page says on its console and what it fails with, for the agent that drives it.
(() => {
  const tell = globalThis.webkit?.messageHandlers?.__adeConsole;
  if (!tell || globalThis.console.__ade) return;
  const post = tell.postMessage.bind(tell);
  const written = (value) => {
    if (value === null) return { type: "object", subtype: "null", value: null };
    const type = typeof value;
    if (type === "string") return { type, value: value.slice(0, 4000) };
    if (type === "boolean" || (type === "number" && Number.isFinite(value))) return { type, value };
    if (type === "number" || type === "bigint") return { type, unserializableValue: `${value}${type === "bigint" ? "n" : ""}` };
    if (type === "undefined") return { type };
    try {
      if (value instanceof Error) return { type, description: `${value.name}: ${value.message}\n${value.stack ?? ""}`.slice(0, 4000) };
      if (value instanceof Element) return { type, description: value.outerHTML.slice(0, 500) };
      if (type === "object") {
        const text = JSON.stringify(value);
        if (text !== undefined) return { type, description: text.slice(0, 4000) };
      }
      return { type, description: String(value).slice(0, 4000) };
    } catch {
      return { type, description: Object.prototype.toString.call(value) };
    }
  };
  const names = { log: "log", info: "info", debug: "debug", warn: "warning", error: "error", trace: "trace", dir: "dir", table: "table" };
  for (const [name, type] of Object.entries(names)) {
    const own = console[name];
    if (typeof own !== "function") continue;
    console[name] = function (...args) {
      try {
        post(JSON.stringify({ console: { type, args: args.slice(0, 20).map(written) } }));
      } catch {
        // The page's own call goes on whatever becomes of the report.
      }
      return own.apply(this, args);
    };
  }
  const check = console.assert;
  console.assert = function (held, ...args) {
    if (!held) post(JSON.stringify({ console: { type: "assert", args: args.slice(0, 20).map(written) } }));
    return check.call(this, held, ...args);
  };
  Object.defineProperty(console, "__ade", { value: true });
  const failed = (error, text) => post(JSON.stringify({ exception: { text, exception: written(error) } }));
  addEventListener("error", (event) => {
    if (event instanceof ErrorEvent) failed(event.error ?? event.message, event.message);
  });
  addEventListener("unhandledrejection", (event) => failed(event.reason, "Uncaught (in promise)"));
})();
