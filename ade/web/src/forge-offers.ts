import { dataCenter, hostOf } from "./forge-data-center-model";
import type { ForgeSettings, Provider } from "./forge-ipc";

export const PROVIDERS: [Provider, string, string][] = [
  ["github", "GitHub", "github.com"],
  ["gitlab", "GitLab", "gitlab.com"],
  ["forgejo", "Forgejo", "codeberg.org"],
  ["bitbucket", "Bitbucket", "bitbucket.org"],
  // Each company runs its own, so its host comes from Settings.
  ["bitbucket-data-center", "Bitbucket Data Center", ""],
  ["azure-devops", "Azure DevOps", "dev.azure.com"],
  ["gitcafe", "GitCafe", "git.cafe"],
  ["cursor-origin", "Cursor Origin", "origin.cursor.com"],
  ["tanstack-source", "TanStack Source", "tanstack.dev"],
];

export type Offers = Pick<ForgeSettings, "offered" | "hosts">;

export function cloneHosts(settings?: Offers) {
  const { url, disabled } = dataCenter(settings ?? { hosts: [] });
  const server = disabled ? "" : hostOf(url);
  return PROVIDERS.map(([id, label, host]): (typeof PROVIDERS)[number] => [id, label, host || server]).filter(
    ([id, , host]) =>
      host &&
      (settings?.offered ?? ["github"]).includes(id) &&
      !settings?.hosts.some((item) => item.disabled && item.host.toLowerCase() === host),
  );
}

export function publishHosts(settings?: Offers): [Provider, string][] {
  return cloneHosts(settings)
    .filter(([id]) => id === "github" || id === "gitlab")
    .map(([id, name]) => [id, name]);
}

export function hostCloneUrl(id: Provider, raw: string, settings?: Offers) {
  if (id === "bitbucket-data-center") return serverCloneUrl(raw, settings);
  const host = PROVIDERS.find(([value]) => value === id)?.[2];
  const parts = raw.trim().split("/");
  if (
    !host ||
    parts.length < 2 ||
    parts.some((part) => !part || part === "." || part === ".." || !/^[-A-Za-z0-9._]+$/.test(part))
  )
    return null;
  if (id === "azure-devops") {
    if (parts.length !== 3) return null;
    return `https://${host}/${parts[0]}/${parts[1]}/_git/${parts[2]}`;
  }
  if (id !== "gitlab" && parts.length !== 2) return null;
  const path = parts.join("/");
  return `https://${host}/${path}${path.endsWith(".git") ? "" : ".git"}`;
}

/** Over HTTP a server keeps its repositories under `scm`, below the path it is opened at. */
function serverCloneUrl(raw: string, settings?: Offers) {
  const { url } = dataCenter(settings ?? { hosts: [] });
  const [project = "", name = "", ...more] = raw.trim().split("/");
  const plain = (part: string) => /^[-\w.]+$/.test(part) && part !== "." && part !== "..";
  if (!url || more.length > 0 || !plain(project.replace(/^~/, "")) || !plain(name)) return null;
  return `${url}/scm/${project}/${name.replace(/\.git$/, "")}.git`;
}
