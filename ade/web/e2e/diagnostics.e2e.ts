// Diagnostics end to end (OPS-08 to OPS-13): the `trace`, `feedback` and `triage` words in a terminal, and in the
// window Settings → Diagnostics, the detail page, the OpenTelemetry export and triage. Every test has a home of its
// own, the only receiver is one this file starts on the loopback address, and the only "secret" is a made-up key.
// Nothing here reads the real ~/.agents or sends anything off the machine.
import { QUIET } from "./diagnostics-env";
import { spawnSync } from "node:child_process";
import { appendFileSync, existsSync, mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { createServer, type IncomingHttpHeaders } from "node:http";
import type { AddressInfo } from "node:net";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { expect, invoke, newHome, seedIndex, test } from "./app";

/** A key that opens nothing, in the shape of a real one. */
const FAKE_KEY = "sk-fake-0123456789abcdefghijklmnopqrstuv";
/** The app's own stand-in for an agent: it answers the protocol on this machine and calls no provider. */
const fakeAgent = () => [process.env.ADE_APP!, "--fake-agent"];

const storeOf = (home: string) => join(home, ".agents", "app");
const settingsOf = (home: string): Record<string, unknown> => {
  const file = join(storeOf(home), "settings.json");
  return existsSync(file) ? (JSON.parse(readFileSync(file, "utf8")) as Record<string, unknown>) : {};
};
/** The permission bits of a file or folder. */
const mode = (path: string) => statSync(path).mode & 0o777;

/** The app run with words, as a terminal runs it: its exit code and what it printed. */
function agent(home: string, args: string[], env: Record<string, string> = {}) {
  const run = spawnSync(process.env.ADE_APP!, args, {
    env: { ...process.env, ...QUIET, HOME: home, USERPROFILE: home, CFFIXED_USER_HOME: home, ...env },
    encoding: "utf8",
    timeout: 60_000,
  });
  return { code: run.status, out: run.stdout, err: run.stderr };
}

interface Received {
  method: string;
  path: string;
  headers: IncomingHttpHeaders;
  body: string;
}

/** An OTLP receiver on the loopback address that keeps what it is sent. `status` picks the answer by path. */
async function receiver(status: (path: string) => number = () => 200) {
  const received: Received[] = [];
  const server = createServer((request, response) => {
    const chunks: Buffer[] = [];
    request.on("data", (chunk: Buffer) => chunks.push(chunk));
    request.on("end", () => {
      const path = request.url ?? "";
      received.push({
        method: request.method ?? "",
        path,
        headers: request.headers,
        body: Buffer.concat(chunks).toString("utf8"),
      });
      response.writeHead(status(path), { "content-type": "application/json" });
      response.end("{}");
    });
  });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  const { port } = server.address() as AddressInfo;
  return {
    origin: `http://127.0.0.1:${port}`,
    received,
    close: () => new Promise<void>((resolve) => server.close(() => resolve())),
  };
}

/** A port on the loopback address that nothing listens on. */
async function closedPort() {
  const probe = await receiver();
  await probe.close();
  return probe.origin;
}

async function openDiagnostics(page: Page) {
  await page.keyboard.press("ControlOrMeta+Comma");
  const settings = page.getByRole("region", { name: "Settings" });
  await settings
    .getByRole("navigation", { name: "Settings pages" })
    .getByRole("button", { name: "Diagnostics", exact: true })
    .click();
  return settings;
}

async function openDetails(page: Page) {
  const settings = await openDiagnostics(page);
  await settings.locator("#view-diagnostics").getByRole("button", { name: "View diagnostics" }).click();
  await expect(settings.getByRole("heading", { name: "Resource monitor" })).toBeVisible();
  return settings;
}

test("the trace, feedback and triage words answer in a terminal and open no window", () => {
  const home = newHome();
  // Answers go to standard output and refusals to standard error. The system's loader may write lines of its own to
  // standard error before the app runs, so that stream is read for the app's words, not compared whole.
  const trace = agent(home, ["trace", "summary"]);
  expect(trace.code, trace.err).toBe(0);
  expect(trace.out).toBe(
    `No spans found in ${join(storeOf(home), "traces", "ade.trace.ndjson")} or its rotated files.\n`,
  );
  const reports = agent(home, ["feedback", "list", "--json"]);
  expect(reports.code, reports.err).toBe(0);
  expect(reports.out).toBe("[]\n");

  // An opt-out wins over the mode: nothing is listed and the reports are not opened.
  const silenced = agent(home, ["feedback", "list"], { DO_NOT_TRACK: "1", AGENT_TELEMETRY_ENABLED: "true" });
  expect(silenced.code).toBe(1);
  expect(silenced.out).toBe("");
  expect(silenced.err).toContain("Agent feedback is off on this machine: DO_NOT_TRACK is set.\n");
  for (const [variable, value] of [
    ["CI", "true"],
    ["AGENT_TELEMETRY_ENABLED", "false"],
    ["T3CODE_TELEMETRY_ENABLED", "false"],
  ] as const) {
    const off = agent(home, ["feedback", "list"], { [variable]: value });
    expect(off.code).toBe(1);
    expect(off.err).toContain("Agent feedback is off on this machine: " + variable);
  }
  const migrated = agent(home, ["feedback", "list"], { T3CODE_TELEMETRY_ENABLED: "0", AGENT_TELEMETRY_ENABLED: "1" });
  expect(migrated.code).toBe(1);
  expect(migrated.err).toContain("T3CODE_TELEMETRY_ENABLED is false");

  const wrong = agent(home, ["trace", "summary", "--limit", "0"]);
  expect(wrong.code).toBe(2);
  expect(wrong.out).toBe("");
  expect(wrong.err).toContain("`--limit` takes a whole number above zero, not `0`.\n\nUsage: Agent trace summary ");
  const help = agent(home, ["triage", "--help"]);
  expect(help.code, help.err).toBe(0);
  expect(help.out).toContain("Usage: Agent triage [--agent agent|claude|codex|antigravity] [--model <id>]");
  // Help and a refused command write nothing: no triage folder, no report file.
  expect(existsSync(join(storeOf(home), "triage"))).toBe(false);
  expect(existsSync(join(storeOf(home), "feedback"))).toBe(false);
});

test("Settings → Diagnostics says what agents may report, and an opt-out switches it off", async ({ launch }) => {
  const home = newHome();
  const app = await launch(home, QUIET);
  const settings = await openDiagnostics(app.page);

  const feedback = settings.locator("#agent-feedback");
  await expect(feedback).toContainText("Agent feedback");
  await expect(feedback).toContainText(
    "When you ask, agents show you a short report about Agent and save it on this machine if you approve.",
  );
  await expect(feedback).toContainText(`Saved reports: ${join(storeOf(home), "feedback", "reports.json")}`);
  await feedback.getByRole("combobox", { name: "Agent feedback" }).click();
  await app.page.getByRole("option", { name: "Automatic" }).click();
  await expect(feedback).toContainText("Reports stay on this machine.");
  await expect
    .poll(() => settingsOf(home).agent_feedback, { message: "the mode is saved in settings.json" })
    .toBe("auto");
  // Choosing a mode files nothing.
  expect(existsSync(join(storeOf(home), "feedback", "reports.json"))).toBe(false);

  const install = settings.locator("#install");
  await expect(install).toContainText(join(storeOf(home), "traces", "ade.trace.ndjson"));
  await expect(install).toContainText("trace summary");
  await expect(install).toContainText("feedback list");
  const log = settings.locator("#recent-log").getByLabel("Last lines of the log");
  await expect(log).toBeVisible();
  appendFileSync(join(storeOf(home), "ade.log"), `\nOrchard key: ${FAKE_KEY}\nOrchard complete.\n`);
  await expect(log).toContainText("Orchard complete.", { timeout: 10000 });
  await expect(log).toContainText("Orchard key:");
  await expect(log).not.toContainText(FAKE_KEY);
  expect(await app.quit()).toBe(0);

  const silenced = await launch(home, { ...QUIET, DO_NOT_TRACK: "1" });
  const again = await openDiagnostics(silenced.page);
  await expect(again.locator("#agent-feedback")).toContainText("Off on this machine: DO_NOT_TRACK is set.");
  expect(await invoke(silenced.page, "feedback_settings")).toMatchObject({ mode: "auto", effective_mode: "off" });
});

test("View diagnostics shows the app's own processes, in T3 Code's order of sections", async ({ launch }) => {
  const home = newHome();
  const app = await launch(home, QUIET);
  const settings = await openDetails(app.page);

  await expect(settings.getByText("Monitor healthy")).toBeVisible();
  await expect
    .poll(() => settings.getByRole("heading", { level: 2 }).allTextContents(), { message: "every section is drawn" })
    .toEqual([
      "Resource monitor",
      "Host & collection",
      "Resource timeline",
      "Live process tree",
      "Instrumented application I/O",
      "Live Processes",
      "Resource History",
      "Trace Diagnostics",
      "Latest Failures",
      "Most Common Failures",
      "Slowest Spans",
      "Span Logs",
      "Top Span Names",
      "OpenTelemetry export",
    ]);

  // A fresh install may have written no span yet: reading its trace file is not an error either way.
  const traces = settings.locator("section", { has: app.page.getByRole("heading", { name: "Trace Diagnostics" }) });
  await expect(traces.getByRole("alert")).toHaveCount(0);

  const sampled = (await invoke(app.page, "diagnostics_resources")) as {
    app_pid: number;
    processes: { pid: number; depth: number; category: string; command: string; signalable: boolean }[];
  };
  // The app comes first. Neither it nor a helper of its window is offered a signal.
  expect(sampled.processes[0]).toMatchObject({ pid: sampled.app_pid, depth: 0, category: "app", signalable: false });
  expect(sampled.processes.filter((process) => process.category === "webview" && process.signalable)).toEqual([]);
  // The `ps` that read the list ran as a child of the app. It is not shown as one of the app's processes.
  expect(sampled.processes.filter((process) => process.command.includes("-o pid= -o ppid="))).toEqual([]);
  const tree = settings.locator("section", { has: app.page.getByRole("heading", { name: "Live process tree" }) });
  const own = tree
    .getByRole("row")
    .filter({ has: app.page.getByRole("cell", { name: String(sampled.app_pid), exact: true }) });
  await expect(own).toHaveCount(1);
  await expect(own.getByRole("button", { name: /^Send SIG/ })).toHaveCount(0);
  // The app refuses a signal to itself whatever the page asks for.
  await expect(
    invoke(app.page, "diagnostics_signal", { pid: sampled.app_pid, startTimeMs: 0, signal: "SIGKILL" }),
  ).rejects.toThrow(/Refusing to signal the Agent app's own process\./);

  await settings.getByRole("button", { name: "Back to Diagnostics" }).click();
  await expect(settings.locator("#view-diagnostics")).toBeVisible();
});

test("the export form tests an address with one empty export, saves it for the next start, and then exports no secret", async ({
  launch,
}) => {
  const home = newHome();
  const otlp = await receiver((path) => (path.startsWith("/v1/logs") ? 401 : 200));
  const nowhere = await closedPort();
  try {
    const app = await launch(home, {
      ...QUIET,
      FAKE_PROVIDER_KEY: FAKE_KEY,
      OTEL_EXPORTER_OTLP_HEADERS: "authorization=Bearer%20test-only",
    });
    const settings = await openDetails(app.page);
    const form = settings.locator("#telemetry-export");
    const row = (signal: string) => form.locator(`[data-signal="${signal}"]`);
    const field = (signal: string, label: string) => row(signal).getByRole("textbox", { name: label });
    await expect(form).toContainText("Restart Agent to apply.");
    // Nothing is set, so nothing was contacted when the form opened.
    await expect(row("traces").getByRole("status")).toHaveText("Off");
    expect(otlp.received).toEqual([]);

    // Test posts one empty export to the address shown, with no credentials.
    const traces = `${otlp.origin}/v1/traces?token=${FAKE_KEY}`;
    await field("traces", "Traces endpoint").fill(traces);
    await row("traces").getByRole("button", { name: "Test traces endpoint" }).click();
    await expect(row("traces").getByRole("status")).toHaveText(/^Connected · \d+ ms$/);
    expect(otlp.received).toHaveLength(1);
    expect(otlp.received[0]).toMatchObject({
      method: "POST",
      path: `/v1/traces?token=${FAKE_KEY}`,
      body: '{"resourceSpans":[]}',
    });
    expect(otlp.received[0]?.headers["content-type"]).toBe("application/json");
    expect(otlp.received[0]?.headers.authorization).toBeUndefined();

    await field("logs", "Logs endpoint").fill(`${otlp.origin}/v1/logs`);
    await row("logs").getByRole("button", { name: "Test logs endpoint" }).click();
    await expect(row("logs").getByRole("status")).toHaveText("Rejected · HTTP 401");
    await field("metrics", "Metrics endpoint").fill(`${nowhere}/v1/metrics`);
    await row("metrics").getByRole("button", { name: "Test metrics endpoint" }).click();
    await expect(row("metrics").getByRole("status")).toHaveText("Unreachable");

    // An address with a user name or password is refused whole: a saved address is plain text.
    await field("metrics", "Metrics endpoint").fill("http://fake-user:fake-pass@127.0.0.1:4318/v1/metrics");
    await form.getByRole("button", { name: "Save" }).click();
    await expect(form.getByRole("alert")).toContainText(
      "The metrics address was not saved: The address carries a user name or password.",
    );
    expect(settingsOf(home).observability).toBeUndefined();

    await field("metrics", "Metrics endpoint").fill("");
    await field("logs", "Logs endpoint").fill("");
    await form.getByRole("button", { name: "Save" }).click();
    await expect(form.getByText("Saved. Restart Agent to apply.")).toBeVisible();
    expect(settingsOf(home).observability).toEqual({ otlp_traces_url: traces });
    // The running app keeps what it started with until it starts again, and says so.
    await expect(row("traces")).toContainText("Running: Disabled");
    const sent = otlp.received.length;
    expect(await app.quit()).toBe(0);
    expect(otlp.received).toHaveLength(sent);

    const restarted = await launch(home, {
      ...QUIET,
      FAKE_PROVIDER_KEY: FAKE_KEY,
      OTEL_EXPORTER_OTLP_HEADERS: "authorization=Bearer%20test-only",
    });
    const state = (await invoke(restarted.page, "otlp_state")) as { signals: Record<string, unknown>[] };
    expect(state.signals[0]).toMatchObject({ signal: "traces", source: "settings", restart_needed: false });
    // The page gets the address without the value of its query.
    expect(JSON.stringify(state.signals[0]?.running)).not.toContain(FAKE_KEY);
    const page = await openDetails(restarted.page);
    const running = page.locator('#telemetry-export [data-signal="traces"]');
    // The saved address is tested when the form opens; that test is itself a span the exporter then sends.
    await expect(running.getByRole("status")).toHaveText(/^Connected · \d+ ms$/);
    const exported = () =>
      otlp.received
        .filter((request) => request.path.startsWith("/v1/traces") && request.body !== '{"resourceSpans":[]}')
        .map((request) => JSON.parse(request.body) as { resourceSpans: Record<string, unknown>[] });
    await expect
      .poll(() => exported().length, { timeout: 30_000, message: "the exporter posts its spans" })
      .toBeGreaterThan(0);
    const batch = JSON.stringify(exported());
    expect(batch).toContain('"service.name"');
    expect(batch).toContain('"otlp.check"');
    // What an export says about its sender: the app, its version, the system, and an id made for this run. Nothing
    // there names the machine or its user, and every export of the run carries the same id.
    const senders = exported().flatMap((body) =>
      body.resourceSpans.map(
        (entry) => (entry.resource as { attributes: { key: string; value: { stringValue: string } }[] }).attributes,
      ),
    );
    expect([...new Set(senders.map((attributes) => attributes.map((attribute) => attribute.key).join(" ")))]).toEqual([
      "service.name service.version os.type host.arch service.instance.id",
    ]);
    expect([...new Set(senders.map((attributes) => attributes[4]?.value.stringValue))]).toEqual([
      expect.stringMatching(/^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/),
    ]);
    // Neither the key in the address nor the one in the environment is in what was exported or kept.
    for (const request of otlp.received) {
      expect(request.body).not.toContain(FAKE_KEY);
      expect(request.headers.authorization).toBeUndefined();
    }
    const summary = agent(home, ["trace", "summary", "--since", "30m", "--limit", "1"]);
    expect(summary.code, summary.err).toBe(0);
    expect(summary.out).toContain("spans ended from");
    expect(summary.out).toMatch(/NAME\s+COUNT\s+\/MIN/);
    const traceFile = join(storeOf(home), "traces", "ade.trace.ndjson");
    expect(readFileSync(traceFile, "utf8")).not.toContain(FAKE_KEY);
    expect(mode(traceFile)).toBe(0o600);
    const log = join(storeOf(home), "ade.log");
    if (existsSync(log)) expect(readFileSync(log, "utf8")).not.toContain(FAKE_KEY);
    // Only the address the user typed was contacted: every request came to this receiver's two paths.
    expect([...new Set(otlp.received.map((request) => request.path.split("?")[0]))].sort()).toEqual([
      "/v1/logs",
      "/v1/traces",
    ]);
  } finally {
    await otlp.close();
  }
});

test("triage from Settings opens a session on the playbook and keeps the environment's secrets out of its files", async ({
  launch,
}) => {
  const home = newHome();
  // The chat in front runs the stand-in agent, and a triage session runs the agent of the chat it was started from.
  seedIndex(home, [{ id: "a", title: "A", cwd: home, updated: 1, command: fakeAgent() }]);
  const app = await launch(home, { ...QUIET, FAKE_PROVIDER_KEY: FAKE_KEY });
  const settings = await openDiagnostics(app.page);
  await settings.locator("#triage").getByRole("button", { name: "Triage", exact: true }).click();

  // The page steps aside and the session shows, its composer already naming the playbook. Nothing was sent.
  await expect(settings).toHaveCount(0);
  const folders = () => (existsSync(join(storeOf(home), "triage")) ? readdirSync(join(storeOf(home), "triage")) : []);
  await expect.poll(() => folders().filter((name) => name !== "source").length).toBe(1);
  const dir = join(
    storeOf(home),
    "triage",
    folders().find((name) => name !== "source")!,
  );
  const playbook = join(dir, "triage-playbook.md");
  const composer = app.page.getByTestId("chat").getByRole("textbox", { name: "Message", exact: true });
  await expect(composer).toHaveValue(`Read the file "${playbook}" and follow it. `);
  await expect(app.page.getByRole("heading", { name: "What went wrong?" })).toBeVisible();
  const sessions = (await invoke(app.page, "sessions")) as { id: string; command: string[] }[];
  expect(sessions.filter((session) => session.id !== "a")).toMatchObject([{ command: fakeAgent() }]);

  // The command under the heading is this app's whole path and a word, far longer than the line beside an open
  // panel. The machine's name keeps its width, the path is cut short, the word stays, and nothing leaves the line.
  const hero = app.page.locator("[data-triage-hero]");
  await expect(hero.locator("[data-machine]")).toBeVisible();
  await expect(hero.locator("[data-machine]")).toContainText("This machine");
  await expect(hero.locator("[data-word]")).toBeVisible();
  await expect(hero.locator("[data-word]")).toHaveText("triage");
  await expect(hero.getByRole("button", { name: /^or run/ })).toBeVisible();
  const line = await hero.evaluate((node) => {
    const bounds = node.getBoundingClientRect();
    const parts = [...node.querySelectorAll("[data-line] > *")].map((part) => part.getBoundingClientRect());
    const drawn = parts.filter((part) => part.width > 0);
    return {
      inside: drawn.every((part) => part.left >= bounds.left - 1 && part.right <= bounds.right + 1),
      oneLine: drawn.every((part) => part.height <= 24),
    };
  });
  expect(line).toEqual({ inside: true, oneLine: true });

  // The files are the user's alone, and hold the machine's facts without a value of its environment.
  expect(mode(dir)).toBe(0o700);
  for (const name of ["triage-playbook.md", "context.md"]) {
    const file = join(dir, name);
    expect(mode(file), name).toBe(0o600);
    expect(readFileSync(file, "utf8"), name).not.toContain(FAKE_KEY);
  }
  expect(readFileSync(join(dir, "context.md"), "utf8")).toContain(storeOf(home));
  expect(readFileSync(join(dir, "context.md"), "utf8")).toContain("App log");
  const instructions = readFileSync(playbook, "utf8");
  expect(instructions).toContain("started this session from the Agent app");
  expect(instructions).toContain("only with the user's approval");
  expect(instructions).toMatch(/get an explicit yes before\s+posting/);
});

test("OPS-11 triage runs without a window and requires a standalone agy on PATH", () => {
  test.skip(process.platform === "win32", "The argument recorder uses a POSIX shell.");
  const home = newHome();
  const bin = join(home, "test tools");
  mkdirSync(bin);
  const args = ["triage", "--agent", "antigravity", "--model", "fixture-model"];
  const missing = agent(home, args, { PATH: bin });
  expect(missing.code).toBe(1);
  expect(missing.err).toContain("`agy` is not installed or was not found on PATH.");
  writeFileSync(join(bin, "agy"), '#!/bin/sh\nprintf "%s\\n" "$PWD" "$@" > "$HOME/arguments"\n', { mode: 0o700 });
  const launched = agent(home, args, { PATH: bin });
  expect(launched.code, launched.err).toBe(0);
  const [dir, ...actual] = readFileSync(join(home, "arguments"), "utf8").trimEnd().split("\n");
  expect(actual).toEqual([
    "--model",
    "fixture-model",
    "--prompt-interactive",
    expect.stringContaining(`Read the file "${join(dir!, "triage-playbook.md")}"`),
  ]);
  expect(readFileSync(join(dir!, "context.md"), "utf8")).toContain("triage --agent antigravity --model fixture-model");
});

test("OPS-09 explicit OTLP import binds headers to their own collector", async ({ launch }) => {
  const home = newHome();
  const otlp = await receiver();
  try {
    const app = await launch(home, {
      ...QUIET,
      AGENT_USE_T3_OTLP: "true",
      T3CODE_OTLP_TRACES_URL: otlp.origin + "/imported",
      T3CODE_OTLP_HEADERS: "x-origin=imported",
      OTEL_EXPORTER_OTLP_TRACES_ENDPOINT: otlp.origin + "/unused",
      OTEL_EXPORTER_OTLP_HEADERS: "x-origin=standard",
      AGENT_OTLP_HEADERS: "x-origin=agent",
    });
    try {
      const state = (await invoke(app.page, "otlp_state")) as { signals: Record<string, unknown>[] };
      expect(state.signals[0]).toMatchObject({ source: "environment", signal: "traces" });
      await openDetails(app.page);
      await expect
        .poll(() => otlp.received.filter((r) => r.path === "/imported" && r.body.includes("resourceSpans")).length, {
          timeout: 30000,
        })
        .toBeGreaterThan(0);
      expect(otlp.received.every((r) => r.path === "/imported" && r.headers["x-origin"] === "imported")).toBe(true);
    } finally {
      await app.quit();
    }
    const trace = agent(home, ["trace", "summary", "--since", "30m", "--limit", "1"]);
    expect(trace.code, trace.err).toBe(0);
    expect(trace.out).not.toContain("No spans found");
  } finally {
    await otlp.close();
  }
});
