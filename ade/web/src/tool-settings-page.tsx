// Settings → Tools (T3's Tools settings, on Agent's own files): the MCP servers sessions get, servers found in
// other agents' configs, then what only ADE has: the project's trust, permissions, skills with their profiles, plugins,
// hooks, language servers and Code mode. Everything is read and written in Rust (`tool-settings-ipc.ts`); the page
// holds no secret it did not get typed. Contract: plans/ade-t3-evidence/tool-settings.md.
import { Button } from "@rokartur/ui/button";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useCallback, useState } from "react";
import { notify } from "./add-project-toasts";
import { AgentDefaults } from "./agent-defaults";
import { useTranslation } from "./internationalization";
import { pauseOffscreen } from "./motion";
import { CodexToolApprovals } from "./settings-codex-tools";
import { CodexVisualApprovals } from "./settings-codex-visual";
import { SettingsGroup, SettingsRow, SettingsSection } from "./settings-layout";
import type { SkillScope } from "./skill-visibility";
import { ToolExtras } from "./tool-settings-extras";
import { setExternalImports, setProjectTrust, toolSettingsView, type ToolSettingsView } from "./tool-settings-ipc";
import { ConfirmDialog, Mono, StateBadge, ToolRow, ToolSection } from "./tool-settings-layout";
import { errorText, folderName } from "./tool-settings-model";
import { McpSections, type SharedServers } from "./tool-settings-servers";
import { ToolSkills } from "./tool-settings-skills";
import "./tool-settings.css";

/** Runs one change, says what went wrong, and reads the files again either way. Resolves whether it worked. */
export type Act = (what: string, run: () => Promise<unknown>) => Promise<boolean>;

const TOOL_SETTINGS_KEY = "tool-settings";

export function ToolSettingsPage({
  shared,
  project,
  skillScope,
}: {
  shared: SharedServers;
  project?: string;
  skillScope?: SkillScope;
}) {
  const t = useTranslation();
  const client = useQueryClient();
  const query = useQuery({
    queryKey: [TOOL_SETTINGS_KEY, project ?? null],
    queryFn: () => toolSettingsView(project ?? null),
  });
  const act: Act = useCallback(
    async (what, run) => {
      try {
        await run();
        return true;
      } catch (error) {
        notify({ type: "error", title: t("{action} failed", { action: what }), description: errorText(error) });
        return false;
      } finally {
        await client.invalidateQueries({ queryKey: [TOOL_SETTINGS_KEY] });
        void client.invalidateQueries({ queryKey: ["settings"] });
      }
    },
    [client, t],
  );
  const refresh = () => void client.invalidateQueries({ queryKey: [TOOL_SETTINGS_KEY] });
  const view = query.data;

  if (!view)
    return (
      <SettingsSection id="tools-mcp" title={t("MCP servers")}>
        <SettingsGroup>
          {query.isError ? (
            <SettingsRow
              title={t("Couldn't check your MCP servers")}
              description={<span role="alert">{errorText(query.error)}</span>}
              control={
                <Button variant="secondary" size="sm" onClick={refresh}>
                  {t("Try again")}
                </Button>
              }
            />
          ) : (
            <SettingsRow
              title={
                <span role="status" data-settings-loading className="inline-flex items-center gap-2">
                  <span ref={pauseOffscreen} aria-hidden className="settings-spinner" />
                  {t("Checking your MCP servers…")}
                </span>
              }
            />
          )}
        </SettingsGroup>
      </SettingsSection>
    );

  return (
    <>
      {view.settings_error && (
        <p role="alert" className="settings-alert">
          {t("settings.json can't be read: {error}. Changes that write it are refused until it is fixed.", {
            error: view.settings_error,
          })}
        </p>
      )}
      <McpSections
        view={view}
        shared={shared}
        project={project}
        act={act}
        refresh={refresh}
        reading={query.isFetching}
      />
      {view.project && project && <Trust cli={view.plugins.cli} info={view.project} project={project} act={act} />}
      <AgentDefaults area="tools" />
      {project && <CodexToolApprovals key={`tools-${project}`} project={project} />}
      {project && <CodexVisualApprovals key={project} project={project} />}
      <ToolSkills view={view.skills} project={project} act={act} scope={skillScope} />
      <ToolExtras view={view} project={project} act={act} />
    </>
  );
}

function Trust({
  info,
  cli,
  project,
  act,
}: {
  info: NonNullable<ToolSettingsView["project"]>;
  cli: boolean;
  project: string;
  act: Act;
}) {
  const t = useTranslation();
  const [asking, setAsking] = useState(false);
  const folder = folderName(info.path);
  const waiting = info.untrusted_files.length > 0 && (
    <ul className="flex flex-col gap-0.5 text-xs text-muted">
      {info.untrusted_files.map((file) => (
        <li key={file}>
          <Mono>{file}</Mono>
        </li>
      ))}
    </ul>
  );
  return (
    <ToolSection id="tools-trust" title={t("This project")}>
      <ToolRow
        title={
          <>
            {folder}
            <StateBadge
              label={info.trusted ? t("Trusted") : t("Not trusted")}
              tone={info.trusted ? "success" : "warning"}
            />
          </>
        }
        label={t("Trust {name}", { name: folder })}
        description={
          info.trusted
            ? t("Threads here load the project's skills, MCP servers and settings.")
            : t(
                "Threads here skip the project's own skills and settings until you trust it. Its MCP servers still each need your approval.",
              )
        }
        status={<Mono>{info.trust_root}</Mono>}
        control={
          info.trusted ? (
            <Button
              variant="secondary"
              size="sm"
              onClick={() => void act(t("Untrusting the project"), () => setProjectTrust(project, false))}
            >
              {t("Stop trusting")}
            </Button>
          ) : (
            <Button variant="secondary" size="sm" onClick={() => setAsking(true)}>
              {t("Trust project…")}
            </Button>
          )
        }
      >
        {!info.trusted && waiting}
      </ToolRow>
      <ExternalImports
        imports={info.external_imports}
        // The Plugins section already says that the CLI is missing.
        error={cli ? info.external_imports.error : null}
        project={project}
        act={act}
      />
      {asking && (
        <ConfirmDialog
          title={t("Trust {name}?", { name: folderName(info.trust_root) })}
          description={t(
            "Its files can then add skills, hooks and settings to every thread started in it, as Agent does after /trust.",
          )}
          confirmLabel={t("Trust project")}
          onConfirm={() => act(t("Trusting the project"), () => setProjectTrust(project, true))}
          onClose={() => setAsking(false)}
        >
          {waiting}
        </ConfirmDialog>
      )}
    </ToolSection>
  );
}

/** What the CLI asks at start, once per project: may its AGENTS.md or CLAUDE.md import files from outside it. */
function ExternalImports({
  imports: { files, allowed },
  error,
  project,
  act,
}: {
  imports: NonNullable<ToolSettingsView["project"]>["external_imports"];
  error: string | null;
  project: string;
  act: Act;
}) {
  const t = useTranslation();
  if (!files.length && allowed === null && !error) return null;
  const answer = (value: boolean) => void act(t("Saving the answer"), () => setExternalImports(project, value));
  return (
    <ToolRow
      title={
        <>
          {t("Files from outside the project")}
          <StateBadge
            label={allowed ? t("Imported") : allowed === false ? t("Not imported") : t("Not answered")}
            tone={allowed ? "success" : "warning"}
          />
        </>
      }
      label={t("Files from outside the project")}
      description={
        allowed
          ? t(
              "New threads here read the files that AGENTS.md or CLAUDE.md imports with @path. The model gets their text.",
            )
          : t("AGENTS.md or CLAUDE.md imports files with @path. Threads here leave them out unless you allow it.")
      }
      status={
        error && (
          <span role="alert" className="text-danger">
            {error}
          </span>
        )
      }
      control={
        <>
          {allowed !== false && (
            <Button variant="ghost" size="sm" onClick={() => answer(false)}>
              {t("Don't import")}
            </Button>
          )}
          {allowed !== true && (
            <Button variant="secondary" size="sm" onClick={() => answer(true)}>
              {t("Import files")}
            </Button>
          )}
        </>
      }
    >
      {files.length > 0 && (
        <ul className="flex flex-col gap-0.5 text-xs text-muted">
          {files.map((file) => (
            <li key={file}>
              <Mono>{file}</Mono>
            </li>
          ))}
        </ul>
      )}
    </ToolRow>
  );
}
