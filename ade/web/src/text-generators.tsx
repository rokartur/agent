import { ManagedBy } from "./managed-policy";
import { SecretSource } from "./secret-provider";
import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { Textarea } from "@rokartur/ui/textarea";
import { Switch } from "@rokartur/ui/switch";
import { SelectControl, SelectPopup, SelectRoot, SelectTrigger } from "@rokartur/ui/select";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { useState } from "react";
import { useTranslation } from "./internationalization";

type Task = "default" | "voice" | "vcs";
type Generator = {
  id: string;
  model: string;
  kind: string;
  base: string;
  enabled: boolean;
  credential: "temporary" | "reference" | null;
};
type Config = { items: Generator[]; locked: boolean; instructions: string } & Record<Task, string>;
const command = <T,>(action: string, fields: Record<string, unknown> = {}) =>
  invoke<T>("text_generation", { request: { action, ...fields } });
const prefix = ["text-generators"];
export function useTextGenerators(project?: string) {
  return useQuery({
    queryKey: [...prefix, project ?? ""],
    queryFn: () => command<Config>("read", { project }),
    retry: false,
    staleTime: 60_000,
  });
}
function useControls() {
  const client = useQueryClient();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const run = async (action: string, fields: Record<string, unknown>, result?: (value: unknown) => void) => {
    if (busy) return;
    setBusy(true);
    setError("");
    try {
      const data = await command(action, fields);
      if (action !== "test" && action !== "models") await client.invalidateQueries({ queryKey: prefix });
      result?.(data);
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };
  return { run, busy, error };
}
function Choice({
  label,
  values,
  current,
  onChange,
  disabled,
}: {
  label: string;
  values: { label: string; value: string }[];
  current: string;
  onChange: (v: string) => void;
  disabled: boolean;
}) {
  return (
    <div className="flex flex-wrap items-center justify-between gap-2 text-sm">
      <span>{label}</span>
      <SelectRoot label={label} options={values} value={current} onValueChange={onChange}>
        <SelectControl>
          <SelectTrigger className="max-w-80 gap-1 px-2" aria-label={label} disabled={disabled} />
          <SelectPopup />
        </SelectControl>
      </SelectRoot>
    </div>
  );
}
export function GeneratorChoice({ task }: { task: Task }) {
  const { data } = useTextGenerators();
  const { run, busy, error } = useControls();
  if (!data || data.locked || !data.items.length) return null;
  const label = { default: "Text generation model", vcs: "Source control generator", voice: "Voice generator" }[task];
  const values = [
    { value: "inherit", label: task === "default" ? "Coding agent" : "Use default" },
    ...data.items.filter((g) => g.enabled).map((g) => ({ label: g.kind + " · " + g.model, value: g.id })),
  ];
  return (
    <div className="space-y-2">
      <Choice
        label={label}
        current={data[task] || "inherit"}
        disabled={busy}
        values={values}
        onChange={(v) => void run("choose", { task, id: v === "inherit" ? "" : v })}
      />
      <p className="text-xs text-secondary">
        {
          {
            default:
              "Choosing a generator sends the first message for titles and, by default, VCS text to its endpoint.",
            vcs: "Commit and pull request drafts can send diffs to this model. Review guides always use a coding agent.",
            voice: "Choose Text generator under Cleanup model to send transcripts to this model.",
          }[task]
        }
      </p>
      {error && (
        <p role="alert" className="break-words text-danger">
          {error}
        </p>
      )}
    </div>
  );
}
function KeyField({ value, set }: { value: string; set: (v: string) => void }) {
  return (
    <>
      <Input
        label="API key or secret reference"
        type="password"
        autoComplete="off"
        maxLength={4096}
        value={value}
        onChange={(e) => set(e.currentTarget.value)}
      />
      <SecretSource value={value} set={set} />
      <p className="text-xs text-secondary">
        API keys last until the app exits. To reuse a key, enter a keychain: or op:// reference. Local servers can use
        an empty key.
      </p>
    </>
  );
}
function Entry({ g }: { g: Generator }) {
  const t = useTranslation();
  const { run, busy, error } = useControls();
  const [models, setModels] = useState<string[]>([]),
    [passed, setPassed] = useState(false),
    [editing, edit] = useState(false),
    [key, setKey] = useState("");
  return (
    <section className="space-y-2 border-t py-2" aria-label={g.kind + " " + g.model}>
      <div className="flex flex-wrap items-center gap-2">
        <strong>
          {g.kind} · {g.model}
        </strong>
        <Switch
          disabled={busy}
          checked={g.enabled}
          aria-label={"Enable " + g.model}
          onCheckedChange={() => void run("toggle", { id: g.id })}
        />
      </div>
      <p className="break-all text-xs text-secondary">
        {g.base} ·{" "}
        {g.credential === "temporary"
          ? "Temporary API key"
          : g.credential === "reference"
            ? "Secret reference"
            : "No key"}
      </p>
      <div className="flex flex-wrap gap-2">
        <Button
          variant="secondary"
          size="sm"
          disabled={busy || !g.enabled}
          onClick={() => {
            setPassed(false);
            void run("test", { id: g.id }, () => setPassed(true));
          }}
        >
          {t("Test")}
        </Button>
        <Button
          variant="secondary"
          size="sm"
          disabled={busy || !g.enabled}
          onClick={() => void run("models", { id: g.id }, (list) => setModels(list as string[]))}
        >
          Show models
        </Button>
        <Button
          variant="secondary"
          size="sm"
          disabled={busy}
          onClick={() => {
            edit(!editing);
            setKey("");
          }}
        >
          Change key
        </Button>
        <Button variant="ghost" size="sm" disabled={busy} onClick={() => void run("remove", { id: g.id })}>
          Remove generator
        </Button>
      </div>
      {editing && (
        <>
          <KeyField value={key} set={setKey} />
          <Button
            size="sm"
            disabled={busy || !key.trim()}
            onClick={() =>
              void run("key", { id: g.id, key }, () => {
                setKey("");
                edit(false);
                setPassed(false);
              })
            }
          >
            {t("Save key")}
          </Button>
        </>
      )}
      {passed && <p role="status">Generator responded.</p>}
      {models.length > 0 && (
        <Choice
          label="Available models"
          values={Array.from(new Set([g.model, ...models])).map((value) => ({ value, label: value }))}
          current={g.model}
          disabled={busy}
          onChange={(model) => void run("model", { id: g.id, model }, () => setPassed(false))}
        />
      )}
      {error && (
        <p role="alert" className="break-words text-danger">
          {error}
        </p>
      )}
    </section>
  );
}
export function TextGenerators() {
  const t = useTranslation();
  const { data, error: readError } = useTextGenerators();
  const [adding, add] = useState(false),
    [kind, setKind] = useState("OpenAI"),
    [model, setModel] = useState(""),
    [base, setBase] = useState(""),
    [key, setKey] = useState("");
  const { run, busy, error } = useControls();
  const close = () => {
    setKey("");
    setModel("");
    setBase("");
    add(false);
  };
  return (
    <details className="mx-3 space-y-3 text-sm sm:mx-4">
      <summary className="cursor-pointer font-medium">Text generators</summary>
      {readError && (
        <p role="alert" className="break-words text-danger">
          {String(readError)}
        </p>
      )}
      {data?.locked ? (
        <ManagedBy />
      ) : (
        data && (
          <>
            <GeneratorChoice task="default" />
            {data.items.map((g) => (
              <Entry g={g} key={g.id} />
            ))}
            {!adding ? (
              <Button size="sm" variant="secondary" onClick={() => add(true)}>
                Add generator
              </Button>
            ) : (
              <>
                <Choice
                  label="Generator type"
                  values={["OpenAI", "Anthropic", "OpenRouter", "Custom"].map((value) => ({ label: t(value), value }))}
                  current={kind}
                  disabled={busy}
                  onChange={(v) => {
                    setKind(v);
                    setKey("");
                    setBase("");
                  }}
                />
                {kind === "Custom" && (
                  <Input
                    label="OpenAI-compatible base URL"
                    placeholder="http://127.0.0.1:11434/v1"
                    value={base}
                    onChange={(e) => {
                      setBase(e.currentTarget.value);
                      setKey("");
                    }}
                  />
                )}
                <Input
                  label="Generator model ID"
                  maxLength={256}
                  value={model}
                  onChange={(e) => setModel(e.currentTarget.value)}
                />
                <KeyField value={key} set={setKey} />
                <div className="flex gap-2">
                  <Button
                    size="sm"
                    disabled={busy || !model.trim() || (kind !== "Custom" ? !key.trim() : !base.trim())}
                    onClick={() => void run("add", { kind, model, base, key }, close)}
                  >
                    Save generator
                  </Button>
                  <Button size="sm" variant="ghost" disabled={busy} onClick={close}>
                    {t("Cancel")}
                  </Button>
                </div>
                {error && (
                  <p role="alert" className="break-words text-danger">
                    {error}
                  </p>
                )}
              </>
            )}
          </>
        )
      )}
    </details>
  );
}
export function ThreadGenerator({ project }: { project?: string }) {
  const { data } = useTextGenerators(project);
  const { run, busy, error } = useControls();
  const [draft, setDraft] = useState<string>();
  if (!data || data.locked || !data.items.length) return null;
  return (
    <section className="space-y-3 py-3">
      <GeneratorChoice task="default" />
      {project && (
        <>
          <Textarea
            label="Thread title instructions for this project"
            value={draft ?? data.instructions}
            maxLength={2048}
            onChange={(e) => setDraft(e.currentTarget.value)}
          />
          <Button
            size="sm"
            variant="secondary"
            disabled={busy || draft === undefined}
            onClick={() => void run("instructions", { project, text: draft }, () => setDraft(undefined))}
          >
            Save title instructions
          </Button>
          {error && (
            <p role="alert" className="break-words text-danger">
              {error}
            </p>
          )}
        </>
      )}
    </section>
  );
}
