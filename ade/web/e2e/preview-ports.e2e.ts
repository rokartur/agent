import { serve, openBrowser } from "./browser-helpers";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, newHome, seedIndex, seedSession, test } from "./app";

test("WEB-13 / NAV-13: open a remote link, manage the forward and revoke it", async ({ launch }) => {
  test.skip(process.platform === "win32", "The SSH transport fixture is a POSIX executable.");
  const home = newHome(),
    cwd = join(home, "project"),
    bin = join(home, "bin");
  mkdirSync(bin);
  mkdirSync(cwd);
  // Only ssh's stdio endpoint is substituted. CEF, the application and its TCP listener are real.
  writeFileSync(
    join(bin, "ssh"),
    `#!/bin/sh
case "$*" in
  *"-G localhost"*) echo "userknownhostsfile $HOME/.ssh/known_hosts"; exit 0 ;;
  *"StrictHostKeyChecking=yes"*"-W 127.0.0.1:6789 -- orchard.invalid") ;;
  *) exit 1 ;;
esac
IFS= read -r request || exit 1
while IFS= read -r header; do [ "$header" = "$(printf '\\r')" ] && break; done
printf '%s\\n' "$request" >>"$HOME/preview-requests"
printf 'HTTP/1.1 200 OK\\r\\nConnection: close\\r\\nContent-Type: text/html\\r\\nContent-Length: 7\\r\\n\\r\\nOrchard'
`,
    { mode: 0o755 },
  );
  writeFileSync(join(bin, "agent"), "#!/bin/sh\nexit 1\n", { mode: 0o755 });
  const id = "remote",
    url = "http://localhost:6789/pear?color=green";
  seedIndex(home, [
    {
      id,
      title: "Remote",
      command: [join(bin, "agent"), "serve", "--on", "ssh:orchard.invalid"],
      cwd,
      project: cwd,
      remote_cwd: "/fruit",
      updated: 1,
    },
  ]);
  seedSession(home, id, [
    { seq: 0, at: 1, event: { type: "user", text: "Look", attachments: [] } },
    { seq: 1, at: 2, event: { type: "turn_start" } },
    { seq: 2, at: 3, event: { type: "agent_text", text: "[Orchard](" + url + ")" } },
    { seq: 3, at: 4, event: { type: "turn_end", stop_reason: "end_turn", tokens: null } },
    { seq: 4, at: 5, event: { type: "handoff", from: "local", to: "ssh:orchard.invalid" } },
  ]);
  const app = await launch(home, { PATH: bin + ":/usr/bin:/bin:/usr/sbin:/sbin" });
  const { page } = app;
  const forward = (action: string, port?: number) =>
    invoke(page, "browser_forward", { id, action, port }) as Promise<{
      items: { port: number; local: number }[];
      reason: string | null;
    }>;
  try {
    const chat = page.getByTestId("chat");
    await expect(chat).toHaveAttribute("data-thread", id);
    await expect(forward("start", 6789)).rejects.toThrow(/SSH route/);
    await invoke(page, "environment_add_route", {
      route: { kind: "ssh", target: "orchard.invalid" },
      label: "Orchard",
    });
    const hasSwitch = async (project: string | null) => {
      const view = (await invoke(page, "settings_view", { project })) as { pages: { fields: { path: string[] }[] }[] };
      return view.pages.some((section) => section.fields.some((field) => field.path[0] === "enablePreviewTunnel"));
    };
    expect(await hasSwitch(null)).toBe(true);
    expect(await hasSwitch(cwd)).toBe(false);
    await expect(
      invoke(page, "set_setting", { project: cwd, path: ["enablePreviewTunnel"], value: true }),
    ).rejects.toThrow(/device settings/);
    await expect(
      invoke(page, "set_setting_text", { project: null, path: ["enablePreviewTunnel"], typed: "true" }),
    ).rejects.toThrow(/device settings/);
    expect(await forward("list")).toEqual({ items: [], reason: null });
    await chat.locator('a[href="' + url + '"]').click({ modifiers: ["ControlOrMeta"], timeout: 5000 });
    const dialog = page.getByRole("dialog", { name: "Forwarded ports" });
    await expect(dialog.getByRole("spinbutton")).toHaveValue("6789");
    await dialog.getByRole("button", { name: "Forward and open" }).click();
    await expect(dialog).toHaveCount(0);
    const state = await forward("list");
    expect(state.items).toHaveLength(1);
    expect(await forward("start", 6789)).toEqual(state);
    const base = "http://127.0.0.1:" + state.items[0]!.local;
    await expect(page.getByRole("textbox", { name: "Address" })).toHaveValue(base + "/pear?color=green");
    await expect
      .poll(() => {
        try {
          return readFileSync(join(home, "preview-requests"), "utf8");
        } catch {
          return "";
        }
      })
      .toContain("GET /pear?color=green HTTP/");
    expect(await (await fetch(base + "/")).text()).toBe("Orchard");
    await page.keyboard.press("ControlOrMeta+k");
    const palette = page.getByRole("dialog", { name: "Command palette" });
    await expect(palette.getByRole("option", { name: /Open localhost:6789/ })).toBeVisible();
    await palette.getByPlaceholder("Run a command...").fill("Forwarded ports");
    await palette
      .getByRole("option", { name: /^Forwarded ports/ })
      .first()
      .click({ timeout: 4000 });
    await dialog.getByRole("button", { name: /Stop/ }).click({ timeout: 4000 });
    await expect.poll(async () => (await forward("list")).items).toEqual([]);
    await expect(fetch(base)).rejects.toThrow();
    const restarted = await forward("start", 6789);
    await invoke(page, "set_setting", { project: null, path: ["enablePreviewTunnel"], value: false });
    await expect(fetch("http://127.0.0.1:" + restarted.items[0]!.local)).rejects.toThrow();
    expect((await forward("list")).items).toEqual([]);
    await expect(forward("start", 6789)).rejects.toThrow(/Preview tunnels are off\. Turn them on in Settings\./);
  } finally {
    await app.quit();
  }
});

test("WEB-13: worktree discovery can be disabled independently of forwarding", async ({ launch }) => {
  test.skip(process.platform === "win32", "Worktree process discovery relies on lsof.");
  const home = newHome(),
    cwd = join(home, "worktree");
  mkdirSync(cwd);
  seedIndex(home, [{ id: "web", title: "Website", cwd, command: [process.env.ADE_APP!, "--fake-agent"], updated: 1 }]);
  const server = await serve(cwd, { "/": "<title>Local page</title>" });
  try {
    for (const enabled of ["1", "0"]) {
      const app = await launch(home, { T3CODE_PORT_DISCOVERY: enabled });
      try {
        const { page } = app;
        const status = page.getByRole("button", { name: "Local servers in this worktree" });
        const tab = await openBrowser(page);
        const card = tab.getByRole("button", { name: new RegExp("^localhost:" + server.port + " · ") });
        if (enabled === "1") {
          await expect(card).toBeVisible({ timeout: 10000 });
          await expect(status).toHaveText(":" + server.port);
        } else {
          expect(await invoke(page, "browser_servers", { id: "web" })).toEqual([]);
          await expect(status).toHaveCount(0);
          await expect(card).toHaveCount(0);
        }
      } finally {
        await app.quit();
      }
    }
  } finally {
    server.child.kill();
  }
});
