import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { useHotkey } from "@tanstack/react-hotkeys";
import { useLayoutEffect, useRef, useState, useSyncExternalStore } from "react";
import { useTranslation } from "./internationalization";
import { saveMemory } from "./ipc";
import {
  closeMemory,
  getMemoryEditor,
  memoryText,
  previewMemory,
  subscribeMemory,
  type MemoryEdit,
} from "./memory-document";

export function MemoryEditor() {
  const edit = useSyncExternalStore(subscribeMemory, getMemoryEditor);
  return edit && <Editor key={edit.document.ticket} edit={edit} />;
}

function Editor({ edit }: { edit: MemoryEdit }) {
  const t = useTranslation();
  const file = edit.document;
  const [original] = useState(() => previewMemory(file.content));
  const [text, setText] = useState(original);
  const [confirm, setConfirm] = useState(false);
  const [status, setStatus] = useState("");
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);
  const [copied, setCopied] = useState(false);
  const [copyError, setCopyError] = useState("");
  const sent = useRef(false);
  const input = useRef<HTMLTextAreaElement>(null);
  const region = useRef<HTMLDivElement>(null);
  const keep = useRef<HTMLButtonElement>(null);
  const changed = text !== original && !status;
  const requestClose = () => {
    if (saving) return false;
    if (changed) {
      setConfirm(true);
      return false;
    }
    closeMemory(edit);
    return true;
  };
  useLayoutEffect(() => {
    edit.requestClose = requestClose;
    return () => {
      delete edit.requestClose;
    };
  });
  useLayoutEffect(() => {
    if (confirm) keep.current?.focus();
    else input.current?.focus();
  }, [confirm]);
  const save = async () => {
    if (!changed || sent.current || confirm) return;
    sent.current = true;
    setSaving(true);
    try {
      setStatus(await saveMemory(edit.id, file.ticket, memoryText(file.content, text)));
    } catch (reason) {
      setError(String(reason));
    } finally {
      setSaving(false);
    }
  };
  useHotkey("Mod+S", () => void save(), { target: region, ignoreInputs: false, conflictBehavior: "allow" });
  useHotkey("Control+S", () => void save(), {
    target: region,
    enabled: /Mac/.test(navigator.platform),
    ignoreInputs: false,
    conflictBehavior: "allow",
  });
  const copy = async () => {
    setCopyError("");
    try {
      await navigator.clipboard.writeText(text);
      setCopied(true);
    } catch {
      setCopyError(t("Copy failed. Select the text in the editor and copy it manually."));
    }
  };
  return (
    <Dialog
      open
      onOpenChange={(shown) => {
        if (!shown) requestClose();
      }}
    >
      <DialogPopup className="w-[44rem] max-w-[94vw]" initialFocus={() => input.current}>
        <DialogHeader title={file.title ?? t("Edit memory document")} description={file.path} />
        <DialogBody>
          <div className="flex flex-col gap-3 text-sm" ref={region}>
            {status ? (
              <p role="status">{status}</p>
            ) : (
              <textarea
                ref={input}
                aria-label={file.title ? t("Document") : t("Memory document")}
                spellCheck={false}
                readOnly={saving || confirm}
                className="field h-[44vh] w-full resize-y rounded-control border p-3 font-mono text-sm leading-5"
                value={text}
                onChange={(event) => {
                  setText(event.target.value);
                  setCopied(false);
                }}
              />
            )}
            {saving && <p role="status">{t("Saving the document…")}</p>}
            {error && (
              <p role="alert" className="text-danger">
                {error} {t("Your text is still here. Copy it, reopen the document and compare with the current file.")}
              </p>
            )}
            {copyError && (
              <p role="alert" className="text-danger">
                {copyError}
              </p>
            )}
            {confirm ? (
              <div
                role="group"
                aria-label={t("Unsaved changes")}
                className="flex flex-wrap items-center justify-end gap-2"
              >
                <p className="me-auto" role="alert">
                  {t("Discard your unsaved edits?")}
                </p>
                <Button size="sm" variant="secondary" ref={keep} onClick={() => setConfirm(false)}>
                  {t("Keep editing")}
                </Button>
                <Button size="sm" onClick={() => closeMemory(edit)}>
                  {t("Discard changes")}
                </Button>
              </div>
            ) : (
              <div className="flex justify-end gap-2">
                {error && (
                  <Button size="sm" variant="secondary" onClick={() => void copy()}>
                    {copied ? t("Copied") : t("Copy edits")}
                  </Button>
                )}
                <Button size="sm" variant="secondary" disabled={saving} onClick={requestClose}>
                  {status ? t("Done") : t("Cancel")}
                </Button>
                {!status && (
                  <Button size="sm" disabled={!changed || saving || !!error} onClick={() => void save()}>
                    {t("Save")}
                  </Button>
                )}
              </div>
            )}
          </div>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}
