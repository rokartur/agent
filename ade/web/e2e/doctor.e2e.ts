// The doctor end to end (OPS-06, CLI-09): `Agent doctor` in a terminal and Settings → Diagnostics → Database in the
// window, each on a store seeded in a home of its own. Nothing here reads the real ~/.agents, and the account check
// runs a scripted `agent` from the test's PATH, never a real account.
import { spawnSync } from "node:child_process";
import {
  appendFileSync,
  chmodSync,
  cpSync,
  existsSync,
  mkdirSync,
  readdirSync,
  readFileSync,
  statSync,
  writeFileSync,
} from "node:fs";
import { delimiter, join, sep } from "node:path";
import type { Page } from "@playwright/test";
import { expect, invoke, newHome, readIndex, readSession, seedIndex, seedSession, test } from "./app";
import { onTestVolume } from "./migration-volume";

const storeOf = (home: string) => join(home, ".agents", "app");
const fakeAgent = () => [process.env.ADE_APP!, "--fake-agent"];
const session = (home: string, id: string, title: string, updated: number) => ({
  id,
  title,
  cwd: home,
  updated,
  command: fakeAgent(),
});
const transcript = (text: string) => [{ seq: 0, at: 1, event: { type: "agent_text", text } }];

function crc32(bytes: Buffer) {
  let crc = 0xffffffff;
  for (const byte of bytes) {
    crc ^= byte;
    for (let bit = 0; bit < 8; bit++) crc = crc & 1 ? (crc >>> 1) ^ 0xedb88320 : crc >>> 1;
  }
  return (crc ^ 0xffffffff) >>> 0;
}

/** One record framed as `ade-core` writes it: length and CRC-32, little-endian, then the JSON. */
function frame(record: unknown) {
  const payload = Buffer.from(JSON.stringify(record));
  const head = Buffer.alloc(8);
  head.writeUInt32LE(payload.length, 0);
  head.writeUInt32LE(crc32(payload), 4);
  return Buffer.concat([head, payload]);
}

/** A write cut short in the middle of the index, with a whole record after it. */
function tear(home: string, after: unknown) {
  appendFileSync(join(storeOf(home), "index.log"), Buffer.concat([Buffer.from([0xff, 0xff, 0xff]), frame(after)]));
}

/** `Agent doctor` run by this test's home, as a terminal runs it: its exit code and what it printed. */
function doctor(home: string, args: string[]) {
  const run = spawnSync(process.env.ADE_APP!, ["doctor", ...args], {
    env: { ...process.env, HOME: home, USERPROFILE: home },
    encoding: "utf8",
    timeout: 60_000,
  });
  return { code: run.status, out: run.stdout, err: run.stderr };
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

async function runRepair(page: Page, repairs: ReturnType<Page["getByRole"]>, title: string) {
  await repairs.getByRole("button", { name: `Run ${title}` }).click();
  const dialog = page.getByRole("dialog", { name: `Run ${title}?` });
  await dialog.getByRole("button", { name: "Run repair" }).click();
  await expect(dialog).toHaveCount(0);
}

test("the window brings back a session Agent's start cut out of a torn index, and keeps the copies", async ({
  launch,
}) => {
  const home = newHome();
  const root = storeOf(home);
  seedIndex(home, [session(home, "a", "Old title", 1), session(home, "a", "Kept", 2)]);
  tear(home, session(home, "b", "Lost in a torn write", 3));
  seedSession(home, "a", transcript("a"));
  seedSession(home, "b", transcript("b"));
  const app = await launch(home);
  // Agent's own start keeps only the records before the damage, after copying the whole index aside.
  await expect.poll(() => existsSync(join(root, "index.log.corrupt"))).toBe(true);
  expect(readIndex(home).map((record) => record.id)).not.toContain("b");

  const settings = await openDiagnostics(app.page);
  const database = settings.getByRole("region", { name: "Database" });
  await expect(database).toContainText("Store: ");
  await expect(database.getByRole("list", { name: "Findings" })).toContainText(
    `sessions${sep}b.log has no entry in index.log. index.log.corrupt still holds it: Restore sessions adds it back.`,
  );
  const repairs = settings.getByRole("region", { name: "Repairs" });
  // The superseded title is index.log's to drop, and only with Agent closed: the window gives the command.
  const reclaim = repairs.getByRole("group", { name: "Reclaim index space" });
  await expect(reclaim).toContainText("Needs Agent closed");
  await expect(reclaim).toContainText(" doctor");
  await expect(reclaim.getByRole("button", { name: "Copy the command for Reclaim index space" })).toBeVisible();
  await expect(repairs.getByRole("button", { name: "Run Reclaim index space" })).toHaveCount(0);

  await runRepair(app.page, repairs, "Restore sessions");
  const outcome = repairs.getByRole("status", { name: "Last repair" });
  await expect(outcome).toContainText("Copied index.log to index.log.pre-repair.");
  await expect(outcome).toContainText("Restored 1 session.");
  await expect.poll(() => readIndex(home).map((record) => record.id)).toContain("b");
  expect(readIndex(home).find((record) => record.id === "b")?.title).toBe("Lost in a torn write");
  await expect(repairs.getByRole("button", { name: "Run Restore sessions" })).toHaveCount(0);
  // Agent's copy still holds the records it cut; the doctor keeps every copy it did not make deletable.
  expect(existsSync(join(root, "index.log.corrupt"))).toBe(true);

  if (process.platform !== "win32") {
    // The seeded files were written 0644, as a copy from elsewhere could be: others can read them.
    await runRepair(app.page, repairs, "Restrict permissions");
    await expect(outcome).toContainText("their contents are unchanged.");
    expect(statSync(join(root, "index.log")).mode & 0o777).toBe(0o600);
    expect(statSync(join(root, "sessions", "a.log")).mode & 0o777).toBe(0o600);
  }
});

test("with Agent closed, doctor --fix keeps the records after a torn write that Agent's start would drop", async ({
  launch,
}) => {
  const home = newHome();
  const root = storeOf(home);
  seedIndex(home, [session(home, "a", "Before the damage", 1)]);
  tear(home, session(home, "c", "After the damage", 2));
  seedSession(home, "a", transcript("a"));
  seedSession(home, "c", transcript("c"));
  const torn = readFileSync(join(root, "index.log"));

  const dry = doctor(home, ["--fix", "--dry-run"]);
  expect(dry.code, dry.err).toBe(0);
  expect(dry.out).toContain("Repair index.log (recommended)");
  expect(dry.out).toContain("Needs Agent closed.");
  expect(dry.out.endsWith("\nDry run: nothing changed.\n")).toBe(true);
  expect(readFileSync(join(root, "index.log")).equals(torn)).toBe(true);
  expect(existsSync(join(root, "index.log.corrupt"))).toBe(false);

  const fixed = doctor(home, ["--fix"]);
  expect(fixed.code, fixed.err).toBe(0);
  expect(fixed.out).toContain("\nRepairing the store. Each step is shown as it starts.\n");
  expect(fixed.out).toContain("] Repairing index.log\n");
  expect(fixed.out).toContain("Copied index.log to index.log.corrupt and kept its 2 whole records.");
  expect(readFileSync(join(root, "index.log.corrupt")).equals(torn)).toBe(true);
  expect(readIndex(home).map((record) => record.id)).toEqual(["a", "c"]);

  // The store Agent opens now lists both, and a doctor run against the running app repairs nothing.
  const app = await launch(home);
  await expect.poll(() => readIndex(home).map((record) => record.id)).toContain("c");
  const settings = await openDiagnostics(app.page);
  await expect(settings.getByRole("region", { name: "Database" })).toContainText("2 sessions");
  const before = readFileSync(join(root, "index.log"));
  const refused = doctor(home, ["--fix"]);
  expect(refused.out).toMatch(/Agent is running( \(process \d+\))?\. Repairs wait until you quit it\./);
  if (refused.code !== 0) {
    expect(refused.code).toBe(1);
    expect(refused.err).toMatch(/Quit Agent( \(process \d+\))? before repairing its store\./);
  }
  expect(readFileSync(join(root, "index.log")).equals(before)).toBe(true);
});

/** Every file of the store and its bytes, less the folders macOS keeps on a volume. */
function snapshot(root: string, dir = ""): Record<string, string> {
  return Object.fromEntries(
    readdirSync(join(root, dir), { withFileTypes: true }).flatMap((entry) => {
      const path = join(dir, entry.name);
      if (entry.name.startsWith(".")) return [];
      if (entry.isDirectory()) return Object.entries(snapshot(root, path));
      return entry.isFile() ? [[path, readFileSync(join(root, path)).toString("base64")]] : [];
    }),
  );
}

test("a 0.1.138 store migrated by the app keeps its copies through doctor --fix, which reclaims the index with Agent closed", async ({
  launch,
}) => {
  const home = newHome();
  const root = storeOf(home);
  const index = join(root, "index.log");
  cpSync(join(import.meta.dirname, "../../tests/fixtures/store/0.1.123"), root, { recursive: true });
  // The store of that release, with the dock it saved: what the first change of the layout here cannot give back.
  const tab = (name: string) => ({ panel_name: name, info: { panel: null }, children: [] });
  const tabs = (children: unknown[]) => ({ panel_name: "TabPanel", info: { tabs: { active_index: 0 } }, children });
  const dock = {
    version: 1,
    center: tabs([tab("Chat")]),
    right_dock: { panel: tabs([tab("Files"), tab("Overview")]), placement: "Right", size: 360, open: true },
  };
  const seeded = readIndex(home).map((record) =>
    record.id === "fixture" ? { ...record, cwd: home, command: fakeAgent() } : record,
  );
  seedIndex(home, [...seeded, { kind: "layout", id: null, dock }]);
  const original = readFileSync(index);
  const history = readSession(home, "fixture");

  let app = await launch(home);
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "fixture");
  await app.page.locator('[data-tab="overview"]').click();
  await expect.poll(() => existsSync(`${index}.pre-migration`)).toBe(true);
  await app.quit();
  // The copy holds the whole index as it was when the dock changed, that release's records first.
  const copy = readFileSync(`${index}.pre-migration`);
  expect(copy.subarray(0, original.length).equals(original)).toBe(true);

  // Twelve saves of the title that Agent's own compaction has not dropped yet.
  const latest = readIndex(home).findLast((record) => record.id === "fixture" && !record.kind)!;
  for (let at = 1; at <= 12; at++)
    appendFileSync(index, frame({ ...latest, title: `Renamed ${at}`, updated: 100 + at }));
  const full = readFileSync(index);
  const before = snapshot(root);
  const dry = doctor(home, ["--dry-run"]);
  expect(dry.code, dry.err).toBe(0);
  expect(dry.out).toContain("Reclaim index space (recommended)");
  expect(dry.out.endsWith("\nDry run: nothing changed.\n")).toBe(true);
  expect(snapshot(root), "a dry run writes nothing").toEqual(before);

  const fixed = doctor(home, ["--fix"]);
  expect(fixed.code, fixed.err).toBe(0);
  expect(fixed.out).toContain("] Reclaiming index space\n");
  expect(fixed.out).toMatch(
    /Copied index\.log to index\.log\.pre-repair\. Reclaimed: .+ -> .+, \d+ superseded records removed\./,
  );
  expect(readFileSync(`${index}.pre-migration`).equals(copy), "the copy of the old store stays as it was").toBe(true);
  expect(readFileSync(`${index}.pre-repair`).equals(full)).toBe(true);
  expect(statSync(index).size).toBeLessThan(full.length);
  const kept = readIndex(home).filter((record) => record.id === "fixture" && !record.kind);
  expect(kept.map((record) => record.title)).toEqual(["Renamed 12"]);
  expect(readSession(home, "fixture")).toEqual(history);
  const again = doctor(home, ["--dry-run"]);
  expect(again.out).not.toContain("Reclaim index space");

  app = await launch(home);
  await expect(app.page.locator('[data-session="fixture"]')).toContainText("Renamed 12");
  const opened = (await invoke(app.page, "session_records", { id: "fixture" })) as { records: unknown[] };
  expect(opened.records).toMatchObject(history);
  await app.quit();
  expect(readFileSync(`${index}.pre-migration`).equals(copy)).toBe(true);
});

// Mounts a private 16 MiB disk image, so only when asked, as in migration.e2e.ts.
if (process.env.ADE_TEST_FULL_DISK === "hfs") {
  test("doctor --fix refuses a reclaim that needs twice the index when its volume has less, and does it with room", async () => {
    const home = newHome();
    await onTestVolume(home, async (root) => {
      const index = join(root, "index.log");
      // 6 MiB of index: the copy and the new file need 13.2 MiB with the margin, and the volume has about 9.
      const wide = (at: number) => ({ ...session(home, "a", `Title ${at}`, at), draft: "x".repeat(1024 * 1024) });
      seedIndex(home, [...Array(6).keys()].map(wide));
      const before = snapshot(root);
      const refused = doctor(home, ["--fix"]);
      expect(refused.code).toBe(1);
      expect(refused.err).toMatch(/Repairing needs 13\.\d MiB of free disk space in .+\. [\d.]+ MiB is free\./);
      expect(snapshot(root), "nothing was written").toEqual(before);

      // Half the index fits twice.
      seedIndex(
        home,
        [...Array(6).keys()].map((at) => ({ ...wide(at), draft: "x".repeat(512 * 1024) })),
      );
      const full = readFileSync(index);
      const fixed = doctor(home, ["--fix"]);
      expect(fixed.code, fixed.err).toBe(0);
      expect(readFileSync(`${index}.pre-repair`).equals(full)).toBe(true);
      expect(readIndex(home).map((record) => record.title)).toEqual(["Title 5"]);
    });
  });
}

test("the account check runs agent doctor only when asked and shows each account's line", async ({ launch }) => {
  test.skip(process.platform === "win32", "the scripted agent is a POSIX shell script");
  const home = newHome();
  const bin = join(home, "bin");
  mkdirSync(bin);
  const ran = join(home, "agent-ran");
  writeFileSync(
    join(bin, "agent"),
    `#!/bin/sh
echo "$*" >> '${ran}'
echo "OK   anthropic/work claude-fable-5-2 in 1.2s"
echo "FAIL openrouter/main 401 Unauthorized"
echo "error: 1 of 2 accounts failed." >&2
exit 1
`,
  );
  chmodSync(join(bin, "agent"), 0o755);
  seedIndex(home, [session(home, "a", "A", 1)]);
  const app = await launch(home, { PATH: `${bin}${delimiter}${process.env.PATH}` });
  const settings = await openDiagnostics(app.page);
  const accounts = settings.getByRole("region", { name: "Accounts" });
  await expect(accounts).toContainText("Not checked yet.");
  // Agent may ask the CLI for its version by itself; only the button runs the check.
  const checks = () =>
    existsSync(ran)
      ? readFileSync(ran, "utf8")
          .split("\n")
          .filter((line) => line.startsWith("doctor"))
      : [];
  expect(checks(), "opening the page runs no account check").toEqual([]);

  await accounts.getByRole("button", { name: "Check accounts" }).click();
  await expect(accounts).toContainText("1 of 2 accounts failed.");
  await expect(accounts).toContainText("agent doctor (exit 1)");
  const lines = accounts.getByRole("list", { name: "Account results" });
  await expect(lines).toContainText("anthropic/work");
  await expect(lines).toContainText("401 Unauthorized");
  expect(checks()).toEqual(["doctor"]);
});
