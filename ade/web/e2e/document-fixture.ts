import { Uint8ArrayReader, Uint8ArrayWriter, ZipWriter } from "@zip.js/zip.js";

// One second of silence, 8-bit unsigned mono PCM at 8 kHz, no input devices or sound output.
export function silentWave() {
  const bytes = Buffer.alloc(8044, 128);
  bytes.write("RIFF");
  bytes.writeUInt32LE(bytes.length - 8, 4);
  bytes.write("WAVEfmt ", 8);
  bytes.writeUInt32LE(16, 16);
  bytes.writeUInt16LE(1, 20);
  bytes.writeUInt16LE(1, 22);
  bytes.writeUInt32LE(8000, 24);
  bytes.writeUInt32LE(8000, 28);
  bytes.writeUInt16LE(1, 32);
  bytes.writeUInt16LE(8, 34);
  bytes.write("data", 36);
  bytes.writeUInt32LE(8000, 40);
  return bytes;
}

/** Only generated sample bytes. No external documents or private credentials. */
export async function makeDocument(files: Record<string, string | Uint8Array>, password?: string) {
  const archive = new ZipWriter(new Uint8ArrayWriter(), { useWebWorkers: false });
  for (const [name, value] of Object.entries(files)) {
    const bytes = typeof value === "string" ? new TextEncoder().encode(value) : value;
    await archive.add(name, new Uint8ArrayReader(bytes), { level: 0, password });
  }
  return archive.close();
}

export const letter = {
  "word/document.xml":
    '<w:document xmlns:w="urn:test-word"><w:body><w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Agenda</w:t></w:r></w:p><w:p><w:r><w:t xml:space="preserve">Bring </w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t>notes</w:t></w:r></w:p></w:body></w:document>',
};

export const slides = {
  "ppt/presentation.xml":
    '<p:presentation xmlns:p="urn:p" xmlns:r="urn:r"><p:sldIdLst><p:sldId id="3" r:id="r1"/><p:sldId id="1" r:id="r2"/></p:sldIdLst></p:presentation>',
  "ppt/_rels/presentation.xml.rels":
    '<Relationships><Relationship Id="r1" Target="slides/slide2.xml"/><Relationship Id="r2" Target="slides/slide1.xml"/></Relationships>',
  "ppt/slides/slide2.xml":
    '<p:sld xmlns:p="urn:p" xmlns:a="urn:a"><p:cSld><p:spTree><p:sp><p:txBody><a:p><a:r><a:t>First steps</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>',
  "ppt/slides/slide1.xml":
    '<p:sld xmlns:p="urn:p" xmlns:a="urn:a"><p:cSld><p:spTree><p:sp><p:txBody><a:p><a:r><a:t>Summary</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>',
};

export function workbook(rows: number) {
  const grid = Array.from(
    { length: rows },
    (_, index) =>
      '<row r="' +
      (index + 2) +
      '"><c r="A' +
      (index + 2) +
      '"><v>' +
      (index + 1) +
      '</v></c><c r="C' +
      (index + 2) +
      '" t="inlineStr"><is><t>Row ' +
      (index + 1) +
      "</t></is></c></row>",
  ).join("");
  return {
    "xl/workbook.xml":
      '<workbook xmlns:r="urn:r"><sheets><sheet name="Items" r:id="main"/><sheet name="Totals" r:id="total"/></sheets></workbook>',
    "xl/_rels/workbook.xml.rels":
      '<Relationships><Relationship Id="main" Target="worksheets/sheet3.xml"/><Relationship Id="total" Target="/xl/worksheets/sheet1.xml"/></Relationships>',
    "xl/sharedStrings.xml": "<sst><si><t>Number</t></si><si><r><t>Row </t></r><r><t>label</t></r></si></sst>",
    "xl/worksheets/sheet3.xml":
      '<worksheet><sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="C1" t="s"><v>1</v></c></row>' +
      grid +
      "</sheetData></worksheet>",
    "xl/worksheets/sheet1.xml":
      '<worksheet><sheetData><row r="1"><c r="A1"><f>SUM(1,2)</f><v>3</v></c><c r="B1" t="b"><v>1</v></c></row></sheetData></worksheet>',
  };
}

export const odf = {
  "content.xml":
    '<office:document-content xmlns:office="urn:o" xmlns:text="urn:t" xmlns:table="urn:b"><office:body><office:spreadsheet><table:table table:name="Grades"><table:table-row table:number-rows-repeated="2"><table:table-cell table:number-columns-repeated="2"><text:p>Result</text:p></table:table-cell><table:table-cell office:value="42"/></table:table-row></table:table></office:spreadsheet></office:body></office:document-content>',
};

export const epub = {
  "META-INF/container.xml": '<container><rootfiles><rootfile full-path="Book/contents.opf"/></rootfiles></container>',
  "Book/contents.opf":
    '<package><metadata><title>Sample book</title></metadata><manifest><item id="first" href="chapters/first.xhtml" media-type="application/xhtml+xml"/><item id="last" href="chapters/last.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="first"/><itemref idref="last"/></spine></package>',
  "Book/chapters/first.xhtml":
    '<html><body><h1>Introduction</h1><p>Chapter one</p><img src="../media/dot.png" alt="Dot"/><script>Do not display</script><img src="https://example.invalid/from-book"/></body></html>',
  "Book/chapters/last.xhtml": "<html><body><h2>Appendix</h2><p>Chapter two</p></body></html>",
  "Book/media/dot.png": new Uint8Array(
    Buffer.from(
      "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=",
      "base64",
    ),
  ),
};
