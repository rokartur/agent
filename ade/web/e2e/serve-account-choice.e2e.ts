import { invoke, readIndex } from "./app";
import { expect, test } from "./serve-fixture";

test("CMD-52: a new provider session uses its chosen account and a pin changes only that session", async ({
  shared,
}) => {
  const { page } = await shared.open();
  const configure = (type: string, name: string) =>
    invoke(page, "provider_change", { change: { type, id: "codex", name } });
  const create = () => invoke(page, "start_session", { command: ["codex", "app-server"], cwd: shared.cwd });
  const account = (id: unknown) => readIndex(shared.home).findLast((record) => record.id === id)?.account;
  for (const name of ["Orchard East", "Orchard West"]) await configure("add_account", name);
  await configure("default_account", "Orchard West");
  const first = await create();
  expect(account(first)).toBe("Orchard West");
  await invoke(page, "session_switch_account", { id: first, account: "Orchard East" });
  expect(account(first)).toBe("Orchard East");
  expect(account(await create())).toBe("Orchard West");
  await configure("default_account", "Orchard East");
  expect(account(await create())).toBe("Orchard East");
  expect(shared.model.requests).toHaveLength(0);
});
