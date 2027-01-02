import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { Textarea } from "@rokartur/ui/textarea";
import { useRef, useState, useSyncExternalStore } from "react";
import { pendingRemoteDrafts, remoteDraftVersion, subscribeRemoteDrafts } from "./file-remote-drafts";
import { useTranslation } from "./internationalization";

type Draft = ReturnType<typeof pendingRemoteDrafts>[number];

function RecoveryItem({ record, index }: { record: Draft; index: number }) {
  const t = useTranslation();
  const [visible, reveal] = useState(false);
  const [confirm, ask] = useState(false);
  const text = visible ? record.reveal() : null;
  const label = t("Unsaved remote edit {number}", { number: index + 1 });
  return (
    <section className="space-y-2 rounded-panel border border-border p-3" aria-label={label}>
      <p className="text-sm font-medium">{label}</p>
      {text !== null && (
        <Textarea
          label={label}
          hideLabel
          value={text}
          readOnly
          spellCheck={false}
          autoComplete="off"
          className="h-36 font-mono text-xs select-text"
          onFocus={(event) => event.currentTarget.select()}
        />
      )}
      <div className="flex flex-wrap gap-2">
        {confirm ? (
          <>
            <p className="w-full text-sm">{t("Discard the only copy of this edit? This cannot be undone.")}</p>
            <Button size="sm" variant="secondary" onClick={() => ask(false)}>
              {t("Keep edit")}
            </Button>
            <Button size="sm" variant="danger" onClick={() => record.discard()}>
              {t("Confirm discard")}
            </Button>
          </>
        ) : (
          <>
            <Button size="sm" variant="secondary" onClick={() => reveal(!visible)}>
              {visible ? t("Hide unsaved edit") : t("Show unsaved edit")}
            </Button>
            {visible && (
              <Button size="sm" variant="danger" onClick={() => ask(true)}>
                {t("Discard unsaved edit")}
              </Button>
            )}
          </>
        )}
      </div>
    </section>
  );
}

/** A deleted file, a changed host directory or an expired connection can make
 * the original tree unavailable. Offer recovery without writing a local copy. */
export default function RemoteDraftRecovery() {
  useSyncExternalStore(subscribeRemoteDrafts, remoteDraftVersion);
  const drafts = pendingRemoteDrafts();
  return drafts.length ? <RecoveryDialog drafts={drafts} /> : null;
}

function RecoveryDialog({ drafts }: { drafts: Draft[] }) {
  const t = useTranslation();
  const [open, setOpen] = useState(false);
  const done = useRef<HTMLButtonElement>(null);
  return (
    <>
      <Button size="sm" variant="secondary" onClick={() => setOpen(true)}>
        {t("Review unsaved edits")}
      </Button>
      {open && (
        <Dialog open onOpenChange={setOpen}>
          <DialogPopup initialFocus={() => done.current}>
            <DialogHeader
              title={t("Unsaved remote edits")}
              description={t(
                "These edits exist only in this window. Reopen the remote file to save an edit, or copy its text before discarding it.",
              )}
            />
            <DialogBody className="flex max-h-[65vh] flex-col gap-3 overflow-auto">
              {drafts.map((record, index) => (
                <RecoveryItem key={record.id} record={record} index={index} />
              ))}
              <Button ref={done} variant="secondary" className="self-end" onClick={() => setOpen(false)}>
                {t("Done")}
              </Button>
            </DialogBody>
          </DialogPopup>
        </Dialog>
      )}
    </>
  );
}
