import { expect, invoke, launchAgain, show, test } from "./app";

test("a link opened with the workspace mounted leaves the prompt in a new draft and never submits it", async ({
  app,
  home,
}) => {
  await show(app, "/");
  await expect(app.locator("main.workspace")).toBeVisible();
  const before = (await invoke(app, "sessions")) as { id: string }[];
  expect(await launchAgain(home, ["agent://new?prompt=check+the%20build"])).toBe(0);
  await expect(app.getByRole("textbox", { name: "Message", exact: true })).toHaveValue("check the build");
  const sessions = (await invoke(app, "sessions")) as { id: string }[];
  const created = sessions.filter((session) => !before.some((previous) => previous.id === session.id));
  expect(created).toHaveLength(1);
  const thread = (await invoke(app, "session_records", { id: created[0]!.id })) as {
    records: { event: { type: string } }[];
  };
  expect(thread.records.filter((row) => row.event.type === "user")).toHaveLength(0);
  expect(await invoke(app, "desktop_take_links")).toEqual([]);
});
