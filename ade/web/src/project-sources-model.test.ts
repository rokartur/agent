// The Add project palette's decisions, as T3 Code 0.1.18-nightly.20261220.6517 makes them.
import { expect, test } from "vitest";
import { wslPickerRoot, getCloneDirectoryPath, resolveProjectPathForDispatch } from "./project-sources-model";

test("ghq keeps the host and all groups, omits credentials and falls back for local and unsafe names", () => {
  for (const remote of [
    "git@host.test:team/sub/repo.git",
    "ssh://git@host.test:222/team/sub/repo.git",
    "https://host.test/team/sub/repo.git?q=1",
  ]) {
    expect(getCloneDirectoryPath(remote, true)).toBe("host.test/team/sub/repo");
    expect(getCloneDirectoryPath(remote, false)).toBe("repo");
  }
  for (const remote of [
    "file:///tmp/repo.git",
    "https://host.test/%2e%2e/repo",
    "https://host.test/CON/repo",
    "https://host.test/team%5Cdir/repo",
  ])
    expect(getCloneDirectoryPath(remote, true)).toBe("repo");
});

test("PRJ-01: WSL picker starts in the default installed distro and preserves the UNC root", () => {
  const distros = [
    { name: "Debian", default: false },
    { name: "Ubuntu-24.04", default: true },
  ];
  expect(wslPickerRoot("linux", distros)).toBeNull();
  expect(wslPickerRoot("windows", [])).toBeNull();
  expect(wslPickerRoot("windows", [{ name: "../outside", default: true }])).toBeNull();
  const root = wslPickerRoot("windows", distros);
  expect(root).toBe("\\\\wsl.localhost\\Ubuntu-24.04\\");
  expect(resolveProjectPathForDispatch(root + "home\\dev\\repo", null, "windows")).toBe(root + "home\\dev\\repo");
});
