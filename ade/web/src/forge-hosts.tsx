// Source control → Version Control and Source control providers. Adapted from T3 Code,
// apps/web/src/components/settings/SourceControlSettings.tsx at 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { Button as IconButton } from "@rokartur/ui/prompt-input";
import { Switch } from "@rokartur/ui/switch";
import { useState } from "react";
import { cn } from "cn";
import { ChoiceSelect } from "./choice-select";
import type { ForgeHostSetting, ForgeHostStatus, ForgeHostsView, Provider } from "./forge-ipc";
import { DataCenterRow } from "./forge-data-center";
import { isWeb } from "./forge-model";
import { PROVIDERS } from "./forge-offers";
import { hostSetting, hostState, linesMap, mapLines, withHost } from "./forge-settings-model";
import { ForgeRow, TextRow, type ForgeDraft } from "./forge-settings-parts";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { openLink } from "./ipc";
import { platformContext } from "./keys-context";
import { GithubAppLogin } from "./settings-github-app";
import { AdvancedSettings, SettingsGroup, SettingsRow, SettingsSection, SettingsTooltip } from "./settings-layout";
import { ChoiceRow, SwitchRow } from "./settings-rows";

const REFERENCE = "keychain:<service>";
/** T3 Code's order on this page. */
const SHOWN: Provider[] = [
  "github",
  "cursor-origin",
  "gitlab",
  "gitcafe",
  "tanstack-source",
  "forgejo",
  "bitbucket",
  "bitbucket-data-center",
  "azure-devops",
];
const SELF_HOSTED: Provider[] = ["github", "gitlab", "forgejo"];
const named = (provider: Provider) => PROVIDERS.find(([id]) => id === provider)!;

export function VersionControl({ git, scanning, onScan }: { git: string; scanning: boolean; onScan: () => void }) {
  const t = useTranslation();
  return (
    <SettingsSection
      id="version-control"
      title={t("Version Control")}
      headerAction={
        <SettingsTooltip label={t("Rescan Git and hosting integrations")}>
          <IconButton
            size="icon-xs"
            variant="ghost"
            disabled={scanning}
            aria-label={t("Rescan server environment")}
            onClick={onScan}
          >
            <Icon name="refresh-cw" className={cn("size-3.5", scanning && "animate-spin motion-reduce:animate-none")} />
          </IconButton>
        </SettingsTooltip>
      }
    >
      <SettingsGroup>
        <ForgeRow
          mark="git"
          name="Git"
          version={git}
          ready={!!git}
          summary={git ? t("Available") : t("Not available on this server: {hint}", { hint: t("Install Git.") })}
          control={<Switch checked={!!git} disabled aria-label={t("{label} availability", { label: "Git" })} />}
        />
      </SettingsGroup>
    </SettingsSection>
  );
}

export function Hosts({ forge, scan }: { forge: ForgeDraft; scan: ForgeHostsView }) {
  const t = useTranslation();
  const { settings, set } = forge;
  const domains = new Set(PROVIDERS.map(([, , host]) => host));
  const own = settings.hosts.filter(
    (host) => host.provider !== "bitbucket-data-center" && !domains.has(host.host.toLowerCase()),
  );
  const statusOf = (provider: Provider) => scan.hosts.find((each) => each.provider === provider);
  return (
    <SettingsSection id="source-control-hosts" title={t("Source control providers")}>
      <SettingsGroup>
        {SHOWN.map((provider) => {
          if (provider === "bitbucket-data-center")
            return <DataCenterRow key={provider} forge={forge} status={statusOf(provider)} />;
          const [, label, host] = named(provider);
          return (
            <HostRow
              key={host}
              name={label}
              host={host}
              provider={provider}
              status={statusOf(provider)}
              forge={forge}
              known
            />
          );
        })}
        {own.map(({ host, provider }) => (
          <HostRow key={host} name={host} host={host} provider={provider} status={statusOf(provider)} forge={forge} />
        ))}
        <AdvancedSettings targetIds={["source-control-add-host", "source-control-accounts"]}>
          <AddHost forge={forge} />
          <SettingsRow
            id="source-control-accounts"
            title={t("Accounts by owner")}
            description={t(
              "Overrides the host's account for the repositories of one owner. One per line. A saved token, or one in the environment, wins over every account.",
            )}
          >
            <textarea
              aria-label={t("Accounts by owner")}
              className="settings-textarea"
              placeholder="github.com/acme = work-login"
              rows={2}
              defaultValue={mapLines(settings.owner_accounts)}
              onBlur={(event) => set({ owner_accounts: linesMap(event.target.value) })}
            />
          </SettingsRow>
          <SettingsRow
            title={t("Accounts by repository")}
            description={t("Overrides the owner's account for one repository. One per line.")}
          >
            <textarea
              aria-label={t("Accounts by repository")}
              className="settings-textarea"
              placeholder="github.com/acme/api = work-login"
              rows={2}
              defaultValue={mapLines(settings.repo_accounts)}
              onBlur={(event) => set({ repo_accounts: linesMap(event.target.value) })}
            />
          </SettingsRow>
        </AdvancedSettings>
      </SettingsGroup>
    </SettingsSection>
  );
}

function HostRow({
  name,
  host,
  provider,
  status,
  forge,
  known = false,
}: {
  name: string;
  host: string;
  provider: Provider;
  status?: ForgeHostStatus;
  forge: ForgeDraft;
  /** One of the public hosts, which the project pickers can offer. The others were added by hand. */
  known?: boolean;
}) {
  const t = useTranslation();
  const { settings, edit, commit, set } = forge;
  const setting = hostSetting(settings, host, provider);
  const patch = (part: Partial<ForgeHostSetting>) => ({
    hosts: withHost(settings, { ...setting, ...part }, known).hosts,
  });
  const state = status && hostState(setting, status, known);
  const line = state && t(...state.line);
  const accounts = (status?.accounts ?? []).filter((account) => account.host.toLowerCase() === host.toLowerCase());
  const logins = [...new Set([...accounts.map((account) => account.login), setting.account].filter(Boolean))];
  const cli = status?.cli;
  return (
    <ForgeRow
      mark={provider}
      name={name}
      version={status?.installed ? status.version : ""}
      badge={setting.disabled ? t("Off") : state?.signedOut ? t("Not authenticated") : ""}
      ready={!!state?.signedIn && !setting.disabled}
      summary={state?.missing ? t("Not available on this server: {hint}", { hint: t(state.missing) }) : line}
      control={
        known ? (
          <SettingsTooltip label={t("Offer when adding or publishing a project")}>
            <span className="inline-flex">
              <Switch
                aria-label={t("Offer {label} when adding or publishing a project", { label: name })}
                checked={settings.offered.includes(provider)}
                onCheckedChange={(on) =>
                  set({
                    offered: on
                      ? [...settings.offered, provider]
                      : settings.offered.filter((offered) => offered !== provider),
                  })
                }
              />
            </span>
          </SettingsTooltip>
        ) : (
          <Button
            size="sm"
            variant="ghost"
            onClick={() => set({ hosts: settings.hosts.filter((each) => each.host !== host) })}
          >
            {t("Remove")}
          </Button>
        )
      }
    >
      <SwitchRow
        title={t("Use this host")}
        description={t("Off hides pull requests, issues and Git actions for repositories on {host}.", { host })}
        checked={!setting.disabled}
        onChange={(on) => set(patch({ disabled: !on }))}
      />
      {host === "github.com" && !setting.disabled && platformContext().isDesktop && <GithubAppLogin />}
      {status && status.can.length === 0 && (
        <p className="forge-note">
          {t(
            "Agent recognizes this host's remotes. Listing its pull requests and acting on them is not available yet.",
          )}
        </p>
      )}
      {accounts
        .filter((account) => account.error)
        .map((account) => (
          <p key={account.login} role="alert" className="forge-note text-warning">
            {`${account.login}: ${account.error}`}
          </p>
        ))}
      {provider === "github" && (
        <ChoiceRow
          title={t("Account")}
          description={t("The `gh` login used for {host}. Owners and repositories can have their own under Advanced.", {
            host,
          })}
          value={setting.account}
          options={[
            { value: "", label: t("The CLI's active account") },
            ...logins.map((login) => ({ value: login, label: login })),
          ]}
          onChange={(account) => set(patch({ account }))}
        />
      )}
      <TextRow
        title={provider === "bitbucket" ? t("Access token") : t("Token")}
        description={
          provider === "bitbucket"
            ? t("Where the token is kept: a keychain: or op:// reference. It is used before the Atlassian API token.")
            : cli
              ? t(
                  "Where the token is kept: a keychain: or op:// reference. It is used before the environment and the {cli} login.",
                  { cli },
                )
              : t("Where the token is kept: a keychain: or op:// reference.")
        }
        placeholder={REFERENCE}
        value={setting.token}
        onEdit={(token) => edit(patch({ token: token.trim() }))}
        onCommit={commit}
        secret={{ clear: () => set(patch({ token: "" })) }}
      />
      {provider === "bitbucket" && (
        <>
          <TextRow
            title={t("Atlassian email")}
            description={t("The email of your Atlassian account. An API token needs it.")}
            value={setting.email}
            onEdit={(email) => edit(patch({ email: email.trim() }))}
            onCommit={commit}
          />
          <TextRow
            title={t("Atlassian API token")}
            description={
              <>
                {t("Where the token is kept: a keychain: or op:// reference.")}
                {status && isWeb(status.link) && (
                  <>
                    {" "}
                    <button type="button" className="forge-link" onClick={() => void openLink("", status.link)}>
                      {t("Create a token")}
                      <Icon name="external-link" className="size-3" />
                    </button>
                  </>
                )}
              </>
            }
            placeholder={REFERENCE}
            value={setting.api_token}
            onEdit={(token) => edit(patch({ api_token: token.trim() }))}
            onCommit={commit}
            secret={{ clear: () => set(patch({ api_token: "" })) }}
          />
        </>
      )}
    </ForgeRow>
  );
}

function AddHost({ forge }: { forge: ForgeDraft }) {
  const t = useTranslation();
  const [host, setHost] = useState("");
  const [provider, setProvider] = useState<Provider>("github");
  const add = () => {
    forge.set({ hosts: withHost(forge.settings, hostSetting(forge.settings, host.trim(), provider), false).hosts });
    setHost("");
  };
  return (
    <SettingsRow
      id="source-control-add-host"
      title={t("Self-hosted host")}
      description={t("GitHub Enterprise, GitLab or Forgejo on a domain of your own.")}
    >
      <form
        className="flex flex-wrap items-center gap-2"
        onSubmit={(event) => {
          event.preventDefault();
          if (host.trim()) add();
        }}
      >
        <div className="forge-field flex-1">
          <Input
            label={t("Self-hosted host")}
            hideLabel
            placeholder="github.example.com"
            spellCheck={false}
            value={host}
            onChange={(event) => setHost(event.target.value)}
          />
        </div>
        <ChoiceSelect
          label={t("Host kind")}
          value={provider}
          options={SELF_HOSTED.map((id) => ({ value: id, label: named(id)[1] }))}
          onChange={setProvider}
        />
        <Button size="sm" type="submit" variant="secondary" disabled={!host.trim()}>
          {t("Add host")}
        </Button>
      </form>
    </SettingsRow>
  );
}
