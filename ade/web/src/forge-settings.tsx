import { SecretSource } from "./secret-provider";
import { GeneratorChoice } from "./text-generators";
// Settings → Source control & issues (T3-123, T3-131): which hosts Agent uses and with which sign-in, how commits and
// pull requests are written, merging, and the Linear and Jira accounts. A token is never typed here: a field takes a
// `keychain:<service>` or `op://vault/item/field` reference, and Rust refuses anything else.
import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { Textarea } from "@rokartur/ui/textarea";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import {
  forgeHosts,
  forgeSettings,
  forgeSettingsSave,
  type ForgeHostSetting,
  type ForgeHostStatus,
  type ForgeSettings,
  type Provider,
  type WritingStyle,
} from "./forge-ipc";
import { isWeb } from "./forge-model";
import { Pick } from "./forge-parts";
import { useDetailsItems } from "./thread-details-prefs";
import { openLink } from "./ipc";
import { GithubAppLogin } from "./settings-github-app";
import { platformContext } from "./keys-context";

import { PROVIDERS } from "./forge-offers";
import { useTranslation } from "./internationalization";
const REFERENCE = "keychain:<service> or op://vault/item/field";

/** What a host's row says about its sign-in. */
export function hostSummary(host: ForgeHostStatus) {
  const tool = host.cli ? (host.installed ? host.version || host.cli : `${host.cli} is not installed`) : "";
  const auth =
    host.auth === "saved"
      ? "saved token"
      : host.auth === "env"
        ? "token from the environment"
        : host.auth === "cli"
          ? host.accounts
              .filter((account) => !account.error)
              .map((account) => `${account.login}${account.active ? " (active)" : ""}`)
              .join(", ")
          : "not signed in";
  return [tool, auth].filter(Boolean).join(" · ");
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
    }
  );
}

/** `settings` with the host's setting replaced; one that says nothing any more is dropped. */
export function withHost(settings: ForgeSettings, next: ForgeHostSetting, known: boolean): ForgeSettings {
  const others = settings.hosts.filter((each) => each.host.toLowerCase() !== next.host.toLowerCase());
  const empty = !next.disabled && !next.account && !next.token && !next.email && !next.api_token;
  return { ...settings, hosts: known && empty ? others : [...others, next] };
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
const list = (text: string) =>
  text
    .split(/[\s,]+/)
    .map((each) => each.trim())
    .filter(Boolean);

export function ForgeSettingsSection({ project = "" }: { project?: string }) {
  const t = useTranslation();
  const client = useQueryClient();
  const details = useDetailsItems();
  const saved = useQuery({ queryKey: ["forge-settings"], queryFn: forgeSettings });
  const [rescan, setRescan] = useState(0);
  const hosts = useQuery({ queryKey: ["forge-hosts", rescan], queryFn: () => forgeHosts(rescan > 0) });
  const [draft, setDraft] = useState<ForgeSettings>();
  const [error, setError] = useState("");
  const [note, setNote] = useState("");
  const [newHost, setNewHost] = useState("");
  const [newProvider, setNewProvider] = useState<Provider>("github");
  useEffect(() => {
    if (saved.data && !draft) setDraft(saved.data);
  }, [saved.data, draft]);
  if (!draft) return saved.isError ? <p className="text-sm text-danger">{String(saved.error)}</p> : null;
  const save = async (next: ForgeSettings) => {
    setDraft(next);
    try {
      const kept = await forgeSettingsSave(next);
      client.setQueryData(["forge-settings"], kept);
      setError("");
      setNote("Saved.");
    } catch (failure) {
      // Rust kept what was saved before; the draft stays so the field can be put right.
      setError(String(failure));
      setNote("");
    }
  };
  const set = (part: Partial<ForgeSettings>) => save({ ...draft, ...part });
  const edit = (part: Partial<ForgeSettings>) => setDraft({ ...draft, ...part });
  const check = (label: string, checked: boolean, change: (value: boolean) => void) => (
    <label className="flex items-center gap-2 text-sm">
      <input type="checkbox" checked={checked} onChange={(event) => change(event.target.checked)} />
      {label}
    </label>
  );
  const [reviewer = "codex", ...reviewModel] = (draft.review_guide_model || "codex").split(":");
  const known = new Set(PROVIDERS.map(([, , host]) => host));
  const extra = draft.hosts.filter((host) => !known.has(host.host.toLowerCase()));
  const hostRow = (host: string, provider: Provider, status?: ForgeHostStatus) => {
    const setting = hostSetting(draft, host, provider);
    const change = (part: Partial<ForgeHostSetting>, now = true) => {
      const next = withHost(draft, { ...setting, ...part }, known.has(host));
      return now ? void save(next) : setDraft(next);
    };
    const logins = (status?.accounts ?? []).filter((account) => account.host.toLowerCase() === host.toLowerCase());
    return (
      <li
        key={host}
        aria-label={host}
        className="flex flex-col gap-2 rounded-panel border border-border bg-surface p-3"
      >
        <span className="flex flex-wrap items-center gap-2 text-sm">
          <span className="font-medium">{PROVIDERS.find(([id]) => id === provider)?.[1]}</span>
          <span className="text-secondary">{host}</span>
          <span className="min-w-0 flex-1 truncate text-xs text-secondary">{status ? hostSummary(status) : ""}</span>
          {check("Use", !setting.disabled, (use) => change({ disabled: !use }))}
          {known.has(host) &&
            check(
              provider === "github" || provider === "gitlab" ? "Offer in Clone and Publish" : "Offer in Clone",
              draft.offered.includes(provider),
              (on) =>
                void set({
                  offered: on ? [...draft.offered, provider] : draft.offered.filter((item) => item !== provider),
                }),
            )}
          {!known.has(host) && (
            <Button
              variant="ghost"
              size="sm"
              onClick={() => void set({ hosts: draft.hosts.filter((each) => each.host !== host) })}
            >
              {t("Remove")}
            </Button>
          )}
        </span>
        {host === "github.com" && provider === "github" && !setting.disabled && platformContext().isDesktop && (
          <GithubAppLogin />
        )}
        {status?.hint && (
          <p className="text-xs text-warning">
            {status.hint}{" "}
            {provider !== "bitbucket" && isWeb(status.link) && (
              // A web link needs no session: `open_link` hands it to the system's browser.
              <button className="rounded-sm text-accent-ink underline" onClick={() => void openLink("", status.link)}>
                Open the page
              </button>
            )}
          </p>
        )}
        {status && status.can.length === 0 && (
          <p className="text-xs text-secondary">
            Agent recognises this host's remotes; listing and acting on its pull requests is not available yet.
          </p>
        )}
        {logins
          .filter((account) => account.error)
          .map((account) => (
            <p key={account.login} className="text-xs text-warning">{`${account.login}: ${account.error}`}</p>
          ))}
        <span className="flex flex-wrap items-end gap-2">
          {provider === "github" && (
            <Pick
              label={`Account on ${host}`}
              value={setting.account}
              options={[
                ["", "The CLI's active account"],
                ...new Set([...logins.map((account) => account.login), setting.account].filter(Boolean)),
              ]}
              onChange={(account) => change({ account })}
            />
          )}
          <Input
            label={provider === "bitbucket" ? "Bitbucket access token reference" : `Token reference for ${host}`}
            placeholder={REFERENCE}
            value={setting.token}
            onChange={(event) => change({ token: event.target.value.trim() }, false)}
            onBlur={() => void save(draft)}
            className="min-w-64 flex-1"
          />
          <SecretSource onlyReferences value={setting.token} set={(value) => change({ token: value }, value === "")} />
          {provider === "bitbucket" && (
            <>
              <Input
                label="Atlassian email"
                value={setting.email}
                onChange={(event) => change({ email: event.target.value.trim() }, false)}
                onBlur={() => void save(draft)}
              />
              <Input
                label="Atlassian API token reference"
                placeholder={REFERENCE}
                value={setting.api_token}
                onChange={(event) => change({ api_token: event.target.value.trim() }, false)}
                onBlur={() => void save(draft)}
              />
              <SecretSource
                onlyReferences
                value={setting.api_token}
                set={(value) => change({ api_token: value }, value === "")}
              />
              {status && isWeb(status.link) && (
                <button className="rounded-sm text-accent-ink underline" onClick={() => void openLink("", status.link)}>
                  Create an API token with the required scopes
                </button>
              )}
            </>
          )}
        </span>
      </li>
    );
  };
  const projectPull = project ? draft.auto_pull_projects[project] : undefined;
  return (
    <section aria-label="Source control & issues" className="flex flex-col gap-4">
      <div className="flex items-center gap-2">
        <h3 className="flex-1 text-sm font-medium">Hosts</h3>
        <span className="text-xs text-secondary">{hosts.data?.git || (hosts.data ? "Git is not installed" : "")}</span>
        <Button variant="ghost" size="sm" disabled={hosts.isFetching} onClick={() => setRescan(rescan + 1)}>
          {hosts.isFetching ? "Scanning..." : "Rescan"}
        </Button>
      </div>
      {hosts.isError && <p className="text-sm text-danger">{String(hosts.error)}</p>}
      <ul aria-label="Hosts" className="flex flex-col gap-2">
        {PROVIDERS.map(([provider, , host]) =>
          hostRow(
            host,
            provider,
            hosts.data?.hosts.find((each) => each.provider === provider),
          ),
        )}
        {extra.map((host) =>
          hostRow(
            host.host,
            host.provider,
            hosts.data?.hosts.find((each) => each.provider === host.provider),
          ),
        )}
      </ul>
      <div role="group" aria-label="Add a self-hosted host" className="flex flex-wrap items-end gap-2">
        <Input
          label="Self-hosted host"
          placeholder="github.example.com"
          value={newHost}
          onChange={(event) => setNewHost(event.target.value)}
          className="flex-1"
        />
        <Pick
          label="Host kind"
          value={newProvider}
          options={PROVIDERS.slice(0, 3).map(([id, label]): [string, string] => [id, label])}
          onChange={(next) => setNewProvider(next as Provider)}
        />
        <Button
          variant="secondary"
          disabled={!newHost.trim()}
          onClick={() => {
            void save(withHost(draft, hostSetting(draft, newHost.trim(), newProvider), false));
            setNewHost("");
          }}
        >
          Add host
        </Button>
      </div>

      <h3 className="text-sm font-medium">{t("Accounts")}</h3>
      <p className="text-xs text-secondary">
        A repository's own account wins over its owner's, then the host's, then the CLI's active one. A saved token or a
        token in the environment wins over all of them.
      </p>
      <Textarea
        label="Accounts by owner"
        placeholder="github.com/acme = work-login"
        rows={2}
        defaultValue={mapLines(draft.owner_accounts)}
        onBlur={(event) => void set({ owner_accounts: linesMap(event.target.value) })}
      />
      <Textarea
        label="Accounts by repository"
        placeholder="github.com/acme/api = work-login"
        rows={2}
        defaultValue={mapLines(draft.repo_accounts)}
        onBlur={(event) => void set({ repo_accounts: linesMap(event.target.value) })}
      />

      <h3 className="text-sm font-medium">Commits and pull requests</h3>
      <GeneratorChoice task="vcs" />
      <Pick
        label="Writing style"
        value={draft.writing_style}
        options={[
          ["repo_conventions", "Follow the repository's conventions"],
          ["conventional_commits", "Conventional Commits"],
          ["custom", "Custom instructions"],
        ]}
        onChange={(style) => void set({ writing_style: style as WritingStyle })}
      />
      <Input
        label="Writing model"
        placeholder="Use the agent’s default model"
        value={draft.writer_model}
        onChange={(event) => edit({ writer_model: event.target.value })}
        onBlur={() => void save(draft)}
      />
      {draft.writing_style === "custom" && (
        <Textarea
          label="Writing instructions"
          rows={3}
          value={draft.writing_instructions}
          onChange={(event) => edit({ writing_instructions: event.target.value })}
          onBlur={() => void save(draft)}
        />
      )}
      {check(
        "Follow the repository's pull request template",
        draft.follow_templates,
        (on) => void set({ follow_templates: on }),
      )}
      {check(
        "Remove agent co-author credits from squash merges",
        draft.remove_agent_credits,
        (on) => void set({ remove_agent_credits: on }),
      )}
      {check("Show Git actions in the session", details.visible("gitActions"), () => details.toggle("gitActions"))}
      {check(
        "Open pull request links in the app",
        draft.pr_links_open_in_app,
        (on) => void set({ pr_links_open_in_app: on }),
      )}
      {check(
        "Pull automatically (fast-forward only, clean checkouts)",
        draft.auto_pull,
        (on) => void set({ auto_pull: on }),
      )}
      {project &&
        check(
          "Pull automatically in this project",
          projectPull ?? draft.auto_pull,
          (on) => void set({ auto_pull_projects: { ...draft.auto_pull_projects, [project]: on } }),
        )}
      <Pick
        label={t("Default merge method")}
        value={draft.merge_method}
        options={[
          ["", "The one last used in the repository"],
          ["squash", t("Squash and merge")],
          ["merge", "Create a merge commit"],
          ["rebase", t("Rebase and merge")],
        ]}
        onChange={(method) => void set({ merge_method: method })}
      />

      <h3 className="text-sm font-medium">Review guides (beta)</h3>
      {check("Offer a guide tab on pull requests", draft.review_guides, (on) => void set({ review_guides: on }))}
      {draft.review_guides && (
        <>
          <Pick
            label="Review agent"
            value={reviewer}
            options={[
              ["codex", "Codex"],
              ["claude", "Claude"],
            ]}
            onChange={(agent) => void set({ review_guide_model: agent })}
          />
          <Input
            label="Review model"
            placeholder="Use the review agent’s default"
            value={reviewModel.join(":")}
            onChange={(event) => edit({ review_guide_model: reviewer + ":" + event.target.value })}
            onBlur={() => void save(draft)}
          />
          <p className="text-xs text-secondary">
            The review agent reads a temporary copy of the pull request. Local edits and linked files stay out of the
            copy.
          </p>
          <Textarea
            label="Review guide instructions"
            rows={2}
            value={draft.review_guide_instructions}
            onChange={(event) => edit({ review_guide_instructions: event.target.value })}
            onBlur={() => void save(draft)}
          />
        </>
      )}

      <h3 className="text-sm font-medium">Linear</h3>
      <ul aria-label="Linear workspaces" className="flex flex-col gap-2">
        {draft.linear.map((linear, at) => {
          const change = (part: Partial<typeof linear>, now: boolean) => {
            const next = {
              ...draft,
              linear: draft.linear.map((each, index) => (index === at ? { ...each, ...part } : each)),
            };
            return now ? void save(next) : setDraft(next);
          };
          return (
            <li key={at} className="flex flex-wrap items-end gap-2">
              <Input
                label="Workspace name"
                value={linear.name}
                onChange={(event) => change({ name: event.target.value }, false)}
                onBlur={() => void save(draft)}
              />
              <Input
                label="Linear API key reference"
                placeholder={REFERENCE}
                value={linear.key}
                onChange={(event) => change({ key: event.target.value.trim() }, false)}
                onBlur={() => void save(draft)}
                className="min-w-64 flex-1"
              />
              <SecretSource onlyReferences value={linear.key} set={(value) => change({ key: value }, value === "")} />
              {project && (
                <Input
                  label="Linear teams for this project"
                  placeholder="ENG, OPS"
                  defaultValue={(linear.teams[project] ?? []).join(", ")}
                  onBlur={(event) => change({ teams: { ...linear.teams, [project]: list(event.target.value) } }, true)}
                />
              )}
              <Button
                variant="ghost"
                size="sm"
                onClick={() => void set({ linear: draft.linear.filter((_, index) => index !== at) })}
              >
                {t("Remove")}
              </Button>
            </li>
          );
        })}
      </ul>
      <span>
        <Button
          variant="ghost"
          size="sm"
          onClick={() => edit({ linear: [...draft.linear, { name: "", key: "", teams: {} }] })}
        >
          Add Linear workspace
        </Button>
      </span>

      <h3 className="text-sm font-medium">Jira</h3>
      <ul aria-label="Jira sites" className="flex flex-col gap-2">
        {draft.jira.map((jira, at) => {
          const change = (part: Partial<typeof jira>, now: boolean) => {
            const next = {
              ...draft,
              jira: draft.jira.map((each, index) => (index === at ? { ...each, ...part } : each)),
            };
            return now ? void save(next) : setDraft(next);
          };
          return (
            <li key={at} className="flex flex-wrap items-end gap-2">
              <Input
                label="Jira site"
                placeholder="yourteam.atlassian.net"
                value={jira.site}
                onChange={(event) => change({ site: event.target.value.trim() }, false)}
                onBlur={() => void save(draft)}
              />
              <Input
                label="Jira email"
                value={jira.email}
                onChange={(event) => change({ email: event.target.value.trim() }, false)}
                onBlur={() => void save(draft)}
              />
              <Input
                label="Jira API token reference"
                placeholder={REFERENCE}
                value={jira.token}
                onChange={(event) => change({ token: event.target.value.trim() }, false)}
                onBlur={() => void save(draft)}
                className="min-w-64 flex-1"
              />
              <SecretSource onlyReferences value={jira.token} set={(value) => change({ token: value }, value === "")} />
              {project && (
                <Input
                  label="Jira projects for this project"
                  placeholder="ENG, SUP"
                  defaultValue={(jira.projects[project] ?? []).join(", ")}
                  onBlur={(event) =>
                    change({ projects: { ...jira.projects, [project]: list(event.target.value) } }, true)
                  }
                />
              )}
              <Button
                variant="ghost"
                size="sm"
                onClick={() => void set({ jira: draft.jira.filter((_, index) => index !== at) })}
              >
                {t("Remove")}
              </Button>
            </li>
          );
        })}
      </ul>
      <span>
        <Button
          variant="ghost"
          size="sm"
          onClick={() => edit({ jira: [...draft.jira, { site: "", email: "", token: "", projects: {} }] })}
        >
          Add Jira site
        </Button>
      </span>
      {error && (
        <p role="alert" className="text-sm whitespace-pre-wrap text-danger">
          {error}
        </p>
      )}
      {note && !error && (
        <p role="status" className="text-xs text-secondary">
          {note}
        </p>
      )}
    </section>
  );
}
