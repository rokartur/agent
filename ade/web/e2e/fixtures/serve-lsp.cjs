// A pull-diagnostics language server. Only a server launched at the correct root
// can load this file. Split and coalesced stdio frames are equally valid.
const { appendFileSync } = require("node:fs");
let pending = Buffer.alloc(0);
let source = "";
let uri = "";
function handle({ id, method, params }) {
  appendFileSync("requests.log", method + "\n");
  if (process.argv[2] === "silent") return;
  if (method === "textDocument/didOpen") {
    source = params.textDocument.text;
    uri = params.textDocument.uri;
  }
  if (method === "textDocument/didChange") source = params.contentChanges[0].text;
  if (id === undefined) return;
  const point = { line: 0, character: 0 };
  const item = (message, severity = 1) => ({ range: { start: point, end: point }, severity, message });
  const items = [item("preexisting-641")];
  if (source.includes("Pear")) items.push(item("new-error-642"), item("warning-643", 2));
  const at = (line) => ({ uri, range: { start: { line, character: 0 }, end: { line, character: 1 } } });
  // A definition is where it was asked for, so the test sees the position the agent sent.
  const answers = {
    initialize: { capabilities: { diagnosticProvider: { interFileDependencies: false, workspaceDiagnostics: false } } },
    "textDocument/definition": { uri, range: { start: params?.position, end: params?.position } },
    "textDocument/implementation": [at(6)],
    "textDocument/references": [at(1), at(4)],
    "textDocument/hover": { contents: [{ language: "fruit", value: "pear: Fruit 512" }, "Sweet and green."] },
    "textDocument/documentSymbol": [
      {
        name: "Orchard",
        ...at(0),
        selectionRange: at(0).range,
        children: [{ name: "Pear", selectionRange: at(1).range }],
      },
    ],
    "workspace/symbol": [{ name: params?.query + "Tree", location: at(2) }],
  };
  const result = answers[method] ?? { kind: "full", items };
  const body = JSON.stringify({ jsonrpc: "2.0", id, result });
  process.stdout.write("Content-Length: " + Buffer.byteLength(body) + "\r\n\r\n" + body);
}
process.stdin.on("data", (chunk) => {
  pending = Buffer.concat([pending, chunk]);
  while (pending.length) {
    const header = pending.indexOf("\r\n\r\n");
    if (header < 0) return;
    const length = Number(/Content-Length:\s*(\d+)/i.exec(pending.subarray(0, header).toString())[1]);
    const end = header + 4 + length;
    if (pending.length < end) return;
    handle(JSON.parse(pending.subarray(header + 4, end).toString()));
    pending = pending.subarray(end);
  }
});
