// The composer's add menu beyond files: a snapshot of a window, the screen of a device, a recording of either, a
// recording of the microphone, and drawing on an attached picture. It is also where files sent to this session from
// elsewhere in the window (`attachToComposer`) join the draft. Every file goes through the limits of one message.
import { isTauri } from "@tauri-apps/api/core";
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { MenuItem, PromptInputAddMenu, usePromptInput, type PromptFile } from "@rokartur/ui/prompt-input";
import { useQuery } from "@tanstack/react-query";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { AnnotateDialog } from "./annotate-dialog";
import { useComposerFolder } from "./composer-folder";
import { onComposerAttach } from "./composer-attachments";
import { useTranslation } from "./internationalization";
import { attachmentProblem, checkAttachments, decodable, largeAttachmentsAllowed } from "./media";
import { mediaPermissions, voiceStatus } from "./media-ipc";
import { usePhones } from "./phones";
import { RecordAudioDialog } from "./voice-recorder";
import { snapshotPreferences, flySnapshot } from "./snapshot-feedback";
import { CaptureDialog, RecordDialog, recordTitle } from "./window-snapshot-dialogs";

type Open = null | "window" | "device" | "record" | "audio" | "annotate";

/** The pictures of a draft that can be drawn on. */
export function annotatable<T extends Pick<PromptFile, "name" | "type" | "state">>(files: T[]) {
  return files.filter((file) => file.state !== "error" && decodable(file.name, file.type));
}

type Props = {
  /** The session of this composer: files sent to it with `attachToComposer` are added to the draft. */
  sessionId?: string;
  remote?: boolean;
  /** More items for the menu. */
  children?: ReactNode;
};

export function ComposerAddMenu({ sessionId, remote = false, children }: Props) {
  const t = useTranslation();
  const prompt = usePromptInput();
  const [open, setOpen] = useState<Open>(null);
  /** The attached picture being drawn on. */
  const [target, setTarget] = useState<PromptFile | null>(null);
  const [notice, setNotice] = useState("");
  const folder = useComposerFolder(sessionId, remote, setNotice);
  // A build of the app without the media commands keeps the window snapshot it had and offers nothing it cannot do.
  const media = useQuery({
    queryKey: ["media-commands"],
    queryFn: () =>
      mediaPermissions().then(
        () => true,
        () => false,
      ),
    staleTime: Infinity,
  });
  const voice = useQuery({
    queryKey: ["voice-commands"],
    queryFn: () =>
      voiceStatus().then(
        () => true,
        () => false,
      ),
    staleTime: Infinity,
  });
  const modern = media.data === true;
  const phones = usePhones() === true;
  const mac = isTauri() && navigator.userAgent.includes("Mac");
  const images = annotatable(prompt.files);

  /** Adds what fits into one message and says which files did not, and why. */
  const add = (files: File[], extra = "") => {
    const { accepted, rejected } = checkAttachments(prompt.files, files, largeAttachmentsAllowed());
    if (accepted.length) prompt.addFiles(accepted);
    const said = [extra, ...rejected.map((entry) => entry.reason)].filter(Boolean).join(" ");
    setNotice(said);
    if (said) prompt.announce(said);
    return accepted;
  };
  const attach = (files: File[], folders: string[]) => {
    if (files.length) add(files);
    if (folders.length) folder.append(folders);
  };
  const latest = useRef(attach);
  latest.current = attach;
  useEffect(() => {
    if (!sessionId) return;
    return onComposerAttach(sessionId, (files, folders) => latest.current(files, folders));
  }, [sessionId]);
  useEffect(() => {
    if (!notice) return;
    const timer = setTimeout(() => setNotice(""), 8000);
    return () => clearTimeout(timer);
  }, [notice]);

  const close = () => setOpen(null);
  return (
    <>
      <PromptInputAddMenu>
        {sessionId && isTauri() && <MenuItem onSelect={() => void folder.choose()}>{t("Folder…")}</MenuItem>}
        {mac && <MenuItem onSelect={() => setOpen("window")}>{t("Attach a window snapshot")}</MenuItem>}
        {modern && phones && <MenuItem onSelect={() => setOpen("device")}>{t("Capture a device screen")}</MenuItem>}
        {modern && (mac || phones) && <MenuItem onSelect={() => setOpen("record")}>{recordTitle(phones)}</MenuItem>}
        {voice.data === true && <MenuItem onSelect={() => setOpen("audio")}>{t("Record audio")}</MenuItem>}
        <MenuItem
          disabled={!images.length}
          onSelect={() => {
            if (images.length === 1) setTarget(images[0]);
            else setOpen("annotate");
          }}
        >
          {t("Annotate an image")}
        </MenuItem>
        {children}
      </PromptInputAddMenu>
      {notice && (
        // Anchored to the menu's place in the toolbar without taking room in it.
        <span className="relative w-0">
          <span
            role="status"
            className="absolute bottom-full left-0 z-10 mb-2 w-72 rounded-lg bg-surface-raised p-2 text-xs text-secondary shadow-md"
          >
            {notice}
          </span>
        </span>
      )}
      <CaptureDialog
        mode="window"
        open={open === "window"}
        modern={modern}
        onClose={close}
        onFiles={(files, note) => {
          const image = add(files, note).find((file) => file.type === "image/png");
          if (image && snapshotPreferences().snapShotAnimations) flySnapshot(image, prompt.textareaRef.current);
        }}
      />
      {modern && phones && (
        <CaptureDialog mode="device" open={open === "device"} modern onClose={close} onFiles={add} />
      )}
      {modern && (
        <RecordDialog phones={phones} open={open === "record"} onClose={close} onFile={(file) => add([file])} />
      )}
      {voice.data === true && (
        <RecordAudioDialog open={open === "audio"} onClose={close} onAudio={(file) => add([file])} />
      )}
      <Dialog
        open={open === "annotate"}
        onOpenChange={(next) => {
          if (!next) close();
        }}
      >
        <DialogPopup>
          <DialogHeader title={t("Annotate an image")} description={t("Choose the picture to draw on.")} />
          <DialogBody>
            <div className="flex max-h-80 flex-col items-start overflow-y-auto">
              {images.map((file) => (
                <Button
                  key={file.id}
                  variant="ghost"
                  onClick={() => {
                    close();
                    setTarget(file);
                  }}
                >
                  {file.name}
                </Button>
              ))}
            </div>
          </DialogBody>
        </DialogPopup>
      </Dialog>
      {target && (
        <AnnotateDialog
          file={target.file}
          onCancel={() => setTarget(null)}
          onDone={(marked) => {
            // The marked copy takes the original's place in the message, if it still fits there.
            const problem = attachmentProblem(
              marked,
              prompt.files.filter((file) => file.id !== target.id),
              largeAttachmentsAllowed(),
            );
            if (problem) setNotice(problem);
            else {
              prompt.removeFile(target.id);
              prompt.addFiles([marked]);
            }
            setTarget(null);
          }}
        />
      )}
    </>
  );
}
