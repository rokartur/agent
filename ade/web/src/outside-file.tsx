import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { useRef, useState } from "react";
import type { OutsideFile } from "./file-link";
import { LargeTextViewer } from "./file-preview-text";
import { useTranslation } from "./internationalization";

/** A link cannot grant access to this computer. The native picker supplies
 * one File from an explicit gesture. Its contents live only in this view:
 * no path-based IPC, workspace history, editor recovery copy or cache. */
export default function OutsideFilePreview({ target, close }: { target: OutsideFile; close: () => void }) {
  const t = useTranslation();
  const picker = useRef<HTMLInputElement>(null);
  const [reading, setReading] = useState(false);
  const [error, setError] = useState("");
  const [source, setSource] = useState<{ text: string; size: number }>();
  const choose = async (file: File) => {
    setError("");
    if (file.name.normalize() !== target.outside.normalize()) {
      setError("That file has a different name. Choose the file named above.");
      return;
    }
    if (file.size > 16 * 1024 * 1024) {
      setError("This file is larger than 16 MiB. Choose a smaller text file.");
      return;
    }
    setReading(true);
    try {
      const text = new TextDecoder("utf-8", { fatal: true }).decode(await file.arrayBuffer());
      if (text.includes("\0")) setError("Choose a UTF-8 text file.");
      else setSource({ text, size: file.size });
    } catch {
      setError("Could not read this file. Choose a UTF-8 text file and try again.");
    } finally {
      setReading(false);
    }
  };
  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open) close();
      }}
    >
      <DialogPopup size="sm" className={source ? "flex h-[84dvh] w-[90vw] max-w-5xl flex-col" : undefined}>
        <DialogHeader title={target.outside} />
        <DialogBody className="flex min-h-0 flex-1 flex-col gap-3">
          <p className="text-sm text-secondary">{t("Read-only · Outside the workspace")}</p>
          {source ? (
            <LargeTextViewer
              session=""
              path={target.outside}
              size={source.size}
              line={target.line}
              revision={0}
              suppliedText={source.text}
            />
          ) : (
            <>
              <p className="text-sm">
                {t("Choose the file on this computer to preview it. It won't be added to your project.")}
              </p>
              {error && (
                <p role="alert" className="text-sm text-danger">
                  {t(error)}
                </p>
              )}
              <input
                ref={picker}
                type="file"
                hidden
                onChange={(event) => {
                  const file = event.currentTarget.files?.[0];
                  event.currentTarget.value = "";
                  if (file) void choose(file);
                }}
              />
              <div className="flex justify-end gap-2">
                <Button variant="ghost" onClick={close}>
                  {t("Cancel")}
                </Button>
                <Button
                  disabled={reading}
                  onClick={(event) => {
                    if (event.nativeEvent.isTrusted) picker.current?.click();
                  }}
                >
                  {reading ? t("Reading…") : t("Choose file")}
                </Button>
              </div>
            </>
          )}
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}
