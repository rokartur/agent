import { describe, expect, test } from "vitest";
import { readHidden, visibilityKeys } from "./skill-visibility";

describe("skill visibility", () => {
  test("two hosts with the same project path share neither scope, while local threads share the project", () => {
    const local = { id: "one", project: '/a"b' };
    const remote = { ...local, remote_host: "studio", remote_cwd: local.project };
    expect(visibilityKeys(local)).toEqual(visibilityKeys({ ...local, id: "two" }));
    const keys = [local, remote, { ...remote, remote_host: "laptop" }].map(visibilityKeys);
    expect(new Set(keys.flatMap(({ project, environment }) => [project, environment])).size).toBe(6);
    const next = visibilityKeys({ ...remote, remote_cwd: "/other" });
    expect(next.environment).toBe(visibilityKeys(remote).environment);
    expect(next.project).not.toBe(visibilityKeys(remote).project);
    expect(visibilityKeys({ ...remote, remote_cwd: undefined }).project).toBeNull();
    expect(visibilityKeys().environment).toBe(visibilityKeys(local).environment);
  });
  test("a damaged preference cannot hide unrelated suggestions", () => {
    expect(readHidden("not json")).toEqual([]);
    expect(readHidden("{}")).toEqual([]);
    expect(readHidden('[false, "orchard", "", 4, null]')).toEqual(["orchard"]);
  });
});
