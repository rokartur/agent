import { expect, test } from "vitest";
import { cloneHosts, hostCloneUrl, publishHosts, PROVIDERS, type Offers } from "./forge-offers";

test("the configured clone and publish hosts respect disabled hosts and repository creation support", () => {
  expect(publishHosts()).toEqual([["github", "GitHub"]]);
  const settings: Offers = { offered: PROVIDERS.map(([id]) => id), hosts: [] };
  expect(cloneHosts(settings)).toHaveLength(8);
  expect(publishHosts(settings)).toEqual([
    ["github", "GitHub"],
    ["gitlab", "GitLab"],
  ]);
  settings.hosts.push({
    host: "GitHub.com",
    provider: "github",
    disabled: true,
    account: "",
    token: "",
    email: "",
    api_token: "",
  });
  expect(cloneHosts(settings)).toHaveLength(7);
  expect(publishHosts(settings)).toEqual([["gitlab", "GitLab"]]);
  expect(publishHosts({ offered: ["forgejo"], hosts: [] })).toEqual([]);
});

test("a host shortcut never interprets a pasted path as another server", () => {
  expect(hostCloneUrl("bitbucket", "team/api")).toBe("https://bitbucket.org/team/api.git");
  expect(hostCloneUrl("forgejo", "team/api.git")).toBe("https://codeberg.org/team/api.git");
  expect(hostCloneUrl("gitlab", "group/subgroup/api")).toBe("https://gitlab.com/group/subgroup/api.git");
  expect(hostCloneUrl("azure-devops", "org/project/api")).toBe("https://dev.azure.com/org/project/_git/api");
  expect(hostCloneUrl("azure-devops", "team/api")).toBeNull();
  for (const path of ["../api", "team/..", "https://elsewhere/team/api", "group//api", "me@another.host/repo"])
    expect(hostCloneUrl("gitlab", path)).toBeNull();
});
