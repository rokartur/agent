import {
  attr,
  child,
  descendants,
  elements,
  first,
  invalid,
  limit,
  named,
  positive,
  Reader,
  text,
  type Sheet,
  type XmlElement,
} from "./file-document-xml";

const ROWS = 200000;
const COLS = 16384;

function column(address: string, fallback: number) {
  if (!address) return fallback;
  const name = /^([A-Z]+)\d+$/i.exec(address)?.[1]?.toUpperCase();
  if (!name) return invalid();
  let n = 0;
  for (const letter of name) {
    n = n * 26 + letter.charCodeAt(0) - 64;
    if (n > COLS) limit();
  }
  return n - 1;
}

function sharedText(item: XmlElement) {
  return Array.from(descendants(item, "t"), text).join("");
}

function display(cell: XmlElement, strings: string[]) {
  const value = text(child(cell, "v"));
  switch (attr(cell, "t")) {
    case "s":
      return strings[Number(value)] ?? "";
    case "inlineStr":
      return sharedText(cell);
    case "b":
      return value === "1" ? "TRUE" : "FALSE";
    // A formula's cached result is safe to show. Never evaluate formulas or fetch linked workbooks.
    default:
      return value;
  }
}

export function officeSheets(reader: Reader): Sheet[] {
  const sheets: Sheet[] = [];
  const strings: string[] = [];
  if (reader.parts.has("xl/sharedStrings.xml"))
    reader.require("xl/sharedStrings.xml", "si", (entry) => strings.push(sharedText(entry)));
  const part = "xl/workbook.xml";
  const book = reader.require(part);
  const links = reader.links(part);
  for (const sheet of descendants(book, "sheet")) {
    if (sheets.length >= 128) limit();
    const rows: string[][] = [];
    const id = attr(sheet, "r:id") || attr(sheet, "id");
    const path = links.get(id) ?? invalid();
    reader.require(path, "row", (entry) => {
      const number = positive(attr(entry, "r"), rows.length + 1, ROWS);
      if (number <= rows.length) return invalid();
      reader.count(number - rows.length, 0);
      while (rows.length < number - 1) rows.push([]);
      const row: string[] = [];
      for (const cell of named(entry, "c")) {
        const col = column(attr(cell, "r"), row.length);
        if (col < row.length) return invalid();
        if (col >= COLS) limit();
        const value = display(cell, strings);
        reader.count(col + 1 - row.length, value.length);
        while (row.length < col) row.push("");
        row.push(value);
      }
      rows.push(row);
    });
    sheets.push({ name: attr(sheet, "name") || "Sheet " + (sheets.length + 1), rows });
  }
  return sheets.length ? sheets : invalid();
}

function odfValue(cell: XmlElement) {
  if (cell.name === "covered-table-cell") return "";
  return (
    Array.from(descendants(cell, "p"), text).join("\n") ||
    attr(cell, "value") ||
    attr(cell, "string-value") ||
    attr(cell, "date-value") ||
    attr(cell, "boolean-value")
  );
}

export function odfTable(reader: Reader, table: XmlElement) {
  const rows: string[][] = [];
  for (const source of descendants(table, "table-row")) {
    const repeat = positive(attr(source, "number-rows-repeated"), 1, ROWS);
    const row: string[] = [];
    for (const cell of elements(source)) {
      if (!["table-cell", "covered-table-cell"].includes(cell.name)) continue;
      const count = positive(attr(cell, "number-columns-repeated"), 1, COLS);
      const value = odfValue(cell);
      if (row.length + count > COLS) limit();
      reader.count(count * repeat, value.length * count * repeat);
      for (let i = 0; i < count; i++) row.push(value);
    }
    reader.count(repeat, 0);
    if (rows.length + repeat > ROWS) limit();
    for (let i = 0; i < repeat; i++) rows.push(row);
  }
  return rows;
}

export function odfSheets(reader: Reader, doc: XmlElement): Sheet[] {
  const book = first(doc, "spreadsheet") ?? invalid();
  const result: Sheet[] = [];
  for (const table of descendants(book, "table")) {
    if (result.length >= 128) limit();
    result.push({ name: attr(table, "name") || "Sheet " + (result.length + 1), rows: odfTable(reader, table) });
  }
  return result.length ? result : invalid();
}
