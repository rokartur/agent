import { expect, it } from "vitest";
import { commitUrl } from "./diff-refs";
import { dataCenter, exposesToken, repositoryPath, serverAddress, withDataCenter } from "./forge-data-center-model";
import type { ForgeHostSetting } from "./forge-ipc";
import { cloneHosts, hostCloneUrl, type Offers } from "./forge-offers";
import { checkout, repository, repositoryUrl } from "./forge-panel-model";

const ID = "bitbucket-data-center";
const cloud: ForgeHostSetting = {
  host: "bitbucket.org",
  provider: "bitbucket",
  disabled: false,
  account: "",
  token: "keychain:cloud",
  email: "",
  api_token: "",
  url: "",
};
const server = { url: "https://acme.test:8443/bitbucket", ssh: "", token: "keychain:bbdc", disabled: false };

it("keeps the server beside Bitbucket Cloud, under the host name of its address", () => {
  const hosts = withDataCenter({ hosts: [cloud] }, { ...server, ssh: "SSH.acme.test" });
  expect(hosts).toEqual([
    cloud,
    { ...cloud, host: "acme.test", provider: ID, token: "keychain:bbdc", url: server.url },
    { ...cloud, host: "ssh.acme.test", provider: ID, token: "" },
  ]);
  expect(dataCenter({ hosts })).toEqual({ ...server, ssh: "ssh.acme.test" });
  expect(withDataCenter({ hosts }, { ...server, url: "https://other.test" })).toMatchObject([
    { host: "bitbucket.org" },
    { host: "other.test", url: "https://other.test" },
  ]);
  expect(withDataCenter({ hosts }, { ...server, url: "" })).toEqual([cloud]);
});

it("completes the address as it is typed in a browser", () => {
  expect(serverAddress(" bitbucket.acme.test/git/ ")).toBe("https://bitbucket.acme.test/git");
  expect(serverAddress("http://acme.test")).toBe("http://acme.test");
  expect(serverAddress("  ")).toBe("");
});

it("warns of a plain http address others on the way can read", () => {
  for (const url of ["http://bitbucket.acme.test", "http://10.0.0.5:7990/git", serverAddress("HTTP://acme.test")])
    expect(exposesToken(url), url).toBe(true);
  for (const url of ["https://acme.test", serverAddress("acme.test"), "http://localhost:7990", "http://100.64.1.2", ""])
    expect(exposesToken(url), url).toBe(false);
});

it("clones from the server only once it has an address", () => {
  const offers: Offers = { offered: [ID, "bitbucket"], hosts: withDataCenter({ hosts: [] }, server) };
  expect(cloneHosts({ ...offers, hosts: [] }).map(([id]) => id)).toEqual(["bitbucket"]);
  expect(cloneHosts(offers)).toContainEqual([ID, "Bitbucket Data Center", "acme.test:8443"]);
  expect(hostCloneUrl(ID, "WEB/shop", offers)).toBe("https://acme.test:8443/bitbucket/scm/WEB/shop.git");
  expect(hostCloneUrl(ID, "~ann/shop", offers)).toBe("https://acme.test:8443/bitbucket/scm/~ann/shop.git");
  expect(hostCloneUrl(ID, "../shop", offers)).toBeNull();
  expect(hostCloneUrl(ID, "WEB/shop")).toBeNull();
  expect(hostCloneUrl("bitbucket", "~ann/shop", offers)).toBeNull();
});

it("names the repository, its page and a commit by the server's own addresses", () => {
  const page = `${server.url}/projects/WEB/repos/shop`;
  expect(repository(`${page}/pull-requests/7`)).toBe("WEB/shop");
  expect(repositoryUrl(`${page}/pull-requests/7`)).toBe(page);
  expect(repositoryPath("bitbucket/users/ann/repos/shop")).toBe("~ann/shop");
  expect(repositoryPath("me/projects")).toBe("me/projects");
  const remote = { host: "acme.test", owner: "WEB", name: "shop" };
  expect(commitUrl({ provider: ID, remote, page }, "abc")).toBe(`${page}/commits/abc`);
  expect(checkout(ID, 7)).toBe("git fetch origin refs/pull-requests/7/from && git checkout -B pr/7 FETCH_HEAD");
});
