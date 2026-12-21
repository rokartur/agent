import { openDocumentPackage, readPackage } from "./file-package";
import { FormatError, type DocumentView, type Sheet } from "./file-document-xml";
import { readDocument } from "./file-documents";

export type PageSet = Extract<DocumentView, { type: "pages" }>;
export type Workbook = { name: string; columns: number; length: number }[];
export type Region = { sheet: number; top: number; left: number; bottom: number; right: number };
export type SheetData = Region & { rows: string[][] };
export type PackageState =
  | { state: "locked"; incorrect: boolean }
  | { state: "error"; error: string }
  | { state: "entry"; bytes: Uint8Array<ArrayBuffer> }
  | { state: "pages"; view: PageSet; assets: Map<string, Uint8Array<ArrayBuffer>> }
  | { state: "sheets"; sheets: Workbook };
export type PackageMessage = PackageState | { state: "cells"; data: SheetData };
type Request =
  | { op: "open"; bytes: Uint8Array; kind: string; entry?: string; password?: string }
  | ({ op: "cells" } & Region);

const reply = (result: PackageMessage, transfer: ArrayBuffer[] = []) => self.postMessage(result, { transfer });
let workbook: Sheet[] = [];

function cells({ sheet, top, left, bottom, right }: Region) {
  const source = workbook[sheet];
  if (!source || top < 0 || left < 0 || bottom - top > 512 || right - left > 160) return;
  const rows = source.rows.slice(top, bottom).map((row) => row.slice(left, right));
  reply({ state: "cells", data: { sheet, top, left, bottom, right, rows } });
}

// Keep complete sheets and unreferenced package members off the UI thread.
self.onmessage = async ({ data }: MessageEvent<Request>) => {
  if (data.op === "cells") return cells(data);
  try {
    const archive =
      data.entry === undefined
        ? await openDocumentPackage(data.kind, data.bytes, data.password)
        : await readPackage(data.bytes, data.entry, data.password);
    if (archive.state !== "ready") return reply(archive);
    if (data.entry !== undefined) {
      const bytes = archive.files.get(data.entry);
      if (!bytes) throw new FormatError("This entry is unavailable.");
      return reply({ state: "entry", bytes }, [bytes.buffer]);
    }
    const view = readDocument(data.kind, archive.files);
    if (view.type === "sheets") {
      workbook = view.sheets;
      const sheets = workbook.map(({ name, rows }) => ({
        name,
        length: rows.length,
        columns: rows.reduce((max, row) => Math.max(max, row.length), 0),
      }));
      return reply({ state: "sheets", sheets });
    }
    const assets = new Map<string, Uint8Array<ArrayBuffer>>();
    const use = (key: string) => {
      const bytes = archive.files.get(key);
      if (bytes) assets.set(key, bytes);
    };
    for (const page of view.pages) {
      for (const block of page.blocks) if ("src" in block) use(block.src);
      for (const cue of page.cues ?? []) use(cue.src);
    }
    reply(
      { state: "pages", view, assets },
      Array.from(assets.values(), (bytes) => bytes.buffer),
    );
  } catch (error) {
    reply({
      state: "error",
      error:
        error instanceof FormatError
          ? error.message
          : "Could not read the document. Check the file or open it in another app.",
    });
  }
};
