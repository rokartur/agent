import { createServer } from "node:http";
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, newHome, seedIndex, test } from "./app";

test("USE-08: isolated CLIProxyAPI hub, management notices and confirmed Codex reset", async ({ launch }) => {
  const home = newHome(),
    root = join(home, ".agents", "app");
  seedIndex(home, [{ id: "sample", title: "Welcome", cwd: home, command: ["missing-cli"], updated: 5 }]);
  writeFileSync(
    join(root, "usage-access.json"),
    JSON.stringify({ version: 1, agents: { codex: { access: "denied", at: 1 }, claude: { access: "denied", at: 1 } } }),
  );
  let used = 0,
    cleared = 0,
    invalid = false;
  const server = createServer(async (req, res) => {
    const reply = (value: unknown, status = 200) => {
      res.writeHead(status, { "content-type": "application/json" });
      res.end(JSON.stringify(value));
    };
    if (req.headers.authorization !== "Bearer fixture-right") return reply({ error: "sensitive diagnostic" }, 401);
    const api = "/hub/v0/management/";
    if (req.url === api + "auth-files" && req.method === "GET")
      return reply({
        files: [
          { id: "unused", provider: "codex", auth_index: "A", id_token: { chatgpt_account_id: "workspace" } },
          { id: "extra", provider: "claude", auth_index: "B" },
          { id: "another", provider: "xai", auth_index: "C" },
          { id: "disabled", provider: "codex", auth_index: "D", disabled: true },
        ],
      });
    let text = "";
    for await (const part of req) text += part;
    const data = JSON.parse(text || "{}");
    if (req.url === api + "reset-quota" && req.method === "POST" && data.auth_index === "A") {
      cleared++;
      return reply({});
    }
    const send = (value: unknown) => reply({ status_code: 200, body: JSON.stringify(value) });
    if (req.url === api + "api-call" && req.method === "POST" && data.header?.Authorization === "Bearer $TOKEN$") {
      if (data.auth_index === "A" && data.header["Chatgpt-Account-Id"] === "workspace") {
        const base = "https://chatgpt.com/backend-api/wham/";
        if (data.method === "GET" && data.url === base + "usage")
          return send({
            plan_type: "Team",
            rate_limit: { primary_window: { used_percent: used ? 0 : 42, limit_window_seconds: 18000 } },
          });
        if (data.method === "GET" && data.url === base + "rate-limit-reset-credits") {
          const credit = {
            id: "credit",
            status: "available",
            reset_type: "codex_rate_limits",
            expires_at: "2099-01-01T00:00:00.000Z",
          };
          return send({
            credits: used
              ? []
              : [
                  credit,
                  { ...credit, id: "expired", expires_at: "2020-01-01T00:00:00Z" },
                  { ...credit, id: "spent", status: "redeemed" },
                ],
          });
        }
        if (data.method === "POST" && data.url === base + "rate-limit-reset-credits/consume") {
          const body = JSON.parse(data.data);
          if (body.redeem_request_id === "32841ada-7baf-55b8-9cf8-00c30ab64f8d" && body.credit_id === "credit") {
            used++;
            return send({ code: "reset" });
          }
        }
      }
      if (data.auth_index === "B" && data.url === "https://api.anthropic.com/api/oauth/usage")
        return send({ five_hour: { utilization: 67, resets_at: null } });
      if (data.auth_index === "C" && data.url === "https://cli-chat-proxy.grok.com/v1/billing?format=credits")
        return send({ config: { creditUsagePercent: 12 } });
    }
    invalid = true;
    reply({}, 400);
  });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  try {
    const address = server.address();
    if (!address || typeof address === "string") throw new Error("Missing address");
    const url = "http://127.0.0.1:" + address.port + "/hub/";
    const app = await launch(home, { PATH: "/usr/bin:/bin", SHELL: "/bin/sh" }, { inheritEnv: false }),
      { page } = app;
    try {
      const api = (action: string, data = {}) => invoke(page, "usage_hub", { request: { action, url, ...data } });
      await page.keyboard.press("ControlOrMeta+Comma");
      await page
        .getByRole("navigation", { name: "Settings pages" })
        .getByRole("button", { name: "Providers", exact: true })
        .click();
      await page.getByRole("button", { name: "Add hub", exact: true }).click();
      await page.getByLabel("Hub URL", { exact: true }).fill(url + "management.html");
      await page.getByLabel("Management key", { exact: true }).fill("fixture-wrong");
      await page.getByRole("button", { name: "Save hub", exact: true }).click();
      await expect(page.getByText(url, { exact: true })).toBeVisible();
      const denied = (await api("read")) as { notices: string[] };
      expect(denied.notices[0]).toMatch(/management key/);
      expect(JSON.stringify(denied)).not.toContain("sensitive diagnostic");
      await page.getByRole("button", { name: "Update key", exact: true }).click();
      await page.getByLabel("Management key", { exact: true }).fill("fixture-right");
      await page.getByRole("button", { name: "Save hub", exact: true }).click();
      await expect(page.getByLabel("Management key", { exact: true })).toHaveCount(0);
      expect(readFileSync(join(root, "usage-hubs.json"), "utf8")).not.toContain("fixture-");
      const report = (await api("read")) as { accounts: Array<{ id: string; reset?: { id: string } }> };
      expect(report.accounts).toHaveLength(3);
      expect(JSON.stringify(report)).not.toContain("fixture-right");
      const args = { account: report.accounts[0]!.id, credit: report.accounts[0]!.reset!.id };
      await expect(api("reset", args)).rejects.toThrow(/Confirm/);
      await expect(api("reset", { ...args, credit: "other", confirmed: true })).rejects.toThrow(/changed/);
      await page.keyboard.press("Escape");
      await page.getByRole("button", { name: "Usage", exact: true }).click();
      const usage = page.getByRole("region", { name: "Usage", exact: true });
      await usage
        .getByRole("group", { name: "Show", exact: true })
        .getByRole("button", { name: "Limits", exact: true })
        .click();
      const hub = usage.getByRole("region", { name: "CLIProxyAPI " + url });
      await expect(hub.getByText(/^Claude/)).toBeVisible();
      await expect(hub.getByText(/^Grok/)).toBeVisible();
      await hub.getByText(/^Codex .*Team/).click();
      await expect(hub).toContainText(/58% remaining|42% used/);
      await expect(hub).toContainText("Reset credits · 1");
      const reset = hub.getByRole("button", { name: "Use reset", exact: true });
      await reset.click();
      await hub.getByRole("button", { name: "Cancel", exact: true }).click();
      expect(used).toBe(0);
      await reset.click();
      await hub.getByRole("button", { name: "Confirm reset", exact: true }).click();
      await expect(hub).toContainText("Limits reset.");
      await expect(reset).toHaveCount(0);
      expect([used, cleared, invalid]).toEqual([1, 1, false]);
      await expect(api("reset", { ...args, confirmed: true })).rejects.toThrow(/changed/);
      await api("remove");
      expect(await api("list")).toEqual([]);
    } finally {
      await app.quit();
    }
  } finally {
    server.closeAllConnections();
    server.close();
  }
});
