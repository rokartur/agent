import { spawnSync } from "node:child_process";
import { dirname, join, resolve } from "node:path";
import { expect, invoke, newHome, seedIndex, test } from "./app";

test("AUTO-11 desktop workflow commands operate on the running app and replay buffered signals once", async ({
  launch,
}) => {
  test.skip(process.platform === "win32", "The desktop owner socket needs a Unix owner check");
  test.setTimeout(75_000);
  const home = newHome();
  const agent = resolve(process.env.ADE_AGENT_CLI ?? "../../cli/target/debug/agent");
  const env = { HOME: home, CFFIXED_USER_HOME: home, TMPDIR: join(home, "tmp"), PATH: dirname(agent) };
  const command = [process.env.ADE_APP!, "--fake-agent"];
  seedIndex(home, [{ id: "a", title: "A", cwd: home, updated: 1, command }]);
  const app = await launch(home, env);
  const cli = (...args: string[]) => {
    const result = spawnSync(process.env.ADE_APP!, ["workflow", ...args], { env, encoding: "utf8", timeout: 10_000 });
    if (result.status !== 0) throw new Error(result.stderr || String(result.error));
    return JSON.parse(result.stdout);
  };
  const show = (id: string) => cli("show", id);
  const start = (key: string) =>
    cli("start", "triage", "--input", JSON.stringify({ name: "beta" }), "--key", key).id as string;
  try {
    await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "a");
    expect(() => cli("list")).toThrow(/Labs/);
    await invoke(app.page, "automation_settings", { patch: { webhooks: true, workflows: true } });
    await invoke(app.page, "workflow_definition_save", {
      file: "triage.ts",
      text: `
      export default T3.workflow("triage",{version:1},Effect.fn(function*(payload:{name:string}){
        yield* T3.title(payload.name);
        yield* T3.tags(["sample"]);
        yield* T3.subject("issue/9");
        const release=yield* T3.step("release",{},T3.store.entry("release",Schema.Number).get);
        const decision=yield* T3.ask("proceed",{kind:"approve",title:"Continue?",choices:[{value:"yes",requireReason:true},"no"]});
        if(Option.isNone(decision))return yield* T3.stop("withdrawn");
        const reply=yield* T3.wait("report",{channel:"lane",returns:Schema.String});
        return {answer:decision.value.choice,release:release.value,report:reply.value};
      }));`,
      expected: null,
    });
    expect(() => cli("start", "../triage")).toThrow();
    expect(() => cli("start", "triage", "--command", "x")).toThrow();
    expect(cli("store", "set", "release", "7")).toEqual({ release: 7 });
    expect(cli("store", "list")).toEqual({ release: 7 });
    await invoke(app.page, "automation_task_save", {
      draft: { title: "Incoming", prompt: "Inspect", workflow: "triage.ts", command, trigger: { type: "webhook" } },
    });
    expect(cli("hooks")).toEqual([
      expect.objectContaining({ workflow: "triage.ts", path: expect.stringMatching(/^\/hooks\//) }),
    ]);
    expect(cli("signal", '"first"', "--workflow", "triage", "--channel", "lane")).toEqual({ accepted: true });
    const id = start("initial");
    expect(start("initial")).toBe(id);
    await expect.poll(() => cli("questions", "--kind", "approve")).toEqual([expect.objectContaining({ run: id })]);
    expect(cli("list", "--status", "waiting", "--tag", "sample", "--subject", "issue/9")).toEqual([
      expect.objectContaining({ id, title: "beta" }),
    ]);
    const answer = (run: string) =>
      cli("signal", '{"choice":"yes","reason":"approved"}', "--run", run, "--wait", "proceed");
    expect(() => cli("signal", '{"choice":"yes"}', "--run", id, "--wait", "proceed")).toThrow(/reason/);
    answer(id);
    await expect.poll(() => show(id).status).toBe("succeeded");
    expect(show(id).checkpoint.result).toEqual({ answer: "yes", release: 7, report: "first" });
    const second = start("second");
    await expect.poll(() => show(second).question?.id).toBe("proceed");
    answer(second);
    await expect.poll(() => show(second).checkpoint?.name).toBe("report");
    expect(show(second).status).toBe("waiting");
    cli("signal", "123", "--run", second, "--wait", "report");
    await expect.poll(() => show(second).checkpoint.invalidSignal).toMatch(/Invalid workflow data/);
    expect(show(second).checkpoint.history).not.toHaveProperty("report");
    expect(show(second).status).toBe("waiting");
    cli("signal", '"second"', "--run", second, "--wait", "report");
    await expect.poll(() => show(second).checkpoint?.result?.report).toBe("second");
    const withdrawn = start("withdraw");
    await expect.poll(() => show(withdrawn).status).toBe("waiting");
    cli("withdraw", "--run", withdrawn, "--wait", "proceed", "--reason", "abandoned");
    await expect.poll(() => show(withdrawn).status).toBe("cancelled");
    const cancelled = start("cancel");
    await expect.poll(() => show(cancelled).status).toBe("waiting");
    cli("cancel", cancelled, "--reason", "stop");
    expect(show(cancelled).reason).toBe("stop");
    expect(() => cli("resume", cancelled)).toThrow(/paused/);
    await invoke(app.page, "workflow_definition_save", {
      file: "retry.ts",
      text: `export default T3.workflow("retry",{version:1},Effect.fn(function*(){
      const key=yield* T3.step("key",{returns:Schema.Number},Effect.map(T3.store.entry("key",Schema.Number).get,x=>x.value));return key;
    }));`,
      expected: null,
    });
    const retry = cli("start", "retry").id;
    await expect.poll(() => show(retry).attempts).toBe(1);
    cli("store", "set", "key", "42");
    cli("resume", retry);
    await expect.poll(() => show(retry).checkpoint?.result).toBe(42);
    expect(cli("questions")).toEqual([]);
  } finally {
    await app.quit();
  }
});
