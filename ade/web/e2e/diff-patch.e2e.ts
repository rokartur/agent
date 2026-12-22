import { execFileSync } from "node:child_process";
import { mkdirSync, realpathSync, symlinkSync, unlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { crc32 } from "node:zlib";
import { expect, newHome, readSession, seedIndex, seedSession, test } from "./app";

test("SQL comments that resemble patch headers keep their file and review anchor", async ({ launch }) => {
  const home = newHome();
  const repo = join(home, "repo");
  mkdirSync(repo);
  const git = (...args: string[]) =>
    execFileSync("git", ["-c", "user.name=test", "-c", "user.email=test@example.invalid", ...args], { cwd: repo });
  git("init", "-q", "-b", "main");
  writeFileSync(join(repo, "query.sql"), "select 1;\n-- old comment\n");
  git("add", ".");
  git("commit", "-qm", "base");
  writeFileSync(join(repo, "query.sql"), "select 1;\n-- new comment\n");
  writeFileSync(join(repo, "second.txt"), "another file\n");
  seedIndex(home, [
    { id: "review", title: "Review", cwd: repo, updated: 1, command: [process.env.ADE_APP!, "--fake-agent"] },
  ]);
  const app = await launch(home);
  const diff = app.page.getByTestId("diff");
  await expect(diff.locator("[data-slot=diff-review-file-header]")).toHaveText([/query\.sql/, /second\.txt/]);
  await expect(diff.locator('[data-slot="diff-review-hunk"] span[style*="--shiki-light"]').first()).toBeVisible();
  const line = diff.getByText("-- new comment", { exact: true });
  await line.click();
  await app.page.keyboard.press("c");
  await app.page.keyboard.type("keep this");
  await diff.getByRole("button", { name: "Send comment" }).click();
  await diff.getByRole("button", { name: "Send 1 comment" }).click();
  await expect
    .poll(
      () =>
        readSession(home, "review")
          .map(({ event }) => event as { type: string; text?: string })
          .find((event) => event.type === "user")?.text,
    )
    .toContain("- query.sql:2: keep this");
  await app.quit();
});

test("find in diff visits occurrences in folded deleted files and unloaded large files", async ({ launch }) => {
  const home = newHome();
  const repo = join(home, "repo");
  mkdirSync(repo);
  const git = (...args: string[]) =>
    execFileSync("git", ["-c", "user.name=test", "-c", "user.email=test@example.invalid", ...args], { cwd: repo });
  git("init", "-q", "-b", "main");
  writeFileSync(join(repo, "a.sql"), "select 3, SELECT 3;\n");
  writeFileSync(join(repo, "b.sql"), "select 0;\n");
  git("add", ".");
  git("commit", "-qm", "base");
  unlinkSync(join(repo, "a.sql"));
  writeFileSync(join(repo, "c.sql"), "select 42; select 42;\n");
  writeFileSync(join(repo, "b.sql"), "select 0;\n".repeat(450) + " ".repeat(250) + "Select 3;\n");
  seedIndex(home, [
    { id: "find", title: "Find", cwd: repo, updated: 1, command: [process.env.ADE_APP!, "--fake-agent"] },
  ]);
  const app = await launch(home);
  try {
    const diff = app.page.getByTestId("diff");
    const toggle = diff.getByRole("button", { name: "Find in diff", exact: true });
    await toggle.click();
    const search = diff.getByRole("search");
    const box = search.getByRole("textbox");
    await box.fill("42;");
    await expect
      .poll(() =>
        app.page.evaluate(() => Array.from(CSS.highlights.get("diff-find") ?? [], (range) => range.toString())),
      )
      .toEqual(["42;", "42;"]);
    await box.fill("sElEcT 3");
    await expect(search.getByText("1/3", { exact: true })).toBeVisible();
    const selected = () =>
      app.page.evaluate(() => {
        const current = CSS.highlights.get("diff-find-current")?.values().next().value as Range | undefined;
        const line = current?.startContainer.parentElement?.closest<HTMLElement>("[data-line]");
        return [current?.toString(), line?.dataset.oldLine, line?.dataset.newLine, !!line?.closest("[inert]")];
      });
    await expect.poll(selected).toEqual(["select 3", "1", undefined, false]);
    await box.press("Enter");
    await expect.poll(selected).toEqual(["SELECT 3", "1", undefined, false]);
    await box.press("Enter");
    await expect.poll(selected).toEqual(["Select 3", undefined, "451", false]);
    await expect
      .poll(() =>
        app.page.evaluate(() => {
          const current = CSS.highlights.get("diff-find-current")?.values().next().value as Range;
          const element = current.startContainer.parentElement!;
          const box = current.getBoundingClientRect();
          const bounds = element.closest('[data-slot="diff-review-files"]')!.getBoundingClientRect();
          return (
            box.left >= bounds.left && box.right <= bounds.right && box.top >= bounds.top && box.bottom <= bounds.bottom
          );
        }),
      )
      .toBe(true);
    await search.getByRole("button", { name: "Next match" }).click();
    await expect(search.getByText("1/3")).toBeVisible();
    await box.press("Shift+Enter");
    await expect(search.getByText("3/3")).toBeVisible();
    await box.press("Escape");
    await expect(search).toHaveCount(0);
    await expect(toggle).toBeFocused();
    await toggle.press(process.platform === "darwin" ? "Meta+f" : "Control+f");
    await expect(box).toBeFocused();
    await search.getByRole("button", { name: "Previous match" }).press("Enter");
    await expect(search.getByText("3/3")).toBeVisible();
    await search.getByRole("button", { name: "Close find" }).press("Enter");
    await expect(toggle).toBeFocused();
  } finally {
    await app.quit();
  }
});

test("whitespace marks preserve the selected source and coexist with find", async ({ launch }) => {
  const home = newHome();
  const repo = join(home, "repo");
  mkdirSync(repo);
  const git = (...args: string[]) =>
    execFileSync("git", ["-c", "user.name=test", "-c", "user.email=test@example.invalid", ...args], { cwd: repo });
  git("init", "-q", "-b", "main");
  writeFileSync(join(repo, "query.sql"), "select 1;\n");
  git("add", ".");
  git("commit", "-qm", "base");
  const source = "\tselect  é,\t2; \t ";
  writeFileSync(join(repo, "query.sql"), source + "\n");
  seedIndex(home, [
    { id: "spaces", title: "Whitespace", cwd: repo, updated: 1, command: [process.env.ADE_APP!, "--fake-agent"] },
  ]);
  const app = await launch(home);
  try {
    const diff = app.page.getByTestId("diff");
    const toggle = diff.getByRole("button", { name: "Mark tabs and trailing whitespace" });
    const marks = () =>
      app.page.evaluate(() => Array.from(CSS.highlights.get("diff-whitespace") ?? [], (range) => range.toString()));
    await expect(toggle).toHaveAttribute("aria-pressed", "false");
    await toggle.click();
    await expect.poll(marks).toEqual(["\t", "\t", " \t "]);
    const line = diff.locator('[data-new-line="1"] [data-slot="code-line-content"]').first();
    // Intercept the copy event in the throwaway window so the Studio user's clipboard is preserved.
    const copied = await line.evaluate((element) => {
      const selection = window.getSelection()!;
      selection.selectAllChildren(element);
      let value = "";
      document.addEventListener(
        "copy",
        (event) => {
          value = selection.toString();
          event.preventDefault();
        },
        { once: true },
      );
      document.execCommand("copy");
      return value;
    });
    expect(copied).toBe(source);
    await diff.getByRole("button", { name: "Find in diff", exact: true }).click();
    const box = diff.getByRole("textbox", { name: "Search diff lines" });
    await box.fill("é,\t2");
    await box.press("Enter");
    await expect
      .poll(() =>
        app.page.evaluate(() => Array.from(CSS.highlights.get("diff-find-current") ?? [], (range) => range.toString())),
      )
      .toEqual(["é,\t2"]);
    await expect.poll(marks).toEqual(["\t", "\t", " \t "]);
    await box.press("Escape");
    await toggle.click();
    await expect.poll(marks).toEqual([]);
  } finally {
    await app.quit();
  }
});

test("the attribution gutter follows the agent's line after a human inserts above it", async ({ launch }) => {
  const home = newHome();
  const repo = join(home, "repo");
  mkdirSync(repo);
  const git = (...args: string[]) =>
    execFileSync("git", ["-c", "user.name=test", "-c", "user.email=test@example.invalid", ...args], { cwd: repo });
  git("init", "-q", "-b", "main");
  const path = join(realpathSync(repo), "authors.txt");
  writeFileSync(path, "base\n");
  git("add", ".");
  git("commit", "-qm", "base");
  writeFileSync(path, "base\nhuman\nagent\n");
  seedIndex(home, [
    { id: "authors", title: "Authorship", cwd: repo, updated: 1, command: [process.env.ADE_APP!, "--fake-agent"] },
  ]);
  const checkout = join(home, "linked-checkout");
  if (process.platform !== "win32") symlinkSync(repo, checkout, "dir");
  const recordedPath = process.platform === "win32" ? path : join(checkout, "authors.txt");
  seedSession(home, "authors", [
    { seq: 1, event: { type: "wrote", path: recordedPath, first: 1, removed: 0, added: 1, hashes: [crc32("human")] } },
    { seq: 2, event: { type: "rewind", from: 1 } },
    { seq: 3, event: { type: "wrote", path: recordedPath, first: 1, removed: 0, added: 1, hashes: [crc32("agent")] } },
  ]);
  const app = await launch(home);
  try {
    const diff = app.page.getByTestId("diff");
    const marker = diff.getByRole("img", { name: "Written by the agent" });
    await expect(marker).toHaveCount(1);
    await expect(diff.locator('[data-new-line="3"]').getByRole("img", { name: "Written by the agent" })).toBeVisible();
    await expect(diff.locator('[data-new-line="3"] [data-slot="code-line-content"]')).toHaveText("agent");
  } finally {
    await app.quit();
  }
});

test("image review decodes each Git base and worktree side, including adds, deletes and renames", async ({
  launch,
}) => {
  const home = newHome();
  const repo = join(home, "repo");
  mkdirSync(repo);
  const git = (...args: string[]) =>
    execFileSync("git", ["-c", "user.name=test", "-c", "user.email=test@example.invalid", ...args], { cwd: repo });
  // Distinct file sizes keep rapid writes visible to Git on filesystems with coarse timestamps.
  const png = [
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGP4z8AAAAMBAQDJ/pLvAAAAAElFTkSuQmCC",
    "iVBORw0KGgoAAAANSUhEUgAAAAIAAAABCAIAAAB7QOjdAAAADUlEQVR4nGNgYPgPRAAFAgH/wSuWnwAAAABJRU5ErkJggg==",
    "iVBORw0KGgoAAAANSUhEUgAAAAMAAAABCAIAAACUgoPjAAAAEklEQVR4nGNgFVU1cAhIKGgAAAgCAlCGxDTSAAAAAElFTkSuQmCC",
  ].map((encoded) => Buffer.from(encoded, "base64"));
  const write = (file: string, version: number) => writeFileSync(join(repo, file), png[version]!);
  git("init", "-q", "-b", "main");
  write("sample.png", 0);
  write("gone.png", 1);
  write("old name.png", 2);
  git("add", ".");
  git("commit", "-qm", "first");
  git("branch", "prior");
  write("sample.png", 1);
  git("commit", "-qam", "second");
  write("sample.png", 2);
  write("new.png", 0);
  writeFileSync(join(repo, "broken.png"), Buffer.from([0, 1, 2]));
  unlinkSync(join(repo, "gone.png"));
  git("mv", "old name.png", "new name.png");
  expect(git("diff", "--numstat", "HEAD", "--", "sample.png").toString().trim()).toBe("-\t-\tsample.png");
  seedIndex(home, [
    { id: "images", title: "Images", cwd: repo, updated: 1, command: [process.env.ADE_APP!, "--fake-agent"] },
  ]);
  const app = await launch(home);
  try {
    const diff = app.page.getByTestId("diff");
    await diff.getByRole("combobox", { name: "Git scope" }).selectOption("branch");
    const base = diff.getByRole("combobox", { name: "Diff base" });
    await expect(base).toBeVisible({ timeout: 30_000 });
    const expectSizes = async (path: string, widths: (number | null)[]) => {
      await diff.getByRole("button", { name: `Collapse ${path}`, exact: true }).scrollIntoViewIfNeeded();
      const group = diff.getByRole("region", { name: `Image comparison for ${path}`, exact: true });
      await expect(group).toBeVisible({ timeout: 20_000 });
      await expect
        .poll(() =>
          group
            .locator("figure")
            .evaluateAll((figures) => figures.map((figure) => figure.querySelector("img")?.naturalWidth ?? null)),
        )
        .toEqual(widths);
    };
    await expectSizes("sample.png", [2, 3]);
    await expectSizes("new.png", [null, 1]);
    await expect(diff.getByRole("region", { name: "Image comparison for broken.png" })).toContainText(
      "Cannot display this image",
    );
    await expectSizes("new name.png", [3, 3]);
    await diff.getByRole("button", { name: "Expand gone.png" }).click();
    await expectSizes("gone.png", [2, null]);
    await base.selectOption("prior");
    await expectSizes("sample.png", [1, 3]);
  } finally {
    await app.quit();
  }
});
