import { expect, test } from "vitest";
import type { WrappedHistory_Serialize as WrappedHistory } from "../bindings";
import type { UsageSummary } from "../usage-ipc";
import { commandMenu } from "../composer-menu-items";
import { thisMachine } from "./machines";
import { buildWrappedReport, WRAPPED_MIN_PROMPTS } from "./report";
import { buildShareCard } from "./share-card";
import { slidesOf } from "./slides";

const DAY = 86_400_000;
const at = (day: number, hour = 12) => Date.UTC(2026, 11, 1, hour) + day * DAY;
const empty: WrappedHistory = {
  threads: [],
  models: [],
  prompts: [],
  settled: [],
  turns: [],
  tasks: [],
  spend: [],
  unread: 0,
};

/** Thirty days: ten prompts a day to Opus, then to Astra, each with an hour's run of two agents. */
const december: WrappedHistory = {
  ...empty,
  threads: ["a", "b"],
  models: [
    { name: "Opus 5.5", family: "claude" },
    { name: "GPT-6.3 Astra", family: "codex" },
  ],
  prompts: Array.from({ length: 300 }, (_, index) => {
    const model = index < 200 ? 0 : 1;
    return {
      thread: index % 2,
      at: at(Math.floor(index / 10), 8 + (index % 10)),
      family: model ? "codex" : "claude",
      model,
      command: index === 0,
    };
  }),
  settled: [[0, at(20)]],
  turns: [
    [0, at(10, 9), at(10, 10)],
    [1, at(10, 9) + 60_000, at(10, 11)],
  ],
  tasks: [{ thread: 0, at: at(10), from: 0, to: 1 }],
  spend: [
    { thread: 0, model: 0, at: at(0), usd: 30 },
    { thread: 1, model: 1, at: at(12), usd: 60 },
    { thread: 1, model: null, at: at(12), usd: 10 },
  ],
};

test("a year without data is a report with nothing in it, too short for a story", () => {
  const report = buildWrappedReport(empty, "Europe/Warsaw");
  expect(report).toMatchObject({ year: 2026, since: null, prompts: 0, daily: [], rankings: [], title: "regular" });
  expect(report.prompts).toBeLessThan(WRAPPED_MIN_PROMPTS);
  expect(slidesOf(report)).toEqual(["start", "finale"]);
});

test("the year is counted from when things happened", () => {
  const report = buildWrappedReport(december, "UTC");
  expect(report).toMatchObject({ since: "2026-12-01", prompts: 299, settledThreads: 1, peakAgents: 2, unit: "week" });
  expect(report.comparedFrom + " " + report.comparedTo).toBe("2026-12-02 2026-12-31");
  expect(report.mainModel!.ranking.map(({ model, days }) => [model.name, days])).toEqual([
    ["Opus 5.5", 20],
    ["GPT-6.3 Astra", 10],
  ]);
  expect(report.spend).toMatchObject({
    since: "2026-12-01",
    totalUsd: 100,
    restUsd: 10,
    recentUsd: 70,
    peakDay: { day: "2026-12-13", usd: 70 },
    contrast: { promptFamily: "claude", spendFamily: "codex" },
  });
  expect(slidesOf(report)).toEqual(expect.arrayContaining(["families", "mainModel", "spend", "hours", "title"]));
});

test("a day ends at six in the morning of the viewer's own zone", () => {
  const late = { ...december.prompts[5]!, at: Date.UTC(2026, 11, 20, 2) };
  const report = buildWrappedReport({ ...december, prompts: [late] }, "Europe/Warsaw");
  expect(report.daily).toEqual([{ day: "2026-12-19", prompts: 1 }]);
});

test("the shared picture says nothing of money, threads or the computer", () => {
  const report = {
    ...buildWrappedReport(december, "UTC"),
    machines: thisMachine("Artur's MacBook", at(0), december.spend, undefined),
  };
  const copy = Object.fromEntries(
    ["mainModel", "mainModelDays", "prompts", "longestThread", "threads", "agents", "activeDays", "wrapped"].map(
      (key) => [key, key],
    ),
  );
  const card = JSON.stringify(
    buildShareCard(report, "land", "dark", {
      ...copy,
      locale: "en-US",
      agentsRank: null,
      workdayHours: "",
      busiestHour: "",
    } as Parameters<typeof buildShareCard>[3]),
  );
  expect(card).toContain("Opus 5.5");
  expect(card).not.toMatch(/MacBook|\$|USD/);
});

const usage = (since: number, usd: number, claude: string) =>
  ({
    since,
    buckets: [{ cost_usd: usd, unpriced_records: 0 }],
    sources: [
      { kind: "ade_sessions", status: "ok" },
      { kind: "claude_code", status: claude },
      { kind: "codex_cli", status: "missing" },
    ],
  }) as UsageSummary;

test("the computer's total is the larger count, and a share only when all of it was read", () => {
  const { spend } = december;
  const from = at(0);
  expect(thisMachine("Studio", from, [], undefined)).toBeUndefined();
  expect(thisMachine("Studio", from, spend, undefined)).toMatchObject({ usd: 100, countsOtherTools: false });
  expect(thisMachine("Studio", from, spend, usage(from, 400, "ok"))).toMatchObject({
    ownUsd: 100,
    usd: 400,
    isComplete: true,
  });
  expect(thisMachine("Studio", from, spend, usage(from, 400, "off"))).toMatchObject({ isComplete: false });
  // Usage has lost the first day, which the threads still know.
  expect(thisMachine("Studio", from, spend, usage(at(5), 400, "ok"))).toMatchObject({ usd: 430, isComplete: false });
});

test("/wrapped is offered at the start of a prompt, and only where a window can open it", () => {
  const labels = (query: string, atStart: boolean, wrapped: boolean) =>
    commandMenu({ commands: [], query, atStart, wrapped }).map(({ label }) => label);
  expect(labels("wr", true, true)).toEqual(["/wrapped"]);
  expect(labels("wr", false, true)).toEqual([]);
  expect(labels("wr", true, false)).toEqual([]);
});
