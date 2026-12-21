// The welcome page's project list and headline rendered to a string (WIN-31, WIN-36): repositories with their
// checkouts open, folders outside Git folded under Other folders, and each row's checkbox named for what it imports.
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import { WelcomeHeadline, WelcomeSection } from "./onboarding-agents";
import type { ProjectCandidate } from "./onboarding-ipc";
import { withKeys } from "./onboarding-model";
import { CandidateList } from "./onboarding-page";

const NOW = Date.UTC(2026, 11, 20, 12, 0, 0);
const HOUR = 60 * 60 * 1000;
const noop = () => {};

function candidate(path: string, patch: Partial<ProjectCandidate> = {}): ProjectCandidate {
  return {
    path,
    title: path.split("/").pop() ?? path,
    git: null,
    thread_count: 1,
    last_active_at: NOW - HOUR,
    sources: ["claudeAgent"],
    added: false,
    ...patch,
  };
}

const app = { remote_key: "github.com/example/app", repository: "example/app" };
const candidates = withKeys([
  candidate("/w/app", { git: app, thread_count: 3, last_active_at: NOW - 2 * HOUR }),
  candidate("/w/app-review", { git: app, thread_count: 1, last_active_at: NOW - 3 * 24 * HOUR, sources: ["codex"] }),
  candidate("/w/lib", {
    git: { remote_key: "github.com/example/lib", repository: "example/lib" },
    thread_count: 5,
    last_active_at: NOW - 30 * 60 * 1000,
  }),
  candidate("/w/notes", { thread_count: 2, sources: ["pi"] }),
]);

/** The checkboxes of a rendered string: their accessible names and whether they are on. */
function checkboxes(markup: string) {
  return [...markup.matchAll(/<[^>]*role="checkbox"[^>]*>/g)].map((found) => ({
    name: /aria-label="([^"]*)"/.exec(found[0])?.[1] ?? /aria-labelledby="([^"]*)"/.exec(found[0])?.[1] ?? "",
    checked: /aria-checked="(true|mixed)"/.exec(found[0])?.[1] ?? "false",
  }));
}

describe("WIN-36: the project list", () => {
  const markup = renderToStaticMarkup(
    <CandidateList
      candidates={candidates}
      selectedKeys={new Set(["/w/app", "/w/lib"])}
      onSelectionChange={noop}
      now={NOW}
    />,
  );

  test("the newest repository comes first; a repository with several checkouts opens with them", () => {
    expect(markup.indexOf("example/lib")).toBeLessThan(markup.indexOf("example/app"));
    const names = checkboxes(markup).map((box) => box.name);
    expect(names.slice(0, 4)).toEqual(["example/lib", "example/app", "/w/app", "/w/app-review"]);
    expect(
      checkboxes(markup)
        .slice(0, 4)
        .map((box) => box.checked),
    ).toEqual(["true", "mixed", "true", "false"]);
  });

  test("folders outside Git fold under Other folders, with their count", () => {
    expect(markup).toContain("Other folders");
    expect(markup).toContain("1 folder");
    expect(markup).not.toContain("/w/notes");
    expect(markup).toMatch(/aria-expanded="false"[^>]*>[\s\S]*?Other folders/);
  });

  test("each row shows its thread count and how long ago it was active", () => {
    expect(markup).toMatch(/>5<\/span><span[^>]*>30m</);
    expect(markup).toMatch(/>4<\/span><span[^>]*>2h</);
    expect(markup).toMatch(/>1<\/span><span[^>]*>3d</);
  });
});

describe("WIN-31: the headline and sections", () => {
  test("names what is ready, and each band is a labelled region", () => {
    expect(renderToStaticMarkup(<WelcomeHeadline readyCount={0} action={null} />)).toContain(
      'Set up your agents. <span class="text-secondary">Install, sign in, paste a code.</span>',
    );
    expect(renderToStaticMarkup(<WelcomeHeadline readyCount={2} action={null} />)).toContain("2 agents ready.");
    expect(renderToStaticMarkup(<WelcomeSection title="Projects">x</WelcomeSection>)).toContain(
      '<section aria-label="Projects"',
    );
  });
});
