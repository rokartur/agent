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
import { useId, useState } from "react";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import type { McpScope, McpSpecView } from "./tool-settings-ipc";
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
import type { McpSaveInput } from "./tool-settings-ipc";

export type ServerDialogMode =
  | { kind: "add"; draft: ServerDraft; source?: string }
  | { kind: "edit"; draft: ServerDraft; original: { scope: McpScope; name: string; spec: McpSpecView } };

export function McpServerDialog({
  mode,
  project,
  scopes,
  namesIn,
  onSave,
  onClose,
}: {
  mode: ServerDialogMode;
  project: string | undefined;
  /** The files the server may be written to. */
  scopes: McpScope[];
  /** The server names each file already holds, to catch a clash before Rust does. */
  namesIn: (scope: McpScope) => string[];
  onSave: (input: McpSaveInput) => Promise<boolean>;
  onClose: () => void;
}) {
  const t = useTranslation();
  const formId = useId();
  const [draft, setDraft] = useState<ServerDraft>(mode.draft);
  const [shownProblem, setShownProblem] = useState<DraftProblem | null>(null);
  const [saving, setSaving] = useState(false);
  const editing = mode.kind === "edit";
  const original = mode.kind === "edit" ? mode.original : null;
  const taken = namesIn(draft.scope).filter(
    (name) => !(original && original.scope === draft.scope && original.name === name),
  );
  const http = draft.transport === "http";
  const pairs = http ? draft.headers : draft.env;
  const moved =
    original &&
    (original.name !== draft.name.trim() || original.scope !== draft.scope || original.spec.url !== draft.url.trim());
  const setPairs = (next: PairDraft[]) =>
    setDraft((current) => (http ? { ...current, headers: next } : { ...current, env: next }));
  const problemFor = (field: DraftProblem["field"]) =>
    shownProblem?.field === field ? shownProblem.message : undefined;

  const submit = async () => {
    const problem = draftProblem(draft, taken, editing);
    setShownProblem(problem);
    if (problem) return;
    setSaving(true);
    const saved = await onSave(saveInput(draft, project, original));
    setSaving(false);
    if (saved) onClose();
  };

  return (
    <Dialog open onOpenChange={(open) => !open && !saving && onClose()}>
      <DialogPopup className="w-[min(96vw,36rem)]">
        <DialogHeader
          title={editing ? `Edit ${original?.name}` : "Add MCP server"}
          description={
            mode.kind === "add" && mode.source
              ? `From ${mode.source}. Its file stays as it is; values written into it are not copied, so enter them again.`
              : "Agent sessions get it when they next start or /reload. The terminal CLI reads the same file."
          }
        />
        <DialogBody>
          <form
            id={formId}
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
              spellCheck={false}
              autoComplete="off"
              error={problemFor("name")}
              description="Tools show as mcp__<name>__<tool>."
              onChange={(event) => setDraft({ ...draft, name: event.target.value })}
            />
            {scopes.length > 1 && (
              <SelectRoot
                label="Saved in"
                options={scopes.map((scope) => ({ value: scope, label: SCOPE_LABEL[scope] }))}
                value={draft.scope}
                onValueChange={(scope) => setDraft({ ...draft, scope: scope as McpScope })}
              >
                <SelectLabel />
                <SelectControl>
                  <SelectTrigger />
                  <SelectPopup />
                </SelectControl>
              </SelectRoot>
            )}
            <SegmentedControlRoot
              className="[--text-muted:var(--text-secondary)]"
              label="How Agent reaches it"
              options={[
                { value: "stdio", label: t("Command") },
                { value: "http", label: "URL" },
              ]}
              value={draft.transport}
              onValueChange={(transport) => setDraft({ ...draft, transport: transport as ServerDraft["transport"] })}
            >
              <SegmentedControlList />
            </SegmentedControlRoot>
            {http ? (
              <Input
                label="URL"
                value={draft.url}
                placeholder="https://"
                spellCheck={false}
                autoComplete="off"
                error={problemFor("url")}
                description={
                  draft.urlHidden && editing
                    ? "A key in the query is hidden as ••••. Leave the URL as it is to keep it, or type the whole URL again."
                    : "Streamable HTTP. A server that needs OAuth signs in from the CLI's /mcp."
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
                  label="Arguments, one per line"
                  value={draft.args}
                  rows={3}
                  spellCheck={false}
                  description={
                    draft.args.includes(HIDDEN)
                      ? `A hidden argument shows as ${HIDDEN}; keep its line to keep it.`
                      : "${NAME} and ${NAME:-default} take a variable from the environment the agent runs in."
                  }
                  onChange={(event) => setDraft({ ...draft, args: event.target.value })}
                />
                <Input
                  label="Working folder"
                  value={draft.cwd}
                  placeholder="Relative to the file's folder"
                  spellCheck={false}
                  autoComplete="off"
                  onChange={(event) => setDraft({ ...draft, cwd: event.target.value })}
                />
              </>
            )}
            <fieldset className="flex flex-col gap-2">
              <div className="flex items-center justify-between gap-2">
                <legend className="text-sm font-medium">{http ? "Headers" : "Environment variables"}</legend>
                <Button type="button" variant="ghost" size="sm" onClick={() => setPairs([...pairs, pairDraft()])}>
                  <Icon name="plus" />
                  {http ? "Add header" : t("Add variable")}
                </Button>
              </div>
              {http ? (
                <p className="text-xs text-secondary" role="status">
                  {moved
                    ? "Re-enter saved headers before changing the name, address or scope. Clear any saved client secret in OAuth settings first."
                    : "Agent stores header values in a private file on this device. Use ${NAME} to read a value from the environment."}
                </p>
              ) : (
                pairs.length === 0 && (
                  <p className="text-xs text-secondary">
                    Name a secret as {"${NAME}"} rather than typing it, so the file holds no key.
                  </p>
                )
              )}
              {pairs.map((pair, index) => (
                <div key={pair.id} className="tool-settings-pair">
                  <Input
                    label={http ? "Header name" : t("Variable name")}
                    hideLabel
                    value={pair.name}
                    placeholder={http ? "Authorization" : "API_KEY"}
                    spellCheck={false}
                    autoComplete="off"
                    onChange={(event) =>
                      setPairs(pairs.map((item, at) => (at === index ? { ...item, name: event.target.value } : item)))
                    }
                  />
                  <Input
                    label={`Value of ${pair.name || (http ? "the header" : "the variable")}`}
                    hideLabel
                    type={http || pair.saved ? "password" : "text"}
                    value={pair.value}
                    placeholder={pair.saved ? "Saved. Type to replace it." : "Value or ${NAME}"}
                    spellCheck={false}
                    autoComplete="off"
                    onChange={(event) =>
                      setPairs(pairs.map((item, at) => (at === index ? { ...item, value: event.target.value } : item)))
                    }
                  />
                  <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    aria-label={http ? `Remove header ${pair.name}` : t("Remove variable {name}", { name: pair.name })}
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
            </fieldset>
            <Switch
              label="Enabled in the file"
              checked={draft.enabled}
              onCheckedChange={(enabled) => setDraft({ ...draft, enabled })}
            />
            {draft.extraKeys.length > 0 && (
              <p className="text-xs text-secondary">Kept as written: {draft.extraKeys.join(", ")}.</p>
            )}
            <div className="flex justify-end gap-2 pt-1">
              <Button type="button" variant="ghost" onClick={onClose} disabled={saving}>
                {t("Cancel")}
              </Button>
              <Button type="submit" variant="primary" loading={saving}>
                {editing ? t("Save") : t("Add server")}
              </Button>
            </div>
          </form>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}
