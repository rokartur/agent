// A Jupyter notebook as T3's NotebookPreview shows it: Markdown cells rendered, code cells with their source and
// outputs. Outputs that would run (HTML, JavaScript, widgets) are never executed: their plain text stands in.
import { msg } from "./internationalization";

export const HTML_OUTPUT = msg("[HTML output is not shown]");

export type NotebookOutput =
  | { kind: "text"; text: string }
  | { kind: "image"; src: string }
  | { kind: "error"; text: string };
export type NotebookCell = {
  kind: "markdown" | "code" | "raw";
  source: string;
  outputs: NotebookOutput[];
  count: number | null;
};
export type Notebook = { language: string; cells: NotebookCell[] };

const joined = (value: unknown) => (Array.isArray(value) ? value.join("") : typeof value === "string" ? value : "");
// Terminal colors in tracebacks.
// oxlint-disable-next-line no-control-regex
const stripAnsi = (text: string) => text.replace(/\u001b\[[0-9;]*m/g, "");

function output(raw: Record<string, unknown>): NotebookOutput | null {
  const type = raw.output_type;
  if (type === "stream") return { kind: "text", text: joined(raw.text) };
  if (type === "error") {
    const traceback = Array.isArray(raw.traceback)
      ? raw.traceback.map(String).join("\n")
      : `${raw.ename}: ${raw.evalue}`;
    return { kind: "error", text: stripAnsi(traceback) };
  }
  if (type === "execute_result" || type === "display_data") {
    const data = (raw.data ?? {}) as Record<string, unknown>;
    for (const mime of ["image/png", "image/jpeg", "image/gif"]) {
      const value = joined(data[mime]).replace(/\s/g, "");
      if (value) return { kind: "image", src: `data:${mime};base64,${value}` };
    }
    const svg = joined(data["image/svg+xml"]);
    // An SVG loads in <img>, where its scripts never run.
    if (svg) return { kind: "image", src: `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}` };
    const text = joined(data["text/plain"]) || joined(data["text/markdown"]);
    if (text) return { kind: "text", text };
    if (data["text/html"] !== undefined) return { kind: "text", text: HTML_OUTPUT };
    return null;
  }
  return null;
}

export function parseNotebook(text: string): Notebook {
  let raw: unknown;
  try {
    raw = JSON.parse(text);
  } catch {
    throw new Error(msg("This file is not a Jupyter notebook: it is not valid JSON."));
  }
  const notebook = raw as {
    cells?: unknown;
    metadata?: { language_info?: { name?: unknown }; kernelspec?: { language?: unknown } };
  };
  if (!Array.isArray(notebook?.cells)) throw new Error(msg("This file is not a Jupyter notebook: it has no cells."));
  const language = String(
    notebook.metadata?.language_info?.name ?? notebook.metadata?.kernelspec?.language ?? "python",
  );
  const cells = notebook.cells.map((cell: Record<string, unknown>): NotebookCell => {
    const kind = cell.cell_type === "markdown" ? "markdown" : cell.cell_type === "code" ? "code" : "raw";
    const outputs = Array.isArray(cell.outputs)
      ? cell.outputs.map((item) => output(item as Record<string, unknown>)).filter((item) => item !== null)
      : [];
    const count = typeof cell.execution_count === "number" ? cell.execution_count : null;
    return { kind, source: joined(cell.source), outputs, count };
  });
  return { language, cells };
}
