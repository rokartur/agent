// What the Source control page works out from the settings and from the scan of the hosts, without React.
import type { ForgeHostSetting, ForgeHostStatus, ForgeSettings, Provider } from "./forge-ipc";
import { msg, type MessageValues } from "./internationalization";

export type Said = readonly [source: string, values?: MessageValues];

/** How to install the tool of each host, in T3 Code's words. Bitbucket has none. */
const INSTALL: Partial<Record<Provider, string>> = {
  github: msg(
    "Install the GitHub command-line tool (`gh`) via https://cli.github.com/ or your package manager (for example `brew install gh`).",
  ),
  gitlab: msg(
    "Install the GitLab command-line tool (`glab`) from https://gitlab.com/gitlab-org/cli or your package manager (for example `brew install glab`).",
  ),
  forgejo: msg(
    "Install `fj` 0.6 or later from https://codeberg.org/forgejo-contrib/forgejo-cli and run `fj --host <server-url> auth add-token`, or install `gt` 2.0 or later from https://gitea.com/gitea/cli and run `gt auth login --host <server-url>` for each Forgejo or Gitea server.",
  ),
  "azure-devops": msg(
    "Install the Azure command-line tools (`az`), then enable Azure DevOps support with `az extension add --name azure-devops`.",
  ),
  gitcafe: msg(
    "Install the GitCafe CLI with `bun install -g @gitcafe/cli`, then run `cafe auth login --host https://git.cafe/api`, save a token in Settings, or set CAFE_TOKEN on the server.",
  ),
  "cursor-origin": msg(
    "Install the Origin CLI with `curl -fsSL https://downloads.cursor.com/origin/install.sh | sh`, then run `origin auth login`.",
  ),
  "tanstack-source": msg(
    "Install the TanStack Source CLI with `curl -fsSL https://source.tanstack.com/install | sh`, then run `src auth login --web --hostname source.tanstack.com`, save a token in Settings, or set SRC_TOKEN on the server.",
  ),
};

export type HostState = {
  signedIn: boolean;
  /** Its tool is there, or it needs none, and nobody is signed in. */
  signedOut: boolean;
  /** Why it is not available, to put after "Not available on this server:". */
  missing?: string;
  line: Said;
};

/** What a host's row says about its sign-in. A saved credential of its own counts for a self-hosted one. */
export function hostState(setting: ForgeHostSetting, status: ForgeHostStatus, known: boolean): HostState {
  const own = setting.host.toLowerCase();
  const logins = status.accounts.filter((account) => !account.error && account.host.toLowerCase() === own);
  const auth = known ? status.auth : setting.token ? "saved" : logins.length ? "cli" : "none";
  if (auth === "saved") return { signedIn: true, signedOut: false, line: [msg("Authenticated with a saved token")] };
  if (auth === "env")
    return { signedIn: true, signedOut: false, line: [msg("Authenticated with a token from the environment")] };
  if (auth === "cli") {
    const active = (logins.find((account) => account.active) ?? logins[0])?.login;
    return {
      signedIn: true,
      signedOut: false,
      line: active ? [msg("Authenticated as {account}"), { account: active }] : [msg("Authenticated")],
    };
  }
  const missing = status.installed || !status.cli ? undefined : INSTALL[setting.provider];
  if (missing) return { signedIn: false, signedOut: false, missing, line: [missing] };
  return { signedIn: false, signedOut: true, line: [known ? status.hint : msg("Not authenticated")] };
}

/** The setting of `host`, made with its provider when there is none yet. */
export function hostSetting(settings: ForgeSettings, host: string, provider: Provider): ForgeHostSetting {
  return (
    settings.hosts.find((each) => each.host.toLowerCase() === host.toLowerCase()) ?? {
      host,
      provider,
      disabled: false,
      account: "",
      token: "",
      email: "",
      api_token: "",
      url: "",
    }
  );
}

/** `settings` with the host's setting replaced; one that says nothing any more is dropped. */
export function withHost(settings: ForgeSettings, next: ForgeHostSetting, known: boolean): ForgeSettings {
  const others = settings.hosts.filter((each) => each.host.toLowerCase() !== next.host.toLowerCase());
  const empty = !next.disabled && !next.account && !next.token && !next.email && !next.api_token;
  return { ...settings, hosts: known && empty ? others : [...others, next] };
}

/** `items` with a part of the one at `at` changed; an `at` past the end adds `empty` with that part. */
export function withPart<T extends object>(items: readonly T[], at: number, part: Partial<T>, empty: T): T[] {
  if (at >= items.length) return [...items, { ...empty, ...part }];
  return items.map((each, index) => (index === at ? { ...each, ...part } : each));
}

/** A map edited as `key = value` lines. */
export const mapLines = (map: Record<string, string>) =>
  Object.entries(map)
    .map(([key, value]) => `${key} = ${value}`)
    .join("\n");
export function linesMap(text: string): Record<string, string> {
  const map: Record<string, string> = {};
  for (const line of text.split("\n")) {
    const at = line.indexOf("=");
    const [key, value] = [line.slice(0, at).trim().toLowerCase(), line.slice(at + 1).trim()];
    if (at > 0 && key && value) map[key] = value;
  }
  return map;
}

export const listed = (text: string) => text.split(/[\s,]+/).filter(Boolean);

/** `agent:model` of the review guide, whose agent is Codex until another is chosen. */
export function reviewModel(value: string): { agent: string; model: string } {
  const [agent = "", ...model] = value.split(":");
  return { agent: agent || "codex", model: model.join(":") };
}
