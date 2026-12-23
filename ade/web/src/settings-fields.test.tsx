import { renderToStaticMarkup } from "react-dom/server";
import { expect, test } from "vitest";
import type { SettingField } from "./ipc";
import { GeneratedFields } from "./settings-fields";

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
