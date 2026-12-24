import { renderToStaticMarkup } from "react-dom/server";
import { expect, test } from "vitest";
import type { SettingField } from "./ipc";
import { GeneratedFields, HostFields } from "./settings-fields";
import { mergePages, type HostRead } from "./settings-hosts";

test("WEB-11: Agent browser access says what it does for this device and for a project", () => {
  const field = {
    path: ["enableAgentBrowserAccess"],
    label: "Agent browser access",
    kind: "switch",
    choices: [],
    value: true,
    own: "",
    set_here: false,
    marker: "true, from default",
    locked: false,
  } as unknown as SettingField;
  const row = (scope: "device" | "project") =>
    renderToStaticMarkup(
      <GeneratedFields
        fields={[field]}
        scope={scope}
        projectName="shop"
        set={() => undefined}
        type={async () => true}
        resetOverride={() => undefined}
        openProject={() => undefined}
      />,
    );
  expect(row("device")).toContain("Allow agents to use the shared browser. Projects can override it.");
  expect(row("project")).toContain("Applies when the agent session next starts.");
  expect(row("device")).toContain('aria-label="Agent browser access"');
});

test("CFG-04: a text the computers share is named, also where the field itself stays empty", () => {
  const read = (name: string, over: Partial<SettingField>): HostRead => ({
    target: { host: { id: name, name }, project: null },
    settings: {
      pages: [
        {
          title: "Worktree",
          note: null,
          fields: [
            {
              path: ["worktree", "branchPrefix"],
              label: "Branch prefix",
              kind: "text",
              choices: [],
              value: "team/",
              own: "",
              set_here: false,
              marker: "team/, from settings.json",
              locked: false,
              ...over,
            },
          ],
        },
      ],
      mcp_servers: [],
      mcp_locked: "",
      projects: [],
    },
  });
  const row = (...reads: HostRead[]) =>
    renderToStaticMarkup(
      <HostFields
        fields={mergePages(reads)[0]!.fields}
        project={false}
        set={() => undefined}
        type={async () => true}
      />,
    );
  const own = { own: "team/", set_here: true, marker: "Set in settings.json" };
  // Neither sets it at this scope, and one sets what the other inherits.
  expect(row(read("Desk", {}), read("Studio", {}))).toContain("team/, the same on each computer");
  expect(row(read("Desk", own), read("Studio", {}))).toContain("team/, the same on each computer");
  // The field shows it, or nothing is set.
  expect(row(read("Desk", own), read("Studio", own))).toContain(">The same on each computer<");
  const unset = { value: "", marker: "Not set" };
  expect(row(read("Desk", unset), read("Studio", unset))).toContain(">The same on each computer<");
});
