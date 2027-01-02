// The saved workflow scripts on the Workflows page, after T3 Code's WorkflowDefinitionEditor.tsx (MIT), with what ADE
// adds: starting a script by hand and copying one from T3 Code.
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { Input } from "@rokartur/ui/input";
import { Textarea } from "@rokartur/ui/textarea";
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import {
  AUTOMATIONS_KEY,
  importCandidates,
  importWorkflow,
  previewWorkflowImport,
  type Definition,
} from "./automations-ipc";
import { errorText, workflowFileName } from "./automations-model";
import { DialogFooter } from "./dialog-footer";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";

/** Runs one change; resolves whether it worked. */
export type Act = (run: () => Promise<unknown>) => Promise<boolean>;

type Props = {
  definitions: Definition[];
  open: (file: string) => void;
  /** Null while Workflows are off: nothing starts. */
  start: ((definition: Definition) => void) | null;
  importFile: () => void;
};

export function WorkflowDefinitions({ definitions, open, start, importFile }: Props) {
  const t = useTranslation();
  const [naming, setNaming] = useState<string | null>(null);
  const begin = () => {
    const wanted = (naming ?? "").trim();
    const file = workflowFileName(/\.[jt]s$/i.test(wanted) ? wanted : `${wanted}.ts`);
    if (wanted && file) open(file);
  };
  return (
    <div className="min-h-0 flex-1 overflow-auto">
      <div className="mx-auto w-full max-w-3xl space-y-3 p-4 sm:p-6">
        <div className="flex flex-wrap items-start gap-3">
          <p className="min-w-48 flex-1 text-xs text-muted">
            {t(
              "Agent keeps JavaScript and TypeScript workflows in its data folder. Agent steps use your settings and permission mode.",
            )}
          </p>
          {naming === null ? (
            <div className="flex shrink-0 items-center gap-1">
              <Button size="sm" variant="ghost" className="text-muted" onClick={importFile}>
                {t("Import from T3 Code")}
              </Button>
              <Button size="sm" variant="secondary" onClick={() => setNaming("")}>
                <span className="flex items-center gap-1.5">
                  <Icon name="plus" />
                  {t("New file")}
                </span>
              </Button>
            </div>
          ) : (
            <form
              className="flex shrink-0 items-center gap-1"
              onSubmit={(event) => {
                event.preventDefault();
                begin();
              }}
            >
              <Input
                autoFocus
                dir="ltr"
                spellCheck={false}
                autoComplete="off"
                label={t("File name")}
                hideLabel
                placeholder="release.ts"
                value={naming}
                onChange={(event) => setNaming(event.target.value)}
                onKeyDown={(event) => {
                  if (event.key !== "Escape") return;
                  event.preventDefault();
                  setNaming(null);
                }}
              />
              <Button size="sm" type="submit" variant="secondary">
                {t("Create")}
              </Button>
            </form>
          )}
        </div>
        {definitions.length === 0 ? (
          <p className="rounded-control border border-dashed border-border p-6 text-center text-sm text-muted">
            {t("No workflows yet. Make the first file here, or ask an agent to write one.")}
          </p>
        ) : (
          <ul className="divide-y divide-border rounded-control border border-border">
            {definitions.map((definition) => (
              <Row key={definition.file} definition={definition} open={open} start={start} />
            ))}
          </ul>
        )}
      </div>
    </div>
  );
}

function Row({ definition, open, start }: { definition: Definition } & Pick<Props, "open" | "start">) {
  const t = useTranslation();
  const { file, name, description, phases, problem } = definition;
  const about = [name, description, phases.join(" → ")].filter(Boolean).join(" · ");
  return (
    <li className="group flex items-center gap-2 pr-3 hover:bg-surface-muted/50">
      <button
        type="button"
        onClick={() => open(file)}
        className="flex min-w-0 flex-1 items-center gap-3 rounded-control px-3 py-2.5 text-start focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none focus-visible:ring-inset"
      >
        <Icon name="file-code" className="text-muted" />
        <span className="min-w-0 flex-1">
          <span className="block truncate font-mono text-sm">{file}</span>
          <span className="block truncate text-xs text-muted" title={problem ?? undefined}>
            {problem ?? (about || t("Defines no workflows"))}
          </span>
        </span>
        {problem && <span className="shrink-0 text-xs font-medium text-danger">{t("Does not load")}</span>}
      </button>
      {!problem && (
        <Button
          size="sm"
          variant="ghost"
          aria-label={t("Run {name}", { name: file })}
          disabled={!start}
          onClick={() => start?.(definition)}
        >
          {t("Run")}
        </Button>
      )}
    </li>
  );
}

export function StartDialog({
  definition,
  project,
  onStart,
  onClose,
}: {
  definition: Definition;
  project: string | undefined;
  onStart: (input: string, key: string | null, project: string) => Promise<boolean>;
  onClose: () => void;
}) {
  const t = useTranslation();
  const [input, setInput] = useState("");
  const [key, setKey] = useState("");
  const [folder, setFolder] = useState(project ?? "");
  const [working, setWorking] = useState(false);
  const start = async () => {
    setWorking(true);
    const started = await onStart(input, key.trim() || null, folder.trim());
    setWorking(false);
    if (started) onClose();
  };
  return (
    <Dialog open onOpenChange={(open) => !open && !working && onClose()}>
      <DialogPopup className="w-[min(96vw,36rem)]">
        <DialogHeader
          title={t("Run {name}", { name: definition.name || definition.file })}
          description={definition.description || t("Starts a new thread that runs the script.")}
        />
        <DialogBody>
          <form
            className="flex flex-col gap-4"
            onSubmit={(event) => {
              event.preventDefault();
              void start();
            }}
          >
            <Textarea
              label={t("Input")}
              value={input}
              rows={4}
              autoFocus
              description={t("Handed to the script as its arguments. Leave it empty when the script takes none.")}
              onChange={(event) => setInput(event.target.value)}
            />
            <Input
              label={t("Project folder")}
              value={folder}
              placeholder={t("None: a thread without a project")}
              spellCheck={false}
              autoComplete="off"
              onChange={(event) => setFolder(event.target.value)}
            />
            <Input
              label={t("Key")}
              value={key}
              placeholder={t("Optional")}
              spellCheck={false}
              autoComplete="off"
              description={t("A second start with the same key opens the first run instead of making another.")}
              onChange={(event) => setKey(event.target.value)}
            />
            <DialogFooter>
              <Button type="button" variant="secondary" onClick={onClose} disabled={working}>
                {t("Cancel")}
              </Button>
              <Button type="submit" variant="primary" loading={working}>
                {t("Start run")}
              </Button>
            </DialogFooter>
          </form>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

export function ImportDialog({
  definitions,
  act,
  onClose,
}: {
  definitions: Definition[];
  act: Act;
  onClose: () => void;
}) {
  const t = useTranslation();
  const [file, setFile] = useState<string | null>(null);
  const [working, setWorking] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const candidates = useQuery({
    queryKey: [AUTOMATIONS_KEY, "import-candidates"],
    queryFn: importCandidates,
    refetchInterval: 2000,
    gcTime: 0,
    retry: false,
  });
  const preview = useQuery({
    queryKey: [AUTOMATIONS_KEY, "import-preview", file],
    queryFn: () => previewWorkflowImport(file!),
    enabled: file !== null,
    staleTime: "static",
    gcTime: 0,
    retry: false,
  });
  const duplicate = definitions.some((definition) => definition.file === file);
  const copy = async () => {
    if (!file || !preview.data || duplicate || working) return;
    const hash = preview.data.definition.hash;
    setWorking(true);
    setProblem(null);
    const ok = await act(() =>
      importWorkflow(file, hash).catch((error: unknown) => {
        setProblem(errorText(error));
        throw error;
      }),
    );
    setWorking(false);
    if (ok) onClose();
  };
  return (
    <Dialog open onOpenChange={(open) => !open && !working && onClose()}>
      <DialogPopup className="w-[min(96vw,52rem)]">
        <DialogHeader
          title={t("Import from T3 Code")}
          description={t(
            "Review a TypeScript file from ~/.t3/workflows. Agent saves a separate copy with triggers off and leaves the original unchanged.",
          )}
        />
        <DialogBody>
          <div className="flex flex-col gap-3 text-sm">
            {candidates.isPending && <p>{t("Looking for workflows…")}</p>}
            {candidates.isError && <p role="alert">{errorText(candidates.error)}</p>}
            {candidates.data?.length === 0 && <p>{t("No TypeScript workflows found.")}</p>}
            <div
              className="flex max-h-32 flex-wrap gap-1 overflow-auto"
              role="group"
              aria-label={t("Available workflows")}
            >
              {candidates.data?.map((name) => (
                <Button
                  key={name}
                  variant={file === name ? "secondary" : "ghost"}
                  size="sm"
                  aria-pressed={file === name}
                  disabled={working}
                  onClick={() => {
                    setFile(name);
                    setProblem(null);
                  }}
                >
                  {name}
                </Button>
              ))}
            </div>
            {file && (
              <>
                {preview.isError && <p role="alert">{errorText(preview.error)}</p>}
                {preview.isPending && <p>{t("Loading preview…")}</p>}
                {preview.data && (
                  <Textarea
                    readOnly
                    label={t("Script preview")}
                    rows={12}
                    value={preview.data.text}
                    className="automations-script"
                  />
                )}
                {duplicate && <p role="alert">{t("A workflow with this file name already exists.")}</p>}
                {problem && <p role="alert">{problem}</p>}
              </>
            )}
            <DialogFooter>
              {file && (
                <Button
                  variant="ghost"
                  disabled={working || preview.isFetching}
                  onClick={() => {
                    setProblem(null);
                    void preview.refetch();
                  }}
                >
                  {t("Reload preview")}
                </Button>
              )}
              <Button variant="secondary" disabled={working} onClick={onClose}>
                {t("Cancel")}
              </Button>
              <Button
                variant="primary"
                loading={working}
                disabled={!file || !preview.data || duplicate || preview.isFetching || preview.isError || !!problem}
                onClick={() => void copy()}
              >
                {t("Import copy")}
              </Button>
            </DialogFooter>
          </div>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}
