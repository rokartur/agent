// What Settings keep of Bitbucket Data Center, and how its addresses read, without React.
// Adapted from T3 Code (packages/source-control-bitbucket-data-center/src/shared).
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import type { ForgeHostSetting, ForgeSettings } from "./forge-ipc";
import { readableOnTheWay } from "./linked-hosts-model";

const PROVIDER = "bitbucket-data-center";

/** The server, and the host name its SSH addresses use when that is another one. */
export type DataCenter = { url: string; ssh: string; token: string; disabled: boolean };

const isOurs = (host: ForgeHostSetting) => host.provider === PROVIDER;
/** The host of a server's address, with its port; empty while the address does not read. */
export const hostOf = (url: string) => (URL.canParse(url) ? new URL(url).host : "");

/** Whether others on the way can read the token sent to a server's address. */
export const exposesToken = (url: string) => URL.canParse(url) && readableOnTheWay(new URL(url));

/** `typed` as it is saved: with a scheme, and without a slash at its end. */
export function serverAddress(typed: string): string {
  const address = typed.trim().replace(/\/+$/, "");
  return !address || /^[a-z][a-z0-9+.-]*:\/\//i.test(address) ? address : `https://${address}`;
}

export function dataCenter({ hosts }: Pick<ForgeSettings, "hosts">): DataCenter {
  const ours = hosts.filter(isOurs);
  const server = ours.find((host) => host.url);
  return {
    url: server?.url ?? "",
    ssh: ours.find((host) => !host.url)?.host ?? "",
    token: server?.token ?? "",
    disabled: server?.disabled ?? false,
  };
}

/** The hosts with the server replaced; without an address nothing of it stays. */
export function withDataCenter({ hosts }: Pick<ForgeSettings, "hosts">, next: DataCenter): ForgeHostSetting[] {
  const host = hostOf(next.url).replace(/:\d+$/, "");
  const ssh = next.ssh.trim().toLowerCase();
  const others = hosts.filter((each) => !isOurs(each) && ![host, ssh].includes(each.host.toLowerCase()));
  if (!next.url) return others;
  const blank = { provider: PROVIDER, account: "", email: "", api_token: "" } as const;
  const server = { ...blank, host, url: next.url, token: next.token, disabled: next.disabled };
  if (!ssh || ssh === host) return [...others, server];
  return [...others, server, { ...blank, host: ssh, url: "", token: "", disabled: next.disabled }];
}

/** `PROJECT/repository` of the path of a repository's page on a server; any other path as it is. */
export function repositoryPath(path: string): string {
  const [, kind, project, name] = /(?:^|\/)(projects|users)\/([^/]+)\/repos\/([^/]+)$/.exec(path) ?? [];
  if (!kind) return path;
  return `${kind === "users" ? "~" : ""}${project}/${name}`;
}
