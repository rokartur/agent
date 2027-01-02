// The MCP server form (T3's McpServerDialog) on Agent's `mcp.json` entries: a name, how the CLI reaches the
// server (a command or a URL), its arguments one per line, its variables or headers, and the file it is written to. A
// stored value the page never received shows as saved; leaving it empty keeps it.
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { Input } from "@rokartur/ui/input";
import { SegmentedControlList, SegmentedControlRoot } from "@rokartur/ui/segmented-control";
import { SelectControl, SelectLabel, SelectPopup, SelectRoot, SelectTrigger } from "@rokartur/ui/select";
import { Switch } from "@rokartur/ui/switch";
import { Textarea } from "@rokartur/ui/textarea";
import { useState } from "react";
import { DialogFooter } from "./dialog-footer";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import type { McpSaveInput, McpScope, McpSpecView } from "./tool-settings-ipc";
import {
  HIDDEN,
  SCOPE_LABEL,
  draftProblem,
  pairDraft,
  saveInput,
  type DraftProblem,
  type PairDraft,
  type ServerDraft,
} from "./tool-settings-model";

export type ServerDialogMode =
  | { kind: "add"; draft: ServerDraft; source?: string }
  | { kind: "edit"; draft: ServerDraft; original: { scope: McpScope; name: string; spec: McpSpecView } };

const SHARED = "shared";

export function McpServerDialog({
  mode,
  project,
  scopes,
  namesIn,
  onSave,
  onSaveShared,
  onClose,
}: {
  mode: ServerDialogMode;
  project: string | undefined;
  /** The files the server may be written to. */
  scopes: McpScope[];
  /** The server names each file already holds, to catch a clash before Rust does. */
  namesIn: (scope: McpScope) => string[];
  onSave: (input: McpSaveInput) => Promise<boolean>;
  /** Writes the server to settings.json, where every agent's sessions find it. */
  onSaveShared: (name: string, target: string) => Promise<boolean>;
  onClose: () => void;
}) {
  const t = useTranslation();
  const [draft, setDraft] = useState<ServerDraft>(mode.draft);
  const [sharedTarget, setSharedTarget] = useState<string | null>(null);
  const [shownProblem, setShownProblem] = useState<DraftProblem | null>(null);
  const [saving, setSaving] = useState(false);
  const original = mode.kind === "edit" ? mode.original : null;
  const editing = original !== null;
  const shared = sharedTarget !== null;
  const taken = namesIn(draft.scope).filter(
    (name) => !(original && original.scope === draft.scope && original.name === name),
  );
  const problemFor = (field: DraftProblem["field"]) =>
    shownProblem?.field === field ? t(shownProblem.message) : undefined;

  const submit = async () => {
    const problem = shared ? null : draftProblem(draft, taken, editing);
    setShownProblem(problem);
    if (problem) return;
    setSaving(true);
    const saved = shared
      ? await onSaveShared(draft.name.trim(), sharedTarget.trim())
      : await onSave(saveInput(draft, project, original));
    setSaving(false);
    if (saved) onClose();
  };

  return (
    <Dialog open onOpenChange={(open) => !open && !saving && onClose()}>
      <DialogPopup size="lg">
        <DialogHeader
          title={original ? t("Edit {server}", { server: original.name }) : t("Add an MCP server")}
          description={
            mode.kind === "add" && mode.source
              ? t(
                  "From {agents}. Its file stays as it is; values written into it are not copied, so enter them again.",
                  {
                    agents: mode.source,
                  },
                )
              : shared
                ? t("Kept in settings.json. Every thread gets it, whichever agent runs it.")
                : t("Agent threads get it when they next start or /reload. The terminal CLI reads the same file.")
          }
        />
        <DialogBody>
          <form
            className="flex flex-col gap-4"
            onSubmit={(event) => {
              event.preventDefault();
              void submit();
            }}
          >
            <Input
              label={t("Name")}
              value={draft.name}
              autoFocus={!editing}
              required={shared}
              spellCheck={false}
              autoComplete="off"
              error={problemFor("name")}
              description={t("Tools show as {name}.", { name: "mcp__<name>__<tool>" })}
              onChange={(event) => setDraft({ ...draft, name: event.target.value })}
            />
            {(scopes.length > 1 || !editing) && (
              <SelectRoot
                label={t("Saved in")}
                options={[
                  ...scopes.map((scope) => ({ value: scope as string, label: SCOPE_LABEL[scope] })),
                  ...(editing ? [] : [{ value: SHARED, label: t("settings.json, for every agent") }]),
                ]}
                value={shared ? SHARED : draft.scope}
                onValueChange={(value) => {
                  const scope = scopes.find((scope) => scope === value);
                  setSharedTarget(scope ? null : "");
                  if (scope) setDraft({ ...draft, scope });
                }}
              >
                <SelectLabel />
                <SelectControl>
                  <SelectTrigger />
                  <SelectPopup />
                </SelectControl>
              </SelectRoot>
            )}
            {shared ? (
              <Input
                label={t("Command and its arguments, or an http URL")}
                value={sharedTarget}
                placeholder="npx -y @modelcontextprotocol/server-memory"
                required
                spellCheck={false}
                autoComplete="off"
                onChange={(event) => setSharedTarget(event.target.value)}
              />
            ) : (
              <FileEntryFields draft={draft} original={original} setDraft={setDraft} problemFor={problemFor} />
            )}
            <DialogFooter>
              <Button type="button" variant="secondary" onClick={onClose} disabled={saving}>
                {t("Cancel")}
              </Button>
              <Button type="submit" variant="primary" loading={saving}>
                {editing ? t("Save") : t("Add server")}
              </Button>
            </DialogFooter>
          </form>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

/** What an `mcp.json` entry holds beside its name. */
function FileEntryFields({
  draft,
  original,
  setDraft,
  problemFor,
}: {
  draft: ServerDraft;
  original: { scope: McpScope; name: string; spec: McpSpecView } | null;
  setDraft: (draft: ServerDraft) => void;
  problemFor: (field: DraftProblem["field"]) => string | undefined;
}) {
  const t = useTranslation();
  const http = draft.transport === "http";
  const pairs = http ? draft.headers : draft.env;
  const setPairs = (next: PairDraft[]) => setDraft(http ? { ...draft, headers: next } : { ...draft, env: next });
  const change = (index: number, patch: Partial<PairDraft>) =>
    setPairs(pairs.map((pair, at) => (at === index ? { ...pair, ...patch } : pair)));
  const moved =
    original &&
    (original.name !== draft.name.trim() || original.scope !== draft.scope || original.spec.url !== draft.url.trim());
  return (
    <>
      <SegmentedControlRoot
        className="self-start justify-self-start [--text-muted:var(--text-secondary)]"
        label={t("How Agent reaches it")}
        options={[
          { value: "stdio", label: t("Command") },
          { value: "http", label: t("URL") },
        ]}
        value={draft.transport}
        onValueChange={(transport) => setDraft({ ...draft, transport: transport === "http" ? "http" : "stdio" })}
      >
        <SegmentedControlList />
      </SegmentedControlRoot>
      {http ? (
        <Input
          label={t("URL")}
          value={draft.url}
          placeholder="https://"
          spellCheck={false}
          autoComplete="off"
          error={problemFor("url")}
          description={
            draft.urlHidden && original
              ? t(
                  "A key in the URL is hidden as {dots}. Leave the URL as it is to keep it, or type the whole URL again.",
                  { dots: HIDDEN },
                )
              : t("Streamable HTTP. A server that needs OAuth signs in from the CLI's /mcp.")
          }
          onChange={(event) => setDraft({ ...draft, url: event.target.value })}
        />
      ) : (
        <>
          <Input
            label={t("Command")}
            value={draft.command}
            placeholder="npx"
            spellCheck={false}
            autoComplete="off"
            error={problemFor("command")}
            onChange={(event) => setDraft({ ...draft, command: event.target.value })}
          />
          <Textarea
            label={t("Arguments, one per line")}
            value={draft.args}
            rows={3}
            spellCheck={false}
            description={
              draft.args.includes(HIDDEN)
                ? t("A hidden argument shows as {dots}; keep its line to keep it.", { dots: HIDDEN })
                : t("{name} and {default} take a variable from the environment the agent runs in.", {
                    name: "${NAME}",
                    default: "${NAME:-default}",
                  })
            }
            onChange={(event) => setDraft({ ...draft, args: event.target.value })}
          />
          <Input
            label={t("Working folder")}
            value={draft.cwd}
            placeholder={t("Relative to the file's folder")}
            spellCheck={false}
            autoComplete="off"
            onChange={(event) => setDraft({ ...draft, cwd: event.target.value })}
          />
        </>
      )}
      <fieldset className="flex flex-col gap-2">
        <div className="flex items-center justify-between gap-2">
          <legend className="text-sm font-medium">{http ? t("Headers") : t("Environment variables")}</legend>
          <Button type="button" variant="secondary" size="sm" onClick={() => setPairs([...pairs, pairDraft()])}>
            <Icon name="plus" className="size-3.5" />
            {http ? t("Add header") : t("Add variable")}
          </Button>
        </div>
        {pairs.map((pair, index) => (
          <div key={pair.id} className="tool-settings-pair">
            <Input
              label={http ? t("Header name") : t("Variable name")}
              hideLabel
              value={pair.name}
              placeholder={http ? "Authorization" : "API_KEY"}
              spellCheck={false}
              autoComplete="off"
              onChange={(event) => change(index, { name: event.target.value })}
            />
            <Input
              label={
                http ? t("Value of header {name}", { name: pair.name }) : t("Value of {name}", { name: pair.name })
              }
              hideLabel
              type={http || pair.saved ? "password" : "text"}
              value={pair.value}
              placeholder={pair.saved ? t("Saved. Type to replace it.") : t("Value")}
              spellCheck={false}
              autoComplete="off"
              onChange={(event) => change(index, { value: event.target.value })}
            />
            <Button
              type="button"
              variant="ghost"
              size="sm"
              aria-label={
                http ? t("Remove header {name}", { name: pair.name }) : t("Remove variable {name}", { name: pair.name })
              }
              onClick={() => setPairs(pairs.filter((_, at) => at !== index))}
            >
              <Icon name="close" />
            </Button>
          </div>
        ))}
        {problemFor("pairs") && (
          <p role="alert" className="text-xs text-danger">
            {problemFor("pairs")}
          </p>
        )}
        <p className="text-xs text-muted" role={http ? "status" : undefined}>
          {!http
            ? t("Name a secret as {name} rather than typing it, so the file holds no key.", { name: "${NAME}" })
            : moved
              ? t(
                  "Re-enter saved headers before changing the name, address or scope. Clear any saved client secret in OAuth settings first.",
                )
              : t(
                  "Agent stores header values in a private file on this device. Use {name} to read a value from the environment.",
                  { name: "${NAME}" },
                )}
        </p>
      </fieldset>
      {!http && (
        <div className="flex flex-col gap-1">
          <Switch
            label={t("Start with every session")}
            aria-describedby="mcp-eager-hint"
            checked={draft.eager}
            onCheckedChange={(eager) => setDraft({ ...draft, eager })}
          />
          <p id="mcp-eager-hint" className="text-xs text-muted">
            {t(
              "Agents otherwise start it when they first use one of its tools. Turn this on for a server that watches files or opens a port.",
            )}
          </p>
        </div>
      )}
      <Switch
        label={t("Enabled in the file")}
        checked={draft.enabled}
        onCheckedChange={(enabled) => setDraft({ ...draft, enabled })}
      />
      {draft.extraKeys.length > 0 && (
        <p className="text-xs text-muted">{t("Kept as written: {keys}.", { keys: draft.extraKeys.join(", ") })}</p>
      )}
    </>
  );
}
