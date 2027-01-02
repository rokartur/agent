// One workflow script in an editor that fills the Workflows page, after T3 Code's WorkflowDefinitionEditor.tsx (MIT).
import { Button } from "@rokartur/ui/button";
import { Compartment } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { useQuery } from "@tanstack/react-query";
import { basicSetup } from "codemirror";
import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { AUTOMATIONS_KEY, saveWorkflowDefinition, workflowDefinition, type Definition } from "./automations-ipc";
import { errorText, workflowTemplate } from "./automations-model";
import { editorAppearance } from "./editor-appearance";
import { indentation } from "./file-editor";
import { languageOf } from "./file-language";
import { useTranslation } from "./internationalization";
import { editorPhrases } from "./text-editor-phrases";
import { afterSave, drafts, onDiskChange, sameText, type Disk, type Saved } from "./workflow-draft";

type Props = {
  file: string;
  /** The file in the folder's list, which is read again while the page is open; none for a new file. */
  listed: Definition | undefined;
  /** Workflows are on: a saved file can run. */
  on: boolean;
  /** The host keeps triggers the user enabled for the file. */
  hasTriggers: boolean;
  /** Where in the page's header the file's status and its actions go. */
  actions: HTMLElement | null;
  /** Reads the list again after a save. */
  saved: () => Promise<void>;
  remove: (definition: Definition) => void;
};

export default function WorkflowDefinitionEditor({ file, listed, ...props }: Props) {
  const t = useTranslation();
  // A key with the hash reads the text again when another program changes the file.
  const script = useQuery({
    queryKey: [AUTOMATIONS_KEY, "definition", file, listed?.hash],
    queryFn: () => workflowDefinition(file),
    enabled: !!listed,
    placeholderData: (previous) => previous,
    gcTime: 0,
    retry: false,
  });
  if (listed && !script.data && !drafts.has(file)) {
    return (
      <p role={script.isError ? "alert" : "status"} className="p-6 text-sm text-muted">
        {script.isError ? errorText(script.error) : t("Loading the editor…")}
      </p>
    );
  }
  const disk = listed && script.data ? { text: script.data.text, hash: script.data.definition.hash } : null;
  return <Surface key={file} file={file} listed={listed} disk={disk} {...props} />;
}

function Surface({ file, listed, disk, on, hasTriggers, actions, saved, remove }: Props & { disk: Disk | null }) {
  const t = useTranslation();
  const host = useRef<HTMLDivElement>(null);
  const editor = useRef<EditorView | null>(null);
  const [start] = useState(() => drafts.get(file) ?? { base: disk, text: disk?.text ?? workflowTemplate(file) });
  /** What the draft began from; null while the file is not on disk. */
  const [base, setBase] = useState(start.base);
  const [text, setText] = useState(start.text);
  /** The text on disk that changed under the edits, until the user settles it. */
  const [stale, setStale] = useState<Disk | null>(null);
  const [saving, setSaving] = useState<string | null>(null);
  const [savedAs, setSavedAs] = useState<Saved | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const dirty = !base || !sameText(text, base.text);

  useEffect(() => {
    if (dirty) drafts.set(file, { base, text });
    else drafts.delete(file);
  }, [file, base, text, dirty]);

  useEffect(() => {
    const language = new Compartment();
    const appearance = editorAppearance();
    const view = new EditorView({
      parent: host.current!,
      doc: start.text,
      extensions: [
        basicSetup,
        editorPhrases(),
        indentation(start.text),
        language.of([]),
        appearance.extension,
        EditorView.contentAttributes.of({ "aria-label": file }),
        EditorView.updateListener.of((update) => {
          if (update.docChanged) setText(update.state.doc.toString());
        }),
      ],
    });
    editor.current = view;
    const unwatch = appearance.watch(view);
    void languageOf(file).then((found) => found && view.dispatch({ effects: language.reconfigure(found) }));
    view.focus();
    return () => {
      unwatch();
      view.destroy();
    };
  }, [file, start]);

  const adopt = (next: Disk) => {
    setBase(next);
    setStale(null);
    setFailure(null);
    setSavedAs(null);
    const view = editor.current;
    if (view && !sameText(view.state.doc.toString(), next.text)) {
      view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: next.text } });
    }
  };
  const [seen, setSeen] = useState(start.base?.hash);
  useEffect(() => {
    if (!disk || disk.hash === seen) return;
    setSeen(disk.hash);
    const change = onDiskChange({ disk, base, text, saving });
    if (change === "follow") adopt(disk);
    else setStale(change === "stale" ? disk : null);
  });

  const save = async (enableTriggers = false) => {
    if (saving !== null || (!dirty && !enableTriggers)) return;
    if (!text.trim()) return setFailure(t("The script is empty."));
    const sent = base?.text.includes("\r\n") ? text.replace(/\r?\n/g, "\r\n") : text;
    setSaving(sent);
    setFailure(null);
    try {
      // Saving over a change on disk that was shown is a choice; one that lands meanwhile makes the save fail.
      const { hash } = await saveWorkflowDefinition(file, sent, (stale ?? base)?.hash ?? null, enableTriggers);
      setBase({ text: sent, hash });
      setStale(null);
      setSavedAs((before) => afterSave({ enabled: enableTriggers, hadTriggers: hasTriggers, before }));
      await saved();
    } catch (error) {
      setFailure(errorText(error));
    } finally {
      setSaving(null);
    }
  };

  const problem = listed?.problem;
  let status = "";
  if (saving !== null) status = t("Checking…");
  else if (dirty) status = t("Unsaved changes");
  else if (!savedAs || problem || failure) status = "";
  else if (savedAs === "triggers-off") status = t("Saved, triggers off");
  else status = on ? t("Saved and running") : t("Saved");

  return (
    <div
      className="flex min-h-0 flex-1 flex-col"
      onKeyDown={(event) => {
        if (event.key.toLowerCase() !== "s" || !(event.metaKey || event.ctrlKey) || event.shiftKey || event.altKey)
          return;
        event.preventDefault();
        if (!event.repeat) void save();
      }}
    >
      {actions &&
        createPortal(
          <>
            <span role="status" className="shrink-0 text-xs font-normal text-muted">
              {status}
            </span>
            {listed && (
              <Button size="sm" variant="ghost" disabled={saving !== null} onClick={() => remove(listed)}>
                {t("Delete")}
              </Button>
            )}
            {file.endsWith(".ts") && (
              <Button
                size="sm"
                variant="ghost"
                disabled={saving !== null}
                title={t(
                  "Allows automatic runs on schedules, webhook deliveries, new issues and new pull requests. Treat what they bring as untrusted.",
                )}
                onClick={() => void save(true)}
              >
                {t("Save and enable triggers")}
              </Button>
            )}
            <Button
              size="sm"
              variant="primary"
              disabled={!dirty || saving !== null}
              title={
                hasTriggers
                  ? t("Saving turns this file's automatic runs off. Save and enable triggers keeps them on.")
                  : undefined
              }
              onClick={() => void save()}
            >
              {t("Save")}
            </Button>
          </>,
          actions,
        )}
      {stale && (
        <div role="status" className="flex shrink-0 items-center gap-3 border-b border-border px-4 py-2 text-xs">
          <span className="min-w-0 flex-1 text-muted">
            {t("The file changed on disk while you were editing. Saving replaces that change.")}
          </span>
          <Button size="sm" variant="secondary" disabled={saving !== null} onClick={() => adopt(stale)}>
            {t("Load the file and drop my changes")}
          </Button>
        </div>
      )}
      {failure && <Problem title={t("Could not save")} text={failure} />}
      {problem && !failure && (
        <Problem title={savedAs ? t("Saved, but it does not run yet.") : t("Does not load")} text={problem} />
      )}
      <div
        ref={host}
        className="min-h-0 flex-1 [&>.cm-editor]:h-full [&>.cm-editor]:outline-none! [&_.cm-content]:[--focus-outline-width:0px]"
      />
    </div>
  );
}

function Problem({ title, text }: { title: string; text: string }) {
  return (
    <div role="alert" className="shrink-0 border-b border-border bg-danger/4 px-4 py-2 text-xs">
      <p className="font-medium text-danger">{title}</p>
      <p className="mt-1 max-h-32 overflow-auto whitespace-pre-wrap text-muted">{text}</p>
    </div>
  );
}
