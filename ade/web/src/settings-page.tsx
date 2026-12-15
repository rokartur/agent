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
import { setSetting, setSettingText, settingsView, type SettingField } from "./ipc";

export function SettingsPage({ project, close }: { project: string | undefined; close: () => void }) {
  const [projectScope, setProjectScope] = useState(!!project);
  const scope = projectScope ? project : undefined;
  const view = useQuery({ queryKey: ["settings", scope ?? null], queryFn: () => settingsView(scope ?? null) });
  const client = useQueryClient();
  const [page, setPage] = useState("General");
  const [error, setError] = useState("");
  const write = async (change: Promise<unknown>) => {
    try {
      await change;
      setError("");
    } catch (failure) {
      setError(String(failure));
    }
    await client.invalidateQueries({ queryKey: ["settings"] });
  };
  const shown = view.data?.pages.find((group) => group.title === page) ?? view.data?.pages[0];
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
          {view.data?.pages.map((group) => (
            <button
              key={group.title}
              aria-current={group === shown ? "page" : undefined}
              onClick={() => setPage(group.title)}
              className="rounded-md px-2 py-1 text-left text-sm text-secondary hover:bg-surface-muted aria-[current=page]:bg-surface-muted aria-[current=page]:text-foreground"
            >
              {group.title}
            </button>
          ))}
        </nav>
        <div className="flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto">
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
