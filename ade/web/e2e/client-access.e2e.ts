// Client access end to end (plans/ade-t3-evidence/client-access.md; HOST-01, HOST-03, HOST-04), on a home the test
// owns. The app is the built one and its listener is the real one, on 127.0.0.1 and a port the system picks. The
// "device" is this test: plain HTTP from Node to that port, with no browser profile, no route and no address of the
// computer's own. Sessions are seeded records, the only agent that runs is the app's own stand-in (`--fake-agent`),
// and nothing outside the test's home is read or written.
import { spawnSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { request as httpRequest } from "node:http";
import { connect } from "node:net";
import { networkInterfaces } from "node:os";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import type { ClientAccessView, PairingTicket_Serialize } from "../src/client-access-bindings";
import { expect, invoke, newHome, readIndex, seedIndex, test } from "./app";

/** The page's entry in the settings navigation, where T3 Code lists it (`settings-sections.ts`, id `access`). */
const PAGE = "Sharing & access";
const LOCAL = "127.0.0.1";

const view = (app: Page) => invoke(app, "client_access_view") as Promise<ClientAccessView>;

/** An answer of the API: `{"result": …}`, or `{"error": {"code", "message"}}` with the status that says why. */
type Answer = {
  status: number;
  headers: Record<string, string | string[] | undefined>;
  text: string;
  result: unknown;
  error: { code?: string; message?: string; scope?: string } | undefined;
};

/** One request to the listener, as a device that is no browser sends it. */
function send(
  port: number,
  method: string,
  path: string,
  options: { token?: string; body?: unknown; headers?: Record<string, string> } = {},
): Promise<Answer> {
  const body = options.body === undefined ? undefined : JSON.stringify(options.body);
  return new Promise((resolve, reject) => {
    const request = httpRequest(
      {
        host: LOCAL,
        port,
        method,
        path,
        agent: false,
        headers: {
          ...(body === undefined
            ? {}
            : { "Content-Type": "application/json", "Content-Length": Buffer.byteLength(body) }),
          ...(options.token ? { Authorization: `Bearer ${options.token}` } : {}),
          ...options.headers,
        },
      },
      (response) => {
        const chunks: Buffer[] = [];
        response.on("data", (chunk: Buffer) => chunks.push(chunk));
        response.on("end", () => {
          const text = Buffer.concat(chunks).toString("utf8");
          let json: { result?: unknown; error?: Answer["error"] } = {};
          try {
            json = JSON.parse(text) ?? {};
          } catch {
            // Not every answer is JSON: a page, or no body at all.
          }
          resolve({
            status: response.statusCode ?? 0,
            headers: response.headers,
            text,
            result: json.result,
            error: json.error,
          });
        });
      },
    );
    request.on("error", reject);
    request.end(body);
  });
}

/** Whether anything accepts a connection on `host:port`. */
function listening(host: string, port: number): Promise<boolean> {
  return new Promise((resolve) => {
    const socket = connect({ host, port });
    const done = (open: boolean) => {
      socket.destroy();
      resolve(open);
    };
    socket.setTimeout(1500, () => done(false));
    socket.once("connect", () => done(true));
    socket.once("error", () => done(false));
  });
}

/** This computer's addresses on its networks: the ones another device would use. */
function networkAddresses() {
  return Object.values(networkInterfaces())
    .flat()
    .filter((address) => address && !address.internal && address.family === "IPv4")
    .map((address) => address!.address);
}

/** An event stream held open: what it wrote so far, and whether the computer closed it. */
function events(port: number, token: string, query = "") {
  let text = "";
  let closed = false;
  const request = httpRequest({
    host: LOCAL,
    port,
    path: `/client/v1/events${query}`,
    agent: false,
    headers: { Authorization: `Bearer ${token}`, Accept: "text/event-stream" },
  });
  request.on("response", (response) => {
    response.on("data", (chunk: Buffer) => (text += chunk.toString("utf8")));
    response.on("end", () => (closed = true));
    response.on("close", () => (closed = true));
  });
  request.on("error", () => (closed = true));
  request.end();
  return { text: () => text, closed: () => closed, stop: () => request.destroy() };
}

/** Every file under `dir`, for "the code is written nowhere". */
function filesUnder(dir: string): string[] {
  if (!existsSync(dir)) return [];
  return readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const path = join(dir, entry.name);
    return entry.isDirectory() ? filesUnder(path) : entry.isFile() ? [path] : [];
  });
}

async function openSettings(page: Page) {
  await page.keyboard.press("ControlOrMeta+Comma");
  const settings = page.getByRole("region", { name: "Settings" });
  await settings
    .getByRole("navigation", { name: "Settings pages" })
    .getByRole("button", { name: PAGE, exact: true })
    .click();
  return settings.getByRole("region", { name: "Client access", exact: true });
}

test("it is off until the owner turns it on, says what that does first, and listens on this computer alone", async ({
  launch,
}) => {
  const home = newHome();
  const settingsFile = join(home, ".agents", "app", "client-access.json");
  seedIndex(home, [{ id: "a", title: "A", cwd: home, updated: 1, command: [] }]);
  const app = await launch(home);

  const before = await view(app.page);
  expect(before).toMatchObject({ enabled: false, running: false, port: 0, local: "", clients: [], pairings: [] });
  expect(existsSync(settingsFile), "nothing is written before the owner turns it on").toBe(false);

  const page = await openSettings(app.page);
  const access = page.getByRole("switch", { name: "Client access", exact: true });
  await expect(access).toHaveAttribute("aria-checked", "false");
  await expect(page.getByRole("button", { name: "Create link" })).toBeDisabled();
  await expect(page).toContainText("Turn client access on to pair a device.");

  // The switch asks first, and Cancel changes nothing.
  await access.click();
  const asking = app.page.getByRole("dialog", { name: "Turn on client access?" });
  await expect(asking).toContainText("Agent starts a server on this computer only (127.0.0.1)");
  await expect(asking).toContainText("Nothing on your network reaches it until you route an address to it");
  await asking.getByRole("button", { name: "Cancel" }).click();
  await expect(access).toHaveAttribute("aria-checked", "false");
  expect((await view(app.page)).running).toBe(false);

  await access.click();
  await app.page
    .getByRole("dialog", { name: "Turn on client access?" })
    .getByRole("button", { name: "Turn on" })
    .click();
  await expect(access).toHaveAttribute("aria-checked", "true");
  const on = await view(app.page);
  expect(on).toMatchObject({ enabled: true, running: true, problem: "" });
  expect(on.port).toBeGreaterThanOrEqual(1024);
  expect(on.local).toBe(`http://${LOCAL}:${on.port}`);
  await expect(page.getByRole("status")).toContainText(`Listening on ${on.local}`);
  expect(statSync(settingsFile).mode & 0o777, "the settings file is the owner's alone").toBe(0o600);

  // It answers on 127.0.0.1, and on no address of this computer's networks.
  expect((await send(on.port, "GET", "/client/v1/ping")).status).toBe(204);
  for (const address of networkAddresses()) {
    expect(await listening(address, on.port), `nothing listens on ${address}:${on.port}`).toBe(false);
  }
  // Under a name nobody declared it answers nothing, and without a pairing it gives nothing away.
  const misdirected = await send(on.port, "GET", "/client/v1/ping", {
    headers: { Host: `attacker.example:${on.port}` },
  });
  expect(misdirected.status).toBe(421);
  const unpaired = await send(on.port, "POST", "/client/v1/call/sessions", { body: {} });
  expect([unpaired.status, unpaired.error?.code]).toEqual([401, "unpaired"]);
  expect(unpaired.headers["access-control-allow-origin"]).toBeUndefined();
  // The page a device opens is the pairing page or the mobile client, never the app's own window.
  const landing = await send(on.port, "GET", "/pair");
  expect(landing.status).toBe(200);
  expect(String(landing.headers["content-security-policy"])).toContain("frame-ancestors 'none'");
  expect((await send(on.port, "GET", "/index.html")).status).toBe(404);

  // Turning it off asks too, says who disconnects, and closes the port with the click.
  await access.click();
  const stopping = app.page.getByRole("dialog", { name: "Turn off client access?" });
  await expect(stopping).toContainText("The server stops and its port closes.");
  await expect(stopping).toContainText("No device is connected now.");
  await stopping.getByRole("button", { name: "Turn off" }).click();
  await expect(access).toHaveAttribute("aria-checked", "false");
  expect(await listening(LOCAL, on.port), "the port is closed").toBe(false);
  expect(await view(app.page)).toMatchObject({ enabled: false, running: false, port: on.port });
  await app.quit();
});

test("a device pairs once with a code the owner made, does what its scopes allow, and is gone with the revoke", async ({
  launch,
}) => {
  const home = newHome();
  const store = join(home, ".agents", "app");
  seedIndex(home, [
    { id: "open", title: "Shared work", cwd: home, updated: 2, command: [] },
    // The in-memory private flag is never serialized. A saved launch command carries the privacy choice.
    { id: "secret", title: "Private work", cwd: home, updated: 1, command: ["agent", "serve", "--no-session"] },
  ]);
  const app = await launch(home);
  const on = (await invoke(app.page, "client_access_enable", { enabled: true })) as ClientAccessView;
  expect(on.running).toBe(true);
  const page = await openSettings(app.page);
  await expect(page).toContainText("No pairing links or paired devices.");

  // The owner makes a link for a device that may read and nothing else.
  await page.getByRole("button", { name: "Create link" }).click();
  const dialog = app.page.getByRole("dialog", { name: "Create pairing link" });
  await dialog.getByLabel("Client label (optional)").fill("Phone");
  await expect(dialog).toContainText("To change them later, revoke the device and pair it again.");
  await dialog.getByRole("button", { name: "Read only" }).click();
  await dialog.getByRole("checkbox", { name: "View diagnostics and usage" }).click();
  await dialog.getByRole("checkbox", { name: "Read files" }).click();
  await dialog.getByRole("button", { name: "Create link" }).click();
  const ticket = app.page.getByRole("dialog", { name: "Pair a device" });
  await expect(ticket.getByRole("img", { name: "Pairing link. Scan to open on another device" })).toBeVisible();
  await expect(ticket).toContainText(`${on.local}/pair#token=`);
  const waiting = (await view(app.page)).pairings;
  expect(waiting).toHaveLength(1);
  expect(waiting[0]).toMatchObject({ label: "Phone", scopes: ["orchestration:read"], address: on.local });
  expect(JSON.stringify(waiting), "the list of waiting links carries no code").not.toContain("token=");
  const made = (await invoke(app.page, "client_access_ticket", { id: waiting[0]!.id })) as PairingTicket_Serialize;
  const code = made.code.replaceAll("-", "");
  expect(code).toMatch(/^[2-9A-HJ-NP-Z]{12}$/);
  await expect(ticket).toContainText(made.code);
  expect(made.link).toBe(`${on.local}/pair#token=${code}`);

  // A wrong code pairs nothing; the right one pairs one device, once.
  const wrong = await send(on.port, "POST", "/client/v1/pair", { body: { code: "AAAAAAAAAAAA", bearer: true } });
  expect([wrong.status, wrong.error?.code]).toEqual([403, "invalid_code"]);
  const paired = await send(on.port, "POST", "/client/v1/pair", { body: { code, label: "Test device", bearer: true } });
  expect(paired.status).toBe(200);
  const token = (paired.result as { token: string }).token;
  expect(token).toMatch(/^[A-Za-z0-9_-]{43}$/);
  expect(paired.headers["set-cookie"], "a client that is no browser gets no cookie").toBeUndefined();
  const again = await send(on.port, "POST", "/client/v1/pair", { body: { code, bearer: true } });
  expect([again.status, again.error?.code]).toEqual([403, "invalid_code"]);
  await expect(ticket).toContainText("A device used this link and is paired. The code no longer works.");
  await expect(ticket).not.toContainText(made.code);
  await ticket.getByRole("button", { name: "Done" }).click();

  // The owner sees the device, with the name given to its link and what it may do.
  const row = page.getByRole("listitem").filter({ hasText: "Phone" });
  await expect(row).toContainText("View environment");
  await expect(row).not.toContainText("Operate tasks");

  // It reads what is shared, and a private session does not exist for it.
  const me = await send(on.port, "GET", "/client/v1/me", { token });
  expect((me.result as { client: unknown }).client).toMatchObject({ label: "Phone", scopes: ["orchestration:read"] });
  const sessions = await send(on.port, "POST", "/client/v1/call/sessions", { token, body: {} });
  expect(sessions.status).toBe(200);
  expect(JSON.stringify(sessions.result)).toContain("Shared work");
  expect(JSON.stringify(sessions.result)).not.toContain("Private work");
  const sidebar = await send(on.port, "POST", "/client/v1/call/sidebar", { token, body: {} });
  expect(sidebar.text).not.toContain("Private work");
  const shared = await send(on.port, "POST", "/client/v1/call/session_records", { token, body: { id: "open" } });
  expect(shared.status).toBe(200);
  const hidden = await send(on.port, "POST", "/client/v1/call/session_records", { token, body: { id: "secret" } });
  const missing = await send(on.port, "POST", "/client/v1/call/session_records", { token, body: { id: "no-such" } });
  expect([hidden.status, hidden.error?.code]).toEqual([404, "not_found"]);
  expect(
    hidden.error?.message?.replace("secret", "no-such"),
    "a private session answers as one that is not there",
  ).toBe(missing.error?.message);
  // What its scopes do not hold is refused, and what the app never offers a device does not exist.
  const operate = await send(on.port, "POST", "/client/v1/call/send_prompt", {
    token,
    body: { id: "open", text: "hi" },
  });
  expect([operate.status, operate.error?.code, operate.error?.scope]).toEqual([403, "scope", "orchestration:operate"]);
  const outside = await send(on.port, "POST", "/client/v1/call/term_open", { token, body: {} });
  expect([outside.status, outside.error?.code]).toEqual([404, "unknown_method"]);

  // A live stream ends with the revoke, and the token is refused from then on.
  const stream = events(on.port, token);
  await expect.poll(() => stream.text()).toContain("event: hello");
  await expect(row).toContainText("Connected now");
  await page.getByRole("button", { name: "Revoke Phone" }).click();
  await expect.poll(() => stream.closed(), { message: "the stream ends with the revoke" }).toBe(true);
  expect(stream.text()).toContain("event: revoked");
  expect(stream.text()).toMatch(/event: bye\ndata: \{"reason":"revoked"\}/);
  const after = await send(on.port, "GET", "/client/v1/me", { token });
  expect([after.status, after.error?.code]).toEqual([401, "revoked"]);
  await expect(page).toContainText("No pairing links or paired devices.");
  stream.stop();

  // Neither the code nor the token was written anywhere under the app's folder: not in its log, not in its settings.
  const kept = filesUnder(store);
  expect(kept).toContain(join(store, "client-access.json"));
  for (const file of kept) {
    if (statSync(file).size > 8 * 1024 * 1024) continue;
    const text = readFileSync(file, "latin1");
    expect(text.includes(code) || text.includes(made.code), `the pairing code is not in ${file}`).toBe(false);
    expect(text.includes(token), `the device's token is not in ${file}`).toBe(false);
  }
  await app.quit();
});

test("terminal access requires two owner decisions and turning it off cancels the link", async ({ launch }) => {
  const home = newHome();
  const app = await launch(home);
  await invoke(app.page, "client_access_enable", { enabled: true });
  const settings = await openSettings(app.page);
  const allow = settings.getByRole("button", { name: "Allow terminal pairing" });
  const create = settings.getByRole("button", { name: "Create terminal link" });
  await expect(create).toHaveCount(0);
  await allow.click();
  const confirm = app.page.getByRole("dialog", { name: "Allow terminal pairing?" });
  await confirm.getByRole("button", { name: "Cancel" }).click();
  expect((await view(app.page)).terminals).toBe(false);
  await allow.click();
  await confirm.getByRole("button", { name: "Allow terminal pairing" }).click();
  await create.click();
  const form = app.page.getByRole("dialog", { name: "Create terminal link" });
  const submit = form.getByRole("button", { name: "Create link", exact: true });
  await expect(submit).toBeDisabled();
  await form.getByRole("checkbox", { name: /run shell commands/ }).click();
  await submit.click();
  await app.page.getByRole("dialog", { name: "Pair a device" }).getByRole("button", { name: "Done" }).click();
  const waiting = (await view(app.page)).pairings;
  expect(waiting).toHaveLength(1);
  expect(waiting[0]!.scopes).toEqual(["orchestration:read", "terminal:operate"]);
  await settings.getByRole("button", { name: "Turn off terminal access" }).click();
  await app.page
    .getByRole("dialog", { name: "Turn off terminal access?" })
    .getByRole("button", { name: "Turn off" })
    .click();
  await expect(create).toHaveCount(0);
  expect(await view(app.page)).toMatchObject({ terminals: false, pairings: [], clients: [] });
  await app.quit();
});

test("HOST-02: MagicDNS suggests only this computer’s address, with no change until Add address", async ({
  launch,
}) => {
  test.skip(process.platform === "win32", "The fake Tailscale CLI is a shell script.");
  const home = newHome();
  seedIndex(home, [{ id: "a", title: "A", cwd: home, updated: 1, command: [] }]);
  const status = join(home, "status.json");
  writeFileSync(status, JSON.stringify({ BackendState: "Stopped" }));
  writeFileSync(
    join(home, "tailscale"),
    `#!/bin/sh
echo "$*" >> "$HOME/requests"
[ "$*" = "status --json --peers=false" ] || exit 1
cat "$HOME/status.json"
`,
    { mode: 0o755 },
  );
  const app = await launch(home, { PATH: home + ":/usr/bin:/bin" }, { inheritEnv: false });
  const page = await openSettings(app.page);
  const suggest = page.getByRole("button", { name: "Find Tailscale HTTPS address" });
  await suggest.click();
  await expect(page.getByRole("alert")).toContainText("Start Tailscale and sign in");
  writeFileSync(status, JSON.stringify({ BackendState: "Running", Self: { DNSName: "agent-e2e.example.ts.net." } }));
  await suggest.click();
  const address = "https://agent-e2e.example.ts.net";
  await expect(page.getByLabel("Address", { exact: true })).toHaveValue(address);
  await expect(suggest).toBeDisabled();
  expect(await view(app.page)).toMatchObject({ enabled: false, addresses: [], clients: [], pairings: [] });
  expect(readFileSync(join(home, "requests"), "utf8").trim().split("\n")).toEqual([
    "status --json --peers=false",
    "status --json --peers=false",
  ]);
  await page.getByRole("button", { name: "Add address" }).click();
  await expect(page.getByRole("list", { name: "Addresses" })).toContainText(address);
  expect(await view(app.page)).toMatchObject({ enabled: false, running: false, clients: [], pairings: [] });
  await app.quit();
});

test("a new port and a removed address are asked about first, and what the owner declares is what answers", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [{ id: "a", title: "A", cwd: home, updated: 1, command: [] }]);
  const app = await launch(home);
  const on = (await invoke(app.page, "client_access_enable", { enabled: true })) as ClientAccessView;
  const page = await openSettings(app.page);
  const declared = "https://agent-e2e.example.ts.net";

  // An address the owner declares answers; before that the same name is refused.
  const named = { headers: { Host: "agent-e2e.example.ts.net" } };
  expect((await send(on.port, "GET", "/client/v1/ping", named)).status).toBe(421);
  await page.getByLabel("Address", { exact: true }).fill(declared);
  await page.getByRole("button", { name: "Add address" }).click();
  const addresses = page.getByRole("list", { name: "Addresses" });
  await expect(addresses).toContainText(declared);
  await expect(addresses).toContainText("HTTPS");
  expect((await send(on.port, "GET", "/client/v1/ping", named)).status).toBe(204);
  // What is no address of a computer is refused in the app's words and adds nothing.
  await page.getByLabel("Address", { exact: true }).fill("javascript:alert(1)");
  await page.getByRole("button", { name: "Add address" }).click();
  await expect(page.getByRole("alert").first()).toBeVisible();
  expect((await view(app.page)).addresses.map((address) => address.origin)).toEqual([declared]);

  await page.getByRole("button", { name: `Remove ${declared}` }).click();
  const removing = app.page.getByRole("dialog", { name: "Remove this address?" });
  await expect(removing).toContainText(`Requests to ${declared} are refused from now on.`);
  await removing.getByRole("button", { name: "Remove", exact: true }).click();
  await expect(page).toContainText("No address yet");
  expect((await send(on.port, "GET", "/client/v1/ping", named)).status).toBe(421);

  // A port that is in use is refused and the server stays where it was; a free one moves it.
  await page.getByLabel("Port", { exact: true }).fill("80");
  await page.getByRole("button", { name: "Change port" }).click();
  await expect(page).toContainText("Choose a port from 1024 to 65535.");
  const taken = await import("node:net").then(
    ({ createServer }) =>
      new Promise<{ port: number; close: () => void }>((resolve) => {
        const server = createServer();
        server.listen(0, LOCAL, () =>
          resolve({ port: (server.address() as { port: number }).port, close: () => server.close() }),
        );
      }),
  );
  await page.getByLabel("Port", { exact: true }).fill(String(taken.port));
  await page.getByRole("button", { name: "Change port" }).click();
  const moving = app.page.getByRole("dialog", { name: "Change the port?" });
  await expect(moving).toContainText(`The server restarts on port ${taken.port}.`);
  await moving.getByRole("button", { name: "Restart on the new port" }).click();
  await expect(moving.getByRole("alert")).toContainText(`It still runs on port ${on.port}.`);
  await moving.getByRole("button", { name: "Cancel" }).click();
  expect((await send(on.port, "GET", "/client/v1/ping")).status).toBe(204);
  taken.close();
  await expect.poll(() => listening(LOCAL, taken.port)).toBe(false);

  await page.getByLabel("Port", { exact: true }).fill(String(taken.port));
  await page.getByRole("button", { name: "Change port" }).click();
  await app.page
    .getByRole("dialog", { name: "Change the port?" })
    .getByRole("button", { name: "Restart on the new port" })
    .click();
  await expect(page.getByRole("status")).toContainText(`Listening on http://${LOCAL}:${taken.port}`);
  expect((await send(taken.port, "GET", "/client/v1/ping")).status).toBe(204);
  expect(await listening(LOCAL, on.port), "the old port is closed").toBe(false);
  await app.quit();
});

test("a device that may operate sends a prompt and follows its turn, and runs nothing the owner did not install", async ({
  launch,
}) => {
  const home = newHome();
  const fakeAgent = [process.env.ADE_APP!, "--fake-agent"];
  seedIndex(home, [{ id: "work", title: "Work", cwd: home, updated: 1, command: fakeAgent }]);
  const app = await launch(home, { ADE_FAKE_CHUNKS: "3", ADE_FAKE_RATE: "1000" });
  const on = (await invoke(app.page, "client_access_enable", { enabled: true })) as ClientAccessView;
  const made = (await invoke(app.page, "client_access_pair", {
    label: "Tablet",
    scopes: ["orchestration:read", "orchestration:operate"],
    address: null,
  })) as PairingTicket_Serialize;
  const paired = await send(on.port, "POST", "/client/v1/pair", {
    body: { code: made.code, label: "Test tablet", bearer: true },
  });
  expect(paired.status).toBe(200);
  const token = (paired.result as { token: string }).token;
  const call = (method: string, body: unknown) => send(on.port, "POST", `/client/v1/call/${method}`, { token, body });
  // The index keeps one record per change, so the ids tell the sessions.
  const sessions = () => new Set(readIndex(home).map((record) => record.id)).size;
  const sessionsBefore = sessions();

  // No program of the device's choosing runs: not as a new session, and not as another agent for a session it sees.
  const ran = join(home, "ran-by-the-device");
  const shell = ["/bin/sh", "-c", `touch ${ran}`];
  const started = await call("start_session", { command: shell, cwd: home });
  expect([started.status, started.error?.code]).toEqual([409, "conflict"]);
  expect(started.error?.message).toContain("not an agent installed on this computer");
  // Nor does one the app itself runs in this test: a device names only what the app lists as installed.
  const unlisted = await call("start_session", { command: fakeAgent, cwd: home });
  expect([unlisted.status, unlisted.error?.code]).toEqual([409, "conflict"]);
  const switched = await call("switch_agent", { id: "work", command: shell });
  expect([switched.status, switched.error?.code]).toEqual([409, "conflict"]);
  expect(switched.error?.message).toContain("Nothing was changed");
  // A folder that is no project of the app's is not opened, and nothing but a command and a folder is taken.
  const elsewhere = await call("start_session", { cwd: "/" });
  expect([elsewhere.status, elsewhere.error?.code]).toEqual([409, "conflict"]);
  expect(elsewhere.error?.message).toContain("not a project in Agent");
  const more = await call("start_session", { cwd: home, env: { PATH: "/tmp" } });
  expect([more.status, more.error?.code]).toEqual([400, "invalid"]);
  // A session command and a wider workspace stay at the computer.
  for (const action of ["command", "workspace_paths"]) {
    const refused = await call("session_action", { id: "work", action, text: "/permissions full" });
    expect([refused.status, refused.error?.message], action).toEqual([
      409,
      "This works only on the computer. Open Agent there to do it.",
    ]);
  }
  expect(existsSync(ran), "nothing the device named was run").toBe(false);
  expect(sessions(), "and no session was made").toBe(sessionsBefore);

  // Its prompt runs a turn of the session's own agent, and the stream it follows carries the turn to its end.
  const stream = events(on.port, token, "?sessions=work");
  await expect.poll(() => stream.text()).toContain("event: hello");
  const key = "e2e-prompt-0001";
  const prompt = "hello from the tablet";
  const sent = await call("send_prompt", { id: "work", text: prompt, attachments: [], key });
  expect([sent.status, sent.error]).toEqual([200, undefined]);
  await expect.poll(() => stream.text(), { timeout: 30_000 }).toContain("event: updates");
  await expect
    .poll(() => stream.text(), { timeout: 30_000, message: "the device hears how its own prompt ended" })
    .toMatch(new RegExp(`event: prompt\\ndata: \\{[^\\n]*"key":"${key}"[^\\n]*"state":"done"`));
  expect((await call("prompt_status", { key })).result).toMatchObject({ key, session: "work", state: "done" });
  /** How often the transcript holds the prompt as something the user sent. */
  const promptsKept = async () => {
    const records = await call("session_records", { id: "work" });
    expect(records.status).toBe(200);
    const transcript = (records.result as { records: { event: { type?: string; text?: string } }[] }).records;
    return transcript.filter((record) => record.event.type === "user" && record.event.text === prompt).length;
  };
  const kept = await promptsKept();
  expect(kept, "the prompt is in the session's transcript").toBeGreaterThanOrEqual(1);
  // The same prompt sent again under its key, as after a lost answer, is not a second turn.
  const twice = await call("send_prompt", { id: "work", text: prompt, attachments: [], key });
  expect(twice.status).toBe(200);
  await new Promise((resolve) => setTimeout(resolve, 1500));
  expect(await promptsKept(), "one key, one turn").toBe(kept);
  expect((await call("prompt_status", { key })).result).toMatchObject({ key, session: "work", state: "done" });
  stream.stop();
  await app.quit();
});

test("HOST-04: the desktop CLI lists only metadata and revokes a waiting link and a live session", async ({
  launch,
}) => {
  test.skip(process.platform === "win32", "Client access management over a user-owned Unix socket");
  const home = newHome();
  seedIndex(home, [{ id: "local", title: "Test", cwd: home, updated: 1, command: [] }]);
  const app = await launch(home);
  const on = (await invoke(app.page, "client_access_enable", { enabled: true })) as ClientAccessView;
  const pair = () =>
    invoke(app.page, "client_access_pair", {
      label: "Phone",
      scopes: ["orchestration:read"],
      address: null,
    }) as Promise<PairingTicket_Serialize>;
  const env = { HOME: home, CFFIXED_USER_HOME: home, TMPDIR: join(home, "tmp"), PATH: process.env.PATH };
  const cli = (...args: string[]) => {
    const result = spawnSync(process.env.ADE_APP!, ["auth", ...args], { env, encoding: "utf8", timeout: 10_000 });
    expect(result.status, result.stderr).toBe(0);
    return JSON.parse(result.stdout);
  };
  const waiting = await pair();
  const links = cli("pairing", "list");
  expect(links).toEqual([expect.objectContaining({ label: "Phone", scopes: ["orchestration:read"] })]);
  expect(JSON.stringify(links)).not.toContain(waiting.code);
  expect(JSON.stringify(links)).not.toContain("token=");
  expect(cli("pairing", "revoke", links[0].id)).toEqual({ revoked: links[0].id });
  expect((await view(app.page)).pairings).toEqual([]);
  const cancelled = await send(on.port, "POST", "/client/v1/pair", { body: { code: waiting.code, bearer: true } });
  expect(cancelled.status).toBe(403);
  const next = await pair();
  const paired = await send(on.port, "POST", "/client/v1/pair", {
    body: { code: next.code, label: "Test phone", bearer: true },
  });
  expect(paired.status).toBe(200);
  const token = (paired.result as { token: string }).token;
  const sessions = cli("session", "list");
  expect(sessions).toEqual([expect.objectContaining({ label: "Phone", scopes: ["orchestration:read"] })]);
  expect(JSON.stringify(sessions)).not.toContain(token);
  const id = sessions[0].id;
  const remote = spawnSync(process.env.ADE_APP!, ["auth", "session", "revoke", id], {
    env: { ...env, SSH_TTY: "/dev/ttys001" },
    timeout: 10_000,
  });
  expect(remote.status).toBe(1);
  const stream = events(on.port, token);
  await expect.poll(() => stream.text()).toContain("event: hello");
  expect(cli("session", "revoke", id)).toEqual({ revoked: id });
  await expect.poll(() => stream.closed()).toBe(true);
  expect(stream.text()).toContain("event: revoked");
  expect((await send(on.port, "GET", "/client/v1/me", { token })).status).toBe(401);
  expect(cli("session", "list")).toEqual([]);
  stream.stop();
  await app.quit();
});

test("HOST-03: local pair requests owner review, refuses SSH and never prints a code", async ({ launch }) => {
  test.skip(process.platform === "win32", "The owner command uses a user-owned Unix socket.");
  const home = newHome();
  seedIndex(home, [{ id: "a", title: "A", cwd: home, updated: 1, command: [] }]);
  const app = await launch(home);
  const env = { HOME: home, CFFIXED_USER_HOME: home, TMPDIR: join(home, "tmp"), PATH: process.env.PATH };
  const run = (args: string[], extra: Record<string, string> = {}) =>
    spawnSync(process.env.ADE_APP!, ["pair", ...args], { env: { ...env, ...extra }, encoding: "utf8", timeout: 10000 });
  expect(run([]).status).toBe(1);
  const on = (await invoke(app.page, "client_access_enable", { enabled: true })) as ClientAccessView;
  expect(on.running).toBe(true);
  for (const ssh of ["SSH_TTY", "SSH_CONNECTION"]) {
    const denied = run([], { [ssh]: "test" });
    expect(denied.status).toBe(1);
    expect(denied.stderr).toContain("Run this command on the computer running Agent.");
  }
  expect(run(["--scope", "terminal:operate"]).status).toBe(1);
  expect(run(["--address", "https://unlisted.example"]).status).toBe(1);
  const form = app.page.getByRole("dialog", { name: "Review pairing request" });
  await expect(form).toHaveCount(0);
  const requested = run(["--label", "Only this tablet", "--scope", "filesystem:read"]);
  expect(requested.status, requested.stderr).toBe(0);
  expect(JSON.parse(requested.stdout)).toMatchObject({ requested: true });
  await expect(form.getByLabel("Client label (optional)")).toHaveValue("Only this tablet");
  await expect(form.getByRole("checkbox", { name: "Read files" })).toBeChecked();
  await expect(form.getByRole("checkbox", { name: "Operate tasks" })).not.toBeChecked();
  const confirm = form.getByRole("checkbox", { name: /I requested this pairing/ });
  const create = form.getByRole("button", { name: "Create link" });
  await expect(create).toBeDisabled();
  expect((await view(app.page)).pairings).toHaveLength(0);
  await confirm.click();
  await expect(create).toBeEnabled();
  await form.getByRole("checkbox", { name: "Read files" }).click();
  await expect(create).toBeDisabled();
  await confirm.click();
  await create.click();
  const ticket = app.page.getByRole("dialog", { name: "Pair a device" });
  await expect(ticket.getByRole("img", { name: "Pairing link. Scan to open on another device" })).toBeVisible();
  const waiting = (await view(app.page)).pairings;
  expect(waiting).toEqual([expect.objectContaining({ label: "Only this tablet", scopes: ["orchestration:read"] })]);
  const made = (await invoke(app.page, "client_access_ticket", { id: waiting[0]!.id })) as PairingTicket_Serialize;
  for (const privateText of [made.link, made.code, made.code.replaceAll("-", ""), "token="])
    expect((requested.stdout + requested.stderr).includes(privateText)).toBe(false);
  await ticket.getByRole("button", { name: "Done" }).click();
  expect(run([]).status).toBe(0);
  await form.getByRole("button", { name: "Cancel" }).click();
  expect((await view(app.page)).pairings).toHaveLength(1);
  await app.quit();
});
