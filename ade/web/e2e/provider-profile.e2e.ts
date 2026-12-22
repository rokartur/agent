import { existsSync, mkdirSync, readFileSync, realpathSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, newHome, readSession, seedIndex, seedSession, test } from "./app";

test.skip(process.platform === "win32", "The isolated provider executables use a POSIX launcher.");
type Call = {
  method: string;
  idle?: boolean;
  background?: boolean;
  compact?: boolean;
  home?: string;
  sqlite?: string;
  claude?: string;
  route?: string;
  threshold?: string;
  resume?: string;
  args: string[];
};
function fixture(id: "codex" | "claudeAgent", existing = true, idleCompaction = "") {
  const home = newHome(),
    bin = join(home, "bin"),
    program = join(home, "driver.cjs"),
    log = join(home, "methods.jsonl");
  const codex = id === "codex",
    name = codex ? "Codex" : "Claude Code",
    command = codex ? ["codex", "app-server"] : ["claude-agent-acp"];
  mkdirSync(bin);
  const binaryPath = join(bin, "fixture-driver");
  writeFileSync(binaryPath, `#!/bin/sh\nexec "${process.execPath}" "${program}" "${log}" "$@"\n`, { mode: 0o755 });
  writeFileSync(log, "");
  writeFileSync(
    program,
    String.raw`
const send=message=>process.stdout.write(JSON.stringify({jsonrpc:"2.0",...message})+"\n");
const threadId="history",sessionId="history";
if(process.argv.includes("--version")){console.log("fixture 0.165.0");process.exit(0);}
require("node:readline").createInterface({input:process.stdin}).on("line",line=>{
 const {id,method,params}=JSON.parse(line);
 if(id===undefined)return;
 const env=process.env;
 require("node:fs").appendFileSync(process.argv[2],JSON.stringify({method,background:params?._meta?.claudeCode?.options?.settings?.precomputeCompactionEnabled,idle:params?._meta?.claudeCode?.options?.settings?.idleCompaction,compact:params?.prompt?.[0]?.text==="/compact",home:env.CODEX_HOME,sqlite:env.CODEX_SQLITE_HOME,claude:env.CLAUDE_CONFIG_DIR,route:env.ANTHROPIC_BASE_URL,threshold:env.CLAUDE_CODE_AUTO_COMPACT_WINDOW,resume:params?.threadId??params?.sessionId,args:process.argv.slice(3)})+"\n");
 if(method==="initialize")return send({id,result:{userAgent:"ade/0.165.0",protocolVersion:1,agentCapabilities:{sessionCapabilities:{resume:{}}}}});
 // AGT-36: unknown reply and nested fields from a newer app-server must not break a turn.
 if(method==="thread/start"||method==="thread/resume")return send({id,result:{thread:{id:threadId,newFlag:true},model:"fixture",futureExtension:{data:[42]}}});
 if(method==="model/list")return send({id,result:{data:[],nextCursor:null}});
 if(method==="turn/start"){
  const item={id:"t1",status:"completed"};
  send({id,result:{turn:item,unknownMetadata:"future"}});
  send({method:"item/agentMessage/delta",params:{threadId,turnId:item.id,delta:"Reply from fixture"}});
  return send({method:"turn/completed",params:{threadId,turn:item}});
 }
 if(method==="session/new"||method==="session/resume")return send({id,result:{sessionId}});
 if(method==="session/prompt"){
  send({method:"session/update",params:{sessionId,update:{sessionUpdate:"agent_message_chunk",content:{type:"text",text:"Reply from fixture"}}}});
  return send({id,result:{stopReason:"end_turn"}});
 }
 send({id,result:{}});
});`,
  );
  const shared = join(home, "shared"),
    red = join(home, "red"),
    green = join(home, "green"),
    blue = join(home, "blue");
  for (const folder of [shared, red, green, blue]) mkdirSync(folder);
  seedIndex(home, [
    ...(!codex ? [{ id: "local", title: "Router", cwd: home, command, updated: 0, account: "blue" }] : []),
    {
      id: "sample",
      title: "Profile",
      cwd: home,
      command,
      updated: 1,
      ...(existing ? { account: "red", agent_session: "history" } : {}),
    },
  ]);
  if (existing)
    seedSession(home, "sample", [{ seq: 0, at: 1, event: { type: "user", text: "Earlier message", attachments: [] } }]);
  const first = {
    binaryPath,
    homePath: shared,
    ...(codex ? { shadowHomePath: red } : { preset: "openrouter", autoCompactWindow: 100000, idleCompaction }),
  };
  writeFileSync(
    join(home, ".agents", "app", "settings.json"),
    JSON.stringify({
      promptSuggestionsEnabled: false,
      backgroundCompactionEnabled: idleCompaction !== "",
      ...(existing
        ? {
            agents: { [name]: { accounts: ["red", "green", "blue"] } },
            providers: { profiles: { [id]: { "account:red": first } } },
          }
        : {}),
    }),
  );
  return {
    home,
    env: { PATH: bin + ":/usr/bin:/bin:/usr/sbin:/sbin" },
    binaryPath,
    shared,
    red,
    green,
    blue,
    first,
    calls: () =>
      readFileSync(log, "utf8")
        .trim()
        .split("\n")
        .filter(Boolean)
        .map((line) => JSON.parse(line) as Call),
  };
}

test("AGT-02: repair a missing Codex executable and launch with literal arguments", async ({ launch }) => {
  const f = fixture("codex", false);
  const app = await launch(f.home, f.env);
  const { page } = app;
  try {
    await page.keyboard.press("ControlOrMeta+Comma");
    await page
      .getByRole("navigation", { name: "Settings pages" })
      .getByRole("button", { name: "Providers", exact: true })
      .click();
    await page.locator('[data-provider="codex"]').click();
    const binary = page.getByLabel("Binary path", { exact: true });
    const save = page.getByRole("button", { name: "Save profile" });
    await binary.fill(join(f.home, "missing"));
    await save.click();
    await expect(page.getByText(/The configured binary is missing/)).toBeVisible();
    await binary.fill(f.binaryPath);
    await page.getByLabel("CODEX_HOME path", { exact: true }).fill(f.shared);
    await page.getByLabel("Launch arguments", { exact: true }).fill("--profile\nOrchard one");
    await save.click();
    await expect(page.getByText("Saved. New launches use this profile.")).toBeVisible();
    await invoke(page, "send_prompt", { id: "sample", text: "Check settings", attachments: [] });
    await expect
      .poll(() => f.calls().find((row) => row.method === "turn/start"))
      .toMatchObject({ home: f.shared, args: ["app-server", "--profile", "Orchard one"] });
  } finally {
    await app.quit();
  }
});
for (const id of ["codex", "claudeAgent"] as const) {
  const codex = id === "codex";
  test(
    (codex ? "AGT-03" : "AGT-07") + ": switch accounts without losing the saved conversation",
    async ({ launch }) => {
      const f = fixture(id);
      const app = await launch(f.home, f.env);
      const { page } = app;
      const save = (account: string, value: object) => invoke(page, "provider_save_profile", { id, account, value });
      const select = (account: string) => invoke(page, "session_switch_account", { id: "sample", account });
      try {
        await save("red", f.first);
        if (codex) {
          await save("green", { ...f.first, shadowHomePath: f.green });
          expect(realpathSync(join(f.red, "sessions"))).toBe(realpathSync(join(f.green, "sessions")));
          writeFileSync(join(f.red, "identity-fixture"), "red");
          expect(existsSync(join(f.green, "identity-fixture"))).toBe(false);
          mkdirSync(join(f.blue, "sessions"));
          await expect(save("blue", { ...f.first, shadowHomePath: f.blue })).rejects.toThrow(/Nothing was replaced/);
        } else {
          await save("blue", { ...f.first, homePath: f.blue, preset: "local" });
          await expect(select("blue")).rejects.toThrow(/CLAUDE_CONFIG_DIR/);
          await expect(save("red", { ...f.first, homePath: f.blue })).rejects.toThrow(/saved sessions/);
          for (const autoCompactWindow of [99999, 1000001])
            await expect(save("green", { ...f.first, autoCompactWindow })).rejects.toThrow(/100,000/);
          await save("green", { ...f.first, autoCompactWindow: 1000000 });
        }
        await select("green");
        await invoke(page, "send_prompt", { id: "sample", text: "Continue the saved history.", attachments: [] });
        await expect
          .poll(() => f.calls().some((row) => row.method === (codex ? "turn/start" : "session/prompt")))
          .toBe(true);
        expect(f.calls().find((row) => row.method === (codex ? "thread/resume" : "session/resume"))).toMatchObject({
          resume: "history",
          ...(codex
            ? { home: f.green, sqlite: f.shared }
            : { claude: f.shared, route: "https://openrouter.ai/api", threshold: "1000000" }),
        });
        expect(f.calls().some((row) => row.method === (codex ? "thread/start" : "session/new"))).toBe(false);
        const records = readSession(f.home, "sample");
        expect(records[0]).toMatchObject({ event: { type: "user", text: "Earlier message" } });
        expect(records).not.toContainEqual(
          expect.objectContaining({ event: expect.objectContaining({ type: "handoff" }) }),
        );
        if (!codex) {
          await invoke(page, "send_prompt", { id: "local", text: "New local thread.", attachments: [] });
          await expect
            .poll(() => f.calls().find((row) => row.method === "session/new" && row.claude === f.blue))
            .toMatchObject({ route: "http://127.0.0.1:3456", threshold: "100000" });
        }
      } finally {
        await app.quit();
      }
    },
  );
}

for (const choice of ["Keep", "Compact", "beforeCacheExpires", "off"] as const) {
  test("AGT-08: idle Claude conversation · " + choice, async ({ launch }) => {
    const onReturn = choice === "Keep" || choice === "Compact";
    const f = fixture("claudeAgent", true, onReturn ? "onReturn" : choice);
    seedSession(
      f.home,
      "sample",
      [
        { type: "commands", commands: [{ name: "compact", description: "Compact context" }] },
        { type: "user", text: "Earlier message", attachments: [] },
        { type: "agent_text", text: "Earlier answer" },
        { type: "usage", used: 220000, size: 1000000 },
        { type: "turn_end", stop_reason: "end_turn" },
      ].map((event, seq) => ({ seq, at: Date.now() - 4000000 + seq, event })),
    );
    const app = await launch(f.home, f.env);
    const { page } = app;
    try {
      const group = page.getByRole("group", { name: "Compact idle thread" });
      await expect(page.getByTestId("chat")).toContainText("Earlier answer");
      if (onReturn) {
        await group.getByRole("button", { name: choice, exact: true }).click();
        await expect(group).toHaveCount(0);
      } else {
        await expect(group).toHaveCount(0);
      }
      if (choice !== "Compact") {
        expect(f.calls().filter((row) => row.method === "session/prompt")).toHaveLength(0);
        await invoke(page, "send_prompt", {
          id: "sample",
          text: "Continue without a manual compact.",
          attachments: [],
        });
      }
      await expect
        .poll(() =>
          f
            .calls()
            .filter((row) => row.method === "session/prompt")
            .map((row) => row.compact),
        )
        .toEqual([choice === "Compact"]);
      expect(f.calls().find((row) => row.method === "session/resume")).toMatchObject({
        idle: choice === "beforeCacheExpires",
        background: choice !== "off",
      });
    } finally {
      await app.quit();
    }
  });
}

test("AGT-08: Labs persists consent but Claude settings can veto summary precomputation", async ({ launch }) => {
  const f = fixture("claudeAgent");
  const a = await launch(f.home, f.env);
  try {
    await a.page.keyboard.press("ControlOrMeta+Comma");
    await a.page
      .getByRole("navigation", { name: "Settings pages" })
      .getByRole("button", { name: "Labs", exact: true })
      .click();
    await a.page.getByRole("button", { name: "I understand", exact: true }).click();
    const flag = a.page.getByRole("switch", { name: "Background compaction", exact: true });
    await expect(flag).not.toBeChecked();
    await flag.click();
    await expect(flag).toBeChecked();
    await expect
      .poll(() => invoke(a.page, "provider_background_compaction", { enabled: null }))
      .toMatchObject({ enabled: true });
  } finally {
    await a.quit();
  }
  writeFileSync(join(f.shared, "settings.json"), JSON.stringify({ precomputeCompactionEnabled: false }));
  const next = await launch(f.home, f.env);
  try {
    await expect
      .poll(() => invoke(next.page, "provider_background_compaction", { enabled: null }))
      .toMatchObject({ enabled: true });
    await invoke(next.page, "send_prompt", {
      id: "sample",
      text: "Continue without a precomputed summary.",
      attachments: [],
    });
    await expect
      .poll(
        () =>
          f
            .calls()
            .filter((c) => c.method === "session/resume")
            .at(-1)?.background,
      )
      .toBe(false);
  } finally {
    await next.quit();
  }
});
