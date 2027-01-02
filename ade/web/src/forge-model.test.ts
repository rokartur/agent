import { describe, expect, test } from "vitest";
import type { ForgeGitStatus } from "./forge-ipc";
import { artifactDocument, gitOffers, isWeb, linkRefusal } from "./forge-model";

describe("links", () => {
  test("only web links open", () => {
    expect(isWeb("https://github.com/me/api")).toBe(true);
    expect(isWeb("file:///Applications/Calculator.app")).toBe(false);
    expect(isWeb("javascript:alert(1)")).toBe(false);
  });
});

test("the dialog that links an item takes a number or an address of one", () => {
  expect(linkRefusal("  ")).toMatch(/^Paste/);
  expect(linkRefusal("main")).toMatch(/^Use/);
  for (const fine of ["7", "#7", "https://github.com/me/api/pull/7"]) expect(linkRefusal(fine)).toBe("");
});

describe("a pull request", () => {
  test("an HTML artifact previews in a sandbox that reaches no network, and its source is escaped", () => {
    const html = '<script>fetch("https://evil.example")</script>';
    const preview = artifactDocument(html, true);
    expect(preview).toContain('sandbox="allow-scripts"');
    expect(preview).toContain("default-src 'none'");
    expect(preview).not.toContain("allow-same-origin");
    expect(preview).not.toContain("<script>");
    expect(artifactDocument(html, false)).toContain("&lt;script>");
  });
});

describe("the git actions row", () => {
  const clean = {
    repo: true,
    branch: "feat",
    detached: false,
    remote: "https://github.com/me/api",
    upstream: "origin/feat",
    on_default: false,
    ahead: 0,
    behind: 0,
    files: [],
  } as unknown as ForgeGitStatus;
  const files = [{ path: "a.ts" }] as ForgeGitStatus["files"];
  const primary = (change: Partial<ForgeGitStatus>) => gitOffers({ ...clean, ...change }).primary;
  const open = (change: Partial<ForgeGitStatus>) =>
    gitOffers({ ...clean, ...change })
      .menu.filter(({ disabled }) => !disabled)
      .map(({ offer }) => offer);

  test("does the next step of the checkout", () => {
    expect(primary({ repo: false })).toBe("init");
    expect(primary({ files })).toBe("commit_push");
    expect(primary({ files, behind: 1 })).toBe("commit");
    expect(primary({ behind: 1 })).toBe("pull");
    expect(primary({ ahead: 1 })).toBe("push");
    expect(primary({ upstream: "" })).toBe("push");
    expect(primary({})).toBe("create_pr");
    expect(primary({ on_default: true })).toBe("pull");
    expect(primary({ remote: "" })).toBe("publish");
    expect(primary({ detached: true })).toBe("create_branch");
  });

  test("its menu keeps back what the host or git would refuse", () => {
    expect(open({ files, ahead: 1 })).toEqual(["commit", "push", "create_pr", "pull"]);
    expect(open({ ahead: 1, behind: 1 })).toEqual(["create_pr", "pull"]);
    expect(open({ on_default: true, upstream: "" })).toEqual(["push"]);
    expect(open({ detached: true })).toEqual(["create_branch"]);
  });
});
