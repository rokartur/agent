import { execFileSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, newHome, seedIndex, test } from "./app";

// On Studio, run ADE_BENCH_DIFF=1 scripts/test-studio.sh diff-bench --repeat-each=3.
test("measure opening a 3 MiB Rust diff in the right dock", async ({ launch }) => {
  test.skip(process.env.ADE_BENCH_DIFF !== "1", "Run explicitly with ADE_BENCH_DIFF=1");
  test.setTimeout(300_000);
  const home = newHome();
  const repo = join(home, "repo");
  mkdirSync(repo);
  const git = (...args: string[]) =>
    execFileSync("git", ["-c", "user.name=test", "-c", "user.email=test@invalid", ...args], {
      cwd: repo,
      maxBuffer: 8 << 20,
    });
  git("init", "-q", "-b", "main");
  const file = join(repo, "fixture.rs");
  writeFileSync(file, "// base\n");
  git("add", ".");
  git("commit", "-qm", "init");
  const bytes = 3 << 20;
  // Distribute the padding across all lines. A single oversized line changes tokenizer behavior.
  const count = 8192;
  const source = (extra: number) =>
    "// base\n" +
    Array.from({ length: count }, (_, i) => {
      const padding = 330 + Math.floor(extra / count) + (i < extra % count ? 1 : 0);
      return `pub const VALUE_${i}: &str = "${"x".repeat(padding)}";\n`;
    }).join("");
  writeFileSync(file, source(0));
  writeFileSync(file, source(bytes - git("diff", "HEAD").byteLength));
  expect(git("diff", "HEAD").byteLength).toBe(bytes);
  const command = [process.env.ADE_APP!, "--fake-agent"];
  seedIndex(home, [
    { id: "start", title: "Start", cwd: home, updated: 2, command },
    { id: "review", title: "Review", cwd: repo, updated: 1, command },
  ]);
  const app = await launch(home);
  const page = app.page;
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "start");
  for (const [phase, trigger, selector] of [
    ["overview", page.locator('[data-session="review"]'), '[data-slot="diff-review-file-body"]'],
    ["contents", page.getByRole("button", { name: "Load diff" }), '[data-slot="diff-review-hunk"]'],
  ] as const) {
    await trigger.scrollIntoViewIfNeeded();
    const box = await trigger.boundingBox();
    if (!box) throw new Error(`Missing benchmark trigger for ${phase}`);
    await trigger.evaluate((el, selector) => {
      el.addEventListener(
        "click",
        () => {
          const start = performance.now();
          let previous = start;
          let maxFrameGapMs = 0;
          let layoutMs: number | undefined;
          let followingFrameMs: number | undefined;
          let framesAfterLayout = 0;
          const tick = () => {
            const time = performance.now();
            maxFrameGapMs = Math.max(maxFrameGapMs, time - previous);
            previous = time;
            if (layoutMs === undefined) {
              const body = document.querySelector(selector);
              if (body && body.getBoundingClientRect().height > 0) layoutMs = performance.now() - start;
            } else {
              followingFrameMs ??= performance.now() - start;
              // Eager highlighting may block after the overview is already on screen.
              // Observe half a second of frames at 60 Hz before taking the next action.
              if (++framesAfterLayout === 30) {
                document.documentElement.dataset.diffBench = JSON.stringify({
                  layoutMs,
                  followingFrameMs,
                  maxFrameGapMs,
                  thirtyFramesMs: performance.now() - start,
                });
                return;
              }
            }
            requestAnimationFrame(tick);
          };
          requestAnimationFrame(tick);
        },
        { capture: true, once: true },
      );
      delete document.documentElement.dataset.diffBench;
    }, selector);
    // Locator actions can take an accessibility snapshot of the entire expanded diff.
    // Send a real pointer click and wait on the measurement without traversing the DOM.
    await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
    await page.waitForFunction(() => !!document.documentElement.dataset.diffBench, undefined, { timeout: 180000 });
    console.log("DIFF_3MIB", phase, await page.locator("html").getAttribute("data-diff-bench"));
  }
  await expect(page.locator('[data-slot="diff-review-hunk"]').first()).toContainText("pub const VALUE_0: &str");
  await expect(page.locator('[data-slot="diff-review-hunk"] span[style*="--shiki-light"]').first()).toBeVisible();
  await app.quit();
});
