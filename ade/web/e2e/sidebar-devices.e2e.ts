// The sidebar's order and filing between the app's window and two paired devices (BAR-24, BAR-33). The app is the
// built one and its client access listener is the real one, on 127.0.0.1. Each device is a Chromium of its own, as a
// phone, on the page that listener serves; it goes offline as a browser does. Seeded sessions, no agent and no
// network beyond this computer.
import { chromium, devices, type Browser, type BrowserContext, type Page } from "@playwright/test";
import type { ClientAccessView, PairingTicket_Serialize } from "../src/client-access-bindings";
import { expect, invoke, newHome, seedIndex, test, type Launch } from "./app";
import { byAttention, dragRow, lastRecord, listed, session, sidebarOf, unfold } from "./sidebar-helpers";

const phones: Browser[] = [];
test.afterEach(async () => {
  for (const phone of phones.splice(0)) await phone.close();
});

type Paired = { page: Page; context: BrowserContext };

/** Pairs a new phone through a link the owner made, and opens its session list. */
async function pairPhone(app: Page, label: string): Promise<Paired> {
  const on = (await invoke(app, "client_access_view")) as ClientAccessView;
  const ticket = (await invoke(app, "client_access_pair", {
    label,
    scopes: ["orchestration:read", "orchestration:operate"],
    address: on.local,
  })) as PairingTicket_Serialize;
  const phone = await chromium.launch({ executablePath: process.env.MOBILE_E2E_CHROMIUM || undefined });
  phones.push(phone);
  const context = await phone.newContext({ ...devices["Pixel 7"] });
  const page = await context.newPage();
  await page.goto(ticket.link);
  await page.getByRole("button", { name: "Pair", exact: true }).click();
  await page.getByRole("button", { name: "Continue" }).click();
  await expect(page.getByRole("region", { name: "Active" })).toBeVisible();
  return { page, context };
}

async function start(launch: Launch, records: (home: string) => unknown[]) {
  const home = newHome();
  seedIndex(home, records(home));
  const app = await launch(home);
  await byAttention(app.page);
  await invoke(app.page, "client_access_enable", { enabled: true });
  return { home, app };
}

/** The rows of a section on the phone, top to bottom. */
const onPhone = ({ page }: Paired, section: string) =>
  page
    .getByRole("region", { name: section, exact: true })
    .locator(".m-row-title")
    .evaluateAll((titles) => titles.map((title) => title.textContent!.toLowerCase()));

/** The rows of a section in the app's window, top to bottom. */
const inWindow = (page: Page, section: string) =>
  page
    .locator(`[data-session][data-section="${section}"]`)
    .evaluateAll((rows) => rows.map((row) => row.getAttribute("data-session")));

const sheet = async ({ page }: Paired, id: string) => {
  await page.getByRole("button", { name: `Actions for ${id.toUpperCase()}`, exact: true }).click();
  return page.getByRole("dialog", { name: id.toUpperCase() });
};
const act = async (phone: Paired, id: string, action: string) =>
  (await sheet(phone, id)).getByRole("button", { name: action, exact: true }).click();

/** Waits for the notice of a change made on the phone: the computer has the change a moment before. */
const noticed = ({ page }: Paired, id: string, done: string) =>
  expect(
    page
      .locator("section[aria-live=polite] li", { hasText: done })
      .filter({ has: page.getByText(id.toUpperCase(), { exact: true }) })
      .first(),
  ).toBeVisible();
const undoByKey = async (phone: Paired, id: string, done: string) => {
  await noticed(phone, id, done);
  await phone.page.keyboard.press("ControlOrMeta+z");
};

/** A call as the phone's page makes it, with its own pairing. */
const call = ({ page }: Paired, command: string, args: Record<string, unknown>) =>
  page.evaluate(
    ([command, args]) =>
      (
        window as unknown as { __TAURI_INTERNALS__: { invoke: (command: string, args: unknown) => Promise<unknown> } }
      ).__TAURI_INTERNALS__.invoke(command, args),
    [command, args] as const,
  );

test("an order made on one device shows on the others, and two at once end in one order (BAR-24)", async ({
  launch,
}) => {
  const pinned = ["p1", "p2", "p3", "p4"];
  const active = ["a1", "a2", "a3", "a4"];
  const { home, app } = await start(launch, (cwd) => [
    ...pinned.map((id, index) => session(cwd, id, 20 - index, { section: "pinned" })),
    ...active.map((id, index) => session(cwd, id, 10 - index)),
  ]);
  const one = await pairPhone(app.page, "One");
  const two = await pairPhone(app.page, "Two");
  const everywhere = async (section: "pinned" | "active", order: string[]) => {
    const title = section === "pinned" ? "Pinned" : "Active";
    // Well inside the list's own minute: the change is announced, not found by polling.
    await expect.poll(() => inWindow(app.page, section), { timeout: 8_000 }).toEqual(order);
    for (const phone of [one, two]) await expect.poll(() => onPhone(phone, title), { timeout: 8_000 }).toEqual(order);
  };
  await everywhere("pinned", pinned);
  await everywhere("active", active);

  // One phone moves a pinned thread down, the other an active one up: the window and the other phone follow.
  await act(one, "p1", "Move down");
  await everywhere("pinned", ["p2", "p1", "p3", "p4"]);
  await act(two, "a3", "Move up");
  await everywhere("active", ["a1", "a3", "a2", "a4"]);
  const first = await sheet(one, "p2");
  await expect(first.getByRole("button", { name: "Move up", exact: true })).toBeDisabled();
  await one.page.keyboard.press("Escape");

  // A drag in the window reaches both phones.
  await dragRow(app.page, app.page.locator('[data-session="p4"]'), app.page.locator('[data-session="p2"]'));
  await everywhere("pinned", ["p4", "p2", "p1", "p3"]);
  await dragRow(app.page, app.page.locator('[data-session="a4"]'), app.page.locator('[data-session="a1"]'));
  await everywhere("active", ["a4", "a1", "a3", "a2"]);

  // Both phones move a thread in the same moment, in both sections.
  const [sheetOne, sheetTwo] = await Promise.all([sheet(one, "p3"), sheet(two, "p4")]);
  await Promise.all([
    sheetOne.getByRole("button", { name: "Move up", exact: true }).click(),
    sheetTwo.getByRole("button", { name: "Move down", exact: true }).click(),
  ]);
  // Both moves count whichever came first: 3 stands above 1, and 4 below 2.
  await everywhere("pinned", ["p2", "p4", "p3", "p1"]);

  // A burst from both phones and the window at once: every list ends the same, with every thread once.
  const beside = (rows: string[], from: string, phone: Paired) =>
    rows.flatMap((id, index) =>
      rows
        .filter((other) => other !== id)
        .map((target) => call(phone, "drop_session", { dragged: id, target, after: index % 2 === 0, from })),
    );
  await Promise.all([
    ...beside(pinned, "pinned", one),
    ...beside([...pinned].reverse(), "pinned", two),
    ...beside(active, "active", two),
    ...beside([...active].reverse(), "active", one),
    invoke(app.page, "drop_session", { dragged: "p1", target: "p4", section: "pinned", byProject: false }),
  ]);
  const settled = async (section: "pinned" | "active") => {
    const listing = (await invoke(app.page, "sidebar", { view: {} })) as {
      groups: { title: string; rows: { id: string }[] }[];
    };
    const group = listing.groups.find(({ title }) => title.toLowerCase() === section)!;
    return group.rows.map(({ id }) => id);
  };
  const orders = { pinned: await settled("pinned"), active: await settled("active") };
  expect([...orders.pinned].sort()).toEqual(pinned);
  expect([...orders.active].sort()).toEqual(active);
  await everywhere("pinned", orders.pinned);
  await everywhere("active", orders.active);

  // A thread unpinned in the window while a phone moves it among the pinned: the unpin stays, the phone is told.
  await invoke(app.page, "file_sessions", { ids: ["p1"], section: "active", archived: false });
  await expect(
    call(one, "drop_session", { dragged: "p1", target: "p2", after: false, from: "pinned" }),
  ).rejects.toThrow("moved meanwhile");
  await expect.poll(() => onPhone(two, "Pinned")).toEqual(orders.pinned.filter((id) => id !== "p1"));
  expect(lastRecord(home, "p1")).not.toMatchObject({ section: "pinned" });

  // The order is the app's own record: it is there after a restart.
  const before = await listed(app.page);
  await app.quit();
  const again = await launch(home);
  await byAttention(again.page);
  await expect.poll(() => listed(again.page)).toEqual(before);
  await again.quit();
});

test("a change made offline waits as Pending, goes out later, and loses to a newer one (BAR-33)", async ({
  launch,
}) => {
  const { home, app } = await start(launch, (cwd) => [
    session(cwd, "p", 9, { section: "pinned" }),
    ...["a", "b", "c", "d"].map((id, index) => session(cwd, id, 8 - index)),
  ]);
  const phone = await pairPhone(app.page, "Phone");
  const { page, context } = phone;
  const pending = page.getByTestId("pending-filing");
  const row = (id: string) => page.locator("li.m-row-wrap", { has: page.getByText(id.toUpperCase(), { exact: true }) });
  await expect.poll(() => onPhone(phone, "Active")).toEqual(["a", "b", "c", "d"]);

  // Online, each of settle, archive and unpin is taken back within five seconds, by the button or the key.
  await act(phone, "a", "Settle");
  await expect.poll(() => lastRecord(home, "a")).toMatchObject({ section: "settled" });
  await page.getByRole("button", { name: "Undo", exact: true }).click();
  await expect.poll(() => lastRecord(home, "a")?.section ?? "active").toBe("active");
  for (const [id, action] of [
    ["a", "Archive"],
    ["p", "Unpin"],
  ] as const) {
    const was = {
      archived: lastRecord(home, id)?.archived ?? false,
      section: lastRecord(home, id)?.section ?? "active",
    };
    await act(phone, id, action);
    const now = () => ({
      archived: lastRecord(home, id)?.archived ?? false,
      section: lastRecord(home, id)?.section ?? "active",
    });
    await expect.poll(now).not.toEqual(was);
    await undoByKey(phone, id, action === "Archive" ? "Archived" : "Unpinned");
    await expect.poll(now).toEqual(was);
  }

  // The computer settles D, and its answer is lost on the way. The undo waits too, shows at once, and reaches the
  // computer by itself.
  const lossy = "**/call/file_sessions";
  await context.route(lossy, async (route) => {
    await route.fetch().catch(() => {});
    await route.abort();
  });
  await act(phone, "d", "Settle");
  await expect.poll(() => lastRecord(home, "d")).toMatchObject({ section: "settled" });
  await expect(pending).toHaveCount(1);
  await undoByKey(phone, "d", "Settled");
  await expect.poll(() => onPhone(phone, "Active")).toContain("d");
  await context.unroute(lossy);
  await expect(pending).toHaveCount(0, { timeout: 15_000 });
  expect(lastRecord(home, "d")?.section ?? "active").toBe("active");
  await expect.poll(() => onPhone(phone, "Active")).toEqual(["a", "b", "c", "d"]);

  // B stands just above C, so a later drop between them moves B up in the index.
  await invoke(app.page, "drop_session", { dragged: "b", target: "c", section: null, byProject: false });
  await expect.poll(() => lastRecord(home, "b")?.order).toBeDefined();
  // P is pinned again from the phone, whose connection goes before it reads the list again: what it does next
  // offline is made against its own change.
  await act(phone, "p", "Unpin");
  await expect.poll(() => onPhone(phone, "Active")).toContain("p");
  await expect.poll(() => lastRecord(home, "p")?.section ?? "active").toBe("active");
  const lists = "**/call/sidebar";
  await context.route(lists, (route) => route.abort());
  await act(phone, "p", "Pin");
  await expect.poll(() => lastRecord(home, "p")).toMatchObject({ section: "pinned" });
  await noticed(phone, "p", "Pinned");
  await context.setOffline(true);
  await expect(page.getByText(/^Offline since/)).toBeVisible();
  await context.unroute(lists);
  await expect.poll(() => onPhone(phone, "Pinned")).toEqual(["p"]);
  // Cancelled before it ever left: nothing waits.
  await act(phone, "d", "Settle");
  await expect(pending).toHaveCount(1);
  await undoByKey(phone, "d", "Settled");
  await expect(pending).toHaveCount(0);
  await expect.poll(() => onPhone(phone, "Active")).toEqual(["a", "b", "c", "d"]);

  for (const [id, action] of [
    ["a", "Settle"],
    ["b", "Settle"],
    ["c", "Archive"],
    ["p", "Unpin"],
  ] as const)
    await act(phone, id, action);
  await expect(pending).toHaveCount(4);
  await expect(row("a").getByTestId("pending-filing")).toHaveText(/^Pending\. Waiting to sync with the computer$/);
  await expect(row("a").getByTestId("pending-filing")).toHaveAttribute("title", "Waiting to sync with the computer");
  await expect.poll(() => onPhone(phone, "Settled")).toEqual(["b", "a"]);
  // Moving a row needs the computer.
  const moving = await sheet(phone, "d");
  await expect(moving.getByRole("button", { name: "Move up", exact: true })).toBeDisabled();
  await page.keyboard.press("Escape");
  // It waits through a restart of the page.
  await page.reload();
  await expect(pending).toHaveCount(4);
  expect(lastRecord(home, "a")?.section ?? "active").toBe("active");
  await page.screenshot({ path: test.info().outputPath("pending.png") });

  // Meanwhile the owner drops D between B and C. B's place in the index changes, but B itself was not moved.
  const order = lastRecord(home, "b")?.order;
  await invoke(app.page, "drop_session", { dragged: "d", target: "c", section: null, byProject: false });
  await expect.poll(() => lastRecord(home, "b")?.order).not.toBe(order);
  // And pins A in the window.
  await invoke(app.page, "file_sessions", { ids: ["a"], section: "pinned", archived: false });
  await context.setOffline(false);
  await expect(pending).toHaveCount(0, { timeout: 30_000 });
  // The newer pin of A stays; the others arrived.
  await expect.poll(() => lastRecord(home, "b")).toMatchObject({ section: "settled" });
  expect(sidebarOf(home, "b").settledAt).toMatch(/Z$/);
  expect(lastRecord(home, "a")).toMatchObject({ section: "pinned" });
  expect(sidebarOf(home, "a").settledAt).toBeUndefined();
  expect(lastRecord(home, "c")).toMatchObject({ archived: true });
  expect(lastRecord(home, "p")?.section ?? "active").toBe("active");
  await expect.poll(() => onPhone(phone, "Pinned")).toEqual(["a"]);
  await expect.poll(() => onPhone(phone, "Settled")).toEqual(["b"]);
  await unfold(app.page.getByTestId("sidebar-settled-shelf-toggle"));
  await expect(app.page.locator('[data-session="b"]')).toHaveAttribute("data-section", "settled");
  await expect(app.page.locator('[data-session="a"]')).toHaveAttribute("data-section", "pinned");
  await expect(app.page.locator('[data-session="c"]')).toHaveCount(0);
  await app.quit();
});

test("an undo pressed after a lost answer still counts once the app has started again (BAR-33)", async ({ launch }) => {
  const { home, app } = await start(launch, (cwd) => [session(cwd, "a", 2), session(cwd, "b", 1)]);
  const phone = await pairPhone(app.page, "Phone");
  const { page, context } = phone;
  const pending = page.getByTestId("pending-filing");
  const lossy = "**/call/file_sessions";
  await context.route(lossy, async (route) => {
    await route.fetch().catch(() => {});
    await route.abort();
  });
  await act(phone, "b", "Settle");
  await expect.poll(() => lastRecord(home, "b")).toMatchObject({ section: "settled" });
  await undoByKey(phone, "b", "Settled");
  await expect.poll(() => onPhone(phone, "Active")).toContain("b");
  await expect(pending).toHaveCount(1);
  await app.quit();
  await context.unroute(lossy);
  expect(lastRecord(home, "b")).toMatchObject({ section: "settled" });
  const again = await launch(home);
  await expect(pending).toHaveCount(0, { timeout: 40_000 });
  await expect.poll(() => lastRecord(home, "b")?.section ?? "active").toBe("active");
  await expect.poll(() => onPhone(phone, "Active")).toEqual(["a", "b"]);
  await again.quit();
});
