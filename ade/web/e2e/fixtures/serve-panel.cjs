// A local Agent plugin. Emit a real private panel and record only the selected event.
const { appendFileSync } = require("node:fs");
const { join } = require("node:path");
const { createInterface } = require("node:readline");

function send(message) {
  process.stdout.write(JSON.stringify({ jsonrpc: "2.0", ...message }) + "\n");
}

createInterface({ input: process.stdin }).on("line", (line) => {
  const { id, method, params } = JSON.parse(line);
  if (method === "input") {
    send({ id, result: { action: "continue" } });
  } else if (method === "command") {
    send({
      method: "ui.showPanel",
      params: {
        title: "Private choices",
        hint: "Select a receipt",
        rows: [{ id: "internal-row-3764", left: "Receipt seven", right: "API_KEY=ade-demo-placeholder" }],
      },
    });
    send({ id, result: { text: "Ready" } });
  } else if (params?.type === "panel_select") {
    const selected = params.id === "internal-row-3764" && params.panel === "Private choices";
    appendFileSync(join(__dirname, "selections"), selected ? "selected\n" : "unexpected\n");
  }
});
