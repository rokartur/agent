import { describe, expect, test } from "vitest";
import type { SettingField } from "./ipc";
import { fieldInheritance, parseMarker } from "./settings-inheritance";

const field = (over: Partial<SettingField>): SettingField =>
  ({
    path: ["hibernate_minutes"],
    label: "Hibernate minutes",
    kind: "whole",
    choices: [],
    value: 30,
    own: "",
    set_here: false,
    marker: "30, from default",
    locked: false,
    ...over,
  }) as SettingField;

const layers = (found: ReturnType<typeof fieldInheritance>) =>
  found.layers.map((layer) => [layer.key, layer.value, layer.effective]);

describe("the marker Rust writes for a key", () => {
  test("names the layer the value comes from", () => {
    expect(parseMarker("Overrides settings.json")).toEqual({ kind: "overrides", layer: "settings.json" });
    expect(parseMarker("Set in this project")).toEqual({ kind: "set", layer: "this project" });
    expect(parseMarker("120, from settings.json")).toEqual({ kind: "from", layer: "settings.json", value: "120" });
    expect(parseMarker("a, b, from agent.json")).toEqual({ kind: "from", layer: "agent.json", value: "a, b" });
    expect(parseMarker("Empty, from default")).toEqual({ kind: "from", layer: "default", value: "" });
    expect(parseMarker("From settings.json")).toEqual({ kind: "from", layer: "settings.json" });
    expect(parseMarker("Not set")).toEqual({ kind: "unset" });
    expect(parseMarker("Locked by /etc/agent/policy.json")).toEqual({
      kind: "locked",
      layer: "/etc/agent/policy.json",
    });
    expect(parseMarker("")).toEqual({ kind: "unset" });
  });
});

describe("where a setting's value comes from", () => {
  test("the repository layer identifies the planner's t3.json values", () => {
    for (const [path, value] of [
      [["defaultThreadEnvMode"], "worktree"],
      [["worktree", "submodules"], "init"],
      [["defaultProjectScripts"], "[]"],
    ] as const) {
      const result = fieldInheritance({
        scope: "project",
        field: field({ path: [...path], value, marker: "From t3.json" }),
      });
      expect(result.layers.find((layer) => layer.effective)).toMatchObject({ label: "t3.json", value });
    }
  });

  test("at project scope a key the project sets is an override, over the device's value", () => {
    const found = fieldInheritance({
      scope: "project",
      project: "repo",
      field: field({ value: 5, own: "5", set_here: true, marker: "Overrides settings.json" }),
      device: field({ value: 120, own: "120", set_here: true, marker: "Overrides default" }),
    });
    expect(found.state).toBe("overridden");
    expect(found.summary).toBe("Overridden for this project");
    expect(layers(found)).toEqual([
      ["project", "5", true],
      ["device", "120", false],
      ["repository", null, false],
      ["default", null, false],
    ]);
    expect(found.layers.map((layer) => layer.label)).toEqual(["repo", "This device", "agent.json", "Default"]);
  });

  test("a key the project leaves alone is inherited from the first layer under it that sets it", () => {
    const fromDevice = fieldInheritance({
      scope: "project",
      project: "repo",
      field: field({ value: 120, marker: "120, from settings.json" }),
      device: field({ value: 120, own: "120", set_here: true, marker: "Overrides default" }),
    });
    expect(fromDevice.state).toBe("inherited");
    expect(fromDevice.summary).toBe("Inherited from this device");
    expect(layers(fromDevice)).toEqual([
      ["project", null, false],
      ["device", "120", true],
      ["repository", null, false],
      ["default", null, false],
    ]);

    const fromRepository = fieldInheritance({
      scope: "project",
      project: "repo",
      field: field({ path: ["worktree", "branchPrefix"], value: "repo/", marker: "repo/, from agent.json" }),
      device: field({ path: ["worktree", "branchPrefix"], value: "ade/", marker: "ade/, from default" }),
    });
    expect(fromRepository.state).toBe("inherited");
    expect(fromRepository.summary).toBe("Inherited from the repository's agent.json");
    expect(layers(fromRepository)).toEqual([
      ["project", null, false],
      ["device", null, false],
      ["repository", "repo/", true],
      ["default", "ade/", false],
    ]);
  });

  test("a key nothing sets shows the built-in default as the effective layer", () => {
    const found = fieldInheritance({
      scope: "project",
      project: "repo",
      field: field({}),
      device: field({}),
    });
    expect(found.state).toBe("default");
    expect(found.summary).toBe("Built-in default");
    expect(layers(found)).toEqual([
      ["project", null, false],
      ["device", null, false],
      ["repository", null, false],
      ["default", "30", true],
    ]);
  });

  test("at device scope there are two layers: this device and the default", () => {
    const set = fieldInheritance({
      scope: "device",
      field: field({ value: 120, own: "120", set_here: true, marker: "Overrides default" }),
    });
    expect(set.state).toBe("device");
    expect(set.summary).toBe("Set on this device");
    expect(layers(set)).toEqual([
      ["device", "120", true],
      ["default", null, false],
    ]);
    const unset = fieldInheritance({ scope: "device", field: field({}) });
    expect(unset.state).toBe("default");
    expect(layers(unset)).toEqual([
      ["device", null, false],
      ["default", "30", true],
    ]);
  });

  test("a project that overrides the key is listed at device scope, with its value, to reset from there", () => {
    const found = fieldInheritance({
      scope: "device",
      project: "repo",
      field: field({ value: 120, own: "120", set_here: true, marker: "Overrides default" }),
      override: field({ value: 5, own: "5", set_here: true, marker: "Overrides settings.json" }),
    });
    expect(found.overriddenBy).toEqual([{ project: "repo", value: "5" }]);
    const none = fieldInheritance({
      scope: "device",
      project: "repo",
      field: field({}),
      override: field({ value: 120, marker: "120, from settings.json" }),
    });
    expect(none.overriddenBy).toEqual([]);
  });

  test("a key the policy locks says so and offers no layers to pick from", () => {
    const found = fieldInheritance({
      scope: "project",
      project: "repo",
      field: field({ locked: true, marker: "Locked by /etc/agent/policy.json" }),
    });
    expect(found.state).toBe("locked");
    expect(found.summary).toBe("Locked by /etc/agent/policy.json");
  });

  test("values are shown as the page shows them: switches as On and Off, lists joined, secrets masked as Rust sent them", () => {
    const on = fieldInheritance({
      scope: "device",
      field: field({ kind: "switch", value: true, own: "true", set_here: true, marker: "Overrides default" }),
    });
    expect(on.layers[0]?.value).toBe("On");
    const list = fieldInheritance({
      scope: "device",
      field: field({ kind: "text", value: ["a", "b"], own: "a, b", set_here: true, marker: "Overrides default" }),
    });
    expect(list.layers[0]?.value).toBe("a, b");
    const secret = fieldInheritance({
      scope: "device",
      field: field({
        path: ["env"],
        kind: "text",
        value: { TOKEN: "[secret]" },
        own: "TOKEN=[secret]",
        set_here: true,
        marker: "From settings.json",
      }),
    });
    expect(secret.layers[0]?.value).toBe("TOKEN=[secret]");
    expect(JSON.stringify(secret)).not.toMatch(/hunter2/);
  });
});
