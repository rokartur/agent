// Settings → Source control & issues, in T3 Code's order: repositories, Git and the hosts with their sign-ins, the
// issue trackers, and how commits and pull requests are written. A field takes a `keychain:<service>` or
// `op://vault/item/field` reference, never a secret: Rust refuses anything else.
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { Hosts, VersionControl } from "./forge-hosts";
import { forgeHosts } from "./forge-ipc";
import { useForgeDraft, type ForgeDraft } from "./forge-settings-parts";
import { IssueTrackers } from "./forge-trackers";
import { Writing } from "./forge-writing";
import { useTranslation } from "./internationalization";
import { SettingsGroup, SettingsLoading, SettingsSection } from "./settings-layout";
import { ChoiceRow, SwitchRow } from "./settings-rows";

export function ForgeSettingsSection({ project = "" }: { project?: string }) {
  const [scans, setScans] = useState(0);
  const hosts = useQuery({
    queryKey: ["forge-hosts", scans],
    queryFn: () => forgeHosts(scans > 0),
    placeholderData: (before) => before,
  });
  const rescan = () => setScans((count) => count + 1);
  const { forge, problem } = useForgeDraft(rescan);
  if (problem) return <Problem error={problem} />;
  if (!forge) return <SettingsLoading />;
  return (
    <>
      <Repositories forge={forge} project={project} />
      {hosts.data ? (
        <>
          <VersionControl git={hosts.data.git} scanning={hosts.isFetching} onScan={rescan} />
          <Hosts forge={forge} scan={hosts.data} />
        </>
      ) : hosts.error ? (
        <Problem error={hosts.error} />
      ) : (
        <SettingsLoading />
      )}
      <IssueTrackers forge={forge} project={project} />
      <Writing forge={forge} />
    </>
  );
}

function Problem({ error }: { error: unknown }) {
  return (
    <p role="alert" className="settings-note text-danger">
      {String(error)}
    </p>
  );
}

function Repositories({ forge, project }: { forge: ForgeDraft; project: string }) {
  const t = useTranslation();
  const { settings, set } = forge;
  const { [project]: own, ...others } = settings.auto_pull_projects;
  const pulls = project ? (own ?? settings.auto_pull) : settings.auto_pull;
  const pull = (on: boolean) =>
    set(project ? { auto_pull_projects: { ...settings.auto_pull_projects, [project]: on } } : { auto_pull: on });
  const changed = project ? own !== undefined : settings.auto_pull;
  return (
    <SettingsSection id="repositories" title={t("Repositories")}>
      <SettingsGroup>
        <SwitchRow
          id="automatic-pull"
          title={t("Automatically pull")}
          description={t(
            "Keeps the default branch current when the checkout has no local changes or commits. Projects can override it.",
          )}
          checked={pulls}
          onChange={pull}
          reset={
            changed && {
              label: t("Reset default automatic pull to default"),
              run: () => set(project ? { auto_pull_projects: others } : { auto_pull: false }),
            }
          }
        />
        <SwitchRow
          id="remove-agent-credits-on-merge"
          title={t("Remove agent credits when merging")}
          description={t(
            "Remove recognized agent credit lines from squash messages on GitHub, keeping human co-authors. Includes auto-merge.",
          )}
          checked={settings.remove_agent_credits}
          onChange={(remove_agent_credits) => set({ remove_agent_credits })}
        />
        <ChoiceRow
          id="pull-request-merge-method"
          title={t("Default merge method")}
          description={t(
            "Pull requests start with this method. Last selected reuses whatever you chose most recently on this device.",
          )}
          value={settings.merge_method}
          options={[
            { value: "", label: t("Last selected") },
            { value: "merge", label: t("Create a merge commit") },
            { value: "squash", label: t("Squash and merge") },
            { value: "rebase", label: t("Rebase and merge") },
          ]}
          onChange={(merge_method) => set({ merge_method })}
          reset={
            !!settings.merge_method && {
              label: t("Reset default merge method to default"),
              run: () => set({ merge_method: "" }),
            }
          }
        />
      </SettingsGroup>
    </SettingsSection>
  );
}
