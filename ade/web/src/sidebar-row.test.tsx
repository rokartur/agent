import { renderToStaticMarkup } from "react-dom/server";
import { expect, test } from "vitest";
import { normalizePrefs, type ThreadRow } from "./sidebar-model";
import { ThreadCard, type RowHandlers } from "./sidebar-row";

/** The second line of a thread's row in a project folder, with the preferences of a device that set none. */
function secondLine(
  patch: Partial<ThreadRow>,
  info: { branch?: string; host?: string; links?: [string, number][] } = {},
) {
  const row = {
    id: "s1",
    title: "Greeting",
    project_label: "repo",
    status: "idle",
    state: "Idle",
    agent: "codex",
    ago: "2h",
    section: "active",
    info: { branch: null, host: null, links: [], sidebar: {}, ...info },
    ...patch,
  } as unknown as ThreadRow;
  const markup = renderToStaticMarkup(
    <ThreadCard
      row={row}
      section="active"
      variant="folder"
      multiline={normalizePrefs({}).multiline}
      current={false}
      picked={false}
      now={0}
      presets={[]}
      renaming={false}
      woke={false}
      device="Studio"
      handlers={{} as RowHandlers}
    />,
  );
  const line = markup.split("sb-meta")[1]!;
  return {
    text: line
      .replace(/^[^>]*>|<[^>]+>/g, " ")
      .replace(/\s+/g, " ")
      .trim(),
    agent: line.includes('title="codex"'),
  };
}

test("a folder row says under its title where the thread works, its device, its pull requests and its agent", () => {
  const line = secondLine(
    {},
    {
      branch: "fix-queue",
      links: [
        ["pr", 612],
        ["issue", 7],
      ],
    },
  );
  expect(line).toEqual({ text: "fix-queue Studio #612", agent: true });
});

test("a thread on another computer shows that computer, not this one", () => {
  expect(secondLine({}, { branch: "fix-queue", host: "build-box" }).text).toBe("fix-queue build-box");
});

test("a failed row says why instead of the branch, or that it failed when no reason was kept", () => {
  const info = { branch: "fix-queue" };
  expect(secondLine({ status: "failed", state: "Usage limit reached" }, info).text).toBe("Usage limit reached Studio");
  expect(secondLine({ status: "failed", state: "Failed" }, info).text).toBe("Failed Studio");
});
