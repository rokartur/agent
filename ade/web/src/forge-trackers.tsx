// Source control → Issue trackers. Adapted from T3 Code, apps/web/src/components/settings/IssueTrackerSettings.tsx at
// 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { Button } from "@rokartur/ui/button";
import { useState } from "react";
import type { ForgeJira, ForgeLinear } from "./forge-ipc";
import { listed, withPart } from "./forge-settings-model";
import { ForgeRow, TextRow, type ForgeDraft } from "./forge-settings-parts";
import { useTranslation } from "./internationalization";
import { SettingsGroup, SettingsRow, SettingsSection } from "./settings-layout";

const REFERENCE = "keychain:<service>";
const NO_LINEAR: ForgeLinear = { name: "", key: "", teams: {} };
const NO_JIRA: ForgeJira = { site: "", email: "", token: "", projects: {} };

export function IssueTrackers({ forge, project }: { forge: ForgeDraft; project: string }) {
  const t = useTranslation();
  const { linear, jira } = forge.settings;
  const connected = linear.filter((account) => account.key);
  const sites = jira.filter((account) => account.token);
  return (
    <SettingsSection id="issue-trackers" title={t("Issue trackers")}>
      <SettingsGroup>
        <ForgeRow
          mark="linear"
          name="Linear"
          ready={connected.length > 0}
          summary={
            connected.length
              ? connected.map((account) => account.name || "Linear").join(", ")
              : t("Not connected. Add your personal API key to list its issues.")
          }
        >
          {(linear.length ? linear : [NO_LINEAR]).map((account, at) => (
            <LinearAccount key={at} {...{ forge, project, account, at }} />
          ))}
          {linear.length > 0 && <AddAccount onAdd={() => forge.edit({ linear: [...linear, NO_LINEAR] })} />}
        </ForgeRow>
        <ForgeRow
          mark="jira"
          name="Jira"
          ready={sites.length > 0}
          summary={
            sites.length
              ? sites.map((account) => account.site).join(", ")
              : t("Not connected. Add your API token to list its issues.")
          }
        >
          {(jira.length ? jira : [NO_JIRA]).map((account, at) => (
            <JiraAccount key={at} {...{ forge, project, account, at }} />
          ))}
          {jira.length > 0 && <AddAccount onAdd={() => forge.edit({ jira: [...jira, NO_JIRA] })} />}
        </ForgeRow>
      </SettingsGroup>
    </SettingsSection>
  );
}

type AccountProps<T> = { forge: ForgeDraft; project: string; account: T; at: number };

function LinearAccount({ forge, project, account, at }: AccountProps<ForgeLinear>) {
  const t = useTranslation();
  const { linear } = forge.settings;
  const patch = (part: Partial<ForgeLinear>) => ({ linear: withPart(linear, at, part, NO_LINEAR) });
  return (
    <div className="forge-account">
      <TextRow
        title={t("Workspace name")}
        value={account.name}
        onEdit={(name) => forge.edit(patch({ name }))}
        onCommit={forge.commit}
      />
      <TextRow
        title={t("Personal API key")}
        description={t("Where the key is kept: a keychain: or op:// reference.")}
        placeholder={REFERENCE}
        value={account.key}
        onEdit={(key) => forge.edit(patch({ key: key.trim() }))}
        onCommit={forge.commit}
        secret={{ clear: () => forge.set(patch({ key: "" })) }}
      />
      {project && (
        <ScopesRow
          title={t("Teams for this project")}
          placeholder="ENG, OPS"
          scopes={account.teams[project]}
          onSave={(teams) => forge.set(patch({ teams: { ...account.teams, [project]: teams } }))}
        />
      )}
      {at < linear.length && (
        <Disconnect
          label={t("Disconnect {tracker}", { tracker: account.name || "Linear" })}
          onClick={() => forge.set({ linear: linear.filter((_, index) => index !== at) })}
        />
      )}
    </div>
  );
}

function JiraAccount({ forge, project, account, at }: AccountProps<ForgeJira>) {
  const t = useTranslation();
  const { jira } = forge.settings;
  const patch = (part: Partial<ForgeJira>) => ({ jira: withPart(jira, at, part, NO_JIRA) });
  return (
    <div className="forge-account">
      <TextRow
        title={t("Site")}
        placeholder="yourteam.atlassian.net"
        value={account.site}
        onEdit={(site) => forge.edit(patch({ site: site.trim() }))}
        onCommit={forge.commit}
      />
      <TextRow
        title={t("Email")}
        value={account.email}
        onEdit={(email) => forge.edit(patch({ email: email.trim() }))}
        onCommit={forge.commit}
      />
      <TextRow
        title={t("API token")}
        description={t("Where the token is kept: a keychain: or op:// reference.")}
        placeholder={REFERENCE}
        value={account.token}
        onEdit={(token) => forge.edit(patch({ token: token.trim() }))}
        onCommit={forge.commit}
        secret={{ clear: () => forge.set(patch({ token: "" })) }}
      />
      {project && (
        <ScopesRow
          title={t("Jira projects for this project")}
          placeholder="ENG, SUP"
          scopes={account.projects[project]}
          onSave={(projects) => forge.set(patch({ projects: { ...account.projects, [project]: projects } }))}
        />
      )}
      {at < jira.length && (
        <Disconnect
          label={t("Disconnect {tracker}", { tracker: account.site || "Jira" })}
          onClick={() => forge.set({ jira: jira.filter((_, index) => index !== at) })}
        />
      )}
    </div>
  );
}

function ScopesRow({
  title,
  placeholder,
  scopes = [],
  onSave,
}: {
  title: string;
  placeholder: string;
  scopes?: string[];
  onSave: (scopes: string[]) => void;
}) {
  const t = useTranslation();
  const [draft, setDraft] = useState<string>();
  return (
    <TextRow
      title={title}
      description={t("Their issues list beside the repository's own.")}
      placeholder={placeholder}
      value={draft ?? scopes.join(", ")}
      onEdit={setDraft}
      onCommit={() => {
        if (draft === undefined) return;
        setDraft(undefined);
        onSave(listed(draft));
      }}
    />
  );
}

function Disconnect({ label, onClick }: { label: string; onClick: () => void }) {
  return (
    <div className="flex justify-end py-2">
      <Button size="sm" variant="ghost" onClick={onClick}>
        {label}
      </Button>
    </div>
  );
}

function AddAccount({ onAdd }: { onAdd: () => void }) {
  const t = useTranslation();
  return (
    <SettingsRow
      title={t("Add another account")}
      control={
        <Button size="sm" variant="secondary" onClick={onAdd}>
          {t("Add account")}
        </Button>
      }
    />
  );
}
