import { execFile } from "node:child_process";
import { once } from "node:events";
import { readFileSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { join } from "node:path";
import { promisify } from "node:util";
import { expect, test } from "./serve-fixture";

for (const api of ["openai", "responses", "anthropic"]) {
  test("SET-49: discover local models and call " + api + " without an API key", async ({ shared }) => {
    const { home, env, cwd } = shared;
    const calls: string[] = [];
    const models: string[] = [];
    const authenticated: boolean[] = [];
    const server = createServer(async (request, response) => {
      calls.push(request.method + " " + request.url);
      authenticated.push(Boolean(request.headers.authorization || request.headers["x-api-key"]));
      if (request.method === "GET") {
        response.writeHead(200, { "content-type": "application/json" });
        response.end(JSON.stringify({ data: [{ id: "apple" }] }));
        return;
      }
      let body = "";
      for await (const part of request) body += part;
      models.push(JSON.parse(body).model);
      response.writeHead(200, { "content-type": "text/event-stream" });
      const frames =
        api === "anthropic"
          ? [
              { type: "message_start", message: { id: "local", usage: { input_tokens: 1 } } },
              { type: "content_block_start", index: 0, content_block: { type: "text", text: "" } },
              { type: "content_block_delta", index: 0, delta: { type: "text_delta", text: "fruit-911" } },
              { type: "content_block_stop", index: 0 },
              { type: "message_delta", delta: { stop_reason: "end_turn" }, usage: { output_tokens: 1 } },
              { type: "message_stop" },
            ]
          : api === "responses"
            ? [
                { type: "response.output_text.delta", delta: "fruit-911" },
                { type: "response.completed", response: { id: "resp_1", status: "completed", usage: {} } },
              ]
            : [{ choices: [{ index: 0, delta: { content: "fruit-911" }, finish_reason: "stop" }] }];
      response.end(frames.map((frame) => "data: " + JSON.stringify(frame) + "\n\n").join("") + "data: [DONE]\n\n");
    });
    server.listen(0, "127.0.0.1");
    await once(server, "listening");
    try {
      const address = server.address();
      if (!address || typeof address === "string") throw new Error("Missing test port");
      const path = join(home, ".agents", "settings.json");
      const settings = JSON.parse(readFileSync(path, "utf8"));
      settings.model = settings.small_model = "orchard/apple";
      settings.custom_providers = [
        {
          name: "orchard",
          api,
          base_url: "http://127.0.0.1:" + address.port + (api === "anthropic" ? "" : "/v1"),
          api_key_env: "",
          models: [],
        },
      ];
      writeFileSync(path, JSON.stringify(settings));
      const agent = join(home, "bin", process.platform === "win32" ? "agent.exe" : "agent");
      const child = promisify(execFile)(agent, ["-p", "Fruit?"], { cwd, env, timeout: 15000 });
      child.child.stdin?.end();
      const { stdout } = await child;
      expect(stdout).toContain("fruit-911");
      expect(models).toEqual(["apple"]);
      expect(calls).toContain("GET /v1/models");
      expect(calls).toContain(
        api === "anthropic"
          ? "POST /v1/messages"
          : api === "responses"
            ? "POST /v1/responses"
            : "POST /v1/chat/completions",
      );
      expect(authenticated).not.toContain(true);
    } finally {
      server.close();
    }
  });
}
