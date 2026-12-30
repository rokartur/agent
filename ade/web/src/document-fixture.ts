import { Uint8ArrayReader, Uint8ArrayWriter, ZipWriter } from "@zip.js/zip.js";

/** Only generated sample bytes. No external documents or private credentials. */
export async function makeDocument(files: Record<string, string | Uint8Array>, password?: string) {
  const archive = new ZipWriter(new Uint8ArrayWriter(), { useWebWorkers: false });
  for (const [name, value] of Object.entries(files)) {
    const bytes = typeof value === "string" ? new TextEncoder().encode(value) : value;
    await archive.add(name, new Uint8ArrayReader(bytes), { level: 0, password });
  }
  return archive.close();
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
