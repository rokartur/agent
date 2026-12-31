import { Dialog, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { useQuery } from "@tanstack/react-query";
import { useId } from "react";
import { readableText } from "./attached-text";
import { LargeTextViewer } from "./file-preview-text";
import { useTranslation } from "./internationalization";
import { formatSize } from "./media";

/** A file added to a message, read as text over the window before it is sent. */
export default function AttachedFile({ file, close }: { file: File; close: () => void }) {
  const t = useTranslation();
  const text = useQuery({
    queryKey: ["attached-file", useId()],
    queryFn: () => readableText(file),
    retry: false,
    gcTime: 0,
  });
  return (
    <Dialog open onOpenChange={(open) => !open && close()}>
      <DialogPopup className="flex h-[min(85dvh,832px)] w-[min(100%-2rem,896px)] flex-col overflow-hidden">
        <DialogHeader title={file.name} description={formatSize(file.size)} />
        <div className="min-h-0 flex-1">
          {text.data ? (
            <LargeTextViewer session="" path={file.name} size={file.size} revision={0} suppliedText={text.data.text} />
          ) : (
            <p role="status" className="p-4 text-sm text-secondary">
              {text.isPending ? t("Loading…") : t("There is no preview of this file.")}
            </p>
          )}
        </div>
      </DialogPopup>
    </Dialog>
  );
}
