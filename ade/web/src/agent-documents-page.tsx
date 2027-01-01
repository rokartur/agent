import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { Input } from "@rokartur/ui/input";
import { RowLight } from "@rokartur/ui/row-light";
import { Switch } from "@rokartur/ui/switch";
import { useHotkey } from "@tanstack/react-hotkeys";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { cn } from "cn";
import { useRef, useState, useSyncExternalStore } from "react";
import {
  changeDocument,
  getDrafts,
  listDocuments,
  readDocument,
  setDraft,
  subscribeDrafts,
  type AgentDocument,
} from "./agent-documents-model";
import { ChoiceSelect } from "./choice-select";
import { Icon } from "./icon";
import { msg, useTranslation } from "./internationalization";
import { memoryText, previewMemory } from "./memory-document";
import { changeSkills } from "./tool-settings-ipc";
import { ConfirmDialog } from "./tool-settings-layout";
import { folderName } from "./tool-settings-model";

const LIST = "agent-documents";
const FILE = "agent-document";
const GROUPS: { kind: AgentDocument["kind"]; title: string }[] = [
  { kind: "instructions", title: msg("Instructions") },
  { kind: "skill", title: msg("Skills") },
  { kind: "prompt", title: msg("Prompt templates") },
  { kind: "subagent", title: msg("Subagents") },
  { kind: "memory", title: msg("Memory") },
];

function useRefresh() {
  const client = useQueryClient();
  return () => Promise.all([LIST, FILE, "tool-settings"].map((key) => client.invalidateQueries({ queryKey: [key] })));
}

export function AgentDocumentsPage({ project }: { project: string | null }) {
  const t = useTranslation();
  const refresh = useRefresh();
  const drafts = useSyncExternalStore(subscribeDrafts, getDrafts);
  const view = useQuery({ queryKey: [LIST, project], queryFn: () => listDocuments(project), retry: false });
  const [search, setSearch] = useState("");
  const [picked, setPicked] = useState("");
  const [creating, setCreating] = useState(false);
  if (!view.data)
    return (
      <p role={view.isError ? "alert" : "status"} className="settings-waiting pt-6">
        {view.isError ? String(view.error) : t("Reading files…")}
      </p>
    );

  // An edit whose file is gone, or of another project, keeps a row: quit waits until it is saved or discarded.
  const documents = [...view.data.documents];
  for (const path of drafts.keys()) {
    if (documents.some((document) => document.path === path)) continue;
    documents.push({
      kind: "instructions",
      name: folderName(path),
      description: "",
      path,
      global: false,
      missing: true,
      read_only: false,
      hidden: false,
    });
  }
  const words = search.toLowerCase().split(/\s+/).filter(Boolean);
  const shown = documents.filter((document) => {
    const text = `${document.name} ${document.description} ${document.path}`.toLowerCase();
    return words.every((word) => text.includes(word));
  });
  const open =
    documents.find((document) => document.path === picked) ?? documents.find((document) => !document.missing);
  const tag = (document: AgentDocument) => {
    if (drafts.has(document.path)) return t("Edited");
    if (document.missing) return t("Not created");
    if (document.hidden) return t("Hidden");
    return document.global ? t("Global") : folderName(project ?? "");
  };

  return (
    <div className="@container flex min-h-0 flex-1 flex-col">
      <div className="mt-3 grid min-h-0 flex-1 grid-rows-[2fr_3fr] border-border border-t @2xl:grid-cols-[17rem_minmax(0,1fr)] @2xl:grid-rows-1">
        <div className="flex min-h-0 flex-col gap-2 border-border border-b p-3 @2xl:border-r @2xl:border-b-0">
          <div className="flex items-center gap-2">
            <Input
              label={t("Search files")}
              hideLabel
              type="search"
              placeholder={t("Search files")}
              value={search}
              onChange={(event) => setSearch(event.target.value)}
              className="min-w-0 flex-1"
            />
            <Button variant="secondary" size="sm" onClick={() => setCreating(true)}>
              <Icon name="plus" />
              {t("New")}
            </Button>
          </div>
          <div className="relative min-h-0 flex-1 overflow-y-auto">
            <RowLight className="bg-selected" />
            {view.data.untrusted && (
              <p className="p-2 text-xs text-secondary">
                {t("Trust this project in Settings, Tools to see its files here.")}
              </p>
            )}
            {shown.length === 0 && <p className="p-2 text-xs text-secondary">{t("No file matches.")}</p>}
            {GROUPS.map(({ kind, title }) => {
              const rows = shown.filter((document) => document.kind === kind);
              if (!rows.length) return null;
              return (
                <section key={kind} aria-label={t(title)} className="pb-2">
                  <h2 className="px-2 py-1 text-xs text-secondary">{t(title)}</h2>
                  <ul>
                    {rows.map((document) => (
                      <li key={document.path}>
                        <button
                          type="button"
                          title={document.path}
                          aria-current={document === open ? "true" : undefined}
                          data-active={document === open || undefined}
                          className="relative flex h-control-sm w-full items-center gap-2 rounded-md px-2 text-left text-sm not-data-active:hover:bg-hover"
                          onClick={() => setPicked(document.path)}
                        >
                          <span
                            className={cn(
                              "min-w-0 flex-1 truncate",
                              (document.missing || document.hidden) && "text-secondary",
                            )}
                          >
                            {document.name}
                          </span>
                          <span className="max-w-24 shrink-0 truncate text-xs text-secondary">{tag(document)}</span>
                        </button>
                      </li>
                    ))}
                  </ul>
                </section>
              );
            })}
          </div>
        </div>
        {open && <Editor key={open.path} document={open} project={project} />}
      </div>
      {creating && (
        <NewDocument
          project={view.data.untrusted ? null : project}
          onCreated={async (path) => {
            await refresh();
            setSearch("");
            setPicked(path);
            setCreating(false);
          }}
          onClose={() => setCreating(false)}
        />
      )}
    </div>
  );
}

function Editor({ document, project }: { document: AgentDocument; project: string | null }) {
  const t = useTranslation();
  const client = useQueryClient();
  const refresh = useRefresh();
  const region = useRef<HTMLDivElement>(null);
  const [deleting, setDeleting] = useState(false);
  const { path } = document;
  const draft = useSyncExternalStore(subscribeDrafts, getDrafts).get(path);
  // Without a cache a reopened file is read before it can be edited, so an edit never starts from an old text.
  const file = useQuery({
    queryKey: [FILE, project, path],
    queryFn: () => readDocument(project, path),
    enabled: !draft,
    gcTime: 0,
    retry: false,
  });
  const act = useMutation({ mutationFn: (run: () => Promise<unknown>) => run(), onSuccess: refresh });
  const source = draft ? draft.source : (file.data ?? null);
  const ready = !!draft || file.data !== undefined;

  const save = async () => {
    if (!draft) return;
    const text = memoryText(draft.source ?? "", draft.text);
    await changeDocument(draft.project, { kind: "save", path, expected: draft.source, text });
    client.setQueryData([FILE, project, path], text);
    // The file can be closed, reopened and edited again while it is saved.
    const newer = getDrafts().get(path);
    setDraft(path, newer && newer !== draft ? { ...newer, source: text } : null);
  };
  const submit = () => {
    if (draft && !act.isPending) act.mutate(save);
  };
  useHotkey("Mod+S", submit, { target: region, ignoreInputs: false, conflictBehavior: "allow" });
  const problem = act.error ?? file.error;

  return (
    <div ref={region} className="flex min-h-0 min-w-0 flex-col gap-3 p-4">
      <div className="flex flex-col gap-1">
        <div className="flex items-center gap-3">
          <h2 className="min-w-0 flex-1 truncate font-medium text-base">{document.name}</h2>
          {document.kind === "skill" && (
            <Switch
              label={document.hidden ? t("Hidden") : t("Shown")}
              checked={!document.hidden}
              disabled={act.isPending}
              onCheckedChange={() =>
                act.mutate(() => changeSkills(project, { kind: "toggle_skill", name: document.name }))
              }
            />
          )}
        </div>
        <p className="truncate font-mono text-xs text-secondary" title={path}>
          {path}
        </p>
        {document.description && <p className="line-clamp-2 text-xs text-secondary">{t(document.description)}</p>}
      </div>
      <textarea
        aria-label={t("Text of {name}", { name: document.name })}
        spellCheck={false}
        readOnly={!ready || document.read_only || act.isPending}
        placeholder={document.missing ? t("This file does not exist yet. Type its text and save.") : undefined}
        className="field min-h-0 w-full flex-1 resize-none rounded-control border p-3 font-mono text-sm leading-5"
        value={draft ? draft.text : previewMemory(source ?? "")}
        onChange={(event) => {
          const text = event.target.value;
          const same = text === previewMemory(source ?? "");
          setDraft(path, same ? null : { project: draft ? draft.project : project, source, text });
        }}
      />
      {problem && (
        <p role="alert" className="text-danger text-sm">
          {String(problem)} {draft && t("Your text is still here. Discard it to read the file again.")}
        </p>
      )}
      <div className="flex flex-wrap items-center justify-end gap-2">
        <p className="min-w-0 flex-1 basis-40 text-xs text-secondary">
          {document.read_only
            ? t("Part of a plugin or the app, whose update would write over an edit.")
            : t("New sessions read the change. In a running one, type /reload.")}
        </p>
        {!document.missing && (
          <Button
            variant="ghost"
            size="sm"
            onClick={() => act.mutate(() => changeDocument(project, { kind: "reveal", path }))}
          >
            {t("Show in folder")}
          </Button>
        )}
        {!document.missing && !document.read_only && (
          <Button variant="ghost" size="sm" disabled={act.isPending} onClick={() => setDeleting(true)}>
            {t("Delete")}
          </Button>
        )}
        {draft && (
          <Button
            variant="secondary"
            size="sm"
            disabled={act.isPending}
            onClick={() => {
              setDraft(path, null);
              act.reset();
              void client.invalidateQueries({ queryKey: [FILE] });
            }}
          >
            {t("Discard")}
          </Button>
        )}
        {!document.read_only && (
          <Button variant="primary" size="sm" disabled={!draft} loading={act.isPending} onClick={submit}>
            {t("Save")}
          </Button>
        )}
      </div>
      {deleting && (
        <ConfirmDialog
          title={t("Delete {name}?", { name: document.name })}
          description={
            path.endsWith("SKILL.md")
              ? t("The skill's folder goes with every file in it. This cannot be undone.")
              : t("The file is deleted from disk. This cannot be undone.")
          }
          confirmLabel={t("Delete")}
          danger
          onConfirm={() =>
            act
              .mutateAsync(async () => {
                await changeDocument(project, { kind: "delete", path });
                setDraft(path, null);
              })
              .then(
                () => true,
                () => false,
              )
          }
          onClose={() => setDeleting(false)}
        >
          <p className="break-all font-mono text-xs">{path}</p>
          {act.error && (
            <p role="alert" className="text-danger text-sm">
              {String(act.error)}
            </p>
          )}
        </ConfirmDialog>
      )}
    </div>
  );
}

function NewDocument({
  project,
  onCreated,
  onClose,
}: {
  project: string | null;
  onCreated: (path: string) => Promise<void>;
  onClose: () => void;
}) {
  const t = useTranslation();
  const [document, setDocument] = useState<AgentDocument["kind"]>("skill");
  const [name, setName] = useState("");
  const [place, setPlace] = useState("global");
  const create = useMutation({
    mutationFn: () =>
      changeDocument(project, { kind: "create", document, name: name.trim(), global: place === "global" }),
    onSuccess: onCreated,
  });
  return (
    <Dialog open onOpenChange={(open) => !open && !create.isPending && onClose()}>
      <DialogPopup size="sm">
        <DialogHeader title={t("New file")} description={t("It starts from a short template you then edit.")} />
        <DialogBody>
          <form
            className="flex flex-col gap-3"
            onSubmit={(event) => {
              event.preventDefault();
              create.mutate();
            }}
          >
            <div className="flex flex-wrap gap-2">
              <ChoiceSelect
                label={t("Kind")}
                value={document}
                options={[
                  { value: "skill", label: t("Skill") },
                  { value: "prompt", label: t("Prompt template") },
                  { value: "subagent", label: t("Subagent") },
                ]}
                onChange={setDocument}
              />
              {project && (
                <ChoiceSelect
                  label={t("Where")}
                  value={place}
                  options={[
                    { value: "global", label: t("Global") },
                    { value: "project", label: folderName(project) },
                  ]}
                  onChange={setPlace}
                />
              )}
            </div>
            <Input
              label={t("Name")}
              value={name}
              placeholder="release-notes"
              autoFocus
              spellCheck={false}
              autoComplete="off"
              error={create.error ? String(create.error) : undefined}
              onChange={(event) => setName(event.target.value)}
            />
            <div className="flex justify-end gap-2">
              <Button type="button" variant="ghost" onClick={onClose} disabled={create.isPending}>
                {t("Cancel")}
              </Button>
              <Button type="submit" variant="primary" disabled={!name.trim()} loading={create.isPending}>
                {t("Create")}
              </Button>
            </div>
          </form>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}
