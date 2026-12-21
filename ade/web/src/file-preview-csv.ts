// RFC 4180 rows for the table preview (T3's DelimitedTablePreview / VirtualTablePreview): quoted fields keep
// delimiters, doubled quotes and line breaks; CRLF and LF both end a row.

export const TABLE_MAX_ROWS = 5_000_000;
export const TABLE_MAX_COLUMNS = 1024;

export type Table = { rows: string[][]; columns: number; truncated: boolean; columnsTruncated: boolean };

type Limits = { maxRows?: number; maxColumns?: number };
type Visitor = {
  onField?: (start: number, end: number, quoted: boolean) => void;
  onRow: (next: number, count: number) => void;
};

// Indexing and decoding use the same record boundaries. In particular a
// quoted line break is data and must never begin a new worker page.
function scan(
  text: string,
  delimiter: "," | "\t",
  { maxRows = TABLE_MAX_ROWS, maxColumns = TABLE_MAX_COLUMNS }: Limits,
  visitor: Visitor,
) {
  let rowStart = 0;
  let fieldStart = 0;
  let fields = 0;
  let count = 0;
  let columns = 0;
  let columnsTruncated = false;
  let quoted = false;
  const field = (at: number) => {
    if (fields < maxColumns) {
      visitor.onField?.(fieldStart, at, text[fieldStart] === '"');
      fields++;
    } else columnsTruncated = true;
    fieldStart = at + 1;
  };
  const row = (next: number) => {
    count++;
    columns = Math.max(columns, fields);
    fields = 0;
    fieldStart = rowStart = next;
    visitor.onRow(next, count);
  };
  for (let i = 0; i < text.length && count < maxRows; i++) {
    const ch = text[i]!;
    if (quoted) {
      if (ch === '"') {
        if (text[i + 1] === '"') i++;
        else quoted = false;
      }
    } else if (ch === '"' && i === fieldStart) quoted = true;
    else if (ch === delimiter) field(i);
    else if (ch === "\n" || ch === "\r") {
      field(i);
      if (ch === "\r" && text[i + 1] === "\n") i++;
      row(i + 1);
    }
  }
  if (rowStart < text.length && count < maxRows) {
    field(text.length);
    row(text.length);
  }
  return { count, columns, truncated: rowStart < text.length, columnsTruncated, end: rowStart };
}

export function parseDelimited(text: string, delimiter: "," | "\t", limits: Limits = {}): Table {
  const rows: string[][] = [];
  let fields: string[] = [];
  const { columns, truncated, columnsTruncated } = scan(text, delimiter, limits, {
    onField(start, end, quoted) {
      if (!quoted) fields.push(text.slice(start, end));
      else {
        const part = text.slice(start + 1, text[end - 1] === '"' ? end - 1 : end);
        fields.push(part.replaceAll('""', '"'));
      }
    },
    onRow() {
      rows.push(fields);
      fields = [];
    },
  });
  return { rows, columns, truncated, columnsTruncated };
}

/** Retain one string and a page offset per 200 rows, instead of allocating
 * millions of arrays. The untouched string also preserves source quoting,
 * original line endings and columns beyond the viewing limit on copy. */
export function indexDelimited(text: string, delimiter: "," | "\t", pageRows: number, limits: Limits = {}) {
  const starts = [0];
  const { end, ...meta } = scan(text, delimiter, limits, {
    onRow(next, count) {
      if (count % pageRows === 0) starts.push(next);
    },
  });
  return {
    ...meta,
    text,
    page(index: number) {
      const start = starts[index];
      if (start === undefined || start >= end) return [];
      return parseDelimited(text.slice(start, starts[index + 1] ?? end), delimiter, limits).rows;
    },
  };
}
