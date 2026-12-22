import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, newHome, seedIndex, test } from "./app";
import { serve } from "./browser-helpers";

for (const [value, spaced] of [
  [undefined, false],
  ["", false],
  ["/opt/bin/my-browser", false],
  [undefined, true],
] as const) {
  test(`TERM-07: shell receives BROWSER ${JSON.stringify(value)} and explicit fish query flags (spaced home ${spaced})`, async ({
    launch,
  }) => {
    test.skip(process.platform === "win32", "Uses a POSIX login shell");
    const home = spaced ? join(newHome(), "data dir") : newHome();
    if (spaced) mkdirSync(home);
    const script = join(home, "shell");
    writeFileSync(script, '#!/bin/sh\nprintf "%s\\n%s" "${BROWSER-absent}" "$fish_features" > flags\nexec /bin/sh\n', {
      mode: 0o700,
    });
    seedIndex(home, [{ id: "shell", title: "Test shell", cwd: home, updated: 1, command: [] }]);
    const app = await launch(
      home,
      {
        SHELL: "/bin/sh",
        T3CODE_TERMINAL_SHELL: script,
        fish_features: "qmark-noglob,query-term",
        ...(value === undefined ? {} : { BROWSER: value }),
      },
      { inheritEnv: false },
    );
    await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "shell");
    await app.page.keyboard.press("ControlOrMeta+j");
    const file = join(home, "flags");
    const expected = process.platform === "linux" && !spaced ? join(home, ".agents/app/bin/ade-browser") : "absent";
    await expect
      .poll(() => existsSync(file) && readFileSync(file, "utf8"))
      .toBe(`${value ?? expected}\nqmark-noglob,query-term`);
    expect(await app.quit()).toBe(0);
  });
}

test("TERM-07: the browser handoff reaches a fresh built-in tab of its terminal", async ({ launch }) => {
  test.skip(process.platform === "win32", "Uses a POSIX login shell and the Unix socket");
  const home = newHome();
  const server = await serve(home, { "/terminal": "<title>Terminal browser</title>" });
  try {
    const url = `http://127.0.0.1:${server.port}/terminal?one=1&two=2`;
    const script = join(home, "shell");
    // macOS never gets a BROWSER override. Exercise the same socket protocol from a real PTY there.
    writeFileSync(
      script,
      '#!/bin/sh\nif [ -n "$BROWSER" ]; then "$BROWSER" "$TEST_URL"; else "$TEST_NODE" handoff.cjs; fi\nexec /bin/sh\n',
      { mode: 0o700 },
    );
    writeFileSync(
      join(home, "handoff.cjs"),
      `const { AGENT_SOCKET, AGENT_TERMINAL_ID, AGENT_ACTIVITY_TOKEN, TEST_URL } = process.env;
      const socket = require("node:net").connect(AGENT_SOCKET, () => {
        socket.write(JSON.stringify({ kind: "browser", terminal: AGENT_TERMINAL_ID, token: AGENT_ACTIVITY_TOKEN, url: TEST_URL }) + "\\n");
      });
      socket.on("data", () => socket.end());`,
    );
    seedIndex(home, [{ id: "shell", title: "Test shell", cwd: home, updated: 1, command: [] }]);
    const app = await launch(
      home,
      { SHELL: "/bin/sh", T3CODE_TERMINAL_SHELL: script, TEST_URL: url, TEST_NODE: process.execPath },
      { inheritEnv: false },
    );
    await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "shell");
    await app.page.evaluate(() => {
      const key = "agent.browser.device.v1";
      localStorage.setItem(key, JSON.stringify({ version: 1, openLinksIn: "builtin" }));
      window.dispatchEvent(new StorageEvent("storage", { key }));
    });
    await app.page.keyboard.press("ControlOrMeta+j");
    await expect(app.page.locator('[data-tab^="browser:"]')).toHaveCount(1);
    await expect(app.page.locator("[data-browser-tab]:visible")).toHaveAttribute("data-browser-location", url);
    expect(await app.quit()).toBe(0);
  } finally {
    server.child.kill();
  }
});
