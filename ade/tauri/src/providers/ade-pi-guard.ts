// Pi loads this extension before the first turn. Never delegate a tool decision to the model.
import { readFileSync } from "node:fs";
export default function activate(pi) {
  const file = process.env.ADE_PI_TIER_FILE;
  delete process.env.ADE_PI_TIER_FILE;
  pi.on("tool_call", async (event, ctx) => {
    const name = event.toolName;
    const source = pi.getAllTools?.().find((tool) => tool.name === name)?.sourceInfo;
    if (
      ["read", "grep", "find", "ls"].includes(name) &&
      source?.source === "builtin" &&
      ["builtin:" + name, "<builtin:" + name + ">"].includes(source.path)
    )
      return;
    const detail = typeof event.input?.command === "string" ? event.input.command : event.input?.path;
    const ok = await ctx.ui.confirm(
      "Allow Pi to run " + name + "?",
      typeof detail === "string" ? detail : "Allow this tool call once?",
    );
    if (ok !== true) return { block: true, reason: "The user declined this action." };
  });
  pi.on("before_provider_request", (event, ctx) => {
    const tier = readFileSync(file, "utf8");
    if (tier === "default") return;
    return {
      ...event.payload,
      [tier === "fast" && ctx.model?.api === "anthropic-messages" ? "speed" : "service_tier"]: tier,
    };
  });
  pi.on("session_start", (_event, ctx) => ctx.ui.setStatus("ade-guard", "ready"));
}
