// ASCII-only fixtures. No downloaded PDF, private content, external editor or viewer is involved.
export function sample(pages: number, address = "https://example.invalid") {
  const objects = [
    "<< /Type /Catalog /Pages 2 0 R >>",
    "<< /Type /Pages /Count " +
      pages +
      " /Kids [" +
      Array.from({ length: pages }, (_, index) => String(4 + 2 * index) + " 0 R").join(" ") +
      "] >>",
    "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
  ];
  for (let page = 1; page <= pages; page++) {
    const text = page === 2 || page === 79 ? "Needle" : "Sample";
    const draw = "0.5 g 30 55 42 39 re f 0 g BT /F1 14 Tf 20 345 Td (" + text + " page " + page + ") Tj ET\n";
    const link =
      page === 1
        ? " /Annots [<< /Type /Annot /Subtype /Link /Rect [20 339 120 360] /A << /S /URI /URI (" +
          address +
          "/synthetic-link) >> >>]"
        : "";
    objects.push(
      "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 310 400] /Resources << /Font << /F1 3 0 R >> >> /Contents " +
        String(3 + 2 * page) +
        " 0 R" +
        link +
        " >>",
    );
    objects.push("<< /Length " + draw.length + " >>\nstream\n" + draw + "endstream");
  }
  let pdf = "%PDF-1.7\n";
  const offsets = ["0000000000 65535 f "];
  objects.forEach((value, i) => {
    offsets.push(String(pdf.length).padStart(10, "0") + " 00000 n ");
    pdf += String(i + 1) + " 0 obj\n" + value + "\nendobj\n";
  });
  const start = pdf.length;
  pdf += "xref\n0 " + offsets.length + "\n" + offsets.join("\n") + "\n";
  return pdf + "trailer\n<< /Size " + offsets.length + " /Root 1 0 R >>\nstartxref\n" + start + "\n%%EOF\n";
}
