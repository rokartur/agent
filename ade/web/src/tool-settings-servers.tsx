// The MCP servers of Settings → Tools: the ones that need attention, the project's own, every session's, and the ones
// the other agents' configs name. The tables are adapted from T3 Code,
// apps/web/src/components/settings/ToolsSettingsPanel.tsx at 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { Button } from "@rokartur/ui/button";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@rokartur/ui/menu";
import { SelectControl, SelectLabel, SelectPopup, SelectRoot, SelectTrigger } from "@rokartur/ui/select";
import { TooltipContent, TooltipRoot, TooltipTrigger } from "@rokartur/ui/tooltip";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { cn } from "cn";
import { useState, type ReactNode } from "react";
import { Brand, Icon } from "./icon";
import { useTranslation } from "./internationalization";
import type { SettingsView } from "./ipc";
import { ManagedBy } from "./managed-policy";
import { McpSignIn } from "./mcp-sign-in";
import { SettingsGroup, SettingsRow, SettingsSection, SettingsTooltip } from "./settings-layout";
import {
  approveMcpServer,
  removeMcpServer,
  saveMcpServer,
  setMcpServerEnabled,
  signOutMcpServer,
  type FoundServer,
  type McpScope,
  type McpServerRow,
  type ToolSettingsView,
} from "./tool-settings-ipc";
import { ConfirmDialog } from "./tool-settings-layout";
import { McpServerDialog, type ServerDialogMode } from "./tool-settings-mcp-dialog";
import {
  draftFromFound,
  draftFromSpec,
  emptyDraft,
  errorText,
  folderName,
  isProjectScope,
  needsAttention,
  SCOPE_LABEL,
  serverState,
  type Tone,
} from "./tool-settings-model";
import type { Act } from "./tool-settings-page";

/** The servers of settings.json, which every agent's sessions get beside the ones of `mcp.json`. */
export type SharedServers = {
  servers: SettingsView["mcp_servers"];
  add: (name: string, target: string) => Promise<boolean>;
  remove: (at: number) => Promise<boolean>;
};

type Asking =
  | { kind: "remove" | "approve" | "sign-out"; row: McpServerRow }
  | { kind: "remove-shared"; at: number; name: string };

type RowActions = {
  project: string | undefined;
  act: Act;
  onEdit: (row: McpServerRow) => void;
  onAsk: (asking: Asking) => void;
};

const TABLE =
  "@min-[42rem]/tools-table:grid @min-[42rem]/tools-table:grid-cols-[13rem_minmax(0,1fr)_max-content_max-content]";
const FOUND_TABLE =
  "@min-[42rem]/tools-table:grid @min-[42rem]/tools-table:grid-cols-[13rem_minmax(0,1fr)_minmax(9rem,11.5rem)_max-content]";
const SUBGRID =
  "@min-[42rem]/tools-table:col-span-full @min-[42rem]/tools-table:grid-cols-subgrid @min-[42rem]/tools-table:gap-x-4";
const ROW = cn(
  "grid min-h-10.5 grid-cols-[minmax(0,1fr)_auto] items-center gap-x-3 gap-y-0.5 px-4 py-2 transition-colors last:rounded-b-panel hover:bg-surface-muted/25 @min-[42rem]/tools-table:py-1.5",
  SUBGRID,
);
const ACTIONS =
  "col-start-2 row-span-3 row-start-1 flex items-center justify-end gap-1.5 @min-[42rem]/tools-table:col-start-4 @min-[42rem]/tools-table:row-span-1";
const ICON_BUTTON =
  "grid size-7 place-items-center rounded-md text-secondary hover:bg-surface-muted hover:text-foreground";

const NOTE_DOT: Readonly<Record<Tone, string>> = {
  neutral: "bg-muted/45",
  success: "bg-muted/45",
  info: "bg-muted/45",
  warning: "bg-warning",
  danger: "bg-danger",
};

const divided = (at: number) => (at > 0 ? "border-t border-border/50" : "@max-[42rem]/tools-table:rounded-t-panel");

export function McpSections({
  view,
  shared,
  project,
  act,
  refresh,
  reading,
}: {
  view: ToolSettingsView;
  shared: SharedServers;
  project: string | undefined;
  act: Act;
  refresh: () => void;
  reading: boolean;
}) {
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
  const troubled = view.mcp.servers.filter(needsAttention);
  const actions: RowActions = {
    project,
    act,
    onEdit: (row) =>
      setDialog({
        kind: "edit",
        draft: draftFromSpec(row.name, row.scope, row.spec),
        original: { scope: row.scope, name: row.name, spec: row.spec },
      }),
    onAsk: setAsking,
  };

  return (
    <>
      {(troubled.length > 0 || view.mcp.errors.length > 0) && (
        <SettingsSection id="mcp-failures" title={t("Needs attention")}>
          <SettingsGroup>
            {view.mcp.errors.map((error) => (
              <SettingsRow key={error} title={<Troubled name={t("MCP servers")} />} description={error} />
            ))}
            {troubled.map((row) => {
              const state = serverState(row);
              return (
                <SettingsRow
                  key={`${row.scope}:${row.name}`}
                  title={<Troubled name={row.name} />}
                  description={t(state.detail, state.values)}
                  control={
                    row.approval && !row.approval.approved ? (
                      <Button size="sm" variant="secondary" onClick={() => setAsking({ kind: "approve", row })}>
                        {t("Review…")}
                      </Button>
                    ) : (
                      <Button size="sm" variant="secondary" onClick={() => setAsking({ kind: "remove", row })}>
                        {t("Remove")}
                      </Button>
                    )
                  }
                />
              );
            })}
          </SettingsGroup>
        </SettingsSection>
      )}

      {project && local.length > 0 && (
        <SettingsSection
          id="tools-mcp-project"
          title={t("This project's servers")}
          description={t("Only agents working in this project get these.")}
        >
          <SettingsGroup>
            <ServerTable rows={local} {...actions} />
          </SettingsGroup>
        </SettingsSection>
      )}

      <SettingsSection
        id="tools-mcp"
        title={t("MCP servers")}
        headerAction={
          <div className="flex items-center gap-1.5">
            <SettingsTooltip label={t("Refresh")}>
              <button
                type="button"
                aria-label={t("Refresh")}
                aria-busy={reading}
                className={ICON_BUTTON}
                onClick={refresh}
              >
                <Icon name="refresh-cw" className={cn("size-3.5", reading && "motion-safe:animate-spin")} />
              </button>
            </SettingsTooltip>
            <Button
              variant="secondary"
              size="sm"
              onClick={() => setDialog({ kind: "add", draft: emptyDraft(project ? "project_agents" : "global") })}
            >
              <Icon name="plus" className="size-3.5" />
              {t("Add server")}
            </Button>
          </div>
        }
      >
        <SettingsGroup id="add-mcp-server">
          {global.length + shared.servers.length === 0 ? (
            <SettingsRow
              title={t("No MCP servers")}
              description={t("Add one here, or from the servers your agents use below.")}
            />
          ) : (
            <ServerTable
              rows={global}
              shared={shared.servers}
              onRemoveShared={(at) => setAsking({ kind: "remove-shared", at, name: shared.servers[at]!.name })}
              {...actions}
            />
          )}
        </SettingsGroup>
      </SettingsSection>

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
            act(dialog.kind === "edit" ? t("Saving the server") : t("Adding the server"), () => saveMcpServer(input))
          }
          onSaveShared={shared.add}
          onClose={() => setDialog(null)}
        />
      )}
      {asking?.kind === "remove" && (
        <ConfirmDialog
          title={t("Remove {server}?", { server: asking.row.name })}
          description={t("Its entry is deleted from {file}. Running threads keep it until they reload.", {
            file: pathOf(asking.row.scope) ?? SCOPE_LABEL[asking.row.scope],
          })}
          confirmLabel={t("Remove")}
          danger
          onConfirm={() =>
            act(t("Removing the server"), () => removeMcpServer(project ?? null, asking.row.scope, asking.row.name))
          }
          onClose={() => setAsking(null)}
        />
      )}
      {asking?.kind === "remove-shared" && (
        <ConfirmDialog
          title={t("Remove {server}?", { server: asking.name })}
          description={t("Its entry is deleted from {file}. Running threads keep it until they reload.", {
            file: "settings.json",
          })}
          confirmLabel={t("Remove")}
          danger
          onConfirm={() => shared.remove(asking.at)}
          onClose={() => setAsking(null)}
        />
      )}
      {asking?.kind === "approve" && asking.row.approval && project && (
        <ConfirmDialog
          title={t("Approve {server}?", { server: asking.row.name })}
          description={t(
            "Threads in this project will run exactly this entry. If the project's files change it, it waits for your approval again.",
          )}
          confirmLabel={t("Approve")}
          onConfirm={() =>
            act(t("Approving the server"), () =>
              approveMcpServer(project, asking.row.name, asking.row.approval?.key ?? ""),
            )
          }
          onClose={() => setAsking(null)}
        >
          <pre className="tool-settings-entry" tabIndex={0} role="group" aria-label={t("The entry to approve")}>
            {asking.row.approval.entry}
          </pre>
        </ConfirmDialog>
      )}
      {asking?.kind === "sign-out" && (
        <ConfirmDialog
          title={t("Sign out of {server}?", { server: asking.row.name })}
          description={t(
            "The stored login is deleted from ~/.agents/mcp-auth.json on this device. Nothing is sent to the server.",
          )}
          confirmLabel={t("Sign out")}
          danger
          onConfirm={() => act(t("Signing out"), () => signOutMcpServer(project ?? null, asking.row.name))}
          onClose={() => setAsking(null)}
        />
      )}
    </>
  );
}

function Troubled({ name }: { name: string }) {
  return (
    <span className="flex min-w-0 items-center gap-2">
      <span aria-hidden className="size-2 shrink-0 rounded-full bg-warning" />
      <span className="min-w-0 break-all">{name}</span>
    </span>
  );
}

function TableHead({ columns }: { columns: string[] }) {
  return (
    <div
      aria-hidden
      className={cn(
        "hidden rounded-t-panel border-b border-border/50 px-4 py-2 text-xs text-muted/75 @min-[42rem]/tools-table:grid @min-[42rem]/tools-table:items-center",
        SUBGRID,
      )}
    >
      {columns.map((column) => (
        <span key={column}>{column}</span>
      ))}
    </div>
  );
}

function ServerTable({
  rows,
  shared = [],
  onRemoveShared,
  ...actions
}: RowActions & {
  rows: McpServerRow[];
  shared?: SharedServers["servers"];
  onRemoveShared?: (at: number) => void;
}) {
  const t = useTranslation();
  return (
    <div className="@container/tools-table">
      <div className={TABLE}>
        <TableHead columns={[t("Server"), t("Address or command")]} />
        {rows.map((row, at) => (
          <ServerRow key={`${row.scope}:${row.name}`} row={row} at={at} {...actions} />
        ))}
        {shared.map((server, at) => (
          <div key={server.name} role="group" aria-label={server.name} className={cn(ROW, divided(rows.length + at))}>
            <ServerTitle name={server.name} command={!/^https?:/.test(server.target)} />
            <Address text={server.target} />
            <Note
              tone="neutral"
              label={t("Every agent")}
              detail={t("Kept in settings.json. Every thread gets it, whichever agent runs it.")}
            />
            <div className={ACTIONS}>
              <button
                type="button"
                aria-label={t("Remove {server}", { server: server.name })}
                className={ICON_BUTTON}
                onClick={() => onRemoveShared?.(at)}
              >
                <Icon name="delete" />
              </button>
            </div>
          </div>
        ))}
      </div>
    </div>
  );
}

function ServerRow({ row, at, project, act, onEdit, onAsk }: RowActions & { row: McpServerRow; at: number }) {
  const t = useTranslation();
  const state = serverState(row);
  const off = !row.file_enabled || row.disabled || row.project_off;
  const waiting = !!row.approval && !row.approval.approved;
  const localOAuth =
    row.transport === "http" &&
    row.scope === "global" &&
    !off &&
    !row.error &&
    !row.spec.url_hidden &&
    !/[#?@$]/.test(row.target);
  const turn = (on: boolean, here: boolean) =>
    void act(on ? t("Turning the server on") : t("Turning the server off"), () =>
      setMcpServerEnabled(project ?? null, row.name, on, here),
    );
  // A server its own file turns off is turned on by editing that file.
  const switchable = !row.error && row.file_enabled;
  return (
    <div role="group" aria-label={row.name} className={cn(ROW, divided(at))}>
      <ServerTitle name={row.name} command={row.transport === "stdio"} dimmed={off} />
      <Address text={row.target} wide={state.quiet} />
      {!state.quiet && (
        <Note
          tone={state.tone}
          label={t(state.label)}
          detail={[t(state.detail, state.values), originNote(row)].join("\n")}
        />
      )}
      <div className={ACTIONS}>
        {waiting && (
          <Button variant="secondary" size="sm" onClick={() => onAsk({ kind: "approve", row })}>
            {t("Review…")}
          </Button>
        )}
        {localOAuth && !row.signed_in && <McpSignIn key={row.target} name={row.name} url={row.target} />}
        {row.signed_in && (
          <Button variant="secondary" size="sm" onClick={() => onAsk({ kind: "sign-out", row })}>
            {t("Sign out")}
          </Button>
        )}
        {switchable && !waiting && (row.disabled || row.project_off) && (
          <Button
            variant="secondary"
            size="sm"
            aria-label={t("Turn {server} back on", { server: row.name })}
            onClick={() => turn(true, !row.disabled)}
          >
            {t("Turn on")}
          </Button>
        )}
        {!row.error && (
          <button
            type="button"
            aria-label={t("Edit {server}", { server: row.name })}
            className={ICON_BUTTON}
            onClick={() => onEdit(row)}
          >
            <Icon name="pencil" />
          </button>
        )}
        <button
          type="button"
          aria-label={t("Remove {server}", { server: row.name })}
          className={ICON_BUTTON}
          onClick={() => onAsk({ kind: "remove", row })}
        >
          <Icon name="delete" />
        </button>
        {switchable && !row.disabled && (
          <Menu>
            <MenuTrigger aria-label={t("{name} options", { name: row.name })} className={ICON_BUTTON}>
              <Icon name="ellipsis" />
            </MenuTrigger>
            <MenuContent align="end">
              <MenuItem onSelect={() => turn(false, false)}>
                {project ? t("Turn off for every project") : t("Turn off")}
              </MenuItem>
              {project && !waiting && !row.project_off && (
                <MenuItem onSelect={() => turn(false, true)}>{t("Turn off in this project")}</MenuItem>
              )}
            </MenuContent>
          </Menu>
        )}
      </div>
    </div>
  );
}

/** The files that mention the server, the one the edit form writes first. */
const originNote = (row: McpServerRow) => [...new Set([SCOPE_LABEL[row.scope], ...row.origins])].join("\n");

function ServerTitle({ name, command, dimmed = false }: { name: string; command: boolean; dimmed?: boolean }) {
  return (
    <span className="flex min-w-0 items-center gap-2">
      <Icon name={command ? "square-terminal" : "globe"} className={cn("size-4 text-muted", dimmed && "opacity-55")} />
      <span
        title={name}
        className={cn("min-w-0 truncate text-sm font-medium", dimmed ? "text-muted" : "text-foreground")}
      >
        {name}
      </span>
    </span>
  );
}

function Address({ text, wide = false }: { text: string; wide?: boolean }) {
  return (
    <span
      title={text}
      className={cn(
        "col-start-1 row-start-2 block min-w-0 truncate font-mono text-xs leading-5 text-muted @min-[42rem]/tools-table:col-start-2 @min-[42rem]/tools-table:row-start-1",
        wide && "@min-[42rem]/tools-table:col-span-2",
      )}
    >
      {text}
    </span>
  );
}

function Note({ tone, label, detail }: { tone: Tone; label: string; detail: string }) {
  return (
    <div className="col-start-1 row-start-3 min-w-0 @min-[42rem]/tools-table:col-start-3 @min-[42rem]/tools-table:row-start-1">
      <Detail text={detail}>
        <span aria-hidden className={cn("size-2 shrink-0 rounded-full", NOTE_DOT[tone])} />
        <span className="truncate">{label}</span>
      </Detail>
    </div>
  );
}

/** Quiet text whose tooltip, on hover or focus, says the rest. */
function Detail({ text, children }: { text: string; children: ReactNode }) {
  return (
    <TooltipRoot>
      <TooltipTrigger>
        <span
          tabIndex={0}
          aria-description={text}
          className="inline-flex max-w-full cursor-default items-center gap-1.5 rounded-sm text-xs leading-5 text-muted"
        >
          {children}
        </span>
      </TooltipTrigger>
      <TooltipContent side="top" className="max-w-80 whitespace-pre-line">
        {text}
      </TooltipContent>
    </TooltipRoot>
  );
}

type SwitchRules = { disabled: string[]; locked: boolean };
const SWITCHES = ["provider-mcp-switches"];
const ALL_AGENTS = "all";
const BRANDS: Readonly<Record<string, string>> = {
  Claude: "claude",
  Codex: "openai",
  Cursor: "cursor",
};

/** Whether new sessions of its agent leave a server out by name: only Claude Code and Codex can. */
const switches = (server: FoundServer) => server.agents.some((agent) => agent === "Claude" || agent === "Codex");

function FoundSection({ found, onAdd }: { found: FoundServer[]; onAdd: (found: FoundServer) => void }) {
  const t = useTranslation();
  const client = useQueryClient();
  const [filter, setFilter] = useState(ALL_AGENTS);
  const rules = useQuery({
    queryKey: SWITCHES,
    queryFn: () => invoke<SwitchRules>("provider_mcp_switches", { name: null, disabled: null }),
  });
  const change = useMutation({
    mutationFn: (edit: { name: string; disabled: boolean }) => invoke<SwitchRules>("provider_mcp_switches", edit),
    onSuccess: (next) => client.setQueryData(SWITCHES, next),
  });
  const agents = [...new Set(found.flatMap((server) => server.agents))];
  const shown = agents.includes(filter) ? filter : ALL_AGENTS;
  const servers = found.filter((server) => shown === ALL_AGENTS || server.agents.includes(shown));
  const disabled = rules.data?.disabled ?? [];
  const unlisted = disabled.filter((name) => !found.some((server) => server.name === name && switches(server)));
  const fixed = !rules.data || rules.data.locked || change.isPending;
  const failure = rules.error ?? change.error;
  const turnOn = (name: string) => (
    <Button
      size="sm"
      variant="secondary"
      disabled={fixed}
      aria-label={t("Turn {server} back on", { server: name })}
      onClick={() => change.mutate({ name, disabled: false })}
    >
      {t("Turn on")}
    </Button>
  );
  return (
    <SettingsSection
      id="tools-found"
      title={t("Found in your agents")}
      description={t("Servers from your agents' own configs. Adding one copies it here without changing their files.")}
      headerAction={
        agents.length > 1 && (
          <SelectRoot
            label={t("Show servers from")}
            options={[
              { value: ALL_AGENTS, label: t("All agents") },
              ...agents.map((agent) => ({ value: agent, label: agent })),
            ]}
            value={shown}
            onValueChange={setFilter}
          >
            <SelectLabel className="sr-only" />
            <SelectControl>
              <SelectTrigger className="min-w-40" />
              <SelectPopup />
            </SelectControl>
          </SelectRoot>
        )
      }
    >
      <SettingsGroup>
        {failure && (
          <p role="alert" className="settings-alert py-2">
            {errorText(failure)}
          </p>
        )}
        {rules.data?.locked && (
          <p className="settings-note">
            <ManagedBy />
          </p>
        )}
        {servers.length + unlisted.length === 0 ? (
          <SettingsRow
            title={t("No MCP servers found")}
            description={t("None of Claude Code, Codex, Cursor, Kiro, Antigravity or fx names one in its config.")}
          />
        ) : (
          <div className="@container/tools-table">
            <div className={FOUND_TABLE}>
              <TableHead columns={[t("Server"), t("Address or command"), t("From")]} />
              {servers.map((server, at) => {
                const off = switches(server) && disabled.includes(server.name);
                return (
                  <div
                    key={`${server.name}\u0000${server.project ?? ""}\u0000${server.target}`}
                    role="group"
                    aria-label={server.name}
                    className={cn(ROW, divided(at))}
                  >
                    <ServerTitle
                      name={server.name}
                      command={server.transport === "stdio"}
                      dimmed={server.added || !!server.unsupported || off}
                    />
                    <Address text={server.target} />
                    <div className="col-start-1 row-start-3 min-w-0 @min-[42rem]/tools-table:col-start-3 @min-[42rem]/tools-table:row-start-1">
                      <FoundSource server={server} />
                    </div>
                    <div className={ACTIONS}>
                      {off ? (
                        turnOn(server.name)
                      ) : server.unsupported ? (
                        <Detail text={server.unsupported}>
                          <span aria-hidden className="size-2 shrink-0 rounded-full bg-warning" />
                          {t("Unsupported")}
                        </Detail>
                      ) : server.added ? (
                        <span className="inline-flex items-center gap-1 text-xs leading-5 text-muted">
                          <Icon name="check" className="size-3.5" />
                          {t("Added")}
                        </span>
                      ) : (
                        <Button
                          size="sm"
                          variant="secondary"
                          aria-label={t("Add {server}", { server: server.name })}
                          onClick={() => onAdd(server)}
                        >
                          {t("Add")}
                        </Button>
                      )}
                      {(server.added || (switches(server) && !off)) && (
                        <Menu>
                          <MenuTrigger aria-label={t("{name} options", { name: server.name })} className={ICON_BUTTON}>
                            <Icon name="ellipsis" />
                          </MenuTrigger>
                          <MenuContent align="end">
                            {server.added && !server.unsupported && (
                              <MenuItem onSelect={() => onAdd(server)}>{t("Add again…")}</MenuItem>
                            )}
                            {switches(server) && !off && (
                              <MenuItem
                                disabled={fixed}
                                onSelect={() => change.mutate({ name: server.name, disabled: true })}
                              >
                                {t("Turn off in new Claude and Codex threads")}
                              </MenuItem>
                            )}
                          </MenuContent>
                        </Menu>
                      )}
                    </div>
                  </div>
                );
              })}
              {unlisted.map((name, at) => (
                <div key={name} role="group" aria-label={name} className={cn(ROW, divided(servers.length + at))}>
                  <ServerTitle name={name} command={false} dimmed />
                  <div className={ACTIONS}>{turnOn(name)}</div>
                </div>
              ))}
            </div>
          </div>
        )}
      </SettingsGroup>
    </SettingsSection>
  );
}

/** The agents whose files name the server; the tooltip adds the files and what an added copy would lack. */
function FoundSource({ server }: { server: FoundServer }) {
  const t = useTranslation();
  const detail = [
    ...server.files,
    server.project && t("Project: {project}", { project: folderName(server.project) }),
    server.disabled && t("Turned off there"),
    server.values_to_enter.length > 0 && t("To enter: {names}", { names: server.values_to_enter.join(", ") }),
    server.dropped.length > 0 && t("Not carried over: {names}", { names: server.dropped.join(", ") }),
  ].filter(Boolean);
  return (
    <Detail text={detail.join("\n")}>
      {server.agents.map((agent) => BRANDS[agent] && <Brand key={agent} name={BRANDS[agent]} className="size-3.5" />)}
      <span className="truncate">{server.agents.join(", ")}</span>
    </Detail>
  );
}
