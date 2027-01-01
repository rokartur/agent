import { CodexVisualApprovals } from "./settings-codex-visual";
import { AgentDefaults } from "./agent-defaults";
// Settings → Tools (T3's Tools settings, on Agent's own files): the MCP servers sessions get, servers found in
// other agents' configs, skills with their profiles, plugins, hooks, language servers and Code mode. Everything is
// read and written in Rust (`tool-settings-ipc.ts`); the page holds no secret it did not get typed. Contract:
// plans/ade-t3-evidence/tool-settings.md.
import type { SkillScope } from "./skill-visibility";
import { AlertContent, AlertDescription, AlertIcon, AlertRoot, AlertTitle } from "@rokartur/ui/alert";
import { Badge } from "@rokartur/ui/badge";
import { Button } from "@rokartur/ui/button";
import { SkeletonPlaceholder } from "@rokartur/ui/skeleton";
import { Switch } from "@rokartur/ui/switch";
import { invoke } from "@tauri-apps/api/core";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useCallback, useEffect, useRef, useState } from "react";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { ToolExtras } from "./tool-settings-extras";
import {
  approveMcpServer,
  removeMcpServer,
  saveMcpServer,
  setMcpServerEnabled,
  setExternalImports,
  setProjectTrust,
  signOutMcpServer,
  toolSettingsView,
  type FoundServer,
  type McpScope,
  type McpServerRow,
  type ToolSettingsView,
} from "./tool-settings-ipc";
import { ConfirmDialog, GroupNote, Mono, StateBadge, ToolRow, ToolSection } from "./tool-settings-layout";
import { McpServerDialog, type ServerDialogMode } from "./tool-settings-mcp-dialog";
import {
  SCOPE_LABEL,
  draftFromFound,
  draftFromSpec,
  emptyDraft,
  folderName,
  isProjectScope,
  serverState,
} from "./tool-settings-model";
import { McpSignIn } from "./mcp-sign-in";
import { ToolSkills } from "./tool-settings-skills";
import "./tool-settings.css";
import { ManagedBy } from "./managed-policy";

/** Runs one change, shows what went wrong, and reads the files again either way. Resolves whether it worked. */
export type Act = (what: string, run: () => Promise<unknown>) => Promise<boolean>;

export const TOOL_SETTINGS_KEY = "tool-settings";

function errorText(error: unknown): string {
  if (typeof error === "string" && error.trim()) return error;
  if (error instanceof Error && error.message.trim()) return error.message;
  return "It failed without saying why.";
}

export function ToolSettingsPage({
  close,
  project,
  skillScope,
}: {
  close: () => void;
  project?: string;
  skillScope?: SkillScope;
}) {
  const t = useTranslation();
  const root = useRef<HTMLElement>(null);
  const queryClient = useQueryClient();
  const query = useQuery({
    queryKey: [TOOL_SETTINGS_KEY, project ?? null],
    queryFn: () => toolSettingsView(project ?? null),
  });
  const [failure, setFailure] = useState<string | null>(null);

  const refresh = useCallback(() => {
    void queryClient.invalidateQueries({ queryKey: [TOOL_SETTINGS_KEY] });
  }, [queryClient]);

  const act: Act = useCallback(
    async (what, run) => {
      setFailure(null);
      try {
        await run();
        return true;
      } catch (error) {
        setFailure(`${what} failed. ${errorText(error)}`);
        return false;
      } finally {
        await queryClient.invalidateQueries({ queryKey: [TOOL_SETTINGS_KEY] });
        void queryClient.invalidateQueries({ queryKey: ["settings"] });
      }
    },
    [queryClient],
  );

  useEffect(() => {
    root.current?.focus({ preventScroll: true });
  }, []);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || event.defaultPrevented || event.isComposing) return;
      // A dialog of the page closes itself first.
      if (document.querySelector('[role="dialog"]:not(.page-modal), [role="alertdialog"]')) return;
      event.preventDefault();
      close();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [close]);

  const view = query.data;
  return (
    <section
      ref={root}
      role="region"
      aria-label={t("Tools")}
      tabIndex={-1}
      className="tool-settings-page tool-settings-scroll min-h-0 flex-1 overflow-y-auto bg-background outline-none"
    >
      <div className="tool-settings-column">
        <header className="flex flex-wrap items-center gap-x-3 gap-y-2 px-3 sm:px-4">
          <div className="min-w-0 flex-1">
            <h1 className="truncate text-lg font-semibold">{t("Tools")}</h1>
            <p className="truncate text-xs text-secondary" title={project}>
              {project ? `This device and ${folderName(project)}` : t("This device")}
            </p>
          </div>
          <Button variant="ghost" size="sm" onClick={refresh} loading={query.isFetching} title="Read the files again">
            <span className="flex items-center gap-1.5">
              <Icon name="refresh-cw" />
              {t("Refresh")}
            </span>
          </Button>
          <Button variant="secondary" size="sm" onClick={close} title={t("Done (Esc)")}>
            {t("Done")}
          </Button>
        </header>

        {failure && (
          <AlertRoot tone="danger">
            <AlertIcon />
            <AlertContent>
              <AlertTitle>Nothing was changed</AlertTitle>
              <AlertDescription>{failure}</AlertDescription>
            </AlertContent>
            <Button variant="ghost" size="icon-sm" aria-label={t("Dismiss")} onClick={() => setFailure(null)}>
              <Icon name="close" />
            </Button>
          </AlertRoot>
        )}

        {query.isError && !view && (
          <AlertRoot tone="danger">
            <AlertIcon />
            <AlertContent>
              <AlertTitle>Could not read the Agent's files</AlertTitle>
              <AlertDescription>{errorText(query.error)}</AlertDescription>
            </AlertContent>
            <Button variant="secondary" size="sm" onClick={refresh}>
              {t("Try again")}
            </Button>
          </AlertRoot>
        )}

        {!view && !query.isError && <Loading />}

        {view && <Loaded view={view} project={project} act={act} skillScope={skillScope} />}
      </div>
    </section>
  );
}

function Loading() {
  return (
    <div aria-busy="true" aria-label="Reading the Agent's files" className="flex flex-col gap-8">
      {[0, 1, 2].map((key) => (
        <div key={key} className="flex flex-col gap-3">
          <SkeletonPlaceholder className="h-5 w-40 rounded-sm" />
          <SkeletonPlaceholder className="h-28 w-full rounded-surface" />
        </div>
      ))}
    </div>
  );
}

function Loaded({
  view,
  project,
  act,
  skillScope,
}: {
  view: ToolSettingsView;
  project: string | undefined;
  act: Act;
  skillScope?: SkillScope;
}) {
  return (
    <>
      {view.settings_error && (
        <AlertRoot tone="warning">
          <AlertIcon />
          <AlertContent>
            <AlertTitle>settings.json can't be read</AlertTitle>
            <AlertDescription>
              {view.settings_error} Changes that write it are refused until it is fixed, so nothing in it is lost.
            </AlertDescription>
          </AlertContent>
        </AlertRoot>
      )}
      {view.project && project && <Trust cli={view.plugins.cli} info={view.project} project={project} act={act} />}
      <AgentDefaults area="tools" />
      {project && <CodexVisualApprovals key={project} project={project} />}
      <McpSections view={view} project={project} act={act} />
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
  const [asking, setAsking] = useState(false);
  return (
    <ToolSection
      id="tools-trust"
      title="This project"
      description={
        <>
          Trust covers <Mono>{info.trust_root}</Mono>, the folder Agent records in <Mono>trusted_projects</Mono>.
        </>
      }
    >
      <ToolRow
        title={
          <>
            {folderName(info.path)}
            <StateBadge label={info.trusted ? "Trusted" : "Not trusted"} tone={info.trusted ? "success" : "warning"} />
          </>
        }
        label={`Trust ${folderName(info.path)}`}
        description={
          info.trusted
            ? "Sessions here load the project's skills, MCP servers and settings."
            : "Sessions here skip the project's own skills and settings until you trust it. Its MCP servers still each need your approval."
        }
        control={
          info.trusted ? (
            <Button
              variant="ghost"
              size="sm"
              onClick={() => void act("Untrusting the project", () => setProjectTrust(project, false))}
            >
              Stop trusting
            </Button>
          ) : (
            <Button variant="secondary" size="sm" onClick={() => setAsking(true)}>
              Trust project…
            </Button>
          )
        }
      >
        {!info.trusted && info.untrusted_files.length > 0 && (
          <div className="pt-3 text-xs text-secondary">
            Not loaded yet:
            <ul className="mt-1 flex flex-col gap-0.5">
              {info.untrusted_files.map((file) => (
                <li key={file}>
                  <Mono>{file}</Mono>
                </li>
              ))}
            </ul>
          </div>
        )}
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
          title={`Trust ${folderName(info.trust_root)}?`}
          description="Its files can then add skills, hooks and settings to every session started in it, as Agent does after /trust."
          confirmLabel="Trust project"
          onConfirm={() => act("Trusting the project", () => setProjectTrust(project, true))}
          onClose={() => setAsking(false)}
        >
          {info.untrusted_files.length > 0 && (
            <ul className="flex flex-col gap-0.5 text-xs">
              {info.untrusted_files.map((file) => (
                <li key={file}>
                  <Mono>{file}</Mono>
                </li>
              ))}
            </ul>
          )}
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
  const answer = (value: boolean) => void act("Saving the answer", () => setExternalImports(project, value));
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
              "New sessions here read the files that AGENTS.md or CLAUDE.md imports with @path. The model gets their text.",
            )
          : t("AGENTS.md or CLAUDE.md imports files with @path. Sessions here leave them out unless you allow it.")
      }
      control={
        <div className="flex gap-2">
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
        </div>
      }
    >
      {error && (
        <p role="alert" className="pt-3 text-xs text-danger">
          {error}
        </p>
      )}
      {files.length > 0 && (
        <ul className="flex flex-col gap-0.5 pt-3 text-xs text-secondary">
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

type Asking =
  | { kind: "remove"; row: McpServerRow }
  | { kind: "approve"; row: McpServerRow }
  | { kind: "sign-out"; row: McpServerRow };

function McpSections({ view, project, act }: { view: ToolSettingsView; project: string | undefined; act: Act }) {
  const t = useTranslation();
  const [dialog, setDialog] = useState<ServerDialogMode | null>(null);
  const [asking, setAsking] = useState<Asking | null>(null);
  const scopes: McpScope[] = project ? ["global", "project_agents", "project"] : ["global"];
  const pathOf = (scope: McpScope) => view.mcp.files.find((file) => file.scope === scope)?.path;
  const namesIn = (scope: McpScope) => {
    const path = pathOf(scope);
    return path ? view.mcp.servers.filter((row) => row.origins.includes(path)).map((row) => row.name) : [];
  };
  const global = view.mcp.servers.filter((row) => !isProjectScope(row.scope));
  const local = view.mcp.servers.filter((row) => isProjectScope(row.scope));
  const fileNote = (scope: McpScope) => {
    const file = view.mcp.files.find((item) => item.scope === scope);
    return file ? <Mono>{file.path}</Mono> : <Mono>{SCOPE_LABEL[scope]}</Mono>;
  };
  const rowProps = {
    project,
    act,
    onEdit: (row: McpServerRow) =>
      setDialog({
        kind: "edit",
        draft: draftFromSpec(row.name, row.scope, row.spec),
        original: { scope: row.scope, name: row.name, spec: row.spec },
      }),
    onAsk: setAsking,
  };

  return (
    <>
      <ToolSection
        id="tools-mcp"
        title={t("MCP servers")}
        description={<>Every session on this device gets these, from {fileNote("global")}.</>}
        action={
          <Button variant="secondary" size="sm" onClick={() => setDialog({ kind: "add", draft: emptyDraft("global") })}>
            <span className="flex items-center gap-1.5">
              <Icon name="plus" />
              {t("Add server")}
            </span>
          </Button>
        }
      >
        {global.length === 0 && (
          <GroupNote>No MCP servers yet. Add one, or bring one over from another agent below.</GroupNote>
        )}
        {global.map((row) => (
          <ServerRow key={row.name} row={row} {...rowProps} />
        ))}
        {view.mcp.errors.map((error) => (
          <GroupNote key={error} tone="warning">
            {error}
          </GroupNote>
        ))}
      </ToolSection>

      {project && (
        <ToolSection
          id="tools-mcp-project"
          title="This project's servers"
          description={
            <>
              {t("From")} {fileNote("project")} and {fileNote("project_agents")}. A server the project's files define
              runs only after you approve it, and again whenever its entry changes.
            </>
          }
          action={
            <Button
              variant="secondary"
              size="sm"
              onClick={() => setDialog({ kind: "add", draft: emptyDraft("project_agents") })}
            >
              <span className="flex items-center gap-1.5">
                <Icon name="plus" />
                Add to project
              </span>
            </Button>
          }
        >
          {local.length === 0 && <GroupNote>This project defines no servers of its own.</GroupNote>}
          {local.map((row) => (
            <ServerRow key={row.name} row={row} {...rowProps} />
          ))}
        </ToolSection>
      )}

      <FoundSection
        found={view.mcp.found}
        onAdd={(found) =>
          setDialog({
            kind: "add",
            draft: draftFromFound(found, found.project && project ? "project_agents" : "global"),
            source: found.agents.join(", "),
          })
        }
      />

      {dialog && (
        <McpServerDialog
          mode={dialog}
          project={project}
          scopes={scopes}
          namesIn={namesIn}
          onSave={(input) =>
            act(dialog.kind === "edit" ? "Saving the server" : "Adding the server", () => saveMcpServer(input))
          }
          onClose={() => setDialog(null)}
        />
      )}
      {asking?.kind === "remove" && (
        <ConfirmDialog
          title={`Remove ${asking.row.name}?`}
          description={`Its entry is deleted from ${pathOf(asking.row.scope) ?? SCOPE_LABEL[asking.row.scope]}. Running sessions keep it until they reload.`}
          confirmLabel={t("Remove")}
          danger
          onConfirm={() =>
            act("Removing the server", () => removeMcpServer(project ?? null, asking.row.scope, asking.row.name))
          }
          onClose={() => setAsking(null)}
        />
      )}
      {asking?.kind === "approve" && asking.row.approval && project && (
        <ConfirmDialog
          title={`Approve ${asking.row.name}?`}
          description="Sessions in this project will run exactly this entry. If the project's files change it, it waits for your approval again."
          confirmLabel={t("Approve")}
          onConfirm={() =>
            act("Approving the server", () =>
              approveMcpServer(project, asking.row.name, asking.row.approval?.key ?? ""),
            )
          }
          onClose={() => setAsking(null)}
        >
          <pre className="tool-settings-entry" tabIndex={0} role="group" aria-label="The entry to approve">
            {asking.row.approval.entry}
          </pre>
        </ConfirmDialog>
      )}
      {asking?.kind === "sign-out" && (
        <ConfirmDialog
          title={`Sign out of ${asking.row.name}?`}
          description="The stored login is deleted from ~/.agents/mcp-auth.json on this device. Nothing is sent to the server. Sign in again from Agent's /mcp."
          confirmLabel="Sign out"
          danger
          onConfirm={() => act("Signing out", () => signOutMcpServer(project ?? null, asking.row.name))}
          onClose={() => setAsking(null)}
        />
      )}
    </>
  );
}

function ServerRow({
  row,
  project,
  act,
  onEdit,
  onAsk,
}: {
  row: McpServerRow;
  project: string | undefined;
  act: Act;
  onEdit: (row: McpServerRow) => void;
  onAsk: (asking: Asking) => void;
}) {
  const t = useTranslation();
  const state = serverState(row);
  const localOAuth =
    row.transport === "http" &&
    row.scope === "global" &&
    row.file_enabled &&
    !row.disabled &&
    !row.error &&
    !row.project_off &&
    !row.spec.url_hidden &&
    !/[#?@$]/.test(row.target);
  const waiting = !!row.approval && !row.approval.approved;
  return (
    <ToolRow
      label={`MCP server ${row.name}`}
      title={
        <>
          {row.name}
          <StateBadge {...state} />
          <Badge tone="neutral" size="sm">
            {row.transport === "http" ? "HTTP" : row.transport === "stdio" ? t("Command") : "Unsupported"}
          </Badge>
        </>
      }
      description={state.detail}
      status={
        <span className="flex min-w-0 flex-col gap-0.5">
          <span className="tool-settings-target" title={row.target}>
            {row.target}
          </span>
          <span>
            In <Mono>{SCOPE_LABEL[row.scope]}</Mono>
            {row.origins.length > 1 && (
              <>
                {" "}
                · also in {row.origins.length - 1} other file{row.origins.length > 2 ? "s" : ""}
              </>
            )}
            {row.transport === "http" && !localOAuth && !row.signed_in && !row.error && (
              <> · If it asks for a login, sign in from Agent's /mcp.</>
            )}
          </span>
        </span>
      }
      control={
        <>
          {waiting && (
            <Button variant="secondary" size="sm" onClick={() => onAsk({ kind: "approve", row })}>
              Review…
            </Button>
          )}
          {localOAuth && !row.signed_in && <McpSignIn key={row.target} name={row.name} url={row.target} />}
          {row.signed_in && (
            <Button variant="ghost" size="sm" onClick={() => onAsk({ kind: "sign-out", row })}>
              Sign out
            </Button>
          )}
          {project && !waiting && !row.disabled && (
            <Button
              variant="ghost"
              size="sm"
              title={row.project_off ? "Let this project use it" : "Keep it off in this project alone"}
              onClick={() =>
                void act("Switching the server for this project", () =>
                  setMcpServerEnabled(project, row.name, row.project_off, true),
                )
              }
            >
              {row.project_off ? "Use here" : "Off here"}
            </Button>
          )}
          {!row.error && (
            <Button variant="ghost" size="sm" onClick={() => onEdit(row)}>
              {t("Edit")}
            </Button>
          )}
          <Button variant="ghost" size="sm" onClick={() => onAsk({ kind: "remove", row })}>
            {t("Remove")}
          </Button>
          <Switch
            aria-label={`${row.name} on for every project`}
            checked={!row.disabled}
            disabled={!!row.error}
            onCheckedChange={(on) =>
              void act(on ? "Turning the server on" : "Turning the server off", () =>
                setMcpServerEnabled(project ?? null, row.name, on, false),
              )
            }
          />
        </>
      }
    />
  );
}

function FoundSection({ found, onAdd }: { found: FoundServer[]; onAdd: (found: FoundServer) => void }) {
  type Rules = { disabled: string[]; locked: boolean };
  const key = ["provider-mcp-switches"];
  const client = useQueryClient();
  const rules = useQuery({
    queryKey: key,
    queryFn: () => invoke<Rules>("provider_mcp_switches", { name: null, disabled: null }),
  });
  const change = useMutation({
    mutationFn: (edit: { name: string; disabled: boolean }) => invoke<Rules>("provider_mcp_switches", edit),
    onSuccess: (next) => client.setQueryData(key, next),
  });
  const supported = (server: FoundServer) => server.agents.some((agent) => agent === "Claude" || agent === "Codex");
  const missing =
    rules.data?.disabled.filter((name) => !found.some((server) => server.name === name && supported(server))) ?? [];
  const control = (name: string) => (
    <Switch
      aria-label={name + " in new Claude and Codex sessions"}
      checked={!!rules.data && !rules.data.disabled.includes(name)}
      disabled={!rules.data || rules.data.locked || change.isPending}
      onCheckedChange={(on) => change.mutate({ name, disabled: !on })}
    />
  );
  return (
    <ToolSection
      id="tools-found"
      title="Found in your agents"
      description="Servers set up in Claude Code, Codex, Cursor, Kiro, Antigravity and fx on this device. Adding one copies its entry; values written into the other file are left for you to enter."
    >
      {(missing.length > 0 || found.some(supported)) && (
        <GroupNote>
          Switches apply by name to agent-defined servers in new Claude Code and Codex sessions on this device. They do
          not change the original files or enable servers disabled there.
        </GroupNote>
      )}
      {rules.data?.locked && (
        <GroupNote>
          <ManagedBy />
        </GroupNote>
      )}
      {(rules.error || change.error) && <p role="alert">{errorText(rules.error ?? change.error)}</p>}
      {missing.map((name) => (
        <ToolRow
          key={name}
          title={name}
          label={"Disabled server " + name}
          description="Disabled on this device. No matching configuration was found."
          control={control(name)}
        />
      ))}
      {found.length === 0 && <GroupNote>None of those agents has MCP servers set up here.</GroupNote>}
      {found.map((server) => (
        <ToolRow
          key={`${server.name}\u0000${server.project ?? ""}\u0000${server.target}`}
          label={`Found server ${server.name}`}
          title={
            <>
              {server.name}
              {server.added && <StateBadge label="Added" tone="success" />}
              {server.unsupported && <StateBadge label="Not supported" tone="danger" detail={server.unsupported} />}
              {server.disabled && <StateBadge label="Off there" tone="neutral" />}
            </>
          }
          description={
            <>
              {server.agents.join(", ")}
              {server.project && <> · project {folderName(server.project)}</>}
              {server.unsupported && <> · {server.unsupported}</>}
            </>
          }
          status={
            <span className="flex min-w-0 flex-col gap-0.5">
              <span className="tool-settings-target" title={server.target}>
                {server.target}
              </span>
              {server.values_to_enter.length > 0 && <span>To enter: {server.values_to_enter.join(", ")}</span>}
              {server.dropped.length > 0 && <span>Not carried over: {server.dropped.join(", ")}</span>}
            </span>
          }
          control={
            <>
              {supported(server) && control(server.name)}
              {!server.unsupported && (
                <Button variant={server.added ? "ghost" : "secondary"} size="sm" onClick={() => onAdd(server)}>
                  {server.added ? "Add again…" : "Add…"}
                </Button>
              )}
            </>
          }
        />
      ))}
    </ToolSection>
  );
}
