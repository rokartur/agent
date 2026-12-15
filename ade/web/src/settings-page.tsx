// The settings page (#511): pages generated from `Settings` as the gpui ADE draws them, each key written to this
// device's settings.json or the chat project's override, and marked with where its value comes from.
import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import {
  SelectControl,
  SelectDescription,
  SelectLabel,
  SelectPopup,
  SelectRoot,
  SelectTrigger,
} from "@rokartur/ui/select";
import { Switch } from "@rokartur/ui/switch";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState, type ReactNode } from "react";
import {
  addMcpServer,
  removeMcpServer,
  sendPrompt,
  setSetting,
  setSettingText,
  settingsView,
  startTriage,
  type SettingField,
  type SettingsView,
} from "./ipc";

export function SettingsPage({
  project,
  agent,
  close,
  openSession,
}: {
  project: string | undefined;
  /** The chat's agent command, which a triage session runs. */
  agent: string[];
  close: () => void;
  openSession: (id: string) => void;
}) {
  const [projectScope, setProjectScope] = useState(!!project);
  const scope = projectScope ? project : undefined;
  const view = useQuery({ queryKey: ["settings", scope ?? null], queryFn: () => settingsView(scope ?? null) });
  const client = useQueryClient();
  const [page, setPage] = useState("General");
  const [error, setError] = useState("");
  /** Whether the change was written; its error shows over the page. */
  const write = async (change: Promise<unknown>) => {
    let written = true;
    try {
      await change;
      setError("");
    } catch (failure) {
      setError(String(failure));
      written = false;
    }
    await client.invalidateQueries({ queryKey: ["settings"] });
    return written;
  };
  const titles = [...(view.data?.pages.map((group) => group.title) ?? []), "MCP servers", "Diagnostics"];
  const shown = view.data?.pages.find((group) => group.title === page);
  const triage = async () => {
    const made = await startTriage(agent);
    await Promise.all([
      client.invalidateQueries({ queryKey: ["sidebar"] }),
      client.invalidateQueries({ queryKey: ["sessions"] }),
    ]);
    close();
    openSession(made.id);
    void sendPrompt(made.id, made.prompt);
  };
  return (
    <section aria-label="Settings" className="flex min-h-0 flex-1 flex-col gap-3 p-4">
      <header className="flex items-center gap-2">
        <h1 className="text-lg font-medium">Settings</h1>
        <div role="tablist" aria-label="Scope" className="ml-4 flex gap-1">
          <ScopeTab label="This device" selected={!projectScope} onSelect={() => setProjectScope(false)} />
          {project && (
            <ScopeTab label={folderName(project)} selected={projectScope} onSelect={() => setProjectScope(true)} />
          )}
        </div>
        <div className="flex-1" />
        <Button variant="ghost" onClick={close}>
          Done
        </Button>
      </header>
      <p className="text-sm text-secondary">{view.data?.notice}</p>
      {error && (
        <p role="alert" className="text-sm text-danger">
          {error}
        </p>
      )}
      <div className="flex min-h-0 flex-1 gap-4">
        <nav aria-label="Settings pages" className="flex w-44 flex-none flex-col gap-0.5">
          {titles.map((title) => (
            <button
              key={title}
              aria-current={title === page ? "page" : undefined}
              onClick={() => setPage(title)}
              className="rounded-md px-2 py-1 text-left text-sm text-secondary hover:bg-surface-muted aria-[current=page]:bg-surface-muted aria-[current=page]:text-foreground"
            >
              {title}
            </button>
          ))}
        </nav>
        <div className="flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto">
          {shown?.note && <p className="text-sm text-secondary">{shown.note}</p>}
          {page === "MCP servers" && view.data && (
            <McpServers
              view={view.data}
              add={(name, target) => write(addMcpServer(scope ?? null, name, target))}
              remove={(at) => void write(removeMcpServer(scope ?? null, at))}
            />
          )}
          {page === "Diagnostics" && view.data && <DiagnosticsPane view={view.data} triage={() => void triage()} />}
          {shown?.fields.map((field) => (
            <Field
              key={`${scope}:${field.path.join(".")}`}
              field={field}
              set={(value) => void write(setSetting(scope ?? null, field.path, value))}
              type={(typed) => void write(setSettingText(scope ?? null, field.path, typed))}
            />
          ))}
        </div>
      </div>
    </section>
  );
}

function Field({
  field,
  set,
  type,
}: {
  field: SettingField;
  set: (value: unknown) => void;
  type: (typed: string) => void;
}) {
  const reset = field.set_here && !field.locked && (
    <Button variant="ghost" size="sm" onClick={() => set(null)}>
      Reset
    </Button>
  );
  if (field.kind === "switch")
    return (
      <div className="flex items-center gap-3">
        <Switch
          label={field.label}
          checked={field.value === true}
          disabled={field.locked}
          onCheckedChange={(on) => set(on)}
        />
        <span className="flex-1 text-xs text-secondary">{field.marker}</span>
        {reset}
      </div>
    );
  if (field.kind === "choice")
    return (
      <div className="flex items-end gap-3">
        <SelectRoot
          label={field.label}
          description={field.marker}
          options={field.choices.map((choice) => ({ value: choice, label: choice }))}
          value={typeof field.value === "string" ? field.value : ""}
          onValueChange={(choice) => set(choice)}
          className="flex-1"
        >
          <SelectLabel />
          <SelectControl disabled={field.locked}>
            <SelectTrigger />
            <SelectPopup />
          </SelectControl>
          <SelectDescription />
        </SelectRoot>
        {reset}
      </div>
    );
  return <TextField field={field} reset={reset} set={set} type={type} />;
}

/** A number or text key: written when the field is left or Enter is pressed, so each keystroke is not a write. */
function TextField({
  field,
  reset,
  set,
  type,
}: {
  field: SettingField;
  reset: ReactNode;
  set: (value: unknown) => void;
  type: (typed: string) => void;
}) {
  const number = field.kind === "number" || field.kind === "whole";
  const stored = number ? (field.set_here ? String(field.value) : "") : field.own;
  const [draft, setDraft] = useState(stored);
  // A reset or a write elsewhere changes what is stored; the field shows it.
  const [seen, setSeen] = useState(stored);
  if (seen !== stored) {
    setSeen(stored);
    setDraft(stored);
  }
  const save = () => {
    if (draft === stored) return;
    if (!number) return type(draft);
    if (!draft.trim()) return set(null);
    const parsed = Number(draft);
    if (Number.isNaN(parsed) || parsed < 0) return setDraft(stored);
    set(field.kind === "whole" ? Math.round(parsed) : parsed);
  };
  return (
    <div className="flex items-end gap-3">
      <Input
        label={field.label}
        description={field.marker}
        inputMode={number ? "decimal" : undefined}
        placeholder={number ? String(field.value) : undefined}
        value={draft}
        disabled={field.locked}
        onChange={(event) => setDraft(event.target.value)}
        onBlur={save}
        onKeyDown={(event) => {
          if (event.key === "Enter") event.currentTarget.blur();
        }}
        className="flex-1"
      />
      {reset}
    </div>
  );
}

/** The MCP servers every session gets in `session/new`: a command line, or an http URL. */
function McpServers({
  view,
  add,
  remove,
}: {
  view: SettingsView;
  add: (name: string, target: string) => Promise<boolean>;
  remove: (at: number) => void;
}) {
  const [name, setName] = useState("");
  const [target, setTarget] = useState("");
  return (
    <div className="flex flex-col gap-2">
      <ul aria-label="MCP servers" className="flex flex-col gap-1 text-sm">
        {view.mcp_servers.map((server, at) => (
          <li key={server.name} aria-label={server.name} className="flex items-center gap-2">
            <span className="font-medium">{server.name}</span>
            <span className="flex-1 truncate font-mono text-xs text-secondary">{server.target}</span>
            <Button variant="ghost" size="sm" onClick={() => remove(at)}>
              Remove
            </Button>
          </li>
        ))}
      </ul>
      <form
        className="flex items-end gap-2"
        onSubmit={(event) => {
          event.preventDefault();
          void add(name, target).then((written) => {
            if (!written) return;
            setName("");
            setTarget("");
          });
        }}
      >
        <Input label="Name" value={name} onChange={(event) => setName(event.target.value)} className="w-32" />
        <Input
          label="Command and arguments, or an http URL"
          value={target}
          onChange={(event) => setTarget(event.target.value)}
          className="flex-1"
        />
        <Button type="submit" variant="secondary">
          Add server
        </Button>
      </form>
    </div>
  );
}

function DiagnosticsPane({ view, triage }: { view: SettingsView; triage: () => void }) {
  const { version, policy, log, tail } = view.diagnostics;
  return (
    <div className="flex flex-col gap-3 text-sm">
      <p>Version: {version}</p>
      <p>Policy: {policy}</p>
      <div className="flex items-center gap-2">
        <span className="flex-1 truncate font-mono text-xs text-secondary">{log}</span>
        <Button variant="primary" onClick={triage}>
          Triage
        </Button>
      </div>
      <p className="text-xs text-secondary">Triage starts a session that reads the log and explains what went wrong.</p>
      <pre aria-label="Last lines of the log" className="overflow-x-auto text-xs whitespace-pre-wrap text-secondary">
        {tail || "The log is empty."}
      </pre>
    </div>
  );
}

function ScopeTab({ label, selected, onSelect }: { label: string; selected: boolean; onSelect: () => void }) {
  return (
    <button
      role="tab"
      aria-selected={selected}
      onClick={onSelect}
      className="rounded-md px-2 py-1 text-sm text-secondary aria-selected:bg-surface-muted aria-selected:text-foreground"
    >
      {label}
    </button>
  );
}

function folderName(path: string) {
  return path.split(/[\\/]/).filter(Boolean).at(-1) ?? path;
}
