import { spanText, type Place, type RowSpan } from "./file-row-text";

/** Limits keep a small file with a huge declared page or an oversized bitmap out of a giant canvas. */
export const PDF_MAX_PAGES = 2_000;
export const PDF_SEARCH_LIMIT = 4 * 1024 * 1024;
export const PDF_GAP = 16;
export const MIN_ZOOM = 0.25;
export const MAX_ZOOM = 3;

export function pageWidth(viewport: number, original: number, zoom: number | null) {
  return Math.min(8192, Math.max(1, zoom === null ? viewport - 2 * PDF_GAP : original * zoom));
}

export function changeZoom(zoom: number, direction: -1 | 1) {
  return Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, zoom + direction * 0.25));
}

/** Leave room for rounding both backing dimensions up, at most one row and one column. */
export function canvasScale(width: number, height: number, dpr: number) {
  if (!(width > 0 && height > 0 && Number.isFinite(width * height))) throw new Error("Invalid PDF page size");
  const pixels = 8 * 1024 * 1024 - 2 * 8192 - 1;
  return Math.min(2, dpr || 1, 8192 / width, 8192 / height, Math.sqrt(pixels / (width * height)));
}

export function pdfText(items: readonly unknown[]) {
  let text = "";
  for (const item of items) {
    if (item && typeof item === "object" && "str" in item && typeof item.str === "string")
      text += item.str + ("hasEOL" in item && item.hasEOL ? "\n" : "");
  }
  return text;
}

/** The text of a selection over several pages. Its columns count the characters of a page's text layer, which has no
 * character where `pdfText` puts a line break. */
export function pdfSelection(pages: string[], { from, to }: RowSpan) {
  const place = ({ row, column }: Place) => {
    const text = pages[row]!;
    let at = 0;
    for (let left = column; at < text.length && left > 0; at++) if (text[at] !== "\n") left--;
    return { row, column: at };
  };
  return spanText({ from: place(from), to: place(to) }, (row) => pages[row]!);
}

const normalize = (value: string) => value.trim().replace(/\s+/gu, " ").toLowerCase();

/** Find navigates by matching page. Search text stays with the open document. */
export function searchablePages(pages: string[], query: string) {
  const term = normalize(query);
  return term ? pages.flatMap((page, i) => (normalize(page).includes(term) ? [i] : [])) : [];
}

/** Never forward a PDF action, local filename or embedded credential to an opener. */
export function validLink(raw: unknown) {
  if (typeof raw !== "string" || !/^https?:\/\//i.test(raw)) return null;
  try {
    const url = new URL(raw);
    return url.username || url.password ? null : url.href;
  } catch {
    return null;
  }
}
