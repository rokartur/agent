import { QueryClient, QueryObserver } from "@tanstack/react-query";
import { beforeEach, expect, test, vi } from "vitest";
import type { Edit, HostSettings, SettingField } from "./linked-hosts-bindings";
import { changeHosts, fieldOf, mergePages, type HostRead } from "./settings-hosts";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (command: string, args: unknown) => invoke(command, args) }));

const { HOST_SETTINGS_QUERY, refreshOwnSettings } = await import("./linked-hosts-ipc");
const { readAgain } = await import("./settings-hosts-view");

const minutes = (over: Partial<SettingField>): HostSettings => ({
  pages: [
    {
      title: "General",
      note: null,
      fields: [
        {
          path: ["hibernate_minutes"],
          label: "Hibernate minutes",
          kind: "whole",
          choices: [],
          value: 120,
          own: "",
          set_here: false,
          marker: "120, from default",
          locked: false,
          ...over,
        },
      ],
    },
  ],
  mcp_servers: [],
  mcp_locked: "",
  projects: [],
});
const set = (value: number) => minutes({ value, own: String(value), set_here: true, marker: "Set in settings.json" });
const HERE = { host: { id: null, name: "This device" }, project: null };
const STUDIO = { host: { id: "s", name: "Studio" }, project: null };

beforeEach(() => invoke.mockReset());

test("a change on this device refreshes its answer beside the linked computers', and asks none of them", async () => {
  const client = new QueryClient();
  const asked: string[] = [];
  const watch = (queryKey: readonly unknown[]) =>
    new QueryObserver(client, {
      queryKey,
      queryFn: () => {
        asked.push(JSON.stringify(queryKey));
        return 1;
      },
      staleTime: Infinity,
    }).subscribe(() => undefined);
  const stop = [
    watch(["settings", null]),
    watch([...HOST_SETTINGS_QUERY, null, null]),
    watch([...HOST_SETTINGS_QUERY, null, "/work/app"]),
    watch([...HOST_SETTINGS_QUERY, "s", null]),
  ];
  await vi.waitFor(() => expect(client.isFetching()).toBe(0));
  asked.length = 0;
  await refreshOwnSettings(client);
  expect(asked.sort()).toEqual([
    '["host-settings",null,"/work/app"]',
    '["host-settings",null,null]',
    '["settings",null]',
  ]);
  for (const each of stop) each();
});

test("a reset goes by what each computer holds now, not by the answer kept from before", async () => {
  const client = new QueryClient();
  client.setQueryData([...HOST_SETTINGS_QUERY, null, null], minutes({}));
  const kept: HostRead[] = [
    { target: HERE, settings: minutes({}) },
    { target: STUDIO, settings: set(45) },
  ];
  // Set here since, and taken off Studio.
  invoke.mockImplementation(async (_command: string, { id }: { id: string | null } = { id: null }) =>
    id === null ? set(45) : minutes({}),
  );
  const now = await readAgain(client, kept);
  const sent = vi.fn(async () => undefined);
  const reset: Edit = { kind: "set", path: ["hibernate_minutes"], value: null };
  const outcomes = await changeHosts(now, fieldOf(now, mergePages(kept)[0]!.fields[0]!), reset, sent, {
    missing: "missing",
    reading: "reading",
  });
  expect(sent).toHaveBeenCalledExactlyOnceWith(HERE, reset);
  expect(outcomes.map((outcome) => outcome.reason)).toEqual(["", ""]);

  // Away, or without the key by now: said, and nothing is sent.
  invoke.mockImplementation(async (_command: string, { id }: { id: string | null } = { id: null }) => {
    if (id !== null) throw new Error("Studio did not answer.");
    return { ...minutes({}), pages: [] };
  });
  const later = await readAgain(client, kept);
  sent.mockClear();
  expect(
    await changeHosts(later, fieldOf(later, mergePages(kept)[0]!.fields[0]!), reset, sent, {
      missing: "missing",
      reading: "reading",
    }),
  ).toEqual([
    { name: "This device", reason: "missing" },
    { name: "Studio", reason: "Error: Studio did not answer." },
  ]);
  expect(sent).not.toHaveBeenCalled();
});
