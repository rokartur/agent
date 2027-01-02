import { Button } from "@rokartur/ui/button";
import { Dialog, DialogDismiss, DialogPopup } from "@rokartur/ui/dialog";
import { useState, type KeyboardEvent } from "react";
import { useKeyContextValues } from "./keys-context";
import { renderedModeOf } from "./file-preview-kind";
import { FilesTab, rendersFirst, type OpenFile } from "./files-tab";
import { ToolbarGlyph } from "./icon";
import { useTranslation } from "./internationalization";
import type { SessionInfo } from "./ipc";

/** The file as a tab of the side panel shows it: a Markdown file read here stays rendered there. */
export function fileForPanel(file: OpenFile, rendered: (path: string) => boolean): OpenFile {
  return file.line === undefined && rendered(file.path) ? { ...file, preview: true } : file;
}

const rendered = (path: string) => {
  const mode = renderedModeOf(path);
  return mode !== null && rendersFirst(mode, true);
};

/** The dialog opens with the keyboard at its head: mod+f there goes to the file, whose own find takes it. */
function findInFile(event: KeyboardEvent<HTMLElement>) {
  if (!(event.metaKey || event.ctrlKey) || event.altKey || event.shiftKey || event.key.toLowerCase() !== "f") return;
  const file = event.currentTarget.querySelector("[data-editor], [data-file-preview]");
  const surface = file?.querySelector<HTMLElement>(".cm-content, [tabindex='0']:not(button)");
  if (!surface || file!.contains(document.activeElement)) return;
  event.preventDefault();
  surface.focus({ preventScroll: true });
  surface.dispatchEvent(new KeyboardEvent("keydown", event.nativeEvent));
}

/** A file of the session over the chat, where a link to it opens. The side panel stays as it is, until the file is
 * taken there. */
export default function FileLinkDialog({
  session,
  file: asked,
  openInTab,
  close,
}: {
  session: SessionInfo;
  file: OpenFile;
  openInTab: (file: OpenFile, document?: boolean) => void;
  close: () => void;
}) {
  const t = useTranslation();
  const [file, setFile] = useState(asked);
  // Keeps mod+f from Find in thread, behind the dialog.
  useKeyContextValues({ previewFocus: true });
  const leaveFor = (file: OpenFile, document?: boolean) => {
    close();
    openInTab(file, document);
  };
  return (
    <Dialog open onOpenChange={(open) => !open && close()}>
      <DialogPopup
        aria-label={file.path}
        data-testid="file-dialog"
        onKeyDown={findInFile}
        className="flex h-[min(85dvh,896px)] w-[min(100%-2rem,1024px)] flex-col overflow-hidden"
      >
        <div className="flex h-10 shrink-0 items-center justify-end pe-10">
          <Button variant="ghost" size="sm" className="text-xs" onClick={() => leaveFor(fileForPanel(file, rendered))}>
            <span className="flex items-center gap-1.5">
              <ToolbarGlyph name="panel-right" className="size-3.5" />
              {t("Open in panel")}
            </span>
          </Button>
          <DialogDismiss className="end-1.5 top-1.5 size-7" />
        </div>
        <div className="min-h-0 flex-1">
          <FilesTab
            session={session}
            request={asked}
            visible
            inDialog
            openInTab={leaveFor}
            openDocumentInBrowser={(path) => leaveFor({ path }, true)}
            onActiveFileChange={(next) => (next ? setFile(next) : close())}
          />
        </div>
      </DialogPopup>
    </Dialog>
  );
}
